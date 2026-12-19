//! User POUs called from Structured Text through the `PouCallHost` contract.
use clp_core::{Address, Area, Mode, Operand, Plc, ProcessImage, Value};
use clp_ladder::UdtDefs;
use clp_ladder::pou::{
    BoundVar, FbInstance, Pou, PouBindings, PouBody, PouCallArg, PouCallBlock, PouCallHost,
    PouInterface, PouKind, PouType, PouVar, pou_call_target,
};
use clp_profiles::Profile;
use clp_st::{Compiled, Diagnostic, compile_pou_body_with_host, compile_with_host};
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn tags() -> BTreeMap<String, String> {
    BTreeMap::new()
}

fn fb_motor() -> Pou {
    let interface = PouInterface {
        inputs: vec![
            PouVar::new("IN", PouType::Bool),
            PouVar::new("PT", PouType::Time),
        ],
        outputs: vec![
            PouVar::new("OUT", PouType::Bool),
            PouVar::new("CV", PouType::Int),
        ],
        inouts: vec![PouVar::new("SHARED", PouType::Bool)],
        locals: vec![
            PouVar::new("T", PouType::Ton),
            PouVar::new("SCRATCH", PouType::Int),
        ],
        temps: Vec::new(),
    };
    Pou::function_block("Motor", interface, PouBody::St(String::new()))
}

fn fc_soma() -> Pou {
    let interface = PouInterface {
        inputs: vec![
            PouVar::new("A", PouType::Int),
            PouVar::new("B", PouType::Int),
        ],
        outputs: vec![PouVar::new("Y", PouType::Int)],
        inouts: Vec::new(),
        locals: Vec::new(),
        temps: Vec::new(),
    };
    Pou::function("Soma", interface, PouBody::St(String::new()))
}

struct MockHost {
    pous: BTreeMap<String, Pou>,
    declared: Vec<(String, String)>,
    fb_calls: Vec<(String, Vec<PouCallArg>)>,
    fc_calls: Vec<(String, Vec<PouCallArg>)>,
    declare_error: Option<String>,
    call_error: Option<String>,
    next_db: u32,
}

impl MockHost {
    fn new() -> Self {
        let mut pous = BTreeMap::new();
        pous.insert("Motor".into(), fb_motor());
        pous.insert("Soma".into(), fc_soma());
        Self {
            pous,
            declared: Vec::new(),
            fb_calls: Vec::new(),
            fc_calls: Vec::new(),
            declare_error: None,
            call_error: None,
            next_db: 1,
        }
    }

    fn fb_instance(&self, type_name: &str, instance_name: &str, db: u32) -> FbInstance {
        let interface = self
            .pous
            .get(type_name)
            .map(|pou| pou.interface.clone())
            .unwrap_or_default();
        let mut vars = BTreeMap::new();
        let base = 4 + (db as usize) * 8;
        for (ordinal, (_, var)) in interface.iter().enumerate() {
            let slot = base + ordinal;
            let address = match &var.ty {
                PouType::Bool => Address::new(Area::Marker, slot),
                PouType::Int => Address::new(Area::Word, slot),
                PouType::DInt => Address::new(Area::DWord, slot),
                PouType::Real => Address::new(Area::Real, slot),
                PouType::Time => Address::new(Area::Time, slot),
                PouType::Ton | PouType::Tof | PouType::Tp => {
                    Address::new(Area::TimerQ, db as usize)
                }
                PouType::Ctu | PouType::Ctd => Address::new(Area::CounterQ, db as usize),
                _ => Address::new(Area::Marker, slot),
            };
            vars.insert(
                var.name.clone(),
                BoundVar {
                    ty: var.ty.clone(),
                    address,
                },
            );
        }
        FbInstance {
            key: format!("{instance_name}:{type_name}"),
            type_name: type_name.into(),
            interface,
            vars,
            target: pou_call_target(db as usize),
            db,
        }
    }
}

impl PouCallHost for MockHost {
    fn has_pou(&self, name: &str) -> bool {
        self.pous.contains_key(name)
    }

    fn pou(&self, name: &str) -> Option<&Pou> {
        self.pous.get(name)
    }

    fn declare_fb_instance(
        &mut self,
        type_name: &str,
        instance_name: &str,
    ) -> std::result::Result<FbInstance, String> {
        if let Some(error) = &self.declare_error {
            return Err(error.clone());
        }
        let Some(pou) = self.pous.get(type_name) else {
            return Err(format!("FB desconhecido: {type_name}"));
        };
        if pou.kind != PouKind::FunctionBlock {
            return Err(format!("{type_name} não é um FB"));
        }
        let db = self.next_db;
        self.next_db += 1;
        self.declared.push((type_name.into(), instance_name.into()));
        Ok(self.fb_instance(type_name, instance_name, db))
    }

    fn call_fb_instance(
        &mut self,
        instance: &FbInstance,
        args: Vec<PouCallArg>,
    ) -> std::result::Result<Vec<PouCallBlock>, String> {
        if let Some(error) = &self.call_error {
            return Err(error.clone());
        }
        self.fb_calls.push((instance.key.clone(), args.clone()));
        let mut blocks = Vec::new();
        for arg in &args {
            if let Some(input) = arg.input {
                let field = instance
                    .vars
                    .get(&arg.name)
                    .ok_or_else(|| format!("Campo ausente: {}", arg.name))?;
                blocks.push(PouCallBlock {
                    op: "MOVE".into(),
                    operands: vec![input, Operand::Ref(field.address)],
                });
            }
        }
        blocks.push(PouCallBlock {
            op: "CALL".into(),
            operands: vec![Operand::Target(instance.target)],
        });
        for arg in args.iter().rev() {
            if let Some(output) = arg.output {
                let field = instance
                    .vars
                    .get(&arg.name)
                    .ok_or_else(|| format!("Campo ausente: {}", arg.name))?;
                blocks.push(PouCallBlock {
                    op: "MOVE".into(),
                    operands: vec![Operand::Ref(field.address), output],
                });
            }
        }
        Ok(blocks)
    }

    fn call_function(
        &mut self,
        callee: &str,
        args: Vec<PouCallArg>,
    ) -> std::result::Result<Vec<PouCallBlock>, String> {
        if let Some(error) = &self.call_error {
            return Err(error.clone());
        }
        self.fc_calls.push((callee.into(), args));
        Ok(vec![PouCallBlock {
            op: "CALL".into(),
            operands: vec![Operand::Target(pou_call_target(9))],
        }])
    }
}

fn expect_errors(
    result: std::result::Result<Compiled, Vec<Diagnostic>>,
) -> Result<Vec<Diagnostic>> {
    match result {
        Ok(_) => Err("compilou, mas devia falhar".into()),
        Err(errors) => Ok(errors),
    }
}

fn block_ops(compiled: &Compiled) -> Vec<String> {
    compiled
        .ir_signature()
        .lines()
        .flat_map(|line| line.split(" ; "))
        .filter_map(|node| node.split('(').next())
        .map(str::to_string)
        .collect()
}

#[test]
fn user_fb_declaration_and_call_lower_through_host() -> Result {
    let profile = Profile::builtin("siemens")?;
    let mut host = MockHost::new();
    let source = "\
        VAR_INPUT Start AT I0.0 : BOOL; END_VAR
        VAR_OUTPUT Done AT Q0.0 : BOOL; END_VAR
        VAR Inst : Motor; Shared AT M0.0 : BOOL; END_VAR
        Inst(IN := Start, PT := T#100ms, SHARED := Shared, OUT => Done);
    ";
    let compiled = compile_with_host(
        source,
        &profile,
        &tags(),
        &UdtDefs::new(),
        &BTreeSet::new(),
        &mut host,
    )
    .map_err(|errors| errors[0].to_string())?;
    assert!(!compiled.program.networks.is_empty());
    assert_eq!(
        host.declared,
        vec![("Motor".to_string(), "Inst".to_string())]
    );
    assert_eq!(host.fb_calls.len(), 1);
    let (key, args) = &host.fb_calls[0];
    assert_eq!(key, "Inst:Motor");
    assert_eq!(args.len(), 4, "OUT => Done must also reach the host");
    let start = Address::new(Area::Input, 0);
    let done = Address::new(Area::Output, 0);
    let shared = Address::new(Area::Marker, 0);
    assert_eq!(
        args[0],
        PouCallArg {
            name: "IN".into(),
            input: Some(Operand::Ref(start)),
            output: None
        }
    );
    assert_eq!(args[1].name, "PT");
    assert_eq!(args[1].input, Some(Operand::Literal(Value::Time(100))));
    assert_eq!(
        args[2],
        PouCallArg {
            name: "SHARED".into(),
            input: Some(Operand::Ref(shared)),
            output: Some(Operand::Ref(shared))
        }
    );
    assert_eq!(
        args[3],
        PouCallArg {
            name: "OUT".into(),
            input: None,
            output: Some(Operand::Ref(done))
        }
    );
    Ok(())
}

#[test]
fn user_fb_output_binding_and_field_access_compile() -> Result {
    let profile = Profile::builtin("siemens")?;
    let mut host = MockHost::new();
    let source = "\
        VAR_OUTPUT Done AT Q0.0 : BOOL; Ready AT Q0.1 : BOOL; END_VAR
        VAR Inst : Motor; Shared AT M0.0 : BOOL; END_VAR
        Inst(IN := TRUE, PT := T#10ms, SHARED := Shared, OUT => Done);
        Ready := Inst.OUT AND Inst.T.Q;
    ";
    let compiled = compile_with_host(
        source,
        &profile,
        &tags(),
        &UdtDefs::new(),
        &BTreeSet::new(),
        &mut host,
    )
    .map_err(|errors| errors[0].to_string())?;
    let args = &host.fb_calls[0].1;
    assert_eq!(args.len(), 4);
    assert_eq!(
        args[3],
        PouCallArg {
            name: "OUT".into(),
            input: None,
            output: Some(Operand::Ref(Address::new(Area::Output, 0)))
        }
    );
    let ops = block_ops(&compiled);
    assert!(
        ops.iter().filter(|op| op.as_str() == "MOVE").count() >= 2,
        "{ops:?}"
    );
    assert!(ops.iter().any(|op| op == "CALL"), "{ops:?}");
    Ok(())
}

#[test]
fn user_fc_call_and_named_arguments_lower_through_host() -> Result {
    let profile = Profile::builtin("siemens")?;
    let mut host = MockHost::new();
    let source = "\
        VAR_INPUT A AT MW0 : INT; END_VAR
        VAR_OUTPUT Y AT MW2 : INT; END_VAR
        Soma(A := A, B := 2, Y => Y);
    ";
    let compiled = compile_with_host(
        source,
        &profile,
        &tags(),
        &UdtDefs::new(),
        &BTreeSet::new(),
        &mut host,
    )
    .map_err(|errors| errors[0].to_string())?;
    assert_eq!(host.fc_calls.len(), 1);
    let (callee, args) = &host.fc_calls[0];
    assert_eq!(callee, "Soma");
    assert_eq!(args.len(), 3);
    assert_eq!(
        args[0],
        PouCallArg {
            name: "A".into(),
            input: Some(Operand::Ref(Address::new(Area::Word, 0))),
            output: None
        }
    );
    assert_eq!(args[1].input, Some(Operand::Literal(Value::Int(2))));
    assert_eq!(
        args[2],
        PouCallArg {
            name: "Y".into(),
            input: None,
            output: Some(Operand::Ref(Address::new(Area::Word, 2)))
        }
    );
    assert_eq!(block_ops(&compiled), vec!["CALL"]);
    Ok(())
}

#[test]
fn user_call_errors_are_clear() -> Result {
    let profile = Profile::builtin("siemens")?;
    let mut host = MockHost::new();
    let check = |source: &str, needle: &str, host: &mut MockHost| -> Result {
        let errors = expect_errors(compile_with_host(
            source,
            &profile,
            &tags(),
            &UdtDefs::new(),
            &BTreeSet::new(),
            host,
        ))?;
        assert!(
            errors.iter().any(|error| error.msg.contains(needle)),
            "{errors:?} (esperava {needle})"
        );
        Ok(())
    };
    check(
        "VAR Inst : Motor; END_VAR Inst(OUT := TRUE);",
        "use '=>'",
        &mut host,
    )?;
    check(
        "VAR Inst : Motor; END_VAR Inst(IN => Done);",
        "use ':='",
        &mut host,
    )?;
    check(
        "VAR Inst : Motor; END_VAR VAR X : BOOL; END_VAR Inst(UNKNOWN := X);",
        "desconhecido",
        &mut host,
    )?;
    check(
        "VAR Inst : Motor; END_VAR Inst(SHARED := TRUE);",
        "variável ou endereço gravável",
        &mut host,
    )?;
    check(
        "VAR Inst : Motor; END_VAR VAR X : BOOL; END_VAR Inst(IN := TRUE, PT := T#1s, OUT := X);",
        "é uma saída",
        &mut host,
    )?;
    check(
        "VAR Inst : Motor; END_VAR Inst(IN := TRUE, PT := T#1s, SHARED := Missing);",
        "não declarada",
        &mut host,
    )?;
    check(
        "VAR Inst : Motor; END_VAR Inst(IN := TRUE, PT := T#1s, SCRATCH := TRUE);",
        "não é um pino de chamada",
        &mut host,
    )?;
    check("VAR Inst : Soma; END_VAR", "é uma função (FC)", &mut host)?;
    check("Inst();", "não declarado", &mut host)?;
    check("VAR X : Motor; END_VAR Inst();", "não declarado", &mut host)?;
    check(
        "Soma(A := 1);",
        "Falta o argumento obrigatório 'B'",
        &mut host,
    )?;
    check(
        "VAR Inst : Motor; Shared AT M0.0 : BOOL; END_VAR Inst(IN := TRUE, PT := T#1s, SHARED := Shared, OUT => TRUE);",
        "Saída 'OUT'",
        &mut host,
    )?;
    host.declare_error = Some("DB sem espaço".into());
    check("VAR Inst : Motor; END_VAR", "DB sem espaço", &mut host)?;
    host.declare_error = None;
    host.call_error = Some("limite de chamadas".into());
    check(
        "VAR Inst : Motor; Shared AT M0.0 : BOOL; END_VAR Inst(IN := TRUE, PT := T#1s, SHARED := Shared);",
        "limite de chamadas",
        &mut host,
    )?;
    Ok(())
}

#[test]
fn var_in_out_and_var_temp_declarations_compile_and_bind() -> Result {
    let profile = Profile::builtin("siemens")?;
    let mut host = MockHost::new();
    let source = "\
        VAR_IN_OUT Shared AT M0.0 : BOOL; Count AT MW0 : INT; END_VAR
        VAR_TEMP Scratch AT MW2 : INT; END_VAR
        Scratch := Count + 1;
        Shared := Shared AND I0.0;
    ";
    let compiled = compile_with_host(
        source,
        &profile,
        &tags(),
        &UdtDefs::new(),
        &BTreeSet::new(),
        &mut host,
    )
    .map_err(|errors| errors[0].to_string())?;
    assert_eq!(compiled.bindings["Shared"], Address::new(Area::Marker, 0));
    assert_eq!(compiled.bindings["Count"], Address::new(Area::Word, 0));
    assert_eq!(compiled.bindings["Scratch"], Address::new(Area::Word, 2));
    let mut plc = Plc::new(&profile.memory, compiled.program, profile.timing(10))?;
    plc.set_mode(Mode::Run)?;
    plc.memory
        .write(Address::new(Area::Word, 0), Value::Int(4))?;
    plc.memory
        .write(Address::new(Area::Marker, 0), Value::Bool(true))?;
    plc.memory
        .set_input(Address::new(Area::Input, 0), Value::Bool(true))?;
    plc.scan()?;
    assert_eq!(plc.memory.read(Address::new(Area::Word, 2))?, Value::Int(5));
    assert_eq!(
        plc.memory.read(Address::new(Area::Marker, 0))?,
        Value::Bool(true)
    );
    Ok(())
}

fn body_bindings() -> (PouInterface, PouBindings) {
    let interface = PouInterface {
        inputs: vec![
            PouVar::new("Start", PouType::Bool),
            PouVar::new("Limit", PouType::Int),
        ],
        outputs: vec![
            PouVar::new("Run", PouType::Bool),
            PouVar::new("Total", PouType::Int),
        ],
        inouts: vec![PouVar::new("Shared", PouType::Bool)],
        locals: vec![
            PouVar::new("Timer", PouType::Ton),
            PouVar::new("Inst", PouType::Named("Motor".into())),
        ],
        temps: vec![PouVar::new("Scratch", PouType::Int)],
    };
    let mut vars = BTreeMap::new();
    for (name, ty, address) in [
        ("Start", PouType::Bool, Address::new(Area::Input, 0)),
        ("Limit", PouType::Int, Address::new(Area::Word, 10)),
        ("Run", PouType::Bool, Address::new(Area::Output, 0)),
        ("Total", PouType::Int, Address::new(Area::Word, 0)),
        ("Shared", PouType::Bool, Address::new(Area::Marker, 0)),
        ("Timer", PouType::Ton, Address::new(Area::TimerQ, 0)),
        ("Scratch", PouType::Int, Address::new(Area::Word, 20)),
    ] {
        vars.insert(name.into(), BoundVar { ty, address });
    }
    let host = MockHost::new();
    let instance = host.fb_instance("Motor", "Inst", 3);
    let mut instances = BTreeMap::new();
    instances.insert("Inst".into(), instance);
    (interface, PouBindings { vars, instances })
}

#[test]
fn pou_body_uses_interface_bindings_and_calls_instances() -> Result {
    let profile = Profile::builtin("siemens")?;
    let (interface, bindings) = body_bindings();
    let mut host = MockHost::new();
    let source = "\
        IF Start THEN
          Run := TRUE;
        ELSE
          Run := FALSE;
        END_IF;
        Total := Limit + 1;
        Scratch := Total;
        IF Shared THEN
          Total := Scratch + 1;
        END_IF;
        Timer(IN := Start, PT := T#10ms);
        Run := Run AND Timer.Q;
        Inst(IN := Start, PT := T#10ms, SHARED := Shared, OUT => Run);
    ";
    let compiled = compile_pou_body_with_host(
        source,
        &interface,
        &bindings,
        &profile,
        &tags(),
        &UdtDefs::new(),
        &BTreeSet::new(),
        &mut host,
    )
    .map_err(|errors| errors[0].to_string())?;
    assert_eq!(host.fb_calls.len(), 1);
    let (key, args) = &host.fb_calls[0];
    assert_eq!(key, "Inst:Motor");
    assert_eq!(args.len(), 4);
    assert_eq!(host.fc_calls.len(), 0);
    assert_eq!(compiled.bindings["Start"], Address::new(Area::Input, 0));
    assert_eq!(compiled.bindings["Total"], Address::new(Area::Word, 0));
    assert!(compiled.addresses.contains(&Address::new(Area::Word, 20)));

    assert!(block_ops(&compiled).iter().any(|op| op == "CALL"));

    // Without a queued user-POU CALL (linked later by the host), the body runs
    // in main and reads/writes the addresses received from PouBindings.
    let mut host_plain = MockHost::new();
    let runnable = compile_pou_body_with_host(
        "\
        IF Start THEN
          Run := TRUE;
        ELSE
          Run := FALSE;
        END_IF;
        Total := Limit + 1;
        Scratch := Total;
        IF Shared THEN
          Total := Scratch + 1;
        END_IF;
        Timer(IN := Start, PT := T#10ms);
        ",
        &interface,
        &bindings,
        &profile,
        &tags(),
        &UdtDefs::new(),
        &BTreeSet::new(),
        &mut host_plain,
    )
    .map_err(|errors| errors[0].to_string())?;
    let mut plc = Plc::new(&profile.memory, runnable.program, profile.timing(10))?;
    plc.set_mode(Mode::Run)?;
    plc.memory
        .set_input(Address::new(Area::Input, 0), Value::Bool(true))?;
    plc.memory
        .write(Address::new(Area::Word, 10), Value::Int(4))?;
    plc.memory
        .write(Address::new(Area::Marker, 0), Value::Bool(true))?;
    plc.scan()?;
    assert_eq!(
        plc.memory.read(Address::new(Area::Output, 0))?,
        Value::Bool(true)
    );
    assert_eq!(plc.memory.read(Address::new(Area::Word, 0))?, Value::Int(6));
    assert_eq!(
        plc.memory.read(Address::new(Area::Word, 20))?,
        Value::Int(5)
    );
    Ok(())
}

#[test]
fn pou_body_rejects_declarations_and_missing_bindings() -> Result {
    let profile = Profile::builtin("siemens")?;
    let (interface, bindings) = body_bindings();
    let mut host = MockHost::new();
    let errors = expect_errors(compile_pou_body_with_host(
        "VAR X : INT; END_VAR X := 1;",
        &interface,
        &bindings,
        &profile,
        &tags(),
        &UdtDefs::new(),
        &BTreeSet::new(),
        &mut host,
    ))?;
    assert!(errors[0].msg.contains("Declarações VAR_*"), "{errors:?}");

    // Interface input is read-only in the body.
    let errors = expect_errors(compile_pou_body_with_host(
        "Start := FALSE;",
        &interface,
        &bindings,
        &profile,
        &tags(),
        &UdtDefs::new(),
        &BTreeSet::new(),
        &mut host,
    ))?;
    assert!(
        errors
            .iter()
            .any(|error| error.msg.contains("somente leitura")),
        "{errors:?}"
    );

    // Missing binding is diagnosed with the variable name.
    let mut incomplete = bindings.clone();
    incomplete.vars.remove("Scratch");
    let errors = expect_errors(compile_pou_body_with_host(
        "Scratch := 1;",
        &interface,
        &incomplete,
        &profile,
        &tags(),
        &UdtDefs::new(),
        &BTreeSet::new(),
        &mut host,
    ))?;
    assert!(
        errors.iter().any(|error| error.msg.contains("Scratch")),
        "{errors:?}"
    );

    // Wrong bound type is rejected.
    let mut wrong = bindings.clone();
    if let Some(bound) = wrong.vars.get_mut("Limit") {
        bound.ty = PouType::Bool;
    }
    let errors = expect_errors(compile_pou_body_with_host(
        "Total := Limit;",
        &interface,
        &wrong,
        &profile,
        &tags(),
        &UdtDefs::new(),
        &BTreeSet::new(),
        &mut host,
    ))?;
    assert!(
        errors
            .iter()
            .any(|error| error.msg.contains("esperado INT")),
        "{errors:?}"
    );
    Ok(())
}
