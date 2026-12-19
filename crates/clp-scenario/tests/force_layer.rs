//! F1: separate force layer, scan order, physical/effective queries and clear all.
use clp_core::{Mode, ProcessImage, Value};
use clp_scenario::{ContactForm, IoElement, IoKind, Project, Simulation};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const START: IoKind = IoKind::Button {
    form: ContactForm::NormallyOpen,
    latching: false,
};

fn rig() -> Result<Simulation> {
    let mut project = Project::free("Força em camadas", "siemens")?;
    project.add_io(IoElement::new("start", START))?;
    project.add_io(IoElement::new("lamp0", IoKind::Lamp))?;
    project.add_io(IoElement::new("lamp1", IoKind::Lamp))?;
    project.program = "NO(START) COIL(LAMP0)\nNO(LAMP0) COIL(LAMP1)".parse()?;
    Ok(Simulation::new(&project)?)
}

#[test]
fn force_order_is_field_input_ir_output_field() -> Result {
    let mut sim = rig()?;
    let input = sim.profile.address("I0.0")?;
    let lamp0 = sim.profile.address("Q0.0")?;
    let lamp1 = sim.profile.address("Q0.1")?;
    sim.mode(Mode::Run)?;

    // Physical button is off, but the input force makes the IR see it on.
    sim.force(input, Some(Value::Bool(true)))?;
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.physical(input)?, Value::Bool(false));
    assert_eq!(sim.plc.memory.field(input)?, Value::Bool(false));
    assert_eq!(sim.plc.memory.image(input)?, Value::Bool(false));
    assert_eq!(sim.plc.memory.effective(input)?, Value::Bool(true));
    assert_eq!(sim.plc.memory.read(input)?, Value::Bool(true));
    assert_eq!(sim.plant.signal("lamp0")?, Value::Bool(true));
    assert_eq!(sim.plant.signal("lamp1")?, Value::Bool(true));

    // Output force acts after the IR: Q0.0's field is off while NO(Q0.0)
    // still reads the logic image (on) and keeps Q0.1 on.
    sim.force(lamp0, Some(Value::Bool(false)))?;
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.image(lamp0)?, Value::Bool(true));
    assert_eq!(sim.plc.memory.effective(lamp0)?, Value::Bool(false));
    assert_eq!(sim.plc.memory.physical(lamp0)?, Value::Bool(false));
    assert_eq!(sim.plc.memory.forced(lamp0), Some(Value::Bool(false)));
    assert_eq!(sim.plc.memory.image(lamp1)?, Value::Bool(true));
    assert_eq!(sim.plc.memory.effective(lamp1)?, Value::Bool(true));
    assert_eq!(sim.plc.memory.physical(lamp1)?, Value::Bool(true));
    assert_eq!(sim.plant.signal("lamp0")?, Value::Bool(false));
    assert_eq!(sim.plant.signal("lamp1")?, Value::Bool(true));
    assert_eq!(
        sim.active_forces(),
        vec![(input, Value::Bool(true)), (lamp0, Value::Bool(false))]
    );
    assert_eq!(sim.forced_count(), 2);
    Ok(())
}

#[test]
fn forces_survive_stop_run_and_clear_all_updates_field_and_plant() -> Result {
    let mut sim = rig()?;
    let input = sim.profile.address("I0.0")?;
    let lamp0 = sim.profile.address("Q0.0")?;
    let lamp1 = sim.profile.address("Q0.1")?;
    sim.mode(Mode::Run)?;
    sim.force(input, Some(Value::Bool(true)))?;
    sim.force(lamp0, Some(Value::Bool(true)))?;
    sim.tick(false)?;
    assert_eq!(sim.plant.signal("lamp0")?, Value::Bool(true));
    assert_eq!(sim.plant.signal("lamp1")?, Value::Bool(true));

    // STOP keeps the forced values; non-forced outputs drop in the field.
    sim.mode(Mode::Stop)?;
    assert_eq!(sim.plc.memory.field(lamp0)?, Value::Bool(true));
    assert_eq!(sim.plc.memory.field(lamp1)?, Value::Bool(false));
    assert_eq!(sim.plc.memory.effective(lamp1)?, Value::Bool(true));
    assert_eq!(sim.plant.signal("lamp0")?, Value::Bool(true));
    assert_eq!(sim.plant.signal("lamp1")?, Value::Bool(false));
    assert_eq!(sim.forced_count(), 2);

    // STOP -> RUN warm start also preserves both forces.
    sim.mode(Mode::Run)?;
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.field(lamp0)?, Value::Bool(true));
    assert_eq!(sim.plc.memory.field(lamp1)?, Value::Bool(true));
    assert_eq!(sim.forced_count(), 2);

    // Clearing all in RUN removes both forces and republishes outputs.
    sim.force(lamp0, Some(Value::Bool(false)))?;
    sim.tick(false)?;
    assert_eq!(sim.plant.signal("lamp0")?, Value::Bool(false));
    sim.clear_forces()?;
    assert!(sim.active_forces().is_empty());
    assert_eq!(sim.forced_count(), 0);
    assert_eq!(sim.plc.memory.forced(input), None);
    assert_eq!(sim.plc.memory.forced(lamp0), None);
    assert_eq!(sim.plc.memory.effective(input)?, Value::Bool(false));
    assert_eq!(sim.plc.memory.field(lamp0)?, Value::Bool(true));
    assert_eq!(sim.plant.signal("lamp0")?, Value::Bool(true));

    // Clearing in STOP drives a previously forced output to zero in field and plant.
    sim.force(lamp0, Some(Value::Bool(true)))?;
    sim.mode(Mode::Stop)?;
    assert_eq!(sim.plant.signal("lamp0")?, Value::Bool(true));
    sim.clear_forces()?;
    assert_eq!(sim.plc.memory.field(lamp0)?, Value::Bool(false));
    assert_eq!(sim.plant.signal("lamp0")?, Value::Bool(false));
    assert_eq!(sim.forced_count(), 0);
    Ok(())
}

#[test]
fn warm_restart_keeps_forces_and_cold_restart_clears_them() -> Result {
    let mut sim = rig()?;
    let input = sim.profile.address("I0.0")?;
    let lamp0 = sim.profile.address("Q0.0")?;
    sim.force(input, Some(Value::Bool(true)))?;
    sim.force(lamp0, Some(Value::Bool(true)))?;
    sim.restart(false)?;
    assert_eq!(sim.forced_count(), 2);
    assert_eq!(sim.plc.memory.forced(input), Some(Value::Bool(true)));
    sim.restart(true)?;
    assert_eq!(sim.forced_count(), 0);
    assert_eq!(sim.plc.memory.forced(input), None);
    assert_eq!(sim.plc.memory.forced(lamp0), None);
    Ok(())
}
