//! 24 V DC terminal strip between the field devices and the PLC.
//!
//! The plant model exposes logical signals; this layer describes how each signal reaches the PLC
//! terminal: a field device with a physical NO or NC contact wired between the +24 V source and
//! the input, or a coil/load wired from a PLC output terminal to 0 V. It also keeps the terminal
//! faults (open circuit, short to 24 V, stuck sensor) and the hardware interlocks between
//! contactors.
use crate::free::{ContactForm, IoKind, IoPanel};
use crate::{Direction, Error, Fault, Port, Signals};
use clp_core::{DataType, Value};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Voltage of the +24 V source when the panel is powered.
pub const SUPPLY_PLUS_V: f32 = 24.0;
/// Voltage of the 0 V return rail.
pub const SUPPLY_ZERO_V: f32 = 0.0;

/// Field device connected to a terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldDevice {
    PushButton,
    EmergencyStop,
    Selector,
    LimitSwitch,
    PnpSensor,
    NpnSensor,
    ContactorAux,
    ThermalRelay,
    AnalogTransmitter,
    ContactorCoil,
    Lamp,
    Horn,
    Solenoid,
    Drive,
}

impl FieldDevice {
    /// Portuguese name for the terminal panel and diagnostics.
    pub fn label(self) -> &'static str {
        match self {
            Self::PushButton => "Botoeira pulsante",
            Self::EmergencyStop => "Emergência com trava",
            Self::Selector => "Seletora",
            Self::LimitSwitch => "Fim de curso",
            Self::PnpSensor => "Sensor PNP",
            Self::NpnSensor => "Sensor NPN",
            Self::ContactorAux => "Contato auxiliar de contator",
            Self::ThermalRelay => "Relé térmico",
            Self::AnalogTransmitter => "Transmissor analógico",
            Self::ContactorCoil => "Bobina de contator",
            Self::Lamp => "Sinaleiro",
            Self::Horn => "Buzina",
            Self::Solenoid => "Válvula ou solenoide",
            Self::Drive => "Atuador analógico",
        }
    }
}

/// Fault of a field terminal. The existing [`Fault`] system remains the engine representation;
/// this enum names the terminal-level faults of the 24 V strip and maps onto it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TerminalFault {
    #[default]
    #[serde(rename = "normal")]
    Normal,
    #[serde(rename = "open_circuit", alias = "broken_wire", alias = "open")]
    OpenCircuit,
    #[serde(
        rename = "short_to_24v",
        alias = "short_to_24_v",
        alias = "short",
        alias = "curto_24v"
    )]
    ShortTo24V,
    #[serde(rename = "stuck_sensor", alias = "frozen", alias = "stuck")]
    StuckSensor,
}

impl TerminalFault {
    /// Name used in scenario files.
    pub fn key(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::OpenCircuit => "open_circuit",
            Self::ShortTo24V => "short_to_24v",
            Self::StuckSensor => "stuck_sensor",
        }
    }

    /// Portuguese label for diagnostics and the terminal panel.
    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::OpenCircuit => "Fio rompido",
            Self::ShortTo24V => "Curto a 24 V",
            Self::StuckSensor => "Sensor travado",
        }
    }

    /// Fault as seen by the existing plant fault system; `None` clears it.
    pub fn to_fault(self) -> Option<Fault> {
        match self {
            Self::Normal => None,
            Self::OpenCircuit => Some(Fault::BrokenWire),
            Self::ShortTo24V => Some(Fault::ShortTo24V),
            Self::StuckSensor => Some(Fault::Frozen),
        }
    }

    /// Terminal-level view of an existing fault.
    pub fn from_fault(fault: Option<Fault>) -> Self {
        match fault {
            Some(Fault::BrokenWire) => Self::OpenCircuit,
            Some(Fault::ShortTo24V) => Self::ShortTo24V,
            Some(Fault::Frozen | Fault::StuckHigh | Fault::StuckLow) => Self::StuckSensor,
            _ => Self::Normal,
        }
    }

    /// All terminal faults, in display order.
    pub const ALL: [Self; 4] = [
        Self::Normal,
        Self::OpenCircuit,
        Self::ShortTo24V,
        Self::StuckSensor,
    ];
}

impl std::str::FromStr for TerminalFault {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self, Error> {
        match text
            .trim()
            .to_ascii_lowercase()
            .replace(['_', '-', ' '], "")
            .as_str()
        {
            "normal" => Ok(Self::Normal),
            "opencircuit" | "open" | "brokenwire" => Ok(Self::OpenCircuit),
            "shortto24v" | "short24v" | "short" | "curto24v" => Ok(Self::ShortTo24V),
            "stucksensor" | "stuck" | "frozen" => Ok(Self::StuckSensor),
            other => Err(Error::Config(format!(
                "Falha de borne desconhecida: {other}"
            ))),
        }
    }
}

/// Hardware interlock: the NC auxiliary contact of the contactor on `series_nc` is wired in
/// series with the coil on `coil`, so the coil cannot stay energized while the other contactor is
/// energized.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Interlock {
    pub coil: String,
    #[serde(alias = "series_nc_of")]
    pub series_nc: String,
}

/// One terminal of the strip, ready for rendering.
#[derive(Debug, Clone, PartialEq)]
pub struct TerminalView {
    pub port: String,
    pub direction: Direction,
    pub device: FieldDevice,
    pub contact: ContactForm,
    /// Terminal voltage: 0 or 24 V for digital terminals; 0 to 10 V for analog inputs/outputs.
    pub voltage: f32,
    /// Whether the field wire at the terminal is energized.
    pub energized: bool,
    /// Physical contact/coil state before wiring faults: true when the contact is closed or the
    /// coil is energized.
    pub contact_closed: bool,
    /// True when the PLC commanded the coil but the hardware NC interlock kept it open.
    pub interlock_blocked: bool,
    pub fault: Option<Fault>,
}

/// Complete render state of the 24 V terminal strip.
#[derive(Debug, Clone, PartialEq)]
pub struct TerminalStripState {
    pub source_plus_voltage: f32,
    pub source_zero_voltage: f32,
    pub terminals: Vec<TerminalView>,
}

impl TerminalStripState {
    pub fn terminal(&self, port: &str) -> Option<&TerminalView> {
        self.terminals.iter().find(|t| t.port == port)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TerminalSpec {
    pub port: &'static str,
    pub device: FieldDevice,
    pub contact: ContactForm,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct TerminalStrip {
    specs: Vec<TerminalSpec>,
    interlocks: Vec<Interlock>,
    blocked: BTreeSet<String>,
}

fn truthy(value: Value) -> bool {
    match value {
        Value::Bool(v) => v,
        Value::Real(v) => v > 0.0,
        _ => false,
    }
}

fn is_lamp(name: &str) -> bool {
    [
        "lamp",
        "red",
        "yellow",
        "green",
        "walk",
        "batch",
        "alarm",
        "full_sign",
        "warning",
    ]
    .iter()
    .any(|prefix| name == *prefix || name.starts_with(&format!("{prefix}_")))
}

fn is_solenoid(name: &str) -> bool {
    ["valve", "dose", "drain", "extend", "reject"]
        .iter()
        .any(|prefix| name == *prefix || name.starts_with(&format!("{prefix}_")))
}

fn device_for(port: &Port) -> FieldDevice {
    let name = port.name;
    let analog = port.kind() == DataType::Real;
    match port.direction {
        Direction::Control => {
            if analog {
                FieldDevice::AnalogTransmitter
            } else if name == "estop" {
                FieldDevice::EmergencyStop
            } else if name == "car" {
                FieldDevice::PnpSensor
            } else if name.starts_with("sel_") || matches!(name, "permit" | "automatic") {
                FieldDevice::Selector
            } else {
                FieldDevice::PushButton
            }
        }
        Direction::Sensor => {
            if analog {
                FieldDevice::AnalogTransmitter
            } else if name == "thermal" {
                FieldDevice::ThermalRelay
            } else if matches!(name, "run1" | "run2") {
                FieldDevice::ContactorAux
            } else if matches!(
                name,
                "low"
                    | "high"
                    | "a_in"
                    | "a_out"
                    | "b_in"
                    | "b_out"
                    | "floor1"
                    | "floor2"
                    | "floor3"
                    | "closed"
                    | "opened"
                    | "opening"
                    | "closing"
                    | "door"
            ) {
                FieldDevice::LimitSwitch
            } else {
                FieldDevice::PnpSensor
            }
        }
        Direction::Actuator => {
            if analog {
                FieldDevice::Drive
            } else if is_lamp(name) {
                FieldDevice::Lamp
            } else if name == "horn" {
                FieldDevice::Horn
            } else if is_solenoid(name) {
                FieldDevice::Solenoid
            } else {
                FieldDevice::ContactorCoil
            }
        }
    }
}

fn contact_for(port: &Port) -> ContactForm {
    match port.direction {
        // Only the emergency stop is a normally closed field contact. A maintained command
        // that powers up at 1 (`permit`, `automatic`) is a switch already operated at rest.
        Direction::Control => {
            if port.name == "estop" {
                ContactForm::NormallyClosed
            } else {
                ContactForm::NormallyOpen
            }
        }
        Direction::Sensor | Direction::Actuator => ContactForm::NormallyOpen,
    }
}

fn panel_specs(panel: &IoPanel) -> BTreeMap<String, (FieldDevice, ContactForm)> {
    let mut map = BTreeMap::new();
    for element in &panel.elements {
        match element.kind {
            IoKind::Button { form, latching } => {
                let device = if latching && form == ContactForm::NormallyClosed {
                    FieldDevice::EmergencyStop
                } else {
                    FieldDevice::PushButton
                };
                map.insert(element.name.clone(), (device, form));
            }
            IoKind::Switch => {
                map.insert(
                    element.name.clone(),
                    (FieldDevice::Selector, ContactForm::NormallyOpen),
                );
            }
            IoKind::Selector { positions } => {
                // One contact per position: the contact closes in the selected position. The
                // first position starts operated (closed), so its signal rests at 1.
                for n in 1..=positions {
                    map.insert(
                        format!("{}_{n}", element.name),
                        (FieldDevice::Selector, ContactForm::NormallyOpen),
                    );
                }
            }
            IoKind::Potentiometer => {
                map.insert(
                    element.name.clone(),
                    (FieldDevice::AnalogTransmitter, ContactForm::NormallyOpen),
                );
            }
            IoKind::Lamp => {
                map.insert(
                    element.name.clone(),
                    (FieldDevice::Lamp, ContactForm::NormallyOpen),
                );
            }
            IoKind::Buzzer => {
                map.insert(
                    element.name.clone(),
                    (FieldDevice::Horn, ContactForm::NormallyOpen),
                );
            }
            IoKind::Display => {
                map.insert(
                    element.name.clone(),
                    (FieldDevice::Drive, ContactForm::NormallyOpen),
                );
            }
            IoKind::Motor => {
                map.insert(
                    element.name.clone(),
                    (FieldDevice::ContactorCoil, ContactForm::NormallyOpen),
                );
            }
            IoKind::Cylinder { limit_switches } => {
                map.insert(
                    element.name.clone(),
                    (FieldDevice::Solenoid, ContactForm::NormallyOpen),
                );
                if limit_switches {
                    map.insert(
                        format!("{}_ret", element.name),
                        (FieldDevice::LimitSwitch, ContactForm::NormallyClosed),
                    );
                    map.insert(
                        format!("{}_ext", element.name),
                        (FieldDevice::LimitSwitch, ContactForm::NormallyOpen),
                    );
                }
            }
        }
    }
    map
}

impl TerminalStrip {
    pub(crate) fn from_ports(ports: &[Port], panel: Option<&IoPanel>) -> Self {
        let panel = panel.map(panel_specs).unwrap_or_default();
        let specs = ports
            .iter()
            .map(|port| {
                let (device, contact) = panel
                    .get(port.name)
                    .copied()
                    .unwrap_or_else(|| (device_for(port), contact_for(port)));
                TerminalSpec {
                    port: port.name,
                    device,
                    contact,
                }
            })
            .collect();
        Self {
            specs,
            interlocks: Vec::new(),
            blocked: BTreeSet::new(),
        }
    }

    pub(crate) fn spec(&self, port: &str) -> Option<&TerminalSpec> {
        self.specs.iter().find(|s| s.port == port)
    }

    pub(crate) fn configure(
        &mut self,
        port: &str,
        device: FieldDevice,
        contact: ContactForm,
    ) -> Result<(), Error> {
        let spec = self
            .specs
            .iter_mut()
            .find(|s| s.port == port)
            .ok_or_else(|| Error::Port(port.into()))?;
        spec.device = device;
        spec.contact = contact;
        Ok(())
    }

    /// NPN sensors sink to 0 V when active; a PNP sensor with an NC contact does the opposite.
    pub(crate) fn inverts_sensor(&self, port: &str) -> bool {
        self.spec(port).is_some_and(|spec| match spec.device {
            FieldDevice::NpnSensor => spec.contact == ContactForm::NormallyOpen,
            FieldDevice::PnpSensor => spec.contact == ContactForm::NormallyClosed,
            _ => false,
        })
    }

    pub(crate) fn add_interlock(&mut self, interlock: Interlock) {
        if !self.interlocks.contains(&interlock) {
            self.interlocks.push(interlock);
        }
    }

    pub(crate) fn interlocks(&self) -> &[Interlock] {
        &self.interlocks
    }

    pub(crate) fn is_blocked(&self, port: &str) -> bool {
        self.blocked.contains(port)
    }

    pub(crate) fn apply_interlocks(&mut self, desired: &mut Signals, ports: &[Port]) {
        self.blocked.clear();
        let before = desired.clone();
        for port in ports {
            if port.direction != Direction::Actuator {
                continue;
            }
            let blocked = self.interlocks.iter().any(|rule| {
                rule.coil == port.name
                    && before
                        .get(rule.series_nc.as_str())
                        .copied()
                        .is_some_and(truthy)
            });
            if blocked && let Some(value) = desired.get_mut(port.name) {
                *value = value.kind().zero();
                self.blocked.insert(port.name.to_owned());
            }
        }
    }
}
