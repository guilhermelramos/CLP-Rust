//! Field-device cards (Fase 3, U4c): content and data model without UI.
//!
//! Sibling of [`crate::cards`]: instruction cards explain Ladder, these explain
//! the physical devices around the PLC (pushbuttons, sensors, contactors,
//! valves...). They reuse the same field, example and timing types and the same
//! loading style (TOML bundled with the crate), so the card screen can read
//! both kinds in the same way. Each card links to the instruction cards it
//! relates to, so the screen can jump from one to the other.
use crate::cards::{self, CardExample, CardField, TimingStep};
use crate::{Error, Project, Result, TagMeta};
use clp_ladder::{Diagram, compile_with_udts};
use clp_profiles::Profile;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::OnceLock;

/// Content groups used by the card library for devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EquipmentCategory {
    /// Devices the operator presses or turns.
    Comando,
    /// Devices that report the machine state to the PLC.
    Sensor,
    /// Devices that protect people, motors or circuits.
    Protecao,
    /// Devices the PLC commands to act on the process.
    Atuador,
    /// Lights and horns that tell the operator what is happening.
    Sinalizacao,
}

impl EquipmentCategory {
    /// Short Portuguese heading for the card library.
    pub fn label(self) -> &'static str {
        match self {
            Self::Comando => "Comando e botoeiras",
            Self::Sensor => "Sensores e medidores",
            Self::Protecao => "Proteção",
            Self::Atuador => "Atuadores e cargas",
            Self::Sinalizacao => "Sinalização",
        }
    }
}

/// Complete field-device card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EquipmentCard {
    /// Stable lowercase identifier (`botoeira_na`, `contator`...).
    pub id: String,
    /// Friendly Brazilian Portuguese name.
    pub name: String,
    pub category: EquipmentCategory,
    /// One-line summary.
    pub summary: String,
    /// What it is, for a beginner: three to five sentences.
    pub description: String,
    /// Typical drawing symbol, tag letters and colours.
    pub symbol: String,
    /// How it wires to the PLC: terminals, signal type, level.
    pub connection: Vec<CardField>,
    /// How it is used in real plants ("na indústria").
    pub industry: String,
    /// Two or three common mistakes.
    pub common_errors: Vec<String>,
    /// Instruction cards (canonical name) that relate to this device.
    pub instructions: Vec<String>,
    /// Plant ids (from `clp_plant::PLANTS`) where the device appears.
    pub plants: Vec<String>,
    /// Example Ladder using the device, shown by "Experimentar".
    pub example: CardExample,
    /// Expected states, checked against the real simulation in tests.
    pub timing: Vec<TimingStep>,
}

impl EquipmentCard {
    /// Example project in the generic IEC profile, ready for the editor.
    pub fn example_project(&self) -> Result<Project> {
        let iec = Profile::builtin("iec")?;
        let mut project = Project::free(&self.name, "iec")?;
        project.program = Diagram::parse_for_profile(&self.example.program, &iec)?;
        project.tags = self.example.tags.clone();
        project.scenarios[0].tags.clone_from(&project.tags);
        project.scenarios[0].scan_ms = 10;
        project.scenarios[0].step_ms = 5;
        for (tag, value) in &self.example.initials {
            if !project.tags.contains_key(tag) {
                return Err(Error::Invalid(format!(
                    "Valor inicial para tag inexistente '{tag}' na carta {}",
                    self.id
                )));
            }
            project.tag_meta.insert(
                tag.clone(),
                TagMeta {
                    initial: Some(value.literal_text()),
                    comment: String::new(),
                },
            );
        }
        compile_with_udts(
            &project.program,
            &project.profile,
            &project.tags,
            &project.udts,
        )?;
        Ok(project)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EquipmentFile {
    equipment: Vec<EquipmentCard>,
}

const EQUIPMENT_FILES: &[(&str, &str)] = &[
    (
        "comando",
        include_str!("../../../examples/cards/equipment/comando.toml"),
    ),
    (
        "sensores",
        include_str!("../../../examples/cards/equipment/sensores.toml"),
    ),
    (
        "atuadores",
        include_str!("../../../examples/cards/equipment/atuadores.toml"),
    ),
];

fn sentence_count(text: &str) -> usize {
    text.split(['.', '!', '?'])
        .filter(|part| !part.trim().is_empty())
        .count()
}

fn validate_card(card: &EquipmentCard) -> Result<()> {
    let bad = |message: &str| Err(Error::Invalid(message.to_string()));
    let is_id = !card.id.is_empty()
        && card
            .id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if !is_id {
        return bad("Identificador deve usar só letras minúsculas, números e '_'");
    }
    if card.name.trim().is_empty()
        || card.symbol.trim().is_empty()
        || card.industry.trim().is_empty()
    {
        return bad("Nome, símbolo e texto 'na indústria' são obrigatórios");
    }
    if card.summary.trim().is_empty() || card.summary.contains('\n') {
        return bad("Resumo deve ser uma linha não vazia");
    }
    if !(3..=5).contains(&sentence_count(&card.description)) {
        return bad("Descrição precisa de 3 a 5 frases");
    }
    if card.connection.is_empty() {
        return bad("Toda carta precisa dizer como liga no CLP");
    }
    for field in &card.connection {
        if field.name.trim().is_empty()
            || field.kind.trim().is_empty()
            || field.description.trim().is_empty()
        {
            return bad("Campo de ligação incompleto");
        }
    }
    if !(2..=3).contains(&card.common_errors.len())
        || card.common_errors.iter().any(|e| e.trim().is_empty())
    {
        return bad("A carta precisa de 2 ou 3 erros comuns");
    }
    if card.instructions.is_empty() || card.plants.is_empty() {
        return bad("Informe instruções e plantas relacionadas");
    }
    if card.example.program.trim().is_empty() || card.example.tags.is_empty() {
        return bad("Exemplo vazio");
    }
    if card.timing.len() < 2 {
        return bad("Diagrama de tempo precisa de pelo menos dois pontos");
    }
    let mut last = None;
    for step in &card.timing {
        if step.inputs.is_empty() || step.outputs.is_empty() {
            return bad("Cada ponto do tempo precisa de entradas e saídas");
        }
        if let Some(previous) = last
            && step.at_ms <= previous
        {
            return bad("Os instantes do diagrama de tempo devem ser crescentes");
        }
        last = Some(step.at_ms);
    }
    if card.timing.first().is_none_or(|step| step.at_ms != 0) {
        return bad("O diagrama de tempo precisa começar em 0 ms");
    }
    Ok(())
}

fn parse_embedded() -> Result<Vec<EquipmentCard>> {
    let mut all = Vec::new();
    for (name, source) in EQUIPMENT_FILES {
        let file: EquipmentFile = toml::from_str(source).map_err(|e| {
            Error::Invalid(format!("Carta de equipamento '{name}': TOML inválido: {e}"))
        })?;
        for card in file.equipment {
            validate_card(&card)
                .map_err(|e| Error::Invalid(format!("Equipamento '{}' ({name}): {e}", card.id)))?;
            all.push(card);
        }
    }
    let mut seen = BTreeSet::new();
    for card in &all {
        if !seen.insert(card.id.clone()) {
            return Err(Error::Invalid(format!(
                "Carta de equipamento duplicada: {}",
                card.id
            )));
        }
    }
    // Cross-links must resolve: the screen jumps to these cards.
    let known: BTreeSet<&str> = clp_plant::PLANTS.iter().map(|(id, _)| *id).collect();
    for card in &all {
        for instruction in &card.instructions {
            if cards::find(instruction)?.is_none() {
                return Err(Error::Invalid(format!(
                    "Equipamento '{}' cita a instrução inexistente {instruction}",
                    card.id
                )));
            }
        }
        for plant in &card.plants {
            if !known.contains(plant.as_str()) {
                return Err(Error::Invalid(format!(
                    "Equipamento '{}' cita a planta inexistente {plant}",
                    card.id
                )));
            }
        }
    }
    Ok(all)
}

static EQUIPMENT: OnceLock<std::result::Result<Vec<EquipmentCard>, String>> = OnceLock::new();

/// All bundled field-device cards, loaded once.
pub fn all() -> Result<&'static [EquipmentCard]> {
    match EQUIPMENT.get_or_init(|| parse_embedded().map_err(|e| e.to_string())) {
        Ok(cards) => Ok(cards.as_slice()),
        Err(message) => Err(Error::Invalid(message.clone())),
    }
}

/// Find a card by identifier (case-insensitive).
pub fn find(id: &str) -> Result<Option<&'static EquipmentCard>> {
    let wanted = id.trim();
    Ok(all()?
        .iter()
        .find(|card| card.id.eq_ignore_ascii_case(wanted)))
}

/// Device cards that appear in plant `plant_id`, in file order.
pub fn for_plant(plant_id: &str) -> Result<Vec<&'static EquipmentCard>> {
    Ok(all()?
        .iter()
        .filter(|card| card.plants.iter().any(|plant| plant == plant_id))
        .collect())
}

/// Device cards related to instruction `instruction`, in file order.
pub fn for_instruction(instruction: &str) -> Result<Vec<&'static EquipmentCard>> {
    Ok(all()?
        .iter()
        .filter(|card| {
            card.instructions
                .iter()
                .any(|name| name.eq_ignore_ascii_case(instruction))
        })
        .collect())
}
