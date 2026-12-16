//! Hand-edited RON files fail with clear Portuguese messages that keep the line and column, and
//! a repeated map key is an error instead of a silent loss (D-25, T-37).
use clp_core::DataType;
use clp_ladder::UdtDef;
use clp_plant::{IoElement, IoKind};
use clp_scenario::{Project, TagMeta};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn sample() -> Result<String> {
    let mut project = Project::free("RON", "siemens")?;
    project.add_io(IoElement::new("lamp", IoKind::Lamp))?;
    project.tags.insert("START".into(), "I0.0".into());
    project.tag_meta.insert(
        "START".into(),
        TagMeta {
            initial: None,
            comment: "botão".into(),
        },
    );
    project.udts.insert(
        "Motor".into(),
        UdtDef {
            fields: [
                ("Run".into(), DataType::Bool),
                ("Fault".into(), DataType::Bool),
            ]
            .into(),
        },
    );
    project.program = "NO(START) COIL(LAMP)".parse()?;
    Ok(project.to_ron()?)
}

fn failure(source: &str) -> String {
    match Project::parse_ron(source) {
        Ok(_) => "o arquivo foi aceito".into(),
        Err(error) => error.to_string(),
    }
}

fn assert_portuguese(message: &str) {
    for english in [
        "Expected",
        "Unexpected",
        "expected",
        "missing field",
        "found",
    ] {
        assert!(
            !message.contains(english),
            "mensagem ainda em inglês ({english}): {message}"
        );
    }
}

#[test]
fn sample_round_trips() -> Result {
    let ron = sample()?;
    assert!(Project::parse_ron(&ron).is_ok(), "{}", failure(&ron));
    Ok(())
}

#[test]
fn common_parse_errors_are_in_portuguese_with_line_and_column() -> Result {
    let ron = sample()?;
    let cases = [
        (String::new(), "o arquivo está vazio"),
        (
            "isto nao e um projeto".to_string(),
            "era esperada a estrutura 'Project', mas veio 'isto'",
        ),
        (
            ron.replacen("    active: 0,\n", "", 1).replacen(
                "    wiring: {\n        \"lamp\": \"Q0.0\",\n    },\n",
                "",
                1,
            ),
            "falta o campo 'wiring' em 'Project'",
        ),
        (
            ron.replacen("active: 0", "ativo: 0", 1),
            "campo desconhecido 'ativo' em 'Project'",
        ),
        (
            ron.replacen("kind: lamp", "kind: lampada", 1),
            "variante desconhecida 'lampada' em 'IoKind'",
        ),
        (
            ron.replacen("active: 0", "active: \"zero\"", 1),
            "era esperado um número inteiro",
        ),
        (ron[..ron.len() / 3].to_string(), "era esperado"),
        (
            format!("{ron}\nlixo"),
            "há texto sobrando depois do fim do projeto",
        ),
    ];
    for (source, expected) in cases {
        let message = failure(&source);
        assert!(message.starts_with("Projeto RON inválido: "), "{message}");
        assert!(
            message.contains(expected),
            "esperava '{expected}' em: {message}"
        );
        assert_portuguese(&message);
        let location = message.trim_start_matches("Projeto RON inválido: ");
        assert!(
            location.chars().next().is_some_and(|c| c.is_ascii_digit()) && location.contains(':'),
            "falta linha:coluna em: {message}"
        );
    }
    Ok(())
}

#[test]
fn empty_scenario_list_and_bad_active_index_are_told_apart() -> Result {
    let mut project = Project::parse_ron(&sample()?)?;
    project.active = 9;
    let message = failure(&project.to_ron()?);
    assert!(
        message.contains("O cenário ativo 9 não existe (há 1 cenários)"),
        "{message}"
    );
    let mut project = Project::parse_ron(&sample()?)?;
    project.scenarios.clear();
    let message = failure(&project.to_ron()?);
    assert!(
        message.contains("O projeto não tem nenhum cenário"),
        "{message}"
    );
    Ok(())
}

#[test]
fn repeated_keys_name_the_map_and_the_name() -> Result {
    let ron = sample()?;
    let cases = [
        (
            ron.replacen(
                "\"START\": \"I0.0\"",
                "\"START\": \"I0.0\",\n        \"START\": \"I0.1\"",
                1,
            ),
            "Tag 'START' aparece duas vezes em tags",
        ),
        (
            ron.replacen(
                "\"lamp\": \"Q0.0\"",
                "\"lamp\": \"Q0.0\",\n        \"lamp\": \"Q0.1\"",
                1,
            ),
            "Sinal 'lamp' aparece duas vezes em wiring",
        ),
        (
            ron.replacen(
                "\"START\": (",
                "\"START\": (comment: \"a\"),\n        \"START\": (",
                1,
            ),
            "Tag 'START' aparece duas vezes em tag_meta",
        ),
        (
            ron.replacen(
                "\"Motor\": (",
                "\"Motor\": (fields: {}),\n        \"Motor\": (",
                1,
            ),
            "Tipo 'Motor' aparece duas vezes em udts",
        ),
        (
            ron.replacen(
                "\"Run\": BOOL,",
                "\"Run\": BOOL,\n                \"Run\": BOOL,",
                1,
            ),
            "Campo 'Run' aparece duas vezes em fields",
        ),
    ];
    for (source, expected) in cases {
        assert_ne!(source, ron, "fixture não mudou para '{expected}'");
        let message = failure(&source);
        assert!(
            message.contains(expected),
            "esperava '{expected}' em: {message}"
        );
        assert_portuguese(&message);
    }
    Ok(())
}
