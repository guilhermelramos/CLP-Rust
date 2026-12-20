//! Debug stepping through the simulation keeps plant and field outputs frozen
//! while a step leaves the scan partial, driving them only when it completes.
use clp_core::{Mode, Outcome, StepKind, StepOutcome, Value};
use clp_scenario::{ContactForm, IoElement, IoKind, Project, Simulation};
use std::error::Error;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const START: IoKind = IoKind::Button {
    form: ContactForm::NormallyOpen,
    latching: false,
};

const PROGRAM: &str = "\
NO(START) CALL(step)
SUBROUTINE(step)
NO(START) COIL(LAMP0)
ADD(MW0, 1, MW0)
END()";

#[test]
fn simulation_debug_step_freezes_plant_and_outputs_until_scan_completes() -> Result<()> {
    let mut project = Project::free("Debug step", "siemens")?;
    project.add_io(IoElement::new("start", START))?;
    project.add_io(IoElement::new("lamp0", IoKind::Lamp))?;
    project.program = PROGRAM.parse()?;
    let mut sim = Simulation::new(&project)?;
    let input = sim.profile.address("I0.0")?;
    let output = sim.profile.address("Q0.0")?;
    let routine = sim
        .plc
        .program
        .routines
        .iter()
        .find(|routine| routine.name == "step")
        .ok_or("missing step subroutine")?;
    let coil_source = sim
        .plc
        .program
        .networks
        .get(routine.entry)
        .ok_or("missing coil network")?
        .source;
    let next_source = sim
        .plc
        .program
        .networks
        .get(routine.entry + 1)
        .ok_or("missing next network")?
        .source;

    sim.force(input, Some(Value::Bool(true)))?;
    sim.plc.breakpoints.insert(coil_source);
    sim.mode(Mode::Run)?;
    assert_eq!(sim.tick(false)?, Outcome::Breakpoint(coil_source));
    assert_eq!(sim.plc.call_stack().len(), 2);
    let frozen_now = sim.now_ms;
    let frozen_next = sim.next_scan_ms;
    let frozen_plant = sim.plant.time_ms;

    assert_eq!(
        sim.step_debug(StepKind::Into)?,
        StepOutcome::Paused(next_source)
    );
    assert_eq!(sim.plc.memory.image(output)?, Value::Bool(true));
    assert_eq!(sim.plc.memory.physical(output)?, Value::Bool(false));
    assert_eq!(sim.plant.signal("lamp0")?, Value::Bool(false));
    assert_eq!(sim.plc.clock.scans, 0);
    assert_eq!(sim.plc.clock.now_ms, 0);
    assert_eq!(sim.now_ms, frozen_now);
    assert_eq!(sim.next_scan_ms, frozen_next);
    assert_eq!(sim.plant.time_ms, frozen_plant);
    assert_eq!(sim.plc.call_stack().len(), 2);
    assert_eq!(
        sim.plc
            .call_stack()
            .last()
            .and_then(|frame| frame.routine.clone()),
        Some("step".to_owned())
    );

    assert_eq!(sim.step_debug(StepKind::Out)?, StepOutcome::Complete);
    assert_eq!(sim.plc.clock.scans, 1);
    assert_eq!(sim.plc.clock.now_ms, 10);
    assert_eq!(sim.next_scan_ms, 10);
    assert_eq!(sim.plc.memory.physical(output)?, Value::Bool(true));
    assert_eq!(sim.plant.signal("lamp0")?, Value::Bool(true));
    assert!(sim.plc.call_stack().is_empty());
    assert_eq!(sim.step_debug(StepKind::Over)?, StepOutcome::Idle);
    Ok(())
}
