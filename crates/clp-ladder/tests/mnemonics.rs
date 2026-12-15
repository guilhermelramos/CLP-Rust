//! Profile mnemonics: parse/format round trip and identical internal semantics.
use clp_core::{Mode, Plc};
use clp_ladder::{
    Diagram, Element, Rung, Tags, canonical_op, compile, op_mnemonic, program_metrics,
};
use clp_profiles::Profile;
use std::error::Error;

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

mod properties {
    use super::*;
    use proptest::prelude::*;

    fn block() -> impl Strategy<Value = Element> {
        let ops = [
            "NO", "NC", "P", "N", "COIL", "NOT_COIL", "SET", "RESET", "MOVE", "EQ", "GT", "TON",
            "CTU",
        ];
        (
            prop::sample::select(ops.to_vec()),
            prop::collection::vec("[A-Za-z0-9_#.:%]+", 0..3),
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
            for id in ["iec", "siemens", "slc", "mitsubishi", "clic"] {
                let p = Profile::builtin(id).map_err(|e| TestCaseError::fail(e.to_string()))?;
                let text = d.format_for_profile(&p);
                let parsed = Diagram::parse_for_profile(&text, &p)
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
                prop_assert_eq!(&parsed, &d, "profile {}", id);
            }
        }
    }
}
