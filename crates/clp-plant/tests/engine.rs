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

fn plain(id: &str) -> Result<Engine, Error> {
    Engine::builtin(id, 1, 10, Variation::default())
}

fn run(e: &mut Engine, commands: &Signals, steps: usize) -> Result<(), Error> {
    for _ in 0..steps {
        e.drive(commands)?;
        e.step()?;
    }
    Ok(())
}

#[test]
fn analog_stuck_faults_go_to_the_ends_of_the_scale() -> Result<(), Error> {
    for (plant, port, low, high) in [
        ("tank", "level", 0.0, 100.0),
        ("oven", "temperature", 0.0, 300.0),
        ("coldroom", "temp", -20.0, 40.0),
        ("elevator", "position", 1.0, 3.0),
    ] {
        let mut e = plain(plant)?;
        let raw = e.signal(port)?;
        e.inject(port, Some(Fault::StuckHigh))?;
        assert_eq!(e.signal(port)?, Real(high), "{plant}/{port} stuck high");
        e.inject(port, Some(Fault::StuckLow))?;
        assert_eq!(e.signal(port)?, Real(low), "{plant}/{port} stuck low");
        e.inject(port, None)?;
        assert_eq!(e.signal(port)?, raw, "{plant}/{port} released");
    }
    // The state the program does not see keeps following the physics.
    let mut e = plain("tank")?;
    e.inject("level", Some(Fault::StuckHigh))?;
    run(&mut e, &Signals::from([("pump".into(), Bool(true))]), 100)?;
    assert!(e.state()["volume"].as_number() > 20.0);
    assert_eq!(e.signal("level")?, Real(100.0));
    Ok(())
}

#[test]
fn bit_sensors_keep_stuck_at_one_and_zero() -> Result<(), Error> {
    let mut e = plain("tank")?;
    e.inject("low", Some(Fault::StuckHigh))?;
    e.inject("high", Some(Fault::StuckLow))?;
    assert_eq!(e.signal("low")?, Bool(true));
    assert_eq!(e.signal("high")?, Bool(false));
    Ok(())
}

#[test]
fn every_analog_port_declares_its_scale() -> Result<(), Error> {
    for (id, _) in clp_plant::PLANTS {
        let e = plain(id)?;
        for port in e.ports() {
            if port.is_analog() && port.direction != Direction::Actuator {
                let (min, max) = port.range.ok_or_else(|| Error::Port(port.name.into()))?;
                assert!(min < max, "{id}/{} has an empty scale", port.name);
                assert!(!port.unit.is_empty(), "{id}/{} has no unit", port.name);
            } else {
                assert!(port.range.is_none(), "{id}/{} is not analog", port.name);
            }
        }
    }
    Ok(())
}

#[test]
fn frozen_holds_the_value_while_the_physics_moves_and_releases_back() -> Result<(), Error> {
    let pump = Signals::from([("pump".into(), Bool(true))]);
    let mut e = plain("tank")?;
    run(&mut e, &pump, 100)?;
    let held = e.signal("level")?;
    e.inject("level", Some(Fault::Frozen))?;
    run(&mut e, &pump, 200)?;
    assert_eq!(e.signal("level")?, held, "the reading did not move");
    assert!(e.state()["volume"].as_number() > held.as_number() + 10.0);
    e.inject("level", None)?;
    assert_eq!(
        e.signal("level")?,
        Real(e.state()["volume"].as_number() as f32)
    );
    assert_ne!(e.signal("level")?, held);

    // A bit sensor frozen low stays low although the tank passes the high-level float.
    let mut e = plain("tank")?;
    e.inject("high", Some(Fault::Frozen))?;
    run(&mut e, &pump, 900)?;
    assert!(e.state()["volume"].as_number() > 80.0);
    assert_eq!(e.signal("high")?, Bool(false));
    e.inject("high", None)?;
    assert_eq!(e.signal("high")?, Bool(true));

    // Replacing a fault by another one never leaves a stale held value behind.
    e.inject("high", Some(Fault::Frozen))?;
    e.inject("high", Some(Fault::StuckLow))?;
    e.inject("high", Some(Fault::StuckHigh))?;
    assert_eq!(e.signal("high")?, Bool(true));
    Ok(())
}

#[test]
fn frozen_applies_to_sensors_and_commands_but_not_to_actuators_or_power() -> Result<(), Error> {
    let mut e = plain("oven")?;
    e.set_control("setpoint", Real(120.0))?;
    e.inject("setpoint", Some(Fault::Frozen))?;
    e.set_control("setpoint", Real(200.0))?;
    assert_eq!(e.signal("setpoint")?, Real(120.0));
    assert!(e.inject("heat", Some(Fault::Frozen)).is_err());
    assert!(e.inject("power", Some(Fault::Frozen)).is_err());
    assert!(e.inject("temperature", Some(Fault::Frozen)).is_ok());
    Ok(())
}

#[test]
fn fault_labels_follow_the_kind_of_port() -> Result<(), Error> {
    let tank = plain("tank")?;
    let (level, low) = (tank.port("level")?, tank.port("low")?);
    assert_eq!(Fault::StuckHigh.label_for(low), "Travado em 1");
    assert_eq!(Fault::StuckLow.label_for(low), "Travado em 0");
    assert_eq!(
        Fault::StuckHigh.label_for(level),
        "Travado no máximo (100 %)"
    );
    assert_eq!(Fault::StuckLow.label_for(level), "Travado no mínimo (0 %)");
    assert_eq!(Fault::Frozen.label_for(level), "Congelado no valor atual");
    let oven = plain("oven")?;
    assert_eq!(
        Fault::StuckHigh.label_for(oven.port("temperature")?),
        "Travado no máximo (300 °C)"
    );
    let cold = plain("coldroom")?;
    assert_eq!(
        Fault::StuckLow.label_for(cold.port("temp")?),
        "Travado no mínimo (-20 °C)"
    );
    let elevator = plain("elevator")?;
    assert_eq!(
        Fault::StuckHigh.label_for(elevator.port("position")?),
        "Travado no máximo (3º andar)"
    );
    assert_eq!("frozen".parse::<Fault>()?, Fault::Frozen);
    assert_eq!(Fault::Frozen.key(), "frozen");
    Ok(())
}
