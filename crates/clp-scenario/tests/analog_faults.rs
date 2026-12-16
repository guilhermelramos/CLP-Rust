//! Analog sensors stick at the ends of their scale and a frozen sensor keeps its last value (D-33).
use clp_core::Mode;
use clp_plant::Fault;
use clp_scenario::{LESSONS, Project, Scenario, Simulation, verify};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn tank() -> Result<Project> {
    Ok(LESSONS
        .iter()
        .find(|lesson| lesson.id == "tank")
        .ok_or("aula ausente")?
        .project()?)
}

#[test]
fn stuck_analog_sensor_reaches_the_program_as_the_end_of_the_scale() -> Result {
    let mut sim = Simulation::new(&tank()?)?;
    sim.mode(Mode::Run)?;
    sim.inject("level", Some(Fault::StuckHigh))?;
    sim.tick(false)?;
    assert_eq!(sim.observe(&sim.variable("LEVEL")?)?.as_number(), 100.0);
    sim.inject("level", Some(Fault::StuckLow))?;
    sim.tick(false)?;
    assert_eq!(sim.observe(&sim.variable("LEVEL")?)?.as_number(), 0.0);
    sim.inject("level", Some(Fault::Frozen))?;
    sim.inject("level", None)?;
    Ok(())
}

/// The scenario below freezes the level sensor at about 43 % while the tank keeps filling.
const FROZEN: &str = r#"
name = "Congelado"
profile = "siemens"
plant = "tank"
program = "../programs/tank.ld"
seed = 42
duration_ms = 8000
scan_ms = 20
step_ms = 5

[wiring]
start = "I0.0"

[[events]]
at_ms = 100
action = "set"
target = "start"
value = true

[[events]]
at_ms = 350
action = "set"
target = "start"
value = false

[[events]]
at_ms = 2000
action = "fault"
target = "level"
fault = "frozen"

[[events]]
at_ms = 6500
action = "clear"
target = "level"

[[assertions]]
kind = "at"
at_ms = 5500
expr = "state.volume >= 60.0 && port.level > 35.0 && port.level < 50.0"
message = "O nível lido devia ficar congelado."

[[assertions]]
kind = "at"
at_ms = 7500
expr = "port.level > 50.0"
message = "Ao retirar a falha o nível lido volta à física."
"#;

#[test]
fn frozen_in_a_scenario_holds_the_reading_until_the_fault_is_cleared() -> Result {
    let mut project = tank()?;
    let scenario = Scenario::parse(FROZEN)?;
    project.scenarios[0].events = scenario.events;
    project.scenarios[0].assertions = scenario.assertions;
    project.scenarios[0].duration_ms = 8000;
    // The scenario survives a save and load as RON, with the fault name `frozen`.
    let text = project.to_ron()?;
    assert!(text.contains("Frozen") || text.contains("frozen"), "{text}");
    let project = Project::parse_ron(&text)?;
    let report = verify(&project)?;
    assert!(report.passed(), "{report:?}");
    Ok(())
}

#[test]
fn the_fault_hunt_never_hides_a_frozen_sensor() -> Result {
    let sim = Simulation::new(&tank()?)?;
    let suspects = clp_scenario::hunt::Hunt::suspects(&sim);
    assert!(!suspects.is_empty());
    assert!(suspects.iter().all(|(_, fault)| *fault != Fault::Frozen));
    Ok(())
}
