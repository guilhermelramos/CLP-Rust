//! Alarm objects: configuration, activation, acknowledgment and history.
use clp_core::{Address, Mode, ProcessImage, Value};
use clp_profiles::Profile;
use clp_scenario::{
    Action, AlarmConfig, AlarmEventKind, AlarmPriority, Assertion, AssertionKind,
    CLPSIM_FORMAT_VERSION, CLPSIM_FORMAT_VERSION_V3, DiagnosticCode, DiffKind, Event, LESSONS,
    Project, ProjectSection, Recipe, Scalar, Scenario, Simulation, compare_projects, verify,
};
use std::error::Error;
use std::path::Path;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn alarm(name: &str, message: &str, priority: AlarmPriority, tag: &str) -> AlarmConfig {
    AlarmConfig {
        name: name.into(),
        message: message.into(),
        priority,
        tag: tag.into(),
    }
}

fn motor(alarms: Vec<AlarmConfig>) -> Result<Project> {
    let lesson = LESSONS
        .iter()
        .find(|lesson| lesson.id == "motor")
        .ok_or("missing motor lesson")?;
    let mut project = lesson.project()?;
    project.tags.insert("FALHA_A".into(), "M20.0".into());
    project.tags.insert("FALHA_B".into(), "M20.1".into());
    project.tags.insert("FALHA_C".into(), "M20.2".into());
    project.tags.insert("CONTADOR".into(), "MW30".into());
    project.alarms = alarms;
    Ok(project)
}

fn write_bit(sim: &mut Simulation, address: Address, value: bool) -> Result<()> {
    sim.plc.memory.write(address, Value::Bool(value))?;
    Ok(())
}

#[test]
fn alarm_lifecycle_activates_acknowledges_and_clears() -> Result<()> {
    let project = motor(vec![alarm(
        "Sobrecarga",
        "Motor em sobrecarga",
        AlarmPriority::High,
        "FALHA_A",
    )])?;
    let mut sim = Simulation::new(&project)?;
    let tag = sim.profile.address("M20.0")?;
    sim.mode(Mode::Run)?;
    let initial = sim.alarm_snapshot();
    assert_eq!(initial.rows.len(), 1);
    assert_eq!(initial.active_count(), 0);
    assert_eq!(initial.unacknowledged_count(), 0);
    assert_eq!(initial.highest_pending(), None);
    assert!(initial.history.is_empty());
    assert_eq!(
        initial.history_capacity,
        clp_scenario::ALARM_HISTORY_CAPACITY
    );
    let row = &initial.rows[0];
    assert_eq!(row.name, "Sobrecarga");
    assert_eq!(row.message, "Motor em sobrecarga");
    assert_eq!(row.priority, AlarmPriority::High);
    assert_eq!(row.tag, "FALHA_A");
    assert!(!row.active && !row.unacknowledged);
    assert_eq!(row.state_label(), "Normal");
    assert_eq!(row.activated_at_ms, None);
    assert_eq!(row.acknowledged_at_ms, None);

    write_bit(&mut sim, tag, true)?;
    sim.tick(false)?;
    let active = sim.alarm_snapshot();
    assert_eq!(active.active_count(), 1);
    assert_eq!(active.unacknowledged_count(), 1);
    assert_eq!(active.pending_count(), 1);
    assert_eq!(active.highest_pending(), Some(AlarmPriority::High));
    let row = &active.rows[0];
    assert!(row.active && row.unacknowledged);
    assert_eq!(row.state_label(), "Ativo");
    assert_eq!(row.activated_at_ms, Some(sim.plc.clock.now_ms));
    assert_eq!(row.acknowledged_at_ms, None);
    assert_eq!(active.history.len(), 1);
    let event = &active.history[0];
    assert_eq!(event.kind, AlarmEventKind::Activated);
    assert_eq!(event.alarm, "Sobrecarga");
    assert_eq!(event.message, "Motor em sobrecarga");
    assert_eq!(event.priority, AlarmPriority::High);
    assert_eq!(event.clock, sim.plc.clock);
    assert_eq!(
        event.description(),
        "Ativado · Alta — Sobrecarga: Motor em sobrecarga"
    );
    let latest = sim
        .diagnostics()
        .latest()
        .cloned()
        .ok_or("missing diagnostic")?;
    assert_eq!(latest.code, DiagnosticCode::AlarmActivated);
    assert_eq!(latest.class, clp_scenario::DiagnosticClass::Warning);
    assert!(latest.message.contains("Sobrecarga"));
    assert!(latest.message.contains("ativado"));

    // Repeating the same condition does not duplicate history.
    sim.tick(false)?;
    assert_eq!(sim.alarm_history().len(), 1);

    // Acknowledge: active condition remains, pending flag clears.
    assert!(sim.ack_alarm("Sobrecarga")?);
    let acked = sim.alarm_snapshot();
    assert_eq!(acked.active_count(), 1);
    assert_eq!(acked.unacknowledged_count(), 0);
    let row = &acked.rows[0];
    assert!(row.active && !row.unacknowledged);
    assert_eq!(row.state_label(), "Ativo · reconhecido");
    assert_eq!(row.acknowledged_at_ms, Some(sim.plc.clock.now_ms));
    assert_eq!(acked.history.len(), 2);
    assert_eq!(acked.history[1].kind, AlarmEventKind::Acknowledged);
    let latest = sim
        .diagnostics()
        .latest()
        .cloned()
        .ok_or("missing diagnostic")?;
    assert_eq!(latest.code, DiagnosticCode::AlarmAcknowledged);
    assert_eq!(latest.class, clp_scenario::DiagnosticClass::Info);
    assert!(latest.message.contains("Sobrecarga"));
    assert!(!sim.ack_alarm("Sobrecarga")?);
    assert_eq!(sim.alarm_history().len(), 2);
    assert!(sim.ack_alarm("Inexistente").is_err());

    // Condition returns to normal: the alarm clears and no longer pends.
    write_bit(&mut sim, tag, false)?;
    sim.tick(false)?;
    let cleared = sim.alarm_snapshot();
    assert_eq!(cleared.active_count(), 0);
    assert_eq!(cleared.unacknowledged_count(), 0);
    assert_eq!(cleared.highest_pending(), None);
    let row = &cleared.rows[0];
    assert!(!row.active && !row.unacknowledged);
    assert_eq!(row.state_label(), "Normal");
    assert_eq!(cleared.history.len(), 3);
    assert_eq!(cleared.history[2].kind, AlarmEventKind::Cleared);
    assert_eq!(
        cleared.history[2].description(),
        "Normalizado · Alta — Sobrecarga: Motor em sobrecarga"
    );
    let latest = sim
        .diagnostics()
        .latest()
        .cloned()
        .ok_or("missing diagnostic")?;
    assert_eq!(latest.code, DiagnosticCode::AlarmCleared);
    assert!(latest.message.contains("normalizado"));
    Ok(())
}

#[test]
fn alarm_cleared_before_ack_stays_pending_and_new_edge_rearms() -> Result<()> {
    let project = motor(vec![alarm(
        "Porta aberta",
        "Proteção da porta acionada",
        AlarmPriority::Medium,
        "FALHA_B",
    )])?;
    let mut sim = Simulation::new(&project)?;
    let tag = sim.profile.address("M20.1")?;
    sim.mode(Mode::Run)?;

    write_bit(&mut sim, tag, true)?;
    sim.tick(false)?;
    write_bit(&mut sim, tag, false)?;
    sim.tick(false)?;
    let pending = sim.alarm_snapshot();
    let row = &pending.rows[0];
    assert!(!row.active && row.unacknowledged);
    assert_eq!(row.state_label(), "Pendente · normalizado");
    assert_eq!(pending.pending_count(), 1);
    assert_eq!(pending.unacknowledged_count(), 1);
    assert_eq!(pending.active_count(), 0);
    let kinds: Vec<_> = pending.history.iter().map(|event| event.kind).collect();
    assert_eq!(
        kinds,
        vec![AlarmEventKind::Activated, AlarmEventKind::Cleared]
    );

    // A new rising edge before acknowledgment records the new occurrence and keeps it pending.
    write_bit(&mut sim, tag, true)?;
    sim.tick(false)?;
    let reactivated = sim.alarm_snapshot();
    assert!(reactivated.rows[0].active && reactivated.rows[0].unacknowledged);
    let kinds: Vec<_> = reactivated.history.iter().map(|event| event.kind).collect();
    assert_eq!(
        kinds,
        vec![
            AlarmEventKind::Activated,
            AlarmEventKind::Cleared,
            AlarmEventKind::Activated
        ]
    );

    assert!(sim.ack_alarm("Porta aberta")?);
    let acked = sim.alarm_snapshot();
    assert!(acked.rows[0].active && !acked.rows[0].unacknowledged);
    assert_eq!(
        acked.history.last().map(|event| event.kind),
        Some(AlarmEventKind::Acknowledged)
    );

    write_bit(&mut sim, tag, false)?;
    sim.tick(false)?;
    let normal = sim.alarms();
    assert!(!normal[0].active && !normal[0].unacknowledged);
    assert_eq!(sim.alarm_history().len(), 5);
    Ok(())
}

#[test]
fn alarm_priorities_and_ack_all_report_pending_counts() -> Result<()> {
    let project = motor(vec![
        alarm("Baixa", "Aviso leve", AlarmPriority::Low, "FALHA_A"),
        alarm("Crítica", "Risco grave", AlarmPriority::Critical, "FALHA_B"),
        alarm("Média", "Atenção", AlarmPriority::Medium, "FALHA_C"),
    ])?;
    let mut sim = Simulation::new(&project)?;
    let a = sim.profile.address("M20.0")?;
    let b = sim.profile.address("M20.1")?;
    let c = sim.profile.address("M20.2")?;
    sim.mode(Mode::Run)?;
    write_bit(&mut sim, a, true)?;
    write_bit(&mut sim, b, true)?;
    sim.tick(false)?;

    let snapshot = sim.alarm_snapshot();
    assert_eq!(snapshot.active_count(), 2);
    assert_eq!(snapshot.unacknowledged_count(), 2);
    assert_eq!(snapshot.highest_pending(), Some(AlarmPriority::Critical));
    assert_eq!(snapshot.rows[0].state_label(), "Ativo");
    assert_eq!(snapshot.rows[1].state_label(), "Ativo");
    assert_eq!(snapshot.rows[2].state_label(), "Normal");
    assert_eq!(
        AlarmPriority::ALL.map(AlarmPriority::label),
        ["Baixa", "Média", "Alta", "Crítica"]
    );
    assert_eq!(AlarmPriority::default(), AlarmPriority::Medium);
    assert_eq!(AlarmPriority::Critical.as_str(), "critical");

    assert_eq!(sim.ack_all_alarms(), 2);
    assert_eq!(sim.alarm_snapshot().unacknowledged_count(), 0);
    assert_eq!(sim.alarm_history().len(), 4);
    let acknowledged: Vec<_> = sim
        .alarm_history()
        .into_iter()
        .filter(|event| event.kind == AlarmEventKind::Acknowledged)
        .map(|event| event.alarm)
        .collect();
    assert_eq!(acknowledged, vec!["Baixa", "Crítica"]);
    assert_eq!(sim.ack_all_alarms(), 0);
    assert_eq!(sim.alarm_history().len(), 4);

    // Acknowledged alarms remain active until the condition clears.
    assert_eq!(sim.alarm_snapshot().active_count(), 2);
    assert_eq!(
        sim.alarm_snapshot().highest_pending(),
        Some(AlarmPriority::Critical)
    );
    write_bit(&mut sim, a, false)?;
    write_bit(&mut sim, b, false)?;
    write_bit(&mut sim, c, true)?;
    sim.tick(false)?;
    let snapshot = sim.alarm_snapshot();
    assert_eq!(snapshot.highest_pending(), Some(AlarmPriority::Medium));
    assert_eq!(snapshot.unacknowledged_count(), 1);
    assert_eq!(sim.ack_all_alarms(), 1);
    Ok(())
}

#[test]
fn invalid_alarm_configs_are_rejected_by_simulation_and_project_load() -> Result<()> {
    let cases: Vec<(&str, Vec<AlarmConfig>)> = vec![
        (
            "sem nome",
            vec![alarm("  ", "x", AlarmPriority::Low, "FALHA_A")],
        ),
        (
            "duplicado",
            vec![
                alarm("Igual", "um", AlarmPriority::Low, "FALHA_A"),
                alarm("Igual", "dois", AlarmPriority::High, "FALHA_B"),
            ],
        ),
        (
            "sem mensagem",
            vec![alarm("Vazio", " ", AlarmPriority::Low, "FALHA_A")],
        ),
        (
            "sem tag",
            vec![alarm("SemTag", "x", AlarmPriority::Low, " ")],
        ),
        (
            "NAO_EXISTE",
            vec![alarm("Desconhecido", "x", AlarmPriority::Low, "NAO_EXISTE")],
        ),
        (
            "não é booleana",
            vec![alarm("Inteiro", "x", AlarmPriority::Low, "CONTADOR")],
        ),
    ];
    for (needle, alarms) in cases {
        let project = motor(alarms)?;
        let error = match Simulation::new(&project) {
            Ok(_) => return Err(format!("invalid alarm list accepted: {needle}").into()),
            Err(error) => error.to_string(),
        };
        assert!(error.contains(needle), "expected {needle:?} in {error:?}");
        let ron = project.to_ron()?;
        assert!(Project::parse_ron(&ron).is_err(), "{needle}");
    }
    Ok(())
}

#[test]
fn alarms_roundtrip_convert_and_follow_tag_renames() -> Result<()> {
    let mut project = motor(vec![alarm(
        "Sobrecarga",
        "Motor em sobrecarga",
        AlarmPriority::High,
        "FALHA_A",
    )])?;
    let ron = project.to_ron()?;
    assert!(ron.contains("alarms"));
    assert!(ron.contains("FALHA_A"));
    let parsed = Project::parse_ron(&ron)?;
    assert_eq!(parsed.alarms, project.alarms);
    let clpsim = project.to_clpsim()?;
    let parsed = Project::parse_clpsim(&clpsim)?;
    assert_eq!(parsed.alarms, project.alarms);

    project.rename_tag("FALHA_A", "FALHA_Z")?;
    assert_eq!(project.alarms[0].tag, "FALHA_Z");
    assert!(project.tags.contains_key("FALHA_Z"));
    Simulation::new(&project)?;

    let converted = project.converted(Profile::builtin("iec")?)?;
    assert_eq!(converted.alarms[0].tag, "FALHA_Z");
    let sim = Simulation::new(&converted)?;
    assert_eq!(sim.alarms().len(), 1);
    assert_eq!(sim.alarms()[0].tag, "FALHA_Z");

    // Direct profile addresses in alarm tags follow the same conversion as wiring.
    let mut direct = motor(vec![alarm(
        "Direto",
        "Endereço direto",
        AlarmPriority::Low,
        "M20.0",
    )])?;
    direct.rename_tag("FALHA_A", "FALHA_Z")?;
    let converted = direct.converted(Profile::builtin("iec")?)?;
    Simulation::new(&converted)?;
    let sim = Simulation::new(&converted)?;
    assert_eq!(sim.alarms()[0].name, "Direto");
    Ok(())
}

#[test]
fn alarm_restart_resets_state_and_download_or_hot_swap_replace_config() -> Result<()> {
    let project = motor(vec![alarm(
        "Sobrecarga",
        "Motor em sobrecarga",
        AlarmPriority::High,
        "FALHA_A",
    )])?;
    let mut sim = Simulation::new(&project)?;
    let tag = sim.profile.address("M20.0")?;
    sim.mode(Mode::Run)?;
    write_bit(&mut sim, tag, true)?;
    sim.tick(false)?;
    assert_eq!(sim.alarm_snapshot().unacknowledged_count(), 1);
    assert_eq!(sim.alarm_history().len(), 1);

    sim.restart(false)?;
    let restarted = sim.alarm_snapshot();
    assert_eq!(restarted.active_count(), 0);
    assert_eq!(restarted.unacknowledged_count(), 0);
    assert_eq!(restarted.rows[0].activated_at_ms, None);
    assert_eq!(restarted.rows[0].acknowledged_at_ms, None);
    assert_eq!(restarted.history.len(), 1);

    // The alarm activates again from the reset state.
    sim.mode(Mode::Run)?;
    write_bit(&mut sim, tag, true)?;
    sim.tick(false)?;
    assert_eq!(sim.alarm_snapshot().active_count(), 1);
    assert_eq!(sim.alarm_history().len(), 2);
    sim.clear_alarm_history();
    assert!(sim.alarm_history().is_empty());
    assert_eq!(sim.alarm_snapshot().active_count(), 1);

    let mut changed = project.clone();
    changed
        .alarms
        .push(alarm("Nova", "Outro ponto", AlarmPriority::Low, "FALHA_B"));
    let error = match sim.hot_swap(&changed) {
        Ok(()) => return Err("hot-swap accepted an alarm list change".into()),
        Err(error) => error.to_string(),
    };
    assert!(error.contains("lista de alarmes"), "{error}");
    assert_eq!(sim.alarms().len(), 1);
    assert_eq!(sim.alarm_snapshot().active_count(), 1);

    sim.mode(Mode::Stop)?;
    sim.download(&changed)?;
    assert_eq!(sim.alarms().len(), 2);
    assert!(sim.alarm_history().is_empty());
    assert_eq!(sim.alarm_snapshot().active_count(), 0);
    assert_eq!(sim.alarm_snapshot().unacknowledged_count(), 0);
    Ok(())
}

#[test]
fn hot_swap_refuses_moving_retyping_or_removing_alarm_tags() -> Result<()> {
    let project = motor(vec![alarm(
        "Sobrecarga",
        "Motor em sobrecarga",
        AlarmPriority::High,
        "FALHA_A",
    )])?;
    let mut sim = Simulation::new(&project)?;
    let old_tag = sim.profile.address("M20.0")?;
    let moved_tag = sim.profile.address("M20.2")?;
    sim.mode(Mode::Run)?;
    write_bit(&mut sim, old_tag, true)?;
    sim.tick(false)?;
    assert_eq!(sim.alarm_snapshot().unacknowledged_count(), 1);

    // Moving the tag symbol to another bit is refused: the alarm keeps
    // reading the address it was bound to, so the running state stays coherent.
    let mut moved = project.clone();
    moved.tags.insert("FALHA_A".into(), "M20.2".into());
    let error = match sim.hot_swap(&moved) {
        Ok(()) => return Err("hot-swap accepted moving an alarm tag".into()),
        Err(error) => error.to_string(),
    };
    assert!(error.contains("FALHA_A"), "{error}");
    assert_eq!(sim.alarm_snapshot().active_count(), 1);
    assert_eq!(sim.alarm_snapshot().unacknowledged_count(), 1);
    write_bit(&mut sim, old_tag, false)?;
    write_bit(&mut sim, moved_tag, true)?;
    sim.tick(false)?;
    assert_eq!(sim.alarm_snapshot().active_count(), 0);
    assert_eq!(
        sim.alarm_history().last().map(|event| event.kind),
        Some(AlarmEventKind::Cleared)
    );

    // Turning the tag non-boolean is refused as an invalid alarm project.
    let mut non_bool = project.clone();
    non_bool.tags.insert("FALHA_A".into(), "MW30".into());
    let error = match sim.hot_swap(&non_bool) {
        Ok(()) => return Err("hot-swap accepted a non-boolean alarm tag".into()),
        Err(error) => error.to_string(),
    };
    assert!(error.contains("booleana"), "{error}");
    assert!(error.contains("FALHA_A"), "{error}");

    // Removing the tag used by an alarm is refused instead of leaving the
    // editor project unloadable on the next parse.
    let mut removed = project.clone();
    removed.tags.remove("FALHA_A");
    let error = match sim.hot_swap(&removed) {
        Ok(()) => return Err("hot-swap accepted removing an alarm tag".into()),
        Err(error) => error.to_string(),
    };
    assert!(error.contains("FALHA_A"), "{error}");
    assert_eq!(sim.alarms()[0].tag, "FALHA_A");
    assert_eq!(
        clp_ladder::resolve_typed(&sim.profile, &sim.tags, &sim.udts, "FALHA_A")?,
        old_tag
    );
    Ok(())
}

#[test]
fn alarms_roundtrip_in_clpsim_v4_and_v3_loads_with_recipes_only() -> Result<()> {
    let mut project = Project::free("Alarmes v4", "siemens")?;
    project.tags.insert("FALHA".into(), "M20.0".into());
    project.tags.insert("SETPOINT".into(), "MW0".into());
    project.alarms = vec![alarm(
        "Sobrecarga",
        "Motor em sobrecarga",
        AlarmPriority::Critical,
        "FALHA",
    )];
    project.upsert_recipe(Recipe::new("Lote A", "free").with_parameter("SETPOINT", "40"))?;

    let text = project.to_clpsim()?;
    assert!(text.contains(&format!("format_version: {CLPSIM_FORMAT_VERSION}")));
    assert!(text.contains("alarms:"));
    assert!(text.contains("Sobrecarga"));
    assert!(text.contains("recipes:"));
    let reparsed = Project::parse_clpsim(&text)?;
    assert_eq!(reparsed, project);
    assert_eq!(reparsed.alarms.len(), 1);
    assert_eq!(reparsed.alarms[0].priority, AlarmPriority::Critical);

    // Version 3 files carry recipes but no alarm objects: they still load and resave as v4.
    let mut v3_project = project.clone();
    v3_project.alarms.clear();
    let v3_text = v3_project.to_clpsim()?.replacen(
        &format!("format_version: {CLPSIM_FORMAT_VERSION}"),
        &format!("format_version: {CLPSIM_FORMAT_VERSION_V3}"),
        1,
    );
    assert!(!v3_text.contains("alarms:"));
    let migrated = Project::parse_clpsim(&v3_text)?;
    assert_eq!(migrated, v3_project);
    assert!(migrated.alarms.is_empty());
    assert_eq!(migrated.recipes.len(), 1);
    assert!(
        migrated
            .to_clpsim()?
            .contains(&format!("format_version: {CLPSIM_FORMAT_VERSION}"))
    );

    // Clean projects omit the optional alarm list in both serializations.
    let clean = Project::free("Sem alarmes", "siemens")?;
    assert!(!clean.to_clpsim()?.contains("alarms:"));
    assert!(!clean.to_ron()?.contains("alarms:"));
    Ok(())
}

#[test]
fn online_compare_reports_alarm_object_changes() -> Result<()> {
    let machine = motor(vec![alarm(
        "Sobrecarga",
        "Motor em sobrecarga",
        AlarmPriority::High,
        "FALHA_A",
    )])?;
    let mut offline = machine.clone();
    offline.alarms[0].priority = AlarmPriority::Low;
    offline.alarms[0].message = "Texto novo".into();
    offline.alarms.push(alarm(
        "Nova",
        "Outro ponto",
        AlarmPriority::Critical,
        "FALHA_B",
    ));
    let diff = compare_projects(&offline, &machine);
    let find = |kind: DiffKind, item: &str| {
        diff.entries().iter().find(|entry| {
            entry.section == ProjectSection::Alarms && entry.kind == kind && entry.item == item
        })
    };
    let changed = find(DiffKind::Changed, "Sobrecarga").ok_or("missing changed alarm")?;
    assert_eq!(changed.description, "Alarme 'Sobrecarga' alterado");
    let added = find(DiffKind::Added, "Nova").ok_or("missing added alarm")?;
    assert_eq!(added.description, "Alarme 'Nova' adicionado");
    assert_eq!(ProjectSection::Alarms.label(), "Alarmes");
    assert_eq!(ProjectSection::Alarms.to_string(), "Alarmes");

    let mut removed = machine.clone();
    removed.alarms.clear();
    let removed = compare_projects(&removed, &machine);
    assert!(removed.entries().iter().any(|entry| {
        entry.section == ProjectSection::Alarms
            && entry.kind == DiffKind::Removed
            && entry.item == "Sobrecarga"
            && entry.description == "Alarme 'Sobrecarga' removido"
    }));
    Ok(())
}

fn assertion(kind: AssertionKind, at_ms: Option<u64>, expr: &str) -> Assertion {
    Assertion {
        kind,
        at_ms,
        expr: expr.into(),
        message: String::new(),
        hints: Vec::new(),
    }
}

#[test]
fn example_alarm_scenario_acknowledges_and_reports_final_state() -> Result<()> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/scenarios/alarmes.toml");
    let project = Project::load(&path)?;
    assert_eq!(project.alarms.len(), 2);
    assert!(project.scenario()?.alarms.is_empty());
    assert_eq!(project.alarms[0].name, "Sobrecarga");
    assert_eq!(project.alarms[1].name, "Falha no painel");
    let report = verify(&project)?;
    assert!(report.passed(), "{:#?}", report.checks);
    assert_eq!(report.checks.len(), 4);
    assert_eq!(report.alarms.rows.len(), 2);
    assert_eq!(report.alarms.active_count(), 0);
    assert_eq!(report.alarms.unacknowledged_count(), 0);
    assert_eq!(report.alarms.pending_count(), 0);
    assert_eq!(report.alarms.history.len(), 6);
    let kinds: Vec<AlarmEventKind> = report
        .alarms
        .history
        .iter()
        .map(|event| event.kind)
        .collect();
    assert_eq!(
        kinds,
        [
            AlarmEventKind::Activated,
            AlarmEventKind::Activated,
            AlarmEventKind::Acknowledged,
            AlarmEventKind::Acknowledged,
            AlarmEventKind::Cleared,
            AlarmEventKind::Cleared,
        ]
    );
    assert_eq!(report.alarms.history[2].alarm, "Sobrecarga");
    assert_eq!(report.alarms.history[3].alarm, "Falha no painel");
    Ok(())
}

#[test]
fn scenario_runner_accepts_ack_ack_all_and_alarm_assertions() -> Result<()> {
    let mut project = motor(vec![alarm(
        "Sobrecarga",
        "Motor em sobrecarga",
        AlarmPriority::High,
        "FALHA_A",
    )])?;
    project.scenarios[0].duration_ms = 350;
    project.scenarios[0].events = vec![
        Event {
            at_ms: 10,
            action: Action::Set,
            target: "FALHA_A".into(),
            value: Some(Scalar::Boolean(true)),
            fault: None,
        },
        Event {
            at_ms: 80,
            action: Action::Set,
            target: "FALHA_A".into(),
            value: Some(Scalar::Boolean(false)),
            fault: None,
        },
        Event {
            at_ms: 120,
            action: Action::Ack,
            target: "Sobrecarga".into(),
            value: None,
            fault: None,
        },
        Event {
            at_ms: 180,
            action: Action::Set,
            target: "FALHA_A".into(),
            value: Some(Scalar::Boolean(true)),
            fault: None,
        },
        Event {
            at_ms: 220,
            action: Action::AckAll,
            target: String::new(),
            value: None,
            fault: None,
        },
        Event {
            at_ms: 280,
            action: Action::Set,
            target: "FALHA_A".into(),
            value: Some(Scalar::Boolean(false)),
            fault: None,
        },
    ];
    project.scenarios[0].assertions = vec![
        assertion(
            AssertionKind::At,
            Some(50),
            r#"alarm["Sobrecarga"].active && alarm["Sobrecarga"].unacknowledged && alarms.active == 1 && alarms.unacknowledged == 1 && alarms.pending == 1 && alarms.history == 1"#,
        ),
        assertion(
            AssertionKind::At,
            Some(100),
            r#"!alarm["Sobrecarga"].active && alarm["Sobrecarga"].unacknowledged && alarm["Sobrecarga"].pending && alarms.active == 0 && alarms.unacknowledged == 1 && alarms.pending == 1 && alarms.history == 2"#,
        ),
        assertion(
            AssertionKind::At,
            Some(140),
            r#"!alarm["Sobrecarga"].active && !alarm["Sobrecarga"].unacknowledged && !alarm["Sobrecarga"].pending && alarms.unacknowledged == 0 && alarms.pending == 0 && alarm["Sobrecarga"].history == 3"#,
        ),
        assertion(
            AssertionKind::At,
            Some(200),
            r#"alarm["Sobrecarga"].active && alarm["Sobrecarga"].unacknowledged && alarms.pending == 1 && alarms.history == 4"#,
        ),
        assertion(
            AssertionKind::At,
            Some(250),
            r#"alarm["Sobrecarga"].active && !alarm["Sobrecarga"].unacknowledged && alarm["Sobrecarga"].pending && alarms.unacknowledged == 0 && alarms.pending == 1 && alarms.history == 5"#,
        ),
        assertion(
            AssertionKind::At,
            Some(320),
            r#"!alarm["Sobrecarga"].active && !alarm["Sobrecarga"].pending && alarms.unacknowledged == 0 && alarms.pending == 0 && alarms.history == 6 && alarm["Sobrecarga"].history == 6"#,
        ),
    ];
    let report = verify(&project)?;
    assert!(report.passed(), "{:#?}", report.checks);
    assert_eq!(report.alarms.history.len(), 6);

    // The editor's validator rejects a missing alarm without mutating the simulation.
    let mut sim = Simulation::new(&project)?;
    let missing = Event {
        at_ms: 10,
        action: Action::Ack,
        target: "Inexistente".into(),
        value: None,
        fault: None,
    };
    let error = sim
        .validate_event(&missing)
        .err()
        .ok_or("missing alarm accepted")?;
    assert!(error.to_string().contains("não existe"), "{error}");
    assert!(sim.event(&missing).is_err());
    let ack_all = Event {
        at_ms: 10,
        action: Action::AckAll,
        target: String::new(),
        value: None,
        fault: None,
    };
    assert!(ack_all.validate(100).is_ok());
    assert!(sim.validate_event(&ack_all).is_ok());
    assert!(sim.event(&ack_all).is_ok());
    Ok(())
}

#[test]
fn ack_all_rejects_non_empty_target() -> Result<()> {
    let project = motor(vec![alarm(
        "Sobrecarga",
        "Motor em sobrecarga",
        AlarmPriority::High,
        "FALHA_A",
    )])?;
    for target in ["Sobrecarga", "   "] {
        let event = Event {
            at_ms: 10,
            action: Action::AckAll,
            target: target.into(),
            value: None,
            fault: None,
        };
        let error = event
            .validate(100)
            .err()
            .ok_or("ack_all with target accepted")?;
        assert!(error.to_string().contains("não aceita target"), "{error}");
        let mut sim = Simulation::new(&project)?;
        let error = sim
            .validate_event(&event)
            .err()
            .ok_or("validate_event accepted ack_all with target")?;
        assert!(error.to_string().contains("não aceita target"), "{error}");
        assert!(sim.event(&event).is_err());
    }

    let mut scenario = project.scenarios[0].clone();
    scenario.events = vec![Event {
        at_ms: 10,
        action: Action::AckAll,
        target: String::new(),
        value: None,
        fault: None,
    }];
    let valid = scenario.to_toml()?;
    assert!(!valid.contains("target ="), "{valid}");
    assert!(Scenario::parse(&valid).is_ok());
    let invalid = valid.replace(
        "action = \"ack_all\"",
        "action = \"ack_all\"\ntarget = \"Sobrecarga\"",
    );
    let error = Scenario::parse(&invalid)
        .err()
        .ok_or("TOML ack_all with target accepted")?;
    assert!(error.to_string().contains("não aceita target"), "{error}");
    Ok(())
}

#[test]
fn alarm_assertions_require_existing_alarms_and_valid_fields() -> Result<()> {
    let mut project = motor(vec![alarm(
        "Porta aberta",
        "Proteção aberta",
        AlarmPriority::Medium,
        "FALHA_A",
    )])?;
    project.scenarios[0].duration_ms = 100;
    project.scenarios[0].events = vec![Event {
        at_ms: 10,
        action: Action::Set,
        target: "FALHA_A".into(),
        value: Some(Scalar::Boolean(true)),
        fault: None,
    }];
    project.scenarios[0].assertions = vec![assertion(
        AssertionKind::At,
        Some(50),
        r#"alarm["Porta aberta"].active && alarm["Porta aberta"].pending && alarms.pending == 1 && alarm["Porta aberta"].history == 1"#,
    )];
    let report = verify(&project)?;
    assert!(report.passed(), "{:#?}", report.checks);
    assert!(
        report.checks[0]
            .observed
            .iter()
            .any(|item| item == r#"alarm["Porta aberta"].active=true"#),
        "{:?}",
        report.checks[0].observed
    );

    for (expr, needle) in [
        (r#"alarm["Não existe"].active"#, "não existe"),
        ("alarms.total == 1", "Campo de alarme desconhecido"),
        (
            r#"alarm["Porta aberta"].normal"#,
            "Campo de alarme desconhecido",
        ),
        (r#"alarm["Porta aberta"#, "Aspas sem fechar"),
    ] {
        project.scenarios[0].assertions[0].expr = expr.into();
        let error = verify(&project)
            .err()
            .ok_or_else(|| format!("expressão aceita: {expr}"))?;
        assert!(error.to_string().contains(needle), "{expr}: {error}");
    }
    Ok(())
}

#[test]
fn alarm_events_and_probes_survive_toml_and_tag_renames() -> Result<()> {
    let scenario = Scenario::parse(
        r#"
name = "Alarmes TOML"
description = "Ida e volta"
profile = "iec"
plant = "motor"
program = "motor.ld"
seed = 1
duration_ms = 500

[wiring]
start = "%IX0.0"
stop = "%IX0.1"
thermal = "%IX0.2"
running = "%IX0.3"
permit = "%IX0.4"
main = "%QX0.0"

[tags]
FALHA_A = "%MX20.0"

[[alarms]]
name = "Porta aberta"
message = "Proteção aberta"
priority = "high"
tag = "FALHA_A"

[[events]]
at_ms = 10
action = "set"
target = "FALHA_A"
value = true

[[events]]
at_ms = 100
action = "ack"
target = "Porta aberta"

[[events]]
at_ms = 200
action = "ack_all"

[[assertions]]
kind = "at"
at_ms = 50
expr = 'alarm["Porta aberta"].active && alarms.active == 1'
"#,
    )?;
    let toml = scenario.to_toml()?;
    assert!(toml.contains("action = \"ack\""));
    assert!(toml.contains("action = \"ack_all\""));
    assert!(toml.contains("[[alarms]]"));
    let ack_all = toml
        .split("action = \"ack_all\"")
        .nth(1)
        .and_then(|block| block.split("[[assertions]]").next())
        .ok_or("ack_all block missing")?;
    assert!(!ack_all.contains("target ="), "{toml}");
    assert!(!ack_all.contains("value ="), "{toml}");
    assert_eq!(Scenario::parse(&toml)?, scenario);

    let mut project = motor(vec![alarm(
        "Porta aberta",
        "Proteção aberta",
        AlarmPriority::High,
        "FALHA_A",
    )])?;
    project.scenarios[0].duration_ms = 150;
    project.scenarios[0].events = vec![
        Event {
            at_ms: 10,
            action: Action::Set,
            target: "FALHA_A".into(),
            value: Some(Scalar::Boolean(true)),
            fault: None,
        },
        Event {
            at_ms: 100,
            action: Action::Ack,
            target: "Porta aberta".into(),
            value: None,
            fault: None,
        },
    ];
    project.scenarios[0].assertions = vec![assertion(
        AssertionKind::At,
        Some(120),
        r#"alarm["Porta aberta"].active && FALHA_A"#,
    )];
    let converted = project.converted(Profile::builtin("mitsubishi")?)?;
    assert_eq!(converted.alarms[0].tag, "FALHA_A");
    assert_eq!(converted.scenario()?.events[1].action, Action::Ack);
    assert_eq!(converted.scenario()?.events[1].target, "Porta aberta");
    assert_eq!(
        converted.scenario()?.assertions[0].expr,
        r#"alarm["Porta aberta"].active && FALHA_A"#
    );
    let converted_report = verify(&converted)?;
    assert!(converted_report.passed(), "{:#?}", converted_report.checks);

    project.rename_tag("FALHA_A", "FALHA_X")?;
    assert_eq!(project.alarms[0].name, "Porta aberta");
    assert_eq!(project.alarms[0].tag, "FALHA_X");
    assert_eq!(project.scenarios[0].events[0].target, "FALHA_X");
    assert_eq!(project.scenarios[0].events[1].target, "Porta aberta");
    assert_eq!(
        project.scenarios[0].assertions[0].expr,
        r#"alarm["Porta aberta"].active && FALHA_X"#
    );
    let report = verify(&project)?;
    assert!(report.passed(), "{:#?}", report.checks);
    Ok(())
}
