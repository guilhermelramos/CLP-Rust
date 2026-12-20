//! Global force table: multiple points, time, reason and enable/disable.
use clp_core::{Address, Area, Mode, Value};
use clp_scenario::hunt::Hunt;
use clp_scenario::{
    Action, ContactForm, DiagnosticCode, Event, IoElement, IoKind, LESSONS, Project, Scalar,
    Simulation,
};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const START: IoKind = IoKind::Button {
    form: ContactForm::NormallyOpen,
    latching: false,
};

fn rig() -> Result<Simulation> {
    let mut project = Project::free("Tabela de forçamentos", "siemens")?;
    project.add_io(IoElement::new("start", START))?;
    project.add_io(IoElement::new("lamp0", IoKind::Lamp))?;
    project.add_io(IoElement::new("lamp1", IoKind::Lamp))?;
    project.program = "NO(START) COIL(LAMP0)\nNO(LAMP0) COIL(LAMP1)".parse()?;
    Ok(Simulation::new(&project)?)
}

#[test]
fn force_table_lists_all_points_with_time_and_reason() -> Result {
    let mut sim = rig()?;
    let input = sim.profile.address("I0.0")?;
    let lamp0 = sim.profile.address("Q0.0")?;
    let lamp1 = sim.profile.address("Q0.1")?;
    sim.mode(Mode::Run)?;
    sim.tick(false)?;
    let t1 = sim.plc.clock.now_ms;

    sim.force_with_reason(input, Some(Value::Bool(true)), "Sensor travado")?;
    sim.tick(false)?;
    let t2 = sim.plc.clock.now_ms;
    assert!(t2 > t1, "a scan must advance the virtual clock");
    sim.force(lamp0, Some(Value::Bool(true)))?;
    sim.force_with_reason(lamp1, Some(Value::Bool(false)), "Comissionamento")?;

    let rows = sim.force_table();
    assert_eq!(rows.len(), 3);
    assert_eq!(sim.force_table_len(), 3);
    assert_eq!(
        rows.iter().map(|row| row.address).collect::<Vec<_>>(),
        vec![input, lamp0, lamp1],
        "FORCE_AREAS then index order"
    );
    let first = sim.force_entry(input).ok_or("missing input row")?;
    assert_eq!(first.value, Value::Bool(true));
    assert!(first.enabled);
    assert_eq!(first.at_ms, t1);
    assert_eq!(first.reason, "Sensor travado");
    let second = sim.force_entry(lamp0).ok_or("missing lamp0 row")?;
    assert_eq!(second.reason, "Manual");
    assert_eq!(second.at_ms, t2);
    assert_eq!(
        sim.force_entry(lamp1).map(|row| row.reason.as_str()),
        Some("Comissionamento")
    );
    assert_eq!(
        sim.active_forces(),
        vec![
            (input, Value::Bool(true)),
            (lamp0, Value::Bool(true)),
            (lamp1, Value::Bool(false)),
        ]
    );

    // Updating an existing point keeps its row and can replace the reason.
    sim.set_force_reason(input, "Cabo solto")?;
    assert_eq!(
        sim.force_entry(input).map(|row| row.reason.as_str()),
        Some("Cabo solto")
    );
    sim.force_with_reason(input, Some(Value::Bool(false)), "")?;
    assert_eq!(
        sim.force_entry(input).map(|row| row.reason.as_str()),
        Some("Cabo solto"),
        "empty reason keeps the existing note"
    );
    assert_eq!(
        sim.force_entry(input).map(|row| row.value),
        Some(Value::Bool(false))
    );
    assert!(
        sim.set_force_reason(Address::new(Area::Output, 7), "x")
            .is_err()
    );
    Ok(())
}

#[test]
fn disable_enable_rows_and_all_controls_the_io_layer() -> Result {
    let mut sim = rig()?;
    let input = sim.profile.address("I0.0")?;
    let lamp0 = sim.profile.address("Q0.0")?;
    sim.mode(Mode::Run)?;
    sim.force_with_reason(input, Some(Value::Bool(true)), "Teste")?;
    sim.force_with_reason(lamp0, Some(Value::Bool(false)), "Teste")?;
    sim.tick(false)?;
    assert_eq!(sim.plant.signal("lamp0")?, Value::Bool(false));
    let before = sim.force_entry(input).ok_or("missing row")?.at_ms;

    // Disabling releases only that point; the row keeps its value and reason.
    sim.set_force_enabled(lamp0, false)?;
    assert_eq!(sim.forced_count(), 1);
    assert_eq!(sim.plc.memory.forced(lamp0), None);
    assert_eq!(sim.plc.memory.effective(lamp0)?, Value::Bool(true));
    sim.tick(false)?;
    assert_eq!(sim.plant.signal("lamp0")?, Value::Bool(true));
    let disabled = sim.force_entry(lamp0).ok_or("missing disabled row")?;
    assert!(!disabled.enabled);
    assert_eq!(disabled.value, Value::Bool(false));
    assert_eq!(disabled.reason, "Teste");
    assert_eq!(disabled.at_ms, before);
    sim.set_force_enabled(lamp0, true)?;
    let enabled_at = sim.plc.clock.now_ms;
    sim.tick(false)?;
    assert_eq!(sim.plant.signal("lamp0")?, Value::Bool(false));
    let row = sim.force_entry(lamp0).ok_or("missing row")?;
    assert!(row.enabled);
    assert_eq!(row.at_ms, enabled_at);
    assert_eq!(sim.plc.memory.forced(lamp0), Some(Value::Bool(false)));

    // Disable all suspends both without losing rows or values.
    sim.set_all_forces_enabled(false)?;
    assert_eq!(sim.forced_count(), 0);
    assert!(sim.force_table().iter().all(|row| !row.enabled));
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.effective(input)?, Value::Bool(false));
    assert_eq!(sim.plc.memory.field(lamp0)?, Value::Bool(false));
    sim.set_all_forces_enabled(true)?;
    assert_eq!(sim.forced_count(), 2);
    assert!(sim.force_table().iter().all(|row| row.enabled));
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.effective(lamp0)?, Value::Bool(false));
    assert_eq!(sim.plc.memory.field(lamp0)?, Value::Bool(false));
    assert_eq!(sim.plant.signal("lamp0")?, Value::Bool(false));

    // Clear removes active and disabled rows and reports the removed count.
    sim.set_force_enabled(input, false)?;
    sim.clear_forces()?;
    assert!(sim.force_table().is_empty());
    assert_eq!(sim.force_table_len(), 0);
    assert_eq!(sim.forced_count(), 0);
    assert_eq!(sim.plc.memory.forced(lamp0), None);
    sim.tick(false)?;
    assert_eq!(sim.plant.signal("lamp0")?, Value::Bool(false));
    assert_eq!(sim.plant.signal("lamp1")?, Value::Bool(false));
    let diagnostics = sim.diagnostics();
    let cleared = diagnostics
        .iter()
        .filter(|event| event.code == DiagnosticCode::ForcesCleared)
        .last()
        .ok_or("missing cleared diagnostic")?;
    assert!(
        cleared.message.contains("2 removido(s)"),
        "{}",
        cleared.message
    );
    Ok(())
}

#[test]
fn warm_restart_keeps_table_and_cold_restart_clears_it() -> Result {
    let mut sim = rig()?;
    let input = sim.profile.address("I0.0")?;
    let lamp0 = sim.profile.address("Q0.0")?;
    sim.force(input, Some(Value::Bool(true)))?;
    sim.force(lamp0, Some(Value::Bool(true)))?;
    sim.set_force_enabled(lamp0, false)?;

    sim.restart(false)?;
    assert_eq!(sim.force_table_len(), 2);
    assert_eq!(sim.plc.memory.forced(input), Some(Value::Bool(true)));
    assert_eq!(sim.plc.memory.forced(lamp0), None);
    let lamp_row = sim.force_entry(lamp0).ok_or("missing lamp row")?;
    assert!(!lamp_row.enabled);
    assert_eq!(lamp_row.value, Value::Bool(true));

    sim.restart(true)?;
    assert!(sim.force_table().is_empty());
    assert_eq!(sim.forced_count(), 0);
    assert_eq!(sim.plc.memory.forced(input), None);
    assert_eq!(sim.plc.memory.forced(lamp0), None);
    Ok(())
}

#[test]
fn scenario_events_and_fault_hunt_record_their_own_reason() -> Result {
    let mut sim = rig()?;
    let input = sim.profile.address("I0.0")?;
    let event = Event {
        at_ms: 0,
        action: Action::Force,
        target: "I0.0".into(),
        value: Some(Scalar::Boolean(true)),
        fault: None,
    };
    sim.mode(Mode::Run)?;
    sim.event(&event)?;
    let row = sim.force_entry(input).ok_or("missing scenario row")?;
    assert_eq!(row.reason, "Cenário");
    assert!(row.enabled);
    assert_eq!(row.value, Value::Bool(true));
    let release = Event {
        action: Action::Release,
        value: None,
        ..event
    };
    sim.event(&release)?;
    assert!(sim.force_table().is_empty());

    let lesson = LESSONS
        .iter()
        .find(|lesson| lesson.id == "motor")
        .ok_or("missing motor lesson")?;
    let mut hunt_sim = Simulation::new(&lesson.project()?)?;
    let mut hunt = Hunt::start(&mut hunt_sim, 7)?;
    let address = clp_core::Address::new(clp_core::Area::Input, 0);
    hunt.force(&mut hunt_sim, address, Some(Value::Bool(true)))?;
    let row = hunt_sim.force_entry(address).ok_or("missing hunt row")?;
    assert_eq!(row.reason, "Caça-falhas");
    assert!(row.enabled);
    Ok(())
}
