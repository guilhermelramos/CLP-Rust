//! Profile data and translation of vendor-style addresses.
use clp_core::Layout;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub name: String,
    pub syntax: Syntax,
    pub timer_resolution_ms: u64,
    pub watchdog_us: u64,
    pub instructions: BTreeSet<String>,
    pub memory: Layout,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Syntax {
    Iec,
    Siemens,
    Slc,
    Mitsubishi,
    Clic,
}

mod address;
pub use address::{AddressAssist, AddressStatus, TimerBit};
use clp_core::{Area, Timing};
use std::{fs, path::Path};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Perfil inválido: {0}")]
    Config(String),
    #[error("Endereço '{address}' inválido ou fora da faixa do perfil {profile}")]
    Address { address: String, profile: String },
    #[error("Não foi possível ler o perfil: {0}")]
    Io(#[from] std::io::Error),
    #[error("TOML de perfil inválido: {0}")]
    Toml(#[from] toml::de::Error),
}

pub const BUILTINS: &[(&str, &str)] = &[
    ("iec", include_str!("../../../profiles/iec.toml")),
    ("siemens", include_str!("../../../profiles/siemens.toml")),
    ("slc", include_str!("../../../profiles/slc.toml")),
    (
        "mitsubishi",
        include_str!("../../../profiles/mitsubishi.toml"),
    ),
    ("clic", include_str!("../../../profiles/clic.toml")),
];

impl Profile {
    pub fn parse(text: &str) -> Result<Self, Error> {
        let profile: Self = toml::from_str(text)?;
        profile.validate()?;
        Ok(profile)
    }

    pub fn validate(&self) -> Result<(), Error> {
        if self.name.trim().is_empty() || self.instructions.is_empty() {
            return Err(Error::Config("Informe nome e instruções".into()));
        }
        if self.timer_resolution_ms == 0 || !(1..=10_000_000).contains(&self.watchdog_us) {
            return Err(Error::Config(
                "Resolução ou limite do watchdog inválido".into(),
            ));
        }
        if Area::ALL.into_iter().any(|a| self.memory.count(a) > 65_536) {
            return Err(Error::Config("Máximo de 65.536 posições por área".into()));
        }
        Ok(())
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self, Error> {
        Self::parse(&fs::read_to_string(path)?)
    }

    pub fn builtin(id: &str) -> Result<Self, Error> {
        let text = BUILTINS
            .iter()
            .find(|(key, _)| *key == id)
            .map(|(_, s)| *s)
            .ok_or_else(|| Error::Config(format!("Perfil desconhecido: {id}")))?;
        Self::parse(text)
    }

    pub fn timing(&self, period_ms: u64) -> Timing {
        Timing {
            period_ms,
            resolution_ms: self.timer_resolution_ms,
            watchdog_us: self.watchdog_us,
        }
    }
}
