//! Profile mnemonics: parse/format round trip and identical internal semantics.
use clp_core::{DataType, Mode, Plc, ProcessImage, Value};
use clp_ladder::{
    Diagram, Element, Rung, Tags, UdtDef, UdtDefs, canonical_op, compile, compile_with_udts,
    op_mnemonic, program_metrics,
};
use clp_profiles::{BUILTINS, Profile, Syntax};
use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn profile(id: &str) -> Result<Profile> {
    Ok(Profile::builtin(id)?)
}

#[test]
fn slc_and_mitsubishi_aliases_map_both_ways() -> Result {
    let slc = profile("slc")?;
    for (canonical, alias) in [
        ("NO", "XIC"),
        ("NC", "XIO"),
        ("COIL", "OTE"),
        ("SET", "OTL"),
        ("RESET", "OTU"),
        ("P", "ONS"),
        ("N", "OSF"),
        ("MOVE", "MOV"),
        ("EQ", "EQU"),
        ("NE", "NEQ"),
        ("GT", "GRT"),
        ("GE", "GEQ"),
        ("LT", "LES"),
        ("LE", "LEQ"),
        ("LABEL", "LBL"),
        ("SUBROUTINE", "SBR"),
        ("CALL", "JSR"),
    ] {
        assert_eq!(canonical_op(&slc, alias), canonical, "{alias}");
        assert_eq!(canonical_op(&slc, &alias.to_ascii_lowercase()), canonical);
        assert_eq!(op_mnemonic(&slc, canonical), alias, "{canonical}");
    }
    let fx = profile("mitsubishi")?;
    for (canonical, alias) in [
        ("NO", "LD"),
        ("NC", "LDI"),
        ("COIL", "OUT"),
        ("RESET", "RST"),
        ("P", "LDP"),
        ("N", "LDF"),
        ("MOVE", "MOV"),
    ] {
        assert_eq!(canonical_op(&fx, alias), canonical, "{alias}");
        assert_eq!(
            canonical_op(&fx, alias.to_ascii_lowercase().as_str()),
            canonical
        );
        assert_eq!(op_mnemonic(&fx, canonical), alias, "{canonical}");
    }
    assert_eq!(canonical_op(&fx, "SET"), "SET");
    assert_eq!(op_mnemonic(&fx, "SET"), "SET");
    Ok(())
}

#[test]
fn iec_siemens_clic_keep_standard_names() -> Result {
    for id in ["iec", "siemens", "clic"] {
        let p = profile(id)?;
        for op in ["NO", "NC", "COIL", "SET", "RESET", "MOVE", "EQ", "GT"] {
            assert_eq!(op_mnemonic(&p, op), op, "{id} {op}");
            assert_eq!(canonical_op(&p, op), op, "{id} {op}");
        }
        // Names of another dialect are not rewritten; compilation rejects them.
        assert_eq!(canonical_op(&p, "XIC"), "XIC");
        assert_eq!(canonical_op(&p, "LD"), "LD");
    }
    Ok(())
}

#[test]
fn canonical_and_legacy_names_stay_accepted_everywhere() -> Result {
    for (id, start, out) in [
        ("iec", "%IX0.0", "%QX0.0"),
        ("siemens", "I0.0", "Q0.0"),
        ("slc", "I:0/0", "O:0/0"),
        ("mitsubishi", "X0", "Y0"),
        ("clic", "I1", "Q1"),
    ] {
        let p = profile(id)?;
        let source = format!("NA({start}) COIL({out}) // legado");
        let diagram = Diagram::parse_for_profile(&source, &p)?;
        assert_eq!(
            diagram,
            format!("NO({start}) COIL({out}) // legado").parse::<Diagram>()?,
            "{id}"
        );
        compile(&diagram, &p, &Tags::new())?;
        // Old canonical text is also valid as profile text.
        let canonical =
            Diagram::parse_for_profile(&format!("NO({start}) COIL({out}) // legado"), &p)?;
        assert_eq!(diagram, canonical, "{id}");
    }
    Ok(())
}

#[test]
fn slc_program_round_trips_and_keeps_same_semantics() -> Result {
    let p = profile("slc")?;
    let dialect = "\
XIC(Start) XIO(Stop) OTE(Motor)
XIC(Start) OTL(Latch)
XIO(Stop) OTU(Latch)
ONS(Start) OTE(Pulse)
OSF(Start) OTE(Fall)
XIC(Start) MOV(5, Word)
EQU(Word, 5) GRT(Word, 0) OTE(Equal)
GEQ(Word, 0) LES(Word, 10) LEQ(Word, 10) NEQ(Word, 4) OTE(Range)
JMP(Done)
LBL(Done)
JSR(Work)
SBR(Work)
XIO(Stop) OTE(Aux)
END()";
    let tags: Tags = [
        ("Start", "I:0/0"),
        ("Stop", "I:0/1"),
        ("Motor", "O:0/0"),
        ("Latch", "O:0/1"),
        ("Pulse", "O:0/2"),
        ("Fall", "O:0/3"),
        ("Word", "N7:0"),
        ("Equal", "O:0/4"),
        ("Range", "O:0/5"),
        ("Aux", "O:0/6"),
    ]
    .into_iter()
    .map(|(n, a)| (n.into(), a.into()))
    .collect();
    let diagram = Diagram::parse_for_profile(dialect, &p)?;
    let expected = "\
NO(Start) NC(Stop) COIL(Motor)
NO(Start) SET(Latch)
NC(Stop) RESET(Latch)
P(Start) COIL(Pulse)
N(Start) COIL(Fall)
NO(Start) MOVE(5, Word)
EQ(Word, 5) GT(Word, 0) COIL(Equal)
GE(Word, 0) LT(Word, 10) LE(Word, 10) NE(Word, 4) COIL(Range)
JMP(Done)
LABEL(Done)
CALL(Work)
SUBROUTINE(Work)
NC(Stop) COIL(Aux)
END()"
        .parse::<Diagram>()?;
    assert_eq!(diagram, expected);
    compile(&diagram, &p, &tags)?;
    let formatted = diagram.format_for_profile(&p);
    for mnemonic in [
        "XIC(", "XIO(", "OTE(", "OTL(", "OTU(", "ONS(", "OSF(", "MOV(", "EQU(", "GRT(", "GEQ(",
        "LES(", "LEQ(", "NEQ(", "LBL(", "SBR(", "JSR(",
    ] {
        assert!(
            formatted.contains(mnemonic),
            "missing {mnemonic} in\n{formatted}"
        );
    }
    assert_eq!(Diagram::parse_for_profile(&formatted, &p)?, diagram);
    assert_eq!(diagram.format_for_profile(&p), formatted);
    Ok(())
}

#[test]
fn mitsubishi_program_round_trips_and_keeps_same_semantics() -> Result {
    let p = profile("mitsubishi")?;
    let dialect = "\
LD(Start) LDI(Stop) OUT(Motor)
LD(Start) SET(Latch)
LD(Stop) RST(Latch)
LDP(Start) OUT(Pulse)
LDF(Start) OUT(Fall)
LD(Start) MOV(7, D0)";
    let tags: Tags = [
        ("Start", "X0"),
        ("Stop", "X1"),
        ("Motor", "Y0"),
        ("Latch", "Y1"),
        ("Pulse", "Y2"),
        ("Fall", "Y3"),
    ]
    .into_iter()
    .map(|(n, a)| (n.into(), a.into()))
    .collect();
    let diagram = Diagram::parse_for_profile(dialect, &p)?;
    let expected = "\
NO(Start) NC(Stop) COIL(Motor)
NO(Start) SET(Latch)
NO(Stop) RESET(Latch)
P(Start) COIL(Pulse)
N(Start) COIL(Fall)
NO(Start) MOVE(7, D0)"
        .parse::<Diagram>()?;
    assert_eq!(diagram, expected);
    compile(&diagram, &p, &tags)?;
    let formatted = diagram.format_for_profile(&p);
    for mnemonic in [
        "LD(", "LDI(", "OUT(", "SET(", "RST(", "LDP(", "LDF(", "MOV(",
    ] {
        assert!(
            formatted.contains(mnemonic),
            "missing {mnemonic} in\n{formatted}"
        );
    }
    assert_eq!(Diagram::parse_for_profile(&formatted, &p)?, diagram);
    Ok(())
}

#[test]
fn one_shot_alias_matches_canonical_edge_semantics() -> Result {
    let p = profile("slc")?;
    let tags: Tags = [
        ("Start".into(), "I:0/0".into()),
        ("Lamp".into(), "O:0/0".into()),
    ]
    .into();
    let run = |source: &str| -> Result<Vec<bool>> {
        let diagram = Diagram::parse_for_profile(source, &p)?;
        let compiled = compile(&diagram, &p, &tags)?;
        let mut plc = Plc::new(&p.memory, compiled.program, p.timing(10))?;
        plc.set_mode(Mode::Run)?;
        let input = p.address("I:0/0")?;
        let lamp = p.address("O:0/0")?;
        let mut out = vec![];
        for value in [true, true, false, true] {
            plc.memory.set_input(input, clp_core::Value::Bool(value))?;
            plc.scan()?;
            out.push(plc.memory.field(lamp)?.as_bool()?);
        }
        Ok(out)
    };
    let ab = run("ONS(Start) OTE(Lamp)")?;
    let canonical = run("P(Start) COIL(Lamp)")?;
    assert_eq!(ab, [true, false, false, true]);
    assert_eq!(ab, canonical);
    Ok(())
}

#[test]
fn dialect_mnemonics_feed_compile_xref_metrics_and_diagnostics_pipeline() -> Result {
    let p = profile("slc")?;
    let tags: Tags = [
        ("Start".into(), "I:0/0".into()),
        ("Stop".into(), "I:0/1".into()),
        ("Motor".into(), "O:0/0".into()),
    ]
    .into();
    let diagram = Diagram::parse_for_profile("XIC(Start) OTE(Motor)\nXIO(Stop) OTE(Motor)", &p)?;
    let compiled = compile(&diagram, &p, &tags)?;
    assert_eq!(compiled.warnings.len(), 1);
    assert!(compiled.warnings[0].contains("Bobina dupla"));
    assert_eq!(compiled.metrics.duplicate_coils, 1);
    assert_eq!(compiled.references.writers(p.address("O:0/0")?), [0, 1]);
    assert_eq!(program_metrics(&diagram, &p, &tags)?, compiled.metrics);
    Ok(())
}

#[test]
fn wrong_dialect_is_rejected_by_the_profile() -> Result {
    let iec = profile("iec")?;
    let diagram = Diagram::parse_for_profile("XIC(%IX0.0) OTE(%QX0.0)", &iec)?;
    assert!(compile(&diagram, &iec, &Tags::new()).is_err());
    let slc = profile("slc")?;
    let diagram = Diagram::parse_for_profile("LD(I:0/0) OUT(O:0/0)", &slc)?;
    assert!(compile(&diagram, &slc, &Tags::new()).is_err());
    let fx = profile("mitsubishi")?;
    let diagram = Diagram::parse_for_profile("XIC(X0) OTE(Y0)", &fx)?;
    assert!(compile(&diagram, &fx, &Tags::new()).is_err());
    Ok(())
}

#[test]
fn formatting_does_not_touch_arguments_comments_or_parallel_branches() -> Result {
    let p = profile("mitsubishi")?;
    let source = "// Nota LD/OUT\n{ LD(Start) | LDI(Stop) } { OUT(A) | OUT(B) } // fim // extra\n";
    let diagram = Diagram::parse_for_profile(source, &p)?;
    let formatted = diagram.format_for_profile(&p);
    assert!(formatted.contains("// Nota LD/OUT"));
    assert!(formatted.contains("{ LD(Start) | LDI(Stop) }"));
    assert!(formatted.contains("{ OUT(A) | OUT(B) }"));
    assert!(formatted.contains("// fim // extra"));
    assert_eq!(Diagram::parse_for_profile(&formatted, &p)?, diagram);
    Ok(())
}

#[test]
fn every_instruction_in_every_profile_round_trips_without_collision() -> Result {
    for &(id, _) in BUILTINS {
        let p = profile(id)?;
        let mut seen = BTreeSet::new();
        for op in &p.instructions {
            let alias = op_mnemonic(&p, op);
            assert!(
                seen.insert(alias.clone()),
                "{id}: mnemonic collision '{alias}' for op '{op}'"
            );
            assert_eq!(canonical_op(&p, &alias), *op, "{id}: {alias} -> {op}");
            assert_eq!(
                canonical_op(&p, &alias.to_ascii_lowercase()),
                *op,
                "{id}: lowercase {alias}"
            );
            assert_eq!(canonical_op(&p, op), *op, "{id}: canonical {op}");
            assert_eq!(
                op_mnemonic(&p, &op.to_ascii_lowercase()),
                alias,
                "{id}: lowercase canonical {op}"
            );
            if matches!(p.syntax, Syntax::Iec | Syntax::Siemens | Syntax::Clic) {
                assert_eq!(alias, *op, "{id}: expected canonical name for {op}");
            }

            let diagram = Diagram {
                rungs: vec![Rung {
                    elements: vec![Element::Block {
                        op: op.clone(),
                        args: vec!["A".into()],
                    }],
                    comment: format!("{id}:{op}"),
                }],
            };
            let formatted = diagram.format_for_profile(&p);
            assert!(
                formatted.starts_with(&format!("{alias}(A)")),
                "{id} {op}: got '{formatted}'"
            );
            let parsed = Diagram::parse_for_profile(&formatted, &p)?;
            assert_eq!(parsed, diagram, "{id} {op}");
            assert_eq!(parsed.format_for_profile(&p), formatted, "{id} {op}");
        }
    }
    Ok(())
}

#[test]
fn slc_and_mitsubishi_dialects_match_canonical_execution_scan_by_scan() -> Result {
    // Allen-Bradley SLC full alias execution equivalence.
    let slc = profile("slc")?;
    let slc_tags: Tags = [
        ("Start", "I:0/0"),
        ("Stop", "I:0/1"),
        ("Motor", "O:0/0"),
        ("Latch", "O:0/1"),
        ("Rise", "O:0/2"),
        ("Fall", "O:0/3"),
        ("Cmp", "O:0/4"),
        ("SubOut", "O:0/5"),
        ("Word", "N7:0"),
    ]
    .into_iter()
    .map(|(k, v)| (k.into(), v.into()))
    .collect();
    let slc_dialect = "\
XIC(Start) XIO(Stop) OTE(Motor)
XIC(Start) OTL(Latch)
XIC(Stop) OTU(Latch)
ONS(Start) OTE(Rise)
OSF(Start) OTE(Fall)
XIC(Start) MOV(5, Word)
XIC(Stop) MOV(0, Word)
EQU(Word, 5) NEQ(Word, 0) GRT(Word, 4) GEQ(Word, 5) LES(Word, 6) LEQ(Word, 5) OTE(Cmp)
JSR(Work)
JMP(Done)
LBL(Done)
SBR(Work)
XIC(Latch) OTE(SubOut)
END()";
    let slc_canonical = Diagram::parse_for_profile(slc_dialect, &slc)?.to_string();
    let run_slc = |src: &str| -> Result<Vec<Vec<Value>>> {
        let diagram = Diagram::parse_for_profile(src, &slc)?;
        let compiled = compile(&diagram, &slc, &slc_tags)?;
        let mut plc = Plc::new(&slc.memory, compiled.program, slc.timing(10))?;
        plc.set_mode(Mode::Run)?;
        let start = slc.address("I:0/0")?;
        let stop = slc.address("I:0/1")?;
        let watch = ["O:0/0", "O:0/1", "O:0/2", "O:0/3", "O:0/4", "O:0/5", "N7:0"]
            .into_iter()
            .map(|a| slc.address(a))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut history = vec![];
        for (s, st) in [(true, false), (true, false), (false, false), (false, true)] {
            plc.memory.set_input(start, Value::Bool(s))?;
            plc.memory.set_input(stop, Value::Bool(st))?;
            plc.scan()?;
            let snap = watch
                .iter()
                .map(|&a| plc.memory.read(a))
                .collect::<std::result::Result<Vec<_>, _>>()?;
            history.push(snap);
        }
        Ok(history)
    };
    let slc_a = run_slc(slc_dialect)?;
    let slc_b = run_slc(&slc_canonical)?;
    assert_eq!(slc_a, slc_b);
    // Scan 1: Start=true -> Motor, Latch, Rise, Cmp, SubOut all true; Word=5.
    assert_eq!(
        slc_a[0],
        vec![
            Value::Bool(true),
            Value::Bool(true),
            Value::Bool(true),
            Value::Bool(false),
            Value::Bool(true),
            Value::Bool(true),
            Value::Int(5),
        ]
    );
    // Scan 3: Start falls -> Fall=true, Latch stays true.
    assert_eq!(slc_a[2][1], Value::Bool(true));
    assert_eq!(slc_a[2][3], Value::Bool(true));
    // Scan 4: Stop=true -> Latch reset, Word=0, Cmp=false.
    assert_eq!(slc_a[3][1], Value::Bool(false));
    assert_eq!(slc_a[3][4], Value::Bool(false));
    assert_eq!(slc_a[3][6], Value::Int(0));

    // Mitsubishi FX full alias execution equivalence.
    let fx = profile("mitsubishi")?;
    let fx_tags: Tags = [
        ("Start", "X0"),
        ("Stop", "X1"),
        ("Motor", "Y0"),
        ("Latch", "Y1"),
        ("Rise", "Y2"),
        ("Fall", "Y3"),
        ("Word", "D0"),
    ]
    .into_iter()
    .map(|(k, v)| (k.into(), v.into()))
    .collect();
    let fx_dialect = "\
LD(Start) LDI(Stop) OUT(Motor)
LD(Start) SET(Latch)
LD(Stop) RST(Latch)
LDP(Start) OUT(Rise)
LDF(Start) OUT(Fall)
LD(Start) MOV(9, Word)
LD(Stop) MOV(0, Word)";
    let fx_canonical = Diagram::parse_for_profile(fx_dialect, &fx)?.to_string();
    let run_fx = |src: &str| -> Result<Vec<Vec<Value>>> {
        let diagram = Diagram::parse_for_profile(src, &fx)?;
        let compiled = compile(&diagram, &fx, &fx_tags)?;
        let mut plc = Plc::new(&fx.memory, compiled.program, fx.timing(10))?;
        plc.set_mode(Mode::Run)?;
        let start = fx.address("X0")?;
        let stop = fx.address("X1")?;
        let watch = ["Y0", "Y1", "Y2", "Y3", "D0"]
            .into_iter()
            .map(|a| fx.address(a))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut history = vec![];
        for (s, st) in [(true, false), (true, false), (false, false), (false, true)] {
            plc.memory.set_input(start, Value::Bool(s))?;
            plc.memory.set_input(stop, Value::Bool(st))?;
            plc.scan()?;
            let snap = watch
                .iter()
                .map(|&a| plc.memory.read(a))
                .collect::<std::result::Result<Vec<_>, _>>()?;
            history.push(snap);
        }
        Ok(history)
    };
    let fx_a = run_fx(fx_dialect)?;
    let fx_b = run_fx(&fx_canonical)?;
    assert_eq!(fx_a, fx_b);
    assert_eq!(
        fx_a[0],
        vec![
            Value::Bool(true),
            Value::Bool(true),
            Value::Bool(true),
            Value::Bool(false),
            Value::Int(9),
        ]
    );
    assert_eq!(fx_a[2][3], Value::Bool(true));
    assert_eq!(fx_a[3][1], Value::Bool(false));
    assert_eq!(fx_a[3][4], Value::Int(0));
    Ok(())
}

#[test]
fn mnemonics_round_trip_with_arrays_udts_and_mnemonic_named_tags() -> Result {
    let udts: UdtDefs = BTreeMap::from([(
        "Motor".into(),
        UdtDef {
            fields: BTreeMap::from([
                ("Run".into(), DataType::Bool),
                ("Speed".into(), DataType::Int),
            ]),
        },
    )]);

    for (id, dialect, out_addr, idx_addr) in [
        (
            "slc",
            "XIC(Motor1.Run) MOV(Data[Idx], Data[0]) OTE(OTE)\nEQU(Data[0], Motor1.Speed) OTE(XIC)",
            "O:0/0",
            "N7:20",
        ),
        (
            "mitsubishi",
            "LD(Motor1.Run) MOV(Data[Idx], Data[0]) OUT(OUT)\nEQ(Data[0], Motor1.Speed) OUT(LD)",
            "Y0",
            "D20",
        ),
    ] {
        let p = profile(id)?;
        let tags: Tags = BTreeMap::from([
            ("Motor1".into(), "Motor".into()),
            ("Data".into(), "ARRAY[0..3] OF INT".into()),
            ("Idx".into(), idx_addr.into()),
            (op_mnemonic(&p, "COIL"), out_addr.into()),
            (
                op_mnemonic(&p, "NO"),
                p.format(clp_core::Address::new(clp_core::Area::Output, 1)),
            ),
        ]);
        let parsed = Diagram::parse_for_profile(dialect, &p)?;
        let formatted = parsed.format_for_profile(&p);
        assert_eq!(formatted.trim(), dialect, "{id}");
        assert_eq!(Diagram::parse_for_profile(&formatted, &p)?, parsed, "{id}");
        let compiled = compile_with_udts(&parsed, &p, &tags, &udts)?;
        assert!(compiled.arrays.contains_key("Data"), "{id}");
        assert!(compiled.udts.contains_key("Motor1"), "{id}");
    }
    Ok(())
}

mod properties {
    use super::*;
    use proptest::prelude::*;

    fn operand() -> impl Strategy<Value = String> {
        prop_oneof![
            "[A-Za-z0-9_#.:%]+",
            ("[A-Za-z][A-Za-z0-9_]{0,6}", "[A-Za-z][A-Za-z0-9_]{0,6}")
                .prop_map(|(tag, field)| format!("{tag}.{field}")),
            (
                "[A-Za-z][A-Za-z0-9_]{0,6}",
                prop::sample::select(vec!["0", "3", "Idx", "Motor1.Index"]),
            )
                .prop_map(|(arr, idx)| format!("{arr}[{idx}]")),
        ]
    }

    fn block() -> impl Strategy<Value = Element> {
        let ops = [
            "NO",
            "NC",
            "P",
            "N",
            "COIL",
            "NOT_COIL",
            "SET",
            "RESET",
            "MOVE",
            "EQ",
            "NE",
            "GT",
            "GE",
            "LT",
            "LE",
            "LABEL",
            "SUBROUTINE",
            "CALL",
            "JMP",
            "RET",
            "END",
            "FB",
            "USE",
            "TON",
            "CTU",
            "ADD",
            "PID",
            "CONV",
            "ROUND",
            "TRUNC",
            "LIMIT",
            "MIN",
            "MAX",
            "SEL",
            "SQRT",
            "EXPT",
            "TEST_BIT",
            "SET_BIT",
            "RESET_BIT",
            "OUT_BIT",
        ];
        (
            prop::sample::select(ops.to_vec()),
            prop::collection::vec(operand(), 0..3),
        )
            .prop_map(|(op, args)| Element::Block {
                op: op.into(),
                args,
            })
    }

    fn diagram() -> impl Strategy<Value = Diagram> {
        prop::collection::vec(
            (
                prop::collection::vec(
                    prop::option::of(prop_oneof![
                        block(),
                        prop::collection::vec(prop::collection::vec(block(), 1..3), 2..4)
                            .prop_map(Element::Parallel),
                    ]),
                    0..4,
                )
                .prop_map(|items| items.into_iter().flatten().collect::<Vec<_>>()),
                prop::sample::select(vec!["", "comentário", "contato // ação"]),
            )
                .prop_map(|(elements, comment)| Rung {
                    elements,
                    comment: comment.to_string(),
                }),
            0..5,
        )
        .prop_map(|rungs| Diagram { rungs })
    }

    proptest! {
        #[test]
        fn round_trip_under_every_profile(d in diagram()) {
            for &(id, _) in BUILTINS {
                let p = Profile::builtin(id).map_err(|e| TestCaseError::fail(e.to_string()))?;
                let text = d.format_for_profile(&p);
                if matches!(p.syntax, Syntax::Iec | Syntax::Siemens | Syntax::Clic) {
                    prop_assert_eq!(&text, &d.to_string(), "canonical profile {}", id);
                }
                let parsed = Diagram::parse_for_profile(&text, &p)
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
                prop_assert_eq!(&parsed, &d, "profile {}", id);
                prop_assert_eq!(parsed.format_for_profile(&p), text, "idempotent {}", id);
            }
        }
    }
}
