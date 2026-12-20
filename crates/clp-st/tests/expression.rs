//! Standalone read-only expression parser/evaluator tests.

use clp_core::{Mode, Plc, ProcessImage, Value};
use clp_ladder::Tags;
use clp_profiles::Profile;
use clp_st::{Diagnostic, parse_expression};
use std::collections::BTreeMap;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn eval_with<E: std::fmt::Display>(
    src: &str,
    mut resolve: impl FnMut(&str) -> std::result::Result<Value, E>,
) -> std::result::Result<Value, Diagnostic> {
    parse_expression(src).and_then(|parsed| parsed.eval(&mut resolve))
}

fn eval(src: &str, vars: &[(&str, Value)]) -> Result<Value> {
    let map: BTreeMap<&str, Value> = vars.iter().copied().collect();
    let value = eval_with(src, |name| {
        map.get(name)
            .copied()
            .ok_or_else(|| format!("Referência desconhecida: '{name}'."))
    })?;
    Ok(value)
}

fn eval_err_with(src: &str, vars: &[(&str, Value)]) -> Result<Diagnostic> {
    let map: BTreeMap<&str, Value> = vars.iter().copied().collect();
    match eval_with(src, |name| {
        map.get(name)
            .copied()
            .ok_or_else(|| format!("Referência desconhecida: '{name}'."))
    }) {
        Ok(value) => Err(format!("esperava erro, mas avaliou para {value:?}").into()),
        Err(error) => Ok(error),
    }
}

fn eval_err(src: &str) -> Result<Diagnostic> {
    match eval_with(src, |_| Ok::<Value, String>(Value::Int(0))) {
        Ok(value) => Err(format!("esperava erro, mas avaliou para {value:?}").into()),
        Err(error) => Ok(error),
    }
}

fn compile_st(src: &str, profile: &Profile, tags: &Tags) -> Result<clp_st::Compiled> {
    clp_st::compile(src, profile, tags)
        .map_err(|errors| {
            errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(" | ")
        })
        .map_err(Into::into)
}

fn parse_err(src: &str) -> Result<Diagnostic> {
    match parse_expression(src) {
        Ok(_) => Err(format!("esperava erro de sintaxe em {src:?}").into()),
        Err(error) => Ok(error),
    }
}

#[test]
fn literals_precedence_and_arithmetic() -> Result {
    assert_eq!(eval("1 + 2 * 3", &[])?, Value::Int(7));
    assert_eq!(eval("(1 + 2) * 3", &[])?, Value::Int(9));
    assert_eq!(eval("10 / 3", &[])?, Value::Int(3));
    assert_eq!(eval("-7 / 2", &[])?, Value::Int(-3));
    assert_eq!(eval("-7 MOD 2", &[])?, Value::Int(-1));
    assert_eq!(eval("7 MOD -2", &[])?, Value::Int(1));
    assert_eq!(eval("+5", &[])?, Value::Int(5));
    assert_eq!(eval("- -5", &[])?, Value::Int(5));
    assert_eq!(eval("1 + 2.5", &[])?, Value::Real(3.5));
    assert_eq!(eval("1 + DINT#40000", &[])?, Value::DInt(40001));
    assert_eq!(eval("INT#30000 + 1000", &[])?, Value::Int(31000));
    assert_eq!(eval("32767", &[])?, Value::Int(32767));
    assert_eq!(eval("32768", &[])?, Value::DInt(32768));
    assert_eq!(eval("-2147483648", &[])?, Value::DInt(i32::MIN));
    assert_eq!(eval("INT#-3", &[])?, Value::Int(-3));
    assert_eq!(eval("DINT#-70000", &[])?, Value::DInt(-70000));
    assert_eq!(eval("REAL#1.5", &[])?, Value::Real(1.5));
    assert_eq!(eval("BOOL#TRUE", &[])?, Value::Bool(true));
    assert_eq!(eval("T#250ms", &[])?, Value::Time(250));
    let error = eval_err("T#1s + 0 * 1")?;
    assert!(
        error.msg.contains("não se aplica a TIME e INT"),
        "{error:?}"
    );
    Ok(())
}

#[test]
fn unary_logical_bitwise_and_promotion() -> Result {
    assert_eq!(eval("NOT TRUE", &[])?, Value::Bool(false));
    assert_eq!(eval("NOT FALSE", &[])?, Value::Bool(true));
    assert_eq!(eval("NOT 0", &[])?, Value::Int(-1));
    assert_eq!(eval("NOT DINT#0", &[])?, Value::DInt(-1));
    assert_eq!(eval("1 AND 3", &[])?, Value::Int(1));
    assert_eq!(eval("1 OR 2", &[])?, Value::Int(3));
    assert_eq!(eval("5 XOR 3", &[])?, Value::Int(6));
    assert_eq!(eval("INT#-1 AND DINT#255", &[])?, Value::DInt(255));
    assert_eq!(eval("TRUE AND FALSE", &[])?, Value::Bool(false));
    assert_eq!(eval("TRUE OR FALSE", &[])?, Value::Bool(true));
    assert_eq!(eval("TRUE XOR TRUE", &[])?, Value::Bool(false));
    assert_eq!(
        eval("X + Y", &[("X", Value::Int(2)), ("Y", Value::DInt(3))])?,
        Value::DInt(5)
    );
    Ok(())
}

#[test]
fn comparisons_and_time_semantics() -> Result {
    assert_eq!(eval("1 = 1", &[])?, Value::Bool(true));
    assert_eq!(eval("1 <> 2", &[])?, Value::Bool(true));
    assert_eq!(eval("1 < 2", &[])?, Value::Bool(true));
    assert_eq!(eval("2 <= 2", &[])?, Value::Bool(true));
    assert_eq!(eval("3 > 2", &[])?, Value::Bool(true));
    assert_eq!(eval("3 >= 3", &[])?, Value::Bool(true));
    assert_eq!(eval("1 = DINT#1", &[])?, Value::Bool(true));
    assert_eq!(eval("1.0 = 1", &[])?, Value::Bool(true));
    assert_eq!(eval("TRUE = TRUE", &[])?, Value::Bool(true));
    assert_eq!(eval("TRUE <> FALSE", &[])?, Value::Bool(true));
    assert_eq!(eval("T#1s = T#1000ms", &[])?, Value::Bool(true));
    assert_eq!(eval("T#1s < T#2s", &[])?, Value::Bool(true));
    assert_eq!(eval("T#2s >= T#1s", &[])?, Value::Bool(true));

    let error = eval_err("T#1s + T#1s")?;
    assert!(
        error.msg.contains("não se aplica a TIME e TIME"),
        "{error:?}"
    );
    let error = eval_err("T#1s < 1000")?;
    assert!(error.msg.contains("tipos incompatíveis"), "{error:?}");
    let error = eval_err("TRUE < FALSE")?;
    assert!(error.msg.contains("BOOL admite somente"), "{error:?}");
    let error = eval_err("TRUE = 1")?;
    assert!(error.msg.contains("tipos incompatíveis"), "{error:?}");
    let error = eval_err("1 AND TRUE")?;
    assert!(
        error.msg.contains("exige dois BOOL ou dois INT/DINT"),
        "{error:?}"
    );
    let error = eval_err("1.5 MOD 1.0")?;
    assert!(
        error.msg.contains("MOD' exige operandos INT ou DINT"),
        "{error:?}"
    );
    let error = eval_err("NOT T#1s")?;
    assert!(error.msg.contains("NOT' não se aplica a TIME"), "{error:?}");
    let error = eval_err("+TRUE")?;
    assert!(error.msg.contains("'+' não se aplica a BOOL"), "{error:?}");
    Ok(())
}

#[test]
fn division_zero_and_overflow_are_errors() -> Result {
    let error = eval_err("1 / 0")?;
    assert!(error.msg.contains("Divisão por zero em DIV"), "{error:?}");
    let error = eval_err("1.0 / 0.0")?;
    assert!(error.msg.contains("Divisão por zero em DIV"), "{error:?}");
    let error = eval_err("5 MOD 0")?;
    assert!(error.msg.contains("Divisão por zero em MOD"), "{error:?}");
    assert_eq!(eval("INT#-32768 MOD INT#-1", &[])?, Value::Int(0));
    let error = eval_err("INT#-32768 / INT#-1")?;
    assert!(
        error
            .msg
            .contains("Estouro aritmético em DIV (resultado fora da faixa de INT)"),
        "{error:?}"
    );
    let error = eval_err("DINT#-2147483648 / DINT#-1")?;
    assert!(
        error
            .msg
            .contains("Estouro aritmético em DIV (resultado fora da faixa de DINT)"),
        "{error:?}"
    );
    let error = eval_err_with("X + 1", &[("X", Value::Int(i16::MAX))])?;
    assert!(
        error
            .msg
            .contains("Estouro aritmético em ADD (resultado fora da faixa de INT)"),
        "{error:?}"
    );
    let error = eval_err_with("X * 2", &[("X", Value::Int(20_000))])?;
    assert!(error.msg.contains("Estouro aritmético em MUL"), "{error:?}");
    let error = eval_err_with("X + 1", &[("X", Value::DInt(i32::MAX))])?;
    assert!(
        error
            .msg
            .contains("Estouro aritmético em ADD (resultado fora da faixa de DINT)"),
        "{error:?}"
    );
    let error = eval_err_with("-X", &[("X", Value::Int(i16::MIN))])?;
    assert!(
        error
            .msg
            .contains("Estouro aritmético em NEG (resultado fora da faixa de INT)"),
        "{error:?}"
    );
    let error = eval_err_with("R * 2.0", &[("R", Value::Real(f32::MAX))])?;
    assert!(
        error
            .msg
            .contains("Estouro aritmético em MUL (resultado fora da faixa de REAL)"),
        "{error:?}"
    );
    let error = eval_err_with("X", &[("X", Value::Real(f32::INFINITY))])?;
    assert!(error.msg.contains("REAL inválido"), "{error:?}");
    Ok(())
}

#[test]
fn references_arrays_fields_and_callback_errors() -> Result {
    let seen = std::cell::RefCell::new(Vec::new());
    let value = eval_with("MW0 + MW1", |name| -> std::result::Result<Value, String> {
        seen.borrow_mut().push(name.to_string());
        match name {
            "MW0" => Ok(Value::Int(7)),
            "MW1" => Ok(Value::Int(5)),
            _ => Err(format!("desconhecida: {name}")),
        }
    })?;
    assert_eq!(value, Value::Int(12));
    assert_eq!(
        seen.into_inner(),
        vec!["MW0".to_string(), "MW1".to_string()]
    );

    assert_eq!(
        eval(
            "Array[Idx] + Array[0] + Array[-1]",
            &[
                ("Array[Idx]", Value::Int(10)),
                ("Array[0]", Value::Int(20)),
                ("Array[-1]", Value::Int(30)),
            ]
        )?,
        Value::Int(60)
    );
    assert_eq!(
        eval("Contador >= 10", &[("Contador", Value::Int(10))])?,
        Value::Bool(true)
    );
    assert_eq!(
        eval(
            "Motor1.Run AND NOT Falha",
            &[
                ("Motor1.Run", Value::Bool(true)),
                ("Falha", Value::Bool(false)),
            ]
        )?,
        Value::Bool(true)
    );
    assert_eq!(
        eval("U1.T1.ET >= T#500ms", &[("U1.T1.ET", Value::Time(750))])?,
        Value::Bool(true)
    );
    assert_eq!(
        eval(
            "T0.ET < T0.PT",
            &[("T0.ET", Value::Time(250)), ("T0.PT", Value::Time(500))]
        )?,
        Value::Bool(true)
    );

    let error = eval_err_with("Missing + 1", &[])?;
    assert!(
        error.msg.contains("Referência desconhecida: 'Missing'"),
        "{error:?}"
    );
    assert_eq!((error.line, error.col), (1, 1));

    let error = eval_err_with("\n  MW0 +\n  Missing", &[("MW0", Value::Int(1))])?;
    assert!(error.msg.contains("Missing"), "{error:?}");
    assert_eq!((error.line, error.col), (3, 3));
    Ok(())
}

#[test]
fn standard_functions_and_eager_evaluation() -> Result {
    assert_eq!(eval("MIN(5, 2, 9)", &[])?, Value::Int(2));
    assert_eq!(eval("MAX(1, 2.5, 2)", &[])?, Value::Real(2.5));
    assert_eq!(eval("MIN(DINT#40000, 30000)", &[])?, Value::DInt(30000));
    assert_eq!(eval("LIMIT(0, 15, 10)", &[])?, Value::Int(10));
    assert_eq!(eval("LIMIT(0, -5, 10)", &[])?, Value::Int(0));
    assert_eq!(eval("LIMIT(10, 5, 0)", &[])?, Value::Int(5));
    assert_eq!(eval("LIMIT(0, 2.5, 2)", &[])?, Value::Real(2.0));
    assert_eq!(eval("SEL(TRUE, 1, 2)", &[])?, Value::Int(2));
    assert_eq!(eval("SEL(FALSE, 1, 2)", &[])?, Value::Int(1));
    assert_eq!(eval("SEL(TRUE, 1, 2.5)", &[])?, Value::Real(2.5));
    assert_eq!(eval("SEL(FALSE, 1, 2.5)", &[])?, Value::Real(1.0));
    assert_eq!(eval("SEL(TRUE, T#1s, T#2s)", &[])?, Value::Time(2000));
    assert_eq!(eval("SEL(TRUE, TRUE, FALSE)", &[])?, Value::Bool(false));
    assert_eq!(eval("MUX(0, 10, 20, 30)", &[])?, Value::Int(10));
    assert_eq!(eval("MUX(2, 10, 20, 30)", &[])?, Value::Int(30));
    assert_eq!(eval("MUX(3, 10, 20, 30)", &[])?, Value::Int(30));
    assert_eq!(eval("MUX(-1, 10, 20)", &[])?, Value::Int(20));
    assert_eq!(eval("MUX(DINT#1, 10, 20.5)", &[])?, Value::Real(20.5));
    assert_eq!(eval("MUX(1, TRUE, FALSE)", &[])?, Value::Bool(false));
    assert_eq!(eval("min(3, 1)", &[])?, Value::Int(1));
    assert_eq!(eval("mux(0, 1, 2)", &[])?, Value::Int(1));

    let error = eval_err("MIN(1)")?;
    assert!(
        error.msg.contains("MIN espera de 2 a 8 valores."),
        "{error:?}"
    );
    let error = eval_err("MAX(1, TRUE)")?;
    assert!(
        error
            .msg
            .contains("MAX espera valores INT, DINT ou REAL, encontrado BOOL."),
        "{error:?}"
    );
    let error = eval_err("LIMIT(1, 2)")?;
    assert!(
        error
            .msg
            .contains("LIMIT espera 3 argumentos: mínimo, valor e máximo."),
        "{error:?}"
    );
    let error = eval_err("LIMIT(1, TRUE, 3)")?;
    assert!(
        error
            .msg
            .contains("LIMIT espera valores INT, DINT ou REAL, encontrado BOOL."),
        "{error:?}"
    );
    let error = eval_err("SEL(1, 2, 3)")?;
    assert!(
        error
            .msg
            .contains("Tipo incompatível: esperado BOOL, encontrado INT."),
        "{error:?}"
    );
    let error = eval_err("SEL(TRUE, 1, FALSE)")?;
    assert!(
        error
            .msg
            .contains("Tipo incompatível: esperado INT, encontrado BOOL."),
        "{error:?}"
    );
    let error = eval_err("MUX(TRUE, 1, 2)")?;
    assert!(
        error
            .msg
            .contains("Seletor de MUX precisa ser INT ou DINT, encontrado BOOL."),
        "{error:?}"
    );
    let error = eval_err("MUX(0, T#1s, T#2s)")?;
    assert!(
        error
            .msg
            .contains("MUX espera valores BOOL, INT, DINT ou REAL, encontrado TIME."),
        "{error:?}"
    );
    let error = eval_err("MUX(0, TRUE, 1)")?;
    assert!(
        error
            .msg
            .contains("Tipo incompatível: esperado BOOL, encontrado INT."),
        "{error:?}"
    );
    let error = eval_err("FOO(1)")?;
    assert!(
        error
            .msg
            .contains("Função 'FOO' não é suportada em expressão"),
        "{error:?}"
    );

    for source in [
        "FALSE AND (1 / 0 = 0)",
        "SEL(TRUE, 1, 1 / 0)",
        "MUX(0, 1, 1 / 0)",
    ] {
        let error = eval_err(source)?;
        assert!(
            error.msg.contains("Divisão por zero em DIV"),
            "{source}: {error:?}"
        );
    }
    Ok(())
}

#[test]
fn parse_errors_and_positions() -> Result {
    let error = parse_err("")?;
    assert!(error.msg.contains("Esperado operando"), "{error:?}");
    let error = parse_err("1 +")?;
    assert!(error.msg.contains("Esperado operando"), "{error:?}");
    assert_eq!((error.line, error.col), (1, 4));

    let error = parse_err("1;")?;
    assert!(
        error
            .msg
            .contains("Esperado fim da expressão, encontrado ';'."),
        "{error:?}"
    );
    assert_eq!((error.line, error.col), (1, 2));

    let error = parse_err("X := 1;")?;
    assert!(
        error
            .msg
            .contains("Esperado fim da expressão, encontrado ':='."),
        "{error:?}"
    );
    assert_eq!((error.line, error.col), (1, 3));

    let error = parse_err("1 2")?;
    assert!(
        error
            .msg
            .contains("Esperado fim da expressão, encontrado '2'."),
        "{error:?}"
    );
    assert_eq!((error.line, error.col), (1, 3));

    let error = parse_err("IF TRUE THEN 1 END_IF")?;
    assert!(
        error.msg.contains("Esperado operando, encontrado 'IF'."),
        "{error:?}"
    );

    let error = parse_err("Array[]")?;
    assert!(
        error
            .msg
            .contains("Índice de array deve ser um literal inteiro ou uma referência."),
        "{error:?}"
    );
    assert_eq!((error.line, error.col), (1, 7));

    let error = parse_err("Array[i+1]")?;
    assert!(
        error.msg.contains("Esperado ']', encontrado '+'."),
        "{error:?}"
    );
    let error = parse_err("Array[1.5]")?;
    assert!(
        error
            .msg
            .contains("Índice de array deve ser um literal inteiro ou uma referência."),
        "{error:?}"
    );

    let error = parse_err("1 + 2\n+ * 3")?;
    assert!(
        error.msg.contains("Esperado operando, encontrado '*'."),
        "{error:?}"
    );
    assert_eq!((error.line, error.col), (2, 3));

    let error = parse_err("(* sem fim")?;
    assert!(error.msg.contains("sem fechamento"), "{error:?}");
    let error = parse_err("MW0 + @@")?;
    assert!(error.msg.contains("Caractere inválido '@'"), "{error:?}");

    assert_eq!(
        eval(
            "MW0 + MW1 // soma",
            &[("MW0", Value::Int(1)), ("MW1", Value::Int(2))]
        )?,
        Value::Int(3)
    );
    assert_eq!(
        eval("(* x *) MW0", &[("MW0", Value::Int(4))])?,
        Value::Int(4)
    );
    Ok(())
}

#[test]
fn evaluation_is_read_only_and_does_not_touch_plc_state() -> Result {
    let profile = Profile::builtin("siemens")?;
    let mut tags = Tags::new();
    tags.insert("A".into(), "MW0".into());
    tags.insert("B".into(), "MW1".into());
    tags.insert("Out".into(), "MW2".into());
    let compiled = compile_st("A := 7; B := 5; Out := A + B;", &profile, &tags)?;
    let mut plc = Plc::new(&profile.memory, compiled.program, profile.timing(10))?;
    plc.set_mode(Mode::Run)?;
    plc.scan()?;
    let clock_before = plc.clock;
    let cost_before = plc.last_cost_us;
    let mode_before = plc.mode();
    let parsed = parse_expression("A + B")?;
    let value = parsed.eval(|name| -> std::result::Result<Value, String> {
        let address = match name {
            "A" => "MW0",
            "B" => "MW1",
            _ => return Err(format!("desconhecida: {name}")),
        };
        let address = profile
            .address(address)
            .map_err(|error| error.to_string())?;
        plc.memory.read(address).map_err(|error| error.to_string())
    })?;
    assert_eq!(value, Value::Int(12));
    assert_eq!(plc.clock, clock_before);
    assert_eq!(plc.last_cost_us, cost_before);
    assert_eq!(plc.mode(), mode_before);
    assert!(plc.fault().is_none());
    Ok(())
}

#[test]
fn matches_compiled_st_semantics_for_shared_operators() -> Result {
    let profile = Profile::builtin("siemens")?;
    let mut tags = Tags::new();
    for (name, address) in [("A", "MW0"), ("B", "MW1"), ("Out", "MW2"), ("D", "MD4")] {
        tags.insert(name.into(), address.into());
    }
    let source = "
        A := -7;
        B := 2;
        D := DINT#100000;
        Out := A / B + (A MOD B) * 10;
    ";
    let compiled = compile_st(source, &profile, &tags)?;
    let mut plc = Plc::new(&profile.memory, compiled.program, profile.timing(10))?;
    plc.set_mode(Mode::Run)?;
    plc.scan()?;
    let read = |address: &str| -> std::result::Result<Value, String> {
        let address = profile
            .address(address)
            .map_err(|error| error.to_string())?;
        plc.memory.read(address).map_err(|error| error.to_string())
    };
    let a = read("MW0")?;
    let b = read("MW1")?;
    let out = read("MW2")?;
    let parsed = parse_expression("A / B + (A MOD B) * 10")?;
    let value = parsed.eval(|name| match name {
        "A" => Ok::<_, String>(a),
        "B" => Ok(b),
        _ => Err(format!("desconhecida: {name}")),
    })?;
    assert_eq!(value, out);
    Ok(())
}
