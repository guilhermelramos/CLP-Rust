//! Migrates field-contact events from the legacy electrical-level encoding (`.clpsim` v1 and
//! bare RON) to the device-position encoding of current projects, keeping the same behavior.
use clp_plant::{ContactForm, IoElement, IoKind};
use clp_scenario::{
    Action, Assertion, AssertionKind, CLPSIM_FORMAT_VERSION, Event, LESSONS, Project, Scalar,
    verify,
};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn legacy_version(text: String) -> Result<String> {
    let header = format!("format_version: {CLPSIM_FORMAT_VERSION}");
    assert!(text.contains(&header), "missing header in:\n{text}");
    let legacy = text.replacen(&header, "format_version: 1", 1);
    assert!(legacy.contains("format_version: 1"));
    Ok(legacy)
}

/// Free panel with one NF pushbutton driving a lamp, pressed at 100 ms.
fn nf_button_project() -> Result<Project> {
    let mut project = Project::free("Migração NF", "iec")?;
    project.add_io(IoElement::new(
        "btn",
        IoKind::Button {
            form: ContactForm::NormallyClosed,
            latching: false,
        },
    ))?;
    project.add_io(IoElement::new("lamp", IoKind::Lamp))?;
    project.program = "NO(BTN) COIL(LAMP)".parse()?;
    project.scenarios[0].duration_ms = 300;
    project.scenarios[0].events.push(Event {
        at_ms: 100,
        action: Action::Set,
        target: "btn".into(),
        value: Some(Scalar::Boolean(true)),
        fault: None,
    });
    project.scenarios[0].assertions.push(Assertion {
        kind: AssertionKind::At,
        at_ms: Some(50),
        expr: "LAMP".into(),
        message: "NF em repouso fecha o campo e mantém a lâmpada acesa.".into(),
        hints: vec![],
    });
    project.scenarios[0].assertions.push(Assertion {
        kind: AssertionKind::At,
        at_ms: Some(200),
        expr: "!LAMP".into(),
        message: "Botoeira NF acionada abre o campo e apaga a lâmpada.".into(),
        hints: vec![],
    });
    Ok(project)
}

#[test]
fn clpsim_v1_migrates_normally_closed_events_to_device_positions() -> Result {
    let project = nf_button_project()?;
    assert!(verify(&project)?.passed());

    let current = project.to_clpsim()?;
    assert!(current.contains(&format!("format_version: {CLPSIM_FORMAT_VERSION}")));
    assert_eq!(Project::parse_clpsim(&current)?, project);

    // A version 1 file stored the electrical level: pressed NF was `false`.
    let mut legacy = project.clone();
    legacy.scenarios[0].events[0].value = Some(Scalar::Boolean(false));
    let v1 = legacy_version(legacy.to_clpsim()?)?;
    let migrated = Project::parse_clpsim(&v1)?;
    assert_eq!(migrated, project);
    assert!(verify(&migrated)?.passed());
    Ok(())
}

#[test]
fn legacy_ron_keeps_its_electrical_encoding_and_migrates_on_load() -> Result {
    let project = nf_button_project()?;
    let ron = project.to_ron()?;
    assert!(!ron.contains("format_version"));
    // RON stays in the legacy encoding: the pressed NF button is written as electrical 0.
    assert!(
        ron.contains("value: Some(false)"),
        "expected legacy electrical value in:\n{ron}"
    );
    assert_eq!(Project::parse_ron(&ron)?, project);
    assert!(verify(&Project::parse_ron(&ron)?)?.passed());

    let dir = tempfile::tempdir()?;
    let path = dir.path().join("legado.ron");
    project.save(&path)?;
    assert_eq!(Project::load(&path)?, project);
    Ok(())
}

#[test]
fn builtin_estop_v1_migration_preserves_the_panel_scenario() -> Result {
    let panel = LESSONS
        .iter()
        .find(|lesson| lesson.id == "panel")
        .ok_or("panel lesson missing")?
        .project()?;
    assert!(verify(&panel)?.passed());

    let mut legacy = panel.clone();
    let mut flipped = 0;
    for event in &mut legacy.scenarios[0].events {
        if event.action == Action::Set
            && event.target == "estop"
            && let Some(Scalar::Boolean(value)) = event.value
        {
            event.value = Some(Scalar::Boolean(!value));
            flipped += 1;
        }
    }
    assert!(flipped >= 2, "panel scenario drives the emergency stop");
    let v1 = legacy_version(legacy.to_clpsim()?)?;
    let migrated = Project::parse_clpsim(&v1)?;
    assert_eq!(migrated, panel);
    assert!(verify(&migrated)?.passed());
    Ok(())
}

#[test]
fn migration_flips_only_normally_closed_set_events_by_address_and_keeps_force() -> Result {
    let mut project = Project::free("Endereço e tag", "iec")?;
    project.add_io(IoElement::new(
        "botao",
        IoKind::Button {
            form: ContactForm::NormallyClosed,
            latching: false,
        },
    ))?;
    project.add_io(IoElement::new(
        "liga",
        IoKind::Button {
            form: ContactForm::NormallyOpen,
            latching: false,
        },
    ))?;
    let address = project.wiring["botao"].clone();
    project.scenarios[0].events = vec![
        Event {
            at_ms: 100,
            action: Action::Set,
            target: "BOTAO".into(),
            value: Some(Scalar::Boolean(true)),
            fault: None,
        },
        Event {
            at_ms: 200,
            action: Action::Set,
            target: address.clone(),
            value: Some(Scalar::Boolean(false)),
            fault: None,
        },
        Event {
            at_ms: 300,
            action: Action::Set,
            target: "liga".into(),
            value: Some(Scalar::Boolean(true)),
            fault: None,
        },
        Event {
            at_ms: 400,
            action: Action::Force,
            target: "botao".into(),
            value: Some(Scalar::Boolean(false)),
            fault: None,
        },
    ];

    let mut legacy = project.clone();
    legacy.scenarios[0].events[0].value = Some(Scalar::Boolean(false));
    legacy.scenarios[0].events[1].value = Some(Scalar::Boolean(true));
    let v1 = legacy_version(legacy.to_clpsim()?)?;
    let migrated = Project::parse_clpsim(&v1)?;
    assert_eq!(migrated, project);

    let ron = project.to_ron()?;
    // Legacy RON writes electrical values: the operated NF button is stored as false.
    assert!(ron.contains("value: Some(false)"), "{ron}");
    assert_eq!(Project::parse_ron(&ron)?, project);
    Ok(())
}
