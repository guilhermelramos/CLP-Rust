//! Online/offline comparison, machine project, download and upload.
use clp_core::{Mode, Value};
use clp_scenario::{
    ContactForm, DiagnosticCode, DiffKind, IoElement, IoKind, IoPanel, LESSONS, Pou, PouBody,
    PouKind, Project, ProjectSection, Simulation, compare_projects,
};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const START: IoKind = IoKind::Button {
    form: ContactForm::NormallyOpen,
    latching: false,
};

fn motor() -> Result<Project> {
    let lesson = LESSONS
        .iter()
        .find(|lesson| lesson.id == "motor")
        .ok_or("missing motor lesson")?;
    Ok(lesson.project()?)
}

fn rig() -> Result<(Project, Simulation)> {
    let mut project = Project::free("Online", "siemens")?;
    project.add_io(IoElement::new("start", START))?;
    project.add_io(IoElement::new("lamp0", IoKind::Lamp))?;
    project.add_io(IoElement::new("lamp1", IoKind::Lamp))?;
    project.program = "NO(START) COIL(LAMP0)".parse()?;
    let sim = Simulation::new(&project)?;
    Ok((project, sim))
}

#[test]
fn compare_lists_offline_changes_by_section_and_kind() -> Result<()> {
    let machine = motor()?;
    let same = compare_projects(&machine, &machine);
    assert!(same.is_empty());
    assert_eq!(same.len(), 0);
    assert_eq!(same.summary(), "Projeto idêntico ao do CLP");

    let mut offline = machine.clone();
    offline.program.rungs[0].comment = "Alterada".into();
    let extra = offline.program.rungs[0].clone();
    offline.program.rungs.push(extra);
    let rung_count = offline.program.rungs.len();
    offline.tags.insert("EXTRA".into(), "M10.0".into());
    offline.st = Some("Aux := TRUE;".into());
    offline.pous.push(Pou::new(
        "Aux",
        PouKind::Function,
        PouBody::St("Aux := TRUE;".into()),
    ));
    offline.wiring.insert("start".into(), "I0.5".into());
    offline.scenarios[0].plant = "tank".into();
    offline.panel = Some(IoPanel { elements: vec![] });
    offline.challenge = Some("motor".into());

    let diff = compare_projects(&offline, &machine);
    let find = |section: ProjectSection, kind: DiffKind, item: &str| {
        diff.entries()
            .iter()
            .find(|entry| entry.section == section && entry.kind == kind && entry.item == item)
    };
    let changed_rung =
        find(ProjectSection::Program, DiffKind::Changed, "rede 1").ok_or("missing changed rung")?;
    assert_eq!(changed_rung.description, "Rede 1 alterada");
    let added_rung = find(
        ProjectSection::Program,
        DiffKind::Added,
        &format!("rede {rung_count}"),
    )
    .ok_or("missing added rung")?;
    assert_eq!(
        added_rung.description,
        format!("Rede {rung_count} adicionada")
    );
    let plant =
        find(ProjectSection::Plant, DiffKind::Changed, "planta").ok_or("missing plant change")?;
    assert_eq!(plant.description, "Planta: motor → tank");
    let wiring =
        find(ProjectSection::Wiring, DiffKind::Changed, "start").ok_or("missing wiring change")?;
    assert!(wiring.description.contains("'I0.0' → 'I0.5'"));
    let tag = find(ProjectSection::Tags, DiffKind::Added, "EXTRA").ok_or("missing added tag")?;
    assert!(tag.description.contains("M10.0"));
    assert!(find(ProjectSection::St, DiffKind::Added, "st").is_some());
    assert!(find(ProjectSection::Pous, DiffKind::Added, "Aux").is_some());
    assert!(find(ProjectSection::Panel, DiffKind::Added, "painel").is_some());
    assert!(find(ProjectSection::Challenge, DiffKind::Added, "desafio").is_some());
    assert!(
        find(
            ProjectSection::Scenarios,
            DiffKind::Changed,
            "Partida direta"
        )
        .is_some(),
        "{:?}",
        diff.entries()
    );
    assert!(diff.summary().contains("alterações em relação ao CLP"));

    // Sections stay in the declared order.
    let sections: Vec<_> = diff.entries().iter().map(|entry| entry.section).collect();
    let mut sorted = sections.clone();
    sorted.sort();
    sorted.dedup();
    let mut order = sections.clone();
    order.sort_by_key(|section| {
        ProjectSection::ALL
            .iter()
            .position(|candidate| candidate == section)
    });
    order.dedup();
    assert_eq!(sorted, order);

    // Profile changes are reported too.
    let iec = Project::free("IEC", "iec")?;
    let profile_diff = compare_projects(&iec, &machine);
    assert!(
        profile_diff
            .entries()
            .iter()
            .any(|entry| entry.section == ProjectSection::Profile
                && entry.kind == DiffKind::Changed
                && entry.description.contains('→')),
        "{:?}",
        profile_diff.entries()
    );
    Ok(())
}

#[test]
fn compare_reports_scenario_reorder_and_active_by_identity() -> Result<()> {
    let mut machine = motor()?;
    let base = machine
        .scenarios
        .first()
        .cloned()
        .ok_or("motor lesson has no scenario")?;
    let mut extra = base.clone();
    extra.name = "Extra".into();
    machine.scenarios.push(extra);
    machine.active = 0;
    let mut offline = machine.clone();
    offline.scenarios.swap(0, 1);
    let diff = compare_projects(&offline, &machine);
    let find = |diff: &clp_scenario::ProjectDiff, item: &str| {
        diff.entries()
            .iter()
            .find(|entry| {
                entry.section == ProjectSection::Scenarios
                    && entry.kind == DiffKind::Changed
                    && entry.item == item
            })
            .cloned()
    };
    let order = find(&diff, "ordem dos cenários").ok_or("missing scenario order change")?;
    assert!(
        order.description.contains(&base.name),
        "{}",
        order.description
    );
    assert!(order.description.contains("Extra"), "{}", order.description);
    let active = find(&diff, "cenário ativo").ok_or("missing active scenario change")?;
    assert_eq!(
        active.description,
        format!("Cenário ativo: {} → Extra", base.name)
    );

    // Keeping the same scenario active by identity reports only the reorder, even though the
    // active index changed from 0 to 1.
    offline.active = 1;
    let diff = compare_projects(&offline, &machine);
    assert!(find(&diff, "ordem dos cenários").is_some());
    assert!(
        find(&diff, "cenário ativo").is_none(),
        "{:?}",
        diff.entries()
    );

    // Appending a scenario keeps the relative order of the common ones.
    let mut appended = machine.clone();
    let mut extra = base.clone();
    extra.name = "Outro".into();
    appended.scenarios.push(extra);
    appended.active = 0;
    let diff = compare_projects(&appended, &machine);
    assert!(find(&diff, "ordem dos cenários").is_none());
    assert!(find(&diff, "cenário ativo").is_none());
    assert!(
        diff.entries().iter().any(|entry| {
            entry.section == ProjectSection::Scenarios
                && entry.kind == DiffKind::Added
                && entry.item == "Outro"
        }),
        "{:?}",
        diff.entries()
    );
    Ok(())
}

#[test]
fn compare_reports_machine_only_items_as_removed() -> Result<()> {
    let offline = motor()?;
    let mut machine = offline.clone();
    machine.tags.insert("OLD".into(), "M30.0".into());
    machine.st = Some("Old := TRUE;".into());
    machine.pous.push(Pou::new(
        "Old",
        PouKind::Function,
        PouBody::St("Old := TRUE;".into()),
    ));
    machine.scenarios[0].description.push_str(" (máquina)");

    let diff = compare_projects(&offline, &machine);
    let find = |section: ProjectSection, kind: DiffKind, item: &str| {
        diff.entries()
            .iter()
            .find(|entry| entry.section == section && entry.kind == kind && entry.item == item)
    };
    let tag = find(ProjectSection::Tags, DiffKind::Removed, "OLD").ok_or("missing removed tag")?;
    assert!(tag.description.contains("removida"));
    assert!(find(ProjectSection::St, DiffKind::Removed, "st").is_some());
    assert!(find(ProjectSection::Pous, DiffKind::Removed, "Old").is_some());
    assert!(
        find(
            ProjectSection::Scenarios,
            DiffKind::Changed,
            "Partida direta"
        )
        .is_some()
    );
    Ok(())
}

#[test]
fn download_requires_stop_replaces_machine_project_and_records_diagnostics() -> Result<()> {
    let (project, mut sim) = rig()?;
    let start = sim.profile.address("I0.0")?;
    let lamp0 = sim.profile.address("Q0.0")?;
    let lamp1 = sim.profile.address("Q0.1")?;
    let mut updated = project.clone();
    updated.program = "NO(START) COIL(LAMP1)".parse()?;

    sim.mode(Mode::Run)?;
    sim.tick(false)?;
    let refused = sim
        .download(&updated)
        .err()
        .ok_or("download must be refused in RUN")?;
    assert!(refused.to_string().contains("Download recusado"));
    assert_eq!(sim.plc.mode(), Mode::Run);
    assert_eq!(
        sim.diagnostics().latest().map(|event| event.code),
        Some(DiagnosticCode::DownloadRefused)
    );
    assert_eq!(sim.machine_project().program, project.program);

    sim.force(start, Some(Value::Bool(true)))?;
    sim.mode(Mode::Stop)?;
    let mut invalid = project.clone();
    invalid.wiring.remove("start");
    let invalid_error = sim
        .download(&invalid)
        .err()
        .ok_or("invalid download must fail")?;
    assert!(
        invalid_error.to_string().contains("start"),
        "{invalid_error}"
    );
    assert_eq!(
        sim.diagnostics().latest().map(|event| event.code),
        Some(DiagnosticCode::DownloadRefused)
    );
    assert_eq!(sim.force_table_len(), 1);
    assert_eq!(sim.machine_project().program, project.program);

    sim.download(&updated)?;
    assert_eq!(sim.plc.mode(), Mode::Stop);
    assert_eq!(sim.plc.clock.scans, 0);
    assert_eq!(sim.force_table_len(), 0);
    assert_eq!(sim.plc.memory.forced(start), None);
    assert_eq!(sim.machine_project().program, updated.program);
    let latest = sim
        .diagnostics()
        .latest()
        .cloned()
        .ok_or("missing diagnostic")?;
    assert_eq!(latest.code, DiagnosticCode::DownloadAccepted);
    assert!(latest.message.contains("baixado"));
    assert_eq!(sim.upload().program, updated.program);
    assert!(sim.compare_with_machine(&updated).is_empty());

    sim.mode(Mode::Run)?;
    sim.force(start, Some(Value::Bool(true)))?;
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.image(lamp1)?, Value::Bool(true));
    assert_eq!(sim.plc.memory.image(lamp0)?, Value::Bool(false));

    // Downloading in PROGRAM keeps the controller in PROGRAM.
    sim.mode(Mode::Program)?;
    let mut next = updated.clone();
    next.program = project.program.clone();
    sim.download(&next)?;
    assert_eq!(sim.plc.mode(), Mode::Program);
    assert_eq!(sim.machine_project().program, project.program);
    Ok(())
}

#[test]
fn hot_swap_refreshes_machine_program_for_compare_and_upload() -> Result<()> {
    let (project, mut sim) = rig()?;
    let mut updated = project.clone();
    updated.program = "NO(START) COIL(LAMP1)".parse()?;
    sim.mode(Mode::Run)?;
    sim.tick(false)?;
    assert!(!compare_projects(&updated, sim.machine_project()).is_empty());
    sim.hot_swap(&updated)?;
    assert!(sim.compare_with_machine(&updated).is_empty());
    assert_eq!(sim.machine_project().program, updated.program);
    assert_eq!(sim.upload().program, updated.program);
    assert_eq!(sim.machine_project().profile, updated.profile);
    Ok(())
}
