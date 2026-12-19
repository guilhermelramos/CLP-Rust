//! Fixed-step virtual processes with named, profile-independent ports.
mod free;
mod models;
mod terminal;
use clp_core::{DataType, Value};
pub use free::{ContactForm, FREE, IoElement, IoKind, IoPanel, MAX_ELEMENTS, PortSpec, intern};
use rand_chacha::{
    ChaCha8Rng,
    rand_core::{RngCore, SeedableRng},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub use terminal::{
    FieldDevice, Interlock, SUPPLY_PLUS_V, SUPPLY_ZERO_V, TerminalFault, TerminalStripState,
    TerminalView,
};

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
    #[serde(alias = "open_circuit", alias = "open")]
    BrokenWire,
    Unresponsive,
    Overload,
    ValveStuck,
    PowerLoss,
    /// Holds the sensor at the value it had when the fault began, digital or analog.
    #[serde(alias = "stuck_sensor")]
    Frozen,
    /// Shorted field terminal to +24 V: the input always reads high and analog inputs go to full scale.
    #[serde(
        rename = "short_to_24v",
        alias = "short_to_24_v",
        alias = "short",
        alias = "curto_24v"
    )]
    ShortTo24V,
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
                "brokenwire" | "opencircuit" | "open" => Self::BrokenWire,
                "unresponsive" => Self::Unresponsive,
                "overload" => Self::Overload,
                "valvestuck" => Self::ValveStuck,
                "powerloss" => Self::PowerLoss,
                "frozen" | "stucksensor" | "stuck" => Self::Frozen,
                "shortto24v" | "short24v" | "short" | "curto24v" => Self::ShortTo24V,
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
            Self::ShortTo24V => "short_to_24v",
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
            Self::ShortTo24V => "Curto a 24 V",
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
            Self::BrokenWire | Self::ShortTo24V => true,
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
    strip: terminal::TerminalStrip,
}

fn sample(rng: &mut ChaCha8Rng) -> f64 {
    f64::from(rng.next_u32()) / f64::from(u32::MAX) * 2.0 - 1.0
}

impl Engine {
    pub fn builtin(id: &str, seed: u64, step_ms: u64, variation: Variation) -> Result<Self, Error> {
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        let factor = 1.0 + variation.spread * sample(&mut rng);
        let model = models::create(id, factor)?;
        Self::assemble(model, seed, step_ms, variation, None)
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
        Self::assemble(Box::new(model), seed, step_ms, variation, Some(panel))
    }

    pub fn new(
        model: Box<dyn Plant>,
        seed: u64,
        step_ms: u64,
        variation: Variation,
    ) -> Result<Self, Error> {
        Self::assemble(model, seed, step_ms, variation, None)
    }

    fn assemble(
        model: Box<dyn Plant>,
        seed: u64,
        step_ms: u64,
        variation: Variation,
        panel: Option<&IoPanel>,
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
        for (i, p) in ports.iter().enumerate() {
            if p.name.is_empty()
                || ports[..i].iter().any(|o| o.name == p.name)
                || !matches!(p.kind(), DataType::Bool | DataType::Real)
            {
                return Err(Error::Port(p.name.into()));
            }
        }
        let strip = terminal::TerminalStrip::from_ports(&ports, panel);
        let mut controls = Signals::new();
        let mut applied = Signals::new();
        for p in &ports {
            match p.direction {
                Direction::Control => {
                    // Digital control values are the device position (false = rest, true =
                    // actuated). The contact form turns that position into the field signal:
                    // a normally closed contact is energized at rest and opens when actuated.
                    // A maintained switch that powers up at 1 starts already actuated.
                    let value = if p.kind() == DataType::Bool
                        && let Value::Bool(initial) = p.initial
                    {
                        let normally_closed = strip
                            .spec(p.name)
                            .is_some_and(|s| s.contact == ContactForm::NormallyClosed);
                        Value::Bool(if normally_closed { !initial } else { initial })
                    } else {
                        p.initial
                    };
                    controls.insert(p.name.into(), value);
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
            strip,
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

    /// Sets a command or the position of a field contact. For a digital contact input `true`
    /// means the device is actuated (pressed, tripped or switched on); the terminal contact form
    /// (NA/NF) maps that position to the terminal voltage and to [`Self::signal`].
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

    /// Injects a named terminal fault on `name` (or clears it with [`TerminalFault::Normal`]).
    pub fn inject_terminal(&mut self, name: &str, fault: TerminalFault) -> Result<(), Error> {
        self.inject(name, fault.to_fault())
    }

    /// Terminal-level classification of the active fault on `name`.
    pub fn terminal_fault(&self, name: &str) -> Result<TerminalFault, Error> {
        self.port(name)?;
        Ok(TerminalFault::from_fault(self.faults.get(name).copied()))
    }

    /// Changes the field device/contact assigned to an input terminal, e.g. to model an NPN sensor.
    pub fn configure_terminal(
        &mut self,
        name: &str,
        device: FieldDevice,
        contact: ContactForm,
    ) -> Result<(), Error> {
        self.port(name)?;
        self.strip.configure(name, device, contact)
    }

    /// Wires the NC auxiliary contact of `series_nc` in series with the coil on `coil`.
    pub fn add_interlock(&mut self, coil: &str, series_nc: &str) -> Result<(), Error> {
        let coil_port = *self.port(coil)?;
        let nc_port = *self.port(series_nc)?;
        if coil == series_nc
            || coil_port.direction != Direction::Actuator
            || nc_port.direction != Direction::Actuator
        {
            return Err(Error::Port(format!(
                "Intertravamento inválido: '{coil}' com NF de '{series_nc}'"
            )));
        }
        self.strip.add_interlock(Interlock {
            coil: coil.to_owned(),
            series_nc: series_nc.to_owned(),
        });
        Ok(())
    }

    pub fn interlocks(&self) -> &[Interlock] {
        self.strip.interlocks()
    }

    /// Snapshot of the 24 V terminal strip for rendering: rails, voltage per terminal, energized
    /// wires, physical contacts and active faults.
    pub fn terminal_state(&self) -> TerminalStripState {
        let powered = self.powered();
        let rails = if powered {
            (SUPPLY_PLUS_V, SUPPLY_ZERO_V)
        } else {
            (0.0, SUPPLY_ZERO_V)
        };
        let terminals = self
            .ports
            .iter()
            .map(|port| {
                let spec = self.strip.spec(port.name);
                let device = spec.map_or(FieldDevice::PushButton, |s| s.device);
                let contact = spec.map_or(ContactForm::NormallyOpen, |s| s.contact);
                let fault = self.faults.get(port.name).copied();
                let (value, base, interlock_blocked) = if port.direction == Direction::Actuator {
                    let value = self.applied.get(port.name).copied().unwrap_or(port.initial);
                    (value, value, self.strip.is_blocked(port.name))
                } else {
                    let value = self.signal(port.name).unwrap_or(port.initial);
                    let base = self.base_signal(port.name, port).unwrap_or(port.initial);
                    (value, base, false)
                };
                let contact_closed = value_is_on(base);
                let voltage = if !powered {
                    0.0
                } else if port.direction != Direction::Actuator && fault == Some(Fault::ShortTo24V)
                {
                    SUPPLY_PLUS_V
                } else if port.kind() == DataType::Real {
                    analog_voltage(port, value)
                } else if value_is_on(value) {
                    SUPPLY_PLUS_V
                } else {
                    0.0
                };
                TerminalView {
                    port: port.name.to_owned(),
                    direction: port.direction,
                    device,
                    contact,
                    voltage,
                    energized: voltage > 0.0,
                    contact_closed,
                    interlock_blocked,
                    fault,
                }
            })
            .collect();
        TerminalStripState {
            source_plus_voltage: rails.0,
            source_zero_voltage: rails.1,
            terminals,
        }
    }

    pub fn inject(&mut self, name: &str, fault: Option<Fault>) -> Result<(), Error> {
        self.validate_injection(name, fault)?;
        if let Some(f) = fault {
            let port = self.port(name).ok().copied();
            let held = match f {
                Fault::ValveStuck => self.applied.get(name).copied(),
                Fault::Frozen => match &port {
                    Some(p) => self.base_signal(name, p),
                    None => self
                        .controls
                        .get(name)
                        .or_else(|| self.raw.get(name))
                        .copied(),
                },
                _ => None,
            };
            self.frozen.remove(name);
            if let Some(v) = held {
                self.frozen.insert(name.to_owned(), v);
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

    fn base_signal(&self, name: &str, port: &Port) -> Option<Value> {
        if let Some(v) = self.applied.get(name) {
            return Some(*v);
        }
        if let Some(v) = self.controls.get(name) {
            if port.direction == Direction::Control
                && let Value::Bool(operated) = *v
                && self
                    .strip
                    .spec(name)
                    .is_some_and(|s| s.contact == ContactForm::NormallyClosed)
            {
                return Some(Value::Bool(!operated));
            }
            return Some(*v);
        }
        let value = *self.raw.get(name)?;
        if port.direction == Direction::Sensor
            && self.strip.inverts_sensor(port.name)
            && let Value::Bool(b) = value
        {
            return Some(Value::Bool(!b));
        }
        Some(value)
    }

    pub fn signal(&self, name: &str) -> Result<Value, Error> {
        if let Some(v) = self.applied.get(name) {
            return Ok(*v);
        }
        let port = *self.port(name)?;
        let value = self
            .base_signal(name, &port)
            .ok_or_else(|| Error::Port(name.into()))?;
        let fault = self.faults.get(name);
        Ok(match fault {
            Some(Fault::StuckHigh | Fault::Overload | Fault::ShortTo24V) => {
                fault_high(&port, value)
            }
            Some(Fault::StuckLow) => match value.kind() {
                DataType::Real => Value::Real(port.low()),
                _ => value.kind().zero(),
            },
            Some(Fault::Frozen) => self.frozen.get(name).copied().unwrap_or(value),
            Some(Fault::BrokenWire) => value.kind().zero(),
            Some(Fault::Intermittent) if self.time_ms % 500 < 250 => value.kind().zero(),
            _ => value,
        })
    }

    /// Apply actuator faults and hardware interlocks before the plant sees a command. Never
    /// advances time here.
    pub fn drive(&mut self, commands: &Signals) -> Result<(), Error> {
        let powered = self.powered();
        let mut desired = self.applied.clone();
        for port in &self.ports {
            if port.direction != Direction::Actuator {
                continue;
            }
            let current = self.applied.get(port.name).copied().unwrap_or(port.initial);
            let command = commands
                .get(port.name)
                .copied()
                .unwrap_or(current.kind().zero())
                .require(current.kind())?;
            let next = match self.faults.get(port.name) {
                Some(Fault::ValveStuck) => self.frozen.get(port.name).copied().unwrap_or(current),
                Some(Fault::BrokenWire | Fault::Unresponsive) => current.kind().zero(),
                _ if !powered => current.kind().zero(),
                Some(Fault::ShortTo24V) => fault_high(port, command),
                Some(Fault::Frozen | Fault::StuckLow | Fault::StuckHigh) => current,
                Some(Fault::Overload | Fault::Intermittent | Fault::PowerLoss) | None => command,
            };
            desired.insert(port.name.to_owned(), next);
        }
        self.strip.apply_interlocks(&mut desired, &self.ports);
        self.applied = desired;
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

fn value_is_on(value: Value) -> bool {
    match value {
        Value::Bool(v) => v,
        Value::Real(v) => v > 0.0,
        _ => false,
    }
}

fn fault_high(port: &Port, value: Value) -> Value {
    match value.kind() {
        DataType::Real => Value::Real(port.high()),
        _ => Value::Bool(true),
    }
}

fn analog_voltage(port: &Port, value: Value) -> f32 {
    let span = f64::from(port.high() - port.low());
    if span <= 0.0 {
        return 0.0;
    }
    let ratio = ((value.as_number() - f64::from(port.low())) / span).clamp(0.0, 1.0);
    (10.0 * ratio) as f32
}
