//! F1: Simulation hot-swap keeps plant, wiring and process state, replacing only the program.
use clp_core::{Mode, Value};
use clp_profiles::Profile;
use clp_scenario::{ContactForm, IoElement, IoKind, Project, Simulation};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const START: IoKind = IoKind::Button {
    form: ContactForm::NormallyOpen,
    latching: false,
};

fn base() -> Result<Project> {
    let mut project = Project::free("Hot-swap", "siemens")?;
    project.add_io(IoElement::new("start", START))?;
    project.add_io(IoElement::new("lamp0", IoKind::Lamp))?;
    project.add_io(IoElement::new("lamp1", IoKind::Lamp))?;
    project.program = "NO(START) COIL(LAMP0)".parse()?;
    Ok(project)
}

#[test]
fn simulation_hot_swap_keeps_plant_and_forces_and_runs_the_new_program() -> Result {
    let project = base()?;
    let mut sim = Simulation::new(&project)?;
    let input = sim.profile.address("I0.0")?;
    let lamp0 = sim.profile.address("Q0.0")?;
    let lamp1 = sim.profile.address("Q0.1")?;
    sim.mode(Mode::Run)?;
    sim.force(input, Some(Value::Bool(true)))?;
    sim.tick(false)?;
    assert_eq!(sim.plant.signal("lamp0")?, Value::Bool(true));
    assert_eq!(sim.plant.signal("lamp1")?, Value::Bool(false));
    assert_eq!(sim.plc.memory.image(lamp0)?, Value::Bool(true));
    let clock = sim.plc.clock;
    let forces = sim.active_forces();

    let mut updated = project.clone();
    updated.program = "NO(START) COIL(LAMP1)".parse()?;
    sim.hot_swap(&updated)?;
    assert_eq!(sim.plc.clock, clock);
    assert_eq!(sim.plc.mode(), Mode::Run);
    assert_eq!(sim.active_forces(), forces);
    assert_eq!(sim.plant.signal("lamp0")?, Value::Bool(true));
    assert_eq!(sim.plant.signal("lamp1")?, Value::Bool(false));

    sim.tick(false)?;
    assert_eq!(sim.plc.clock.scans, 2);
    assert_eq!(sim.plc.memory.image(lamp1)?, Value::Bool(true));
    assert_eq!(sim.plant.signal("lamp1")?, Value::Bool(true));
    assert_eq!(sim.active_forces(), forces);
    Ok(())
}

#[test]
fn simulation_hot_swap_rejects_profile_wiring_syntax_and_non_run() -> Result {
    let project = base()?;
    let mut sim = Simulation::new(&project)?;
    let old_program = sim.plc.program.networks.len();
    assert!(sim.hot_swap(&project).is_err(), "hot swap outside RUN");

    sim.mode(Mode::Run)?;
    let mut wrong_profile = project.clone();
    wrong_profile.profile = Profile::builtin("iec")?;
    assert!(sim.hot_swap(&wrong_profile).is_err());

    let mut wrong_wiring = project.clone();
    wrong_wiring.wiring.insert("lamp0".into(), "Q0.2".into());
    assert!(sim.hot_swap(&wrong_wiring).is_err());

    let mut bad_syntax = project.clone();
    bad_syntax.program = "NO(MISSING) COIL(LAMP0)".parse()?;
    assert!(sim.hot_swap(&bad_syntax).is_err());
    assert_eq!(sim.plc.program.networks.len(), old_program);
    assert_eq!(sim.plc.mode(), Mode::Run);
    Ok(())
}
