//! Regression coverage for D-29: output forces remain valid in STOP.
use clp_core::{Mode, ProcessImage, Value};
use clp_scenario::{IoElement, IoKind, Project, Simulation};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn two_lamps() -> Result<Project> {
    let mut project = Project::free("Forças em STOP", "siemens")?;
    project.add_io(IoElement::new("lamp", IoKind::Lamp))?;
    project.add_io(IoElement::new("lamp2", IoKind::Lamp))?;
    project.program = "NO(I0.0) COIL(Q0.0)\nNO(I0.0) COIL(Q0.1)".parse()?;
    Ok(project)
}

#[test]
fn forced_output_drives_field_and_plant_in_stop() -> Result<()> {
    let mut sim = Simulation::new(&two_lamps()?)?;
    let input = sim.profile.address("I0.0")?;
    let forced = sim.profile.address("Q0.0")?;
    let other = sim.profile.address("Q0.1")?;
    assert_eq!(sim.links.get("lamp"), Some(&forced));
    assert_eq!(sim.links.get("lamp2"), Some(&other));

    sim.mode(Mode::Run)?;
    sim.plc.memory.set_input(input, Value::Bool(true))?;
    sim.tick(false)?;
    for (address, port) in [(forced, "lamp"), (other, "lamp2")] {
        assert_eq!(sim.plc.memory.field(address)?, Value::Bool(true));
        assert_eq!(sim.plant.signal(port)?, Value::Bool(true));
    }

    // A force set in RUN keeps the output energized when the PLC enters STOP,
    // while the non-forced output goes to zero in field and plant even with image 1.
    sim.force(forced, Some(Value::Bool(true)))?;
    sim.mode(Mode::Stop)?;
    assert_eq!(sim.plc.memory.read(forced)?, Value::Bool(true));
    assert_eq!(sim.plc.memory.field(forced)?, Value::Bool(true));
    assert_eq!(sim.plant.signal("lamp")?, Value::Bool(true));
    assert_eq!(sim.plc.memory.read(other)?, Value::Bool(true));
    assert_eq!(sim.plc.memory.field(other)?, Value::Bool(false));
    assert_eq!(sim.plant.signal("lamp2")?, Value::Bool(false));

    // Releasing the force in STOP sends the output to zero in field and plant.
    sim.force(forced, None)?;
    assert_eq!(sim.plc.memory.read(forced)?, Value::Bool(true));
    assert_eq!(sim.plc.memory.field(forced)?, Value::Bool(false));
    assert_eq!(sim.plant.signal("lamp")?, Value::Bool(false));

    // Forcing an output while already in STOP reaches field and plant immediately.
    sim.force(forced, Some(Value::Bool(true)))?;
    assert_eq!(sim.plc.memory.field(forced)?, Value::Bool(true));
    assert_eq!(sim.plant.signal("lamp")?, Value::Bool(true));
    assert_eq!(sim.plc.memory.field(other)?, Value::Bool(false));
    assert_eq!(sim.plant.signal("lamp2")?, Value::Bool(false));

    // Returning to RUN preserves the force and resumes the rest of the program.
    sim.mode(Mode::Run)?;
    sim.plc.memory.set_input(input, Value::Bool(false))?;
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.field(forced)?, Value::Bool(true));
    assert_eq!(sim.plant.signal("lamp")?, Value::Bool(true));
    assert_eq!(sim.plc.memory.field(other)?, Value::Bool(false));
    assert_eq!(sim.plant.signal("lamp2")?, Value::Bool(false));

    sim.plc.memory.set_input(input, Value::Bool(true))?;
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.field(forced)?, Value::Bool(true));
    assert_eq!(sim.plant.signal("lamp")?, Value::Bool(true));
    assert_eq!(sim.plc.memory.field(other)?, Value::Bool(true));
    assert_eq!(sim.plant.signal("lamp2")?, Value::Bool(true));

    // Releasing in RUN lets the program drive that output again.
    sim.force(forced, None)?;
    sim.plc.memory.set_input(input, Value::Bool(false))?;
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.read(forced)?, Value::Bool(false));
    assert_eq!(sim.plc.memory.field(forced)?, Value::Bool(false));
    assert_eq!(sim.plant.signal("lamp")?, Value::Bool(false));
    Ok(())
}

#[test]
fn forced_analog_output_keeps_value_in_stop() -> Result<()> {
    let mut project = Project::free("Força analógica em STOP", "siemens")?;
    project.add_io(IoElement::new("meter", IoKind::Display))?;
    project.program = "MOVE(REAL#7.5, AQ0)".parse()?;
    let mut sim = Simulation::new(&project)?;
    let output = sim.profile.address("AQ0")?;
    assert_eq!(sim.links.get("meter"), Some(&output));

    sim.mode(Mode::Run)?;
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.field(output)?, Value::Real(7.5));
    assert_eq!(sim.plant.signal("meter")?, Value::Real(7.5));

    sim.force(output, Some(Value::Real(3.25)))?;
    sim.mode(Mode::Stop)?;
    assert_eq!(sim.plc.memory.field(output)?, Value::Real(3.25));
    assert_eq!(sim.plant.signal("meter")?, Value::Real(3.25));

    sim.force(output, None)?;
    assert_eq!(sim.plc.memory.read(output)?, Value::Real(7.5));
    assert_eq!(sim.plc.memory.field(output)?, Value::Real(0.0));
    assert_eq!(sim.plant.signal("meter")?, Value::Real(0.0));
    Ok(())
}
