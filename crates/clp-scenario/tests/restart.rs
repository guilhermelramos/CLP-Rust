//! Cold and warm restarts bring the scenario back to its start: virtual clock and plant.
use clp_core::{Mode, Value};
use clp_plant::Fault;
use clp_scenario::{LESSONS, Simulation};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn running_tank() -> Result<Simulation> {
    let lesson = LESSONS
        .iter()
        .find(|item| item.id == "tank")
        .ok_or("aula ausente")?;
    let mut sim = Simulation::new(&lesson.project()?)?;
    sim.mode(Mode::Run)?;
    sim.plant.set_control("start", Value::Bool(true))?;
    for _ in 0..100 {
        sim.tick(false)?;
    }
    Ok(sim)
}

fn volume(sim: &Simulation) -> f64 {
    sim.state.get("volume").map_or(0.0, |v| v.as_number())
}

#[test]
fn restarts_return_the_clock_and_the_plant_to_the_start() -> Result {
    let initial = volume(&Simulation::new(
        &LESSONS
            .iter()
            .find(|item| item.id == "tank")
            .ok_or("aula ausente")?
            .project()?,
    )?);
    for cold in [true, false] {
        let mut sim = running_tank()?;
        assert!(sim.now_ms > 0);
        assert!(volume(&sim) > initial, "the tank filled before the restart");
        sim.restart(cold)?;
        assert_eq!(sim.now_ms, 0, "cold={cold}: virtual clock");
        assert_eq!(sim.next_scan_ms, 0, "cold={cold}: next scan");
        assert_eq!(sim.plant.time_ms, 0, "cold={cold}: plant clock");
        assert_eq!(volume(&sim), initial, "cold={cold}: plant state");
        assert_eq!(
            sim.plc.mode(),
            Mode::Stop,
            "cold={cold}: stops after restart"
        );
    }
    Ok(())
}

#[test]
fn a_restarted_run_repeats_the_first_one_exactly() -> Result {
    let mut sim = running_tank()?;
    let first = (sim.now_ms, volume(&sim));
    sim.restart(true)?;
    sim.mode(Mode::Run)?;
    sim.plant.set_control("start", Value::Bool(true))?;
    for _ in 0..100 {
        sim.tick(false)?;
    }
    assert_eq!((sim.now_ms, volume(&sim)), first);
    Ok(())
}

#[test]
fn a_restart_does_not_repair_injected_faults() -> Result {
    let mut sim = running_tank()?;
    sim.inject("low", Some(Fault::StuckHigh))?;
    sim.restart(true)?;
    assert_eq!(sim.plant.faults().get("low"), Some(&Fault::StuckHigh));
    Ok(())
}
