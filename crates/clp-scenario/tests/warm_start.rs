//! STOP to RUN is the industrial warm start: what is not retentive begins again (running timers,
//! counters, markers), what is retentive stays, and the clock, the inputs and the forces go on.
use clp_core::{Mode, ProcessImage, Value};
use clp_scenario::{Project, Simulation, TagMeta};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn simulation(program: &str, retain: &[&str]) -> Result<Simulation> {
    let mut project = Project::free("Quente", "siemens")?;
    for (name, address) in [("START", "I0.0"), ("LAMP", "Q0.0")] {
        project.tags.insert(name.into(), address.into());
    }
    project.program = program.parse()?;
    project.scenarios[0].scan_ms = 10;
    project.scenarios[0].duration_ms = 1000;
    project.scenarios[0].retain = retain.iter().map(|item| (*item).to_string()).collect();
    let mut sim = Simulation::new(&project)?;
    sim.mode(Mode::Run)?;
    Ok(sim)
}

fn set_start(sim: &mut Simulation, value: bool) -> Result<()> {
    let address = sim.profile.address("I0.0")?;
    sim.input(address, Value::Bool(value))?;
    Ok(())
}

fn ticks(sim: &mut Simulation, count: usize) -> Result<()> {
    for _ in 0..count {
        sim.tick(false)?;
    }
    Ok(())
}

fn lamp(sim: &Simulation) -> Result<bool> {
    let address = sim.profile.address("Q0.0")?;
    Ok(sim.plc.memory.read(address)? == Value::Bool(true))
}

fn stop_and_run(sim: &mut Simulation) -> Result<()> {
    sim.mode(Mode::Stop)?;
    sim.mode(Mode::Run)?;
    Ok(())
}

fn pulse(sim: &mut Simulation) -> Result<()> {
    set_start(sim, true)?;
    ticks(sim, 1)?;
    set_start(sim, false)?;
    ticks(sim, 1)
}

#[test]
fn a_running_timer_starts_over_after_stop_run() -> Result {
    let mut sim = simulation("NO(START) TON(T1, T#200ms) COIL(LAMP)", &[])?;
    set_start(&mut sim, true)?;
    ticks(&mut sim, 10)?;
    assert!(!lamp(&sim)?, "100 ms of 200 ms");
    stop_and_run(&mut sim)?;
    ticks(&mut sim, 15)?;
    assert!(!lamp(&sim)?, "the count began again: only 150 ms since RUN");
    ticks(&mut sim, 10)?;
    assert!(lamp(&sim)?, "200 ms since RUN");
    Ok(())
}

#[test]
fn a_retentive_timer_keeps_its_time_after_stop_run() -> Result {
    let mut sim = simulation("NO(START) TONR(T1, T#200ms) COIL(LAMP)", &["T1"])?;
    set_start(&mut sim, true)?;
    ticks(&mut sim, 10)?;
    stop_and_run(&mut sim)?;
    ticks(&mut sim, 15)?;
    assert!(lamp(&sim)?, "100 ms kept plus 150 ms");

    let mut plain = simulation("NO(START) TONR(T1, T#200ms) COIL(LAMP)", &[])?;
    set_start(&mut plain, true)?;
    ticks(&mut plain, 10)?;
    stop_and_run(&mut plain)?;
    ticks(&mut plain, 15)?;
    assert!(!lamp(&plain)?, "without retain the time is lost");
    Ok(())
}

#[test]
fn counters_follow_retain_after_stop_run() -> Result {
    let mut sim = simulation("P(START) CTU(C0, 3) COIL(LAMP)", &[])?;
    pulse(&mut sim)?;
    pulse(&mut sim)?;
    stop_and_run(&mut sim)?;
    pulse(&mut sim)?;
    assert!(!lamp(&sim)?, "the count began again: 1 of 3");

    let mut kept = simulation("P(START) CTU(C0, 3) COIL(LAMP)", &["C0"])?;
    pulse(&mut kept)?;
    pulse(&mut kept)?;
    stop_and_run(&mut kept)?;
    pulse(&mut kept)?;
    assert!(lamp(&kept)?, "the retained count goes on: 3 of 3");
    Ok(())
}

#[test]
fn memory_is_cleared_except_retained_and_the_clock_goes_on() -> Result {
    let mut sim = simulation("NO(START) COIL(LAMP)", &["MW11"])?;
    let plain = sim.profile.address("MW10")?;
    let kept = sim.profile.address("MW11")?;
    sim.plc.memory.write(plain, Value::Int(7))?;
    sim.plc.memory.write(kept, Value::Int(9))?;
    set_start(&mut sim, true)?;
    ticks(&mut sim, 5)?;
    let now = sim.now_ms;
    assert!(now > 0);
    stop_and_run(&mut sim)?;
    assert_eq!(sim.plc.memory.read(plain)?, Value::Int(0));
    assert_eq!(sim.plc.memory.read(kept)?, Value::Int(9));
    assert_eq!(
        sim.now_ms, now,
        "STOP is not a power cycle: the clock stays"
    );
    ticks(&mut sim, 1)?;
    assert!(lamp(&sim)?, "the input kept its value across STOP and RUN");
    Ok(())
}

#[test]
fn a_single_step_from_stop_starts_warm_too() -> Result {
    let mut sim = simulation("NO(START) TON(T1, T#200ms) COIL(LAMP)", &[])?;
    set_start(&mut sim, true)?;
    ticks(&mut sim, 10)?;
    sim.mode(Mode::Stop)?;
    sim.tick(true)?;
    assert_eq!(sim.plc.mode(), Mode::Run, "a step leaves STOP for RUN");
    sim.plc.set_mode(Mode::Run)?;
    ticks(&mut sim, 13)?;
    assert!(
        !lamp(&sim)?,
        "the count began again at the step: about 140 ms"
    );
    ticks(&mut sim, 10)?;
    assert!(lamp(&sim)?);
    Ok(())
}

#[test]
fn a_single_step_from_program_is_refused_and_changes_nothing() -> Result {
    let mut sim = simulation("NO(START) TON(T1, T#200ms) COIL(LAMP)", &[])?;
    set_start(&mut sim, true)?;
    ticks(&mut sim, 10)?;
    sim.mode(Mode::Program)?;
    assert!(sim.tick(true).is_err(), "STEP is refused in PROGRAM");
    assert_eq!(sim.plc.mode(), Mode::Program);
    sim.mode(Mode::Run)?;
    ticks(&mut sim, 15)?;
    assert!(!lamp(&sim)?, "PROGRAM to RUN is a warm start as well");
    Ok(())
}

#[test]
fn warm_start_reapplies_tag_initial_values_to_non_retentive_cells() -> Result {
    let mut project = Project::free("Inicial", "siemens")?;
    for (name, address) in [("START", "I0.0"), ("LAMP", "Q0.0"), ("PT", "MT0")] {
        project.tags.insert(name.into(), address.into());
    }
    project.tag_meta.insert(
        "PT".into(),
        TagMeta {
            initial: Some("T#100ms".into()),
            comment: String::new(),
        },
    );
    project.program = "NO(START) TON(T1, PT) COIL(LAMP)".parse()?;
    project.scenarios[0].scan_ms = 10;
    project.scenarios[0].duration_ms = 1000;
    let mut sim = Simulation::new(&project)?;
    let pt = sim.profile.address("MT0")?;
    sim.mode(Mode::Run)?;
    assert_eq!(sim.plc.memory.read(pt)?, Value::Time(100));
    sim.plc.memory.write(pt, Value::Time(900))?;
    sim.mode(Mode::Stop)?;
    sim.mode(Mode::Run)?;
    assert_eq!(
        sim.plc.memory.read(pt)?,
        Value::Time(100),
        "the initial value of the tag comes back, not zero and not the edited 900 ms"
    );
    set_start(&mut sim, true)?;
    ticks(&mut sim, 15)?;
    assert!(lamp(&sim)?, "the TON runs with the initial PT of 100 ms");
    Ok(())
}

#[test]
fn power_returning_is_a_warm_start_and_keeps_the_mode() -> Result {
    let mut sim = simulation("NO(START) TON(T1, T#200ms) COIL(LAMP)", &[])?;
    set_start(&mut sim, true)?;
    ticks(&mut sim, 10)?;
    sim.inject("power", Some(clp_plant::Fault::PowerLoss))?;
    sim.inject("power", None)?;
    assert_eq!(
        sim.plc.mode(),
        Mode::Run,
        "the PLC returns to the mode it had"
    );
    ticks(&mut sim, 15)?;
    assert!(!lamp(&sim)?, "the running timer began again with the power");
    ticks(&mut sim, 10)?;
    assert!(lamp(&sim)?);

    sim.mode(Mode::Stop)?;
    sim.inject("power", Some(clp_plant::Fault::PowerLoss))?;
    sim.inject("power", None)?;
    assert_eq!(
        sim.plc.mode(),
        Mode::Stop,
        "a stopped PLC comes back stopped"
    );
    Ok(())
}
