use clp_core::{Address, Area, Mode, ProcessImage, Value};
use clp_profiles::Profile;
use clp_scenario::{Assertion, AssertionKind, Project, Simulation, run, verify};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn array_project() -> Result<Project> {
    let mut p = Project::free("Arrays", "siemens")?;
    p.tags
        .insert("History".into(), "ARRAY[1..4] OF INT AT MW0".into());
    p.tags.insert("Idx".into(), "MW10".into());
    p.tags.insert("Out".into(), "MW11".into());
    p.program = "MOVE(3, Idx)\nMOVE(99, History[Idx])\nMOVE(History[Idx], Out)".parse()?;
    Ok(p)
}

#[test]
fn arrays_round_trip_in_ron_and_observe_constant_and_variable_indexes() -> Result {
    let p = array_project()?;
    let encoded = p.to_ron()?;
    assert!(encoded.contains("ARRAY[1..4] OF INT AT MW0"), "{encoded}");
    let loaded = Project::parse_ron(&encoded)?;
    assert_eq!(loaded, p);
    let mut sim = Simulation::new(&loaded)?;
    sim.mode(Mode::Run)?;
    sim.tick(false)?;
    let three = sim.variable("History[3]")?;
    assert_eq!(sim.observe(&three)?, Value::Int(99));
    let dynamic = sim.variable("History[Idx]")?;
    assert_eq!(sim.observe(&dynamic)?, Value::Int(99));
    // Changing the index register changes which element is observed.
    let idx = loaded.profile.address("MW10")?;
    sim.plc.memory.write(idx, Value::Int(4))?;
    sim.plc
        .memory
        .write(Address::new(Area::Word, 3), Value::Int(7))?;
    let dynamic = sim.variable("History[Idx]")?;
    assert!(
        matches!(dynamic, clp_scenario::Variable::Address(a) if a == Address::new(Area::Word, 3))
    );
    assert_eq!(sim.observe(&dynamic)?, Value::Int(7));
    // Observation outside the declared bounds is a clear error, not a panic.
    sim.plc.memory.write(idx, Value::Int(9))?;
    let error = sim
        .variable("History[Idx]")
        .err()
        .ok_or("expected bounds error")?;
    assert!(error.to_string().contains("Índice 9"), "{error}");
    assert!(error.to_string().contains("1..4"), "{error}");
    Ok(())
}

#[test]
fn assertions_and_trace_include_array_elements() -> Result {
    let mut p = array_project()?;
    p.scenarios[0].duration_ms = 100;
    p.scenarios[0].assertions = vec![Assertion {
        kind: AssertionKind::At,
        at_ms: Some(20),
        expr: "History[3] == 99 && Out == 99".into(),
        message: String::new(),
        hints: vec![],
    }];
    let report = verify(&p)?;
    assert!(report.passed(), "{:#?}", report.checks);
    let (mut a, mut b) = (vec![], vec![]);
    let report = run(&p, &mut a)?;
    assert!(report.passed());
    assert_eq!(report, run(&p, &mut b)?);
    assert_eq!(a, b);
    assert!(!a.contains(&b'\r'));
    let text = String::from_utf8(a)?;
    let header = text.lines().next().ok_or("missing header")?;
    for column in [
        "tag.History[1]",
        "tag.History[2]",
        "tag.History[3]",
        "tag.History[4]",
        "tag.Idx",
        "tag.Out",
    ] {
        assert!(
            header.split(',').any(|c| c == column),
            "{column} in {header}"
        );
    }
    assert!(!header.split(',').any(|c| c == "tag.History"));
    let last = text.lines().last().ok_or("missing rows")?;
    assert!(last.ends_with(",0,0,99,0,3,99"), "{last}");
    Ok(())
}

#[test]
fn profile_conversion_translates_array_base_addresses() -> Result {
    let mut p = Project::free("Conversão", "siemens")?;
    p.tags
        .insert("Data".into(), "ARRAY[1..3] OF INT AT MW0".into());
    p.tags.insert("Idx".into(), "MW10".into());
    p.tags.insert("Out".into(), "MW11".into());
    p.program = "MOVE(Idx, Data[Idx])\nMOVE(Data[Idx], Out)".parse()?;
    let converted = p.converted(Profile::builtin("mitsubishi")?)?;
    assert_eq!(converted.tags["Data"], "ARRAY[1..3] OF INT AT D0");
    assert_eq!(converted.tags["Idx"], "D10");
    assert_eq!(converted.tags["Out"], "D11");
    let mut sim = Simulation::new(&converted)?;
    let idx = converted.profile.address("D10")?;
    // STOP to RUN is a warm start, so the index is written once the PLC is running.
    sim.mode(Mode::Run)?;
    sim.plc.memory.write(idx, Value::Int(2))?;
    sim.tick(false)?;
    let stored = converted.profile.address("D1")?;
    assert_eq!(sim.plc.memory.read(stored)?, Value::Int(2));
    let out = converted.profile.address("D11")?;
    assert_eq!(sim.plc.memory.read(out)?, Value::Int(2));

    let mut too_wide = Project::free("DINT no Clic", "siemens")?;
    too_wide
        .tags
        .insert("D".into(), "ARRAY[0..0] OF DINT AT MD0".into());
    too_wide.program = "MOVE(DINT#1, D[0])".parse()?;
    assert!(too_wide.converted(Profile::builtin("clic")?).is_err());
    Ok(())
}

#[test]
fn ron_without_arrays_stays_identical_in_meaning() -> Result {
    let p = Project::free("Sem arrays", "iec")?;
    let loaded = Project::parse_ron(&p.to_ron()?)?;
    assert_eq!(loaded, p);
    assert_eq!(loaded.tags, p.tags);
    Ok(())
}
