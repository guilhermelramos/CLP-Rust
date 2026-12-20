//! Hardware rack configuration: module catalog, slots, channel parameters and addressing.
//!
//! A project may optionally describe its physical I/O rack. Each module occupies a
//! slot (1..=8), has a fixed number of channels and draws current from the backplane.
//! Channels are addressed sequentially per area in slot order, using the active
//! profile's address syntax. Without a configuration, the profile's full memory
//! limits remain available as before.
use crate::{Error, Project, Result};
use clp_core::{Address, Area};
use clp_ladder::resolve_typed;
use clp_profiles::Profile;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;

/// Number of signal-module slots in the didactic rack (slots are 1-based).
pub const HARDWARE_SLOTS: u8 = 8;
/// Backplane current budget shared by all installed modules, in milliamps.
pub const HARDWARE_BACKPLANE_MA: u16 = 800;
/// Default digital-input filter when a module or channel does not override it.
pub const HARDWARE_DEFAULT_FILTER_MS: u16 = 3;
/// Largest accepted digital-input filter, in milliseconds.
pub const HARDWARE_MAX_FILTER_MS: u16 = 100;

/// Physical signal direction of a module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ModuleKind {
    DigitalInput,
    DigitalOutput,
    AnalogInput,
    AnalogOutput,
}

impl ModuleKind {
    pub const fn area(self) -> Area {
        match self {
            Self::DigitalInput => Area::Input,
            Self::DigitalOutput => Area::Output,
            Self::AnalogInput => Area::AnalogInput,
            Self::AnalogOutput => Area::AnalogOutput,
        }
    }
}

/// Electrical range of an analog channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum AnalogRange {
    #[serde(rename = "voltage_0_10")]
    Voltage0To10,
    #[serde(rename = "current_4_20")]
    Current4To20,
    #[serde(rename = "current_0_20")]
    Current0To20,
}

impl AnalogRange {
    pub const ALL: [Self; 3] = [Self::Voltage0To10, Self::Current4To20, Self::Current0To20];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Voltage0To10 => "0-10v",
            Self::Current4To20 => "4-20ma",
            Self::Current0To20 => "0-20ma",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Voltage0To10 => "0-10 V",
            Self::Current4To20 => "4-20 mA",
            Self::Current0To20 => "0-20 mA",
        }
    }
}

impl FromStr for AnalogRange {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        let normalized: String = text
            .trim()
            .to_ascii_lowercase()
            .chars()
            .filter(|c| !matches!(c, ' ' | '_'))
            .collect();
        match normalized.as_str() {
            "0-10v" => Ok(Self::Voltage0To10),
            "4-20ma" => Ok(Self::Current4To20),
            "0-20ma" => Ok(Self::Current0To20),
            _ => Err(Error::Invalid(format!(
                "Faixa analógica inválida '{text}'; use 0-10v, 4-20ma ou 0-20ma"
            ))),
        }
    }
}

/// Catalog entry of one I/O module model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModuleSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub kind: ModuleKind,
    pub points: u8,
    pub backplane_ma: u16,
}

impl ModuleSpec {
    pub const fn supports_filter(self) -> bool {
        matches!(self.kind, ModuleKind::DigitalInput)
    }

    pub const fn supports_range(self) -> bool {
        matches!(
            self.kind,
            ModuleKind::AnalogInput | ModuleKind::AnalogOutput
        )
    }

    pub const fn default_filter_ms(self) -> Option<u16> {
        if self.supports_filter() {
            Some(HARDWARE_DEFAULT_FILTER_MS)
        } else {
            None
        }
    }

    pub fn default_range(self) -> Option<AnalogRange> {
        self.supports_range().then_some(AnalogRange::Voltage0To10)
    }

    pub fn ranges(self) -> &'static [AnalogRange] {
        if self.supports_range() {
            &AnalogRange::ALL
        } else {
            &[]
        }
    }
}

/// Available module models, from smallest digital modules to analog modules.
pub const MODULE_CATALOG: &[ModuleSpec] = &[
    ModuleSpec {
        id: "di8",
        name: "8 entradas digitais",
        kind: ModuleKind::DigitalInput,
        points: 8,
        backplane_ma: 60,
    },
    ModuleSpec {
        id: "di16",
        name: "16 entradas digitais",
        kind: ModuleKind::DigitalInput,
        points: 16,
        backplane_ma: 90,
    },
    ModuleSpec {
        id: "do4",
        name: "4 saídas digitais",
        kind: ModuleKind::DigitalOutput,
        points: 4,
        backplane_ma: 80,
    },
    ModuleSpec {
        id: "do8",
        name: "8 saídas digitais",
        kind: ModuleKind::DigitalOutput,
        points: 8,
        backplane_ma: 120,
    },
    ModuleSpec {
        id: "ai2",
        name: "2 entradas analógicas",
        kind: ModuleKind::AnalogInput,
        points: 2,
        backplane_ma: 110,
    },
    ModuleSpec {
        id: "ai4",
        name: "4 entradas analógicas",
        kind: ModuleKind::AnalogInput,
        points: 4,
        backplane_ma: 150,
    },
    ModuleSpec {
        id: "ao4",
        name: "4 saídas analógicas",
        kind: ModuleKind::AnalogOutput,
        points: 4,
        backplane_ma: 160,
    },
];

/// Looks up a catalog model by its lowercase identifier (`di8`, `ai4`, ...).
pub fn module_spec(model: &str) -> Option<&'static ModuleSpec> {
    MODULE_CATALOG.iter().find(|spec| spec.id == model)
}

/// Per-channel parameter overrides. Omitted fields use the module defaults.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChannelConfig {
    /// 1-based channel number inside the module.
    pub channel: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter_ms: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<AnalogRange>,
}

impl ChannelConfig {
    pub const fn new(channel: u8) -> Self {
        Self {
            channel,
            filter_ms: None,
            range: None,
        }
    }

    pub const fn with_filter(mut self, filter_ms: u16) -> Self {
        self.filter_ms = Some(filter_ms);
        self
    }

    pub const fn with_range(mut self, range: AnalogRange) -> Self {
        self.range = Some(range);
        self
    }
}

/// One module installed in a rack slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HardwareModule {
    /// 1-based rack slot (`1..=8`).
    pub slot: u8,
    /// Catalog model identifier (`di8`, `do4`, `ai4`, ...).
    pub model: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub channels: Vec<ChannelConfig>,
}

impl HardwareModule {
    pub fn new(slot: u8, model: impl Into<String>) -> Self {
        Self {
            slot,
            model: model.into(),
            channels: Vec::new(),
        }
    }

    fn channel_mut(&mut self, channel: u8) -> &mut ChannelConfig {
        if let Some(position) = self
            .channels
            .iter()
            .position(|config| config.channel == channel)
        {
            return &mut self.channels[position];
        }
        self.channels.push(ChannelConfig::new(channel));
        let last = self.channels.len() - 1;
        &mut self.channels[last]
    }

    /// Mutable channel override, inserted with default parameters when absent.
    pub fn channel_config_mut(&mut self, channel: u8) -> &mut ChannelConfig {
        self.channel_mut(channel)
    }

    pub fn with_filter(mut self, channel: u8, filter_ms: u16) -> Self {
        self.channel_mut(channel).filter_ms = Some(filter_ms);
        self
    }

    pub fn with_range(mut self, channel: u8, range: AnalogRange) -> Self {
        self.channel_mut(channel).range = Some(range);
        self
    }

    pub fn with_channel(mut self, config: ChannelConfig) -> Self {
        if let Some(position) = self
            .channels
            .iter()
            .position(|existing| existing.channel == config.channel)
        {
            self.channels[position] = config;
        } else {
            self.channels.push(config);
        }
        self
    }
}

/// Rack configuration saved with the project. Omitted from the file when absent.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HardwareConfig {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rack: String,
    pub modules: Vec<HardwareModule>,
}

impl HardwareConfig {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_rack(mut self, rack: impl Into<String>) -> Self {
        self.rack = rack.into();
        self
    }

    pub fn with_module(mut self, module: HardwareModule) -> Self {
        self.modules.push(module);
        self
    }

    /// Validates the rack against `profile` and resolves slots and channel addresses.
    pub fn validate(&self, profile: &Profile) -> Result<HardwareMap> {
        if self.rack.len() > 80
            || self.rack.trim() != self.rack
            || self.rack.chars().any(char::is_control)
        {
            return Err(Error::Invalid(
                "Nome do rack inválido: use até 80 caracteres sem controles nem espaços nas pontas"
                    .into(),
            ));
        }
        if self.modules.is_empty() {
            return Err(Error::Invalid(
                "A configuração de hardware precisa de pelo menos um módulo".into(),
            ));
        }
        if self.modules.len() > usize::from(HARDWARE_SLOTS) {
            return Err(Error::Invalid(format!(
                "O rack aceita até {HARDWARE_SLOTS} módulos"
            )));
        }
        let mut sorted: Vec<&HardwareModule> = self.modules.iter().collect();
        sorted.sort_by_key(|module| module.slot);
        let mut seen_slots = BTreeSet::new();
        let mut total_ma: u32 = 0;
        let mut next_index: BTreeMap<Area, usize> = BTreeMap::new();
        let mut slots = Vec::with_capacity(sorted.len());
        for module in sorted {
            if !(1..=HARDWARE_SLOTS).contains(&module.slot) {
                return Err(Error::Invalid(format!(
                    "Slot {} inválido: use de 1 a {HARDWARE_SLOTS}",
                    module.slot
                )));
            }
            if !seen_slots.insert(module.slot) {
                return Err(Error::Invalid(format!(
                    "O slot {} aparece mais de uma vez",
                    module.slot
                )));
            }
            let spec = module_spec(&module.model).ok_or_else(|| {
                let catalog = MODULE_CATALOG
                    .iter()
                    .map(|item| item.id)
                    .collect::<Vec<_>>()
                    .join(", ");
                Error::Invalid(format!(
                    "Slot {}: modelo de módulo desconhecido '{}' (disponíveis: {catalog})",
                    module.slot, module.model
                ))
            })?;
            total_ma = total_ma.saturating_add(u32::from(spec.backplane_ma));
            if total_ma > u32::from(HARDWARE_BACKPLANE_MA) {
                return Err(Error::Invalid(format!(
                    "Consumo do rack {total_ma} mA excede o limite de {HARDWARE_BACKPLANE_MA} mA"
                )));
            }
            let area = spec.kind.area();
            let base_index = next_index.get(&area).copied().unwrap_or(0);
            let end_index = base_index + usize::from(spec.points);
            let profile_capacity = profile.memory.count(area);
            if end_index > profile_capacity {
                return Err(Error::Invalid(format!(
                    "Slot {}: o módulo {} leva {} para {end_index} {}, acima dos {profile_capacity} do perfil {}",
                    module.slot,
                    spec.id,
                    spec.name,
                    io_area_label(area),
                    profile.name
                )));
            }
            let mut overrides: BTreeMap<u8, &ChannelConfig> = BTreeMap::new();
            for config in &module.channels {
                if config.channel == 0 || config.channel > spec.points {
                    return Err(Error::Invalid(format!(
                        "Slot {}: canal {} fora do módulo {} (canais 1 a {})",
                        module.slot, config.channel, spec.id, spec.points
                    )));
                }
                if overrides.insert(config.channel, config).is_some() {
                    return Err(Error::Invalid(format!(
                        "Slot {}: canal {} aparece mais de uma vez",
                        module.slot, config.channel
                    )));
                }
                if let Some(filter_ms) = config.filter_ms {
                    if !spec.supports_filter() {
                        return Err(Error::Invalid(format!(
                            "Slot {}: filtro digital só se aplica a entradas digitais (canal {})",
                            module.slot, config.channel
                        )));
                    }
                    if !(1..=HARDWARE_MAX_FILTER_MS).contains(&filter_ms) {
                        return Err(Error::Invalid(format!(
                            "Slot {}: filtro do canal {} deve ficar entre 1 e {HARDWARE_MAX_FILTER_MS} ms",
                            module.slot, config.channel
                        )));
                    }
                }
                if let Some(range) = config.range {
                    if !spec.supports_range() {
                        return Err(Error::Invalid(format!(
                            "Slot {}: faixa analógica só se aplica a canais analógicos (canal {})",
                            module.slot, config.channel
                        )));
                    }
                    if !spec.ranges().contains(&range) {
                        return Err(Error::Invalid(format!(
                            "Slot {}: faixa {} não é suportada pelo módulo {}",
                            module.slot,
                            range.label(),
                            spec.id
                        )));
                    }
                }
            }
            let mut channels = Vec::with_capacity(usize::from(spec.points));
            for channel in 1..=spec.points {
                let config = overrides.get(&channel).copied();
                let filter_ms = if spec.supports_filter() {
                    let value = config
                        .and_then(|item| item.filter_ms)
                        .or_else(|| spec.default_filter_ms())
                        .unwrap_or(HARDWARE_DEFAULT_FILTER_MS);
                    Some(value)
                } else {
                    None
                };
                let range = if spec.supports_range() {
                    let value = config
                        .and_then(|item| item.range)
                        .or_else(|| spec.default_range())
                        .unwrap_or(AnalogRange::Voltage0To10);
                    Some(value)
                } else {
                    None
                };
                let address = Address::new(area, base_index + usize::from(channel - 1));
                channels.push(HardwareChannel {
                    slot: module.slot,
                    channel,
                    address,
                    token: profile.format(address),
                    filter_ms,
                    range,
                });
            }
            next_index.insert(area, end_index);
            slots.push(HardwareSlot {
                slot: module.slot,
                model: spec.id.to_owned(),
                name: spec.name,
                kind: spec.kind,
                points: spec.points,
                backplane_ma: spec.backplane_ma,
                base_index,
                channels,
            });
        }
        Ok(HardwareMap {
            rack: self.rack.clone(),
            total_ma: u16::try_from(total_ma).unwrap_or(HARDWARE_BACKPLANE_MA),
            slots,
        })
    }
}

/// One resolved channel with its profile address and effective parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HardwareChannel {
    pub slot: u8,
    pub channel: u8,
    pub address: Address,
    /// Address in the active profile's syntax (for example `I0.0` or `X0`).
    pub token: String,
    /// Effective digital-input filter in milliseconds.
    pub filter_ms: Option<u16>,
    /// Effective analog range.
    pub range: Option<AnalogRange>,
}

/// One resolved module slot with all channels in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HardwareSlot {
    pub slot: u8,
    pub model: String,
    pub name: &'static str,
    pub kind: ModuleKind,
    pub points: u8,
    pub backplane_ma: u16,
    /// First zero-based channel index in the module's area.
    pub base_index: usize,
    pub channels: Vec<HardwareChannel>,
}

/// Resolved rack layout with deterministic slot order and profile addresses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HardwareMap {
    pub rack: String,
    pub total_ma: u16,
    pub slots: Vec<HardwareSlot>,
}

impl HardwareMap {
    /// Installed channel count in one I/O area.
    pub fn capacity(&self, area: Area) -> usize {
        self.slots
            .iter()
            .filter(|slot| slot.kind.area() == area)
            .map(|slot| usize::from(slot.points))
            .sum()
    }

    /// Looks up a resolved channel by slot and 1-based channel number.
    pub fn channel(&self, slot: u8, channel: u8) -> Option<&HardwareChannel> {
        self.slots
            .iter()
            .find(|item| item.slot == slot)
            .and_then(|item| item.channels.iter().find(|ch| ch.channel == channel))
    }
}

fn is_io_area(area: Area) -> bool {
    matches!(
        area,
        Area::Input | Area::Output | Area::AnalogInput | Area::AnalogOutput
    )
}

fn io_area_label(area: Area) -> &'static str {
    match area {
        Area::Input => "entradas digitais",
        Area::Output => "saídas digitais",
        Area::AnalogInput => "entradas analógicas",
        Area::AnalogOutput => "saídas analógicas",
        _ => "canais",
    }
}

impl Project {
    /// Resolves the project's hardware configuration into slots and addresses.
    pub fn hardware_map(&self) -> Result<HardwareMap> {
        let config = self
            .hardware
            .as_ref()
            .ok_or_else(|| Error::Invalid("O projeto não tem configuração de hardware".into()))?;
        config.validate(&self.profile)
    }

    /// Installs a rack configuration after validating modules, channel parameters,
    /// profile limits and every I/O address already used by tags or wiring.
    /// Nothing changes on error.
    pub fn set_hardware(&mut self, config: HardwareConfig) -> Result<()> {
        let map = config.validate(&self.profile)?;
        self.validate_hardware_usage(&map)?;
        self.hardware = Some(config);
        Ok(())
    }

    /// Removes the hardware configuration, returning it if one was present.
    pub fn clear_hardware(&mut self) -> Option<HardwareConfig> {
        self.hardware.take()
    }

    /// Channel capacity of an I/O area: installed module channels when hardware is
    /// configured, otherwise the profile's full memory limit.
    pub fn hardware_capacity(&self, area: Area) -> usize {
        match (&self.hardware, is_io_area(area)) {
            (Some(config), true) => config
                .modules
                .iter()
                .filter_map(|module| module_spec(&module.model))
                .filter(|spec| spec.kind.area() == area)
                .map(|spec| usize::from(spec.points))
                .sum(),
            _ => self.profile.memory.count(area),
        }
    }

    /// Validates the configured rack and checks that every I/O address used by tags
    /// and wiring stays inside the installed channels. A project without hardware
    /// is always valid.
    pub fn validate_hardware(&self) -> Result<()> {
        let Some(config) = &self.hardware else {
            return Ok(());
        };
        let map = config.validate(&self.profile)?;
        self.validate_hardware_usage(&map)
    }

    /// Returns whether `address` is allowed by the installed hardware. Non-I/O
    /// areas and projects without a rack are always allowed.
    pub fn hardware_allows(&self, address: Address) -> bool {
        if !is_io_area(address.area) || self.hardware.is_none() {
            return true;
        }
        address.index < self.hardware_capacity(address.area)
    }

    fn validate_hardware_usage(&self, map: &HardwareMap) -> Result<()> {
        for (name, token) in &self.tags {
            let Ok(address) = resolve_typed(&self.profile, &self.tags, &self.udts, token) else {
                continue;
            };
            if is_io_area(address.area) && address.index >= map.capacity(address.area) {
                return Err(Error::Invalid(format!(
                    "A configuração de hardware não cobre o endereço {token} da tag '{name}': há {} {} instaladas",
                    map.capacity(address.area),
                    io_area_label(address.area)
                )));
            }
        }
        for (port, token) in &self.wiring {
            let Ok(address) = resolve_typed(&self.profile, &self.tags, &self.udts, token) else {
                continue;
            };
            if is_io_area(address.area) && address.index >= map.capacity(address.area) {
                return Err(Error::Invalid(format!(
                    "A configuração de hardware não cobre o endereço {token} ligado à porta '{port}': há {} {} instaladas",
                    map.capacity(address.area),
                    io_area_label(address.area)
                )));
            }
        }
        Ok(())
    }
}
