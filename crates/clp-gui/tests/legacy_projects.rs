//! Phase 1 files must remain readable even when the current writer changes.
//! Keep these fixtures frozen. They were exported by clp-cli convert at 7c29353.
//! The Mitsubishi example predates that release (bf5780c).

use clp_core::{DataType, Mode, Value};
use clp_gui::Workbench;
use clp_ladder::{Diagram, Severity, UdtDef, compile_with_udts, diagnose_with_udts};
use clp_profiles::{BUILTINS, Profile, Syntax};
use clp_scenario::{ContactForm, IoElement, IoKind, LESSONS, Project, Simulation, TagMeta, verify};
use eframe::egui;
use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fs,
    path::{Path, PathBuf},
};

fn render_once(workbench: &mut Workbench) {
    let ctx = egui::Context::default();
    Workbench::configure(&ctx);
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 800.0),
        )),
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| workbench.show(ui));
    output.textures_delta.clear();
}

fn assert_compiles_cleanly(project: &Project, label: &str) -> Result<(), Box<dyn Error>> {
    compile_with_udts(
        &project.program,
        &project.profile,
        &project.tags,
        &project.udts,
    )?;
    let errors: Vec<_> = diagnose_with_udts(
        &project.program,
        &project.profile,
        &project.tags,
        &project.udts,
    )
    .into_iter()
    .filter(|d| d.severity == Severity::Error)
    .collect();
    assert!(errors.is_empty(), "{label}: unexpected errors {errors:#?}");
    Ok(())
}

fn assert_clean_legacy_ron(ron: &str, label: &str) {
    for field in ["panel:", "udts:", "tag_meta:"] {
        assert!(
            !ron.contains(field),
            "{label}: legacy RON should omit empty '{field}'"
        );
    }
}

fn check_file(
    path: &Path,
    syntax: Syntax,
    plant: &str,
    checks: usize,
) -> Result<(), Box<dyn Error>> {
    let label = path.display().to_string();
    let original = Project::load(path)?;
    assert_eq!(original.profile.syntax, syntax);
    assert_eq!(original.scenario()?.plant, plant);
    assert!(original.udts.is_empty(), "{label}");
    assert!(original.tag_meta.is_empty(), "{label}");
    assert!(original.panel.is_none(), "{label}");

    let compiled = compile_with_udts(
        &original.program,
        &original.profile,
        &original.tags,
        &original.udts,
    )?;
    assert!(compiled.arrays.is_empty(), "{label}");
    assert!(compiled.udts.is_empty(), "{label}");
    assert_compiles_cleanly(&original, &label)?;

    let mut workbench = Workbench::from_path(path.to_owned())?;
    render_once(&mut workbench);

    // Round-trip both canonical text and profile mnemonics.
    let mut edited = original.clone();
    edited.program = original.program.to_string().parse()?;
    assert_eq!(edited.program, original.program);
    let dialect = original.program.format_for_profile(&original.profile);
    assert_eq!(
        Diagram::parse_for_profile(&dialect, &original.profile)?,
        original.program,
        "{label}: profile mnemonic round-trip"
    );

    let encoded = edited.to_ron()?;
    assert_clean_legacy_ron(&encoded, &label);

    let dir = tempfile::tempdir()?;
    let saved = dir.path().join("projeto salvo.ron");
    edited.save(&saved)?;
    let reopened = Project::load(&saved)?;
    assert_eq!(reopened, original);
    let mut reopened_wb = Workbench::from_path(saved)?;
    render_once(&mut reopened_wb);
    let report = verify(&reopened)?;
    assert_eq!(report.checks.len(), checks);
    assert!(report.passed(), "{syntax:?}: {:#?}", report.checks);
    Ok(())
}

#[test]
fn phase_one_projects_survive_edit_save_and_reopen() -> Result<(), Box<dyn Error>> {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/phase1");
    for (file, syntax, plant, checks) in [
        ("tank_pid-iec.ron", Syntax::Iec, "tank", 3),
        ("star_delta-siemens.ron", Syntax::Siemens, "star_delta", 5),
        ("parking-slc.ron", Syntax::Slc, "parking", 6),
        ("gate-clic.ron", Syntax::Clic, "gate", 8),
    ] {
        check_file(&fixtures.join(file), syntax, plant, checks)?;
    }
    let motor = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects/motor_fx.ron");
    check_file(&motor, Syntax::Mitsubishi, "motor", 6)
}

#[test]
fn omitted_active_index_selects_first_scenario() -> Result<(), Box<dyn Error>> {
    let source = include_str!("../../../examples/projects/motor_fx.ron");
    let old = source.replace("active: 0,", "");
    assert_ne!(old, source);
    let project = Project::parse_ron(&old)?;
    assert_eq!(project, Project::parse_ron(source)?);
    let mut wb = Workbench::new(project)?;
    render_once(&mut wb);
    Ok(())
}

#[test]
fn every_example_project_ron_opens_compiles_and_verifies() -> Result<(), Box<dyn Error>> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let mut files: Vec<PathBuf> = fs::read_dir(&dir)?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| {
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ron"))
        })
        .collect();
    files.sort();
    assert!(!files.is_empty(), "expected at least one example .ron");

    let tmp = tempfile::tempdir()?;
    for path in files {
        let label = path.display().to_string();
        let project = Project::load(&path)?;
        assert_compiles_cleanly(&project, &label)?;
        let dialect = project.program.format_for_profile(&project.profile);
        assert_eq!(
            Diagram::parse_for_profile(&dialect, &project.profile)?,
            project.program,
            "{label}"
        );
        let saved = tmp
            .path()
            .join(path.file_name().ok_or("missing file name")?);
        project.save(&saved)?;
        assert_eq!(Project::load(&saved)?, project, "{label}");
        let mut wb = Workbench::from_path(saved)?;
        render_once(&mut wb);
        let report = verify(&project)?;
        assert!(report.passed(), "{label}: {:#?}", report.checks);
    }
    Ok(())
}

#[test]
fn every_lesson_and_example_scenario_opens_compiles_and_renders() -> Result<(), Box<dyn Error>> {
    let scenarios_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/scenarios");
    let disk_ids: BTreeSet<String> = fs::read_dir(&scenarios_dir)?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("toml"))
        })
        .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .collect();
    let bundled_ids: BTreeSet<String> = LESSONS.iter().map(|l| l.id.to_string()).collect();
    assert_eq!(
        disk_ids, bundled_ids,
        "examples/scenarios/*.toml and LESSONS must stay in sync"
    );

    for lesson in LESSONS {
        let path = scenarios_dir.join(format!("{}.toml", lesson.id));
        let from_disk = Project::load(&path)?;
        let bundled = lesson.project()?;
        assert_eq!(from_disk, bundled, "{}", lesson.id);
        assert_compiles_cleanly(&bundled, lesson.id)?;

        let dialect = bundled.program.format_for_profile(&bundled.profile);
        assert_eq!(
            Diagram::parse_for_profile(&dialect, &bundled.profile)?,
            bundled.program,
            "{}",
            lesson.id
        );

        let ron = bundled.to_ron()?;
        assert_clean_legacy_ron(&ron, lesson.id);
        assert_eq!(Project::parse_ron(&ron)?, bundled, "{}", lesson.id);

        let report = verify(&bundled)?;
        assert!(!report.checks.is_empty(), "{}", lesson.id);
        assert!(report.passed(), "{}: {:#?}", lesson.id, report.checks);

        let mut wb = Workbench::from_lesson(lesson.id)?;
        render_once(&mut wb);
    }
    Ok(())
}

#[test]
fn phase_one_project_upgrades_cleanly_with_arrays_udts_and_tag_meta() -> Result<(), Box<dyn Error>>
{
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/phase1");
    let cases = [
        (
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects/motor_fx.ron"),
            "D40",
            "LD(Drive1.Ready) MOV(Samples[Idx], Drive1.Cycles)",
        ),
        (
            fixtures.join("tank_pid-iec.ron"),
            "%MW40",
            "NO(Drive1.Ready) MOVE(Samples[Idx], Drive1.Cycles)",
        ),
    ];

    let tmp = tempfile::tempdir()?;
    for (idx, (path, index_addr, extra_rung)) in cases.into_iter().enumerate() {
        let mut project = Project::load(&path)?;
        project.udts.insert(
            "MotorStats".into(),
            UdtDef {
                fields: BTreeMap::from([
                    ("Ready".into(), DataType::Bool),
                    ("Cycles".into(), DataType::Int),
                ]),
            },
        );
        project.tags.insert("Drive1".into(), "MotorStats".into());
        project
            .tags
            .insert("Samples".into(), "ARRAY[0..3] OF INT".into());
        project.tags.insert("Idx".into(), index_addr.into());
        project.tag_meta.insert(
            "Drive1.Cycles".into(),
            TagMeta {
                initial: Some("7".into()),
                comment: "Contador de ciclos".into(),
            },
        );
        project.tag_meta.insert(
            "Idx".into(),
            TagMeta {
                initial: Some("1".into()),
                comment: "Índice ativo".into(),
            },
        );
        let parsed_extra = Diagram::parse_for_profile(extra_rung, &project.profile)?;
        project.program.rungs.extend(parsed_extra.rungs);

        let saved = tmp.path().join(format!("upgraded_{idx}.ron"));
        project.save(&saved)?;
        let reloaded = Project::load(&saved)?;
        assert_eq!(reloaded, project);

        let compiled = compile_with_udts(
            &reloaded.program,
            &reloaded.profile,
            &reloaded.tags,
            &reloaded.udts,
        )?;
        assert!(compiled.arrays.contains_key("Samples"));
        assert!(compiled.udts.contains_key("Drive1"));
        assert_compiles_cleanly(&reloaded, &saved.display().to_string())?;

        // Original phase-1 assertions still pass with the added Phase 2 features.
        let report = verify(&reloaded)?;
        assert!(report.passed(), "{}: {:#?}", saved.display(), report.checks);

        let mut wb = Workbench::from_path(saved)?;
        render_once(&mut wb);
    }
    Ok(())
}

#[test]
fn free_panel_and_new_project_with_arrays_udts_round_trip_across_profiles()
-> Result<(), Box<dyn Error>> {
    let tmp = tempfile::tempdir()?;
    let mut iec_project = None;

    for &(profile_id, _) in BUILTINS {
        let mut project = Project::free("Bancada completa", profile_id)?;
        project.add_io(IoElement::new(
            "start",
            IoKind::Button {
                form: ContactForm::NormallyOpen,
                latching: false,
            },
        ))?;
        project.add_io(IoElement::new("motor", IoKind::Motor))?;
        project.add_io(IoElement::new("lamp", IoKind::Lamp))?;

        project.udts.insert(
            "Station".into(),
            UdtDef {
                fields: BTreeMap::from([
                    ("Ready".into(), DataType::Bool),
                    ("Count".into(), DataType::Int),
                ]),
            },
        );
        project.tags.insert("St".into(), "Station".into());
        project
            .tags
            .insert("Logs".into(), "ARRAY[0..2] OF INT".into());
        project.tag_meta.insert(
            "St.Ready".into(),
            TagMeta {
                initial: Some("TRUE".into()),
                comment: "Bancada habilitada".into(),
            },
        );
        project.tag_meta.insert(
            "St.Count".into(),
            TagMeta {
                initial: Some("5".into()),
                comment: "Lote inicial".into(),
            },
        );

        let canonical: Diagram = "\
NO(START) NO(St.Ready) COIL(MOTOR)
NO(MOTOR) COIL(LAMP)
NO(START) MOVE(St.Count, Logs[0])"
            .parse()?;
        let dialect = canonical.format_for_profile(&project.profile);
        project.program = Diagram::parse_for_profile(&dialect, &project.profile)?;
        assert_eq!(project.program, canonical, "{profile_id}");

        let saved = tmp.path().join(format!("free_{profile_id}.ron"));
        project.save(&saved)?;
        let reloaded = Project::load(&saved)?;
        assert_eq!(reloaded, project, "{profile_id}");
        assert_compiles_cleanly(&reloaded, profile_id)?;

        let mut sim = Simulation::new(&reloaded)?;
        sim.mode(Mode::Run)?;
        sim.plant.set_control("start", Value::Bool(true))?;
        for _ in 0..20 {
            sim.tick(false)?;
        }
        assert_eq!(
            sim.plant.signal("lamp")?,
            Value::Bool(true),
            "{profile_id}: lamp energized"
        );
        let logs0 = sim.variable("Logs[0]")?;
        let st_ready = sim.variable("St.Ready")?;
        assert_eq!(
            sim.observe(&logs0)?,
            Value::Int(5),
            "{profile_id}: UDT count copied into array"
        );
        assert_eq!(sim.observe(&st_ready)?, Value::Bool(true), "{profile_id}");

        let mut wb = Workbench::from_path(saved)?;
        render_once(&mut wb);

        if profile_id == "iec" {
            iec_project = Some(reloaded);
        }
    }

    // Converting a free-panel project with arrays, UDTs and tag_meta preserves all Phase 2 data.
    let base = iec_project.ok_or("missing iec free project")?;
    for &(target_id, _) in BUILTINS {
        let converted = base.converted(Profile::builtin(target_id)?)?;
        assert_eq!(converted.panel, base.panel, "{target_id}");
        assert_eq!(converted.udts, base.udts, "{target_id}");
        assert_eq!(converted.tag_meta, base.tag_meta, "{target_id}");
        assert_compiles_cleanly(&converted, target_id)?;
        let mut wb = Workbench::new(converted)?;
        render_once(&mut wb);
    }

    // A "Novo projeto" built over a bundled plant (empty program/events/assertions) with UDT + array.
    let mut new_plant_project = Project::free("Motor novo", "siemens")?;
    new_plant_project.panel = None;
    new_plant_project.scenarios[0].plant = "motor".into();
    for (port, addr, tag) in [
        ("start", "I0.0", "START"),
        ("stop", "I0.1", "STOP"),
        ("thermal", "I0.2", "THERMAL"),
        ("running", "I0.3", "RUNNING"),
        ("permit", "I0.4", "PERMIT"),
        ("main", "Q0.0", "MAIN"),
    ] {
        new_plant_project.wiring.insert(port.into(), addr.into());
        new_plant_project.tags.insert(tag.into(), addr.into());
    }
    new_plant_project.scenarios[0]
        .wiring
        .clone_from(&new_plant_project.wiring);
    new_plant_project.scenarios[0]
        .tags
        .clone_from(&new_plant_project.tags);
    new_plant_project.udts.insert(
        "Diag".into(),
        UdtDef {
            fields: BTreeMap::from([("Ok".into(), DataType::Bool)]),
        },
    );
    new_plant_project.tags.insert("D1".into(), "Diag".into());
    new_plant_project
        .tags
        .insert("Hist".into(), "ARRAY[0..1] OF BOOL".into());
    let round_tripped = Project::parse_ron(&new_plant_project.to_ron()?)?;
    assert_eq!(round_tripped, new_plant_project);
    assert_compiles_cleanly(&round_tripped, "new_plant_project")?;
    let mut wb = Workbench::new(round_tripped)?;
    render_once(&mut wb);
    Ok(())
}
