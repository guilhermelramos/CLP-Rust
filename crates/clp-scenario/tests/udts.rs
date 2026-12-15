use clp_core::{Address, Area, DataType, Mode, Value};
use clp_ladder::{UdtDef, UdtDefs, resolve_typed};
use clp_profiles::Profile;
use clp_scenario::{Assertion, AssertionKind, Project, Simulation, TagMeta, run, verify};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn motor_defs() -> UdtDefs {
    [(
        "Motor".into(),
        UdtDef {
            fields: [
                ("Run".into(), DataType::Bool),
                ("Fault".into(), DataType::Bool),
                ("Speed".into(), DataType::Int),
                ("Current".into(), DataType::Real),
                ("Seconds".into(), DataType::Time),
            ]
            .into(),
        },
    )]
    .into()
}

fn udt_project() -> Result<Project> {
    let mut p = Project::free("UDT", "siemens")?;
    p.udts = motor_defs();
    p.tags.insert("Motor1".into(), "Motor".into());
    p.tags.insert("Motor2".into(), "Motor".into());
    p.tags.insert("Start".into(), "I0.0".into());
    p.program = "MOVE(25, Motor1.Speed)\nNO($ON) COIL(Motor1.Run)\nNO(Motor1.Run) MOVE(Motor1.Speed, Motor2.Speed)"
        .parse()?;
    Ok(p)
}

#[test]
fn udts_round_trip_in_ron_and_keep_legacy_projects_clean() -> Result {
    let p = udt_project()?;
    let encoded = p.to_ron()?;
    assert!(encoded.contains("udts:"), "{encoded}");
    assert!(encoded.contains("\"Motor\""), "{encoded}");
    let reloaded = Project::parse_ron(&encoded)?;
    assert_eq!(reloaded, p);
    assert_eq!(reloaded.udts, p.udts);

    // Projects without UDTs keep the same RON shape as before L5.
    let plain = Project::free("Sem UDT", "iec")?;
    let encoded_plain = plain.to_ron()?;
    assert!(!encoded_plain.contains("udts"), "{encoded_plain}");
    assert_eq!(Project::parse_ron(&encoded_plain)?, plain);

    // Invalid type or field names are rejected at load time too.
    let mut bad = p.clone();
    bad.udts.insert(
        "Motor".into(),
        UdtDef {
            fields: [("1bad".into(), DataType::Bool)].into(),
        },
    );
    assert!(Project::parse_ron(&bad.to_ron()?).is_err());
    Ok(())
}

#[test]
fn simulation_observes_udt_fields_and_ticks_logic() -> Result {
    let p = udt_project()?;
    let mut sim = Simulation::new(&p)?;
    sim.mode(Mode::Run)?;
    sim.tick(false)?;
    let run = sim.variable("Motor1.Run")?;
    assert_eq!(sim.observe(&run)?, Value::Bool(true));
    let speed = sim.variable("Motor1.Speed")?;
    assert_eq!(sim.observe(&speed)?, Value::Int(25));
    let other = sim.variable("Motor2.Speed")?;
    assert_eq!(sim.observe(&other)?, Value::Int(25));
    let fault = sim.variable("Motor1.Fault")?;
    assert_eq!(sim.observe(&fault)?, Value::Bool(false));
    // Whole UDT observation requires a field name.
    let error = sim.variable("Motor1").err().ok_or("expected error")?;
    assert!(error.to_string().contains("precisa de um campo"), "{error}");
    Ok(())
}

#[test]
fn assertions_trace_and_tag_meta_cover_udt_fields() -> Result {
    let mut p = udt_project()?;
    p.scenarios[0].duration_ms = 100;
    p.scenarios[0].assertions = vec![Assertion {
        kind: AssertionKind::At,
        at_ms: Some(20),
        expr: "Motor1.Speed == 25 && Motor2.Speed == 25 && Motor1.Run".into(),
        message: String::new(),
        hints: vec![],
    }];
    let report = verify(&p)?;
    assert!(report.passed(), "{:#?}", report.checks);
    let (mut a, mut b) = (vec![], vec![]);
    assert!(run(&p, &mut a)?.passed());
    assert!(run(&p, &mut b)?.passed());
    assert_eq!(a, b);
    let text = String::from_utf8(a)?;
    let header = text.lines().next().ok_or("missing header")?;
    for column in [
        "tag.Motor1.Current",
        "tag.Motor1.Fault",
        "tag.Motor1.Run",
        "tag.Motor1.Seconds",
        "tag.Motor1.Speed",
        "tag.Motor2.Run",
        "tag.Motor2.Speed",
        "tag.Start",
    ] {
        assert!(
            header.split(',').any(|c| c == column),
            "{column} in {header}"
        );
    }
    assert!(!header.split(',').any(|c| c == "tag.Motor1"));

    let mut with_meta = p.clone();
    with_meta.tag_meta.insert(
        "Motor1.Speed".into(),
        TagMeta {
            initial: Some("12".into()),
            comment: "Velocidade inicial".into(),
        },
    );
    let sim = Simulation::new(&with_meta)?;
    let speed = sim.variable("Motor1.Speed")?;
    assert_eq!(sim.observe(&speed)?, Value::Int(12));
    Ok(())
}

#[test]
fn profile_conversion_preserves_udts_and_reallocates_fields() -> Result {
    let p = udt_project()?;
    let converted = p.converted(Profile::builtin("mitsubishi")?)?;
    assert_eq!(converted.udts, p.udts);
    assert_eq!(converted.tags["Motor1"], "Motor");
    assert_eq!(converted.tags["Start"], "X0");
    let mut sim = Simulation::new(&converted)?;
    sim.mode(Mode::Run)?;
    sim.tick(false)?;
    let run = sim.variable("Motor1.Run")?;
    assert_eq!(sim.observe(&run)?, Value::Bool(true));
    let speed = sim.variable("Motor2.Speed")?;
    assert_eq!(sim.observe(&speed)?, Value::Int(25));

    // CLIC has no REAL bank, so a UDT with a REAL field cannot fit there.
    assert!(p.converted(Profile::builtin("clic")?).is_err());

    // Existing scalar lesson conversion still works and leaves udts empty.
    let motor = clp_scenario::LESSONS[0].project()?;
    let converted_motor = motor.converted(Profile::builtin("mitsubishi")?)?;
    assert!(converted_motor.udts.is_empty());
    assert_eq!(converted_motor.tags["KM"], "Y0");
    assert_eq!(
        resolve_typed(
            &converted_motor.profile,
            &converted_motor.tags,
            &converted_motor.udts,
            "KM",
        )?,
        Address::new(Area::Output, 0)
    );
    Ok(())
}

#[test]
fn orphan_tag_meta_is_ignored_and_missing_field_still_errors() -> Result {
    let mut p = Project::free("Órfãos", "siemens")?;
    p.udts = motor_defs();
    p.tags.insert("Motor2".into(), "Motor".into());
    p.tag_meta.insert(
        "Motor1.Speed".into(),
        TagMeta {
            initial: Some("12".into()),
            comment: "tag removida".into(),
        },
    );
    let sim = Simulation::new(&p)?;
    assert!(sim.variable("Motor2.Run").is_ok());

    let mut bad = p.clone();
    bad.tag_meta.insert(
        "Motor2.Nope".into(),
        TagMeta {
            initial: Some("1".into()),
            comment: String::new(),
        },
    );
    let error = Simulation::new(&bad).err().ok_or("expected error")?;
    assert!(
        error.to_string().contains("Campo 'Nope' não existe"),
        "{error}"
    );
    Ok(())
}
