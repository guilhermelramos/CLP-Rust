use clp_plant::Fault;
use clp_scenario::{
    Action, Assertion, AssertionKind, Event, LESSONS, Project, Result, Scalar, Scenario,
};

#[test]
fn scenario_writes_toml_that_parses_back_for_every_lesson() -> Result<()> {
    for lesson in LESSONS {
        let scenario = Scenario::parse(lesson.scenario)?;
        let toml = scenario.to_toml()?;
        assert_eq!(Scenario::parse(&toml)?, scenario, "{}", lesson.id);
    }
    // Both optional fields exercised: a fault event and an always assertion.
    let mut scenario = Scenario::parse(LESSONS[0].scenario)?;
    scenario.events.push(Event {
        at_ms: 900,
        action: Action::Fault,
        target: "thermal".into(),
        value: None,
        fault: Some(Fault::Overload),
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
