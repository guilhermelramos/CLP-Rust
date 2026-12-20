//! Alarm objects: project definitions, runtime states, acknowledgment and history.
//!
//! Each alarm is a project-level object (`AlarmConfig`) tied to a boolean tag.
//! The [`AlarmRuntime`] owned by [`crate::Simulation`] samples those tags after
//! every scan and keeps a deterministic state machine per alarm:
//!
//! - a rising edge activates the alarm and marks it unacknowledged;
//! - acknowledging clears the pending flag but keeps it active while the
//!   condition persists;
//! - a condition that clears before acknowledgment leaves the alarm pending
//!   until someone acknowledges it;
//! - every activation, acknowledgment and clear is appended to a bounded
//!   history stamped with the virtual PLC clock.
use super::{Error, Project, Result};
use clp_core::{Address, Clock, DataType};
use clp_ladder::resolve_typed;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, VecDeque};
use std::fmt;

/// Maximum number of entries kept in the alarm history (oldest are evicted).
pub const ALARM_HISTORY_CAPACITY: usize = 256;

/// Severity of an alarm object, from low to critical.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum AlarmPriority {
    #[serde(alias = "baixa", alias = "low")]
    Low,
    #[default]
    #[serde(alias = "media", alias = "média", alias = "medium")]
    Medium,
    #[serde(alias = "alta", alias = "high")]
    High,
    #[serde(alias = "critica", alias = "crítica", alias = "critical")]
    Critical,
}

impl AlarmPriority {
    pub const ALL: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::Critical];

    /// Stable machine-readable identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Critical => "critical",
        }
    }

    /// Brazilian Portuguese label shown in the UI and messages.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Low => "Baixa",
            Self::Medium => "Média",
            Self::High => "Alta",
            Self::Critical => "Crítica",
        }
    }
}

impl fmt::Display for AlarmPriority {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Alarm object stored in the project: name, operator message, priority and the
/// boolean tag (symbol or profile address) that activates it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AlarmConfig {
    #[serde(alias = "nome")]
    pub name: String,
    #[serde(alias = "mensagem")]
    pub message: String,
    #[serde(default, alias = "prioridade")]
    pub priority: AlarmPriority,
    pub tag: String,
}

/// Current state of one configured alarm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlarmRow {
    pub name: String,
    pub message: String,
    pub priority: AlarmPriority,
    pub tag: String,
    /// The condition tag is currently true.
    pub active: bool,
    /// The alarm still needs an acknowledgment (while active or after clearing).
    pub unacknowledged: bool,
    /// Virtual time (ms) of the last activation.
    pub activated_at_ms: Option<u64>,
    /// Virtual time (ms) of the last acknowledgment.
    pub acknowledged_at_ms: Option<u64>,
}

impl AlarmRow {
    pub fn pending(&self) -> bool {
        self.active || self.unacknowledged
    }

    /// Short Brazilian Portuguese state label.
    pub fn state_label(&self) -> &'static str {
        match (self.active, self.unacknowledged) {
            (false, false) => "Normal",
            (true, true) => "Ativo",
            (true, false) => "Ativo · reconhecido",
            (false, true) => "Pendente · normalizado",
        }
    }
}

/// Kind of alarm lifecycle event recorded in the history.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AlarmEventKind {
    Activated,
    Acknowledged,
    Cleared,
}

impl AlarmEventKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Activated => "activated",
            Self::Acknowledged => "acknowledged",
            Self::Cleared => "cleared",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Activated => "Ativado",
            Self::Acknowledged => "Reconhecido",
            Self::Cleared => "Normalizado",
        }
    }
}

impl fmt::Display for AlarmEventKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// One entry of the alarm history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlarmEvent {
    pub alarm: String,
    pub message: String,
    pub priority: AlarmPriority,
    pub kind: AlarmEventKind,
    /// Virtual PLC clock when the event happened.
    pub clock: Clock,
}

impl AlarmEvent {
    /// Human-readable summary in Brazilian Portuguese.
    pub fn description(&self) -> String {
        format!(
            "{} · {} — {}: {}",
            self.kind.label(),
            self.priority.label(),
            self.alarm,
            self.message
        )
    }
}

/// Copy of the alarm rows and history published with runtime frames or read
/// directly by the GUI. History is ordered oldest first, newest last.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AlarmSnapshot {
    pub rows: Vec<AlarmRow>,
    pub history: Vec<AlarmEvent>,
    pub history_capacity: usize,
}

impl AlarmSnapshot {
    pub fn active_count(&self) -> usize {
        self.rows.iter().filter(|row| row.active).count()
    }

    pub fn unacknowledged_count(&self) -> usize {
        self.rows.iter().filter(|row| row.unacknowledged).count()
    }

    pub fn pending_count(&self) -> usize {
        self.rows.iter().filter(|row| row.pending()).count()
    }

    /// Highest priority among active or unacknowledged alarms.
    pub fn highest_pending(&self) -> Option<AlarmPriority> {
        self.rows
            .iter()
            .filter(|row| row.pending())
            .map(|row| row.priority)
            .max()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct AlarmCounts {
    pub active: usize,
    pub unacknowledged: usize,
    pub pending: usize,
    pub history: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct AlarmState {
    pub active: bool,
    pub unacknowledged: bool,
    pub history: usize,
}

impl AlarmState {
    pub fn pending(self) -> bool {
        self.active || self.unacknowledged
    }
}

/// Validates the alarm definitions without resolving tags against a profile.
pub(crate) fn validate_alarm_definitions(alarms: &[AlarmConfig]) -> Result<()> {
    let mut seen = BTreeSet::new();
    for alarm in alarms {
        let name = alarm.name.trim();
        if name.is_empty() {
            return Err(Error::Invalid("Alarme sem nome".into()));
        }
        if !seen.insert(name.to_owned()) {
            return Err(Error::Invalid(format!("Alarme duplicado: '{name}'")));
        }
        if alarm.message.trim().is_empty() {
            return Err(Error::Invalid(format!(
                "Alarme '{name}' sem mensagem para o operador"
            )));
        }
        if alarm.tag.trim().is_empty() {
            return Err(Error::Invalid(format!("Alarme '{name}' sem tag")));
        }
    }
    Ok(())
}

/// Resolves and validates every alarm definition of a project.
pub(crate) fn validate_alarms(project: &Project) -> Result<()> {
    validate_alarm_definitions(&project.alarms)?;
    let mut seen = BTreeSet::new();
    for alarm in &project.alarms {
        resolve_alarm(project, alarm, &mut seen)?;
    }
    Ok(())
}

fn resolve_alarm(
    project: &Project,
    alarm: &AlarmConfig,
    seen: &mut BTreeSet<String>,
) -> Result<Address> {
    let name = alarm.name.trim();
    if name.is_empty() {
        return Err(Error::Invalid("Alarme sem nome".into()));
    }
    if !seen.insert(name.to_owned()) {
        return Err(Error::Invalid(format!("Alarme duplicado: '{name}'")));
    }
    if alarm.message.trim().is_empty() {
        return Err(Error::Invalid(format!(
            "Alarme '{name}' sem mensagem para o operador"
        )));
    }
    let tag = alarm.tag.trim();
    if tag.is_empty() {
        return Err(Error::Invalid(format!("Alarme '{name}' sem tag")));
    }
    let address =
        resolve_typed(&project.profile, &project.tags, &project.udts, tag).map_err(|error| {
            Error::Invalid(format!("Alarme '{name}': tag '{tag}' inválida ({error})"))
        })?;
    if address.area.kind() != DataType::Bool {
        return Err(Error::Invalid(format!(
            "Alarme '{name}': tag '{tag}' não é booleana"
        )));
    }
    Ok(address)
}

#[derive(Debug, Clone)]
struct AlarmEntry {
    config: AlarmConfig,
    address: Address,
    /// Last sampled condition level.
    condition: bool,
    active: bool,
    unacknowledged: bool,
    activated_at_ms: Option<u64>,
    acknowledged_at_ms: Option<u64>,
}

impl AlarmEntry {
    fn event(&self, kind: AlarmEventKind, clock: Clock) -> AlarmEvent {
        AlarmEvent {
            alarm: self.config.name.clone(),
            message: self.config.message.clone(),
            priority: self.config.priority,
            kind,
            clock,
        }
    }

    fn row(&self) -> AlarmRow {
        AlarmRow {
            name: self.config.name.clone(),
            message: self.config.message.clone(),
            priority: self.config.priority,
            tag: self.config.tag.clone(),
            active: self.active,
            unacknowledged: self.unacknowledged,
            activated_at_ms: self.activated_at_ms,
            acknowledged_at_ms: self.acknowledged_at_ms,
        }
    }

    fn reset(&mut self) {
        self.condition = false;
        self.active = false;
        self.unacknowledged = false;
        self.activated_at_ms = None;
        self.acknowledged_at_ms = None;
    }
}

/// Runtime alarm manager stored beside the CPU diagnostic buffer.
#[derive(Debug, Clone)]
pub(crate) struct AlarmRuntime {
    entries: Vec<AlarmEntry>,
    history: VecDeque<AlarmEvent>,
    history_capacity: usize,
}

impl AlarmRuntime {
    pub(crate) fn new(project: &Project) -> Result<Self> {
        let mut seen = BTreeSet::new();
        let mut entries = Vec::with_capacity(project.alarms.len());
        for alarm in &project.alarms {
            let address = resolve_alarm(project, alarm, &mut seen)?;
            entries.push(AlarmEntry {
                config: alarm.clone(),
                address,
                condition: false,
                active: false,
                unacknowledged: false,
                activated_at_ms: None,
                acknowledged_at_ms: None,
            });
        }
        Ok(Self {
            entries,
            history: VecDeque::with_capacity(ALARM_HISTORY_CAPACITY),
            history_capacity: ALARM_HISTORY_CAPACITY,
        })
    }

    pub(crate) fn snapshot(&self) -> AlarmSnapshot {
        AlarmSnapshot {
            rows: self.entries.iter().map(AlarmEntry::row).collect(),
            history: self.history.iter().cloned().collect(),
            history_capacity: self.history_capacity,
        }
    }

    pub(crate) fn reset(&mut self) {
        for entry in &mut self.entries {
            entry.reset();
        }
    }

    pub(crate) fn counts(&self) -> AlarmCounts {
        AlarmCounts {
            active: self.entries.iter().filter(|entry| entry.active).count(),
            unacknowledged: self
                .entries
                .iter()
                .filter(|entry| entry.unacknowledged)
                .count(),
            pending: self
                .entries
                .iter()
                .filter(|entry| entry.active || entry.unacknowledged)
                .count(),
            history: self.history.len(),
        }
    }

    pub(crate) fn state(&self, name: &str) -> Result<AlarmState> {
        let name = name.trim();
        let entry = self
            .entries
            .iter()
            .find(|entry| entry.config.name.trim() == name)
            .ok_or_else(|| Error::Invalid(format!("Alarme '{name}' não existe")))?;
        Ok(AlarmState {
            active: entry.active,
            unacknowledged: entry.unacknowledged,
            history: self
                .history
                .iter()
                .filter(|event| event.alarm.trim() == name)
                .count(),
        })
    }

    pub(crate) fn clear_history(&mut self) {
        self.history.clear();
    }

    /// Revalidates the resolved tag bindings against a hot-swap candidate.
    /// The alarm list must match the running one and every tag must still
    /// resolve to the same boolean address; a moved, retyped or removed tag
    /// refuses the swap so the running manager never reads a stale address.
    pub(crate) fn validate_hot_swap(&self, project: &Project) -> Result<()> {
        let mut seen = BTreeSet::new();
        if project.alarms.len() != self.entries.len() {
            return Err(Error::Invalid(
                "Hot-swap não altera a lista de alarmes".into(),
            ));
        }
        for (entry, alarm) in self.entries.iter().zip(&project.alarms) {
            if alarm != &entry.config {
                return Err(Error::Invalid(
                    "Hot-swap não altera a lista de alarmes".into(),
                ));
            }
            let address = resolve_alarm(project, alarm, &mut seen)?;
            if address != entry.address {
                return Err(Error::Invalid(format!(
                    "Hot-swap não altera o endereço da tag '{}' usada pelo alarme '{}'",
                    alarm.tag.trim(),
                    alarm.name.trim()
                )));
            }
        }
        Ok(())
    }

    fn push_history(&mut self, event: AlarmEvent) {
        if self.history.len() >= self.history_capacity {
            self.history.pop_front();
        }
        self.history.push_back(event);
    }

    /// Samples every alarm tag after a scan and returns the new history events.
    pub(crate) fn evaluate(
        &mut self,
        read: impl Fn(Address) -> Option<bool>,
        clock: Clock,
    ) -> Vec<AlarmEvent> {
        let mut events = Vec::new();
        for entry in &mut self.entries {
            let condition = read(entry.address).unwrap_or(false);
            if condition == entry.condition {
                continue;
            }
            if condition {
                entry.condition = true;
                entry.active = true;
                entry.unacknowledged = true;
                entry.activated_at_ms = Some(clock.now_ms);
                entry.acknowledged_at_ms = None;
                events.push(entry.event(AlarmEventKind::Activated, clock));
            } else {
                entry.condition = false;
                entry.active = false;
                events.push(entry.event(AlarmEventKind::Cleared, clock));
            }
        }
        for event in &events {
            self.push_history(event.clone());
        }
        events
    }

    pub(crate) fn acknowledge(&mut self, name: &str, clock: Clock) -> Result<Option<AlarmEvent>> {
        let name = name.trim();
        let index = self
            .entries
            .iter()
            .position(|entry| entry.config.name.trim() == name)
            .ok_or_else(|| Error::Invalid(format!("Alarme '{name}' não existe")))?;
        if !self.entries[index].unacknowledged {
            return Ok(None);
        }
        let entry = &mut self.entries[index];
        entry.unacknowledged = false;
        entry.acknowledged_at_ms = Some(clock.now_ms);
        let event = entry.event(AlarmEventKind::Acknowledged, clock);
        self.push_history(event.clone());
        Ok(Some(event))
    }

    pub(crate) fn acknowledge_all(&mut self, clock: Clock) -> Vec<AlarmEvent> {
        let mut events = Vec::new();
        for entry in &mut self.entries {
            if !entry.unacknowledged {
                continue;
            }
            entry.unacknowledged = false;
            entry.acknowledged_at_ms = Some(clock.now_ms);
            events.push(entry.event(AlarmEventKind::Acknowledged, clock));
        }
        for event in &events {
            self.push_history(event.clone());
        }
        events
    }
}
