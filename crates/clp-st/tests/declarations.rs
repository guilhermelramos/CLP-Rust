//! Complete VAR_* / VAR_IN_OUT declaration syntax in Structured Text:
//! initial values, comma-separated names, comments and their diagnostics.

use clp_core::{Address, Area, Value};
use clp_ladder::UdtDefs;
use clp_ladder::pou::{PouBindings, PouInterface, PouType, PouVar};
use clp_profiles::Profile;
use clp_st::{Compiled, Diagnostic, compile, compile_pou_body_with_host};
use std::collections::BTreeSet;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn compile_ok(src: &str) -> Result<Compiled> {
    let profile = Profile::builtin("siemens")?;
    compile(src, &profile, &clp_ladder::Tags::new()).map_err(|errors| errors[0].to_string().into())
}

fn errors(src: &str) -> Result<Vec<Diagnostic>> {
    let profile = Profile::builtin("siemens")?;
    match compile(src, &profile, &clp_ladder::Tags::new()) {
        Ok(_) => Err("compilou, mas devia falhar".into()),
        Err(errors) => Ok(errors),
    }
}

#[test]
fn all_sections_accept_initial_values_and_expose_them_by_address() -> Result {
    let compiled = compile_ok(
        "\
        VAR_INPUT Start AT I0.0 : BOOL := FALSE; Limit : INT := 12; END_VAR
        VAR_OUTPUT Done AT Q0.0 : BOOL := TRUE; END_VAR
        VAR_IN_OUT Shared AT M0.0 : BOOL := TRUE; END_VAR
        VAR Count : DINT := -5; Delay : TIME := T#250ms; Ratio : REAL := 1.5; END_VAR
        VAR_TEMP Temp : INT := 3; END_VAR
        Done := Start;
        Shared := Limit > Count;
        ",
    )?;
    let at = |token: &str| -> Result<Address> { Ok(Profile::builtin("siemens")?.address(token)?) };
    assert_eq!(compiled.bindings["Start"], at("I0.0")?);
    assert_eq!(compiled.bindings["Limit"], Address::new(Area::Word, 0));
    assert_eq!(compiled.bindings["Done"], at("Q0.0")?);
    assert_eq!(compiled.bindings["Shared"], at("M0.0")?);
    assert_eq!(compiled.bindings["Count"], Address::new(Area::DWord, 0));
    assert_eq!(compiled.bindings["Delay"], Address::new(Area::Time, 0));
    assert_eq!(compiled.bindings["Ratio"], Address::new(Area::Real, 0));
    assert_eq!(compiled.bindings["Temp"], Address::new(Area::Word, 1));

    assert_eq!(compiled.initials[&at("I0.0")?], Value::Bool(false));
    assert_eq!(
        compiled.initials[&Address::new(Area::Word, 0)],
        Value::Int(12)
    );
    assert_eq!(compiled.initials[&at("Q0.0")?], Value::Bool(true));
    assert_eq!(compiled.initials[&at("M0.0")?], Value::Bool(true));
    assert_eq!(
        compiled.initials[&Address::new(Area::DWord, 0)],
        Value::DInt(-5)
    );
    assert_eq!(
        compiled.initials[&Address::new(Area::Time, 0)],
        Value::Time(250)
    );
    assert_eq!(
        compiled.initials[&Address::new(Area::Real, 0)],
        Value::Real(1.5)
    );
    assert_eq!(
        compiled.initials[&Address::new(Area::Word, 1)],
        Value::Int(3)
    );
    Ok(())
}

#[test]
fn comma_separated_names_share_type_and_initial_value() -> Result {
    let compiled = compile_ok(
        "\
        VAR A, B : INT := 7; C, D : BOOL; END_VAR
        A := B + 1;
        C := D;
        ",
    )?;
    assert_eq!(compiled.bindings["A"], Address::new(Area::Word, 0));
    assert_eq!(compiled.bindings["B"], Address::new(Area::Word, 1));
    assert_eq!(compiled.bindings["C"], Address::new(Area::Marker, 0));
    assert_eq!(compiled.bindings["D"], Address::new(Area::Marker, 1));
    assert_eq!(
        compiled.initials[&Address::new(Area::Word, 0)],
        Value::Int(7)
    );
    assert_eq!(
        compiled.initials[&Address::new(Area::Word, 1)],
        Value::Int(7)
    );
    assert!(
        !compiled
            .initials
            .contains_key(&Address::new(Area::Marker, 0))
    );
    Ok(())
}

#[test]
fn comments_and_typed_literals_work_in_declarations() -> Result {
    let compiled = compile_ok(
        "\
        VAR (* bloco *) X : INT := INT#-3; (* fim *) Y : DINT := DINT#42; END_VAR
        VAR Z : REAL := -2.5; Flag : BOOL := BOOL#TRUE; Wait : TIME := T#1s; // linha
        END_VAR
        X := X; Y := Y; Z := Z; Flag := Flag; Wait := Wait;
        ",
    )?;
    assert_eq!(
        compiled.initials[&Address::new(Area::Word, 0)],
        Value::Int(-3)
    );
    assert_eq!(
        compiled.initials[&Address::new(Area::DWord, 0)],
        Value::DInt(42)
    );
    assert_eq!(
        compiled.initials[&Address::new(Area::Real, 0)],
        Value::Real(-2.5)
    );
    assert_eq!(
        compiled.initials[&Address::new(Area::Marker, 0)],
        Value::Bool(true)
    );
    assert_eq!(
        compiled.initials[&Address::new(Area::Time, 0)],
        Value::Time(1000)
    );
    Ok(())
}

#[test]
fn invalid_initial_values_point_at_the_literal_and_accumulate() -> Result {
    let e = errors("VAR X : INT := 40000; END_VAR")?;
    assert_eq!(e.len(), 1, "{e:?}");
    assert_eq!((e[0].line, e[0].col), (1, 16), "{e:?}");
    assert!(
        e[0].msg
            .contains("Valor inicial de 'X' é incompatível com o tipo INT"),
        "{e:?}"
    );

    let e = errors("VAR X : BOOL := 5; END_VAR")?;
    assert_eq!((e[0].line, e[0].col), (1, 17), "{e:?}");
    assert!(
        e[0].msg
            .contains("Valor inicial de 'X' é incompatível com o tipo BOOL"),
        "{e:?}"
    );

    let e = errors("VAR X : INT := TRUE; END_VAR")?;
    assert!(e[0].msg.contains("incompatível com o tipo INT"), "{e:?}");

    let e = errors("VAR X : TON := 5; END_VAR")?;
    assert!(
        e[0].msg
            .contains("Variável 'X' do tipo TON não aceita valor inicial"),
        "{e:?}"
    );

    let e = errors("VAR X : INT := Y; END_VAR")?;
    assert!(e[0].msg.contains("precisa ser uma constante"), "{e:?}");

    let e = errors("VAR A : INT := 40000; B : BOOL := 7; END_VAR")?;
    assert_eq!(e.len(), 2, "{e:?}");
    assert!(e.iter().any(|d| d.msg.contains("'A'")), "{e:?}");
    assert!(e.iter().any(|d| d.msg.contains("'B'")), "{e:?}");

    let e = errors("VAR A, B AT M0.0 : BOOL; END_VAR")?;
    assert!(
        e[0].msg.contains("AT só pode ser usado com um único nome"),
        "{e:?}"
    );
    Ok(())
}

#[test]
fn pou_body_rejects_declarations_and_validates_interface_initials() -> Result {
    let profile = Profile::builtin("siemens")?;
    let mut host =
        clp_ladder::PouCompiler::new(&profile, &clp_ladder::Tags::new(), &UdtDefs::new(), &[])?;
    let errors = compile_pou_body_with_host(
        "VAR X : INT := 5; END_VAR X := 1;",
        &PouInterface::default(),
        &PouBindings::default(),
        &profile,
        &clp_ladder::Tags::new(),
        &UdtDefs::new(),
        &BTreeSet::new(),
        &mut host,
    )
    .err()
    .ok_or("declarations in a POU body must fail")?;
    assert!(errors[0].msg.contains("Declarações VAR_*"), "{errors:?}");

    let bad_initial = PouInterface {
        inputs: vec![PouVar::new("X", PouType::Int).with_initial("abc")],
        ..PouInterface::default()
    };
    let mut host =
        clp_ladder::PouCompiler::new(&profile, &clp_ladder::Tags::new(), &UdtDefs::new(), &[])?;
    let errors = compile_pou_body_with_host(
        "",
        &bad_initial,
        &PouBindings::default(),
        &profile,
        &clp_ladder::Tags::new(),
        &UdtDefs::new(),
        &BTreeSet::new(),
        &mut host,
    )
    .err()
    .ok_or("invalid interface initial must fail")?;
    assert!(
        errors
            .iter()
            .any(|error| error.msg.contains("Valor inicial") && error.msg.contains('X')),
        "{errors:?}"
    );

    let duplicate = PouInterface {
        inputs: vec![PouVar::new("X", PouType::Bool)],
        outputs: vec![PouVar::new("X", PouType::Bool)],
        ..PouInterface::default()
    };
    let mut host =
        clp_ladder::PouCompiler::new(&profile, &clp_ladder::Tags::new(), &UdtDefs::new(), &[])?;
    let errors = compile_pou_body_with_host(
        "",
        &duplicate,
        &PouBindings::default(),
        &profile,
        &clp_ladder::Tags::new(),
        &UdtDefs::new(),
        &BTreeSet::new(),
        &mut host,
    )
    .err()
    .ok_or("duplicate interface name must fail")?;
    assert!(
        errors
            .iter()
            .any(|error| error.msg.contains("Variável duplicada")),
        "{errors:?}"
    );
    Ok(())
}

#[test]
fn iec_ctud_and_latches_validate_pins_and_fields() -> Result {
    let compiled = compile_ok(
        "\
        VAR C : CTUD; Lsr : SR; Lrs : RS; Up, Down, Reset, Set, Ok : BOOL; END_VAR
        C(CU := Up, CD := Down, PV := 3, R := Reset, LD := Set);
        Lsr(S1 := Set, R := Reset);
        Lrs(S := Set, R1 := Reset);
        Ok := C.QU AND NOT C.QD AND Lsr.Q1 AND Lrs.Q1;
        ",
    )?;
    assert_eq!(compiled.bindings["C"], Address::new(Area::CounterQ, 0));
    assert_eq!(compiled.bindings["Lsr"], Address::new(Area::Marker, 0));
    assert_eq!(compiled.bindings["Lrs"], Address::new(Area::Marker, 1));

    let _ = compile_ok(
        "\
        VAR C : CTUD; Lsr : SR; Lrs : RS; Up, Down : BOOL; END_VAR
        C(CU := Up, CD := Down, PV := 1);
        Lsr(S1 := Up, R := Down);
        Lrs(S := Up, R1 := Down);
        ",
    )?;

    let cases = [
        (
            "VAR C : CTUD; END_VAR C(CU := TRUE, PV := 2);",
            "Falta o argumento obrigatório 'CD'",
        ),
        (
            "VAR C : CTUD; END_VAR C(CU := TRUE, CD := FALSE, PV := 2, X := TRUE);",
            "desconhecido",
        ),
        (
            "VAR L : SR; END_VAR L(S := TRUE, R := FALSE);",
            "desconhecido em SR",
        ),
        (
            "VAR L : RS; END_VAR L(S := TRUE, R := FALSE);",
            "desconhecido em RS",
        ),
        ("VAR L : SR; X : BOOL; END_VAR X := L.Q;", "use Q1"),
        ("VAR L : SR := TRUE; END_VAR", "não aceita valor inicial"),
    ];
    for (src, needle) in cases {
        let errors = errors(src)?;
        assert!(
            errors.iter().any(|error| error.msg.contains(needle)),
            "{src}: {errors:?} (esperava {needle})"
        );
    }
    Ok(())
}
