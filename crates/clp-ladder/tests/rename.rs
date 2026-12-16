//! Tag renaming: operands, scopes, validation and built-in profiles.
use clp_core::{Address, Area, DataType};
use clp_ladder::{Diagram, Tags, UdtDef, UdtDefs, compile, compile_with_udts, rename_tag};
use clp_profiles::{BUILTINS, Profile};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn tags(pairs: &[(&str, &str)]) -> Tags {
    pairs
        .iter()
        .map(|(name, value)| ((*name).into(), (*value).into()))
        .collect()
}

fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && chars.all(|c| c.is_alphanumeric() || c == '_')
}

#[test]
fn renames_operands_in_every_context_and_preserves_comments_and_substrings() -> Result {
    let profile = Profile::builtin("siemens")?;
    let mut tags = tags(&[
        ("START", "I0.0"),
        ("START2", "I0.1"),
        ("RUN", "Q0.0"),
        ("COUNT", "MW0"),
        ("History", "ARRAY[0..2] OF INT AT MW10"),
        ("Idx", "MW2"),
        ("Motor", "Motor"),
        ("Panel1", "Panel"),
    ]);
    let source = "NO(START) COIL(RUN) // START liga; START2 não muda\n\
{ NO(START2) | NO(Panel1.START) } MOVE(COUNT, History[Idx])\n\
NO(Motor.Run) MOVE(History[0], Motor.Speed)\n\
MOVE(History[Idx], COUNT)\n\
USE(U1, Seal, START)\n\
FB(Seal, In)\n\
NO(In) MOVE(START, COUNT)\n\
END()\n\
LABEL(START)\n\
JMP(START)\n\
SUBROUTINE(START)\n\
CALL(START)\n\
END()";
    let mut diagram: Diagram = source.parse()?;
    let original_comments: Vec<_> = diagram.rungs.iter().map(|r| r.comment.clone()).collect();
    let before = tags.clone();
    rename_tag(&mut diagram, &mut tags, &profile, "START", "PARTIDA")?;
    let text = diagram.to_string();
    let expected = "NO(PARTIDA) COIL(RUN) // START liga; START2 não muda\n\
{ NO(START2) | NO(Panel1.START) } MOVE(COUNT, History[Idx])\n\
NO(Motor.Run) MOVE(History[0], Motor.Speed)\n\
MOVE(History[Idx], COUNT)\n\
USE(U1, Seal, PARTIDA)\n\
FB(Seal, In)\n\
NO(In) MOVE(PARTIDA, COUNT)\n\
END()\n\
LABEL(START)\n\
JMP(START)\n\
SUBROUTINE(START)\n\
CALL(START)\n\
END()\n";
    assert_eq!(text, expected);
    assert_eq!(
        diagram
            .rungs
            .iter()
            .map(|r| r.comment.clone())
            .collect::<Vec<_>>(),
        original_comments
    );
    assert_eq!(tags.get("PARTIDA").map(String::as_str), Some("I0.0"));
    assert!(!tags.contains_key("START"));
    assert_eq!(tags.get("START2").map(String::as_str), Some("I0.1"));
    assert_eq!(before.len(), tags.len());

    // Array base and variable index are rewritten without touching literals
    // or the rest of the member path. UDT bases update while fields stay.
    rename_tag(&mut diagram, &mut tags, &profile, "History", "Log")?;
    rename_tag(&mut diagram, &mut tags, &profile, "Idx", "Pos")?;
    rename_tag(&mut diagram, &mut tags, &profile, "Panel1", "Cabinet")?;
    rename_tag(&mut diagram, &mut tags, &profile, "Motor", "Drive")?;
    let text = diagram.to_string();
    assert!(text.contains("MOVE(COUNT, Log[Pos])"));
    assert!(text.contains("NO(Cabinet.START)"));
    assert!(text.contains("NO(Drive.Run) MOVE(Log[0], Drive.Speed)"));
    assert!(text.contains("MOVE(Log[Pos], COUNT)"));
    assert!(!text.contains("Panel1"));
    assert!(!text.contains("History["));
    assert_eq!(
        tags.get("Log").map(String::as_str),
        Some("ARRAY[0..2] OF INT AT MW10")
    );
    assert_eq!(tags.get("Drive").map(String::as_str), Some("Motor"));
    Ok(())
}

#[test]
fn rename_updates_compilable_udt_members_and_array_indices() -> Result {
    let profile = Profile::builtin("siemens")?;
    let udts: UdtDefs = [(
        "Motor".to_string(),
        UdtDef {
            fields: [
                ("Run".to_string(), DataType::Bool),
                ("Speed".to_string(), DataType::Int),
            ]
            .into(),
        },
    )]
    .into();
    let mut tags = tags(&[
        ("History", "ARRAY[0..2] OF INT AT MW10"),
        ("Idx", "MW0"),
        ("Motor", "Motor"),
        ("Out", "Q0.0"),
    ]);
    let mut diagram: Diagram =
        "MOVE(2, Idx)\nMOVE(7, History[Idx])\nNO(Motor.Run) COIL(Out)".parse()?;
    compile_with_udts(&diagram, &profile, &tags, &udts)?;
    rename_tag(&mut diagram, &mut tags, &profile, "History", "Log")?;
    rename_tag(&mut diagram, &mut tags, &profile, "Idx", "Pos")?;
    rename_tag(&mut diagram, &mut tags, &profile, "Motor", "Pump")?;
    assert_eq!(
        diagram.to_string(),
        "MOVE(2, Pos)\nMOVE(7, Log[Pos])\nNO(Pump.Run) COIL(Out)\n"
    );
    assert_eq!(tags.get("Pump").map(String::as_str), Some("Motor"));
    assert_eq!(
        tags.get("Log").map(String::as_str),
        Some("ARRAY[0..2] OF INT AT MW10")
    );
    compile_with_udts(&diagram, &profile, &tags, &udts)?;
    Ok(())
}

#[test]
fn rename_respects_fb_pin_scope_and_rejects_pin_collisions() -> Result {
    let profile = Profile::builtin("siemens")?;
    let mut tags = tags(&[("START", "I0.0"), ("RUN", "Q0.0"), ("COUNT", "MW0")]);
    let source = "FB(Seal, In, Out)\n\
NO(In) COIL(Out)\n\
END()\n\
FB(Shadow, START, Out)\n\
NO(START) COIL(RUN)\n\
END()\n\
USE(U1, Seal, START, RUN)\n\
USE(U2, Shadow, START, RUN)";
    let mut diagram: Diagram = source.parse()?;
    compile(&diagram, &profile, &tags)?;
    rename_tag(&mut diagram, &mut tags, &profile, "START", "PARTIDA")?;
    assert_eq!(
        diagram.to_string(),
        "FB(Seal, In, Out)\n\
NO(In) COIL(Out)\n\
END()\n\
FB(Shadow, START, Out)\n\
NO(START) COIL(RUN)\n\
END()\n\
USE(U1, Seal, PARTIDA, RUN)\n\
USE(U2, Shadow, PARTIDA, RUN)\n"
    );
    rename_tag(&mut diagram, &mut tags, &profile, "RUN", "OUTPUT")?;
    assert_eq!(
        diagram.to_string(),
        "FB(Seal, In, Out)\n\
NO(In) COIL(Out)\n\
END()\n\
FB(Shadow, START, Out)\n\
NO(START) COIL(OUTPUT)\n\
END()\n\
USE(U1, Seal, PARTIDA, OUTPUT)\n\
USE(U2, Shadow, PARTIDA, OUTPUT)\n"
    );
    compile(&diagram, &profile, &tags)?;

    let before = (diagram.clone(), tags.clone());
    let error = rename_tag(&mut diagram, &mut tags, &profile, "COUNT", "In")
        .err()
        .ok_or("FB pin collision must be rejected")?;
    assert!(error.to_string().contains("pino"), "{error}");
    assert!(error.to_string().contains("Seal"), "{error}");
    assert_eq!(diagram, before.0);
    assert_eq!(tags, before.1);

    let error = rename_tag(&mut diagram, &mut tags, &profile, "PARTIDA", "START")
        .err()
        .ok_or("renaming back to a pin name must be rejected")?;
    assert!(error.to_string().contains("pino"), "{error}");
    assert!(error.to_string().contains("Shadow"), "{error}");
    assert_eq!(diagram, before.0);
    assert_eq!(tags, before.1);
    Ok(())
}

#[test]
fn rename_is_atomic_and_rejects_invalid_existing_reserved_and_missing_names() -> Result {
    let profile = Profile::builtin("siemens")?;
    let mut tags = tags(&[("START", "I0.0"), ("STOP", "I0.1")]);
    let mut diagram: Diagram = "NO(START) COIL(STOP)".parse()?;
    let before = (diagram.clone(), tags.clone());
    for (old, new, needle) in [
        ("START", "", "inválido"),
        ("START", "1START", "inválido"),
        ("START", "START-X", "inválido"),
        ("START", "START X", "inválido"),
        ("START", "START.X", "inválido"),
        ("START", "TRUE", "reservad"),
        ("START", "false", "reservad"),
        ("START", "MW0", "reservad"),
        ("START", "STOP", "Já existe"),
        ("START", "START", "Já existe"),
        ("MISSING", "NOVO", "não existe"),
    ] {
        let error = rename_tag(&mut diagram, &mut tags, &profile, old, new)
            .err()
            .ok_or("invalid rename must fail")?;
        assert!(error.to_string().contains(needle), "{old}->{new}: {error}");
        assert_eq!(diagram, before.0, "{old}->{new}");
        assert_eq!(tags, before.1, "{old}->{new}");
    }
    Ok(())
}

#[test]
fn rename_keeps_profile_addresses_and_literals_untouched() -> Result {
    let profile = Profile::builtin("siemens")?;
    let mut tags = tags(&[("M0", "I0.0")]);
    let mut diagram: Diagram = "NO(M0) NO(M0.0) TON(T0, T#10ms)\nMOVE(INT#5, MW1)".parse()?;
    rename_tag(&mut diagram, &mut tags, &profile, "M0", "BOT")?;
    assert_eq!(
        diagram.to_string(),
        "NO(BOT) NO(M0.0) TON(T0, T#10ms)\nMOVE(INT#5, MW1)\n"
    );
    compile(&diagram, &profile, &tags)?;
    Ok(())
}

#[test]
fn rename_works_and_validates_reserved_names_in_all_five_profiles() -> Result {
    for (id, _) in BUILTINS {
        let profile = Profile::builtin(id)?;
        let input = profile.format(Address::new(Area::Input, 0));
        let output = profile.format(Address::new(Area::Output, 0));
        let mut tags: Tags = [
            ("START".to_string(), input.clone()),
            ("RUN".to_string(), output.clone()),
        ]
        .into();
        let mut diagram: Diagram = "NO(START) COIL(RUN) // START fica".parse()?;
        compile(&diagram, &profile, &tags)?;
        rename_tag(&mut diagram, &mut tags, &profile, "START", "PARTIDA")?;
        assert_eq!(tags.get("PARTIDA"), Some(&input), "{id}");
        assert!(!tags.contains_key("START"), "{id}");
        assert_eq!(
            diagram.to_string(),
            "NO(PARTIDA) COIL(RUN) // START fica\n",
            "{id}"
        );
        let compiled = compile(&diagram, &profile, &tags)?;
        assert_eq!(compiled.program.networks.len(), 1, "{id}");

        let before = (diagram.clone(), tags.clone());
        let error = rename_tag(&mut diagram, &mut tags, &profile, "PARTIDA", "TRUE")
            .err()
            .ok_or("reserved literal must fail")?;
        assert!(error.to_string().contains("reservad"), "{id}: {error}");
        assert_eq!(diagram, before.0, "{id}");
        assert_eq!(tags, before.1, "{id}");

        if let Some(reserved) = profile
            .memory
            .addresses()
            .map(|address| profile.format(address))
            .find(|name| is_identifier(name))
        {
            let error = rename_tag(&mut diagram, &mut tags, &profile, "PARTIDA", &reserved)
                .err()
                .ok_or("profile address must be reserved")?;
            assert!(
                error.to_string().contains("reservad"),
                "{id} {reserved}: {error}"
            );
            assert_eq!(diagram, before.0, "{id}");
            assert_eq!(tags, before.1, "{id}");
        }
        let error = rename_tag(&mut diagram, &mut tags, &profile, "PARTIDA", "1BAD")
            .err()
            .ok_or("invalid identifier must fail")?;
        assert!(error.to_string().contains("inválido"), "{id}: {error}");
        assert_eq!(diagram, before.0, "{id}");
        assert_eq!(tags, before.1, "{id}");
    }
    Ok(())
}
