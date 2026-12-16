use clp_scenario::{
    ContactForm, DeviceSymbol, Error, IoElement, IoKind, LESSONS, Project, electrical, schematic,
};

fn svg(id: &str) -> Result<String, Error> {
    let lesson = LESSONS
        .iter()
        .find(|lesson| lesson.id == id)
        .ok_or_else(|| Error::Invalid(format!("Aula {id} não empacotada")))?;
    schematic(&lesson.project()?)
}

#[test]
fn every_lesson_gives_a_well_formed_svg_with_all_wired_addresses()
-> Result<(), Box<dyn std::error::Error>> {
    for lesson in LESSONS.iter() {
        let project = lesson.project()?;
        let text = schematic(&project)?;
        let document = roxmltree::Document::parse(&text)?;
        assert_eq!(
            document.root_element().tag_name().name(),
            "svg",
            "{}",
            lesson.id
        );
        for address in project.wiring.values() {
            assert!(
                text.contains(&format!(">{address}<")),
                "{}: {address}",
                lesson.id
            );
        }
        assert_eq!(text, schematic(&lesson.project()?)?, "{}", lesson.id);
    }
    Ok(())
}

#[test]
fn star_delta_shows_the_three_contactors_and_the_power_circuit() -> Result<(), Error> {
    let text = svg("star_delta")?;
    for part in [
        "Circuito de força",
        "Circuito de comando",
        "K1",
        "K2",
        "K3",
        "F1",
        "U1",
        "W2",
    ] {
        assert!(text.contains(&format!(">{part}")), "{part}");
    }
    assert!(text.contains("contator triângulo"));
    Ok(())
}

#[test]
fn plants_without_a_main_contactor_have_only_the_control_circuit() -> Result<(), Error> {
    let text = svg("tank")?;
    assert!(text.contains("Circuito de comando"));
    assert!(!text.contains("Circuito de força"));
    assert!(text.contains(">K1 · PUMP<"));
    assert!(text.contains(">Y1 · VALVE<"));
    Ok(())
}

#[test]
fn text_from_the_scenario_is_escaped() -> Result<(), Box<dyn std::error::Error>> {
    let lesson = LESSONS
        .iter()
        .find(|lesson| lesson.id == "motor")
        .ok_or("motor")?;
    let mut project = lesson.project()?;
    project.scenarios[0].name = "A & B <x>".into();
    let text = schematic(&project)?;
    roxmltree::Document::parse(&text)?;
    assert!(text.contains("A &amp; B &lt;x&gt;"));
    Ok(())
}

#[test]
fn structured_devices_match_the_drawing_and_wiring() -> Result<(), Error> {
    for lesson in LESSONS.iter() {
        let project = lesson.project()?;
        let model = electrical(&project)?;
        let text = schematic(&project)?;
        for device in model.inputs.iter().chain(&model.outputs) {
            assert!(
                project.wiring.values().any(|a| a == &device.address),
                "{}: {}",
                lesson.id,
                device.name
            );
            assert!(
                text.contains(&format!(">{} · {}<", device.name, device.label)),
                "{}: {}",
                lesson.id,
                device.name
            );
        }
        assert_eq!(
            model.motor.is_some(),
            text.contains("Circuito de força"),
            "{}",
            lesson.id
        );
        assert_eq!(model, electrical(&lesson.project()?)?, "{}", lesson.id);
    }
    let model = electrical(
        &LESSONS
            .iter()
            .find(|l| l.id == "star_delta")
            .ok_or_else(|| Error::Invalid("star_delta".into()))?
            .project()?,
    )?;
    assert!(model.motor.is_some_and(|m| m.star_delta && m.thermal));
    assert!(
        model
            .outputs
            .iter()
            .any(|d| d.name == "K3" && d.symbol == DeviceSymbol::Coil)
    );
    Ok(())
}

#[test]
fn every_device_has_the_symbol_of_its_port_and_only_a_port_that_rests_at_one_is_normally_closed()
-> Result<(), Box<dyn std::error::Error>> {
    use clp_core::Value;
    use clp_plant::Direction;
    for lesson in LESSONS.iter() {
        let project = lesson.project()?;
        let model = electrical(&project)?;
        let engine = project.engine()?;
        for device in model.inputs.iter().chain(&model.outputs) {
            let port = engine
                .ports()
                .iter()
                .find(|p| p.name == device.port)
                .ok_or_else(|| format!("{}: porta {}", lesson.id, device.port))?;
            let analog = !matches!(port.initial, Value::Bool(_));
            let expected = match (port.direction, port.name) {
                (Direction::Control, _) if analog => DeviceSymbol::Analog,
                (Direction::Control, "estop") => DeviceSymbol::PushNc,
                (Direction::Control, "car") => DeviceSymbol::Sensor,
                // Maintained two-position switches: the lift permit and the oven AUTO/MANUAL switch.
                (Direction::Control, "permit" | "automatic") => DeviceSymbol::Selector,
                (Direction::Control, name) if name.starts_with("sel_") => DeviceSymbol::Selector,
                (Direction::Control, _) => DeviceSymbol::Push,
                (Direction::Sensor, "thermal") => DeviceSymbol::Thermal,
                (Direction::Sensor, _) if analog => DeviceSymbol::Analog,
                (Direction::Sensor, _) => DeviceSymbol::Sensor,
                (Direction::Actuator, _) if analog => DeviceSymbol::Drive,
                (Direction::Actuator, name) if name.starts_with("horn") => DeviceSymbol::Horn,
                (Direction::Actuator, _) => device.symbol,
            };
            assert_eq!(device.symbol, expected, "{}: {}", lesson.id, device.port);
            assert_eq!(
                device.normally_closed,
                device.symbol == DeviceSymbol::PushNc && port.initial == Value::Bool(true),
                "{}: {}",
                lesson.id,
                device.port
            );
            if device.port == "estop" {
                assert!(device.normally_closed, "{}: estop rests closed", lesson.id);
            }
        }
    }
    Ok(())
}

#[test]
fn indicator_lamps_and_analog_controls_get_their_own_symbols()
-> Result<(), Box<dyn std::error::Error>> {
    let symbol = |lesson: &str,
                  port: &str,
                  input: bool|
     -> Result<Option<DeviceSymbol>, Box<dyn std::error::Error>> {
        let lesson = LESSONS
            .iter()
            .find(|item| item.id == lesson)
            .ok_or("aula ausente")?;
        let model = electrical(&lesson.project()?)?;
        let devices = if input { &model.inputs } else { &model.outputs };
        Ok(devices.iter().find(|d| d.port == port).map(|d| d.symbol))
    };
    // A lamp is an H, never the coil of a contactor.
    for (lesson, port) in [
        ("filling", "batch"),
        ("pumps", "alarm"),
        ("parking", "full_sign"),
        ("coldroom", "warning"),
        ("gate", "lamp"),
        ("panel", "lamp_run"),
        ("traffic", "walk"),
    ] {
        assert_eq!(
            symbol(lesson, port, false)?,
            Some(DeviceSymbol::Lamp),
            "{lesson}: {port}"
        );
    }
    // The compressor, the pumps and the belts are still contactor coils.
    for (lesson, port) in [
        ("coldroom", "compressor"),
        ("pumps", "pump1"),
        ("filling", "belt"),
    ] {
        assert_eq!(
            symbol(lesson, port, false)?,
            Some(DeviceSymbol::Coil),
            "{lesson}: {port}"
        );
    }
    // The oven sliders are analog signals; the car at the gate is a photocell.
    for port in ["manual", "setpoint"] {
        assert_eq!(
            symbol("oven", port, true)?,
            Some(DeviceSymbol::Analog),
            "oven: {port}"
        );
    }
    assert_eq!(symbol("gate", "car", true)?, Some(DeviceSymbol::Sensor));
    Ok(())
}

/// A command that powers up at 1 and is not the emergency stop is a maintained switch (T-24).
#[test]
fn the_oven_automatic_switch_is_drawn_as_a_selector() -> Result<(), Box<dyn std::error::Error>> {
    let oven = LESSONS
        .iter()
        .find(|lesson| lesson.id == "oven")
        .ok_or("aula oven")?
        .project()?;
    let model = electrical(&oven)?;
    let automatic = model
        .inputs
        .iter()
        .find(|device| device.port == "automatic")
        .ok_or("automatic")?;
    assert_eq!(automatic.symbol, DeviceSymbol::Selector);
    assert!(!automatic.normally_closed);
    Ok(())
}

/// A free panel draws each command from the kind of its device, whatever the power-up value or
/// the name (T-28): the NC pushbutton keeps its NF mark and every selector position is a selector.
#[test]
fn a_free_panel_draws_its_commands_from_the_device_kind() -> Result<(), Box<dyn std::error::Error>>
{
    let mut project = Project::free("Livre", "siemens")?;
    for (name, kind) in [
        (
            "go",
            IoKind::Button {
                form: ContactForm::NormallyOpen,
                latching: false,
            },
        ),
        (
            "stop",
            IoKind::Button {
                form: ContactForm::NormallyClosed,
                latching: false,
            },
        ),
        ("chave", IoKind::Switch),
        ("seletora", IoKind::Selector { positions: 3 }),
        (
            "sel_dose",
            IoKind::Button {
                form: ContactForm::NormallyOpen,
                latching: false,
            },
        ),
        (
            "estop",
            IoKind::Button {
                form: ContactForm::NormallyOpen,
                latching: false,
            },
        ),
        ("pot", IoKind::Potentiometer),
        ("lamp", IoKind::Lamp),
    ] {
        project.add_io(IoElement::new(name, kind))?;
    }
    let model = electrical(&project)?;
    let find = |port: &str| {
        model
            .inputs
            .iter()
            .find(|device| device.port == port)
            .ok_or_else(|| format!("sem o dispositivo {port}"))
    };
    for (port, symbol, nc) in [
        ("go", DeviceSymbol::Push, false),
        ("stop", DeviceSymbol::PushNc, true),
        ("chave", DeviceSymbol::Selector, false),
        ("seletora_1", DeviceSymbol::Selector, false),
        ("seletora_2", DeviceSymbol::Selector, false),
        ("seletora_3", DeviceSymbol::Selector, false),
        // Neither the `sel_` prefix nor the name `estop` decide: the device kind does.
        ("sel_dose", DeviceSymbol::Push, false),
        ("estop", DeviceSymbol::Push, false),
        ("pot", DeviceSymbol::Analog, false),
    ] {
        let device = find(port)?;
        assert_eq!(device.symbol, symbol, "{port}");
        assert_eq!(device.normally_closed, nc, "{port}");
    }
    Ok(())
}
