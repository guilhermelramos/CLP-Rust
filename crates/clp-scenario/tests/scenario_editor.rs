use clp_plant::Fault;
use clp_scenario::{
    Action, AlarmConfig, AlarmPriority, Assertion, AssertionKind, Event, LESSONS, Project, Result,
    Scalar, Scenario, Simulation,
};

#[test]
fn scenario_writes_toml_that_parses_back_for_every_lesson() -> Result<()> {
    for lesson in LESSONS {
        let scenario = Scenario::parse(lesson.scenario)?;
        let toml = scenario.to_toml()?;
        assert_eq!(Scenario::parse(&toml)?, scenario, "{}", lesson.id);
    }
    // Optional fields exercised: a fault, an alarm ack, an ack_all and an always assertion.
    let mut scenario = Scenario::parse(LESSONS[0].scenario)?;
    scenario.alarms.push(AlarmConfig {
        name: "Sobrecarga".into(),
        message: "Motor em sobrecarga".into(),
        priority: AlarmPriority::High,
        tag: "START".into(),
    });
    scenario.events.push(Event {
        at_ms: 900,
        action: Action::Fault,
        target: "thermal".into(),
        value: None,
        fault: Some(Fault::Overload),
    });
    scenario.events.push(Event {
        at_ms: 920,
        action: Action::Ack,
        target: "Sobrecarga".into(),
        value: None,
        fault: None,
    });
    scenario.events.push(Event {
        at_ms: 930,
        action: Action::AckAll,
        target: String::new(),
        value: None,
        fault: None,
    });
    scenario.events.push(Event {
        at_ms: 950,
        action: Action::Release,
        target: "start".into(),
        value: None,
        fault: None,
    });
    scenario.assertions.push(Assertion {
        kind: AssertionKind::Always,
        at_ms: None,
        expr: "TRUE".into(),
        message: String::new(),
        hints: vec![],
    });
    let toml = scenario.to_toml()?;
    assert!(toml.contains("action = \"fault\""));
    assert!(toml.contains("[[alarms]]"));
    let ack = toml
        .split("action = \"ack\"")
        .nth(1)
        .and_then(|block| block.split("[[events]]").next());
    assert!(
        ack.is_some_and(|block| block.contains("target = \"Sobrecarga\"")),
        "{toml}"
    );
    let ack_all = toml
        .split("action = \"ack_all\"")
        .nth(1)
        .and_then(|block| block.split("[[events]]").next());
    assert!(
        ack_all.is_some_and(|block| !block.contains("target = ") && !block.contains("value = ")),
        "{toml}"
    );
    let release = toml
        .split("action = \"release\"")
        .nth(1)
        .and_then(|block| block.split("[[assertions]]").next());
    assert!(
        release.is_some_and(|block| !block.contains("value = ")),
        "{toml}"
    );
    let fault = toml
        .split("action = \"fault\"")
        .nth(1)
        .and_then(|block| block.split("[[events]]").next());
    assert!(
        fault.is_some_and(|block| !block.contains("value = ")),
        "{toml}"
    );
    assert_eq!(Scenario::parse(&toml)?, scenario);
    let trailing = format!("\r\n{}\r\n", toml.replace('\n', "\r\n"));
    assert_eq!(Scenario::parse(&trailing)?, scenario);
    Ok(())
}

#[test]
fn event_and_assertion_validate_alone_for_the_editor() {
    let duration = 1000;
    let ok_set = Event {
        at_ms: 100,
        action: Action::Set,
        target: "start".into(),
        value: Some(Scalar::Boolean(true)),
        fault: None,
    };
    assert!(ok_set.validate(duration).is_ok());
    assert!(ok_set.clone().validate(99).is_err());
    let empty_target = Event {
        target: "  ".into(),
        ..ok_set.clone()
    };
    assert!(empty_target.validate(duration).is_err());
    let missing_value = Event {
        value: None,
        ..ok_set.clone()
    };
    assert!(missing_value.validate(duration).is_err());
    let released = Event {
        action: Action::Release,
        value: None,
        ..ok_set.clone()
    };
    assert!(released.validate(duration).is_ok());
    let ack = Event {
        action: Action::Ack,
        target: "Sobrecarga".into(),
        value: None,
        fault: None,
        ..ok_set.clone()
    };
    assert!(ack.validate(duration).is_ok());
    let ack_without_target = Event {
        target: "  ".into(),
        ..ack.clone()
    };
    assert!(ack_without_target.validate(duration).is_err());
    let ack_with_value = Event {
        value: Some(Scalar::Boolean(true)),
        ..ack
    };
    assert!(ack_with_value.validate(duration).is_err());
    let ack_all = Event {
        action: Action::AckAll,
        target: String::new(),
        value: None,
        fault: None,
        ..ok_set.clone()
    };
    assert!(ack_all.validate(duration).is_ok());
    let ack_all_with_fault = Event {
        fault: Some(Fault::Overload),
        ..ack_all
    };
    assert!(ack_all_with_fault.validate(duration).is_err());
    let fault = Event {
        at_ms: 200,
        action: Action::Fault,
        target: "thermal".into(),
        value: None,
        fault: Some(Fault::Frozen),
    };
    assert!(fault.validate(duration).is_ok());
    let missing_fault = Event {
        fault: None,
        ..fault.clone()
    };
    assert!(missing_fault.validate(duration).is_err());

    let at = Assertion {
        kind: AssertionKind::At,
        at_ms: Some(500),
        expr: "KM == true".into(),
        message: String::new(),
        hints: vec![],
    };
    assert!(at.validate(duration).is_ok());
    assert!(at.clone().validate(499).is_err());
    let at_without_time = Assertion {
        at_ms: None,
        ..at.clone()
    };
    assert!(at_without_time.validate(duration).is_err());
    let always = Assertion {
        kind: AssertionKind::Always,
        at_ms: None,
        expr: "TRUE".into(),
        message: String::new(),
        hints: vec![],
    };
    assert!(always.validate(duration).is_ok());
    let always_with_time = Assertion {
        at_ms: Some(0),
        ..always.clone()
    };
    assert!(always_with_time.validate(duration).is_err());
    let empty = Assertion {
        expr: "  ".into(),
        ..at
    };
    assert!(empty.validate(duration).is_err());
}

#[test]
fn expressions_validate_without_running_the_scenario()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    let project = Project::load(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/scenarios/motor.toml"),
    )?;
    Scenario::validate_expressions(&project)?;
    let mut bad = project.clone();
    bad.scenarios[0].assertions.push(Assertion {
        kind: AssertionKind::At,
        at_ms: Some(200),
        expr: "KM &&".into(),
        message: String::new(),
        hints: vec![],
    });
    assert!(Scenario::validate_expressions(&bad).is_err());
    let Some(last) = bad.scenarios[0].assertions.last_mut() else {
        return Err("missing appended assertion".into());
    };
    last.expr = "NAO_EXISTE == true".into();
    let Err(error) = Scenario::validate_expressions(&bad) else {
        return Err("unknown variable should fail".into());
    };
    let error = error.to_string();
    assert!(error.contains("NAO_EXISTE"), "{error}");
    Ok(())
}

#[test]
fn events_and_assertions_validate_against_the_simulation()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    let project = Project::load(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/scenarios/motor.toml"),
    )?;
    let sim = Simulation::new(&project)?;
    let set_start = Event {
        at_ms: 100,
        action: Action::Set,
        target: "start".into(),
        value: Some(Scalar::Boolean(true)),
        fault: None,
    };
    sim.validate_event(&set_start)?;
    let force_main = Event {
        action: Action::Force,
        target: "main".into(),
        ..set_start.clone()
    };
    sim.validate_event(&force_main)?;
    let release_main = Event {
        action: Action::Release,
        target: "main".into(),
        value: None,
        fault: None,
        ..set_start.clone()
    };
    sim.validate_event(&release_main)?;
    let set_main = Event {
        action: Action::Set,
        target: "main".into(),
        ..set_start.clone()
    };
    let Err(error) = sim.validate_event(&set_main) else {
        return Err("SET on an output actuator must be rejected".into());
    };
    assert!(
        error.to_string().contains("SET inválido em main"),
        "{error}"
    );
    let set_sensor = Event {
        target: "running".into(),
        ..set_start.clone()
    };
    let Err(error) = sim.validate_event(&set_sensor) else {
        return Err("SET on a sensor port must be rejected".into());
    };
    assert!(
        error.to_string().contains("não é um comando da planta"),
        "{error}"
    );
    let unknown = Event {
        target: "NAO_EXISTE".into(),
        ..set_start.clone()
    };
    assert!(sim.validate_event(&unknown).is_err());
    let wrong_type = Event {
        value: Some(Scalar::Integer(1)),
        ..set_start.clone()
    };
    assert!(sim.validate_event(&wrong_type).is_err());

    let fault_thermal = Event {
        at_ms: 300,
        action: Action::Fault,
        target: "thermal".into(),
        value: None,
        fault: Some(Fault::Overload),
    };
    sim.validate_event(&fault_thermal)?;
    let clear_thermal = Event {
        action: Action::Clear,
        fault: None,
        ..fault_thermal.clone()
    };
    sim.validate_event(&clear_thermal)?;
    let bad_power_fault = Event {
        target: "power".into(),
        fault: Some(Fault::Overload),
        ..fault_thermal.clone()
    };
    assert!(sim.validate_event(&bad_power_fault).is_err());
    let power_loss = Event {
        target: "power".into(),
        fault: Some(Fault::PowerLoss),
        ..fault_thermal.clone()
    };
    sim.validate_event(&power_loss)?;

    // Internal writable memory accepts SET, but forcing it fails at runtime.
    let mut with_marker = project.clone();
    with_marker.tags.insert("AUX".into(), "M0.0".into());
    with_marker.scenarios[0]
        .tags
        .insert("AUX".into(), "M0.0".into());
    let sim = Simulation::new(&with_marker)?;
    let set_aux = Event {
        target: "AUX".into(),
        value: Some(Scalar::Boolean(true)),
        ..set_start.clone()
    };
    sim.validate_event(&set_aux)?;
    let force_aux = Event {
        action: Action::Force,
        ..set_aux.clone()
    };
    let Err(error) = sim.validate_event(&force_aux) else {
        return Err("forcing internal memory must be rejected".into());
    };
    assert!(error.to_string().contains("Somente E/S"), "{error}");

    let ok = Assertion {
        kind: AssertionKind::At,
        at_ms: Some(100),
        expr: "KM == true".into(),
        message: String::new(),
        hints: vec![],
    };
    ok.validate_expression(&sim)?;
    let bad_syntax = Assertion {
        expr: "KM &&".into(),
        ..ok.clone()
    };
    assert!(bad_syntax.validate_expression(&sim).is_err());
    let bad_name = Assertion {
        expr: "NAO_EXISTE == true".into(),
        ..ok
    };
    let error = bad_name
        .validate_expression(&sim)
        .err()
        .ok_or("unknown variable must be rejected")?
        .to_string();
    assert!(error.contains("NAO_EXISTE"), "{error}");
    Ok(())
}
