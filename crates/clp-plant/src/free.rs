//! Free I/O panel: the student picks the field devices, so the "plant" is the panel itself.
use super::{Direction, Error, Plant, Port, Signals};
use clp_core::{DataType, Value};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    sync::{Mutex, PoisonError},
};

/// Plant id of a project whose field devices come from its own [`IoPanel`].
pub const FREE: &str = "free";

/// Most devices a panel accepts, so a typo in a file cannot allocate without bound.
pub const MAX_ELEMENTS: usize = 64;
const MAX_NAME: usize = 24;
const MAX_POSITIONS: u8 = 6;

/// Seconds a motor needs to reach about two thirds of its speed.
const MOTOR_TAU_S: f64 = 0.8;
/// Seconds a single-acting cylinder needs to cover its whole stroke.
const STROKE_S: f64 = 1.0;
/// Fraction of the stroke where an end switch closes.
const END_BAND: f64 = 0.02;

/// How a pushbutton contact rests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContactForm {
    /// Normally open: the signal is 0 at rest and 1 while operated.
    NormallyOpen,
    /// Normally closed: the signal is 1 at rest and 0 while operated.
    NormallyClosed,
}

/// Kind of field device in the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IoKind {
    /// Pushbutton; a latching one stays operated until pressed again.
    Button {
        form: ContactForm,
        latching: bool,
    },
    /// Maintained on/off switch, normally open.
    Switch,
    /// Selector switch with one contact per position, only one closed at a time.
    Selector {
        positions: u8,
    },
    /// Potentiometer on an analog input, from 0 to 100.
    Potentiometer,
    Lamp,
    Buzzer,
    /// Numeric display on an analog output.
    Display,
    /// Motor with a start-up ramp, driven by one output.
    Motor,
    /// Single-acting cylinder with spring return; optional end switches.
    Cylinder {
        limit_switches: bool,
    },
}

impl IoKind {
    /// Portuguese name for menus and captions.
    pub fn label(self) -> &'static str {
        match self {
            Self::Button { .. } => "Botão",
            Self::Switch => "Chave",
            Self::Selector { .. } => "Seletora",
            Self::Potentiometer => "Potenciômetro",
            Self::Lamp => "Lâmpada",
            Self::Buzzer => "Buzina",
            Self::Display => "Display numérico",
            Self::Motor => "Motor",
            Self::Cylinder { .. } => "Cilindro simples",
        }
    }

    /// One of each kind with common defaults, in the order a palette would list them.
    pub const CATALOG: [Self; 9] = [
        Self::Button {
            form: ContactForm::NormallyOpen,
            latching: false,
        },
        Self::Switch,
        Self::Selector { positions: 3 },
        Self::Potentiometer,
        Self::Lamp,
        Self::Buzzer,
        Self::Display,
        Self::Motor,
        Self::Cylinder {
            limit_switches: true,
        },
    ];
}

/// A device and the signals it exposes to the program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IoElement {
    pub name: String,
    pub kind: IoKind,
}

/// One signal between a device and the PLC.
#[derive(Debug, Clone, PartialEq)]
pub struct PortSpec {
    pub name: String,
    pub direction: Direction,
    pub kind: DataType,
    /// Electrical value at power-up: the rest signal for a contact command (an NA contact
    /// rests at 0 and an NF contact at 1) and the off state for outputs.
    pub initial: Value,
}

impl IoElement {
    pub fn new(name: impl Into<String>, kind: IoKind) -> Self {
        Self {
            name: name.into(),
            kind,
        }
    }

    /// Signals wired to the PLC; each needs one address in the project wiring.
    pub fn ports(&self) -> Vec<PortSpec> {
        let spec = |name: String, direction, initial: Value| PortSpec {
            name,
            direction,
            kind: initial.kind(),
            initial,
        };
        let one = |direction, initial| vec![spec(self.name.clone(), direction, initial)];
        match self.kind {
            IoKind::Button { form, .. } => one(
                Direction::Control,
                Value::Bool(form == ContactForm::NormallyClosed),
            ),
            IoKind::Switch => one(Direction::Control, Value::Bool(false)),
            IoKind::Selector { positions } => (1..=positions)
                .map(|n| {
                    spec(
                        format!("{}_{n}", self.name),
                        Direction::Control,
                        Value::Bool(n == 1),
                    )
                })
                .collect(),
            IoKind::Potentiometer => one(Direction::Control, Value::Real(0.0)),
            IoKind::Lamp | IoKind::Buzzer | IoKind::Motor => {
                one(Direction::Actuator, Value::Bool(false))
            }
            IoKind::Display => one(Direction::Actuator, Value::Real(0.0)),
            IoKind::Cylinder { limit_switches } => {
                let mut ports = one(Direction::Actuator, Value::Bool(false));
                if limit_switches {
                    ports.push(spec(
                        format!("{}_ret", self.name),
                        Direction::Sensor,
                        Value::Bool(true),
                    ));
                    ports.push(spec(
                        format!("{}_ext", self.name),
                        Direction::Sensor,
                        Value::Bool(false),
                    ));
                }
                ports
            }
        }
    }

    /// Physical quantity this device adds to the plant state, if any.
    pub fn state_key(&self) -> Option<String> {
        match self.kind {
            IoKind::Motor => Some(format!("{}_speed", self.name)),
            IoKind::Cylinder { .. } => Some(format!("{}_pos", self.name)),
            _ => None,
        }
    }
}

/// Devices of a free panel, in drawing order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IoPanel {
    pub elements: Vec<IoElement>,
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && name.len() <= MAX_NAME
}

impl IoPanel {
    pub fn element(&self, name: &str) -> Option<&IoElement> {
        self.elements.iter().find(|e| e.name == name)
    }

    /// Every signal of every device, in order.
    pub fn ports(&self) -> Vec<PortSpec> {
        self.elements.iter().flat_map(IoElement::ports).collect()
    }

    /// Names, kinds and signal names must be usable as program and scenario identifiers.
    pub fn validate(&self) -> Result<(), Error> {
        if self.elements.len() > MAX_ELEMENTS {
            return Err(Error::Config(format!(
                "O painel aceita até {MAX_ELEMENTS} dispositivos"
            )));
        }
        let mut seen = BTreeSet::new();
        for element in &self.elements {
            if !valid_name(&element.name) {
                return Err(Error::Config(format!(
                    "Nome inválido '{}': use letras, números e _, começando por letra, até {MAX_NAME} caracteres",
                    element.name
                )));
            }
            if let IoKind::Selector { positions } = element.kind
                && !(2..=MAX_POSITIONS).contains(&positions)
            {
                return Err(Error::Config(format!(
                    "A seletora '{}' precisa de 2 a {MAX_POSITIONS} posições",
                    element.name
                )));
            }
            for port in element.ports() {
                if matches!(port.name.as_str(), "power" | "powered")
                    || !seen.insert(port.name.to_ascii_lowercase())
                {
                    return Err(Error::Config(format!(
                        "O sinal '{}' já existe ou é reservado",
                        port.name
                    )));
                }
            }
        }
        Ok(())
    }
}

/// Port names are `&'static str` across the engine, so panel names are interned once.
/// Names are validated and bounded by [`MAX_ELEMENTS`], which keeps the table small.
pub fn intern(name: &str) -> &'static str {
    static NAMES: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let mut names = NAMES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(&known) = names.get(name) {
        return known;
    }
    let leaked: &'static str = Box::leak(name.to_owned().into_boxed_str());
    names.insert(leaked);
    leaked
}

enum Moving {
    Motor { speed: f64 },
    Cylinder { position: f64, limits: bool },
}

struct Device {
    name: String,
    moving: Moving,
}

/// Virtual process behind a free panel: only motors and cylinders have dynamics.
pub(crate) struct FreePlant {
    ports: Vec<Port>,
    devices: Vec<Device>,
    rate: f64,
}

impl FreePlant {
    pub fn new(panel: &IoPanel, rate: f64) -> Result<Self, Error> {
        panel.validate()?;
        let ports = panel
            .ports()
            .into_iter()
            .map(|p| {
                let port = Port::new(intern(&p.name), p.direction, p.initial);
                if p.direction == Direction::Control && p.kind == DataType::Real {
                    port.ranged(0.0, 100.0, "")
                } else {
                    port
                }
            })
            .collect();
        let devices = panel
            .elements
            .iter()
            .filter_map(|e| {
                let moving = match e.kind {
                    IoKind::Motor => Moving::Motor { speed: 0.0 },
                    IoKind::Cylinder { limit_switches } => Moving::Cylinder {
                        position: 0.0,
                        limits: limit_switches,
                    },
                    _ => return None,
                };
                Some(Device {
                    name: e.name.clone(),
                    moving,
                })
            })
            .collect();
        Ok(Self {
            ports,
            devices,
            rate,
        })
    }
}

impl Plant for FreePlant {
    fn ports(&self) -> Vec<Port> {
        self.ports.clone()
    }

    fn advance(&mut self, dt_ms: u64, actuators: &Signals) {
        let dt = dt_ms as f64 * 0.001 * self.rate;
        for device in &mut self.devices {
            let on = actuators.get(&device.name) == Some(&Value::Bool(true));
            match &mut device.moving {
                Moving::Motor { speed } => {
                    let target = if on { 100.0 } else { 0.0 };
                    *speed = target + (*speed - target) * libm::exp(-dt / MOTOR_TAU_S);
                }
                Moving::Cylinder { position, .. } => {
                    let step = dt / STROKE_S;
                    *position = (*position + if on { step } else { -step }).clamp(0.0, 1.0);
                }
            }
        }
    }

    fn sensors(&self) -> Signals {
        let mut signals = Signals::new();
        for device in &self.devices {
            if let Moving::Cylinder {
                position,
                limits: true,
            } = device.moving
            {
                signals.insert(
                    format!("{}_ret", device.name),
                    Value::Bool(position <= END_BAND),
                );
                signals.insert(
                    format!("{}_ext", device.name),
                    Value::Bool(position >= 1.0 - END_BAND),
                );
            }
        }
        signals
    }

    fn state(&self) -> Signals {
        self.devices
            .iter()
            .map(|device| match device.moving {
                Moving::Motor { speed } => {
                    (format!("{}_speed", device.name), Value::Real(speed as f32))
                }
                Moving::Cylinder { position, .. } => {
                    (format!("{}_pos", device.name), Value::Real(position as f32))
                }
            })
            .collect()
    }
}
