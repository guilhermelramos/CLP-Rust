//! One time base for the headless runner, programming exercises and live GUI.
mod alarms;
mod assertions;
pub mod cards;
pub mod challenge;
mod conversion;
pub mod diagnostics;
pub mod equipment;
pub mod features;
mod force_table;
pub mod grade;
mod hardware;
pub mod hunt;
pub mod lesson;
mod online;
mod panel;
pub mod pid_tune;
mod pou_diag;
pub mod progress;
mod recipes;
mod ron_error;
mod runner;
#[cfg(not(target_arch = "wasm32"))]
pub mod runtime;
mod schematic;
mod simulation;
mod storage;
pub mod tours;
use alarms::validate_alarms;
pub use alarms::{
    ALARM_HISTORY_CAPACITY, AlarmConfig, AlarmEvent, AlarmEventKind, AlarmPriority, AlarmRow,
    AlarmSnapshot,
};
use clp_core::{DataType, Value};
use clp_ladder::pou::validate_pous;
pub use clp_ladder::pou::{
    BoundVar, DbField, DbInstance, FbInstance, InstanceDbs, InterfaceDiagnostic, Pou, PouBindings,
    PouBody, PouCallArg, PouCallBlock, PouCallHost, PouDiagnostic, PouInterface, PouJob, PouKind,
    PouOrigin, PouSection, PouType, PouVar,
};
use clp_ladder::{Diagram, Tags};
pub use clp_plant::{
    ContactForm, FREE, FieldDevice, IoElement, IoKind, IoPanel, TerminalFault, TerminalStripState,
    TerminalView,
};
use clp_plant::{Direction, Engine, Fault, Interlock, Variation};
use clp_profiles::Profile;
pub use diagnostics::{
    CpuEvent, DiagnosticBuffer, DiagnosticClass, DiagnosticCode, DiagnosticOrigin,
    DiagnosticSnapshot,
};
pub use force_table::ForceEntry;
pub use hardware::{
    AnalogRange, ChannelConfig, HARDWARE_BACKPLANE_MA, HARDWARE_DEFAULT_FILTER_MS,
    HARDWARE_MAX_FILTER_MS, HARDWARE_SLOTS, HardwareChannel, HardwareConfig, HardwareMap,
    HardwareModule, HardwareSlot, MODULE_CATALOG, ModuleKind, ModuleSpec, module_spec,
};
pub use online::{DiffKind, ProjectDiff, ProjectDiffEntry, ProjectSection, compare_projects};
pub use recipes::{Recipe, RecipeChange};
pub use runner::*;
pub use schematic::{
    Device as ElectricalDevice, Electrical, Motor, Symbol as DeviceSymbol, control_rests_closed,
    electrical, schematic,
};
use serde::{Deserialize, Serialize};
pub use simulation::*;
use std::{
    collections::{BTreeMap, BTreeSet},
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
    #[error("Projeto .clpsim inválido: {0}")]
    Clpsim(String),
    #[error("Progresso inválido: {0}")]
    Progress(String),
    #[error(transparent)]
    Ladder(#[from] clp_ladder::Error),
    #[error("Texto Estruturado: {0}")]
    St(String),
    #[error(transparent)]
    Profile(#[from] clp_profiles::Error),
    #[error(transparent)]
    Plc(#[from] clp_core::Error),
    #[error(transparent)]
    Plant(#[from] clp_plant::Error),
    #[error(transparent)]
    Tune(#[from] clp_core::TuneError),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Version written in `.clpsim` project files and accepted by [`Project::parse_clpsim`].
/// Version 1 stored normally closed control events as electrical levels; version 2 stores the
/// device position (`true` = operated), version 3 adds plant parameter recipes, version 4 adds
/// alarm objects and version 5 adds the hardware rack configuration. Older versions are migrated on load.
pub const CLPSIM_FORMAT_VERSION: u32 = 5;
/// Legacy `.clpsim` format version accepted for automatic migration.
pub const CLPSIM_FORMAT_VERSION_V1: u32 = 1;
/// Version 2 (user POUs/ST) is accepted without migration and upgraded to version 5 on save.
pub const CLPSIM_FORMAT_VERSION_V2: u32 = 2;
/// Version 3 (plant parameter recipes) is accepted without migration and upgraded to version 5
/// on save.
pub const CLPSIM_FORMAT_VERSION_V3: u32 = 3;
/// Version 4 (alarm objects) is accepted without migration and upgraded to version 5 on save.
pub const CLPSIM_FORMAT_VERSION_V4: u32 = 4;
const CLPSIM_LEGACY_VERSION: u32 = 1;

/// Flips boolean `set` events that target normally closed field contacts. Legacy project files
/// (`.clpsim` version 1 and bare RON) store those events as the electrical level; current
/// projects store the device position. This conversion is its own inverse.
fn flip_normally_closed_controls(project: &mut Project) {
    let panel = project.panel.clone();
    let wiring = project.wiring.clone();
    let profile = project.profile.clone();
    let tags = project.tags.clone();
    let udts = project.udts.clone();
    for scenario in &mut project.scenarios {
        let engine = if scenario.plant == FREE {
            match &panel {
                Some(panel) => {
                    Engine::free(panel, scenario.seed, scenario.step_ms, scenario.variation)
                }
                None => continue,
            }
        } else {
            Engine::builtin(
                &scenario.plant,
                scenario.seed,
                scenario.step_ms,
                scenario.variation,
            )
        };
        let Ok(engine) = engine else { continue };
        let state = engine.terminal_state();
        let normally_closed: BTreeSet<String> = state
            .terminals
            .iter()
            .filter(|terminal| {
                terminal.direction == Direction::Control
                    && terminal.contact == ContactForm::NormallyClosed
            })
            .map(|terminal| terminal.port.clone())
            .collect();
        if normally_closed.is_empty() {
            continue;
        }
        let mut addresses = BTreeSet::new();
        for port in &normally_closed {
            let token = wiring.get(port).or_else(|| scenario.wiring.get(port));
            if let Some(token) = token
                && let Ok(address) = clp_ladder::resolve_typed(&profile, &tags, &udts, token)
            {
                addresses.insert(address);
            }
        }
        let ports: BTreeSet<String> = engine
            .ports()
            .iter()
            .map(|port| port.name.to_owned())
            .collect();
        for event in &mut scenario.events {
            if event.action != Action::Set {
                continue;
            }
            let Some(Scalar::Boolean(value)) = event.value else {
                continue;
            };
            let is_normally_closed = if normally_closed.contains(&event.target) {
                true
            } else if ports.contains(&event.target) {
                false
            } else {
                clp_ladder::resolve_typed(&profile, &tags, &udts, &event.target)
                    .is_ok_and(|address| addresses.contains(&address))
            };
            if is_normally_closed {
                event.value = Some(Scalar::Boolean(!value));
            }
        }
    }
}

#[derive(Serialize)]
struct ClpsimOut<'a> {
    format_version: u32,
    project: &'a Project,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClpsimIn {
    format_version: u32,
    project: Project,
}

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
    Ack,
    AckAll,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub at_ms: u64,
    pub action: Action,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub target: String,
    #[serde(default)]
    pub value: Option<Scalar>,
    #[serde(default)]
    pub fault: Option<Fault>,
}

impl Event {
    /// Checks the time and the fields required by the action against the scenario duration.
    pub fn validate(&self, duration_ms: u64) -> Result<()> {
        let needs_target = self.action != Action::AckAll;
        if self.action == Action::AckAll && !self.target.is_empty() {
            return Err(Error::Invalid(format!(
                "Evento ack_all em {} ms não aceita target '{}'",
                self.at_ms, self.target
            )));
        }
        if self.at_ms > duration_ms
            || (needs_target && self.target.trim().is_empty())
            || matches!(self.action, Action::Set | Action::Force) != self.value.is_some()
            || (self.action == Action::Fault) != self.fault.is_some()
        {
            return Err(Error::Invalid(format!(
                "Evento inválido em {} ms para '{}'",
                self.at_ms, self.target
            )));
        }
        Ok(())
    }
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
    /// Checks the kind, the time and the expression against the scenario duration.
    pub fn validate(&self, duration_ms: u64) -> Result<()> {
        if self.at_ms.is_none() != (self.kind == AssertionKind::Always)
            || self.at_ms.is_some_and(|t| t > duration_ms)
            || self.expr.trim().is_empty()
        {
            return Err(Error::Invalid(format!(
                "Tempo ou expressão inválida para '{}'",
                self.expr
            )));
        }
        Ok(())
    }

    /// Checks the expression syntax and names against a prepared simulation.
    pub fn validate_expression(&self, sim: &Simulation) -> Result<()> {
        assertions::Expr::parse(&self.expr, sim).map(|_| ())
    }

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
    #[serde(deserialize_with = "clp_ladder::unique::scenario_wiring")]
    pub wiring: Wiring,
    pub duration_ms: u64,
    #[serde(default = "default_scan")]
    pub scan_ms: u64,
    #[serde(default = "default_step")]
    pub step_ms: u64,
    #[serde(default, deserialize_with = "clp_ladder::unique::scenario_tags")]
    pub tags: Tags,
    #[serde(default)]
    pub retain: Vec<String>,
    #[serde(default)]
    pub variation: Variation,
    /// Hardware interlocks between output contactors: NC auxiliary contact of `series_nc` in
    /// series with the coil of `coil`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interlocks: Vec<Interlock>,
    #[serde(default)]
    pub events: Vec<Event>,
    #[serde(default)]
    pub assertions: Vec<Assertion>,
    /// Alarm definitions for standalone scenario files. When a scenario is
    /// loaded into a project these move to `Project.alarms`.
    #[serde(default, alias = "alarmes", skip_serializing_if = "Vec::is_empty")]
    pub alarms: Vec<AlarmConfig>,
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
        for rule in &self.interlocks {
            if rule.coil.trim().is_empty()
                || rule.series_nc.trim().is_empty()
                || rule.coil == rule.series_nc
            {
                return Err(Error::Invalid(
                    "Intertravamento por hardware inválido".into(),
                ));
            }
        }
        for e in &self.events {
            e.validate(self.duration_ms)?;
        }
        for a in &self.assertions {
            a.validate(self.duration_ms)?;
        }
        alarms::validate_alarm_definitions(&self.alarms)?;
        Ok(())
    }

    /// Serializes the scenario as a TOML file that [`Scenario::parse`] reads back.
    pub fn to_toml(&self) -> Result<String> {
        toml::to_string_pretty(self).map_err(|e| Error::Invalid(e.to_string()))
    }

    /// Checks the assertions' expressions against the project without running the whole scenario.
    pub fn validate_expressions(project: &Project) -> Result<()> {
        let scenario = project.scenario()?;
        scenario.validate()?;
        let sim = Simulation::new(project)?;
        for assertion in &scenario.assertions {
            assertion.validate_expression(&sim)?;
        }
        Ok(())
    }
}

/// Optional per-tag metadata stored in the project (initial value and comment).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TagMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
}

impl TagMeta {
    pub fn is_empty(&self) -> bool {
        self.initial.as_deref().is_none_or(|s| s.trim().is_empty())
            && self.comment.trim().is_empty()
    }
}

/// Parse a tag initial-value literal according to its target `DataType`.
pub fn parse_initial_value(raw: &str, kind: DataType) -> Result<Value> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(Error::Invalid("Valor inicial vazio".into()));
    }
    let fail = || {
        Error::Invalid(format!(
            "Valor inicial '{trimmed}' incompatível com {kind:?}"
        ))
    };
    if let Some(value) = clp_ladder::literal(trimmed) {
        if value.kind() == kind {
            return Ok(value);
        }
        match (value, kind) {
            (Value::Int(0), DataType::Bool) | (Value::DInt(0), DataType::Bool) => {
                return Ok(Value::Bool(false));
            }
            (Value::Int(1), DataType::Bool) | (Value::DInt(1), DataType::Bool) => {
                return Ok(Value::Bool(true));
            }
            (Value::Int(v), DataType::DInt) => return Ok(Value::DInt(i32::from(v))),
            (Value::Int(v), DataType::Real) => return Ok(Value::Real(f32::from(v))),
            (Value::Int(v), DataType::Time) if v >= 0 => return Ok(Value::Time(v as u64)),
            (Value::DInt(v), DataType::Int) => {
                return Ok(Value::Int(i16::try_from(v).map_err(|_| fail())?));
            }
            (Value::DInt(v), DataType::Real) => return Ok(Value::Real(v as f32)),
            (Value::DInt(v), DataType::Time) if v >= 0 => return Ok(Value::Time(v as u64)),
            _ => {}
        }
    }
    match kind {
        DataType::Bool => match trimmed.to_ascii_lowercase().as_str() {
            "true" | "1" | "on" => Ok(Value::Bool(true)),
            "false" | "0" | "off" => Ok(Value::Bool(false)),
            _ => Err(fail()),
        },
        DataType::Int => trimmed.parse::<i16>().map(Value::Int).map_err(|_| fail()),
        DataType::DInt => trimmed.parse::<i32>().map(Value::DInt).map_err(|_| fail()),
        DataType::Real => trimmed
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .map(Value::Real)
            .ok_or_else(fail),
        DataType::Time => trimmed.parse::<u64>().map(Value::Time).map_err(|_| fail()),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub profile: Profile,
    pub program: Diagram,
    /// User POUs (function blocks and functions) called from Main. Legacy
    /// `FB`/`USE` definitions inside `program` remain accepted unchanged.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pous: Vec<Pou>,
    /// Optional Structured Text source saved beside the Ladder program.
    /// Omitted when absent so legacy RON output keeps the same fields.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub st: Option<String>,
    #[serde(deserialize_with = "clp_ladder::unique::tags")]
    pub tags: Tags,
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "clp_ladder::unique::tag_meta"
    )]
    pub tag_meta: BTreeMap<String, TagMeta>,
    /// User-defined structured types, omitted from RON when empty.
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "clp_ladder::unique::udts"
    )]
    pub udts: clp_ladder::UdtDefs,
    #[serde(deserialize_with = "clp_ladder::unique::wiring")]
    pub wiring: Wiring,
    pub scenarios: Vec<Scenario>,
    #[serde(default)]
    pub active: usize,
    /// Field devices of a free project (`plant = "free"`); lessons have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<IoPanel>,
    /// Bundled challenge this project was started from, if any. Kept out of the scenario text so
    /// renaming the scenario does not unlink the challenge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub challenge: Option<String>,
    /// Named plant parameter recipes saved with the project.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recipes: Vec<Recipe>,
    /// Alarm objects shown in the alarm panel: name, operator message,
    /// priority and the boolean tag that activates each one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alarms: Vec<AlarmConfig>,
    /// Optional hardware rack configuration (slots, modules and channel parameters).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hardware: Option<HardwareConfig>,
}

impl Project {
    pub fn from_scenario(mut scenario: Scenario, profile: Profile, program: Diagram) -> Self {
        let alarms = std::mem::take(&mut scenario.alarms);
        Self {
            profile,
            program,
            pous: Vec::new(),
            st: None,
            tags: scenario.tags.clone(),
            tag_meta: BTreeMap::new(),
            udts: BTreeMap::new(),
            wiring: scenario.wiring.clone(),
            scenarios: vec![scenario],
            active: 0,
            panel: None,
            challenge: None,
            recipes: Vec::new(),
            alarms,
            hardware: None,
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
            interlocks: vec![],
            events: vec![],
            assertions: vec![],
            alarms: vec![],
        };
        let mut project = Self::from_scenario(scenario, profile, Diagram::default());
        project.panel = Some(IoPanel::default());
        Ok(project)
    }

    /// Unified POU view for tools/tree UI: `PROGRAM Main` built from the
    /// project's `program`/`st` fields followed by the user POUs in `pous`.
    /// Legacy projects with both Ladder and ST in Main expose the ST body as
    /// an extra `Main_ST` entry so nothing is hidden.
    pub fn all_pous(&self) -> Vec<Pou> {
        let has_st = self
            .st
            .as_deref()
            .is_some_and(|source| !source.trim().is_empty());
        let mut out = Vec::new();
        if self.program.rungs.is_empty() && has_st {
            out.push(Pou::program(
                "Main",
                PouBody::St(self.st.clone().unwrap_or_default()),
            ));
        } else {
            out.push(Pou::program("Main", PouBody::Ladder(self.program.clone())));
            if has_st {
                out.push(Pou::new(
                    "Main_ST",
                    PouKind::Program,
                    PouBody::St(self.st.clone().unwrap_or_default()),
                ));
            }
        }
        out.extend(self.pous.iter().cloned());
        out
    }

    /// Creates the virtual process this project runs against: a bundled plant or its own panel.
    pub fn engine(&self) -> Result<Engine> {
        let s = self.scenario()?;
        let mut engine = if s.plant == FREE {
            let panel = self.panel.as_ref().ok_or_else(|| {
                Error::Invalid("O projeto livre precisa de um painel de E/S".into())
            })?;
            Engine::free(panel, s.seed, s.step_ms, s.variation)?
        } else {
            Engine::builtin(&s.plant, s.seed, s.step_ms, s.variation)?
        };
        for rule in &s.interlocks {
            engine.add_interlock(&rule.coil, &rule.series_nc)?;
        }
        Ok(engine)
    }
    pub fn scenario(&self) -> Result<&Scenario> {
        self.scenarios.get(self.active).ok_or_else(|| {
            if self.scenarios.is_empty() {
                Error::Invalid("O projeto não tem nenhum cenário".into())
            } else {
                Error::Invalid(format!(
                    "O cenário ativo {} não existe (há {} cenários)",
                    self.active,
                    self.scenarios.len()
                ))
            }
        })
    }
    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let source = read(path)?;
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("clpsim"))
        {
            return Self::parse_clpsim(&source);
        }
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
    /// Reads a bare RON project (the legacy format). Its normally closed control events store
    /// the electrical level, so they are migrated to device positions on load.
    pub fn parse_ron(source: &str) -> Result<Self> {
        let mut project: Self =
            ron::from_str(source).map_err(|e| Error::Project(ron_error::describe(source, &e)))?;
        flip_normally_closed_controls(&mut project);
        project.validate()
    }

    /// Reads a versioned `.clpsim` project. Files without `format_version` are
    /// accepted as legacy RON projects, so renaming or opening an older example
    /// migrates it in memory without losing fields.
    pub fn parse_clpsim(source: &str) -> Result<Self> {
        let value: ron::Value =
            ron::from_str(source).map_err(|e| Error::Clpsim(ron_error::describe(source, &e)))?;
        let ron::Value::Map(map) = &value else {
            return Err(Error::Clpsim(
                "era esperada uma estrutura com 'format_version' e 'project'".into(),
            ));
        };
        let key = ron::Value::String("format_version".into());
        let Some(raw_version) = map.get(&key) else {
            return Self::parse_ron(source).map_err(|error| match error {
                Error::Project(message) => Error::Clpsim(format!(
                    "o arquivo não tem 'format_version' nem é um projeto RON antigo válido ({message})"
                )),
                other => other,
            });
        };
        let version: u32 = raw_version.clone().into_rust().map_err(|_| {
            Error::Clpsim(format!(
                "campo 'format_version' inválido: esperado um número inteiro positivo (versão atual {CLPSIM_FORMAT_VERSION})"
            ))
        })?;
        if version > CLPSIM_FORMAT_VERSION {
            return Err(Error::Clpsim(format!(
                "format_version {version} é mais novo que o suportado (versão atual {CLPSIM_FORMAT_VERSION}); atualize o clpsim para abrir este projeto"
            )));
        }
        if !(CLPSIM_FORMAT_VERSION_V1..=CLPSIM_FORMAT_VERSION).contains(&version) {
            return Err(Error::Clpsim(format!(
                "format_version {version} não é suportado (versão atual {CLPSIM_FORMAT_VERSION})"
            )));
        }
        let file: ClpsimIn =
            ron::from_str(source).map_err(|e| Error::Clpsim(ron_error::describe(source, &e)))?;
        let ClpsimIn {
            format_version,
            mut project,
        } = file;
        if format_version != version {
            return Err(Error::Clpsim(format!(
                "format_version {format_version} não confere com a versão lida ({version})"
            )));
        }
        if version == CLPSIM_LEGACY_VERSION {
            flip_normally_closed_controls(&mut project);
        }
        project.validate()
    }

    fn validate(self) -> Result<Self> {
        self.profile.validate()?;
        clp_ladder::validate_udts(&self.profile, &self.udts)?;
        validate_pous(&self.pous, &self.profile)?;
        self.validate_recipes()?;
        validate_alarms(&self)?;
        self.validate_hardware()?;
        let plant = self.scenario()?.plant.clone();
        match (&self.panel, plant == FREE) {
            (Some(_), false) => {
                return Err(Error::Invalid(format!(
                    "O projeto usa a planta pronta '{plant}', que não tem painel de E/S livre; \
                     remova o painel ou troque a planta para 'free'"
                )));
            }
            (None, true) => {
                return Err(Error::Invalid(
                    "O projeto livre precisa de um painel de E/S".into(),
                ));
            }
            _ => {}
        }
        if let Some(panel) = &self.panel {
            panel.validate()?;
        }
        for scenario in &self.scenarios {
            scenario.validate()?;
        }
        Ok(self)
    }

    /// Serializes bare RON with the legacy electrical-level encoding for normally closed
    /// control events, so older readers of the RON format keep the same meaning.
    pub fn to_ron(&self) -> Result<String> {
        let mut legacy = self.clone();
        flip_normally_closed_controls(&mut legacy);
        ron::ser::to_string_pretty(&legacy, ron::ser::PrettyConfig::default().new_line("\n"))
            .map_err(|e| Error::Project(e.to_string()))
    }

    /// Serializes the single versioned `.clpsim` project file.
    pub fn to_clpsim(&self) -> Result<String> {
        ron::ser::to_string_pretty(
            &ClpsimOut {
                format_version: CLPSIM_FORMAT_VERSION,
                project: self,
            },
            ron::ser::PrettyConfig::default().new_line("\n"),
        )
        .map_err(|e| Error::Clpsim(e.to_string()))
    }

    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        let path = path.as_ref();
        let text = if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ron"))
        {
            self.to_ron()?
        } else {
            self.to_clpsim()?
        };
        save_text(path, &text)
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
    lesson!("bornes_emergencia"),
    lesson!("alarmes", "panel"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use clp_core::ProcessImage;

    #[test]
    fn tag_meta_roundtrips_applies_initials_and_keeps_legacy_ron_compatible() -> Result<()> {
        let mut project = LESSONS[0].project()?;
        let legacy_ron = project.to_ron()?;
        assert!(
            !legacy_ron.contains("tag_meta"),
            "unmodified lessons must omit empty tag_meta for clean RON output"
        );
        let parsed_legacy = Project::parse_ron(&legacy_ron)?;
        assert!(parsed_legacy.tag_meta.is_empty());

        // Add tags with initial values and comments across BOOL, INT, TIME.
        project.tags.insert("AUX_RUN".into(), "M0.7".into());
        project.tag_meta.insert(
            "AUX_RUN".into(),
            TagMeta {
                initial: Some("TRUE".into()),
                comment: "Selo auxiliar inicial".into(),
            },
        );
        project.tags.insert("META_QTD".into(), "MW2".into());
        project.tag_meta.insert(
            "META_QTD".into(),
            TagMeta {
                initial: Some("42".into()),
                comment: "Meta de produção".into(),
            },
        );
        project.tags.insert("BASE_T".into(), "MT1".into());
        project.tag_meta.insert(
            "BASE_T".into(),
            TagMeta {
                initial: Some("T#2s".into()),
                comment: "Tempo base".into(),
            },
        );

        let ron = project.to_ron()?;
        let reloaded = Project::parse_ron(&ron)?;
        assert_eq!(reloaded.tag_meta, project.tag_meta);

        // Converting profile preserves tag_meta.
        for target_profile in ["iec", "slc", "mitsubishi", "clic"] {
            let converted = reloaded.converted(Profile::builtin(target_profile)?)?;
            assert_eq!(converted.tag_meta, reloaded.tag_meta);
        }

        // Simulation initializes memory cells from tag_meta and reapplies on cold restart.
        let mut with_retain = reloaded.clone();
        with_retain.scenarios[0].retain.push("META_QTD".into());
        let mut sim = Simulation::new(&with_retain)?;
        let aux_addr = clp_ladder::resolve(&reloaded.profile, &reloaded.tags, "AUX_RUN")?;
        let qty_addr = clp_ladder::resolve(&reloaded.profile, &reloaded.tags, "META_QTD")?;
        let time_addr = clp_ladder::resolve(&reloaded.profile, &reloaded.tags, "BASE_T")?;
        assert_eq!(sim.plc.memory.read(aux_addr)?, Value::Bool(true));
        assert_eq!(sim.plc.memory.read(qty_addr)?, Value::Int(42));
        assert_eq!(sim.plc.memory.read(time_addr)?, Value::Time(2000));

        // Mutate memory, test warm vs cold restart with retained META_QTD.
        sim.plc.memory.write(aux_addr, Value::Bool(false))?;
        sim.plc.memory.write(qty_addr, Value::Int(99))?;
        sim.restart(false)?;
        assert_eq!(sim.plc.memory.read(aux_addr)?, Value::Bool(true));
        assert_eq!(sim.plc.memory.read(qty_addr)?, Value::Int(99));

        sim.restart(true)?;
        assert_eq!(sim.plc.memory.read(aux_addr)?, Value::Bool(true));
        assert_eq!(sim.plc.memory.read(qty_addr)?, Value::Int(42));
        assert_eq!(sim.plc.memory.read(time_addr)?, Value::Time(2000));

        // Invalid initial value is rejected clearly.
        assert!(parse_initial_value("nao_e_numero", DataType::Int).is_err());
        let mut bad = reloaded.clone();
        bad.tags.insert("SYS_BIT".into(), "$ALWAYS_ON".into());
        bad.tag_meta.insert(
            "SYS_BIT".into(),
            TagMeta {
                initial: Some("TRUE".into()),
                comment: String::new(),
            },
        );
        assert!(Simulation::new(&bad).is_err());
        Ok(())
    }
}
