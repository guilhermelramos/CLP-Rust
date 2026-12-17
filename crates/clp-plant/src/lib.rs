//! Fixed-step virtual processes with named, profile-independent ports.
mod free;
mod models;
use clp_core::{DataType, Value};
pub use free::{ContactForm, FREE, IoElement, IoKind, IoPanel, MAX_ELEMENTS, PortSpec, intern};
use rand_chacha::{
    ChaCha8Rng,
    rand_core::{RngCore, SeedableRng},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type Signals = BTreeMap<String, Value>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Planta desconhecida: {0}")]
    Unknown(String),
    #[error("Porta inválida: {0}")]
    Port(String),
    #[error("Parâmetro de simulação inválido: {0}")]
    Config(String),
    #[error(transparent)]
    Signal(#[from] clp_core::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Control,
    Sensor,
    Actuator,
}

#[derive(Debug, Clone, Copy)]
pub struct Port {
    pub name: &'static str,
    pub direction: Direction,
    pub initial: Value,
    /// Full scale of an analog signal, as a transmitter would report it; `None` for digital ports.
    pub range: Option<(f32, f32)>,
    /// Engineering unit of the range, appended to a value as written (for example `" °C"`).
    pub unit: &'static str,
}

impl Port {
    pub const fn new(name: &'static str, direction: Direction, initial: Value) -> Self {
        Self {
            name,
            direction,
            initial,
            range: None,
            unit: "",
        }
    }
    /// Declares the full scale and unit of an analog port.
    pub const fn ranged(mut self, min: f32, max: f32, unit: &'static str) -> Self {
        self.range = Some((min, max));
        self.unit = unit;
        self
    }
    /// Whether the port carries a REAL (a measurement or an analog setting) instead of a bit.
    pub fn is_analog(&self) -> bool {
        self.kind() == DataType::Real
    }
    /// Lower end of the full scale; a REAL port without a declared range counts as 0 to 1.
    pub fn low(&self) -> f32 {
        self.range.map_or(0.0, |(min, _)| min)
    }
    /// Upper end of the full scale.
    pub fn high(&self) -> f32 {
        self.range.map_or(1.0, |(_, max)| max)
    }
    pub fn kind(&self) -> DataType {
        self.initial.kind()
    }
}

pub trait Plant: Send {
    fn ports(&self) -> Vec<Port>;
    fn advance(&mut self, dt_ms: u64, actuators: &Signals);
    fn sensors(&self) -> Signals;
    /// Physical quantities independent of the wiring and faulted signals.
    fn state(&self) -> Signals {
        Signals::new()
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Variation {
    pub spread: f64,
    pub noise: f64,
    pub drift_per_s: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fault {
    StuckLow,
    StuckHigh,
    Intermittent,
    BrokenWire,
    Unresponsive,
    Overload,
    ValveStuck,
    PowerLoss,
    /// Holds the sensor at the value it had when the fault began, digital or analog.
    Frozen,
}

impl std::str::FromStr for Fault {
    type Err = Error;
    /// Parses the name used in scenario files, such as `stuck_high`; case and underscores are ignored.
    fn from_str(text: &str) -> Result<Self, Error> {
        Ok(
            match text.trim().to_ascii_lowercase().replace('_', "").as_str() {
                "stucklow" => Self::StuckLow,
                "stuckhigh" => Self::StuckHigh,
                "intermittent" => Self::Intermittent,
                "brokenwire" => Self::BrokenWire,
                "unresponsive" => Self::Unresponsive,
                "overload" => Self::Overload,
                "valvestuck" => Self::ValveStuck,
                "powerloss" => Self::PowerLoss,
                "frozen" => Self::Frozen,
                other => return Err(Error::Config(format!("Falha desconhecida: {other}"))),
            },
        )
    }
}

impl Fault {
    /// The snake_case name used in scenario files; `FromStr` reads it back.
    pub fn key(self) -> &'static str {
        match self {
            Self::StuckLow => "stuck_low",
            Self::StuckHigh => "stuck_high",
            Self::Intermittent => "intermittent",
            Self::BrokenWire => "broken_wire",
            Self::Unresponsive => "unresponsive",
            Self::Overload => "overload",
            Self::ValveStuck => "valve_stuck",
            Self::PowerLoss => "power_loss",
            Self::Frozen => "frozen",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::StuckLow => "Travado em 0",
            Self::StuckHigh => "Travado em 1",
            Self::Intermittent => "Intermitente",
            Self::BrokenWire => "Fio rompido",
            Self::Unresponsive => "Sem resposta",
            Self::Overload => "Sobrecarga térmica",
            Self::ValveStuck => "Válvula presa",
            Self::PowerLoss => "Queda de energia",
            Self::Frozen => "Congelado no valor atual",
        }
    }
    /// The menu text for `port`: bits read "Travado em 1/0"; analog ports name the end of their scale.
    pub fn label_for(self, port: &Port) -> String {
        match self {
            Self::StuckHigh if port.is_analog() => {
                format!("Travado no máximo ({})", scale_text(port.high(), port.unit))
            }
            Self::StuckLow if port.is_analog() => {
                format!("Travado no mínimo ({})", scale_text(port.low(), port.unit))
            }
            other => other.label().to_owned(),
        }
    }
    pub fn allowed(self, port: &Port) -> bool {
        match self {
            Self::StuckLow | Self::StuckHigh | Self::Intermittent | Self::Frozen => {
                port.direction != Direction::Actuator
            }
            Self::BrokenWire => true,
            Self::Unresponsive => port.direction == Direction::Actuator,
            Self::Overload => port.name == "thermal" && port.direction != Direction::Actuator,
            Self::ValveStuck => matches!(port.name, "valve" | "dose_a" | "dose_b" | "drain"),
            Self::PowerLoss => false,
        }
    }
    pub const PORT_FAULTS: [Fault; 8] = [
        Self::StuckLow,
        Self::StuckHigh,
        Self::Intermittent,
        Self::BrokenWire,
        Self::Unresponsive,
        Self::Overload,
        Self::ValveStuck,
        Self::Frozen,
    ];
}

/// A scale end for display: decimal comma, no trailing zeros, then the unit.
fn scale_text(value: f32, unit: &str) -> String {
    let number = if value.fract() == 0.0 {
        format!("{value:.0}")
    } else {
        format!("{value:.1}").replace('.', ",")
    };
    format!("{number}{unit}")
}

pub const PLANTS: [(&str, &str); 15] = [
    ("motor", "Partida direta"),
    ("star_delta", "Estrela-triângulo"),
    ("panel", "Painel de comando"),
    ("conveyor", "Esteira de seleção"),
    ("traffic", "Semáforo de cruzamento"),
    ("tank", "Tanque de nível"),
    ("pneumatic", "Cilindros pneumáticos"),
    ("elevator", "Elevador de três andares"),
    ("mixer", "Misturador por batelada"),
    ("oven", "Forno industrial"),
    ("gate", "Portão automático"),
    ("parking", "Estacionamento com vagas"),
    ("pumps", "Bombas alternadas"),
    ("filling", "Envase de garrafas"),
    ("coldroom", "Câmara fria"),
];

pub struct Engine {
    model: Box<dyn Plant>,
    ports: Vec<Port>,
    pub step_ms: u64,
    pub time_ms: u64,
    variation: Variation,
    random: ChaCha8Rng,
    raw: Signals,
    controls: Signals,
    applied: Signals,
    faults: BTreeMap<String, Fault>,
    frozen: Signals,
}

fn sample(rng: &mut ChaCha8Rng) -> f64 {
    f64::from(rng.next_u32()) / f64::from(u32::MAX) * 2.0 - 1.0
}

impl Engine {
    pub fn builtin(id: &str, seed: u64, step_ms: u64, variation: Variation) -> Result<Self, Error> {
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        let factor = 1.0 + variation.spread * sample(&mut rng);
        let model = models::create(id, factor)?;
        Self::new(model, seed, step_ms, variation)
    }

    /// Engine for a project's own free I/O panel instead of a bundled plant.
    pub fn free(
        panel: &IoPanel,
        seed: u64,
        step_ms: u64,
        variation: Variation,
    ) -> Result<Self, Error> {
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        let factor = 1.0 + variation.spread * sample(&mut rng);
        let model = free::FreePlant::new(panel, factor)?;
        Self::new(Box::new(model), seed, step_ms, variation)
    }

    pub fn new(
        model: Box<dyn Plant>,
        seed: u64,
        step_ms: u64,
        variation: Variation,
    ) -> Result<Self, Error> {
        if !(1..=1_000).contains(&step_ms)
            || !(0.0..=0.9).contains(&variation.spread)
            || !(0.0..=1_000.0).contains(&variation.noise)
            || !(-1000.0..=1000.0).contains(&variation.drift_per_s)
        {
            return Err(Error::Config(
                "passo, variação, ruído ou deriva fora da faixa".into(),
            ));
        }
        let ports = model.ports();
        let mut controls = Signals::new();
        let mut applied = Signals::new();
        for (i, p) in ports.iter().enumerate() {
            if p.name.is_empty()
                || ports[..i].iter().any(|o| o.name == p.name)
                || !matches!(p.kind(), DataType::Bool | DataType::Real)
            {
                return Err(Error::Port(p.name.into()));
            }
            match p.direction {
                Direction::Control => {
                    controls.insert(p.name.into(), p.initial);
                }
                Direction::Actuator => {
                    applied.insert(p.name.into(), p.initial);
                }
                Direction::Sensor => {}
            }
        }
        let mut engine = Self {
            model,
            ports,
            step_ms,
            time_ms: 0,
            variation,
            random: ChaCha8Rng::seed_from_u64(seed ^ 0x5f035cd2),
            raw: Signals::new(),
            controls,
            applied,
            faults: BTreeMap::new(),
            frozen: Signals::new(),
        };
        engine.measure()?;
        Ok(engine)
    }

    pub fn ports(&self) -> &[Port] {
        &self.ports
    }
    pub fn port(&self, name: &str) -> Result<&Port, Error> {
        self.ports
            .iter()
            .find(|p| p.name == name)
            .ok_or_else(|| Error::Port(name.into()))
    }
    pub fn controls(&self) -> &Signals {
        &self.controls
    }
    pub fn applied(&self) -> &Signals {
        &self.applied
    }
    pub fn faults(&self) -> &BTreeMap<String, Fault> {
        &self.faults
    }
    pub fn state(&self) -> Signals {
        self.model.state()
    }

    pub fn set_control(&mut self, name: &str, value: Value) -> Result<(), Error> {
        let control = self
            .controls
            .get_mut(name)
            .ok_or_else(|| Error::Port(format!("'{name}' não é um comando da planta")))?;
        *control = value.require(control.kind())?;
        Ok(())
    }

    /// Checks whether `fault` can be injected at `name`, without touching the plant.
    pub fn validate_injection(&self, name: &str, fault: Option<Fault>) -> Result<(), Error> {
        if name != "power" {
            self.port(name)?;
        }
        if let Some(f) = fault
            && ((name == "power" && f != Fault::PowerLoss)
                || (name != "power" && !f.allowed(self.port(name)?)))
        {
            return Err(Error::Port(format!(
                "Falha '{}' incompatível com '{name}'",
                f.label()
            )));
        }
        Ok(())
    }

    pub fn inject(&mut self, name: &str, fault: Option<Fault>) -> Result<(), Error> {
        self.validate_injection(name, fault)?;
        if let Some(f) = fault {
            self.frozen.remove(name);
            let held = match f {
                Fault::ValveStuck => self.applied.get(name),
                Fault::Frozen => self.controls.get(name).or_else(|| self.raw.get(name)),
                _ => None,
            };
            if let Some(v) = held {
                self.frozen.insert(name.to_owned(), *v);
            }
            self.faults.insert(name.to_owned(), f);
        } else {
            self.faults.remove(name);
            self.frozen.remove(name);
        }
        Ok(())
    }

    pub fn powered(&self) -> bool {
        !self.faults.contains_key("power")
    }

    pub fn signal(&self, name: &str) -> Result<Value, Error> {
        if let Some(v) = self.applied.get(name) {
            return Ok(*v);
        }
        let value = *self
            .controls
            .get(name)
            .or_else(|| self.raw.get(name))
            .ok_or_else(|| Error::Port(name.into()))?;
        let fault = self.faults.get(name);
        let port = self.ports.iter().find(|p| p.name == name);
        Ok(match fault {
            Some(Fault::StuckHigh | Fault::Overload) => match (value.kind(), port) {
                (DataType::Real, Some(p)) => Value::Real(p.high()),
                (DataType::Real, None) => Value::Real(1.0),
                _ => Value::Bool(true),
            },
            Some(Fault::StuckLow) => match (value.kind(), port) {
                (DataType::Real, Some(p)) => Value::Real(p.low()),
                _ => value.kind().zero(),
            },
            Some(Fault::Frozen) => self.frozen.get(name).copied().unwrap_or(value),
            Some(Fault::BrokenWire) => value.kind().zero(),
            Some(Fault::Intermittent) if self.time_ms % 500 < 250 => value.kind().zero(),
            _ => value,
        })
    }

    /// Apply actuator faults before the plant sees a command. Never advance time here.
    pub fn drive(&mut self, commands: &Signals) -> Result<(), Error> {
        let powered = self.powered();
        for (name, value) in &mut self.applied {
            let command = commands
                .get(name)
                .copied()
                .unwrap_or(value.kind().zero())
                .require(value.kind())?;
            *value = match self.faults.get(name) {
                Some(Fault::ValveStuck) => self.frozen.get(name).copied().unwrap_or(*value),
                Some(Fault::BrokenWire | Fault::Unresponsive) => value.kind().zero(),
                _ if !powered => value.kind().zero(),
                _ => command,
            };
        }
        Ok(())
    }

    pub fn step(&mut self) -> Result<(), Error> {
        self.model.advance(self.step_ms, &self.applied);
        self.time_ms = self.time_ms.saturating_add(self.step_ms);
        self.measure()
    }

    fn measure(&mut self) -> Result<(), Error> {
        self.raw = self.model.sensors();
        for p in &self.ports {
            if p.direction != Direction::Sensor {
                continue;
            }
            let signal = self
                .raw
                .get_mut(p.name)
                .ok_or_else(|| Error::Port(p.name.into()))?;
            signal.require(p.kind())?;
            if let Value::Real(v) = signal {
                let noise = self.variation.noise * sample(&mut self.random);
                let drift = self.variation.drift_per_s * (self.time_ms as f64 * 0.001);
                *v = (f64::from(*v) + noise + drift) as f32;
            }
        }
        Ok(())
    }
}
