//! Online/offline project comparison.
//!
//! The engineering station keeps the offline project (`Project`) while the
//! PLC keeps the project last loaded into it (the machine project). This
//! module renders a deterministic, field-by-field diff between those two
//! views so the GUI and tooling can show what a download would change,
//! without serializing the whole project or depending on wall time.
use super::{AlarmConfig, Project, Recipe, Scenario};
use clp_ladder::pou::Pou;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Group of a project difference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProjectSection {
    Profile,
    Plant,
    Hardware,
    Wiring,
    Panel,
    Program,
    St,
    Pous,
    Tags,
    TagMeta,
    Udts,
    Recipes,
    Scenarios,
    Challenge,
    Alarms,
}

impl ProjectSection {
    pub const ALL: [Self; 15] = [
        Self::Profile,
        Self::Plant,
        Self::Hardware,
        Self::Wiring,
        Self::Panel,
        Self::Program,
        Self::St,
        Self::Pous,
        Self::Tags,
        Self::TagMeta,
        Self::Udts,
        Self::Recipes,
        Self::Scenarios,
        Self::Challenge,
        Self::Alarms,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Profile => "Perfil",
            Self::Plant => "Planta",
            Self::Hardware => "Hardware",
            Self::Wiring => "Fiação",
            Self::Panel => "Painel de E/S",
            Self::Program => "Programa",
            Self::St => "Texto Estruturado",
            Self::Pous => "POUs",
            Self::Tags => "Tags",
            Self::TagMeta => "Metadados",
            Self::Udts => "UDTs",
            Self::Recipes => "Receitas",
            Self::Scenarios => "Cenários",
            Self::Challenge => "Desafio",
            Self::Alarms => "Alarmes",
        }
    }
}

impl fmt::Display for ProjectSection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Direction of one difference from the machine project to the offline one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DiffKind {
    /// Present in the offline project only.
    Added,
    /// Present in the machine project only.
    Removed,
    /// Present in both with different content.
    Changed,
}

impl DiffKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Added => "adicionado",
            Self::Removed => "removido",
            Self::Changed => "alterado",
        }
    }
}

/// One line of the offline/online comparison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectDiffEntry {
    pub section: ProjectSection,
    pub kind: DiffKind,
    /// Stable identifier of the changed item (rung number, tag name, port...).
    pub item: String,
    /// Human-readable Brazilian Portuguese description.
    pub description: String,
}

impl fmt::Display for ProjectDiffEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.description)
    }
}

/// Differences the download would apply to the machine project.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectDiff {
    entries: Vec<ProjectDiffEntry>,
}

impl ProjectDiff {
    pub fn entries(&self) -> &[ProjectDiffEntry] {
        &self.entries
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn summary(&self) -> String {
        match self.entries.len() {
            0 => "Projeto idêntico ao do CLP".to_owned(),
            1 => "1 alteração em relação ao CLP".to_owned(),
            n => format!("{n} alterações em relação ao CLP"),
        }
    }
}

/// Compares the offline project with the project running in the PLC.
///
/// Entries are ordered deterministically by section and item name, and
/// describe what changes from the machine project to the offline project.
pub fn compare_projects(offline: &Project, machine: &Project) -> ProjectDiff {
    let mut entries = Vec::new();
    compare_profile(offline, machine, &mut entries);
    if let (Ok(old), Ok(new)) = (machine.scenario(), offline.scenario())
        && old.plant != new.plant
    {
        push(
            &mut entries,
            ProjectSection::Plant,
            DiffKind::Changed,
            "planta",
            format!("Planta: {} → {}", old.plant, new.plant),
        );
    }
    compare_hardware(offline, machine, &mut entries);
    compare_wiring(offline, machine, &mut entries);
    compare_panel(offline, machine, &mut entries);
    compare_program(offline, machine, &mut entries);
    compare_st(offline, machine, &mut entries);
    compare_pous(offline, machine, &mut entries);
    compare_tags(offline, machine, &mut entries);
    compare_tag_meta(offline, machine, &mut entries);
    compare_udts(offline, machine, &mut entries);
    compare_recipes(offline, machine, &mut entries);
    compare_scenarios(offline, machine, &mut entries);
    compare_challenge(offline, machine, &mut entries);
    compare_alarms(offline, machine, &mut entries);
    ProjectDiff { entries }
}

fn push(
    entries: &mut Vec<ProjectDiffEntry>,
    section: ProjectSection,
    kind: DiffKind,
    item: impl Into<String>,
    description: impl Into<String>,
) {
    entries.push(ProjectDiffEntry {
        section,
        kind,
        item: item.into(),
        description: description.into(),
    });
}

fn compare_profile(offline: &Project, machine: &Project, entries: &mut Vec<ProjectDiffEntry>) {
    if offline.profile == machine.profile {
        return;
    }
    let description = if offline.profile.name == machine.profile.name {
        format!("Perfil do CLP alterado ({})", offline.profile.name)
    } else {
        format!(
            "Perfil do CLP: {} → {}",
            machine.profile.name, offline.profile.name
        )
    };
    push(
        entries,
        ProjectSection::Profile,
        DiffKind::Changed,
        "perfil",
        description,
    );
}

fn compare_hardware(offline: &Project, machine: &Project, entries: &mut Vec<ProjectDiffEntry>) {
    match (&machine.hardware, &offline.hardware) {
        (None, Some(_)) => push(
            entries,
            ProjectSection::Hardware,
            DiffKind::Added,
            "hardware",
            "Configuração de hardware adicionada",
        ),
        (Some(_), None) => push(
            entries,
            ProjectSection::Hardware,
            DiffKind::Removed,
            "hardware",
            "Configuração de hardware removida",
        ),
        (Some(old), Some(new)) if old != new => {
            let before = entries.len();
            if old.rack != new.rack {
                let old_rack = if old.rack.is_empty() {
                    "sem nome"
                } else {
                    &old.rack
                };
                let new_rack = if new.rack.is_empty() {
                    "sem nome"
                } else {
                    &new.rack
                };
                push(
                    entries,
                    ProjectSection::Hardware,
                    DiffKind::Changed,
                    "rack",
                    format!("Rack: {old_rack} → {new_rack}"),
                );
            }
            let old_slots: BTreeMap<u8, _> = old
                .modules
                .iter()
                .map(|module| (module.slot, module))
                .collect();
            let new_slots: BTreeMap<u8, _> = new
                .modules
                .iter()
                .map(|module| (module.slot, module))
                .collect();
            let mut slots: Vec<u8> = old_slots.keys().chain(new_slots.keys()).copied().collect();
            slots.sort_unstable();
            slots.dedup();
            for slot in slots {
                match (old_slots.get(&slot), new_slots.get(&slot)) {
                    (None, Some(module)) => push(
                        entries,
                        ProjectSection::Hardware,
                        DiffKind::Added,
                        format!("slot {slot}"),
                        format!("Slot {slot}: módulo {} adicionado", module.model),
                    ),
                    (Some(module), None) => push(
                        entries,
                        ProjectSection::Hardware,
                        DiffKind::Removed,
                        format!("slot {slot}"),
                        format!("Slot {slot}: módulo {} removido", module.model),
                    ),
                    (Some(a), Some(b)) if a != b => {
                        let description = if a.model != b.model {
                            format!("Slot {slot}: módulo {} → {}", a.model, b.model)
                        } else {
                            format!("Slot {slot}: parâmetros do módulo {} alterados", a.model)
                        };
                        push(
                            entries,
                            ProjectSection::Hardware,
                            DiffKind::Changed,
                            format!("slot {slot}"),
                            description,
                        );
                    }
                    _ => {}
                }
            }
            if entries.len() == before {
                push(
                    entries,
                    ProjectSection::Hardware,
                    DiffKind::Changed,
                    "hardware",
                    "Configuração de hardware alterada",
                );
            }
        }
        _ => {}
    }
}

fn compare_wiring(offline: &Project, machine: &Project, entries: &mut Vec<ProjectDiffEntry>) {
    let ports: Vec<&String> = offline
        .wiring
        .keys()
        .chain(machine.wiring.keys())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    for port in ports {
        match (machine.wiring.get(port), offline.wiring.get(port)) {
            (None, Some(new)) => push(
                entries,
                ProjectSection::Wiring,
                DiffKind::Added,
                port.clone(),
                format!("Fiação da porta '{port}': '{new}' adicionada"),
            ),
            (Some(old), None) => push(
                entries,
                ProjectSection::Wiring,
                DiffKind::Removed,
                port.clone(),
                format!("Fiação da porta '{port}': '{old}' removida"),
            ),
            (Some(old), Some(new)) if old != new => push(
                entries,
                ProjectSection::Wiring,
                DiffKind::Changed,
                port.clone(),
                format!("Fiação da porta '{port}': '{old}' → '{new}'"),
            ),
            _ => {}
        }
    }
}

fn compare_panel(offline: &Project, machine: &Project, entries: &mut Vec<ProjectDiffEntry>) {
    match (&machine.panel, &offline.panel) {
        (None, Some(_)) => push(
            entries,
            ProjectSection::Panel,
            DiffKind::Added,
            "painel",
            "Painel de E/S adicionado",
        ),
        (Some(_), None) => push(
            entries,
            ProjectSection::Panel,
            DiffKind::Removed,
            "painel",
            "Painel de E/S removido",
        ),
        (Some(old), Some(new)) if old != new => push(
            entries,
            ProjectSection::Panel,
            DiffKind::Changed,
            "painel",
            "Painel de E/S alterado",
        ),
        _ => {}
    }
}

fn compare_program(offline: &Project, machine: &Project, entries: &mut Vec<ProjectDiffEntry>) {
    let old = &machine.program.rungs;
    let new = &offline.program.rungs;
    for index in 0..old.len().max(new.len()) {
        let rung = index + 1;
        match (old.get(index), new.get(index)) {
            (None, Some(_)) => push(
                entries,
                ProjectSection::Program,
                DiffKind::Added,
                format!("rede {rung}"),
                format!("Rede {rung} adicionada"),
            ),
            (Some(_), None) => push(
                entries,
                ProjectSection::Program,
                DiffKind::Removed,
                format!("rede {rung}"),
                format!("Rede {rung} removida"),
            ),
            (Some(a), Some(b)) if a != b => push(
                entries,
                ProjectSection::Program,
                DiffKind::Changed,
                format!("rede {rung}"),
                format!("Rede {rung} alterada"),
            ),
            _ => {}
        }
    }
}

fn compare_st(offline: &Project, machine: &Project, entries: &mut Vec<ProjectDiffEntry>) {
    let old = machine.st.as_deref().unwrap_or("").trim();
    let new = offline.st.as_deref().unwrap_or("").trim();
    if old == new {
        return;
    }
    let (kind, description) = if old.is_empty() {
        (DiffKind::Added, "Texto Estruturado adicionado")
    } else if new.is_empty() {
        (DiffKind::Removed, "Texto Estruturado removido")
    } else {
        (DiffKind::Changed, "Texto Estruturado alterado")
    };
    push(entries, ProjectSection::St, kind, "st", description);
}

fn pou_map(pous: &[Pou]) -> BTreeMap<String, &Pou> {
    pous.iter().map(|pou| (pou.name.clone(), pou)).collect()
}

fn compare_pous(offline: &Project, machine: &Project, entries: &mut Vec<ProjectDiffEntry>) {
    let old = pou_map(&machine.pous);
    let new = pou_map(&offline.pous);
    let mut names: Vec<&String> = old.keys().chain(new.keys()).collect();
    names.sort();
    names.dedup();
    for name in names {
        match (old.get(name), new.get(name)) {
            (None, Some(_)) => push(
                entries,
                ProjectSection::Pous,
                DiffKind::Added,
                name.clone(),
                format!("POU '{name}' adicionado"),
            ),
            (Some(_), None) => push(
                entries,
                ProjectSection::Pous,
                DiffKind::Removed,
                name.clone(),
                format!("POU '{name}' removido"),
            ),
            (Some(a), Some(b)) if a != b => push(
                entries,
                ProjectSection::Pous,
                DiffKind::Changed,
                name.clone(),
                format!("POU '{name}' alterado"),
            ),
            _ => {}
        }
    }
}

fn compare_tags(offline: &Project, machine: &Project, entries: &mut Vec<ProjectDiffEntry>) {
    let mut names: Vec<&String> = machine.tags.keys().chain(offline.tags.keys()).collect();
    names.sort();
    names.dedup();
    for name in names {
        match (machine.tags.get(name), offline.tags.get(name)) {
            (None, Some(new)) => push(
                entries,
                ProjectSection::Tags,
                DiffKind::Added,
                name.clone(),
                format!("Tag '{name}' adicionada: {new}"),
            ),
            (Some(old), None) => push(
                entries,
                ProjectSection::Tags,
                DiffKind::Removed,
                name.clone(),
                format!("Tag '{name}' removida: {old}"),
            ),
            (Some(old), Some(new)) if old != new => push(
                entries,
                ProjectSection::Tags,
                DiffKind::Changed,
                name.clone(),
                format!("Tag '{name}' alterada: {old} → {new}"),
            ),
            _ => {}
        }
    }
}

fn compare_tag_meta(offline: &Project, machine: &Project, entries: &mut Vec<ProjectDiffEntry>) {
    let mut names: Vec<&String> = machine
        .tag_meta
        .keys()
        .chain(offline.tag_meta.keys())
        .collect();
    names.sort();
    names.dedup();
    for name in names {
        match (machine.tag_meta.get(name), offline.tag_meta.get(name)) {
            (None, Some(_)) => push(
                entries,
                ProjectSection::TagMeta,
                DiffKind::Added,
                name.clone(),
                format!("Metadados da tag '{name}' adicionados"),
            ),
            (Some(_), None) => push(
                entries,
                ProjectSection::TagMeta,
                DiffKind::Removed,
                name.clone(),
                format!("Metadados da tag '{name}' removidos"),
            ),
            (Some(old), Some(new)) if old != new => push(
                entries,
                ProjectSection::TagMeta,
                DiffKind::Changed,
                name.clone(),
                format!("Metadados da tag '{name}' alterados"),
            ),
            _ => {}
        }
    }
}

fn compare_udts(offline: &Project, machine: &Project, entries: &mut Vec<ProjectDiffEntry>) {
    let mut names: Vec<&String> = machine.udts.keys().chain(offline.udts.keys()).collect();
    names.sort();
    names.dedup();
    for name in names {
        match (machine.udts.get(name), offline.udts.get(name)) {
            (None, Some(_)) => push(
                entries,
                ProjectSection::Udts,
                DiffKind::Added,
                name.clone(),
                format!("UDT '{name}' adicionado"),
            ),
            (Some(_), None) => push(
                entries,
                ProjectSection::Udts,
                DiffKind::Removed,
                name.clone(),
                format!("UDT '{name}' removido"),
            ),
            (Some(old), Some(new)) if old != new => push(
                entries,
                ProjectSection::Udts,
                DiffKind::Changed,
                name.clone(),
                format!("UDT '{name}' alterado"),
            ),
            _ => {}
        }
    }
}

fn recipe_map(recipes: &[Recipe]) -> BTreeMap<&str, &Recipe> {
    recipes
        .iter()
        .map(|recipe| (recipe.name.as_str(), recipe))
        .collect()
}

fn compare_recipes(offline: &Project, machine: &Project, entries: &mut Vec<ProjectDiffEntry>) {
    let old = recipe_map(&machine.recipes);
    let new = recipe_map(&offline.recipes);
    let mut names: Vec<&str> = old.keys().chain(new.keys()).copied().collect();
    names.sort();
    names.dedup();
    for name in names {
        match (old.get(name), new.get(name)) {
            (None, Some(_)) => push(
                entries,
                ProjectSection::Recipes,
                DiffKind::Added,
                name.to_owned(),
                format!("Receita '{name}' adicionada"),
            ),
            (Some(_), None) => push(
                entries,
                ProjectSection::Recipes,
                DiffKind::Removed,
                name.to_owned(),
                format!("Receita '{name}' removida"),
            ),
            (Some(a), Some(b)) if a != b => push(
                entries,
                ProjectSection::Recipes,
                DiffKind::Changed,
                name.to_owned(),
                format!("Receita '{name}' alterada"),
            ),
            _ => {}
        }
    }
}

fn scenario_map(scenarios: &[Scenario]) -> BTreeMap<(String, usize), &Scenario> {
    let mut occurrences: BTreeMap<&str, usize> = BTreeMap::new();
    let mut map = BTreeMap::new();
    for scenario in scenarios {
        let count = occurrences.entry(scenario.name.as_str()).or_insert(0);
        map.insert((scenario.name.clone(), *count), scenario);
        *count += 1;
    }
    map
}

fn scenario_keys(scenarios: &[Scenario]) -> Vec<(String, usize)> {
    let mut occurrences: BTreeMap<&str, usize> = BTreeMap::new();
    scenarios
        .iter()
        .map(|scenario| {
            let count = occurrences.entry(scenario.name.as_str()).or_insert(0);
            let key = (scenario.name.clone(), *count);
            *count += 1;
            key
        })
        .collect()
}

fn scenario_label(key: &(String, usize)) -> String {
    if key.1 == 0 {
        key.0.clone()
    } else {
        format!("{} ({})", key.0, key.1 + 1)
    }
}

fn active_scenario_key(project: &Project) -> Option<(String, usize)> {
    let keys = scenario_keys(&project.scenarios);
    keys.get(project.active).cloned()
}

fn compare_scenarios(offline: &Project, machine: &Project, entries: &mut Vec<ProjectDiffEntry>) {
    let old = scenario_map(&machine.scenarios);
    let new = scenario_map(&offline.scenarios);
    let mut keys: Vec<&(String, usize)> = old.keys().chain(new.keys()).collect();
    keys.sort();
    keys.dedup();
    for key in keys {
        let name = &key.0;
        match (old.get(key), new.get(key)) {
            (None, Some(_)) => push(
                entries,
                ProjectSection::Scenarios,
                DiffKind::Added,
                name.clone(),
                format!("Cenário '{name}' adicionado"),
            ),
            (Some(_), None) => push(
                entries,
                ProjectSection::Scenarios,
                DiffKind::Removed,
                name.clone(),
                format!("Cenário '{name}' removido"),
            ),
            (Some(a), Some(b)) if a != b => push(
                entries,
                ProjectSection::Scenarios,
                DiffKind::Changed,
                name.clone(),
                format!("Cenário '{name}' alterado"),
            ),
            _ => {}
        }
    }
    let old_order = scenario_keys(&machine.scenarios);
    let new_order = scenario_keys(&offline.scenarios);
    let old_set: BTreeSet<&(String, usize)> = old_order.iter().collect();
    let new_set: BTreeSet<&(String, usize)> = new_order.iter().collect();
    let common: BTreeSet<&(String, usize)> = old_set.intersection(&new_set).copied().collect();
    let old_common: Vec<&(String, usize)> = old_order
        .iter()
        .filter(|key| common.contains(key))
        .collect();
    let new_common: Vec<&(String, usize)> = new_order
        .iter()
        .filter(|key| common.contains(key))
        .collect();
    if old_common != new_common {
        let old_names = old_common
            .iter()
            .map(|key| scenario_label(key))
            .collect::<Vec<_>>()
            .join(", ");
        let new_names = new_common
            .iter()
            .map(|key| scenario_label(key))
            .collect::<Vec<_>>()
            .join(", ");
        push(
            entries,
            ProjectSection::Scenarios,
            DiffKind::Changed,
            "ordem dos cenários",
            format!("Ordem dos cenários alterada: {old_names} → {new_names}"),
        );
    }
    let old_active = active_scenario_key(machine);
    let new_active = active_scenario_key(offline);
    if old_active != new_active {
        let old_label = old_active
            .as_ref()
            .map_or_else(|| "nenhum".to_owned(), scenario_label);
        let new_label = new_active
            .as_ref()
            .map_or_else(|| "nenhum".to_owned(), scenario_label);
        push(
            entries,
            ProjectSection::Scenarios,
            DiffKind::Changed,
            "cenário ativo",
            format!("Cenário ativo: {old_label} → {new_label}"),
        );
    }
}

fn compare_alarms(offline: &Project, machine: &Project, entries: &mut Vec<ProjectDiffEntry>) {
    let old: BTreeMap<&str, &AlarmConfig> = machine
        .alarms
        .iter()
        .map(|alarm| (alarm.name.as_str(), alarm))
        .collect();
    let new: BTreeMap<&str, &AlarmConfig> = offline
        .alarms
        .iter()
        .map(|alarm| (alarm.name.as_str(), alarm))
        .collect();
    let names: BTreeSet<&str> = old.keys().chain(new.keys()).copied().collect();
    for name in names {
        match (old.get(name), new.get(name)) {
            (None, Some(_)) => push(
                entries,
                ProjectSection::Alarms,
                DiffKind::Added,
                name.to_owned(),
                format!("Alarme '{name}' adicionado"),
            ),
            (Some(_), None) => push(
                entries,
                ProjectSection::Alarms,
                DiffKind::Removed,
                name.to_owned(),
                format!("Alarme '{name}' removido"),
            ),
            (Some(a), Some(b)) if a != b => push(
                entries,
                ProjectSection::Alarms,
                DiffKind::Changed,
                name.to_owned(),
                format!("Alarme '{name}' alterado"),
            ),
            _ => {}
        }
    }
}

fn compare_challenge(offline: &Project, machine: &Project, entries: &mut Vec<ProjectDiffEntry>) {
    match (&machine.challenge, &offline.challenge) {
        (None, Some(new)) => push(
            entries,
            ProjectSection::Challenge,
            DiffKind::Added,
            "desafio",
            format!("Desafio vinculado adicionado: {new}"),
        ),
        (Some(old), None) => push(
            entries,
            ProjectSection::Challenge,
            DiffKind::Removed,
            "desafio",
            format!("Desafio vinculado removido: {old}"),
        ),
        (Some(old), Some(new)) if old != new => push(
            entries,
            ProjectSection::Challenge,
            DiffKind::Changed,
            "desafio",
            format!("Desafio vinculado: {old} → {new}"),
        ),
        _ => {}
    }
}
