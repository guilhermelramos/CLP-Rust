use clp_core::{ProcessImage, Value::Bool};
use clp_plant::{ContactForm, FieldDevice, Interlock, TerminalFault};
use clp_scenario::challenge::Challenge;
use clp_scenario::{Error, Project, Simulation, verify};
use std::path::Path;

fn example(name: &str) -> Result<Project, Error> {
    Project::load(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("examples")
            .join("scenarios")
            .join(name),
    )
}

#[test]
fn emergency_nc_broken_wire_scenario_passes() -> Result<(), Error> {
    let project = example("bornes_emergencia.toml")?;
    let scenario = project.scenario()?;
    assert!(
        scenario
            .events
            .iter()
            .any(|event| event.target == "estop" && event.fault.is_some())
    );
    let report = verify(&project)?;
    assert!(report.passed(), "{:#?}", report.checks);
    Ok(())
}

#[test]
fn scenario_hardware_interlock_blocks_the_series_coil() -> Result<(), Error> {
    let mut project = example("star_delta.toml")?;
    project.scenarios[0].interlocks = vec![Interlock {
        coil: "star".into(),
        series_nc: "delta".into(),
    }];
    project.program = "NO(START) COIL(STAR)\nNO(START) COIL(DELTA)".parse()?;
    project.scenarios[0].assertions.clear();
    project.scenarios[0].events.clear();
    let mut sim = Simulation::new(&project)?;
    sim.mode(clp_core::Mode::Run)?;
    sim.set_control("start", Bool(true))?;
    sim.tick(false)?;
    assert_eq!(
        sim.plc.memory.read(clp_ladder::resolve(
            &project.profile,
            &project.tags,
            "DELTA"
        )?)?,
        Bool(true)
    );
    assert_eq!(sim.plant.signal("delta")?, Bool(true));
    assert_eq!(sim.plant.signal("star")?, Bool(false));
    let state = sim.plant.terminal_state();
    let star = state
        .terminal("star")
        .ok_or_else(|| Error::Invalid("borne star ausente".into()))?;
    assert!(star.interlock_blocked);
    assert!(!star.energized);

    // The interlock survives a restart of the scenario plant.
    sim.restart(false)?;
    sim.mode(clp_core::Mode::Run)?;
    sim.set_control("start", Bool(true))?;
    sim.tick(false)?;
    assert_eq!(sim.plant.signal("delta")?, Bool(true));
    assert_eq!(sim.plant.signal("star")?, Bool(false));
    Ok(())
}

#[test]
fn terminal_injection_uses_the_scenario_inject_api() -> Result<(), Error> {
    let project = example("bornes_emergencia.toml")?;
    let mut sim = Simulation::new(&project)?;
    sim.inject_terminal("estop", TerminalFault::OpenCircuit)?;
    assert_eq!(sim.plant.signal("estop")?, Bool(false));
    let view = sim
        .plant
        .terminal_state()
        .terminal("estop")
        .cloned()
        .ok_or_else(|| Error::Invalid("borne estop ausente".into()))?;
    assert_eq!(view.voltage, 0.0);
    assert_eq!(view.fault, Some(clp_plant::Fault::BrokenWire));
    sim.inject_terminal("estop", TerminalFault::Normal)?;
    assert_eq!(sim.plant.signal("estop")?, Bool(true));
    Ok(())
}

#[test]
fn reversing_panel_terminals_follow_physical_devices_and_challenge_still_passes()
-> Result<(), Error> {
    let challenge = Challenge::find("reversao").ok_or_else(|| Error::Invalid("reversao".into()))?;
    let starter = challenge.starter("siemens")?;
    let sim = Simulation::new(&starter)?;
    let state = sim.plant.terminal_state();
    let stop = state
        .terminal("stop")
        .ok_or_else(|| Error::Invalid("borne stop ausente".into()))?;
    assert_eq!(stop.device, FieldDevice::PushButton);
    assert_eq!(stop.contact, ContactForm::NormallyClosed);
    assert_eq!(stop.voltage, 24.0);
    let fwd = state
        .terminal("fwd")
        .ok_or_else(|| Error::Invalid("borne fwd ausente".into()))?;
    assert_eq!(fwd.device, FieldDevice::PushButton);
    assert_eq!(fwd.contact, ContactForm::NormallyOpen);
    assert_eq!(fwd.voltage, 0.0);
    let km_fwd = state
        .terminal("km_fwd")
        .ok_or_else(|| Error::Invalid("borne km_fwd ausente".into()))?;
    assert_eq!(km_fwd.device, FieldDevice::ContactorCoil);
    let solved = challenge.solution("siemens")?;
    assert!(challenge.grade(&solved, 0)?.solved());
    Ok(())
}
