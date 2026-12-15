use clp_core::Value::{Bool, Real};
use clp_plant::{Direction, Engine, Error, Fault, Port, Signals, Variation};

fn tank(seed: u64) -> Result<Engine, Error> {
    Engine::builtin(
        "tank",
        seed,
        10,
        Variation {
            spread: 0.1,
            noise: 0.02,
            drift_per_s: 0.001,
        },
    )
}

#[test]
fn denied_actuator_and_frozen_valve_preserve_physical_state() -> Result<(), Error> {
    let mut e = tank(5)?;
    let on = Signals::from([("pump".into(), Bool(true)), ("valve".into(), Bool(true))]);
    e.inject("pump", Some(Fault::Unresponsive))?;
    e.inject("valve", Some(Fault::ValveStuck))?;
    e.drive(&on)?;
    for _ in 0..100 {
        e.step()?;
    }
    assert_eq!(e.state()["volume"], Real(15.0));
    e.inject("pump", None)?;
    e.drive(&on)?;
    e.step()?;
    assert!(e.state()["volume"].as_number() > 15.0);
    assert_eq!(e.signal("valve")?, Bool(false));
    e.inject("valve", None)?;
    e.drive(&on)?;
    e.inject("valve", Some(Fault::ValveStuck))?;
    e.drive(&Signals::new())?;
    assert_eq!(e.signal("valve")?, Bool(true));
    assert!(e.inject("valve", Some(Fault::StuckLow)).is_err());
    assert!(e.inject("low", Some(Fault::ValveStuck)).is_err());
    Ok(())
}

#[test]
fn stuck_intermittent_and_broken_sensors_are_independent_of_dynamics() -> Result<(), Error> {
    let mut e = tank(7)?;
    e.inject("low", Some(Fault::StuckLow))?;
    e.inject("high", Some(Fault::StuckHigh))?;
    e.inject("level", Some(Fault::BrokenWire))?;
    assert_eq!(e.signal("low")?, Bool(false));
    assert_eq!(e.signal("high")?, Bool(true));
    assert_eq!(e.signal("level")?, Real(0.0));
    e.inject("low", Some(Fault::Intermittent))?;
    assert_eq!(e.signal("low")?, Bool(false));
    for _ in 0..25 {
        e.step()?;
    }
    assert_eq!(e.signal("low")?, Bool(true));
    assert_eq!(e.state()["volume"], Real(15.0));
    Ok(())
}

#[test]
fn noise_is_sampled_per_step_and_not_per_read() -> Result<(), Error> {
    let (mut a, mut b, mut c) = (tank(25)?, tank(25)?, tank(55)?);
    for _ in 0..100 {
        for _ in 0..5 {
            assert_eq!(a.signal("level")?, b.signal("level")?);
        }
        a.step()?;
        b.step()?;
        c.step()?;
    }
    assert_ne!(a.signal("level")?, c.signal("level")?);
    Ok(())
}

#[test]
fn overload_is_only_allowed_on_a_thermal_input() {
    let thermal = |direction| Port::new("thermal", direction, Bool(false));
    assert!(Fault::Overload.allowed(&thermal(Direction::Sensor)));
    assert!(Fault::Overload.allowed(&thermal(Direction::Control)));
    assert!(!Fault::Overload.allowed(&thermal(Direction::Actuator)));
    assert!(!Fault::Overload.allowed(&Port::new("start", Direction::Control, Bool(false))));
}
