//! Program verification diagnostics: levels, rungs, messages and edge cases.
use clp_ladder::{Diagnostic, Severity, Tags, compile, diagnose};
use clp_profiles::Profile;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn run(profile: &str, source: &str, tags: &[(&str, &str)]) -> Result<Vec<Diagnostic>> {
    let p = Profile::builtin(profile)?;
    let diagram = source.parse()?;
    let tags: Tags = tags
        .iter()
        .map(|(name, address)| ((*name).into(), (*address).into()))
        .collect();
    Ok(diagnose(&diagram, &p, &tags))
}

fn errors(diagnostics: &[Diagnostic]) -> Vec<&Diagnostic> {
    diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect()
}

fn warnings(diagnostics: &[Diagnostic]) -> Vec<&Diagnostic> {
    diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Warning)
        .collect()
}

#[test]
fn valid_program_has_no_diagnostics() -> Result {
    let d = run(
        "siemens",
        "{ NO(Start) | NO(Q0.0) } NC(Stop) COIL(Q0.0)",
        &[("Start", "I0.0"), ("Stop", "I0.1")],
    )?;
    assert!(d.is_empty(), "{d:#?}");
    assert!(run("siemens", "", &[])?.is_empty());
    Ok(())
}

#[test]
fn unused_tags_are_reported_once_at_project_level() -> Result {
    let d = run(
        "siemens",
        "NO(Run) COIL(Q0.0)",
        &[("Run", "I0.0"), ("Spare", "M0.0"), ("Alias", "Q0.0")],
    )?;
    let w = warnings(&d);
    assert_eq!(w.len(), 2, "{d:#?}");
    assert!(w.iter().all(|d| d.rung.is_none()));
    assert!(w.iter().any(|d| d.message.contains("'Spare'")));
    // A tag is used by name; pointing at the same address as a coil is not a use.
    assert!(w.iter().any(|d| d.message.contains("'Alias'")));
    assert!(errors(&d).is_empty());
    Ok(())
}

#[test]
fn field_and_instance_tags_are_used() -> Result {
    let d = run(
        "siemens",
        "NO(I0.0) TON(T0, T#1s)\nNO(Done) COIL(Q0.0)\nEQ(Elapsed, T#1s) COIL(Q0.1)",
        &[("Done", "T0"), ("Elapsed", "T0.ET")],
    )?;
    assert!(d.is_empty(), "{d:#?}");
    Ok(())
}

#[test]
fn reads_without_writes_ignore_inputs_and_system_bits() -> Result {
    let d = run(
        "siemens",
        "{ NO(I0.0) | NO($FIRST) | GT(Level, 5) } COIL(Q0.0)\nNO(T0.Q) COIL(Q0.1)\nNO(Q0.2) COIL(Q0.3)",
        &[("Level", "MW0")],
    )?;
    let w = warnings(&d);
    assert_eq!(w.len(), 3, "{d:#?}");
    let level = w
        .iter()
        .find(|d| d.message.contains("Level (MW0)"))
        .ok_or("missing MW0 warning")?;
    assert_eq!(level.rung, Some(0));
    assert!(level.message.contains("lido mas nunca escrito"));
    assert!(
        w.iter()
            .any(|d| d.message.contains("T0") && d.rung == Some(1))
    );
    assert!(
        w.iter()
            .any(|d| d.message.contains("Q0.2") && d.rung == Some(2))
    );
    assert!(errors(&d).is_empty());
    Ok(())
}

#[test]
fn writes_without_reads_skip_physical_outputs() -> Result {
    let d = run(
        "siemens",
        "NO(I0.0) COIL(M0.0)\nNO(I0.1) COIL(Q0.0)\nNO(I0.2) MOVE(5, MW1)\nNO(I0.3) TON(T0, T#1s)",
        &[],
    )?;
    let w = warnings(&d);
    assert_eq!(w.len(), 2, "{d:#?}");
    for (needle, rung) in [("M0.0", 0), ("MW1", 2)] {
        let found = w
            .iter()
            .find(|d| d.message.contains(needle))
            .ok_or_else(|| format!("missing {needle} warning"))?;
        assert_eq!(found.rung, Some(rung), "{}", found.message);
        assert!(found.message.contains("escrito mas nunca lido"));
    }
    assert!(w.iter().all(|d| !d.message.starts_with("Q0.0")));
    Ok(())
}

#[test]
fn written_and_read_timer_or_word_is_clean() -> Result {
    let d = run(
        "siemens",
        "NO(I0.0) TON(T0, T#1s)\nNO(T0) COIL(Q0.0)\nNO(I0.1) ADD(MW0, 1, MW0)\nGT(MW0, 5) COIL(Q0.1)",
        &[],
    )?;
    assert!(d.is_empty(), "{d:#?}");
    Ok(())
}

#[test]
fn duplicate_coils_are_warnings_with_rung_and_keep_legacy_warnings() -> Result {
    let p = Profile::builtin("siemens")?;
    let source = "COIL(Motor)\nNO(I0.0) COIL(Q0.0)\nNO(I0.1) COIL(Motor)";
    let diagram = source.parse()?;
    let tags: Tags = [("Motor".into(), "Q0.0".into())].into();
    let compiled = compile(&diagram, &p, &tags)?;
    let d = compiled.diagnostics;
    let w = warnings(&d);
    assert_eq!(w.len(), 2, "{d:#?}");
    assert_eq!(w[0].rung, Some(1));
    assert_eq!(w[1].rung, Some(2));
    assert_eq!(
        w.iter().map(|d| d.message.clone()).collect::<Vec<_>>(),
        compiled.warnings
    );
    assert!(d.iter().all(|d| d.severity == Severity::Warning));
    assert!(compile(&diagram, &p, &tags)?.diagnostics == d);
    Ok(())
}

#[test]
fn all_out_of_profile_addresses_are_listed_with_their_rungs() -> Result {
    let d = run("siemens", "NO(Q0.9) COIL(Q0.0)\nNO(I9.9) COIL(Q0.1)", &[])?;
    let e = errors(&d);
    assert_eq!(e.len(), 2, "{d:#?}");
    assert_eq!(e[0].rung, Some(0));
    assert!(e[0].message.contains("Q0.9"));
    assert_eq!(e[1].rung, Some(1));
    assert!(e[1].message.contains("I9.9"));
    // Octal addressing is profile-specific: X8 is outside Mitsubishi FX.
    let fx = run("mitsubishi", "NO(X8) COIL(Y0)", &[])?;
    assert_eq!(errors(&fx).len(), 1);
    assert!(errors(&fx)[0].message.contains("X8"));
    Ok(())
}

#[test]
fn invalid_tag_definition_is_a_single_error() -> Result {
    let d = run("siemens", "NO(Bad) COIL(Q0.0)", &[("Bad", "Q0.9")])?;
    let e = errors(&d);
    assert_eq!(e.len(), 1, "{d:#?}");
    assert_eq!(e[0].rung, None);
    assert!(e[0].message.contains("'Bad'"));
    assert!(warnings(&d).is_empty());
    Ok(())
}

#[test]
fn undeclared_tag_names_the_tag_and_rung_while_addresses_keep_range_errors() -> Result {
    let p = Profile::builtin("siemens")?;
    let diagram = "NO(I0.0) COIL(Q0.0)\nNO(START) COIL(Q0.1)".parse()?;
    let error = compile(&diagram, &p, &Tags::new())
        .err()
        .ok_or("compile accepted undeclared tag")?;
    let message = error.to_string();
    assert!(message.starts_with("Rede 2:"), "{message}");
    assert!(
        message.contains("'START'") && message.contains("não declarada"),
        "{message}"
    );
    assert!(message.contains("Declare a tag"), "{message}");

    let out_of_range = run("siemens", "NO(I99.0) COIL(Q0.0)", &[])?;
    let e = errors(&out_of_range);
    assert_eq!(e.len(), 1, "{out_of_range:#?}");
    assert!(
        e[0].message.contains("I99.0") && e[0].message.contains("fora da faixa"),
        "{out_of_range:#?}"
    );

    // A malformed address is still reported as an address, not as a tag.
    let malformed = run("mitsubishi", "NO(X8) COIL(Y0)", &[])?;
    let e = errors(&malformed);
    assert_eq!(e.len(), 1, "{malformed:#?}");
    assert!(e[0].message.contains("Endereço 'X8'"), "{malformed:#?}");

    // An undeclared qualified name blames the tag base, not the field.
    let qualified = run("siemens", "NO(Motor.Run) COIL(Q0.0)", &[])?;
    let e = errors(&qualified);
    assert_eq!(e.len(), 1, "{qualified:#?}");
    assert!(
        e[0].message.contains("'Motor'") && e[0].message.contains("não declarada"),
        "{qualified:#?}"
    );
    Ok(())
}

#[test]
fn trailing_letter_tag_names_are_undeclared_in_every_profile() -> Result {
    let cases: &[(&str, &[&str], &[&str])] = &[
        (
            "iec",
            &["T1Done", "C5Count", "M1Start", "I0Ok"],
            &["%QX99.0", "%MX0.8", "T9999", "C99.QU"],
        ),
        (
            "siemens",
            &["T1Done", "M1Start", "I0Ok", "C5Count"],
            &["I99.0", "I0.8", "Q0.9", "T64.ET", "MW9999"],
        ),
        (
            "slc",
            &["T1Done", "C5Count", "M1Start", "I0Ok"],
            &["I:0/99", "B3:0/16", "I:1.99", "T4:99.ET", "C5:0.QUX"],
        ),
        (
            "mitsubishi",
            &["X1Start", "M1Start", "T1Done", "C5Count", "D10Done"],
            &["X8", "Y9", "X40", "D128", "T99.Q"],
        ),
        (
            "clic",
            &["I0Ok", "T1Done", "M1Start", "C5Count"],
            &["I0", "Q5", "I99", "T0.ET", "C99"],
        ),
    ];
    for &(id, names, addresses) in cases {
        let p = Profile::builtin(id)?;
        for name in names {
            let diagram: clp_ladder::Diagram = format!("NO({name})").parse()?;
            let issues = diagnose(&diagram, &p, &Tags::new());
            let e = errors(&issues);
            assert_eq!(e.len(), 1, "{id}: {name}: {issues:#?}");
            assert!(
                e[0].message.contains(name) && e[0].message.contains("não declarada"),
                "{id}: {name}: {issues:#?}"
            );
            let error = compile(&diagram, &p, &Tags::new())
                .err()
                .ok_or_else(|| format!("{id}: compile accepted {name}"))?;
            let message = error.to_string();
            assert!(
                message.starts_with("Rede 1:")
                    && message.contains(name)
                    && message.contains("não declarada"),
                "{id}: {name}: {message}"
            );
        }
        for address in addresses {
            let diagram: clp_ladder::Diagram = format!("NO({address})").parse()?;
            let issues = diagnose(&diagram, &p, &Tags::new());
            let e = errors(&issues);
            assert_eq!(e.len(), 1, "{id}: {address}: {issues:#?}");
            assert!(
                e[0].message.contains(address) && e[0].message.contains("Endereço"),
                "{id}: {address}: {issues:#?}"
            );
        }
    }
    Ok(())
}

#[test]
fn jumps_without_labels_are_errors_and_labels_are_scoped() -> Result {
    let d = run("siemens", "NO(I0.0) JMP(Nowhere)\nCOIL(Q0.0)", &[])?;
    let e = errors(&d);
    assert_eq!(e.len(), 1, "{d:#?}");
    assert_eq!(e[0].rung, Some(0));
    assert!(e[0].message.contains("Nowhere"));
    assert!(e[0].message.contains("rótulo"));

    let ok = run(
        "siemens",
        "JMP(Done)\nLABEL(Done)\nNO(I0.0) COIL(Q0.0)",
        &[],
    )?;
    assert!(ok.is_empty(), "{ok:#?}");

    let scoped = run(
        "siemens",
        "JMP(Inner)\nUSE(A, F, I0.0, Q0.0)\nFB(F, Run, Out)\nLABEL(Inner)\nNO(Run) COIL(Out)\nEND()\nCOIL(Q0.1)",
        &[],
    )?;
    let e = errors(&scoped);
    assert!(
        e.iter()
            .any(|d| d.rung == Some(0) && d.message.contains("Salto JMP sem rótulo: Inner")),
        "{scoped:#?}"
    );
    Ok(())
}

#[test]
fn unavailable_instruction_is_reported_per_profile() -> Result {
    let d = run(
        "clic",
        "NO(I1) PID(1.0, AI1, 1.0, 0.0, 0.0, TRUE, 0.0, Q1)",
        &[],
    )?;
    let e = errors(&d);
    assert_eq!(e.len(), 1, "{d:#?}");
    assert_eq!(e[0].rung, Some(0));
    assert!(e[0].message.contains("PID"));
    assert!(e[0].message.contains("perfil"));
    Ok(())
}

#[test]
fn call_to_missing_subroutine_is_reported() -> Result {
    let d = run("siemens", "NO(I0.0) CALL(Nowhere)\nCOIL(Q0.0)", &[])?;
    let e = errors(&d);
    assert_eq!(e.len(), 1, "{d:#?}");
    assert!(e[0].message.contains("Nowhere"));
    let ok = run(
        "siemens",
        "CALL(Work)\nNO(I0.0) COIL(Q0.0)\nSUBROUTINE(Work)\nNO(I0.1) COIL(Q0.1)\nEND()",
        &[],
    )?;
    assert!(errors(&ok).is_empty(), "{ok:#?}");
    Ok(())
}

#[test]
fn double_coil_warning_covers_only_normal_and_negated_coils() -> Result {
    let p = Profile::builtin("siemens")?;
    for source in [
        "NO(I0.0) COIL(Q0.0)\nNO(I0.1) SET(Q0.0)",
        "NO(I0.0) SET(Q0.0)\nNO(I0.1) RESET(Q0.0)",
        "NO(I0.0) SR(Q0.0, I0.1)\nNO(I0.2) COIL(Q0.0)",
    ] {
        let diagram = source.parse()?;
        let compiled = compile(&diagram, &p, &Tags::new())?;
        assert!(
            compiled
                .warnings
                .iter()
                .all(|w| !w.contains("Bobina dupla")),
            "{source}: {:?}",
            compiled.warnings
        );
        let diagnostics = diagnose(&diagram, &p, &Tags::new());
        assert!(
            diagnostics
                .iter()
                .all(|d| !d.message.contains("Bobina dupla")),
            "{source}: {diagnostics:#?}"
        );
    }
    let diagram = "NO(I0.0) COIL(Q0.0)\nNO(I0.1) NOT_COIL(Q0.0)".parse()?;
    let compiled = compile(&diagram, &p, &Tags::new())?;
    assert_eq!(
        compiled
            .warnings
            .iter()
            .filter(|w| w.contains("Bobina dupla"))
            .count(),
        1
    );
    let diagnostics = diagnose(&diagram, &p, &Tags::new());
    assert_eq!(
        diagnostics
            .iter()
            .filter(|d| d.message.contains("Bobina dupla"))
            .count(),
        1
    );
    Ok(())
}

#[test]
fn ret_in_main_is_reported_alongside_other_static_errors() -> Result {
    let d = run(
        "siemens",
        "NO(I0.0) RET()\nJMP(Missing)\nNO(TRUE) COIL(Q0.0)",
        &[],
    )?;
    let e = errors(&d);
    assert_eq!(e.len(), 2, "{d:#?}");
    assert!(
        e.iter().any(|d| d
            .message
            .contains("RET só pode ser usado dentro de FB ou SUBROUTINE")),
        "{d:#?}"
    );
    assert!(
        e.iter()
            .any(|d| d.message.contains("Salto JMP sem rótulo: Missing")),
        "{d:#?}"
    );
    let valid = run(
        "siemens",
        "CALL(run)\nSUBROUTINE(run)\nNO(I0.0) RET()\nNO(TRUE) COIL(Q0.0)\nEND()",
        &[],
    )?;
    assert!(errors(&valid).is_empty(), "{valid:#?}");
    Ok(())
}

#[test]
fn function_block_requires_parameter_and_unused_bodies_are_diagnosed() -> Result {
    let cases = [
        ("FB(F)\nEND()", "FB F precisa de pelo menos um parâmetro"),
        (
            "FB(Outer, A)\nUSE(I, Inner, A)\nEND()\nFB(Inner, X)\nNO(X) COIL(%QX0.0)\nEND()",
            "USE dentro de FB não é permitido",
        ),
        (
            "FB(Bad, In)\nADD(In, 1.0, %QX0.0)\nEND()",
            "ADD: Esperado Real, encontrado Bool",
        ),
        (
            "FB(Bad, Arr)\nADD(Arr[0], 1.0, %QX0.0)\nEND()",
            "ADD: Esperado Real, encontrado Bool",
        ),
        (
            "FB(Dup, A)\nLABEL(X)\nLABEL(X)\nEND()",
            "Rótulo duplicado: X",
        ),
    ];
    for (source, needle) in cases {
        let d = run("iec", source, &[])?;
        let e = errors(&d);
        assert!(
            e.iter().any(|d| d.message.contains(needle)),
            "{source}: {d:#?}"
        );
    }
    Ok(())
}

#[test]
fn invalid_program_still_lists_static_problems_and_duplicate_coils() -> Result {
    let d = run(
        "siemens",
        "NO(Q0.9) COIL(Q0.0)\nJMP(Missing)\nNO(I0.0) COIL(Q0.0)",
        &[],
    )?;
    assert_eq!(errors(&d).len(), 2, "{d:#?}");
    let w = warnings(&d);
    assert_eq!(w.len(), 1, "{d:#?}");
    assert_eq!(w[0].rung, Some(2));
    assert!(w[0].message.contains("Bobina dupla"));
    // Errors come before warnings, ordered by rung.
    let positions: Vec<_> = d.iter().map(|x| x.severity).collect();
    assert_eq!(
        positions,
        [Severity::Error, Severity::Error, Severity::Warning]
    );
    assert_eq!(d[0].rung, Some(0));
    assert_eq!(d[1].rung, Some(1));
    Ok(())
}

#[test]
fn function_block_pins_are_substituted_not_invalid_addresses() -> Result {
    let d = run(
        "siemens",
        "USE(Pump1, Seal, I0.0, Q0.0)\nFB(Seal, Run, Out)\nNO(Run) COIL(Out)\nEND()",
        &[],
    )?;
    assert!(d.is_empty(), "{d:#?}");
    Ok(())
}

#[test]
fn diagnostics_are_deterministic() -> Result {
    let source = "NO(MW1) COIL(Q0.0)\nNO(Q0.9) COIL(Q0.1)\nJMP(Nowhere)";
    let a = run("siemens", source, &[])?;
    let b = run("siemens", source, &[])?;
    assert_eq!(a, b);
    assert!(!a.is_empty());
    Ok(())
}

#[test]
fn timer_and_counter_instances_are_not_flagged_as_write_only() -> Result {
    let d = run(
        "siemens",
        "NO(I0.0) TON(T0, T#1s)\nNO(I0.1) CTU(C0, 5)",
        &[],
    )?;
    assert!(d.is_empty(), "{d:#?}");
    // Reading a timer without ever calling it is still suspicious.
    let read_only = run("siemens", "NO(T0) COIL(Q0.0)", &[])?;
    assert_eq!(warnings(&read_only).len(), 1, "{read_only:#?}");
    assert!(warnings(&read_only)[0].message.contains("T0"));
    Ok(())
}
