//! Electrical schematic generated from the wiring: an SVG with the control circuit of every
//! plant and, when the plant has a main contactor, the three-phase power circuit.
//! Pure text from the project, so the same project always gives the same drawing.
use crate::{Project, Result};
use clp_plant::{ContactForm, Direction, IoKind};
use std::collections::BTreeMap;
use std::fmt::Write as _;

const WIDTH: f32 = 960.0;
const PITCH: f32 = 84.0;
const INK: &str = "#1b2b3a";
const SUB: &str = "#5b6b7a";
const PLUS: &str = "#b03a2e";
const MINUS: &str = "#1f5fa8";

/// Kind of field device drawn for a port.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Symbol {
    /// Push button whose contact is open at rest and closes while pressed (signal 1).
    Push,
    /// Push button with a normally closed contact: signal 1 at rest, 0 while pressed.
    PushNc,
    Selector,
    Sensor,
    /// Overload relay auxiliary contact (97-98): closes, signal 1, when the bimetal trips.
    Thermal,
    Analog,
    Coil,
    Lamp,
    Horn,
    Solenoid,
    Drive,
}

impl Symbol {
    /// Letter of the device designation (S, B, F, K, H, Y or U).
    pub fn letter(self) -> char {
        match self {
            Self::Push | Self::PushNc | Self::Selector => 'S',
            Self::Sensor | Self::Analog => 'B',
            Self::Thermal => 'F',
            Self::Coil => 'K',
            Self::Lamp | Self::Horn => 'H',
            Self::Solenoid => 'Y',
            Self::Drive => 'U',
        }
    }
}

/// Whether a control port is wired as a normally closed contact (it rests at 1). Only the
/// emergency stop is: `stop` and the thermal relay send 1 when actuated. The plant panel
/// takes the NA/NF legend of its pushbuttons from here, so it cannot disagree with the
/// electrical view.
pub fn control_rests_closed(port: &str) -> bool {
    port == "estop"
}

/// `rests_on` is the power-up value of the signal. A pushbutton rests at 0 and returns there by
/// itself, so a command that powers up at 1 (the oven's AUTO/MANUAL switch, the lift's permit) is
/// a maintained switch that stays where the student leaves it, unless it is the NC emergency stop.
fn input_symbol(port: &str, analog: bool, control: bool, rests_on: bool) -> Symbol {
    match (control, analog) {
        // A setpoint or manual-output slider is an analog signal, not a pushbutton.
        (true, true) => Symbol::Analog,
        (true, false) if control_rests_closed(port) => Symbol::PushNc,
        (true, false) if port.starts_with("sel_") || rests_on => Symbol::Selector,
        // The car in front of the gate is a photocell that the panel lets the student simulate.
        (true, false) if port == "car" => Symbol::Sensor,
        (true, false) => Symbol::Push,
        (false, true) => Symbol::Analog,
        (false, false) if port == "thermal" => Symbol::Thermal,
        (false, false) => Symbol::Sensor,
    }
}

/// Symbol of each command port of a free panel, taken from the kind of its device: a pushbutton
/// is a momentary NO or NC contact, a switch and every position of a selector are maintained.
/// It does not depend on the power-up value or on the port name. Analog commands are left to
/// [`input_symbol`].
fn panel_symbols(project: &Project) -> BTreeMap<String, Symbol> {
    let mut symbols = BTreeMap::new();
    for element in project.panel.iter().flat_map(|p| &p.elements) {
        let symbol = match element.kind {
            IoKind::Button {
                form: ContactForm::NormallyClosed,
                ..
            } => Symbol::PushNc,
            IoKind::Button { .. } => Symbol::Push,
            IoKind::Switch | IoKind::Selector { .. } => Symbol::Selector,
            _ => continue,
        };
        for port in element.ports() {
            symbols.insert(port.name, symbol);
        }
    }
    symbols
}

/// Indicator lamps of the plants. A name that starts with one of these prefixes is a lamp too.
const LAMP_PORTS: [&str; 4] = ["batch", "alarm", "full_sign", "warning"];

fn output_symbol(port: &str, analog: bool) -> Symbol {
    let lamp = ["lamp", "red", "yellow", "green", "walk"];
    let solenoid = ["valve", "dose", "drain", "extend", "reject"];
    if analog {
        Symbol::Drive
    } else if LAMP_PORTS.contains(&port) || lamp.iter().any(|p| port.starts_with(p)) {
        Symbol::Lamp
    } else if port == "horn" {
        Symbol::Horn
    } else if solenoid.iter().any(|p| port.starts_with(p)) {
        Symbol::Solenoid
    } else {
        Symbol::Coil
    }
}

/// A device of the control circuit: a port wired to a PLC address, with its designation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// Port of the plant the device belongs to (`start`, `motor`...).
    pub port: &'static str,
    /// PLC address written the way the profile writes it.
    pub address: String,
    pub symbol: Symbol,
    /// The contact is closed at rest (the port rests at 1). The contact is always drawn closed
    /// exactly while the signal is 1, so only a device that rests at 1 gets the normally
    /// closed mark.
    pub normally_closed: bool,
    /// Designation such as `S1`, `K1` or `H2`.
    pub name: String,
    /// The program's tag for the address, or the port name in capitals.
    pub label: String,
}

/// What the main contactor of a motor plant drives, for the power circuit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Motor {
    pub thermal: bool,
    pub star_delta: bool,
}

/// Structured form of the schematic: the devices on each side of the PLC and the motor circuit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Electrical {
    pub inputs: Vec<Device>,
    pub outputs: Vec<Device>,
    pub motor: Option<Motor>,
}

/// Devices of `project` as the schematic draws them, for views that animate the same circuit.
pub fn electrical(project: &Project) -> Result<Electrical> {
    let (inputs, outputs) = devices(project)?;
    let motor = has(&outputs, "main").then(|| Motor {
        thermal: has(&inputs, "thermal"),
        star_delta: has(&outputs, "star") && has(&outputs, "delta"),
    });
    Ok(Electrical {
        inputs,
        outputs,
        motor,
    })
}

#[derive(Default)]
struct Svg(String);

impl Svg {
    fn raw(&mut self, text: String) {
        self.0.push_str(&text);
        self.0.push('\n');
    }
    fn line(&mut self, a: (f32, f32), b: (f32, f32), color: &str, width: f32) {
        self.raw(format!(
            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{color}\" stroke-width=\"{width}\"/>",
            a.0, a.1, b.0, b.1
        ));
    }
    fn wire(&mut self, a: (f32, f32), b: (f32, f32)) {
        self.line(a, b, INK, 1.5);
    }
    fn dashed(&mut self, a: (f32, f32), b: (f32, f32)) {
        self.raw(format!(
            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{SUB}\" stroke-width=\"1\" stroke-dasharray=\"4 3\"/>",
            a.0, a.1, b.0, b.1
        ));
    }
    fn dot(&mut self, x: f32, y: f32, r: f32) {
        self.raw(format!(
            "<circle cx=\"{x}\" cy=\"{y}\" r=\"{r}\" fill=\"{INK}\"/>"
        ));
    }
    fn ring(&mut self, x: f32, y: f32, r: f32) {
        self.raw(format!(
            "<circle cx=\"{x}\" cy=\"{y}\" r=\"{r}\" fill=\"#ffffff\" stroke=\"{INK}\" stroke-width=\"1.5\"/>"
        ));
    }
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.raw(format!(
            "<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" fill=\"#ffffff\" stroke=\"{INK}\" stroke-width=\"1.5\"/>"
        ));
    }
    fn text(&mut self, x: f32, y: f32, anchor: &str, size: f32, color: &str, text: &str) {
        self.raw(format!(
            "<text x=\"{x}\" y=\"{y}\" text-anchor=\"{anchor}\" font-size=\"{size}\" fill=\"{color}\">{}</text>",
            escape(text)
        ));
    }
    fn bold(&mut self, x: f32, y: f32, anchor: &str, text: &str) {
        self.raw(format!(
            "<text x=\"{x}\" y=\"{y}\" text-anchor=\"{anchor}\" font-size=\"13\" font-weight=\"bold\" fill=\"{INK}\">{}</text>",
            escape(text)
        ));
    }

    /// Switch contact on a horizontal wire from `x` to `x + 80`; `nc` adds the normally closed bar.
    fn contact(&mut self, x: f32, y: f32, nc: bool) {
        self.wire((x, y), (x + 25.0, y));
        self.wire((x + 55.0, y), (x + 80.0, y));
        self.ring(x + 25.0, y, 2.5);
        self.ring(x + 55.0, y, 2.5);
        self.wire((x + 25.0, y), (x + 53.0, y - 16.0));
        if nc {
            self.wire((x + 55.0, y - 18.0), (x + 55.0, y - 2.0));
        }
    }

    fn symbol(&mut self, x: f32, y: f32, device: &Device) {
        let (symbol, name) = (device.symbol, device.name.as_str());
        match symbol {
            Symbol::Push | Symbol::PushNc | Symbol::Selector | Symbol::Thermal => {
                self.contact(x, y, device.normally_closed);
                match symbol {
                    Symbol::Thermal => {
                        self.raw(format!(
                            "<polyline points=\"{},{} {},{} {},{} {},{}\" fill=\"none\" stroke=\"{INK}\" stroke-width=\"1.2\"/>",
                            x + 30.0, y - 24.0, x + 36.0, y - 32.0, x + 44.0, y - 24.0, x + 50.0, y - 32.0
                        ));
                        self.text(x + 60.0, y - 24.0, "start", 9.0, SUB, "97-98");
                    }
                    Symbol::Selector => {
                        self.dashed((x + 40.0, y - 8.0), (x + 40.0, y - 26.0));
                        self.ring(x + 40.0, y - 30.0, 4.0);
                    }
                    _ => {
                        self.dashed((x + 40.0, y - 8.0), (x + 40.0, y - 26.0));
                        self.wire((x + 32.0, y - 26.0), (x + 48.0, y - 26.0));
                    }
                }
            }
            Symbol::Sensor => {
                self.wire((x, y), (x + 22.0, y));
                self.wire((x + 58.0, y), (x + 80.0, y));
                self.raw(format!(
                    "<polygon points=\"{},{} {},{} {},{} {},{}\" fill=\"#ffffff\" stroke=\"{INK}\" stroke-width=\"1.5\"/>",
                    x + 40.0, y - 18.0, x + 58.0, y, x + 40.0, y + 18.0, x + 22.0, y
                ));
                self.text(x + 40.0, y + 4.0, "middle", 11.0, INK, "B");
            }
            Symbol::Analog => {
                self.wire((x, y), (x + 22.0, y));
                self.wire((x + 58.0, y), (x + 80.0, y));
                self.ring(x + 40.0, y, 18.0);
                self.text(x + 40.0, y + 4.0, "middle", 10.0, INK, "mA");
            }
            Symbol::Coil | Symbol::Solenoid => {
                self.wire((x, y), (x + 20.0, y));
                self.wire((x + 60.0, y), (x + 80.0, y));
                self.rect(x + 20.0, y - 15.0, 40.0, 30.0);
                if symbol == Symbol::Solenoid {
                    self.wire((x + 28.0, y - 15.0), (x + 28.0, y + 15.0));
                }
                self.text(x + 42.0, y + 4.0, "middle", 12.0, INK, name);
            }
            Symbol::Lamp | Symbol::Horn => {
                self.wire((x, y), (x + 26.0, y));
                self.wire((x + 54.0, y), (x + 80.0, y));
                self.ring(x + 40.0, y, 14.0);
                if symbol == Symbol::Lamp {
                    self.wire((x + 30.0, y - 10.0), (x + 50.0, y + 10.0));
                    self.wire((x + 50.0, y - 10.0), (x + 30.0, y + 10.0));
                } else {
                    self.text(x + 40.0, y + 4.0, "middle", 10.0, INK, "HA");
                }
            }
            Symbol::Drive => {
                self.wire((x, y), (x + 15.0, y));
                self.wire((x + 65.0, y), (x + 80.0, y));
                self.rect(x + 15.0, y - 15.0, 50.0, 30.0);
                self.text(x + 40.0, y + 4.0, "middle", 12.0, INK, name);
            }
        }
    }

    /// Vertical switch contact between `y0` and `y0 + 34`.
    fn vertical_contact(&mut self, x: f32, y0: f32) {
        self.wire((x, y0), (x, y0 + 8.0));
        self.wire((x, y0 + 26.0), (x, y0 + 34.0));
        self.wire((x, y0 + 26.0), (x + 12.0, y0 + 10.0));
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Contactor numbers follow the usual order of a direct or star-delta starter.
fn designations(devices: &mut [Device]) {
    let fixed = |device: &Device| match (device.port, device.symbol) {
        ("main", Symbol::Coil) | (_, Symbol::Thermal) => Some(1),
        ("star", Symbol::Coil) => Some(2),
        ("delta", Symbol::Coil) => Some(3),
        _ => None,
    };
    let mut taken: Vec<(char, u32)> = devices
        .iter()
        .filter_map(|d| Some((d.symbol.letter(), fixed(d)?)))
        .collect();
    for device in devices.iter_mut() {
        let letter = device.symbol.letter();
        let number = fixed(device).unwrap_or_else(|| {
            let free = (1..)
                .find(|n| !taken.contains(&(letter, *n)))
                .unwrap_or(u32::MAX);
            taken.push((letter, free));
            free
        });
        device.name = format!("{letter}{number}");
    }
}

fn devices(project: &Project) -> Result<(Vec<Device>, Vec<Device>)> {
    let engine = project.engine()?;
    let (mut inputs, mut outputs) = (vec![], vec![]);
    let free_symbols = panel_symbols(project);
    for port in engine.ports() {
        let Some(address) = project.wiring.get(port.name) else {
            continue;
        };
        let analog = !matches!(port.initial, clp_core::Value::Bool(_));
        let tag = project
            .tags
            .iter()
            .find(|(_, value)| value.eq_ignore_ascii_case(address))
            .map(|(name, _)| name.clone());
        let control = port.direction == Direction::Control;
        let symbol = if port.direction == Direction::Actuator {
            output_symbol(port.name, analog)
        } else if let Some(&symbol) = free_symbols.get(port.name) {
            symbol
        } else {
            input_symbol(
                port.name,
                analog,
                control,
                port.initial == clp_core::Value::Bool(true),
            )
        };
        let device = Device {
            port: port.name,
            address: address.clone(),
            symbol,
            normally_closed: matches!(symbol, Symbol::PushNc)
                && port.initial == clp_core::Value::Bool(true),
            name: String::new(),
            label: tag.unwrap_or_else(|| port.name.to_uppercase()),
        };
        if port.direction == Direction::Actuator {
            outputs.push(device);
        } else {
            inputs.push(device);
        }
    }
    let mut all: Vec<Device> = inputs.into_iter().chain(outputs).collect();
    designations(&mut all);
    let split = all.iter().position(|d| {
        matches!(
            d.symbol,
            Symbol::Coil | Symbol::Lamp | Symbol::Horn | Symbol::Solenoid | Symbol::Drive
        )
    });
    let outputs = split.map_or_else(Vec::new, |i| all.split_off(i));
    Ok((all, outputs))
}

/// Control circuit: 24 V rail, input devices, the PLC terminals, loads and the 0 V rail.
fn control(svg: &mut Svg, top: f32, inputs: &[Device], outputs: &[Device], profile: &str) -> f32 {
    let rows = inputs.len().max(outputs.len()).max(1);
    let height = 70.0 + rows as f32 * PITCH;
    svg.bold(30.0, top + 4.0, "start", "Circuito de comando · 24 V CC");
    svg.line((30.0, top + 20.0), (30.0, top + height - 10.0), PLUS, 3.0);
    svg.line(
        (930.0, top + 20.0),
        (930.0, top + height - 10.0),
        MINUS,
        3.0,
    );
    svg.text(30.0, top + 16.0, "middle", 11.0, PLUS, "+24 V");
    svg.text(930.0, top + 16.0, "middle", 11.0, MINUS, "0 V");
    svg.rect(390.0, top + 24.0, 160.0, height - 50.0);
    svg.bold(470.0, top + 46.0, "middle", "CLP");
    svg.text(470.0, top + 62.0, "middle", 11.0, SUB, profile);
    for (i, device) in inputs.iter().enumerate() {
        let y = top + 70.0 + i as f32 * PITCH;
        svg.wire((30.0, y), (110.0, y));
        svg.dot(30.0, y, 3.0);
        svg.symbol(110.0, y, device);
        svg.wire((190.0, y), (390.0, y));
        svg.bold(
            150.0,
            y + 30.0,
            "middle",
            &format!("{} · {}", device.name, device.label),
        );
        svg.text(150.0, y + 41.0, "middle", 11.0, SUB, device.port);
        svg.text(382.0, y - 5.0, "end", 11.0, INK, &device.address);
    }
    for (i, device) in outputs.iter().enumerate() {
        let y = top + 70.0 + i as f32 * PITCH;
        svg.wire((550.0, y), (700.0, y));
        svg.symbol(700.0, y, device);
        svg.wire((780.0, y), (930.0, y));
        svg.dot(930.0, y, 3.0);
        svg.bold(
            740.0,
            y + 30.0,
            "middle",
            &format!("{} · {}", device.name, device.label),
        );
        svg.text(740.0, y + 41.0, "middle", 11.0, SUB, device.port);
        svg.text(558.0, y - 5.0, "start", 11.0, INK, &device.address);
    }
    height
}

fn has(devices: &[Device], name: &str) -> bool {
    devices.iter().any(|d| d.port == name)
}

/// Three-phase power circuit: breaker, contactors, overload relay and motor.
fn power(svg: &mut Svg, top: f32, outputs: &[Device], thermal: bool) -> f32 {
    let star_delta = has(outputs, "star") && has(outputs, "delta");
    let cx = 300.0;
    let xs = [cx - 50.0, cx, cx + 50.0];
    let left = xs[0] - 24.0;
    svg.bold(30.0, top + 4.0, "start", "Circuito de força · 3~ 380 V");
    let edge = top + 270.0;
    let bottom_edge = edge + if star_delta { 72.0 } else { 50.0 };
    for (x, phase) in xs.iter().zip(["L1", "L2", "L3"]) {
        svg.text(*x, top + 26.0, "middle", 12.0, INK, phase);
        svg.wire((*x, top + 32.0), (*x, edge));
    }
    let mut level = top + 62.0;
    let mut stage = |svg: &mut Svg, name: &str, label: &str| {
        for x in xs {
            svg.vertical_contact(x, level);
        }
        svg.dashed((xs[0] + 6.0, level + 18.0), (xs[2] + 6.0, level + 18.0));
        svg.bold(left, level + 18.0, "end", name);
        svg.text(left, level + 32.0, "end", 11.0, SUB, label);
        level += 60.0;
    };
    stage(svg, "Q1", "disjuntor-motor");
    stage(svg, "K1", "contator principal");
    if thermal {
        for x in xs {
            svg.rect(x - 9.0, level, 18.0, 30.0);
        }
        svg.bold(left, level + 15.0, "end", "F1");
        svg.text(left, level + 29.0, "end", 11.0, SUB, "relé térmico");
    }
    svg.rect(cx - 80.0, edge, 160.0, bottom_edge - edge);
    let middle = edge + (bottom_edge - edge) / 2.0;
    svg.ring(cx, middle, 14.0);
    svg.bold(cx, middle + 5.0, "middle", "M");
    svg.text(cx + 58.0, middle + 4.0, "middle", 12.0, INK, "3~");
    for (x, name) in xs.iter().zip(["U1", "V1", "W1"]) {
        svg.dot(*x, edge, 3.0);
        svg.text(*x + 8.0, edge + 14.0, "start", 10.0, SUB, name);
    }
    if !star_delta {
        return bottom_edge;
    }
    for (x, name) in xs.iter().zip(["W2", "U2", "V2"]) {
        svg.dot(*x, bottom_edge, 3.0);
        svg.text(*x + 8.0, bottom_edge - 8.0, "start", 10.0, SUB, name);
    }
    // K2 shorts W2, U2 and V2; K3 joins the end of each winding to the start of the next one.
    let k2 = bottom_edge + 40.0;
    for x in xs {
        svg.wire((x, bottom_edge), (x, k2));
        svg.vertical_contact(x, k2);
        svg.wire((x, k2 + 34.0), (x, k2 + 44.0));
    }
    svg.wire((xs[0], k2 + 44.0), (xs[2], k2 + 44.0));
    svg.dot(cx, k2 + 44.0, 3.0);
    svg.dashed((xs[0] + 6.0, k2 + 18.0), (xs[2] + 6.0, k2 + 18.0));
    svg.bold(left, k2 + 18.0, "end", "K2");
    svg.text(left, k2 + 32.0, "end", 11.0, SUB, "contator estrela");
    let last = cx + 110.0 + 72.0;
    for (i, x) in xs.iter().enumerate() {
        let col = cx + 110.0 + i as f32 * 36.0;
        let high = edge - 14.0 - 8.0 * i as f32;
        let low = bottom_edge + 10.0 + 8.0 * i as f32;
        svg.wire((*x, high), (col, high));
        svg.wire((col, high), (col, edge + 6.0));
        svg.vertical_contact(col, edge + 6.0);
        svg.wire((col, edge + 40.0), (col, low));
        svg.wire((col, low), (*x, low));
        svg.dot(*x, high, 3.0);
        svg.dot(*x, low, 3.0);
    }
    svg.dashed((cx + 116.0, edge + 24.0), (last + 6.0, edge + 24.0));
    svg.bold(last + 26.0, edge + 22.0, "start", "K3");
    svg.text(
        last + 26.0,
        edge + 36.0,
        "start",
        11.0,
        SUB,
        "contator triângulo",
    );
    k2 + 44.0
}

/// Builds the schematic of `project` as a standalone SVG document.
pub fn schematic(project: &Project) -> Result<String> {
    let scenario = project.scenario()?;
    let (inputs, outputs) = devices(project)?;
    let motor = has(&outputs, "main");
    let thermal = has(&inputs, "thermal");
    let mut svg = Svg::default();
    let mut y = 56.0;
    if motor {
        y = power(&mut svg, y, &outputs, thermal) + 40.0;
    }
    let height = y + control(&mut svg, y, &inputs, &outputs, &project.profile.name) + 24.0;
    let mut head = String::new();
    let _ = writeln!(
        head,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{WIDTH}\" height=\"{height}\" viewBox=\"0 0 {WIDTH} {height}\" font-family=\"DejaVu Sans, Arial, sans-serif\">"
    );
    let _ = writeln!(
        head,
        "<rect width=\"100%\" height=\"100%\" fill=\"#ffffff\"/>"
    );
    let _ = writeln!(
        head,
        "<text x=\"30\" y=\"30\" font-size=\"18\" font-weight=\"bold\" fill=\"{INK}\">{}</text>",
        escape(&format!("Esquema elétrico · {}", scenario.name))
    );
    Ok(format!("{head}{}</svg>\n", svg.0))
}
