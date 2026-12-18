use clp_core::Value::{Bool, Real};
use clp_plant::{ContactForm, Engine, Fault, FieldDevice, Signals, TerminalFault, Variation};

fn engine(id: &str) -> Result<Engine, clp_plant::Error> {
    Engine::builtin(id, 1, 10, Variation::default())
}

fn view<'a>(
    state: &'a clp_plant::TerminalStripState,
    port: &str,
) -> Result<&'a clp_plant::TerminalView, clp_plant::Error> {
    state
        .terminal(port)
        .ok_or_else(|| clp_plant::Error::Port(port.into()))
}

#[test]
fn catalog_plants_are_wired_to_the_terminal_strip() -> Result<(), clp_plant::Error> {
    for id in ["motor", "panel", "traffic", "tank", "conveyor"] {
        let e = engine(id)?;
        let state = e.terminal_state();
        assert_eq!(state.source_plus_voltage, 24.0, "{id}");
        assert_eq!(state.source_zero_voltage, 0.0, "{id}");
        for port in e.ports() {
            let view = state
                .terminal(port.name)
                .ok_or_else(|| clp_plant::Error::Port(format!("{id}/{} sem borne", port.name)))?;
            assert_eq!(view.direction, port.direction, "{id}/{}", port.name);
        }
    }
    let panel = engine("panel")?.terminal_state();
    let estop = view(&panel, "estop")?;
    assert_eq!(estop.device, FieldDevice::EmergencyStop);
    assert_eq!(estop.contact, ContactForm::NormallyClosed);
    assert_eq!(estop.voltage, 24.0);
    assert!(estop.energized && estop.contact_closed);
    let start = view(&panel, "start")?;
    assert_eq!(start.device, FieldDevice::PushButton);
    assert_eq!(start.contact, ContactForm::NormallyOpen);
    assert_eq!(start.voltage, 0.0);
    assert_eq!(view(&panel, "sel_auto")?.device, FieldDevice::Selector);
    assert_eq!(view(&panel, "thermal")?.device, FieldDevice::ThermalRelay);
    assert_eq!(view(&panel, "main")?.device, FieldDevice::ContactorCoil);

    let tank = engine("tank")?.terminal_state();
    assert_eq!(view(&tank, "high")?.device, FieldDevice::LimitSwitch);
    assert_eq!(view(&tank, "level")?.device, FieldDevice::AnalogTransmitter);
    assert_eq!(view(&tank, "valve")?.device, FieldDevice::Solenoid);
    let traffic = engine("traffic")?.terminal_state();
    assert_eq!(view(&traffic, "green_a")?.device, FieldDevice::Lamp);
    let conveyor = engine("conveyor")?.terminal_state();
    assert_eq!(view(&conveyor, "entry")?.device, FieldDevice::PnpSensor);
    Ok(())
}

#[test]
fn emergency_contact_and_wire_faults_change_terminal_voltage() -> Result<(), clp_plant::Error> {
    let mut e = engine("panel")?;
    e.set_control("estop", Bool(false))?;
    let pressed = e.terminal_state();
    let estop = view(&pressed, "estop")?;
    assert_eq!(estop.voltage, 0.0);
    assert!(!estop.energized && !estop.contact_closed);
    assert_eq!(e.signal("estop")?, Bool(false));

    e.set_control("estop", Bool(true))?;
    assert_eq!(e.signal("estop")?, Bool(true));
    e.inject_terminal("estop", TerminalFault::OpenCircuit)?;
    assert_eq!(e.signal("estop")?, Bool(false));
    assert_eq!(e.terminal_fault("estop")?, TerminalFault::OpenCircuit);
    let broken = e.terminal_state();
    let estop = view(&broken, "estop")?;
    assert_eq!(estop.voltage, 0.0);
    assert!(!estop.energized);
    assert!(
        estop.contact_closed,
        "the physical NC contact is still closed"
    );
    assert_eq!(estop.fault, Some(Fault::BrokenWire));

    e.set_control("estop", Bool(false))?;
    e.inject_terminal("estop", TerminalFault::ShortTo24V)?;
    assert_eq!(e.signal("estop")?, Bool(true));
    let shorted = e.terminal_state();
    let estop = view(&shorted, "estop")?;
    assert_eq!(estop.voltage, 24.0);
    assert!(estop.energized);
    assert!(!estop.contact_closed, "the short bypasses the open contact");
    assert_eq!(estop.fault, Some(Fault::ShortTo24V));

    e.inject_terminal("estop", TerminalFault::Normal)?;
    assert_eq!(e.signal("estop")?, Bool(false));
    assert_eq!(e.terminal_fault("estop")?, TerminalFault::Normal);
    let clear = e.terminal_state();
    let estop = view(&clear, "estop")?;
    assert_eq!(estop.voltage, 0.0);
    assert_eq!(estop.fault, None);
    Ok(())
}

#[test]
fn terminal_faults_cover_analog_sensors_and_stuck_values() -> Result<(), clp_plant::Error> {
    let mut e = engine("tank")?;
    let pump = Signals::from([("pump".into(), Bool(true))]);
    for _ in 0..100 {
        e.drive(&pump)?;
        e.step()?;
    }
    let held = e.signal("level")?;
    assert!(held.as_number() > 15.0);
    e.inject_terminal("level", TerminalFault::StuckSensor)?;
    assert_eq!(e.signal("level")?, held);
    let view = e
        .terminal_state()
        .terminal("level")
        .cloned()
        .ok_or_else(|| clp_plant::Error::Port("level".into()))?;
    assert!(view.voltage > 0.0 && view.voltage <= 10.0);
    assert_eq!(view.fault, Some(Fault::Frozen));
    for _ in 0..100 {
        e.drive(&pump)?;
        e.step()?;
    }
    assert_eq!(e.signal("level")?, held);
    assert!(e.state()["volume"].as_number() > held.as_number());

    e.inject_terminal("level", TerminalFault::ShortTo24V)?;
    assert_eq!(e.signal("level")?, Real(100.0));
    let shorted = e
        .terminal_state()
        .terminal("level")
        .cloned()
        .ok_or_else(|| clp_plant::Error::Port("level".into()))?;
    assert_eq!(shorted.voltage, 24.0);

    e.inject_terminal("level", TerminalFault::OpenCircuit)?;
    assert_eq!(e.signal("level")?, Real(0.0));
    let open = e
        .terminal_state()
        .terminal("level")
        .cloned()
        .ok_or_else(|| clp_plant::Error::Port("level".into()))?;
    assert_eq!(open.voltage, 0.0);
    assert!(!open.energized);
    Ok(())
}

#[test]
fn npn_sensor_and_contactor_auxiliary_can_be_configured() -> Result<(), clp_plant::Error> {
    let mut e = engine("tank")?;
    e.configure_terminal("high", FieldDevice::NpnSensor, ContactForm::NormallyOpen)?;
    // An NPN sensor sinks to 0 V when active; at rest the input is pulled high.
    assert_eq!(e.signal("high")?, Bool(true));
    let view = e
        .terminal_state()
        .terminal("high")
        .cloned()
        .ok_or_else(|| clp_plant::Error::Port("high".into()))?;
    assert_eq!(view.device, FieldDevice::NpnSensor);
    assert_eq!(view.voltage, 24.0);
    let pump = Signals::from([("pump".into(), Bool(true))]);
    while e.signal("high")? != Bool(false) && e.time_ms < 30_000 {
        e.drive(&pump)?;
        e.step()?;
    }
    // The plant reports high (detected); the NPN output pulls the terminal low.
    assert!(e.state()["volume"].as_number() >= 80.0);
    assert_eq!(e.signal("high")?, Bool(false));
    let detected = e
        .terminal_state()
        .terminal("high")
        .cloned()
        .ok_or_else(|| clp_plant::Error::Port("high".into()))?;
    assert_eq!(detected.voltage, 0.0);

    e.configure_terminal("low", FieldDevice::ContactorAux, ContactForm::NormallyOpen)?;
    let aux = e
        .terminal_state()
        .terminal("low")
        .cloned()
        .ok_or_else(|| clp_plant::Error::Port("low".into()))?;
    assert_eq!(aux.device, FieldDevice::ContactorAux);
    Ok(())
}

#[test]
fn hardware_interlock_blocks_coil_with_series_nc_contact() -> Result<(), clp_plant::Error> {
    let mut e = engine("star_delta")?;
    e.add_interlock("star", "delta")?;
    assert_eq!(e.interlocks().len(), 1);
    assert_eq!(e.interlocks()[0].coil, "star");
    assert_eq!(e.interlocks()[0].series_nc, "delta");

    let mut commands = Signals::from([("delta".into(), Bool(true))]);
    e.drive(&commands)?;
    assert_eq!(e.signal("delta")?, Bool(true));
    assert_eq!(e.signal("star")?, Bool(false));
    let state = e.terminal_state();
    let star = view(&state, "star")?;
    let delta = view(&state, "delta")?;
    assert!(star.interlock_blocked);
    assert_eq!(star.voltage, 0.0);
    assert!(!star.energized);
    assert_eq!(delta.voltage, 24.0);
    assert!(delta.energized);

    commands.insert("star".into(), Bool(true));
    e.drive(&commands)?;
    assert_eq!(e.signal("delta")?, Bool(true));
    assert_eq!(e.signal("star")?, Bool(false), "K2 NC keeps K1 open");

    commands.insert("delta".into(), Bool(false));
    e.drive(&commands)?;
    assert_eq!(e.signal("delta")?, Bool(false));
    assert_eq!(e.signal("star")?, Bool(true), "K2 released, K1 can close");

    assert!(e.add_interlock("start", "delta").is_err());
    assert!(e.add_interlock("star", "star").is_err());
    Ok(())
}

#[test]
fn terminal_faults_reuse_existing_engine_faults_and_aliases() -> Result<(), clp_plant::Error> {
    assert_eq!("open_circuit".parse::<Fault>()?, Fault::BrokenWire);
    assert_eq!("short_to_24v".parse::<Fault>()?, Fault::ShortTo24V);
    assert_eq!("stuck_sensor".parse::<Fault>()?, Fault::Frozen);
    assert_eq!(Fault::ShortTo24V.key(), "short_to_24v");
    for fault in TerminalFault::ALL {
        assert_eq!(fault.key().parse::<TerminalFault>()?, fault);
        assert_eq!(
            TerminalFault::from_fault(fault.to_fault()),
            fault,
            "{fault:?}"
        );
    }
    let mut e = engine("panel")?;
    e.inject_terminal("start", TerminalFault::ShortTo24V)?;
    assert_eq!(e.signal("start")?, Bool(true));
    e.inject_terminal("start", TerminalFault::OpenCircuit)?;
    assert_eq!(e.signal("start")?, Bool(false));

    let mut e = engine("conveyor")?;
    let belt = Signals::from([("belt".into(), Bool(true))]);
    e.drive(&belt)?;
    let on = e
        .terminal_state()
        .terminal("belt")
        .cloned()
        .ok_or_else(|| clp_plant::Error::Port("belt".into()))?;
    assert_eq!(on.voltage, 24.0);
    assert!(on.energized && on.contact_closed);
    e.inject_terminal("belt", TerminalFault::OpenCircuit)?;
    e.drive(&belt)?;
    let off = e
        .terminal_state()
        .terminal("belt")
        .cloned()
        .ok_or_else(|| clp_plant::Error::Port("belt".into()))?;
    assert_eq!(off.voltage, 0.0);
    assert!(!off.energized);
    assert_eq!(off.fault, Some(Fault::BrokenWire));
    e.inject_terminal("belt", TerminalFault::ShortTo24V)?;
    e.drive(&Signals::new())?;
    assert_eq!(e.signal("belt")?, Bool(true));
    e.inject("power", Some(Fault::PowerLoss))?;
    let blackout = e.terminal_state();
    assert_eq!(blackout.source_plus_voltage, 0.0);
    assert_eq!(view(&blackout, "belt")?.voltage, 0.0);
    Ok(())
}
