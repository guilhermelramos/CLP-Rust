use clp_scenario::{AnalogRange, LESSONS, Project, Recipe, TagMeta};
use std::{error::Error, fs, path::Path, process::Command};

type Result = std::result::Result<(), Box<dyn Error>>;

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_clp-cli"))
}

#[test]
fn demos_use_the_same_four_scans() -> Result {
    for (id, address) in [("siemens", "Q0.0"), ("mitsubishi", "Y0")] {
        let result = cli().args(["demo", "--profile", id]).output()?;
        assert!(result.status.success());
        assert_eq!(
            String::from_utf8(result.stdout)?
                .lines()
                .collect::<Vec<_>>(),
            [
                format!("scan,START,STOP,{address}"),
                "1,1,0,1".into(),
                "2,0,0,1".into(),
                "3,0,1,0".into(),
                "4,1,1,0".into()
            ]
        );
    }
    Ok(())
}

#[test]
fn conversion_export_and_csv_work_outside_the_source_tree() -> Result {
    let tmp = tempfile::tempdir()?;
    let scenario = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("examples")
        .join("scenarios")
        .join("motor.toml");
    let project = tmp.path().join("motor convertido.ron");
    let result = cli()
        .current_dir(tmp.path())
        .arg("convert")
        .arg(scenario)
        .args(["--profile", "mitsubishi", "-o"])
        .arg(&project)
        .output()?;
    assert!(result.status.success(), "{result:?}");
    let result = cli()
        .current_dir(tmp.path())
        .arg("run")
        .arg(&project)
        .output()?;
    assert!(result.status.success(), "{result:?}");
    let csv = fs::read_to_string(project.with_extension("csv"))?;
    assert!(csv.starts_with("time_ms,scan,powered,X0,X1,"));
    assert_eq!(csv.lines().count(), 502);
    assert!(!csv.contains('\r'));
    let result = cli().arg("export").arg(&project).output()?;
    assert!(result.status.success(), "{result:?}");
    assert!(fs::read_to_string(project.with_extension("xml"))?.contains("%QX0.0"));
    Ok(())
}

#[test]
fn failed_exercise_explains_failure_and_protects_input() -> Result {
    let tmp = tempfile::tempdir()?;
    let project = tmp.path().join("tentativa.ron");
    let mut attempt = LESSONS[0].project()?;
    attempt.program = Default::default();
    attempt.save(&project)?;
    let result = cli().arg("run").arg(&project).arg("--no-trace").output()?;
    assert!(!result.status.success());
    let stdout = String::from_utf8(result.stdout)?;
    assert!(stdout.contains("FAIL") && stdout.contains("Q0.0=false"));
    assert!(!project.with_extension("csv").exists());
    let result = cli()
        .arg("run")
        .arg(&project)
        .arg("--trace")
        .arg(&project)
        .output()?;
    assert!(!result.status.success());
    assert_eq!(Project::load(&project)?, attempt);
    Ok(())
}

#[test]
fn run_shows_the_requested_hint_tier_only_for_failed_checks() -> Result {
    let tmp = tempfile::tempdir()?;
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("examples");
    let scenarios = tmp.path().join("scenarios");
    let programs = tmp.path().join("programs");
    fs::create_dir_all(&scenarios)?;
    fs::create_dir_all(&programs)?;
    fs::copy(
        source.join("scenarios/motor.toml"),
        scenarios.join("motor.toml"),
    )?;
    fs::write(programs.join("motor.ld"), "NO($OFF) COIL(KM)\n")?;
    let run = |level: &str| {
        cli()
            .arg("run")
            .arg(scenarios.join("motor.toml"))
            .arg("--no-trace")
            .args(["--hint", level])
            .output()
    };
    let first = String::from_utf8(run("1")?.stdout)?;
    assert!(first.contains("Dica 1: O motor deveria ligar"), "{first}");
    let third = String::from_utf8(run("3")?.stdout)?;
    assert!(
        third.contains("Dica 3: Use NO(START) e NO(PERMIT)"),
        "{third}"
    );
    let none = String::from_utf8(
        cli()
            .arg("run")
            .arg(scenarios.join("motor.toml"))
            .arg("--no-trace")
            .output()?
            .stdout,
    )?;
    assert!(!none.contains("Dica"));
    Ok(())
}

#[test]
fn hunt_scores_the_answer_and_shows_the_key_only_when_wrong() -> Result {
    let scenario = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("examples")
        .join("scenarios")
        .join("motor.toml");
    let project = clp_scenario::Project::load(&scenario)?;
    let mut sim = clp_scenario::Simulation::new(&project)?;
    let (port, fault) = clp_scenario::hunt::Hunt::start(&mut sim, 11)?.reveal();
    let right = format!("{port}:{}", fault.key());
    let run = |answer: &str| {
        cli()
            .arg("hunt")
            .arg(&scenario)
            .args(["--seed", "11", "--seconds", "20", "--forcings", "2"])
            .args(["--answer", answer])
            .output()
    };
    let good = run(&right)?;
    assert!(good.status.success());
    let text = String::from_utf8(good.stdout)?;
    assert!(text.ends_with(",true,true,20,2,800\n"), "{text}");
    assert!(good.stderr.is_empty());
    let bad = run("nowhere:overload")?;
    assert!(String::from_utf8(bad.stdout)?.ends_with(",false,false,20,2,0\n"));
    assert!(String::from_utf8(bad.stderr)?.contains(&format!("Gabarito: {right}")));
    assert!(
        !cli()
            .args(["hunt"])
            .arg(&scenario)
            .output()?
            .status
            .success()
    );
    Ok(())
}

#[test]
fn grade_writes_a_sorted_csv_with_one_row_per_program() -> Result {
    let tmp = tempfile::tempdir()?;
    let motor = LESSONS
        .iter()
        .find(|lesson| lesson.id == "motor")
        .ok_or("missing motor lesson")?
        .project()?;
    fs::write(tmp.path().join("b_certo.ld"), motor.program.to_string())?;
    fs::write(tmp.path().join("a_errado.ld"), "NO($OFF) COIL(KM)\n")?;
    fs::write(tmp.path().join("c_quebrado.ld"), "NO(START COIL(KM)\n")?;
    fs::write(tmp.path().join("leiame.txt"), "ignorado")?;
    let total = motor.scenario()?.assertions.len();

    let result = cli()
        .arg("grade")
        .arg(tmp.path())
        .args(["--scenario", "motor"])
        .output()?;
    assert!(result.status.success());
    let text = String::from_utf8(result.stdout)?;
    let lines: Vec<_> = text.lines().collect();
    assert_eq!(lines[0], "arquivo,aprovadas,total,nota,erro");
    assert_eq!(lines.len(), 4);
    assert!(lines[1].starts_with("a_errado.ld,"));
    assert_eq!(lines[2], format!("b_certo.ld,{total},{total},100,"));
    assert!(lines[3].starts_with("c_quebrado.ld,0,"));
    assert!(lines[3].contains(",0,"));

    let file = tmp.path().join("notas.csv");
    let result = cli()
        .arg("grade")
        .arg(tmp.path())
        .args(["--scenario", "motor", "--output"])
        .arg(&file)
        .output()?;
    assert!(result.status.success());
    assert_eq!(fs::read_to_string(&file)?, text);

    let missing = cli()
        .arg("grade")
        .arg(tmp.path())
        .args(["--scenario", "nao_existe"])
        .output()?;
    assert!(!missing.status.success());
    Ok(())
}

#[cfg(not(feature = "mqtt"))]
#[test]
fn telemetry_is_off_without_the_mqtt_feature() -> Result {
    let scenario = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("examples")
        .join("scenarios")
        .join("motor.toml");
    let result = cli().arg("telemetry").arg(scenario).output()?;
    assert!(!result.status.success());
    assert!(String::from_utf8(result.stderr)?.contains("--features mqtt"));
    Ok(())
}

#[test]
fn schematic_writes_an_svg_without_overwriting_the_scenario() -> Result {
    let tmp = tempfile::tempdir()?;
    let scenario = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("examples")
        .join("scenarios")
        .join("star_delta.toml");
    let svg = tmp.path().join("esquema.svg");
    let result = cli()
        .arg("schematic")
        .arg(&scenario)
        .arg("-o")
        .arg(&svg)
        .output()?;
    assert!(result.status.success());
    let text = fs::read_to_string(&svg)?;
    assert!(text.starts_with("<svg") && text.contains("Circuito de força"));
    let same = cli()
        .arg("schematic")
        .arg(&scenario)
        .arg("-o")
        .arg(&scenario)
        .output()?;
    assert!(!same.status.success());
    Ok(())
}

#[test]
fn free_io_project_runs_and_exports_headless() -> Result {
    use clp_scenario::{ContactForm, IoElement, IoKind};
    let tmp = tempfile::tempdir()?;
    let project = tmp.path().join("painel livre.ron");
    let mut free = Project::free("Painel livre", "siemens")?;
    free.add_io(IoElement::new(
        "start",
        IoKind::Button {
            form: ContactForm::NormallyOpen,
            latching: false,
        },
    ))?;
    free.add_io(IoElement::new("lamp", IoKind::Lamp))?;
    free.program = "NO(START) COIL(LAMP)".parse()?;
    free.save(&project)?;
    let result = cli()
        .current_dir(tmp.path())
        .arg("run")
        .arg(&project)
        .output()?;
    assert!(result.status.success(), "{result:?}");
    let csv = fs::read_to_string(project.with_extension("csv"))?;
    assert!(csv.starts_with("time_ms,scan,powered,"));
    assert_eq!(Project::load(&project)?, free);
    let result = cli().arg("export").arg(&project).output()?;
    assert!(result.status.success(), "{result:?}");
    assert!(fs::read_to_string(project.with_extension("xml"))?.contains("%QX0.0"));
    Ok(())
}

#[test]
fn challenge_lists_creates_the_starter_and_grades_a_program() -> Result {
    let tmp = tempfile::tempdir()?;
    let listed = cli().arg("challenge").output()?;
    assert!(listed.status.success());
    assert!(String::from_utf8(listed.stdout)?.contains("partida_direta"));

    let starter = tmp.path().join("inicial.ron");
    let created = cli()
        .args([
            "challenge",
            "partida_direta",
            "--profile",
            "mitsubishi",
            "--start",
        ])
        .arg(&starter)
        .output()?;
    assert!(created.status.success());
    assert!(Project::load(&starter)?.program.rungs.is_empty());

    let program = tmp.path().join("solucao.ld");
    fs::write(
        &program,
        "{ NO(START) | NO(KM) } NC(STOP) NO(PERMIT) NC(THERMAL) COIL(KM)",
    )?;
    let graded = cli()
        .args([
            "challenge",
            "partida_direta",
            "--profile",
            "siemens",
            "--program",
        ])
        .arg(&program)
        .output()?;
    assert!(graded.status.success(), "{graded:?}");
    assert!(String::from_utf8(graded.stdout)?.contains("3/3 estrelas"));

    fs::write(&program, "NO(START) COIL(KM)")?;
    let failed = cli()
        .args([
            "challenge",
            "partida_direta",
            "--profile",
            "siemens",
            "--hint",
            "1",
            "--program",
        ])
        .arg(&program)
        .output()?;
    assert!(!failed.status.success());
    let text = String::from_utf8(failed.stdout)?;
    assert!(text.contains("FALHA") && text.contains("Dica 1"), "{text}");
    Ok(())
}

#[test]
fn recipe_lists_and_applies_values_in_clpsim() -> Result {
    let tmp = tempfile::tempdir()?;
    let mut project = Project::free("Receitas", "siemens")?;
    project.tags.insert("SETPOINT".into(), "MW0".into());
    project.upsert_recipe(
        Recipe::new("Lote A", "free")
            .with_description("Padrão")
            .with_parameter("SETPOINT", "40"),
    )?;
    project.upsert_recipe(Recipe::new("Outro", "tank").with_parameter("SETPOINT", "10"))?;
    let path = tmp.path().join("receitas.clpsim");
    project.save(&path)?;

    let listing = cli().arg("recipe").arg(&path).output()?;
    assert!(listing.status.success(), "{listing:?}");
    let stdout = String::from_utf8(listing.stdout)?;
    assert!(stdout.contains("Lote A [free] · Padrão"), "{stdout}");
    assert!(stdout.contains("  SETPOINT = 40"), "{stdout}");
    assert!(!stdout.contains("Outro"), "{stdout}");

    let all = cli().args(["recipe"]).arg(&path).arg("--all").output()?;
    assert!(all.status.success());
    let stdout = String::from_utf8(all.stdout)?;
    assert!(stdout.contains("Outro [tank]"), "{stdout}");
    assert!(stdout.contains("2 receita(s)"), "{stdout}");

    let applied = cli()
        .arg("recipe")
        .arg(&path)
        .args(["--apply", "Lote A"])
        .output()?;
    assert!(applied.status.success(), "{applied:?}");
    let stdout = String::from_utf8(applied.stdout)?;
    assert!(stdout.contains("Receita 'Lote A' aplicada"), "{stdout}");
    assert!(stdout.contains("SETPOINT: — → 40"), "{stdout}");
    let saved = Project::load(&path)?;
    assert_eq!(saved.recipes, project.recipes);
    assert_eq!(saved.tag_meta["SETPOINT"].initial.as_deref(), Some("40"));

    let refused = cli()
        .arg("recipe")
        .arg(&path)
        .args(["--apply", "Outro"])
        .output()?;
    assert!(!refused.status.success());
    let stderr = String::from_utf8(refused.stderr)?;
    assert!(
        stderr.contains("tank") && stderr.contains("free"),
        "{stderr}"
    );
    assert_eq!(Project::load(&path)?, saved);
    Ok(())
}

#[test]
fn report_prints_markdown_or_csv_and_writes_output_without_touching_project() -> Result {
    let tmp = tempfile::tempdir()?;
    let mut project = Project::free("Bancada CLI", "siemens")?;
    project.tags.insert("START".into(), "I0.0".into());
    project.tags.insert("LAMP".into(), "Q0.0".into());
    project.tag_meta.insert(
        "LAMP".into(),
        TagMeta {
            initial: Some("0".into()),
            comment: "Lâmpada, \"saída\"".into(),
        },
    );
    project.program = "NO(START) COIL(LAMP)".parse()?;
    let path = tmp.path().join("relatorio.clpsim");
    project.save(&path)?;
    let before = fs::read(&path)?;

    let md = cli().arg("report").arg(&path).output()?;
    assert!(md.status.success(), "{md:?}");
    let stdout = String::from_utf8(md.stdout)?;
    assert!(
        stdout.starts_with("# Relatório do projeto: Bancada CLI\n"),
        "{stdout}"
    );
    assert!(stdout.contains("| LAMP | BOOL | Q0.0 | 0 | Lâmpada, \"saída\" |"));
    assert!(stdout.contains("| START | I0.0 | 1 | — |"));
    assert!(stdout.contains("Sem rack configurado"));
    assert!(!stdout.contains('\r'));

    let csv = cli()
        .arg("report")
        .arg(&path)
        .args(["--format", "csv"])
        .output()?;
    assert!(csv.status.success(), "{csv:?}");
    let csv_text = String::from_utf8(csv.stdout)?;
    assert!(csv_text.starts_with("[projeto]\ncampo,valor\nnome,Bancada CLI\n"));
    assert!(csv_text.contains("\nLAMP,BOOL,Q0.0,0,\"Lâmpada, \"\"saída\"\"\"\n"));
    assert!(csv_text.contains("[referencia_cruzada]\ntag,endereco,leituras,escritas\n"));
    assert!(!csv_text.contains('\r'));

    let out_md = tmp.path().join("relatorio.md");
    let written = cli()
        .arg("report")
        .arg(&path)
        .arg("-o")
        .arg(&out_md)
        .output()?;
    assert!(written.status.success(), "{written:?}");
    assert_eq!(fs::read_to_string(&out_md)?, stdout);
    assert!(String::from_utf8(written.stdout)?.contains("Markdown"));

    let out_csv = tmp.path().join("relatorio.csv");
    let written = cli()
        .arg("report")
        .arg(&path)
        .args(["--format", "csv", "-o"])
        .arg(&out_csv)
        .output()?;
    assert!(written.status.success(), "{written:?}");
    assert_eq!(fs::read_to_string(&out_csv)?, csv_text);
    assert!(String::from_utf8(written.stdout)?.contains("CSV"));

    let refused = cli()
        .arg("report")
        .arg(&path)
        .args(["--format", "csv", "-o"])
        .arg(&path)
        .output()?;
    assert!(!refused.status.success());
    assert_eq!(fs::read(&path)?, before);

    let help = cli().args(["report", "--help"]).output()?;
    assert!(help.status.success());
    let help_text = String::from_utf8(help.stdout)?;
    assert!(
        help_text.contains("--format")
            && help_text.contains("md")
            && help_text.contains("csv")
            && help_text.contains("-o, --output"),
        "{help_text}"
    );
    Ok(())
}

#[test]
fn hardware_prints_catalog_configures_slots_and_clears_clpsim() -> Result {
    let tmp = tempfile::tempdir()?;
    let project = Project::free("Hardware CLI", "siemens")?;
    let path = tmp.path().join("hardware.clpsim");
    project.save(&path)?;

    let catalog = cli().arg("hardware").arg(&path).arg("--catalog").output()?;
    assert!(catalog.status.success(), "{catalog:?}");
    let stdout = String::from_utf8(catalog.stdout)?;
    assert!(stdout.contains("Catálogo de módulos"), "{stdout}");
    assert!(stdout.contains("di8") && stdout.contains("ai4"), "{stdout}");
    assert!(stdout.contains("filtro 1-100 ms"), "{stdout}");
    assert!(stdout.contains("4-20ma"), "{stdout}");

    let listing = cli().arg("hardware").arg(&path).output()?;
    assert!(listing.status.success(), "{listing:?}");
    let stdout = String::from_utf8(listing.stdout)?;
    assert!(
        stdout.contains("Sem configuração de hardware") && stdout.contains("limites totais"),
        "{stdout}"
    );

    let configured = tmp.path().join("configurado.clpsim");
    let saved = cli()
        .arg("hardware")
        .arg(&path)
        .args([
            "--rack",
            "Rack da bancada",
            "--module",
            "1:di8",
            "--module",
            "2:do4",
            "--module",
            "3:ai4",
            "--channel",
            "1:2:filter=10",
            "--channel",
            "3:1:range=4-20ma",
            "-o",
        ])
        .arg(&configured)
        .output()?;
    assert!(saved.status.success(), "{saved:?}");
    let stdout = String::from_utf8(saved.stdout)?;
    assert!(
        stdout.contains("Configuração de hardware gravada"),
        "{stdout}"
    );
    assert!(
        stdout.contains("Slot 1 · di8 · 8 entradas digitais · I0.0..I0.7"),
        "{stdout}"
    );
    assert!(stdout.contains("Canal 2 · I0.1 · filtro 10 ms"), "{stdout}");
    assert!(stdout.contains("Canal 1 · AI0 · faixa 4-20 mA"), "{stdout}");
    assert!(
        stdout.contains("Capacidade instalada · 8 DI · 4 DO · 4 AI · 0 AO"),
        "{stdout}"
    );
    assert!(Project::load(&path)?.hardware.is_none());
    let loaded = Project::load(&configured)?;
    let map = loaded.hardware_map()?;
    assert_eq!(map.rack, "Rack da bancada");
    assert_eq!(map.slots.len(), 3);
    assert_eq!(map.channel(1, 2).and_then(|ch| ch.filter_ms), Some(10));
    assert_eq!(
        map.channel(3, 1).and_then(|ch| ch.range),
        Some(AnalogRange::Current4To20)
    );

    let cleared = cli()
        .arg("hardware")
        .arg(&configured)
        .arg("--clear")
        .output()?;
    assert!(cleared.status.success(), "{cleared:?}");
    let stdout = String::from_utf8(cleared.stdout)?;
    assert!(
        stdout.contains("Configuração de hardware removida"),
        "{stdout}"
    );
    assert!(Project::load(&configured)?.hardware.is_none());

    let before = fs::read(&configured)?;
    let duplicate = cli()
        .arg("hardware")
        .arg(&configured)
        .args(["--module", "1:di8", "--module", "1:do4"])
        .output()?;
    assert!(!duplicate.status.success());
    let stderr = String::from_utf8(duplicate.stderr)?;
    assert!(stderr.contains("mais de uma vez"), "{stderr}");
    assert_eq!(fs::read(&configured)?, before);

    let bad_param = cli()
        .arg("hardware")
        .arg(&configured)
        .args(["--module", "1:do4", "--channel", "1:1:filter=5"])
        .output()?;
    assert!(!bad_param.status.success());
    let stderr = String::from_utf8(bad_param.stderr)?;
    assert!(stderr.contains("entradas digitais"), "{stderr}");
    assert_eq!(fs::read(&configured)?, before);
    Ok(())
}

#[test]
fn challenge_accepts_profile_mnemonics_in_ld_programs() -> Result {
    let tmp = tempfile::tempdir()?;
    for (profile, source) in [
        (
            "slc",
            "{ XIC(START) | XIC(KM) } XIO(STOP) XIC(PERMIT) XIO(THERMAL) OTE(KM)",
        ),
        (
            "mitsubishi",
            "{ LD(START) | LD(KM) } LDI(STOP) LD(PERMIT) LDI(THERMAL) OUT(KM)",
        ),
    ] {
        let program = tmp.path().join(format!("{profile}.ld"));
        fs::write(&program, source)?;
        let result = cli()
            .args([
                "challenge",
                "partida_direta",
                "--profile",
                profile,
                "--program",
            ])
            .arg(&program)
            .output()?;
        assert!(
            result.status.success(),
            "{profile}: {result:?}\nstdout={}\nstderr={}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(
            String::from_utf8(result.stdout)?.contains("3/3 estrelas"),
            "{profile}"
        );
    }
    Ok(())
}

#[test]
fn enip_help_documents_defaults_and_flags() -> Result {
    let result = cli().args(["enip", "--help"]).output()?;
    assert!(result.status.success(), "{result:?}");
    let help = String::from_utf8(result.stdout)?;
    for needle in [
        "enip",
        "127.0.0.1",
        "44818",
        "--bind",
        "--port",
        "--write",
        "--play",
    ] {
        assert!(help.contains(needle), "help missing {needle}:\n{help}");
    }
    Ok(())
}

#[test]
fn opcua_help_documents_defaults_and_flags() -> Result {
    let result = cli().args(["opcua", "--help"]).output()?;
    assert!(result.status.success(), "{result:?}");
    let help = String::from_utf8(result.stdout)?;
    for needle in [
        "opcua",
        "somente leitura por padrão",
        "127.0.0.1",
        "4840",
        "--bind",
        "--port",
        "--write",
        "--play",
    ] {
        assert!(help.contains(needle), "help missing {needle}:\n{help}");
    }
    Ok(())
}

#[test]
fn pid_tune_suggests_gains_and_explains_the_experiment() -> Result {
    let scenario = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("examples")
        .join("scenarios")
        .join("oven.toml");
    let help = cli().args(["pid-tune", "--help"]).output()?;
    assert!(help.status.success(), "{help:?}");
    let help = String::from_utf8(help.stdout)?;
    for needle in [
        "pid-tune",
        "--method",
        "degrau",
        "rele",
        "--setpoint",
        "--output",
        "--step",
    ] {
        assert!(help.contains(needle), "help missing {needle}:\n{help}");
    }
    let result = cli()
        .arg("pid-tune")
        .arg(&scenario)
        .args(["--method", "degrau"])
        .output()?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let stdout = String::from_utf8(result.stdout)?;
    for needle in [
        "Planta Forno (oven) · método degrau",
        "Kp ",
        "Ki ",
        "Kd ",
        "Faixa de validade: PV",
        "saída 56.8 % a 62.8 %",
        "Modelo FOPDT",
    ] {
        assert!(
            stdout.contains(needle),
            "stdout missing {needle}:\n{stdout}"
        );
    }
    let relay = cli()
        .arg("pid-tune")
        .arg(&scenario)
        .args(["--method", "rele"])
        .output()?;
    assert!(!relay.status.success());
    let stderr = String::from_utf8(relay.stderr)?;
    assert!(stderr.contains("método de degrau"), "{stderr}");
    Ok(())
}

#[test]
fn run_prints_alarm_summary_and_final_states() -> Result {
    let example = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("examples")
        .join("scenarios")
        .join("alarmes.toml");
    let result = cli().arg("run").arg(&example).arg("--no-trace").output()?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let stdout = String::from_utf8(result.stdout)?;
    for needle in [
        "Alarmes · 0 ativo(s) · 0 não reconhecido(s) · 0 pendente(s) · 6 evento(s)",
        "Normal · Alta — Sobrecarga: Relé térmico desarmado",
        "Normal · Média — Falha no painel: Sinaleiro de falha aceso",
    ] {
        assert!(
            stdout.contains(needle),
            "stdout missing {needle}:\n{stdout}"
        );
    }

    // A scenario that ends with active, unacknowledged alarms reports nonzero counts.
    let tmp = tempfile::tempdir()?;
    let mut project = Project::load(&example)?;
    project.scenarios[0]
        .events
        .retain(|event| event.action == clp_scenario::Action::Fault);
    project.scenarios[0].assertions.clear();
    project.scenarios[0].duration_ms = 1200;
    let path = tmp.path().join("alarmes_ativos.clpsim");
    project.save(&path)?;
    let result = cli().arg("run").arg(&path).arg("--no-trace").output()?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let stdout = String::from_utf8(result.stdout)?;
    for needle in [
        "Alarmes · 2 ativo(s) · 2 não reconhecido(s) · 2 pendente(s) · 2 evento(s)",
        "Ativo · Alta — Sobrecarga: Relé térmico desarmado",
        "Ativo · Média — Falha no painel: Sinaleiro de falha aceso",
    ] {
        assert!(
            stdout.contains(needle),
            "stdout missing {needle}:\n{stdout}"
        );
    }
    Ok(())
}
