//! Guided tours and per-plant mini-lessons (Fase 3, U7): data model and loader.
//!
//! Texts live in TOML files under `examples/tours/` bundled via `include_str!`
//! so desktop and WebAssembly builds read the exact same content without
//! touching the filesystem at runtime. Every tour step and mini-lesson
//! challenge points to a typed [`TourTarget`] representing a real panel or
//! control in the GUI, and every mini-lesson signal is validated against the
//! real lesson tags and addresses in [`crate::LESSONS`].
use crate::{Error, LESSONS, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::OnceLock;

/// A real panel or control in the GUI that a guided tour step can highlight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TourTarget {
    /// Central Ladder diagram editor area.
    Ladder,
    /// Interactive plant panel (`Pane::Plant`).
    Plant,
    /// Bottom status bar (mode, profile, scan count, errors, cycle time).
    StatusBar,
    /// Quick contact buttons in the Ladder editor bar.
    PaletteContacts,
    /// Coil button in the Ladder editor bar.
    PaletteCoil,
    /// `Executar` (`RUN`) transport button.
    RunButton,
    /// `Passo` (single scan) transport button.
    StepButton,
    /// `Fases` (slow scan phase-by-phase) button.
    PhasesButton,
    /// `Observação e força` panel (`Pane::Watch`).
    WatchPanel,
    /// Force control inside `Observação e força`.
    ForceControl,
    /// `Verificar` button inside `Exercício` (`Pane::Exercise`).
    VerifyButton,
    /// `Ampliar` button in the `Planta` panel header.
    ExpandPlant,
    /// Dockable panel tab strip (`egui_tiles`).
    PanelTabs,
    /// `Tags` dockable panel (`Pane::Tags`).
    TagsPanel,
    /// `Eventos` dockable panel (`Pane::Events`).
    EventsPanel,
    /// `E/S` dockable panel (`Pane::Io`).
    IoPanel,
}

impl TourTarget {
    /// Every valid target in deterministic order, used by GUI tests to ensure
    /// every target resolves to an existing widget or panel.
    pub const ALL: [Self; 16] = [
        Self::Ladder,
        Self::Plant,
        Self::StatusBar,
        Self::PaletteContacts,
        Self::PaletteCoil,
        Self::RunButton,
        Self::StepButton,
        Self::PhasesButton,
        Self::WatchPanel,
        Self::ForceControl,
        Self::VerifyButton,
        Self::ExpandPlant,
        Self::PanelTabs,
        Self::TagsPanel,
        Self::EventsPanel,
        Self::IoPanel,
    ];

    /// Short Portuguese name of the highlighted screen element.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Ladder => "Editor Ladder",
            Self::Plant => "Painel Planta",
            Self::StatusBar => "Barra de status",
            Self::PaletteContacts => "Botões de contato",
            Self::PaletteCoil => "Botão de bobina",
            Self::RunButton => "Botão Executar (RUN)",
            Self::StepButton => "Botão Passo (um scan)",
            Self::PhasesButton => "Botão Fases do scan",
            Self::WatchPanel => "Painel Observação e força",
            Self::ForceControl => "Controle de forçamento",
            Self::VerifyButton => "Botão Verificar",
            Self::ExpandPlant => "Botão Ampliar planta",
            Self::PanelTabs => "Abas dos painéis",
            Self::TagsPanel => "Painel Tags",
            Self::EventsPanel => "Painel Eventos",
            Self::IoPanel => "Painel E/S",
        }
    }
}

/// One step of a short guided tour (30–60 s).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TourStep {
    pub title: String,
    pub body: String,
    pub target: TourTarget,
    #[serde(default)]
    pub hint: String,
}

/// A short interactive guided tour covering one workflow of the simulator.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tour {
    pub id: String,
    pub title: String,
    pub duration: String,
    pub summary: String,
    pub steps: Vec<TourStep>,
}

/// A sensor or actuator listed in a plant mini-lesson, linked to its real tag and address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignalNote {
    pub tag: String,
    pub address: String,
    pub role: String,
}

/// A concrete one-step hands-on challenge at the end of a plant mini-lesson.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OneStepChallenge {
    pub title: String,
    pub prompt: String,
    pub hint: String,
    pub target: TourTarget,
}

/// Beginner-friendly mini-lesson introducing one industrial plant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MiniLesson {
    pub plant: String,
    pub lesson_id: String,
    pub title: String,
    pub duration: String,
    pub machine: String,
    pub goal: String,
    pub sensors: Vec<SignalNote>,
    pub actuators: Vec<SignalNote>,
    pub challenge: OneStepChallenge,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ToursFile {
    tour: Vec<Tour>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MiniLessonsFile {
    mini_lesson: Vec<MiniLesson>,
}

const TOURS_TOML: &str = include_str!("../../../examples/tours/tours.toml");
const MINI_LESSONS_TOML: &str = include_str!("../../../examples/tours/mini_lessons.toml");

fn is_snake_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn validate_tour(tour: &Tour) -> Result<()> {
    let bad = |msg: &str| Err(Error::Invalid(format!("Tour '{}': {msg}", tour.id)));
    if !is_snake_id(&tour.id) {
        return bad("identificador deve usar só minúsculas, dígitos e '_'");
    }
    if tour.title.trim().is_empty()
        || tour.duration.trim().is_empty()
        || tour.summary.trim().is_empty()
    {
        return bad("título, duração e resumo são obrigatórios");
    }
    if !(2..=6).contains(&tour.steps.len()) {
        return bad("precisa de 2 a 6 passos curtos");
    }
    for (idx, step) in tour.steps.iter().enumerate() {
        if step.title.trim().is_empty() || step.body.trim().is_empty() {
            return Err(Error::Invalid(format!(
                "Tour '{}' passo {}: título e texto são obrigatórios",
                tour.id,
                idx + 1
            )));
        }
    }
    Ok(())
}

fn validate_mini_lesson(item: &MiniLesson) -> Result<()> {
    let bad = |msg: &str| Err(Error::Invalid(format!("Mini-aula '{}': {msg}", item.plant)));
    if !is_snake_id(&item.plant) || !is_snake_id(&item.lesson_id) {
        return bad("identificadores plant e lesson_id devem usar snake_case");
    }
    if item.title.trim().is_empty()
        || item.duration.trim().is_empty()
        || item.machine.trim().is_empty()
        || item.goal.trim().is_empty()
    {
        return bad("título, duração, descrição da máquina e objetivo são obrigatórios");
    }
    if item.sensors.is_empty() || item.actuators.is_empty() {
        return bad("precisa listar ao menos um sensor e um atuador");
    }
    if item.challenge.title.trim().is_empty()
        || item.challenge.prompt.trim().is_empty()
        || item.challenge.hint.trim().is_empty()
    {
        return bad("desafio de 1 passo incompleto");
    }
    let Some(lesson) = LESSONS.iter().find(|l| l.id == item.lesson_id) else {
        return Err(Error::Invalid(format!(
            "Mini-aula '{}' referencia aula inexistente '{}'",
            item.plant, item.lesson_id
        )));
    };
    let project = lesson.project()?;
    let scenario = project.scenario()?;
    if scenario.plant != item.plant {
        return Err(Error::Invalid(format!(
            "Mini-aula '{}' aponta para aula '{}' cuja planta é '{}'",
            item.plant, item.lesson_id, scenario.plant
        )));
    }
    for sig in item.sensors.iter().chain(item.actuators.iter()) {
        if sig.tag.trim().is_empty() || sig.address.trim().is_empty() || sig.role.trim().is_empty()
        {
            return bad("sensor/atuador com tag, endereço ou papel vazio");
        }
        let Some(real_addr) = project.tags.get(&sig.tag) else {
            return Err(Error::Invalid(format!(
                "Mini-aula '{}' cita tag inexistente '{}' (aula '{}')",
                item.plant, sig.tag, item.lesson_id
            )));
        };
        if real_addr != &sig.address {
            return Err(Error::Invalid(format!(
                "Mini-aula '{}' cita {} = {}, mas a aula '{}' usa {}",
                item.plant, sig.tag, sig.address, item.lesson_id, real_addr
            )));
        }
    }
    Ok(())
}

fn parse_embedded_tours() -> Result<Vec<Tour>> {
    let file: ToursFile = toml::from_str(TOURS_TOML)
        .map_err(|e| Error::Invalid(format!("tours.toml inválido: {e}")))?;
    let mut seen = BTreeSet::new();
    for tour in &file.tour {
        validate_tour(tour)?;
        if !seen.insert(tour.id.clone()) {
            return Err(Error::Invalid(format!("Tour duplicado: {}", tour.id)));
        }
    }
    Ok(file.tour)
}

fn parse_embedded_mini_lessons() -> Result<Vec<MiniLesson>> {
    let file: MiniLessonsFile = toml::from_str(MINI_LESSONS_TOML)
        .map_err(|e| Error::Invalid(format!("mini_lessons.toml inválido: {e}")))?;
    let known: BTreeSet<&str> = clp_plant::PLANTS.iter().map(|(id, _)| *id).collect();
    let mut seen = BTreeSet::new();
    for item in &file.mini_lesson {
        if !known.contains(item.plant.as_str()) {
            return Err(Error::Invalid(format!(
                "Mini-aula cita planta desconhecida '{}'",
                item.plant
            )));
        }
        validate_mini_lesson(item)?;
        if !seen.insert(item.plant.clone()) {
            return Err(Error::Invalid(format!(
                "Mini-aula duplicada para a planta '{}'",
                item.plant
            )));
        }
    }
    for plant in known {
        if !seen.contains(plant) {
            return Err(Error::Invalid(format!(
                "Falta mini-aula para a planta '{plant}'"
            )));
        }
    }
    Ok(file.mini_lesson)
}

static TOURS: OnceLock<std::result::Result<Vec<Tour>, String>> = OnceLock::new();
static MINI_LESSONS: OnceLock<std::result::Result<Vec<MiniLesson>, String>> = OnceLock::new();

/// All bundled short guided tours, loaded and validated once.
pub fn all_tours() -> Result<&'static [Tour]> {
    match TOURS.get_or_init(|| parse_embedded_tours().map_err(|e| e.to_string())) {
        Ok(list) => Ok(list.as_slice()),
        Err(msg) => Err(Error::Invalid(msg.clone())),
    }
}

/// Find a guided tour by its stable identifier.
pub fn find_tour(id: &str) -> Result<Option<&'static Tour>> {
    Ok(all_tours()?.iter().find(|t| t.id == id))
}

/// All bundled per-plant mini-lessons (one for each of the 15 plants), loaded once.
pub fn all_mini_lessons() -> Result<&'static [MiniLesson]> {
    match MINI_LESSONS.get_or_init(|| parse_embedded_mini_lessons().map_err(|e| e.to_string())) {
        Ok(list) => Ok(list.as_slice()),
        Err(msg) => Err(Error::Invalid(msg.clone())),
    }
}

/// Find the mini-lesson for a given plant id (from `clp_plant::PLANTS`).
pub fn find_mini_lesson(plant: &str) -> Result<Option<&'static MiniLesson>> {
    Ok(all_mini_lessons()?.iter().find(|m| m.plant == plant))
}
