//! Arrays: declarations, constant and variable indexes, faults, xref and snapshots.
use clp_core::{Address, Area, Error as CoreError, Mode, Plc, ProcessImage, Value};
use clp_ladder::{Severity, Tags, arrays, compile, diagnose};
use clp_profiles::Profile;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn tags(pairs: &[(&str, &str)]) -> Tags {
    pairs
        .iter()
        .map(|(name, value)| ((*name).into(), (*value).into()))
        .collect()
}

fn profile(id: &str) -> Result<Profile> {
    Ok(Profile::builtin(id)?)
}

fn build_plc(profile: &Profile, source: &str, tags: &Tags) -> Result<Plc> {
    let diagram = source.parse()?;
    let compiled = compile(&diagram, profile, tags)?;
    Ok(Plc::new(
        &profile.memory,
        compiled.program,
        profile.timing(10),
    )?)
}

#[test]
fn declarations_parse_explicit_prefix_at_and_auto_bases() -> Result {
    let p = profile("siemens")?;
    let t = tags(&[
        ("I32", "ARRAY[1..4] OF INT AT MW0"),
        ("Bits", "ARRAY[-1..2] OF BOOL @ M0.0"),
        ("Auto", "ARRAY[0..2] OF DINT"),
        ("Prefix", "MD10: ARRAY[5..6] OF DINT"),
        ("Real", "MR0 ARRAY[0..1] OF REAL"),
        ("Keep", "MW20"),
    ]);
    let decls = arrays(&p, &t)?;
    let i32s = &decls["I32"];
    assert_eq!(
        (i32s.low, i32s.high, i32s.element, i32s.base),
        (1, 4, clp_core::DataType::Int, Address::new(Area::Word, 0))
    );
    assert_eq!(i32s.len(), 4);
    assert_eq!(i32s.address(1)?, Address::new(Area::Word, 0));
    assert_eq!(i32s.address(4)?, Address::new(Area::Word, 3));
    assert_eq!(i32s.addresses().count(), 4);
    assert_eq!(i32s.indices().collect::<Vec<_>>(), [1, 2, 3, 4]);

    let bits = &decls["Bits"];
    assert_eq!(
        (bits.low, bits.high, bits.element, bits.base),
        (
            -1,
            2,
            clp_core::DataType::Bool,
            Address::new(Area::Marker, 0)
        )
    );
    assert_eq!(bits.address(-1)?, Address::new(Area::Marker, 0));
    assert_eq!(bits.address(2)?, Address::new(Area::Marker, 3));

    let auto = &decls["Auto"];
    assert_eq!(
        (auto.element, auto.base),
        (clp_core::DataType::DInt, Address::new(Area::DWord, 0))
    );
    assert_eq!(&decls["Prefix"].base, &Address::new(Area::DWord, 10));
    assert_eq!(decls["Prefix"].low, 5);
    assert_eq!(&decls["Real"].base, &Address::new(Area::Real, 0));
    assert!(!decls.contains_key("Keep"));
    assert_eq!(decls, arrays(&p, &t)?);
    Ok(())
}

#[test]
fn auto_allocation_avoids_scalar_tags_and_keeps_order() -> Result {
    let p = profile("siemens")?;
    let t = tags(&[
        ("Keep", "MW0"),
        ("A", "ARRAY[0..2] OF INT"),
        ("B", "ARRAY[0..1] OF INT"),
    ]);
    let decls = arrays(&p, &t)?;
    assert_eq!(decls["A"].base, Address::new(Area::Word, 1));
    assert_eq!(decls["B"].base, Address::new(Area::Word, 4));
    let diagram = "MOVE(1, A[0])\nMOVE(A[0], B[0])".parse()?;
    let compiled = compile(&diagram, &p, &t)?;
    assert_eq!(compiled.arrays, decls);
    assert!(compiled.addresses.contains(&Address::new(Area::Word, 0)));
    assert!(compiled.addresses.contains(&Address::new(Area::Word, 5)));
    Ok(())
}

#[test]
fn declarations_work_in_all_profile_address_styles() -> Result {
    for (id, decl, expected) in [
        (
            "iec",
            "ARRAY[0..1] OF INT AT %MW0",
            Address::new(Area::Word, 0),
        ),
        (
            "siemens",
            "ARRAY[0..1] OF INT AT MW0",
            Address::new(Area::Word, 0),
        ),
        (
            "slc",
            "ARRAY[0..1] OF INT AT N7:0",
            Address::new(Area::Word, 0),
        ),
        (
            "mitsubishi",
            "ARRAY[0..1] OF INT AT D0",
            Address::new(Area::Word, 0),
        ),
        (
            "clic",
            "ARRAY[0..1] OF INT AT W1",
            Address::new(Area::Word, 0),
        ),
    ] {
        let p = profile(id)?;
        let decls = arrays(&p, &tags(&[("A", decl)]))?;
        assert_eq!(decls["A"].base, expected, "{id}");
        assert_eq!(decls["A"].len(), 2, "{id}");
    }
    Ok(())
}

#[test]
fn invalid_declarations_are_rejected_with_clear_messages() -> Result {
    let p = profile("siemens")?;
    for (decl, needle) in [
        ("ARRAY[5..1] OF INT AT MW0", "invertida"),
        ("ARRAY[0..2] OF FLOAT AT MW0", "tipo"),
        ("ARRAY[0..2] INT AT MW0", "OF"),
        ("ARRAY[0..2] OF INT AT M0.0", "não combina"),
        ("ARRAY[0..200] OF INT AT MW0", "não cabe"),
        ("MW0 ARRAY[0..1] OF INT AT MW1", "duas vezes"),
        ("ARRAY[0..1] OF INT AT Q99.0", "base"),
        ("ARRAY[0..1] OF INT AT I0.0", "não combina"),
    ] {
        let error = arrays(&p, &tags(&[("A", decl)]))
            .err()
            .ok_or_else(|| format!("accepted {decl}"))?;
        assert!(error.to_string().contains(needle), "{decl}: {error}");
    }
    // A BOOL array may explicitly live in the input bank and is then read-only.
    let decls = arrays(&p, &tags(&[("Inputs", "ARRAY[0..1] OF BOOL AT I0.0")]))?;
    assert_eq!(decls["Inputs"].base, Address::new(Area::Input, 0));
    let clic = profile("clic")?;
    assert!(arrays(&clic, &tags(&[("D", "ARRAY[0..0] OF DINT")])).is_err());
    Ok(())
}

#[test]
fn invalid_uses_are_compile_errors() -> Result {
    let p = profile("siemens")?;
    let t = tags(&[("Data", "ARRAY[0..2] OF INT AT MW0"), ("Idx", "M0.0")]);
    for (source, needle) in [
        ("MOVE(1, Missing[0])", "não é um array"),
        ("MOVE(1, Data)", "precisa de um índice"),
        ("MOVE(1, Data[Idx])", "INT ou DINT"),
        ("MOVE(1, Data[1)", "inválido"),
        ("MOVE(1, Data[])", "inválido"),
        ("MOVE(1, MW0[0])", "não é um array"),
    ] {
        let error = compile(&source.parse()?, &p, &t)
            .err()
            .ok_or_else(|| format!("accepted {source}"))?;
        assert!(error.to_string().contains(needle), "{source}: {error}");
    }
    Ok(())
}

#[test]
fn constant_index_reads_and_writes_reach_the_right_banks() -> Result {
    let p = profile("siemens")?;
    let t = tags(&[
        ("Words", "ARRAY[1..3] OF INT AT MW0"),
        ("Dwords", "ARRAY[0..1] OF DINT AT MD0"),
        ("Reals", "ARRAY[0..1] OF REAL AT MR0"),
        ("Bits", "ARRAY[0..2] OF BOOL AT M0.0"),
        ("Times", "ARRAY[0..1] OF TIME AT MT0"),
    ]);
    let source = "\
MOVE(11, Words[1])
MOVE(33, Words[3])
ADD(Words[1], 1, MW5)
MOVE(DINT#123456, Dwords[1])
MOVE(1.5, Reals[1])
NO($ON) COIL(Bits[2])
MOVE(T#2s, Times[1])";
    let mut plc = build_plc(&p, source, &t)?;
    plc.set_mode(Mode::Run)?;
    plc.scan()?;
    let read = |area, index| plc.memory.read(Address::new(area, index));
    assert_eq!(read(Area::Word, 0)?, Value::Int(11));
    assert_eq!(read(Area::Word, 2)?, Value::Int(33));
    assert_eq!(read(Area::Word, 5)?, Value::Int(12));
    assert_eq!(read(Area::DWord, 1)?, Value::DInt(123456));
    assert_eq!(read(Area::Real, 1)?, Value::Real(1.5));
    assert_eq!(read(Area::Marker, 2)?, Value::Bool(true));
    assert_eq!(read(Area::Time, 1)?, Value::Time(2000));
    Ok(())
}

#[test]
fn variable_index_selects_each_element_at_runtime() -> Result {
    let p = profile("siemens")?;
    let t = tags(&[
        ("Data", "ARRAY[1..5] OF INT AT MW0"),
        ("Idx", "MW10"),
        ("Out", "MW11"),
    ]);
    let mut plc = build_plc(&p, "MOVE(Idx, Data[Idx])\nMOVE(Data[Idx], Out)", &t)?;
    plc.set_mode(Mode::Run)?;
    let idx = p.address("MW10")?;
    let out = p.address("MW11")?;
    for (index, word) in [(3, 2), (5, 4), (1, 0)] {
        plc.memory.write(idx, Value::Int(index))?;
        plc.scan()?;
        assert_eq!(
            plc.memory.read(Address::new(Area::Word, word))?,
            Value::Int(index)
        );
        assert_eq!(plc.memory.read(out)?, Value::Int(index));
    }
    // A DINT register is also a valid index.
    let t2 = tags(&[("Data", "ARRAY[0..2] OF INT AT MW0"), ("IdxD", "MD0")]);
    let mut dint = build_plc(&p, "MOVE(DINT#2, IdxD)\nMOVE(88, Data[IdxD])", &t2)?;
    dint.set_mode(Mode::Run)?;
    dint.scan()?;
    assert_eq!(
        dint.memory.read(Address::new(Area::Word, 2))?,
        Value::Int(88)
    );
    Ok(())
}

#[test]
fn out_of_bounds_is_a_clear_plc_fault_for_constant_and_variable() -> Result {
    let p = profile("siemens")?;
    let t = tags(&[("Data", "ARRAY[1..5] OF INT AT MW0"), ("Idx", "MW10")]);

    let mut read_const = build_plc(&p, "MOVE(Data[9], MW20)", &t)?;
    read_const.set_mode(Mode::Run)?;
    let error = read_const.scan().err().ok_or("expected fault")?;
    assert!(
        matches!(
            error,
            CoreError::ArrayIndex {
                index: 9,
                low: 1,
                high: 5
            }
        ),
        "{error}"
    );
    let message = read_const.fault().ok_or("missing fault")?;
    assert!(message.contains("Índice 9"), "{message}");
    assert!(message.contains("fora dos limites"), "{message}");
    assert!(message.contains("1..5"), "{message}");
    assert_eq!(read_const.mode(), Mode::Stop);

    let mut write_const = build_plc(&p, "MOVE(7, Data[0])", &t)?;
    write_const.set_mode(Mode::Run)?;
    let error = write_const.scan().err().ok_or("expected fault")?;
    assert!(
        matches!(error, CoreError::ArrayIndex { index: 0, .. }),
        "{error}"
    );
    assert!(write_const.fault().is_some_and(|m| m.contains("Índice 0")));
    assert!(write_const.memory.read(Address::new(Area::Word, 0))? == Value::Int(0));

    let mut variable = build_plc(&p, "MOVE(Data[Idx], MW20)", &t)?;
    variable.set_mode(Mode::Run)?;
    variable.memory.write(p.address("MW10")?, Value::Int(6))?;
    let error = variable.scan().err().ok_or("expected fault")?;
    assert!(
        matches!(
            error,
            CoreError::ArrayIndex {
                index: 6,
                low: 1,
                high: 5
            }
        ),
        "{error}"
    );
    assert!(variable.fault().is_some_and(|m| m.contains("Índice 6")));
    assert!(variable.set_mode(Mode::Run).is_err());

    let mut negative = build_plc(&p, "MOVE(7, Data[Idx])", &t)?;
    negative.set_mode(Mode::Run)?;
    negative.memory.write(p.address("MW10")?, Value::Int(-2))?;
    assert!(negative.scan().is_err());
    assert!(negative.fault().is_some_and(|m| m.contains("Índice -2")));
    Ok(())
}

#[test]
fn xref_covers_constant_elements_variable_ranges_and_index_registers() -> Result {
    let p = profile("siemens")?;
    let t = tags(&[
        ("Data", "ARRAY[1..3] OF INT AT MW0"),
        ("Idx", "MW10"),
        ("Out", "MW20"),
    ]);
    let diagram = "\
MOVE(10, Data[2])
MOVE(Idx, Data[Idx])
MOVE(Data[Idx], Out)"
        .parse()?;
    let compiled = compile(&diagram, &p, &t)?;
    let x = &compiled.references;
    let d1 = Address::new(Area::Word, 1); // Data[2]
    let d0 = Address::new(Area::Word, 0);
    let d2 = Address::new(Area::Word, 2);
    assert_eq!(x.writers(d1), [0, 1]);
    assert_eq!(x.readers(d1), [2]);
    assert_eq!(x.writers(d0), [1]);
    assert_eq!(x.readers(d0), [2]);
    assert_eq!(x.writers(d2), [1]);
    assert_eq!(x.readers(d2), [2]);
    let idx = p.address("MW10")?;
    assert!(x.writers(idx).is_empty());
    assert_eq!(x.readers(idx), [1, 2]);
    let out = p.address("MW20")?;
    assert_eq!(x.writers(out), [2]);
    assert!(x.readers(out).is_empty());
    for addr in [d0, d1, d2] {
        assert!(compiled.addresses.contains(&addr));
    }
    Ok(())
}

#[test]
fn duplicate_coil_detection_works_on_constant_array_elements() -> Result {
    let p = profile("siemens")?;
    let t = tags(&[("Bits", "ARRAY[0..2] OF BOOL AT M0.0"), ("Idx", "MW10")]);
    let compiled = compile(&"COIL(Bits[1])\nCOIL(Bits[1])".parse()?, &p, &t)?;
    assert_eq!(compiled.warnings.len(), 1);
    assert!(
        compiled.warnings[0].contains("M0.1"),
        "{:?}",
        compiled.warnings
    );
    assert_eq!(compiled.metrics.duplicate_coils, 1);
    assert!(
        compiled
            .diagnostics
            .iter()
            .any(|d| d.severity == Severity::Warning && d.rung == Some(1))
    );
    // Variable destination spans the range and does not fake a single duplicate rung.
    let variable = compile(&"COIL(Bits[Idx])\nCOIL(Bits[Idx])".parse()?, &p, &t)?;
    assert!(variable.warnings.is_empty());
    assert_eq!(
        variable.references.writers(Address::new(Area::Marker, 1)),
        [0, 1]
    );
    // A one-element array indexed by a variable is still a variable access.
    let single_tags = tags(&[("Single", "ARRAY[0..0] OF BOOL AT M0.3"), ("Idx", "MW10")]);
    let single = compile(
        &"COIL(Single[Idx])\nCOIL(Single[Idx])".parse()?,
        &p,
        &single_tags,
    )?;
    assert!(single.warnings.is_empty(), "{:?}", single.warnings);
    assert!(
        single
            .diagnostics
            .iter()
            .all(|d| !d.message.contains("Bobina dupla"))
    );
    assert_eq!(single.metrics.duplicate_coils, 0);
    assert_eq!(
        single.references.writers(Address::new(Area::Marker, 3)),
        [0, 1]
    );
    let static_single = compile(
        &"COIL(Single[0])\nCOIL(Single[0])".parse()?,
        &p,
        &single_tags,
    )?;
    assert_eq!(static_single.warnings.len(), 1);
    assert_eq!(static_single.metrics.duplicate_coils, 1);
    Ok(())
}

#[test]
fn snapshot_restores_array_cells_and_variable_indexes() -> Result {
    let p = profile("siemens")?;
    let t = tags(&[
        ("Data", "ARRAY[0..2] OF INT AT MW0"),
        ("Idx", "MW10"),
        ("Out", "MW11"),
    ]);
    let mut plc = build_plc(&p, "MOVE(Data[Idx], Out)", &t)?;
    plc.set_mode(Mode::Run)?;
    for (index, value) in [(0, 10), (1, 20), (2, 30)] {
        plc.memory
            .write(Address::new(Area::Word, index), Value::Int(value))?;
    }
    let idx = p.address("MW10")?;
    let out = p.address("MW11")?;
    plc.memory.write(idx, Value::Int(1))?;
    let snap = plc.snapshot();
    plc.scan()?;
    assert_eq!(plc.memory.read(out)?, Value::Int(20));
    plc.memory.write(idx, Value::Int(2))?;
    plc.memory
        .write(Address::new(Area::Word, 2), Value::Int(99))?;
    plc.scan()?;
    assert_eq!(plc.memory.read(out)?, Value::Int(99));

    plc.restore(&snap)?;
    assert_eq!(snap.read(Address::new(Area::Word, 2))?, Value::Int(30));
    assert_eq!(plc.memory.read(idx)?, Value::Int(1));
    assert_eq!(
        plc.memory.read(Address::new(Area::Word, 2))?,
        Value::Int(30)
    );
    plc.scan()?;
    assert_eq!(plc.memory.read(out)?, Value::Int(20));
    Ok(())
}

#[test]
fn resolve_and_observe_helpers_handle_arrays() -> Result {
    let p = profile("siemens")?;
    let t = tags(&[("Data", "ARRAY[1..3] OF INT AT MW0"), ("Idx", "MW10")]);
    assert_eq!(
        clp_ladder::resolve(&p, &t, "Data[1]")?,
        Address::new(Area::Word, 0)
    );
    assert_eq!(
        clp_ladder::resolve(&p, &t, "Data[3]")?,
        Address::new(Area::Word, 2)
    );
    let err = clp_ladder::resolve(&p, &t, "Data[4]")
        .err()
        .ok_or("expected bounds error")?;
    assert!(err.to_string().contains("Índice 4"));
    assert!(clp_ladder::resolve(&p, &t, "Data[Idx]").is_err());
    let idx = p.address("MW10")?;
    let dynamic = clp_ladder::resolve_with_index(&p, &t, "Data[Idx]", &|a| {
        assert_eq!(a, idx);
        Ok(Value::Int(2))
    })?;
    assert_eq!(dynamic, Address::new(Area::Word, 1));
    Ok(())
}

#[test]
fn diagnostics_understand_arrays_without_false_errors() -> Result {
    let p = profile("siemens")?;
    let t = tags(&[
        ("Data", "ARRAY[0..2] OF INT AT MW0"),
        ("Idx", "MW10"),
        ("Out", "MW20"),
        ("Unused", "ARRAY[0..1] OF BOOL AT M0.0"),
    ]);
    let diagram = "MOVE(Data[Idx], Out)\nNO(Q0.9) COIL(Q0.0)".parse()?;
    let d = diagnose(&diagram, &p, &t);
    let errors: Vec<_> = d.iter().filter(|x| x.severity == Severity::Error).collect();
    assert_eq!(errors.len(), 1, "{d:#?}");
    assert_eq!(errors[0].rung, Some(1));
    assert!(errors[0].message.contains("Q0.9"));
    assert!(d.iter().any(|x| x.message.contains("'Unused' sem uso")));
    assert!(
        !d.iter().any(|x| x.message.contains("'Idx' sem uso")),
        "{d:#?}"
    );

    let valid: clp_ladder::Diagram = "MOVE(Data[Idx], Out)".parse()?;
    let diagnostics = diagnose(&valid, &p, &t);
    assert!(
        diagnostics.iter().all(|x| x.severity == Severity::Warning),
        "{diagnostics:#?}"
    );
    assert!(
        !diagnostics
            .iter()
            .any(|x| x.message.contains("'Idx' sem uso")),
        "{diagnostics:#?}"
    );
    assert!(
        diagnostics
            .iter()
            .any(|x| x.message.contains("Data") || x.message.contains("Idx"))
    );
    let compiled = compile(&valid, &p, &t)?;
    assert_eq!(compiled.diagnostics, diagnostics);
    Ok(())
}
