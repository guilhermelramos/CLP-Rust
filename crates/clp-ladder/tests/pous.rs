//! User POUs, calls from Ladder and per-call instance DBs.
use clp_core::{Address, Area, Mode, Operand, Outcome, ProcessImage, Value};
use clp_ladder::pou::{
    Pou, PouBody, PouCallArg, PouCallHost, PouInterface, PouKind, PouSection, PouType, PouVar,
    validate_pous,
};
use clp_ladder::{Diagram, PouCompiler, Tags, UdtDefs};
use clp_profiles::Profile;
use std::collections::BTreeSet;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn count_pou() -> Pou {
    let interface = PouInterface {
        inputs: vec![PouVar::new("IN", PouType::Bool)],
        outputs: vec![PouVar::new("OUT", PouType::Bool)],
        inouts: vec![],
        locals: vec![PouVar::new("Count", PouType::Int).with_initial("0")],
        temps: vec![],
    };
    let body = "NO(IN) ADD(Count, 1, Count)\nNO(IN) EQ(Count, 3) COIL(OUT)"
        .parse::<Diagram>()
        .unwrap_or_default();
    Pou::function_block("Counter", interface, PouBody::Ladder(body))
}

#[test]
fn two_fb_instances_have_independent_db_state() -> Result {
    let profile = Profile::builtin("siemens")?;
    let pous = vec![count_pou()];
    let diagram: Diagram = "USE(U1, Counter, I0.0, Q0.0)\nUSE(U2, Counter, I0.1, Q0.1)".parse()?;
    let mut compiler = PouCompiler::new(&profile, &Tags::new(), &UdtDefs::new(), &pous)?;
    compiler.compile_main_ladder(&diagram)?;
    while let Some(job) = compiler.next_job() {
        assert_eq!(job.kind, PouKind::FunctionBlock);
        compiler.compile_ladder_job(&job)?;
    }
    let linked = compiler.finish()?;
    assert_eq!(linked.instance_dbs.len(), 2);
    let u1_count = linked
        .instance_dbs
        .resolve("U1.Count")
        .ok_or("missing U1.Count")?;
    let u2_count = linked
        .instance_dbs
        .resolve("U2.Count")
        .ok_or("missing U2.Count")?;
    assert_ne!(u1_count, u2_count);
    assert!(linked.instance_dbs.resolve("DB1.DBX0.0").is_some());
    assert_eq!(
        linked.instance_dbs.label(u1_count, &profile).as_deref(),
        Some("DB1.DBW2")
    );
    assert_eq!(linked.db_initials().get(&u1_count), Some(&Value::Int(0)));

    let mut plc = clp_core::Plc::new(&linked.layout, linked.program, profile.timing(10))?;
    plc.set_mode(Mode::Run)?;
    let in1 = Address::new(Area::Input, 0);
    let in2 = Address::new(Area::Input, 1);
    for _ in 0..3 {
        plc.memory.set_input(in1, Value::Bool(true))?;
        plc.memory.set_input(in2, Value::Bool(false))?;
        assert_eq!(plc.scan()?, Outcome::Complete);
    }
    assert_eq!(plc.memory.read(u1_count)?, Value::Int(3));
    assert_eq!(plc.memory.read(u2_count)?, Value::Int(0));
    assert_eq!(
        plc.memory.read(Address::new(Area::Output, 0))?,
        Value::Bool(true)
    );
    assert_eq!(
        plc.memory.read(Address::new(Area::Output, 1))?,
        Value::Bool(false)
    );
    assert_eq!(
        linked.instance_dbs.len(),
        2,
        "{:?}",
        linked
            .instance_dbs
            .instances()
            .map(|db| (&db.name, db.number))
            .collect::<Vec<_>>()
    );
    Ok(())
}

#[test]
fn function_call_scratch_does_not_persist_between_scans() -> Result {
    let profile = Profile::builtin("siemens")?;
    let interface = PouInterface {
        inputs: vec![PouVar::new("X", PouType::Int)],
        outputs: vec![PouVar::new("Y", PouType::Int)],
        inouts: vec![],
        locals: vec![PouVar::new("Tmp", PouType::Int)],
        temps: vec![],
    };
    let body = "MOVE(X, Tmp)\nADD(Tmp, 1, Tmp)\nMOVE(Tmp, Y)"
        .parse::<Diagram>()
        .unwrap_or_default();
    let f = Pou::function("Bump", interface, PouBody::Ladder(body));
    let diagram: Diagram = "FC(Bump, MW0, MW1)".parse()?;
    let mut compiler = PouCompiler::new(&profile, &Tags::new(), &UdtDefs::new(), &[f])?;
    compiler.compile_main_ladder(&diagram)?;
    while let Some(job) = compiler.next_job() {
        assert_eq!(job.kind, PouKind::Function);
        compiler.compile_ladder_job(&job)?;
    }
    let linked = compiler.finish()?;
    assert_eq!(linked.instance_dbs.len(), 0);
    let mut plc = clp_core::Plc::new(&linked.layout, linked.program, profile.timing(10))?;
    let x = profile.address("MW0")?;
    let y = profile.address("MW1")?;
    plc.memory.write(x, Value::Int(10))?;
    plc.set_mode(Mode::Run)?;
    plc.scan()?;
    assert_eq!(plc.memory.read(y)?, Value::Int(11));
    plc.scan()?;
    assert_eq!(plc.memory.read(y)?, Value::Int(11));
    Ok(())
}

#[test]
fn duplicate_fb_instance_and_unknown_callee_are_rejected() -> Result {
    let profile = Profile::builtin("siemens")?;
    let pous = vec![count_pou()];
    let diagram: Diagram = "USE(U1, Counter, I0.0, Q0.0)\nUSE(U1, Counter, I0.1, Q0.1)".parse()?;
    let mut compiler = PouCompiler::new(&profile, &Tags::new(), &UdtDefs::new(), &pous)?;
    let error = compiler
        .compile_main_ladder(&diagram)
        .err()
        .ok_or("duplicate instance must fail")?;
    assert!(error.to_string().contains("duplicada") || error.to_string().contains("Conflito"));
    let unknown: Diagram = "USE(U1, Missing, I0.0, Q0.0)".parse()?;
    let mut compiler = PouCompiler::new(&profile, &Tags::new(), &UdtDefs::new(), &pous)?;
    let error = compiler
        .compile_main_ladder(&unknown)
        .err()
        .ok_or("unknown FB must fail")?;
    assert!(error.to_string().contains("FB desconhecido"), "{error}");
    Ok(())
}

#[test]
fn pou_interface_validation_and_sections() -> Result {
    let profile = Profile::builtin("siemens")?;
    let mut interface = PouInterface::default();
    interface.inputs.push(PouVar::new("In", PouType::Bool));
    interface.outputs.push(PouVar::new("Out", PouType::Bool));
    interface.inouts.push(PouVar::new("Io", PouType::Int));
    interface
        .locals
        .push(PouVar::new("Count", PouType::Int).with_initial("5"));
    interface.temps.push(PouVar::new("Tmp", PouType::Time));
    let sections: Vec<PouSection> = interface.iter().map(|(section, _)| section).collect();
    assert_eq!(
        sections,
        vec![
            PouSection::Input,
            PouSection::Output,
            PouSection::InOut,
            PouSection::Local,
            PouSection::Temp
        ]
    );
    let body: Diagram = "NO(In) COIL(Out)".parse()?;
    let fb = Pou::function_block("Valid", interface.clone(), PouBody::Ladder(body));
    fb.validate(&profile)
        .map_err(|e| -> Box<dyn Error> { e.into() })?;
    let mut bad = interface;
    bad.inputs.push(PouVar::new("In", PouType::Bool));
    assert!(
        Pou::function_block("Bad", bad, PouBody::St(String::new()))
            .validate(&profile)
            .is_err()
    );
    Ok(())
}

#[test]
fn siemens_db_layout_and_initial_values_cover_all_scalar_types() -> Result {
    let profile = Profile::builtin("siemens")?;
    let interface = PouInterface {
        inputs: vec![PouVar::new("Run", PouType::Bool)],
        outputs: vec![PouVar::new("Done", PouType::Bool)],
        inouts: vec![PouVar::new("Count", PouType::Int)],
        locals: vec![
            PouVar::new("Total", PouType::DInt).with_initial("DINT#42"),
            PouVar::new("Level", PouType::Real).with_initial("1.5"),
            PouVar::new("Delay", PouType::Time).with_initial("T#250ms"),
        ],
        temps: vec![],
    };
    let body: Diagram = "NO(Run) COIL(Done)".parse()?;
    let fb = Pou::function_block("Layout", interface, PouBody::Ladder(body));
    let diagram: Diagram = "USE(U1, Layout, I0.0, Q0.0, MW0)".parse()?;
    let mut compiler = PouCompiler::new(&profile, &Tags::new(), &UdtDefs::new(), &[fb])?;
    compiler.compile_main_ladder(&diagram)?;
    while let Some(job) = compiler.next_job() {
        compiler.compile_ladder_job(&job)?;
    }
    let linked = compiler.finish()?;
    let db = linked.instance_dbs.instance("U1").ok_or("missing U1")?;
    assert_eq!(db.number, 1);
    assert_eq!(db.fields["Run"].siemens_label(), "DB1.DBX0.0");
    assert_eq!(db.fields["Done"].siemens_label(), "DB1.DBX0.1");
    assert_eq!(db.fields["Count"].siemens_label(), "DB1.DBW2");
    assert_eq!(db.fields["Total"].siemens_label(), "DB1.DBD4");
    assert_eq!(db.fields["Level"].siemens_label(), "DB1.DBD8");
    assert_eq!(db.fields["Delay"].siemens_label(), "DB1.DBD12");
    assert_eq!(db.fields["Total"].initial, Value::DInt(42));
    assert_eq!(db.fields["Level"].initial, Value::Real(1.5));
    assert_eq!(db.fields["Delay"].initial, Value::Time(250));
    assert_eq!(
        linked.instance_dbs.resolve("DB1.DBD4"),
        Some(db.fields["Total"].address)
    );
    assert_eq!(
        linked.instance_dbs.resolve("U1.Level"),
        Some(db.fields["Level"].address)
    );
    Ok(())
}

#[test]
fn iec_ctud_latches_roundtrip_and_validate_interface() -> Result {
    let profile = Profile::builtin("siemens")?;
    for (text, ty) in [
        ("CTUD", PouType::Ctud),
        ("SR", PouType::Sr),
        ("RS", PouType::Rs),
    ] {
        assert_eq!(
            text.parse::<PouType>()
                .map_err(|error| -> Box<dyn Error> { error.into() })?,
            ty
        );
        assert_eq!(ty.name(), text);
        assert_eq!(ty.to_string(), text);
    }
    let interface = PouInterface {
        inputs: vec![PouVar::new("In", PouType::Bool)],
        outputs: vec![PouVar::new("Out", PouType::Bool)],
        inouts: vec![],
        locals: vec![
            PouVar::new("Counter", PouType::Ctud),
            PouVar::new("LatchSr", PouType::Sr),
            PouVar::new("LatchRs", PouType::Rs),
        ],
        temps: vec![PouVar::new("TempCounter", PouType::Ctud)],
    };
    let body: Diagram = "NO(In) COIL(Out)".parse()?;
    let fb = Pou::function_block("IecBlocks", interface, PouBody::Ladder(body));
    fb.validate(&profile)
        .map_err(|error| -> Box<dyn Error> { error.into() })?;
    for ty in [PouType::Ctud, PouType::Sr, PouType::Rs] {
        let name = ty.name().to_string();
        let mut bad = PouInterface::default();
        bad.inputs.push(PouVar::new("Pin", ty.clone()));
        let error = Pou::function_block("BadPin", bad, PouBody::St(String::new()))
            .validate(&profile)
            .err()
            .ok_or("non-scalar pin must fail")?;
        assert!(error.contains("precisa ser escalar"), "{error}");
        assert!(
            PouVar::new("Init", ty)
                .with_initial("1")
                .initial_value()
                .is_err(),
            "initial on {name}"
        );
    }
    Ok(())
}

#[test]
fn project_pous_rejects_program_main() -> Result {
    let profile = Profile::builtin("siemens")?;
    let body: Diagram = "NO(I0.0) COIL(Q0.0)".parse()?;
    let main = Pou::program("Main", PouBody::Ladder(body));
    let error = validate_pous(std::slice::from_ref(&main), &profile)
        .err()
        .ok_or("PROGRAM in pous must fail")?;
    assert!(error.to_string().contains("program/st"), "{error}");
    assert!(PouCompiler::new(&profile, &Tags::new(), &UdtDefs::new(), &[main]).is_err());
    Ok(())
}

#[test]
fn function_call_omitted_input_uses_declared_initial() -> Result {
    let profile = Profile::builtin("siemens")?;
    let interface = PouInterface {
        inputs: vec![
            PouVar::new("A", PouType::Int).with_initial("5"),
            PouVar::new("B", PouType::Int),
            PouVar::new("C", PouType::Int).with_initial("9"),
        ],
        outputs: vec![PouVar::new("Y", PouType::Int)],
        inouts: vec![],
        locals: vec![],
        temps: vec![],
    };
    let body: Diagram = "ADD(A, B, Y)".parse()?;
    let fc = Pou::function("DefaultAdd", interface, PouBody::Ladder(body));
    let pous = [fc];
    let b = profile.address("MW2")?;
    let y = profile.address("MW0")?;
    let args = || {
        vec![
            PouCallArg {
                name: "B".into(),
                input: Some(Operand::Ref(b)),
                output: None,
            },
            PouCallArg {
                name: "Y".into(),
                input: None,
                output: Some(Operand::Ref(y)),
            },
        ]
    };

    let mut compiler = PouCompiler::new(&profile, &Tags::new(), &UdtDefs::new(), &pous)?;
    let blocks = PouCallHost::call_function(&mut compiler, "DefaultAdd", args())?;
    let ops: Vec<&str> = blocks.iter().map(|block| block.op.as_str()).collect();
    assert_eq!(ops, vec!["MOVE", "MOVE", "MOVE", "CALL", "MOVE"]);
    let defaults = &blocks[..3];
    assert!(
        defaults
            .iter()
            .any(|block| block.operands.first() == Some(&Operand::Literal(Value::Int(5))))
    );
    assert!(
        defaults
            .iter()
            .any(|block| block.operands.first() == Some(&Operand::Literal(Value::Int(9))))
    );
    let fields: BTreeSet<Address> = defaults
        .iter()
        .filter_map(|block| match block.operands.get(1) {
            Some(Operand::Ref(address)) => Some(*address),
            _ => None,
        })
        .collect();
    assert_eq!(fields.len(), 3, "A, B and C must use distinct fields");
    assert!(!fields.contains(&b) && !fields.contains(&y));

    // Missing required input without initial is still rejected.
    let mut compiler = PouCompiler::new(&profile, &Tags::new(), &UdtDefs::new(), &pous)?;
    let error = PouCallHost::call_function(
        &mut compiler,
        "DefaultAdd",
        vec![PouCallArg {
            name: "Y".into(),
            input: None,
            output: Some(Operand::Ref(y)),
        }],
    )
    .err()
    .ok_or("missing required input must fail")?;
    assert!(error.contains("Falta valor para VAR_INPUT 'B'"), "{error}");
    Ok(())
}
