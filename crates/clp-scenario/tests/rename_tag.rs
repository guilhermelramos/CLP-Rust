//! Renaming a tag reaches the whole project, scenarios included.
use clp_scenario::{
    Action, Assertion, AssertionKind, ContactForm, Event, IoElement, IoKind, LESSONS, Project,
    Scalar, Simulation, TagMeta, verify,
};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

#[test]
fn a_lesson_still_verifies_after_renaming_a_tag_its_assertions_use() -> Result {
    let mut project = LESSONS
        .iter()
        .find(|l| l.id == "coldroom")
        .ok_or("aula coldroom")?
        .project()?;
    let before = verify(&project)?;
    assert!(before.passed());
    project.rename_tag("COMP", "COMPRESSOR")?;
    assert!(project.tags.contains_key("COMPRESSOR") && !project.tags.contains_key("COMP"));
    assert!(project.scenarios[0].assertions.iter().all(|check| {
        !check
            .expr
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .any(|t| t == "COMP")
    }));
    let after = verify(&project)?;
    assert!(after.passed());
    assert_eq!(after.checks.len(), before.checks.len());
    Ok(())
}

#[test]
fn events_retain_copies_and_meta_follow_the_new_name() -> Result {
    let mut project = Project::free("Livre", "siemens")?;
    project.add_io(IoElement::new(
        "go",
        IoKind::Button {
            form: ContactForm::NormallyOpen,
            latching: false,
        },
    ))?;
    project.add_io(IoElement::new("lamp", IoKind::Lamp))?;
    project.tags.insert("KEEP".into(), "M0.0".into());
    project.tag_meta.insert(
        "KEEP".into(),
        TagMeta {
            initial: None,
            comment: "kept".into(),
        },
    );
    let scenario = &mut project.scenarios[0];
    scenario.tags = project.tags.clone();
    scenario.wiring = project.wiring.clone();
    scenario.retain = vec!["KEEP".into()];
    scenario.events = vec![
        Event {
            at_ms: 0,
            action: Action::Set,
            target: "GO".into(),
            value: Some(Scalar::Boolean(true)),
            fault: None,
        },
        Event {
            at_ms: 10,
            action: Action::Set,
            target: "KEEP".into(),
            value: Some(Scalar::Boolean(true)),
            fault: None,
        },
    ];
    scenario.assertions = vec![Assertion {
        kind: AssertionKind::Always,
        at_ms: None,
        expr: "!(KEEP && port.lamp)".into(),
        message: String::new(),
        hints: vec![],
    }];
    project.rename_tag("GO", "PARTIDA")?;
    project.rename_tag("KEEP", "GUARDA")?;
    let scenario = &project.scenarios[0];
    assert_eq!(scenario.retain, ["GUARDA"]);
    assert_eq!(scenario.events[0].target, "PARTIDA");
    assert_eq!(scenario.events[1].target, "GUARDA");
    assert_eq!(scenario.assertions[0].expr, "!(GUARDA && port.lamp)");
    assert!(scenario.tags.contains_key("GUARDA") && !scenario.tags.contains_key("KEEP"));
    assert!(scenario.tags.contains_key("PARTIDA"));
    assert_eq!(project.tag_meta["GUARDA"].comment, "kept");
    assert_eq!(project.wiring.get("go"), scenario.wiring.get("go"));
    Simulation::new(&project)?;
    Ok(())
}

#[test]
fn a_failed_rename_changes_nothing() -> Result {
    let mut project = LESSONS
        .iter()
        .find(|l| l.id == "coldroom")
        .ok_or("aula coldroom")?
        .project()?;
    let snapshot = project.clone();
    assert!(project.rename_tag("COMP", "HEATER").is_err());
    assert!(project.rename_tag("NOPE", "OTHER").is_err());
    assert!(project.rename_tag("COMP", "I0.0").is_err());
    assert_eq!(project, snapshot);
    Ok(())
}
