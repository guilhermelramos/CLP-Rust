//! User-defined structured types: validation, field access, xref, diagnostics and snapshots.
use clp_core::{Address, Area, DataType, Mode, Plc, ProcessImage, Value};
use clp_ladder::{
    Severity, Tags, UdtDef, UdtDefs, compile, compile_with_udts, diagnose_with_udts,
    program_metrics_with_udts, resolve_typed, symbols,
};
use clp_profiles::Profile;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn defs(motor: &[(&str, DataType)]) -> UdtDefs {
    let fields = motor.iter().map(|(n, t)| ((*n).into(), *t)).collect();
    [("Motor".to_string(), UdtDef { fields })].into()
}

fn tags(pairs: &[(&str, &str)]) -> Tags {
    pairs
        .iter()
        .map(|(n, v)| ((*n).into(), (*v).into()))
        .collect()
}

#[test]
fn udts_validate_and_allocate_fields_deterministically() -> Result {
    let p = Profile::builtin("siemens")?;
    let motor = defs(&[
        ("Run", DataType::Bool),
        ("Fault", DataType::Bool),
        ("Speed", DataType::Int),
        ("Temp", DataType::Real),
        ("Elapsed", DataType::Time),
    ]);
    let t = tags(&[
        ("Keep", "M0.0"),
        ("WordKeep", "MW0"),
        ("RealKeep", "MR0"),
        ("TimeKeep", "MT0"),
        ("Motor1", "Motor"),
        ("Motor2", "Motor"),
    ]);
    let s = symbols(&p, &t, &motor)?;
    assert!(s.arrays.is_empty());
    assert_eq!(s.udts.len(), 2);
    let m1 = &s.udts["Motor1"];
    assert_eq!(m1.type_name, "Motor");
    // Fields are processed in name order, each in its type bank avoiding occupied cells.
    assert_eq!(m1.address("Elapsed"), Some(Address::new(Area::Time, 1)));
    assert_eq!(m1.address("Fault"), Some(Address::new(Area::Marker, 1)));
    assert_eq!(m1.address("Run"), Some(Address::new(Area::Marker, 2)));
    assert_eq!(m1.address("Speed"), Some(Address::new(Area::Word, 1)));
    assert_eq!(m1.address("Temp"), Some(Address::new(Area::Real, 1)));
    let m2 = &s.udts["Motor2"];
    assert_eq!(m2.address("Elapsed"), Some(Address::new(Area::Time, 2)));
    assert_eq!(m2.address("Fault"), Some(Address::new(Area::Marker, 3)));
    assert_eq!(m2.address("Run"), Some(Address::new(Area::Marker, 4)));
    assert_eq!(m2.address("Speed"), Some(Address::new(Area::Word, 2)));
    assert_eq!(m2.address("Temp"), Some(Address::new(Area::Real, 2)));
    assert_eq!(s, symbols(&p, &t, &motor)?);
    Ok(())
}

#[test]
fn arrays_and_udts_share_free_space_without_overlap() -> Result {
    let p = Profile::builtin("siemens")?;
    let motor = defs(&[("Run", DataType::Bool), ("Fault", DataType::Bool)]);
    let t = tags(&[
        ("Keep", "M0.0"),
        ("AArray", "ARRAY[0..1] OF BOOL"),
        ("Motor1", "Motor"),
    ]);
    let s = symbols(&p, &t, &motor)?;
    assert_eq!(s.arrays["AArray"].base, Address::new(Area::Marker, 1));
    assert_eq!(
        s.udts["Motor1"].address("Fault"),
        Some(Address::new(Area::Marker, 3))
    );
    assert_eq!(
        s.udts["Motor1"].address("Run"),
        Some(Address::new(Area::Marker, 4))
    );
    Ok(())
}

#[test]
fn invalid_udts_and_unknown_types_or_fields_are_rejected() -> Result {
    let p = Profile::builtin("siemens")?;
    let empty: UdtDefs = [("Motor".into(), UdtDef::default())].into();
    assert!(symbols(&p, &Tags::new(), &empty).is_err());
    let reserved: UdtDefs = [(
        "TRUE".into(),
        UdtDef {
            fields: [("Run".into(), DataType::Bool)].into(),
        },
    )]
    .into();
    assert!(symbols(&p, &Tags::new(), &reserved).is_err());
    let bad_field: UdtDefs = [(
        "Motor".into(),
        UdtDef {
            fields: [
                ("Run".into(), DataType::Bool),
                ("1bad".into(), DataType::Int),
            ]
            .into(),
        },
    )]
    .into();
    assert!(symbols(&p, &Tags::new(), &bad_field).is_err());

    let motor = defs(&[("Run", DataType::Bool)]);
    let bad = tags(&[("Motor1", "Missing")]);
    let error = compile_with_udts(&"".parse()?, &p, &bad, &motor)
        .err()
        .ok_or("accepted unknown UDT")?;
    assert!(
        error
            .to_string()
            .contains("tipo UDT 'Missing' não definido"),
        "{error}"
    );

    let t = tags(&[("Motor1", "Motor")]);
    for (source, needle) in [
        ("COIL(Motor1)", "precisa de um campo"),
        ("COIL(Motor1.Nope)", "Campo 'Nope' não existe"),
        ("COIL(Motor1.Run.X)", "Campo 'Run.X' não existe"),
        ("MOVE(1, Motor1.Run)", "Bool"),
        ("NO(Motor1.Run) COIL(Motor1.Run)", ""),
    ] {
        let result = compile_with_udts(&source.parse()?, &p, &t, &motor);
        if needle.is_empty() {
            assert!(
                result.is_ok(),
                "{source}: {:?}",
                result.err().map(|e| e.to_string())
            );
        } else {
            let error = result.err().ok_or_else(|| format!("accepted {source}"))?;
            assert!(error.to_string().contains(needle), "{source}: {error}");
        }
    }
    Ok(())
}

#[test]
fn ladder_reads_and_writes_all_scalar_field_types() -> Result {
    let p = Profile::builtin("siemens")?;
    let motor = defs(&[
        ("Run", DataType::Bool),
        ("Fault", DataType::Bool),
        ("Speed", DataType::Int),
        ("Big", DataType::DInt),
        ("Temp", DataType::Real),
        ("Elapsed", DataType::Time),
    ]);
    let t = tags(&[("Motor1", "Motor"), ("Start", "I0.0"), ("Out", "Q0.0")]);
    let source = "\
NO(Start) COIL(Motor1.Run)
NO(Motor1.Run) COIL(Out)
MOVE(75, Motor1.Speed)
MOVE(DINT#123456, Motor1.Big)
MOVE(1.5, Motor1.Temp)
MOVE(T#2s, Motor1.Elapsed)";
    let compiled = compile_with_udts(&source.parse()?, &p, &t, &motor)?;
    let mut plc = Plc::new(&p.memory, compiled.program, p.timing(10))?;
    plc.set_mode(Mode::Run)?;
    let input = p.address("I0.0")?;
    plc.memory.set_input(input, Value::Bool(true))?;
    plc.scan()?;
    let field = |name: &str| resolve_typed(&p, &t, &motor, name);
    assert_eq!(plc.memory.read(field("Motor1.Run")?)?, Value::Bool(true));
    assert_eq!(plc.memory.read(field("Motor1.Speed")?)?, Value::Int(75));
    assert_eq!(plc.memory.read(field("Motor1.Big")?)?, Value::DInt(123456));
    assert_eq!(plc.memory.read(field("Motor1.Temp")?)?, Value::Real(1.5));
    assert_eq!(
        plc.memory.read(field("Motor1.Elapsed")?)?,
        Value::Time(2000)
    );
    assert_eq!(plc.memory.read(p.address("Q0.0")?)?, Value::Bool(true));
    Ok(())
}

#[test]
fn xref_metrics_and_diagnostics_use_udt_field_addresses() -> Result {
    let p = Profile::builtin("siemens")?;
    let motor = defs(&[("Run", DataType::Bool), ("Speed", DataType::Int)]);
    let t = tags(&[("Motor1", "Motor"), ("Motor2", "Motor"), ("Start", "I0.0")]);
    let diagram = "\
COIL(Motor1.Run)
NO(Start) COIL(Motor1.Run)
MOVE(5, Motor1.Speed)"
        .parse()?;
    let compiled = compile_with_udts(&diagram, &p, &t, &motor)?;
    let run = resolve_typed(&p, &t, &motor, "Motor1.Run")?;
    let speed = resolve_typed(&p, &t, &motor, "Motor1.Speed")?;
    assert_eq!(compiled.references.writers(run), [0, 1]);
    assert!(compiled.references.readers(run).is_empty());
    assert_eq!(compiled.references.writers(speed), [2]);
    assert_eq!(compiled.warnings.len(), 1);
    assert!(
        compiled.warnings[0].contains("Bobina dupla"),
        "{:?}",
        compiled.warnings
    );
    assert_eq!(compiled.metrics.duplicate_coils, 1);
    assert_eq!(
        program_metrics_with_udts(&diagram, &p, &t, &motor)?,
        compiled.metrics
    );
    assert_eq!(compiled.udts["Motor1"].address("Run"), Some(run));

    let diagnostics = diagnose_with_udts(&diagram, &p, &t, &motor);
    assert!(
        diagnostics.iter().all(|d| d.severity == Severity::Warning),
        "{diagnostics:#?}"
    );
    assert!(
        diagnostics
            .iter()
            .any(|d| d.message.contains("Bobina dupla") && d.rung == Some(1))
    );
    assert!(
        diagnostics
            .iter()
            .any(|d| d.message.contains("'Motor2' sem uso"))
    );

    // Invalid program still validates UDT fields without false errors.
    let bad: clp_ladder::Diagram = "NO(Start) COIL(Motor1.Run)\nNO(Q0.9) COIL(Q0.0)".parse()?;
    let errors: Vec<_> = diagnose_with_udts(&bad, &p, &t, &motor)
        .into_iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert!(errors[0].message.contains("Q0.9"));
    Ok(())
}

#[test]
fn snapshot_restores_udt_fields_and_replays_scan() -> Result {
    let p = Profile::builtin("siemens")?;
    let motor = defs(&[("Run", DataType::Bool), ("Speed", DataType::Int)]);
    let t = tags(&[("Motor1", "Motor"), ("Motor2", "Motor"), ("Start", "I0.0")]);
    let source = "NO(Start) COIL(Motor1.Run)\nMOVE(Motor1.Speed, Motor2.Speed)";
    let compiled = compile_with_udts(&source.parse()?, &p, &t, &motor)?;
    let mut plc = Plc::new(&p.memory, compiled.program, p.timing(10))?;
    plc.set_mode(Mode::Run)?;
    let input = p.address("I0.0")?;
    let m1_speed = resolve_typed(&p, &t, &motor, "Motor1.Speed")?;
    let m2_speed = resolve_typed(&p, &t, &motor, "Motor2.Speed")?;
    let m1_run = resolve_typed(&p, &t, &motor, "Motor1.Run")?;
    plc.memory.write(m1_speed, Value::Int(42))?;
    plc.memory.set_input(input, Value::Bool(true))?;
    let snap = plc.snapshot();
    plc.scan()?;
    assert_eq!(plc.memory.read(m2_speed)?, Value::Int(42));
    assert_eq!(plc.memory.read(m1_run)?, Value::Bool(true));
    plc.memory.write(m1_speed, Value::Int(99))?;
    plc.memory.write(m2_speed, Value::Int(99))?;
    plc.restore(&snap)?;
    assert_eq!(plc.memory.read(m1_speed)?, Value::Int(42));
    assert_eq!(plc.memory.read(m2_speed)?, Value::Int(0));
    plc.scan()?;
    assert_eq!(plc.memory.read(m2_speed)?, Value::Int(42));
    assert_eq!(plc.memory.read(m1_run)?, Value::Bool(true));
    Ok(())
}

#[test]
fn resolve_typed_requires_definitions_and_field_names() -> Result {
    let p = Profile::builtin("siemens")?;
    let motor = defs(&[("Run", DataType::Bool)]);
    let t = tags(&[("Motor1", "Motor")]);
    let addr = resolve_typed(&p, &t, &motor, "Motor1.Run")?;
    assert_eq!(addr.area, Area::Marker);
    let whole = resolve_typed(&p, &t, &motor, "Motor1")
        .err()
        .ok_or("expected error")?;
    assert!(whole.to_string().contains("precisa de um campo"), "{whole}");
    let field = resolve_typed(&p, &t, &motor, "Motor1.Nope")
        .err()
        .ok_or("expected error")?;
    assert!(
        field.to_string().contains("Campo 'Nope' não existe"),
        "{field}"
    );
    // Without definitions the token is not a valid scalar address.
    assert!(clp_ladder::resolve(&p, &t, "Motor1.Run").is_err());
    // Legacy scalar tags still compile through the plain API.
    let scalar = tags(&[("Start", "I0.0"), ("Out", "Q0.0")]);
    assert!(compile(&"NO(Start) COIL(Out)".parse()?, &p, &scalar).is_ok());
    Ok(())
}

#[test]
fn udt_names_containing_array_are_not_parsed_as_arrays() -> Result {
    let p = Profile::builtin("siemens")?;
    let motor_array: UdtDefs = [(
        "MotorArray".into(),
        UdtDef {
            fields: [
                ("Run".into(), DataType::Bool),
                ("Speed".into(), DataType::Int),
            ]
            .into(),
        },
    )]
    .into();
    let t = tags(&[("M1", "MotorArray"), ("Start", "I0.0")]);
    let s = symbols(&p, &t, &motor_array)?;
    assert_eq!(s.udts["M1"].type_name, "MotorArray");
    let diagram = "NO(Start) COIL(M1.Run)\nMOVE(7, M1.Speed)".parse()?;
    let compiled = compile_with_udts(&diagram, &p, &t, &motor_array)?;
    assert_eq!(
        compiled.udts["M1"].address("Run"),
        s.udts["M1"].address("Run")
    );
    assert_eq!(
        resolve_typed(&p, &t, &motor_array, "M1.Speed")?,
        s.udts["M1"].address("Speed").ok_or("missing Speed")?
    );
    let diagnostics = diagnose_with_udts(&diagram, &p, &t, &motor_array);
    assert!(
        diagnostics.iter().all(|d| d.severity == Severity::Warning),
        "{diagnostics:#?}"
    );
    Ok(())
}

#[test]
fn static_diagnostics_keeps_valid_udt_tags_when_another_type_is_broken() -> Result {
    let p = Profile::builtin("siemens")?;
    let mut udts = defs(&[("Run", DataType::Bool)]);
    udts.insert("Broken".into(), UdtDef::default());
    let t = tags(&[("Motor1", "Motor"), ("Start", "I0.0")]);
    let diagram = "NO(Start) COIL(Motor1.Run)".parse()?;
    let errors: Vec<_> = diagnose_with_udts(&diagram, &p, &t, &udts)
        .into_iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert!(errors[0].message.contains("sem campos"), "{errors:#?}");
    assert!(!errors.iter().any(|d| d.message.contains("Tag 'Motor1'")));
    Ok(())
}

#[test]
fn use_with_whole_udt_tag_does_not_report_false_error_in_static_diagnostics() -> Result {
    let p = Profile::builtin("siemens")?;
    let motor = defs(&[("Run", DataType::Bool), ("Fault", DataType::Bool)]);
    let t = tags(&[("Motor1", "Motor"), ("Start", "I0.0"), ("Out", "Q0.0")]);
    let diagram = "\
USE(Inst, F, Motor1)
FB(F, In)
NO(In.Run) COIL(Out)
END()
NO(Q0.9) COIL(Motor1.Fault)"
        .parse()?;
    assert!(compile_with_udts(&diagram, &p, &t, &motor).is_err());
    let errors: Vec<_> = diagnose_with_udts(&diagram, &p, &t, &motor)
        .into_iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert!(errors[0].message.contains("Q0.9"), "{errors:#?}");
    Ok(())
}
