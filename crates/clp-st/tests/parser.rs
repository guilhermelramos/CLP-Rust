//! Parser, lexer and type diagnostics tests for `clp-st`.

use clp_core::{Address, Area, Mode, Outcome, Plc, ProcessImage, Value};
use clp_ladder::Tags;
use clp_profiles::Profile;
use clp_st::{Compiled, Diagnostic, TokenKind, compile, tokenize};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn tags(pairs: &[(&str, &str)]) -> Tags {
    pairs
        .iter()
        .map(|(name, address)| ((*name).to_string(), (*address).to_string()))
        .collect()
}

fn compile_in(profile: &str, src: &str, tag_pairs: &[(&str, &str)]) -> Result<Compiled> {
    let profile = Profile::builtin(profile)?;
    let compiled = clp_st::compile(src, &profile, &tags(tag_pairs)).map_err(|errors| {
        errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(" | ")
    })?;
    Ok(compiled)
}

fn errors(profile: &str, src: &str, tag_pairs: &[(&str, &str)]) -> Result<Vec<Diagnostic>> {
    let profile = Profile::builtin(profile)?;
    match compile(src, &profile, &tags(tag_pairs)) {
        Ok(_) => Err("compilou, mas devia falhar".into()),
        Err(errors) => Ok(errors),
    }
}

fn run(profile: &str, src: &str, tag_pairs: &[(&str, &str)]) -> Result<(Profile, Plc)> {
    let profile = Profile::builtin(profile)?;
    let compiled = clp_st::compile(src, &profile, &tags(tag_pairs)).map_err(|errors| {
        errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(" | ")
    })?;
    let mut plc = Plc::new(&profile.memory, compiled.program, profile.timing(10))?;
    plc.set_mode(Mode::Run)?;
    Ok((profile, plc))
}

fn read(profile: &Profile, plc: &Plc, token: &str) -> Result<Value> {
    Ok(plc.memory.read(profile.address(token)?)?)
}

fn write(profile: &Profile, plc: &mut Plc, token: &str, value: Value) -> Result<()> {
    Ok(plc.memory.write(profile.address(token)?, value)?)
}

#[test]
fn declarations_bind_by_tag_at_and_auto_allocation() -> Result {
    let compiled = compile_in(
        "siemens",
        "
        VAR_INPUT Start AT I0.0 : BOOL; Stop : BOOL; END_VAR
        VAR_OUTPUT Motor : BOOL; Level : INT; END_VAR
        VAR Timer : TON; END_VAR
        ",
        &[("Stop", "I0.1")],
    )?;
    assert_eq!(compiled.bindings["Start"], Address::new(Area::Input, 0));
    assert_eq!(compiled.bindings["Stop"], Address::new(Area::Input, 1));
    assert_eq!(compiled.bindings["Motor"], Address::new(Area::Output, 0));
    assert_eq!(compiled.bindings["Level"], Address::new(Area::Word, 0));
    assert_eq!(compiled.bindings["Timer"], Address::new(Area::TimerQ, 0));
    Ok(())
}

#[test]
fn signed_int_limits_and_retyped_literals() -> Result {
    let (profile, mut plc) = run(
        "siemens",
        "
        VAR W0 : INT; W1 : INT; D0 : DINT; R0 : REAL; END_VAR
        W0 := -32768;
        W1 := 32767;
        D0 := 2147483647;
        R0 := 1;
        ",
        &[],
    )?;
    plc.scan()?;
    assert_eq!(read(&profile, &plc, "MW0")?, Value::Int(-32768));
    assert_eq!(read(&profile, &plc, "MW1")?, Value::Int(32767));
    assert_eq!(read(&profile, &plc, "MD0")?, Value::DInt(2147483647));
    assert_eq!(read(&profile, &plc, "MR0")?, Value::Real(1.0));
    // Out of INT range in an INT destination is a compile-time error.
    let e = errors("siemens", "VAR X : INT; END_VAR X := 40000;", &[])?;
    assert!(e[0].msg.contains("não cabe em INT"), "{e:?}");
    let e = errors("siemens", "VAR X : INT; END_VAR X := 99999999999;", &[])?;
    assert!(e[0].msg.contains("fora da faixa"), "{e:?}");
    Ok(())
}

#[test]
fn precedence_arithmetic_and_comparison() -> Result {
    let (profile, mut plc) = run(
        "siemens",
        "
        VAR A : INT; B : INT; C : INT; F : BOOL; G : BOOL; D : DINT; R : REAL; END_VAR
        A := 2 + 3 * 4;
        B := (2 + 3) * 4;
        C := 17 MOD 5;
        F := A = 14 AND B <> 17 OR FALSE;
        G := NOT (A > B) AND (B >= 20);
        D := DINT#100000 * 2;
        R := 1.5 + 2.0 * 3.0;
        ",
        &[],
    )?;
    assert_eq!(plc.scan()?, Outcome::Complete);
    assert_eq!(read(&profile, &plc, "MW0")?, Value::Int(14));
    assert_eq!(read(&profile, &plc, "MW1")?, Value::Int(20));
    assert_eq!(read(&profile, &plc, "MW2")?, Value::Int(2));
    assert_eq!(read(&profile, &plc, "M0.0")?, Value::Bool(true));
    assert_eq!(read(&profile, &plc, "M0.1")?, Value::Bool(true));
    assert_eq!(read(&profile, &plc, "MD0")?, Value::DInt(200000));
    assert_eq!(read(&profile, &plc, "MR0")?, Value::Real(7.5));
    Ok(())
}

#[test]
fn if_elsif_else_only_executes_the_taken_branch() -> Result {
    let (profile, mut plc) = run(
        "siemens",
        "
        VAR X : INT; R : INT; END_VAR
        IF X = 1 THEN
          R := 10;
        ELSIF X = 2 THEN
          R := 20;
        ELSE
          R := 30;
        END_IF;
        ",
        &[],
    )?;
    for (x, expected) in [(1, 10), (2, 20), (7, 30), (1, 10)] {
        write(&profile, &mut plc, "MW0", Value::Int(x))?;
        plc.scan()?;
        assert_eq!(read(&profile, &plc, "MW1")?, Value::Int(expected), "X={x}");
    }
    Ok(())
}

#[test]
fn case_matches_lists_ranges_and_else() -> Result {
    let (profile, mut plc) = run(
        "siemens",
        "
        VAR X : INT; R : INT; END_VAR
        CASE X OF
          0: R := 100;
          1, 2: R := 200;
          3..5: R := 300;
        ELSE
          R := 400;
        END_CASE;
        ",
        &[],
    )?;
    for (x, expected) in [
        (0, 100),
        (1, 200),
        (2, 200),
        (3, 300),
        (5, 300),
        (6, 400),
        (-1, 400),
    ] {
        write(&profile, &mut plc, "MW0", Value::Int(x))?;
        plc.scan()?;
        assert_eq!(read(&profile, &plc, "MW1")?, Value::Int(expected), "X={x}");
    }
    Ok(())
}

#[test]
fn case_without_else_keeps_the_destination_when_unmatched() -> Result {
    let (profile, mut plc) = run(
        "siemens",
        "
        VAR X : INT; R : INT; END_VAR
        CASE X OF
          1: R := 9;
        END_CASE;
        ",
        &[],
    )?;
    write(&profile, &mut plc, "MW0", Value::Int(1))?;
    plc.scan()?;
    assert_eq!(read(&profile, &plc, "MW1")?, Value::Int(9));
    write(&profile, &mut plc, "MW0", Value::Int(2))?;
    plc.scan()?;
    assert_eq!(read(&profile, &plc, "MW1")?, Value::Int(9));
    Ok(())
}

#[test]
fn slc_timer_bits_compile_and_read_timing() -> Result {
    let (profile, mut plc) = run(
        "slc",
        "
        VAR_INPUT Run AT I:0/0 : BOOL; END_VAR
        VAR_OUTPUT Enabled AT O:0/0 : BOOL;
                      Timing AT O:0/1 : BOOL;
                      Done AT O:0/2 : BOOL; END_VAR
        VAR T AT T4:0 : TON; END_VAR
        T(IN := Run, PT := T#30ms);
        Enabled := T4:0/EN;
        Timing := T4:0/TT;
        Done := T4:0/DN;
        ",
        &[],
    )?;
    plc.memory
        .set_input(Address::new(Area::Input, 0), Value::Bool(true))?;
    for step in 0..4 {
        plc.scan()?;
        let done = step >= 3;
        assert_eq!(
            read(&profile, &plc, "O:0/0")?,
            Value::Bool(true),
            "EN {step}"
        );
        assert_eq!(
            read(&profile, &plc, "O:0/1")?,
            Value::Bool(!done),
            "TT {step}"
        );
        assert_eq!(
            read(&profile, &plc, "O:0/2")?,
            Value::Bool(done),
            "DN {step}"
        );
    }
    plc.memory
        .set_input(Address::new(Area::Input, 0), Value::Bool(false))?;
    plc.scan()?;
    assert_eq!(read(&profile, &plc, "O:0/0")?, Value::Bool(false));
    assert_eq!(read(&profile, &plc, "O:0/1")?, Value::Bool(false));
    assert_eq!(read(&profile, &plc, "O:0/2")?, Value::Bool(false));
    Ok(())
}

#[test]
fn slc_tt_cannot_be_written_or_used_in_at() -> Result {
    let e = errors(
        "slc",
        "VAR_OUTPUT X AT O:0/0 : BOOL; END_VAR T4:0/TT := TRUE;",
        &[],
    )?;
    assert!(e[0].msg.contains("calculado"), "{e:?}");
    let e = errors("slc", "VAR T AT T4:0/TT : TON; END_VAR", &[])?;
    assert!(e[0].msg.contains("calculado"), "{e:?}");
    Ok(())
}

#[test]
fn syntax_errors_report_line_and_character_column() -> Result {
    // Missing semicolon: points at the next token, line 2 column 16 (after CRLF/LF).
    let e = errors("siemens", "VAR X : INT; END_VAR\nX := 1\nY := 2;", &[])?;
    assert_eq!((e[0].line, e[0].col), (3, 1), "{e:?}");
    assert!(e[0].msg.contains("Esperado ';'"), "{e:?}");
    // Missing operand points at the offending semicolon on the same line.
    let e = errors("siemens", "VAR X : INT; END_VAR\nX := ;", &[])?;
    assert_eq!((e[0].line, e[0].col), (2, 6), "{e:?}");
    assert!(e[0].msg.contains("Esperado operando"), "{e:?}");
    // Accent inside a comment still advances columns by characters, not bytes.
    let e = errors("siemens", "// ação\nX := 1;", &[])?;
    assert_eq!((e[0].line, e[0].col), (2, 1), "{e:?}");
    assert!(e[0].msg.contains("não declarada"), "{e:?}");
    Ok(())
}

#[test]
fn parser_errors_are_clear_for_unsupported_loops_and_bad_decls() -> Result {
    for (src, needle) in [
        ("WHILE X DO X := FALSE; END_WHILE;", "WHILE"),
        ("VAR X : WORD; END_VAR", "Tipo desconhecido"),
        ("X := T#si;", "tempo inválido"),
        ("VAR X : BOOL; END_VAR VAR X : INT; END_VAR", "já declarada"),
        ("VAR X : INT; END_VAR X := TRUE;", "Tipo incompatível"),
        ("VAR X AT MW0 : BOOL; END_VAR", "esperado BOOL"),
        ("VAR X AT MW0 : TON; END_VAR", "endereço de timer"),
        ("VAR X : INT; END_VAR T(IN := TRUE);", "não declarado"),
    ] {
        let e = errors("siemens", src, &[])?;
        assert!(!e.is_empty(), "{src}");
        assert!(
            e.iter().any(|d| d.msg.contains(needle)),
            "{src}: {e:?} (esperava {needle})"
        );
        assert!(e[0].line >= 1 && e[0].col >= 1);
    }
    Ok(())
}

#[test]
fn diagnostics_use_character_columns_on_the_same_line() -> Result {
    let e = errors("siemens", "VAR X : INT; END_VAR\nX := 1; X := TRUE;", &[])?;
    assert_eq!((e[0].line, e[0].col), (2, 14), "{e:?}");
    assert!(e[0].msg.contains("BOOL"), "{e:?}");
    Ok(())
}

#[test]
fn tokenizer_exposes_comments_keywords_and_byte_offsets() -> Result {
    let src = "(* início *)\nVAR Motor : BOOL; END_VAR // fim\nMotor := TRUE;";
    let tokens = tokenize(src);
    let kinds: Vec<TokenKind> = tokens.iter().map(|t| t.kind).collect();
    assert_eq!(kinds[0], TokenKind::Comment);
    assert!(kinds.contains(&TokenKind::Keyword));
    assert!(kinds.contains(&TokenKind::Type));
    assert!(kinds.contains(&TokenKind::Boolean));
    assert!(kinds.contains(&TokenKind::Operator));
    let comment = &tokens[0];
    assert_eq!(&src[comment.start..comment.end], "(* início *)");
    assert_eq!((comment.line, comment.col), (1, 1));
    let motor = tokens
        .iter()
        .find(|t| &src[t.start..t.end] == "Motor")
        .ok_or("Motor token")?;
    assert_eq!((motor.line, motor.col), (2, 5));
    let invalid = tokenize("X := 1 § 2;");
    assert!(invalid.iter().any(|t| t.kind == TokenKind::Invalid));
    Ok(())
}

#[test]
fn comments_and_case_insensitive_keywords_parse() -> Result {
    let compiled = compile_in(
        "siemens",
        "(* bloco (* aninhado *) *)\nvar\n  X : int; // linha\nend_var\nif X = 5 then X := X + 1; end_if;",
        &[],
    )?;
    assert!(compiled.bindings.contains_key("X"));
    Ok(())
}

#[test]
fn without_declarations_project_tags_and_direct_addresses_work() -> Result {
    let compiled = compile_in(
        "siemens",
        "Motor := (Start OR Motor) AND NOT Stop; Done := Timer.Q;",
        &[
            ("Start", "I0.0"),
            ("Stop", "I0.1"),
            ("Motor", "Q0.0"),
            ("Timer", "T0"),
            ("Done", "Q0.1"),
        ],
    )?;
    assert_eq!(compiled.bindings.len(), 0);
    let sig = compiled.ir_signature();
    assert!(sig.contains("COIL(Output#0)"), "{sig}");
    assert!(sig.contains("TimerQ#0"), "{sig}");
    Ok(())
}

#[test]
fn accented_identifiers_tokenize_and_compile_like_ladder() -> Result {
    for name in ["Térmico", "Ação", "_Sinal", "Nível2", "Ωmega"] {
        let tokens = tokenize(name);
        assert_eq!(tokens.len(), 1, "{name}");
        assert_eq!(tokens[0].kind, TokenKind::Identifier, "{name}");
        assert_eq!((tokens[0].start, tokens[0].end), (0, name.len()), "{name}");
    }
    let src = "VAR Térmico : BOOL; Ação : BOOL; Nível2 : INT; END_VAR\n\
               Térmico := TRUE;\nAção := Térmico;\nNível2 := 7;";
    let (profile, mut plc) = run("siemens", src, &[])?;
    assert_eq!(plc.scan()?, Outcome::Complete);
    assert_eq!(read(&profile, &plc, "M0.0")?, Value::Bool(true));
    assert_eq!(read(&profile, &plc, "M0.1")?, Value::Bool(true));
    assert_eq!(read(&profile, &plc, "MW0")?, Value::Int(7));
    let e = errors("siemens", "Motor := Térmico;", &[])?;
    assert!(e[0].msg.contains("não declarada"), "{e:?}");
    Ok(())
}

#[test]
fn tags_and_at_mismatch_are_reported_once() -> Result {
    let e = errors("siemens", "VAR X AT Q0.0 : BOOL; END_VAR", &[("X", "Q0.1")])?;
    assert_eq!(e.len(), 1);
    assert!(e[0].msg.contains("diferente do AT"), "{e:?}");
    Ok(())
}
