//! Instruction cards (Fase 3, U4a): content and data model without UI.
//!
//! Each card describes one Ladder instruction in beginner-friendly Brazilian
//! Portuguese, carries a compilable example, a timing sequence checked against
//! the real simulation, common mistakes and its equivalent form in the five
//! profiles. Data lives in `examples/cards/*.toml` and is bundled into the
//! crate so the GUI and WASM builds work outside the source tree.
use crate::{Error, Project, Result, TagMeta, parse_initial_value};
use clp_core::{DataType, Value};
use clp_ladder::{Diagram, compile_with_udts, op_mnemonic};
use clp_profiles::Profile;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Profiles covered by every instruction card, in display order.
pub const PROFILE_IDS: [&str; 5] = ["iec", "siemens", "slc", "mitsubishi", "clic"];

/// Content groups used by the library and the card screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardCategory {
    Bit,
    Timer,
    Counter,
    Compare,
    Math,
    Logic,
    Functions,
    Analog,
    Control,
    Block,
}

impl CardCategory {
    /// Short Portuguese heading for the card library.
    pub fn label(self) -> &'static str {
        match self {
            Self::Bit => "Contatos e bobinas",
            Self::Timer => "Temporizadores",
            Self::Counter => "Contadores",
            Self::Compare => "Comparações",
            Self::Math => "Matemática e dados",
            Self::Logic => "Lógica e bits",
            Self::Functions => "Funções",
            Self::Analog => "Escala e controle",
            Self::Control => "Controle de fluxo",
            Self::Block => "Blocos reutilizáveis",
        }
    }
}

/// One input, output or parameter line on a card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CardField {
    pub name: String,
    pub kind: String,
    pub description: String,
}

/// Example project bundled with a card for the "Experimentar" button.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CardExample {
    /// Canonical Ladder text: one or more rungs, accepted in every profile.
    pub program: String,
    /// Symbol table in IEC addresses; conversion translates it to each profile.
    pub tags: BTreeMap<String, String>,
    /// Optional initial values applied when the example opens.
    #[serde(default)]
    pub initials: BTreeMap<String, CardValue>,
}

/// A literal in a timing step or initial value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CardValue {
    Bool(bool),
    Integer(i64),
    Number(f64),
    Text(String),
}

impl CardValue {
    /// Convert to a runtime value of the requested address/data type.
    pub fn to_value(&self, kind: DataType) -> Result<Value> {
        match (self, kind) {
            (Self::Bool(v), DataType::Bool) => Ok(Value::Bool(*v)),
            (Self::Integer(v), DataType::Int) => i16::try_from(*v)
                .map(Value::Int)
                .map_err(|_| Error::Invalid(format!("Valor {v} não cabe em INT"))),
            (Self::Integer(v), DataType::DInt) => i32::try_from(*v)
                .map(Value::DInt)
                .map_err(|_| Error::Invalid(format!("Valor {v} não cabe em DINT"))),
            (Self::Integer(v), DataType::Real) => Ok(Value::Real(*v as f32)),
            (Self::Integer(v), DataType::Time) if *v >= 0 => Ok(Value::Time(*v as u64)),
            (Self::Number(v), DataType::Real) if v.is_finite() => Ok(Value::Real(*v as f32)),
            (Self::Text(text), _) => parse_initial_value(text, kind),
            _ => Err(Error::Invalid(format!(
                "Valor {self:?} incompatível com {kind:?}"
            ))),
        }
    }

    /// Text form stored in `Project.tag_meta.initial`.
    pub fn literal_text(&self) -> String {
        match self {
            Self::Bool(v) => v.to_string(),
            Self::Integer(v) => v.to_string(),
            Self::Number(v) => {
                let text = format!("{v}");
                if text.contains(['.', 'e', 'E']) {
                    text
                } else {
                    format!("{text}.0")
                }
            }
            Self::Text(v) => v.clone(),
        }
    }
}

/// One expected state in the card's timing diagram.
///
/// `inputs` are written before the scan at `at_ms`; `outputs` are read right
/// after that scan. Values are keyed by tag name from the example.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimingStep {
    pub at_ms: u64,
    pub inputs: BTreeMap<String, CardValue>,
    pub outputs: BTreeMap<String, CardValue>,
}

/// Name and form of the instruction in one profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileForm {
    /// False when the profile does not offer the instruction.
    #[serde(default = "default_available")]
    pub available: bool,
    /// Mnemonic shown and accepted by clpsim in this profile.
    pub name: String,
    /// Compilable rung form in the profile's Ladder text: profile mnemonics,
    /// addresses and literals accepted by `clp-profiles`.
    pub form: String,
}

fn default_available() -> bool {
    true
}

/// The five profiles required on every card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profiles {
    pub iec: ProfileForm,
    pub siemens: ProfileForm,
    pub slc: ProfileForm,
    pub mitsubishi: ProfileForm,
    pub clic: ProfileForm,
}

impl Profiles {
    /// Profile forms in display order.
    pub fn iter(&self) -> [(&'static str, &ProfileForm); 5] {
        [
            ("iec", &self.iec),
            ("siemens", &self.siemens),
            ("slc", &self.slc),
            ("mitsubishi", &self.mitsubishi),
            ("clic", &self.clic),
        ]
    }

    /// Form by profile id, if the id is one of the five profiles.
    pub fn get(&self, id: &str) -> Option<&ProfileForm> {
        match id {
            "iec" => Some(&self.iec),
            "siemens" => Some(&self.siemens),
            "slc" => Some(&self.slc),
            "mitsubishi" => Some(&self.mitsubishi),
            "clic" => Some(&self.clic),
            _ => None,
        }
    }
}

/// Complete instruction card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Card {
    /// Canonical internal instruction name (`NO`, `TON`, `MOVE`...).
    pub instruction: String,
    /// Friendly Brazilian Portuguese name.
    pub name: String,
    pub category: CardCategory,
    /// One-line summary.
    pub summary: String,
    /// What it does, for a beginner: three to five sentences.
    pub description: String,
    pub inputs: Vec<CardField>,
    pub outputs: Vec<CardField>,
    #[serde(default)]
    pub parameters: Vec<CardField>,
    pub example: CardExample,
    pub timing: Vec<TimingStep>,
    /// Two or three common mistakes.
    pub common_errors: Vec<String>,
    pub profiles: Profiles,
}

impl Card {
    /// Example project in the generic IEC profile.
    pub fn example_project(&self) -> Result<Project> {
        self.example_project_for("iec")
    }

    /// Example project converted to `profile_id`, ready for the editor.
    /// Fails when the profile does not offer the instruction or cannot hold
    /// the example's addresses.
    pub fn example_project_for(&self, profile_id: &str) -> Result<Project> {
        let target = Profile::builtin(profile_id)?;
        let form = self.profiles.get(profile_id).ok_or_else(|| {
            Error::Invalid(format!(
                "Perfil '{profile_id}' não existe nas cartas de {}",
                self.instruction
            ))
        })?;
        if !form.available || !target.instructions.iter().any(|op| op == &self.instruction) {
            return Err(Error::Invalid(format!(
                "Instrução {} não disponível no perfil {}",
                self.instruction, target.name
            )));
        }
        let mut project = Project::free(&self.name, "iec")?;
        let iec = Profile::builtin("iec")?;
        project.program = Diagram::parse_for_profile(&self.example.program, &iec)?;
        project.tags = self.example.tags.clone();
        project.scenarios[0].tags.clone_from(&project.tags);
        project.scenarios[0].scan_ms = 10;
        project.scenarios[0].step_ms = 5;
        for (tag, value) in &self.example.initials {
            if !project.tags.contains_key(tag) {
                return Err(Error::Invalid(format!(
                    "Valor inicial para tag inexistente '{tag}' na carta {}",
                    self.instruction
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
        let project = if profile_id == "iec" {
            project
        } else {
            project.converted(target)?
        };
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
struct CardFile {
    cards: Vec<Card>,
}

const CARD_FILES: &[(&str, &str)] = &[
    ("bit", include_str!("../../../examples/cards/bit.toml")),
    ("timer", include_str!("../../../examples/cards/timer.toml")),
    (
        "counter",
        include_str!("../../../examples/cards/counter.toml"),
    ),
    (
        "compare",
        include_str!("../../../examples/cards/compare.toml"),
    ),
    ("math", include_str!("../../../examples/cards/math.toml")),
    ("logic", include_str!("../../../examples/cards/logic.toml")),
    (
        "functions",
        include_str!("../../../examples/cards/functions.toml"),
    ),
    (
        "analog",
        include_str!("../../../examples/cards/analog.toml"),
    ),
    (
        "control",
        include_str!("../../../examples/cards/control.toml"),
    ),
    ("block", include_str!("../../../examples/cards/block.toml")),
];

fn parse_embedded() -> Result<Vec<Card>> {
    let mut cards = Vec::new();
    for (name, source) in CARD_FILES {
        let file: CardFile = toml::from_str(source)
            .map_err(|e| Error::Invalid(format!("Carta '{name}': TOML inválido: {e}")))?;
        for card in file.cards {
            validate_card(&card).map_err(|e| {
                Error::Invalid(format!("Carta '{}' ({name}): {e}", card.instruction))
            })?;
            cards.push(card);
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    for card in &cards {
        if !seen.insert(card.instruction.clone()) {
            return Err(Error::Invalid(format!(
                "Carta duplicada para a instrução {}",
                card.instruction
            )));
        }
    }
    Ok(cards)
}

fn validate_card(card: &Card) -> Result<()> {
    if card.instruction.trim().is_empty() || card.name.trim().is_empty() {
        return Err(Error::Invalid("Instrução e nome são obrigatórios".into()));
    }
    if card.summary.trim().is_empty() || card.summary.contains('\n') {
        return Err(Error::Invalid("Resumo deve ser uma linha não vazia".into()));
    }
    let sentences = card
        .description
        .split(['.', '!', '?'])
        .filter(|part| !part.trim().is_empty())
        .count();
    if !(3..=5).contains(&sentences) {
        return Err(Error::Invalid(format!(
            "Descrição precisa de 3 a 5 frases, encontrou {sentences}"
        )));
    }
    if card.inputs.is_empty() || card.outputs.is_empty() {
        return Err(Error::Invalid(
            "Toda carta precisa listar entradas e saídas".into(),
        ));
    }
    for field in card
        .inputs
        .iter()
        .chain(&card.outputs)
        .chain(&card.parameters)
    {
        if field.name.trim().is_empty()
            || field.kind.trim().is_empty()
            || field.description.trim().is_empty()
        {
            return Err(Error::Invalid("Campo de carta incompleto".into()));
        }
    }
    if card.example.program.trim().is_empty() || card.example.tags.is_empty() {
        return Err(Error::Invalid("Exemplo vazio".into()));
    }
    if card.timing.len() < 2 {
        return Err(Error::Invalid(
            "Diagrama de tempo precisa de pelo menos dois pontos".into(),
        ));
    }
    let mut last = None;
    for step in &card.timing {
        if step.inputs.is_empty() || step.outputs.is_empty() {
            return Err(Error::Invalid(
                "Cada ponto do tempo precisa de entradas e saídas".into(),
            ));
        }
        if let Some(previous) = last
            && step.at_ms <= previous
        {
            return Err(Error::Invalid(
                "Os instantes do diagrama de tempo devem ser crescentes".into(),
            ));
        }
        last = Some(step.at_ms);
    }
    if card.timing.first().is_none_or(|step| step.at_ms != 0) {
        return Err(Error::Invalid(
            "O diagrama de tempo precisa começar em 0 ms".into(),
        ));
    }
    if !(2..=3).contains(&card.common_errors.len())
        || card.common_errors.iter().any(|e| e.trim().is_empty())
    {
        return Err(Error::Invalid(
            "A carta precisa de 2 ou 3 erros comuns".into(),
        ));
    }
    for (id, form) in card.profiles.iter() {
        if form.name.trim().is_empty() || form.form.trim().is_empty() {
            return Err(Error::Invalid(format!("Perfil {id} sem nome ou forma")));
        }
        if !form.available && form.name != "—" {
            return Err(Error::Invalid(format!(
                "Perfil {id} indisponível deve usar '—' como nome"
            )));
        }
    }
    Ok(())
}

static CARDS: OnceLock<std::result::Result<Vec<Card>, String>> = OnceLock::new();

/// All bundled instruction cards, loaded once.
pub fn all() -> Result<&'static [Card]> {
    match CARDS.get_or_init(|| parse_embedded().map_err(|e| e.to_string())) {
        Ok(cards) => Ok(cards.as_slice()),
        Err(message) => Err(Error::Invalid(message.clone())),
    }
}

/// Find a card by canonical instruction name (case-insensitive).
pub fn find(instruction: &str) -> Result<Option<&'static Card>> {
    let wanted = instruction.trim();
    Ok(all()?
        .iter()
        .find(|card| card.instruction.eq_ignore_ascii_case(wanted)))
}

/// Mnemonic displayed in `profile_id` for a card's instruction.
pub fn mnemonic_for(card: &Card, profile_id: &str) -> Result<String> {
    let profile = Profile::builtin(profile_id)?;
    Ok(op_mnemonic(&profile, &card.instruction))
}
