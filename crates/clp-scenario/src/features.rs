//! Feature cards for toolbar buttons and menu commands (Fase 3, U4b continuation).
//!
//! These cards explain the app itself: each toolbar button and each menu command
//! has one sheet with a complete beginner-friendly description, what the student
//! does, what changes, shortcuts, where it lives and common mistakes. Like the
//! instruction and equipment cards, the content lives in TOML files bundled with
//! `include_str!` and validated once with `OnceLock`, keeping desktop and WASM on
//! the same data without reading the filesystem at runtime.
use crate::cards::{CardExample, CardField, TimingStep};
use crate::{Error, Result};
use clp_ladder::{Diagram, compile_with_udts};
use clp_profiles::Profile;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::OnceLock;

/// Complete card of an app button or feature.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeatureCard {
    /// Stable lowercase identifier (`passo_scan`, `painel_planta`...).
    pub id: String,
    /// Friendly Brazilian Portuguese name.
    pub name: String,
    /// Menu group or category shown on the card (`Arquivo`, `Exibir`...).
    pub category: String,
    /// One-line summary.
    pub summary: String,
    /// What it does, for a beginner: three to five sentences.
    pub description: String,
    /// What the student does to trigger the command.
    #[serde(default)]
    pub inputs: Vec<CardField>,
    /// What changes on screen or in the project.
    #[serde(default)]
    pub outputs: Vec<CardField>,
    /// Shortcut, location and tips.
    #[serde(default)]
    pub parameters: Vec<CardField>,
    /// Optional Ladder example for the "Experimentar" button.
    #[serde(default)]
    pub example: Option<CardExample>,
    /// Optional timing diagram.
    #[serde(default)]
    pub timing: Vec<TimingStep>,
    /// Two or three common mistakes.
    #[serde(default)]
    pub common_errors: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FeatureFile {
    cards: Vec<FeatureCard>,
}

const FEATURE_FILES: &[(&str, &str)] = &[
    (
        "arquivo",
        include_str!("../../../examples/cards/features/arquivo.toml"),
    ),
    (
        "edicao",
        include_str!("../../../examples/cards/features/edicao.toml"),
    ),
    (
        "exibir",
        include_str!("../../../examples/cards/features/exibir.toml"),
    ),
    (
        "paineis",
        include_str!("../../../examples/cards/features/paineis.toml"),
    ),
    (
        "projeto",
        include_str!("../../../examples/cards/features/projeto.toml"),
    ),
    (
        "simulacao",
        include_str!("../../../examples/cards/features/simulacao.toml"),
    ),
    (
        "depurar",
        include_str!("../../../examples/cards/features/depurar.toml"),
    ),
    (
        "aprender_ajuda",
        include_str!("../../../examples/cards/features/aprender_ajuda.toml"),
    ),
];

fn sentence_count(text: &str) -> usize {
    text.split(['.', '!', '?'])
        .filter(|part| !part.trim().is_empty())
        .count()
}

fn validate_fields(fields: &[CardField], label: &str) -> Result<()> {
    for field in fields {
        if field.name.trim().is_empty()
            || field.kind.trim().is_empty()
            || field.description.trim().is_empty()
        {
            return Err(Error::Invalid(format!(
                "Campo de {label} com nome, tipo ou descrição vazio"
            )));
        }
    }
    Ok(())
}

fn validate_card(card: &FeatureCard) -> Result<()> {
    let bad = |message: &str| Err(Error::Invalid(message.to_owned()));
    let is_id = !card.id.is_empty()
        && card
            .id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if !is_id {
        return bad("Identificador deve usar só letras minúsculas, números e '_'");
    }
    if card.name.trim().is_empty() || card.category.trim().is_empty() {
        return bad("Nome e categoria são obrigatórios");
    }
    if card.summary.trim().is_empty() || card.summary.contains('\n') {
        return bad("Resumo deve ser uma linha não vazia");
    }
    if !(3..=5).contains(&sentence_count(&card.description)) {
        return bad("Descrição deve ter de 3 a 5 frases");
    }
    if card.inputs.is_empty() || card.outputs.is_empty() {
        return bad("A carta precisa dizer como usar (entradas) e o que muda (saídas)");
    }
    validate_fields(&card.inputs, "entradas")?;
    validate_fields(&card.outputs, "saídas")?;
    validate_fields(&card.parameters, "parâmetros")?;
    if !(2..=3).contains(&card.common_errors.len())
        || card.common_errors.iter().any(|e| e.trim().is_empty())
    {
        return bad("A carta precisa de 2 ou 3 erros comuns não vazios");
    }
    if let Some(example) = &card.example {
        let iec = Profile::builtin("iec")?;
        let program = Diagram::parse_for_profile(&example.program, &iec)?;
        compile_with_udts(&program, &iec, &example.tags, &Default::default())?;
    }
    Ok(())
}

fn parse_embedded() -> Result<Vec<FeatureCard>> {
    let mut all = Vec::new();
    for (name, source) in FEATURE_FILES {
        let file: FeatureFile = toml::from_str(source).map_err(|e| {
            Error::Invalid(format!("Cartas de recurso '{name}': TOML inválido: {e}"))
        })?;
        for card in file.cards {
            validate_card(&card).map_err(|e| {
                Error::Invalid(format!("Carta de recurso '{}' ({name}): {e}", card.id))
            })?;
            all.push(card);
        }
    }
    let mut seen = BTreeSet::new();
    for card in &all {
        if !seen.insert(card.id.clone()) {
            return Err(Error::Invalid(format!(
                "Carta de recurso duplicada: {}",
                card.id
            )));
        }
    }
    Ok(all)
}

static FEATURES: OnceLock<std::result::Result<Vec<FeatureCard>, String>> = OnceLock::new();

/// All bundled cards of app buttons and features, loaded and validated once.
pub fn all() -> Result<&'static [FeatureCard]> {
    match FEATURES.get_or_init(|| parse_embedded().map_err(|e| e.to_string())) {
        Ok(cards) => Ok(cards.as_slice()),
        Err(message) => Err(Error::Invalid(message.clone())),
    }
}

/// Find a feature card by identifier (case-insensitive).
pub fn find(id: &str) -> Result<Option<&'static FeatureCard>> {
    let wanted = id.trim();
    Ok(all()?
        .iter()
        .find(|card| card.id.eq_ignore_ascii_case(wanted)))
}
