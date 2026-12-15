//! One time base for the headless runner, programming exercises and live GUI.
mod assertions;
pub mod challenge;
mod conversion;
pub mod grade;
pub mod hunt;
mod panel;
mod runner;
mod schematic;
mod simulation;
mod storage;
use clp_core::{DataType, Value};
use clp_ladder::{Diagram, Tags};
pub use clp_plant::{ContactForm, FREE, IoElement, IoKind, IoPanel};
use clp_plant::{Engine, Fault, Variation};
use clp_profiles::Profile;
pub use runner::*;
pub use schematic::schematic;
use serde::{Deserialize, Serialize};
pub use simulation::*;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
pub use storage::{save_text, save_trace};

pub type Wiring = BTreeMap<String, String>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Cenário inválido: {0}")]
    Invalid(String),
    #[error("Arquivo {path}: {source}")]
    File {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("Erro ao gravar o trace: {0}")]
    Trace(#[from] std::io::Error),
    #[error("Projeto RON inválido: {0}")]
    Project(String),
    #[error(transparent)]
    Ladder(#[from] clp_ladder::Error),
    #[error(transparent)]
    Profile(#[from] clp_profiles::Error),
    #[error(transparent)]
    Plc(#[from] clp_core::Error),
    #[error(transparent)]
    Plant(#[from] clp_plant::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

fn read(path: &Path) -> Result<String> {
    fs::read_to_string(path).map_err(|source| Error::File {
        path: path.to_owned(),
        source,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Scalar {
    Boolean(bool),
    Integer(i64),
    Number(f64),
}

impl Scalar {
    pub fn value(self, kind: DataType) -> Result<Value> {
        let fail = || Error::Invalid(format!("Valor {self:?} incompatível com {kind:?}"));
        Ok(match (self, kind) {
            (Self::Boolean(v), DataType::Bool) => Value::Bool(v),
            (Self::Integer(v), DataType::Int) => Value::Int(v.try_into().map_err(|_| fail())?),
            (Self::Integer(v), DataType::DInt) => Value::DInt(v.try_into().map_err(|_| fail())?),
            (Self::Integer(v), DataType::Time) => Value::Time(v.try_into().map_err(|_| fail())?),
            (Self::Integer(v), DataType::Real) => Value::Real(v as f32),
            (Self::Number(v), DataType::Real) if (v as f32).is_finite() => Value::Real(v as f32),
            _ => return Err(fail()),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Set,
    Force,
    Release,
    Fault,
    Clear,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub at_ms: u64,
    pub action: Action,
    pub target: String,
    #[serde(default)]
    pub value: Option<Scalar>,
    #[serde(default)]
    pub fault: Option<Fault>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssertionKind {
    At,
    Always,
    By,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Assertion {
    pub kind: AssertionKind,
    #[serde(default)]
    pub at_ms: Option<u64>,
    pub expr: String,
    #[serde(default)]
    pub message: String,
    /// Tiered hints, from the vaguest to the one closest to the solution.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hints: Vec<String>,
}

impl Assertion {
    /// How many hint tiers exist. A plain `message` counts as a single tier.
    pub fn hint_levels(&self) -> usize {
        if self.hints.is_empty() {
            usize::from(!self.message.is_empty())
        } else {
            self.hints.len()
        }
    }

    /// Hint for a tier, where 0 is the vaguest. Tiers past the last repeat the closest one.
    pub fn hint(&self, level: usize) -> Option<&str> {
        match self.hints.len() {
            0 => Some(self.message.as_str()).filter(|m| !m.is_empty()),
            n => self.hints.get(level.min(n - 1)).map(String::as_str),
        }
    }
}

fn default_scan() -> u64 {
    10
}
fn default_step() -> u64 {
    5
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub profile: String,
    pub plant: String,
    pub seed: u64,
    pub program: PathBuf,
    pub wiring: Wiring,
    pub duration_ms: u64,
    #[serde(default = "default_scan")]
    pub scan_ms: u64,
    #[serde(default = "default_step")]
    pub step_ms: u64,
    #[serde(default)]
    pub tags: Tags,
    #[serde(default)]
    pub retain: Vec<String>,
    #[serde(default)]
    pub variation: Variation,
    #[serde(default)]
    pub events: Vec<Event>,
    #[serde(default)]
    pub assertions: Vec<Assertion>,
}

impl Scenario {
    pub fn parse(source: &str) -> Result<Self> {
        let scenario: Self = toml::from_str(source).map_err(|e| Error::Invalid(e.to_string()))?;
        scenario.validate()?;
        Ok(scenario)
    }
    pub fn validate(&self) -> Result<()> {
        if self.scan_ms == 0
            || self.step_ms == 0
            || self.duration_ms / self.scan_ms.min(self.step_ms) > 10_000_000
        {
            return Err(Error::Invalid(
                "Use períodos positivos e até 10 milhões de passos".into(),
            ));
        }
        for e in &self.events {
            if e.at_ms > self.duration_ms
                || e.target.trim().is_empty()
                || matches!(e.action, Action::Set | Action::Force) != e.value.is_some()
                || (e.action == Action::Fault) != e.fault.is_some()
            {
                return Err(Error::Invalid(format!(
                    "Evento inválido em {} ms para '{}'",
                    e.at_ms, e.target
                )));
            }
        }
        for a in &self.assertions {
            if a.at_ms.is_none() != (a.kind == AssertionKind::Always)
                || a.at_ms.is_some_and(|t| t > self.duration_ms)
                || a.expr.trim().is_empty()
            {
                return Err(Error::Invalid(format!(
                    "Tempo ou expressão inválida para '{}'",
                    a.expr
                )));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub profile: Profile,
    pub program: Diagram,
    pub tags: Tags,
    pub wiring: Wiring,
    pub scenarios: Vec<Scenario>,
    #[serde(default)]
    pub active: usize,
    /// Field devices of a free project (`plant = "free"`); lessons have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<IoPanel>,
}

impl Project {
    pub fn from_scenario(scenario: Scenario, profile: Profile, program: Diagram) -> Self {
        Self {
            profile,
            program,
            tags: scenario.tags.clone(),
            wiring: scenario.wiring.clone(),
            scenarios: vec![scenario],
            active: 0,
            panel: None,
        }
    }

    /// Empty project for a free I/O panel, with no program and no devices yet.
    pub fn free(name: &str, profile_id: &str) -> Result<Self> {
        let profile = Profile::builtin(profile_id)?;
        let scenario = Scenario {
            name: name.into(),
            description: String::new(),
            profile: profile_id.into(),
            plant: FREE.into(),
            seed: 1,
            program: PathBuf::from("main.ld"),
            wiring: Wiring::new(),
            duration_ms: 60_000,
            scan_ms: default_scan(),
            step_ms: default_step(),
            tags: Tags::new(),
            retain: vec![],
            variation: Variation::default(),
            events: vec![],
            assertions: vec![],
        };
        let mut project = Self::from_scenario(scenario, profile, Diagram::default());
        project.panel = Some(IoPanel::default());
        Ok(project)
    }

    /// The virtual process this project runs against: a bundled plant or its own panel.
    pub fn engine(&self) -> Result<Engine> {
        let s = self.scenario()?;
        if s.plant == FREE {
            let panel = self.panel.as_ref().ok_or_else(|| {
                Error::Invalid("O projeto livre precisa de um painel de E/S".into())
            })?;
            Ok(Engine::free(panel, s.seed, s.step_ms, s.variation)?)
        } else {
            Ok(Engine::builtin(&s.plant, s.seed, s.step_ms, s.variation)?)
        }
    }
    pub fn scenario(&self) -> Result<&Scenario> {
        self.scenarios
            .get(self.active)
            .ok_or_else(|| Error::Invalid("O projeto precisa de um cenário ativo".into()))
    }
    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let source = read(path)?;
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ron"))
        {
            return Self::parse_ron(&source);
        }
        let dir = path.parent().unwrap_or_else(|| Path::new(""));
        let scenario = Scenario::parse(&source)?;
        let profile = if scenario.profile.ends_with(".toml") {
            Profile::load(dir.join(&scenario.profile))?
        } else {
            Profile::builtin(&scenario.profile)?
        };
        let source = read(&dir.join(&scenario.program))?;
        let program = Diagram::parse_for_profile(&source, &profile)?;
        Ok(Self::from_scenario(scenario, profile, program))
    }
    pub fn parse_ron(source: &str) -> Result<Self> {
        let project: Self = ron::from_str(source).map_err(|e| Error::Project(e.to_string()))?;
        project.profile.validate()?;
        project.scenario()?;
        if let Some(panel) = &project.panel {
            panel.validate()?;
        }
        for scenario in &project.scenarios {
            scenario.validate()?;
        }
        Ok(project)
    }
    pub fn to_ron(&self) -> Result<String> {
        ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default().new_line("\n"))
            .map_err(|e| Error::Project(e.to_string()))
    }
    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        save_text(path, &self.to_ron()?)
    }
}

/// Lessons are bundled so the GUI can start outside the source directory.
pub struct Lesson {
    pub id: &'static str,
    pub scenario: &'static str,
    pub ladder: &'static str,
}

impl Lesson {
    pub fn project(&self) -> Result<Project> {
        let scenario = Scenario::parse(self.scenario)?;
        let profile = Profile::builtin(&scenario.profile)?;
        let program = Diagram::parse_for_profile(self.ladder, &profile)?;
        Ok(Project::from_scenario(scenario, profile, program))
    }
}

macro_rules! lesson {
    ($id:literal,$program:literal) => {
        Lesson {
            id: $id,
            scenario: include_str!(concat!("../../../examples/scenarios/", $id, ".toml")),
            ladder: include_str!(concat!("../../../examples/programs/", $program, ".ld")),
        }
    };
    ($id:literal) => {
        lesson!($id, $id)
    };
}

pub const LESSONS: &[Lesson] = &[
    lesson!("motor"),
    lesson!("star_delta"),
    lesson!("panel"),
    lesson!("conveyor"),
    lesson!("traffic"),
    lesson!("tank"),
    lesson!("tank_pid"),
    lesson!("pneumatic"),
    lesson!("elevator"),
    lesson!("mixer"),
    lesson!("oven"),
    lesson!("gate"),
    lesson!("parking"),
    lesson!("diagnostic", "motor"),
    lesson!("pumps"),
    lesson!("filling"),
    lesson!("coldroom"),
];
