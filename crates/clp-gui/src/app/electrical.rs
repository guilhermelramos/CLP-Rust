//! "Visão elétrica": the plant as a panel drawing. Three views of the same signals: the control
//! circuit (push buttons, sensors, the PLC terminals and the loads), the command diagram that
//! mirrors the Ladder program with relay symbols, and the three-phase power circuit.
use super::*;
use crate::plant_view::electrical::{self as sym, Actuator, HALF, Ink};
use crate::plant_view::power::{self, Part, PowerState, Xf};
use clp_core::{Node, Operation};
use clp_plant::{ContactForm, IoKind};
use clp_scenario::{DeviceSymbol, Electrical, ElectricalDevice};
use eframe::egui::{Align2, Pos2, Rect, Vec2, pos2};
use std::hash::{DefaultHasher, Hash, Hasher};

/// Width of one column of the command diagram, squeezed to fit a narrow panel.
const COL_MAX: f32 = 78.0;
const COL_MIN: f32 = 54.0;
const ROW: f32 = 58.0;
const PITCH: f32 = 66.0;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum View {
    #[default]
    Control,
    Command,
    Power,
}

/// What the view remembers between frames.
#[derive(Default)]
pub(super) struct ElectricalState {
    pub(super) view: View,
    cache: Option<(u64, Option<Electrical>)>,
    /// Space the power circuit was offered and the size it took, to prove it is not clipped.
    pub(super) power_fit: Option<(Vec2, Vec2)>,
}

/// What a click on a drawn device does.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Action {
    None,
    Press { port: String, rest: bool },
    Toggle(String),
    Select(String),
    Rung(usize),
}

struct Hit {
    rect: Rect,
    address: Option<Address>,
    tip: String,
    action: Action,
}

fn truth(value: Value) -> bool {
    match value {
        Value::Bool(b) => b,
        Value::Real(r) => r > 0.0,
        _ => false,
    }
}

fn is_coil(op: &str) -> bool {
    matches!(op, "COIL" | "NOT_COIL" | "SET" | "RESET")
}

fn is_contact(op: &str) -> bool {
    matches!(op, "NO" | "NC" | "P" | "N")
}

fn unit_size(element: &Element) -> (f32, f32) {
    match element {
        Element::Block { op, .. } => (
            if is_coil(op) || is_contact(op) {
                1.0
            } else {
                1.7
            },
            1.0,
        ),
        Element::Parallel(paths) => {
            let (mut width, mut rows) = (1.0_f32, 0.0);
            for path in paths {
                let (w, h) = series_unit(path);
                width = width.max(w);
                rows += h;
            }
            (width + 0.3, rows.max(1.0))
        }
    }
}

fn series_unit(items: &[Element]) -> (f32, f32) {
    items.iter().fold((0.0_f32, 1.0_f32), |(w, h), el| {
        let (ew, eh) = unit_size(el);
        (w + ew, h.max(eh))
    })
}

fn ink_of(p: Palette) -> Ink {
    Ink {
        idle: p.sub,
        live: p.live,
        warm: p.amber,
        text: p.ink,
    }
}

impl Workbench {
    /// Devices of the project, rebuilt only when the wiring or the tags change.
    fn electrical_model(&mut self) -> Option<Electrical> {
        let project = &self.editor.project;
        let mut hasher = DefaultHasher::new();
        project.wiring.hash(&mut hasher);
        project.tags.hash(&mut hasher);
        project
            .scenario()
            .map(|s| s.plant.to_string())
            .ok()
            .hash(&mut hasher);
        let key = hasher.finish();
        if self
            .electrical
            .cache
            .as_ref()
            .is_none_or(|(k, _)| *k != key)
        {
            let model = clp_scenario::electrical(&self.editor.project).ok();
            self.electrical.cache = Some((key, model));
        }
        self.electrical.cache.as_ref().and_then(|(_, m)| m.clone())
    }

    fn signal_of(&self, port: &str) -> (Option<Address>, Value) {
        let address = self.sim.links.get(port).copied();
        let value = address
            .and_then(|a| self.sim.plc.memory.read(a).ok())
            .unwrap_or(Value::Bool(false));
        (address, value)
    }

    fn online(&self) -> bool {
        self.compiled == Some(self.editor.revision) && self.sim.plc.mode() == Mode::Run
    }

    pub(super) fn electrical_panel(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        ui.label(label("Visão elétrica", 16.0, p.ink));
        ui.label(label(
            "As mesmas tags da planta e do Ladder, vistas como num painel de comando. O fio acende quando o sinal vale 1.",
            12.0,
            p.sub,
        ));
        let Some(model) = self.electrical_model() else {
            ui.add_space(8.0);
            ui.label(label(
                "Este projeto ainda não tem ligações para desenhar. Ligue as portas da planta aos endereços do CLP.",
                12.5,
                p.sub,
            ));
            return;
        };
        ui.horizontal(|ui| {
            for (view, name) in [
                (View::Control, "Painel de comando"),
                (View::Command, "Diagrama de comando"),
                (View::Power, "Força"),
            ] {
                if view == View::Power && model.motor.is_none() {
                    continue;
                }
                if tab(ui, self.electrical.view == view, name) {
                    self.electrical.view = view;
                }
            }
        });
        ui.separator();
        let view = if self.electrical.view == View::Power && model.motor.is_none() {
            View::Control
        } else {
            self.electrical.view
        };
        ScrollArea::both()
            .id_salt("electrical")
            .auto_shrink([false; 2])
            .show(ui, |ui| match view {
                View::Control => self.control_view(ui, &model),
                View::Command => self.command_view(ui, &model),
                View::Power => self.power_view(ui, &model),
            });
    }

    /// Draw the hit areas, show the tips, link the hover with the Ladder and run the clicks.
    fn electrical_hits(&mut self, ui: &mut Ui, hits: Vec<Hit>) {
        let p = palette(ui);
        let mut clicked = None;
        for (i, hit) in hits.into_iter().enumerate() {
            let linked = hit
                .address
                .zip(self.hovered_address)
                .is_some_and(|(a, h)| grid::same_instance(a, h));
            if linked {
                ui.painter().rect_stroke(
                    hit.rect.expand(3.0),
                    5.0,
                    Stroke::new(2.0, p.blue),
                    egui::StrokeKind::Outside,
                );
            }
            let id = egui::Id::NULL.with(("electrical-hit", i));
            let mut response = ui.interact(hit.rect, id, egui::Sense::click());
            if !matches!(hit.action, Action::None) {
                response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
            if response.hovered()
                && let Some(a) = hit.address
            {
                self.next_hovered_address = Some(a);
            }
            response.clone().on_hover_text(hit.tip);
            if response.clicked() {
                clicked = Some(hit.action);
            }
        }
        match clicked {
            Some(Action::Press { port, rest }) => self.pulse(&port, rest),
            Some(Action::Toggle(port)) => self.toggle_control(&port),
            Some(Action::Select(port)) => self.select_control(&port),
            Some(Action::Rung(rung)) => self.show_rung(rung),
            _ => {}
        }
    }

    fn show_rung(&mut self, rung: usize) {
        if self.page == Page::Text && !self.commit_text() {
            return;
        }
        if self.page != Page::Ladder {
            self.page = Page::Ladder;
            self.source = formatted_program(&self.editor.project);
        }
        self.editor.selected = Cursor::root(rung, 0);
        self.scroll_to_rung = Some(rung);
    }

    fn device_action(&self, device: &ElectricalDevice) -> (Action, &'static str) {
        let control = self
            .sim
            .plant
            .ports()
            .iter()
            .any(|port| port.name == device.port && port.direction == Direction::Control);
        if !control {
            return (Action::None, "");
        }
        if device.symbol == DeviceSymbol::Analog {
            return (Action::None, "Ajuste este valor no painel da planta.");
        }
        if self.sim.panel.is_some() {
            return self.free_device_action(device.port);
        }
        if matches!(
            device.port,
            "permit" | "automatic" | "estop" | "sel_manual" | "sel_auto" | "car"
        ) {
            (
                Action::Toggle(device.port.to_owned()),
                "Clique para ligar ou desligar.",
            )
        } else {
            (
                Action::Press {
                    port: device.port.to_owned(),
                    rest: false,
                },
                "Clique para apertar (pulso de 180 ms).",
            )
        }
    }

    /// Free-panel devices know their own contact form and latching behaviour.
    fn free_device_action(&self, port: &str) -> (Action, &'static str) {
        let Some(kind) = self.sim.panel.as_ref().and_then(|panel| {
            panel.elements.iter().find_map(|element| {
                element
                    .ports()
                    .iter()
                    .any(|p| p.name == port)
                    .then_some(element.kind)
            })
        }) else {
            return (Action::None, "");
        };
        match kind {
            IoKind::Button { latching: true, .. } => (
                Action::Toggle(port.to_owned()),
                "Clique para alternar o botão com retenção.",
            ),
            IoKind::Button {
                form,
                latching: false,
            } => (
                Action::Press {
                    port: port.to_owned(),
                    rest: form == ContactForm::NormallyClosed,
                },
                "Clique para apertar (pulso de 180 ms).",
            ),
            IoKind::Switch => (
                Action::Toggle(port.to_owned()),
                "Clique para ligar ou desligar.",
            ),
            IoKind::Selector { .. } => (
                Action::Select(port.to_owned()),
                "Clique para escolher esta posição da seletora.",
            ),
            IoKind::Potentiometer => (Action::None, "Ajuste este valor no painel da planta."),
            _ => (Action::None, ""),
        }
    }

    fn device_tip(&self, device: &ElectricalDevice, value: Value, extra: &str) -> String {
        let state = match (device.symbol, value) {
            (DeviceSymbol::Analog | DeviceSymbol::Drive, Value::Real(r)) => format!("{r:.1}"),
            (DeviceSymbol::PushNc, v) if truth(v) => "1 (repouso)".to_owned(),
            (DeviceSymbol::PushNc, _) => "0 (acionado)".to_owned(),
            (_, v) if truth(v) => "1 (acionado)".to_owned(),
            _ => "0 (repouso)".to_owned(),
        };
        let nf = match device.symbol {
            DeviceSymbol::PushNc => {
                "\nContato NF: fechado em repouso (sinal 1), abre quando o botão é acionado (sinal 0)."
            }
            DeviceSymbol::Push if device.port == "stop" => {
                "\nA planta manda 1 enquanto o botão está apertado: o contato fecha ao apertar, e o Ladder usa NC para parar. Na indústria a parada costuma ser ligada NF por segurança."
            }
            DeviceSymbol::Thermal => {
                "\nContato auxiliar 97-98 do relé térmico: fecha (sinal 1) quando o bimetal dispara, e o Ladder usa NC."
            }
            _ => "",
        };
        format!(
            "{} · {} ({})\nSinal: {state}{nf}\n{extra}\nPassar o mouse realça a tag no Ladder.",
            device.name, device.label, device.address
        )
    }

    fn control_view(&mut self, ui: &mut Ui, model: &Electrical) {
        let p = palette(ui);
        let mut hits = Vec::new();
        let ink = ink_of(p);
        let rows = model.inputs.len().max(model.outputs.len()).max(1);
        let width = ui.available_width().max(360.0);
        let (rect, _) = ui.allocate_exact_size(
            vec2(width, 52.0 + rows as f32 * PITCH),
            egui::Sense::hover(),
        );
        let painter = ui.painter_at(rect);
        let powered = self.sim.plant.powered();
        let (left, right) = (rect.left() + 16.0, rect.right() - 16.0);
        let clp = Rect::from_center_size(
            pos2(
                rect.center().x,
                rect.top() + 26.0 + rows as f32 * PITCH * 0.5,
            ),
            vec2((width * 0.26).clamp(84.0, 124.0), rows as f32 * PITCH - 8.0),
        );
        let top = rect.top() + 26.0;
        painter.text(
            pos2(left, rect.top() + 6.0),
            Align2::LEFT_CENTER,
            "+24 V",
            bold(11.0),
            p.red,
        );
        painter.text(
            pos2(right, rect.top() + 6.0),
            Align2::RIGHT_CENTER,
            "0 V",
            bold(11.0),
            p.blue,
        );
        painter.line_segment(
            [pos2(left, top), pos2(left, rect.bottom() - 8.0)],
            Stroke::new(3.0, p.red),
        );
        painter.line_segment(
            [pos2(right, top), pos2(right, rect.bottom() - 8.0)],
            Stroke::new(3.0, p.blue),
        );
        painter.rect_filled(clp, 6.0, p.pale);
        painter.rect_stroke(clp, 6.0, Stroke::new(1.5, p.sub), egui::StrokeKind::Inside);
        painter.text(
            clp.center_top() + vec2(0.0, 14.0),
            Align2::CENTER_CENTER,
            "CLP",
            bold(14.0),
            p.ink,
        );
        let row_y = |i: usize| top + 30.0 + i as f32 * PITCH + 14.0;
        let in_x = (left + clp.left()) * 0.5;
        for (i, device) in model.inputs.iter().enumerate() {
            let y = row_y(i);
            let (address, value) = self.signal_of(device.port);
            let on = truth(value);
            let c = pos2(in_x, y);
            sym::wire(&painter, pos2(left, y), c - vec2(HALF, 0.0), powered, ink);
            sym::junction(&painter, pos2(left, y), powered, ink);
            sym::device(&painter, device.symbol, c, on, device.normally_closed, ink);
            sym::wire(
                &painter,
                c + vec2(HALF, 0.0),
                pos2(clp.left(), y),
                on && powered,
                ink,
            );
            painter.text(
                pos2(clp.left() - 4.0, y - 8.0),
                Align2::RIGHT_CENTER,
                &device.address,
                egui::FontId::monospace(10.5),
                p.ink,
            );
            self.device_caption(&painter, device, c, p);
            let (action, hint) = self.device_action(device);
            hits.push(Hit {
                rect: Rect::from_center_size(c, vec2(HALF * 2.0 + 6.0, 44.0)),
                address,
                tip: self.device_tip(device, value, hint),
                action,
            });
        }
        let out_x = (clp.right() + right) * 0.5;
        for (i, device) in model.outputs.iter().enumerate() {
            let y = row_y(i);
            let (address, value) = self.signal_of(device.port);
            let on = truth(value);
            let c = pos2(out_x, y);
            sym::wire(&painter, pos2(clp.right(), y), c - vec2(HALF, 0.0), on, ink);
            sym::device(&painter, device.symbol, c, on, false, ink);
            sym::wire(&painter, c + vec2(HALF, 0.0), pos2(right, y), on, ink);
            sym::junction(&painter, pos2(right, y), on, ink);
            painter.text(
                pos2(clp.right() + 4.0, y - 8.0),
                Align2::LEFT_CENTER,
                &device.address,
                egui::FontId::monospace(10.5),
                p.ink,
            );
            self.device_caption(&painter, device, c, p);
            hits.push(Hit {
                rect: Rect::from_center_size(c, vec2(HALF * 2.0 + 6.0, 44.0)),
                address,
                tip: self.device_tip(device, value, ""),
                action: Action::None,
            });
        }
        self.electrical_hits(ui, hits);
    }

    fn device_caption(
        &self,
        painter: &egui::Painter,
        device: &ElectricalDevice,
        c: Pos2,
        p: Palette,
    ) {
        painter.text(
            c + vec2(0.0, 22.0),
            Align2::CENTER_CENTER,
            format!("{} · {}", device.name, device.label),
            bold(11.5),
            p.ink,
        );
        painter.text(
            c + vec2(0.0, 35.0),
            Align2::CENTER_CENTER,
            super::process::caption(device.port),
            egui::FontId::proportional(10.5),
            p.sub,
        );
    }

    fn power_view(&mut self, ui: &mut Ui, model: &Electrical) {
        let p = palette(ui);
        let ink = ink_of(p);
        let Some(motor) = model.motor else {
            return;
        };
        let layout = power::layout(motor.thermal, motor.star_delta);
        let state = PowerState {
            supply: self.sim.plant.powered(),
            k1: truth(self.signal_of("main").1),
            k2: motor.star_delta && truth(self.signal_of("star").1),
            k3: motor.star_delta && truth(self.signal_of("delta").1),
            tripped: motor.thermal && truth(self.signal_of("thermal").1),
        };
        // The circuit shrinks to the panel (down to 60 %) so it shows whole; below that the
        // panel scrolls instead of clipping it.
        let (margin, title, footer) = (16.0, 24.0, 52.0);
        let avail = ui.available_size();
        let k = Xf::fit(
            vec2(avail.x - 2.0 * margin, avail.y - title - footer),
            layout.size,
        );
        let drawn = layout.size * k;
        let (rect, _) = ui.allocate_exact_size(
            vec2(drawn.x + 2.0 * margin, drawn.y + title),
            egui::Sense::hover(),
        );
        self.electrical.power_fit = Some((avail, rect.size()));
        let painter = ui.painter_at(rect);
        painter.text(
            pos2(rect.left() + margin, rect.top() + 8.0),
            Align2::LEFT_CENTER,
            "Circuito de força · 3~ 380 V",
            bold(12.0),
            p.ink,
        );
        let xf = Xf {
            origin: rect.min + vec2(margin, title),
            k,
        };
        power::paint(&painter, &layout, xf, state, ink);
        let mut hits = Vec::new();
        let device = |port: &str| {
            model
                .outputs
                .iter()
                .chain(&model.inputs)
                .find(|d| d.port == port)
        };
        for (part, port, note) in [
            (
                Part::Q1,
                None,
                "Disjuntor-motor: protege o motor contra curto-circuito e sobrecarga e liga ou desliga o circuito à mão.",
            ),
            (
                Part::K1,
                Some("main"),
                "Contator principal: fecha as três fases quando a bobina recebe 1.",
            ),
            (
                Part::F1,
                Some("thermal"),
                "Relé térmico: o bimetal aquece com a corrente e, se ela passa do limite, abre o comando.",
            ),
            (
                Part::K2,
                Some("star"),
                "Contator estrela: une os fins W2, U2 e V2 das três bobinas (ponto de estrela).",
            ),
            (
                Part::K3,
                Some("delta"),
                "Contator triângulo: liga o fim de cada bobina ao início da seguinte (U1-W2, V1-U2, W1-V2).",
            ),
        ] {
            let Some(area) = layout.part_rect(part) else {
                continue;
            };
            let (address, tip) = match port.and_then(device) {
                Some(d) => {
                    let (address, value) = self.signal_of(d.port);
                    (address, self.device_tip(d, value, note))
                }
                None => (
                    None,
                    format!("{} · {}\n{note}", part.name(), part.caption()),
                ),
            };
            hits.push(Hit {
                rect: xf.rect(area.expand2(vec2(40.0, 2.0))),
                address,
                tip,
                action: Action::None,
            });
        }
        let text = power_footer(motor.star_delta, state);
        ui.add_space(4.0);
        ui.label(label(text, 11.5, p.ink));
        self.electrical_hits(ui, hits);
    }

    fn command_view(&mut self, ui: &mut Ui, model: &Electrical) {
        let p = palette(ui);
        let mut hits = Vec::new();
        let ink = ink_of(p);
        let program = self.editor.project.program.clone();
        if program.rungs.is_empty() {
            ui.add_space(8.0);
            ui.label(label(
                "O programa está vazio. Escreva uma rede no Ladder e ela aparece aqui como diagrama de comando.",
                12.5,
                p.sub,
            ));
            return;
        }
        let online = self.online();
        let by_address: BTreeMap<Address, usize> = model
            .inputs
            .iter()
            .chain(&model.outputs)
            .enumerate()
            .filter_map(|(i, d)| Some((*self.sim.links.get(d.port)?, i)))
            .collect();
        let devices: Vec<&ElectricalDevice> = model.inputs.iter().chain(&model.outputs).collect();
        let widest = program
            .rungs
            .iter()
            .map(|r| series_unit(&r.elements).0)
            .fold(1.0_f32, f32::max);
        let col = ((ui.available_width() - 56.0) / widest).clamp(COL_MIN, COL_MAX);
        let width = ui.available_width().max(widest * col + 56.0);
        let heights: Vec<f32> = program
            .rungs
            .iter()
            .map(|r| series_unit(&r.elements).1 * ROW + 30.0)
            .collect();
        let total: f32 = heights.iter().sum::<f32>() + 28.0;
        let (rect, _) = ui.allocate_exact_size(vec2(width, total), egui::Sense::hover());
        let painter = ui.painter_at(rect);
        let (left, right) = (rect.left() + 20.0, rect.right() - 20.0);
        painter.text(
            pos2(left, rect.top() + 8.0),
            Align2::LEFT_CENTER,
            "+24 V",
            bold(11.0),
            p.red,
        );
        painter.text(
            pos2(right, rect.top() + 8.0),
            Align2::RIGHT_CENTER,
            "0 V",
            bold(11.0),
            p.blue,
        );
        painter.line_segment(
            [pos2(left, rect.top() + 20.0), pos2(left, rect.bottom())],
            Stroke::new(3.0, p.red),
        );
        painter.line_segment(
            [pos2(right, rect.top() + 20.0), pos2(right, rect.bottom())],
            Stroke::new(3.0, p.blue),
        );
        let mut top = rect.top() + 24.0;
        for (i, rung) in program.rungs.iter().enumerate() {
            painter.text(
                pos2(left + 10.0, top + 8.0),
                Align2::LEFT_CENTER,
                format!("Rede {}", i + 1),
                bold(11.5),
                p.ink,
            );
            if !rung.comment.is_empty() {
                painter.text(
                    pos2(left + 70.0, top + 8.0),
                    Align2::LEFT_CENTER,
                    &rung.comment,
                    egui::FontId::proportional(11.0),
                    p.sub,
                );
            }
            hits.push(Hit {
                rect: Rect::from_min_size(pos2(left + 6.0, top), vec2(62.0, 16.0)),
                address: None,
                tip: "Clique para ir a esta rede no Ladder.".into(),
                action: Action::Rung(i),
            });
            let nodes: &[Node] = self
                .sim
                .plc
                .program
                .networks
                .iter()
                .find(|n| n.source == i)
                .map_or(&[], |n| n.nodes.as_slice());
            let mut draw = Rungs {
                app: self,
                painter: &painter,
                ink,
                online,
                by_address: &by_address,
                devices: &devices,
                rung: i,
                col,
                p,
                hits: &mut hits,
            };
            let supply = online && draw.app.sim.plant.powered();
            draw.series(&rung.elements, nodes, left, Some(right), top + 18.0, supply);
            top += heights[i];
        }
        self.electrical_hits(ui, hits);
    }
}

/// Draws one rung with relay symbols, lighting the wires the program is conducting through.
struct Rungs<'a> {
    app: &'a Workbench,
    painter: &'a egui::Painter,
    ink: Ink,
    online: bool,
    by_address: &'a BTreeMap<Address, usize>,
    devices: &'a [&'a ElectricalDevice],
    rung: usize,
    col: f32,
    p: Palette,
    hits: &'a mut Vec<Hit>,
}

impl Rungs<'_> {
    fn address(&self, token: &str) -> Option<Address> {
        let sim = &self.app.sim;
        clp_ladder::resolve_typed_with_index(&sim.profile, &sim.tags, &sim.udts, token, &|a| {
            sim.plc.memory.read(a)
        })
        .ok()
    }

    fn wire(&self, a: Pos2, b: Pos2, on: bool) {
        sym::wire(self.painter, a, b, on && self.online, self.ink);
    }

    /// Draw `items` from `x` along the row that starts at `top`; returns the power at the end.
    fn series(
        &mut self,
        items: &[Element],
        nodes: &[Node],
        x: f32,
        limit: Option<f32>,
        top: f32,
        power_in: bool,
    ) -> bool {
        let y = top + ROW * 0.5;
        let (mut cursor, mut power) = (x, power_in);
        for (i, element) in items.iter().enumerate() {
            let node = nodes.get(i);
            let out = node.is_some_and(|n| n.powered);
            let (units, rows) = unit_size(element);
            let width = units * self.col;
            let last_coil =
                i + 1 == items.len() && matches!(element, Element::Block { op, .. } if is_coil(op));
            let start = match limit {
                Some(l) if last_coil => (l - width).max(cursor),
                _ => cursor,
            };
            self.wire(pos2(cursor, y), pos2(start, y), power);
            let cell = Rect::from_min_size(pos2(start, top), vec2(width, ROW * rows));
            match element {
                Element::Block { op, args } => self.block(op, args, cell, y, power, out),
                Element::Parallel(paths) => self.parallel(paths, node, cell, y, power, out),
            }
            power = out;
            cursor = start + width;
        }
        if let Some(l) = limit
            && cursor < l
        {
            self.wire(pos2(cursor, y), pos2(l, y), power);
        }
        power
    }

    fn parallel(
        &mut self,
        paths: &[Vec<Element>],
        node: Option<&Node>,
        cell: Rect,
        y: f32,
        power: bool,
        out: bool,
    ) {
        let live_paths = node.and_then(|n| match &n.operation {
            Operation::Parallel(children) => Some(children),
            Operation::Block(_) => None,
        });
        let (l, r) = (cell.left() + 10.0, cell.right() - 10.0);
        self.wire(pos2(cell.left(), y), pos2(l, y), power);
        self.wire(pos2(r, y), pos2(cell.right(), y), out);
        let mut top = cell.top();
        let mut ends: Vec<(f32, bool)> = Vec::new();
        for (j, path) in paths.iter().enumerate() {
            let rows = series_unit(path).1;
            let cy = top + ROW * 0.5;
            let branch = live_paths
                .and_then(|b| b.get(j))
                .map_or(&[][..], Vec::as_slice);
            let end = self.series(path, branch, l, Some(r), top, power);
            ends.push((cy, if path.is_empty() { power } else { end }));
            top += ROW * rows;
        }
        for window in 1..ends.len() {
            let (prev, cy) = (ends[window - 1].0, ends[window].0);
            self.wire(pos2(l, prev), pos2(l, cy), power);
            let right_on = ends[window..].iter().any(|(_, on)| *on);
            self.wire(pos2(r, prev), pos2(r, cy), right_on);
        }
    }

    fn block(&mut self, op: &str, args: &[String], cell: Rect, y: f32, power: bool, out: bool) {
        let p = self.p;
        let c = pos2(cell.center().x, y);
        let address = args.first().and_then(|t| self.address(t));
        let device = address
            .and_then(|a| self.by_address.get(&a))
            .and_then(|&i| self.devices.get(i).copied());
        let value = address
            .and_then(|a| self.app.sim.plc.memory.read(a).ok())
            .is_some_and(truth);
        let tag = args.first().cloned().unwrap_or_default();
        let on = self.online;
        if is_contact(op) {
            let closed = match op {
                "NO" => value,
                "NC" => !value,
                _ => out,
            };
            let actuator = device.map_or(Actuator::None, |d| match d.symbol {
                DeviceSymbol::Push | DeviceSymbol::PushNc => Actuator::Push,
                DeviceSymbol::Selector => Actuator::Knob,
                DeviceSymbol::Thermal => Actuator::Bimetal,
                _ => Actuator::None,
            });
            self.wire(pos2(cell.left(), y), c - vec2(HALF, 0.0), power);
            self.wire(c + vec2(HALF, 0.0), pos2(cell.right(), y), out);
            sym::contact(
                self.painter,
                c,
                closed,
                op == "NC",
                actuator,
                closed && power && on,
                self.ink,
            );
            if matches!(op, "P" | "N") {
                self.painter.text(
                    c + vec2(0.0, 2.0),
                    Align2::CENTER_CENTER,
                    op,
                    bold(10.0),
                    self.ink.text,
                );
            }
            let tip = match device {
                Some(d) if d.symbol == DeviceSymbol::Coil => {
                    format!(
                        "Contato auxiliar de {} ({}): o selo do contator.",
                        d.name, d.label
                    )
                }
                Some(d) => format!("{} · {} ({})", d.name, d.label, d.address),
                None => format!("Contato de {tag} (bit interno)"),
            };
            self.label(c, &tag, device.map(|d| d.name.as_str()), p);
            self.hit(c, address, format!("{}, {}.", tip, op_text(op)));
        } else if is_coil(op) {
            let symbol = device.map_or(DeviceSymbol::Coil, |d| d.symbol);
            self.wire(pos2(cell.left(), y), c - vec2(HALF, 0.0), power);
            sym::device(self.painter, symbol, c, out && on, false, self.ink);
            let mark = match op {
                "SET" => "S",
                "RESET" => "R",
                "NOT_COIL" => "/",
                _ => "",
            };
            if !mark.is_empty() {
                self.painter
                    .text(c, Align2::CENTER_CENTER, mark, bold(11.0), self.ink.text);
            }
            let name = device.map(|d| d.name.as_str()).or(Some("relé interno"));
            self.label(c, &tag, name, p);
            let tip = device.map_or_else(
                || format!("Relé interno {tag}: só existe no programa."),
                |d| format!("{} · {} ({})", d.name, d.label, d.address),
            );
            self.hit(c, address, tip);
        } else {
            let rect = Rect::from_center_size(c, vec2(cell.width() - 14.0, ROW - 20.0));
            self.wire(pos2(cell.left(), y), rect.left_center(), power);
            self.wire(rect.right_center(), pos2(cell.right(), y), out);
            let mnemonic = clp_ladder::op_mnemonic(&self.app.sim.profile, op);
            sym::block(
                self.painter,
                rect,
                &mnemonic,
                &args.join(" "),
                out && on,
                self.ink,
            );
            self.hits.push(Hit {
                rect,
                address,
                tip: format!(
                    "Bloco {mnemonic} {}: não tem símbolo de relé, é função do CLP.",
                    args.join(" ")
                ),
                action: Action::Rung(self.rung),
            });
        }
    }

    fn label(&self, c: Pos2, tag: &str, name: Option<&str>, p: Palette) {
        self.painter.text(
            c + vec2(0.0, -24.0),
            Align2::CENTER_CENTER,
            tag,
            egui::FontId::monospace(10.5),
            p.ink,
        );
        if let Some(name) = name {
            self.painter.text(
                c + vec2(0.0, 19.0),
                Align2::CENTER_CENTER,
                name,
                bold(11.0),
                p.sub,
            );
        }
    }

    fn hit(&mut self, c: Pos2, address: Option<Address>, tip: String) {
        self.hits.push(Hit {
            rect: Rect::from_center_size(c, vec2(HALF * 2.0, 40.0)),
            address,
            tip: format!("{tip}\nClique para ir a esta rede no Ladder."),
            action: Action::Rung(self.rung),
        });
    }
}

/// Footer of the power view: describes what the plant is really doing, including contactor
/// conflict and an overload relay whose trip the program has not used to open K1.
fn power_footer(star_delta: bool, state: PowerState) -> &'static str {
    if star_delta && state.k2 && state.k3 {
        return "Conflito estrela-triângulo: K2 e K3 fechados ao mesmo tempo curto-circuitam as bobinas; o motor fica parado até um dos contatores abrir.";
    }
    if state.tripped {
        if !state.k1 {
            return "Sobrecarga: o relé térmico F1 disparou e K1 está aberto; o motor fica parado até alguém rearmar.";
        }
        let turning = state.supply && (!star_delta || state.k2 != state.k3);
        return if turning {
            "Sobrecarga: o relé térmico F1 disparou, mas K1 continua fechado e o motor segue girando; o comando precisa abrir K1 para parar."
        } else {
            "Sobrecarga: o relé térmico F1 disparou, mas K1 continua fechado e o motor está parado; o comando precisa abrir K1 para proteger o circuito."
        };
    }
    match (star_delta, state.k1, state.k2, state.k3) {
        (true, true, true, false) => {
            "Partida em estrela: K1 e K2 fechados, cada bobina recebe a tensão reduzida (fase dividida por raiz de 3)."
        }
        (true, true, false, true) => {
            "Em triângulo: K1 e K3 fechados, cada bobina recebe a tensão plena da linha."
        }
        (true, true, ..) => {
            "Parado: K1 fechado, mas K2 e K3 abertos; falta fechar um dos contatores de partida."
        }
        (true, false, ..) => "Parado: K1 aberto, o motor não recebe as três fases.",
        (false, true, ..) => {
            "Partida direta: K1 fechado leva as três fases ao motor (U1, V1 e W1)."
        }
        (false, false, ..) => "Parado: K1 aberto, o motor não recebe as três fases.",
    }
}

fn op_text(op: &str) -> &'static str {
    match op {
        "NO" => "NA: fecha quando o sinal vale 1",
        "NC" => "NF: fecha quando o sinal vale 0",
        "P" => "borda de subida: fecha por um scan",
        _ => "borda de descida: fecha por um scan",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clp_plant::IoElement;

    #[test]
    fn power_footer_reports_conflict_and_overload_honestly() {
        let base = PowerState {
            supply: true,
            k1: true,
            k2: true,
            k3: true,
            tripped: false,
        };
        let conflict = power_footer(true, base);
        assert!(conflict.contains("Conflito estrela-triângulo"));
        assert!(!conflict.contains("Partida em estrela"));

        let overload = power_footer(
            false,
            PowerState {
                supply: true,
                k1: true,
                tripped: true,
                ..PowerState::default()
            },
        );
        assert!(overload.contains("K1 continua fechado"));
        assert!(overload.contains("motor segue girando"));
        assert!(!overload.contains("o comando abre K1 e o motor para"));

        let stopped = power_footer(
            false,
            PowerState {
                supply: true,
                k1: false,
                tripped: true,
                ..PowerState::default()
            },
        );
        assert!(stopped.contains("K1 está aberto"));
        assert!(stopped.contains("fica parado"));

        let stalled_with_k1_closed = power_footer(
            true,
            PowerState {
                supply: true,
                k1: true,
                tripped: true,
                ..PowerState::default()
            },
        );
        assert!(stalled_with_k1_closed.contains("motor está parado"));
        assert!(!stalled_with_k1_closed.contains("segue girando"));
        let unpowered = power_footer(
            false,
            PowerState {
                supply: false,
                k1: true,
                tripped: true,
                ..PowerState::default()
            },
        );
        assert!(unpowered.contains("motor está parado"));
    }

    #[test]
    fn free_panel_devices_are_operated_according_to_their_kind()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::free("Livre", "iec")?;
        project.add_io(IoElement::new(
            "bna",
            IoKind::Button {
                form: ContactForm::NormallyOpen,
                latching: false,
            },
        ))?;
        project.add_io(IoElement::new(
            "bnf",
            IoKind::Button {
                form: ContactForm::NormallyClosed,
                latching: false,
            },
        ))?;
        project.add_io(IoElement::new(
            "bret",
            IoKind::Button {
                form: ContactForm::NormallyOpen,
                latching: true,
            },
        ))?;
        project.add_io(IoElement::new("ch", IoKind::Switch))?;
        project.add_io(IoElement::new("sel", IoKind::Selector { positions: 3 }))?;
        project.add_io(IoElement::new("pot", IoKind::Potentiometer))?;
        let mut app = Workbench::new(project)?;
        assert_eq!(
            app.free_device_action("bna").0,
            Action::Press {
                port: "bna".into(),
                rest: false
            }
        );
        assert_eq!(
            app.free_device_action("bnf").0,
            Action::Press {
                port: "bnf".into(),
                rest: true
            }
        );
        assert_eq!(
            app.free_device_action("bret").0,
            Action::Toggle("bret".into())
        );
        assert_eq!(app.free_device_action("ch").0, Action::Toggle("ch".into()));
        assert_eq!(
            app.free_device_action("sel_2").0,
            Action::Select("sel_2".into())
        );
        assert_eq!(app.free_device_action("pot").0, Action::None);

        app.select_control("sel_2");
        assert_eq!(
            app.sim.plant.controls().get("sel_1"),
            Some(&Value::Bool(false))
        );
        assert_eq!(
            app.sim.plant.controls().get("sel_2"),
            Some(&Value::Bool(true))
        );
        app.select_control("sel_3");
        assert_eq!(
            app.sim.plant.controls().get("sel_2"),
            Some(&Value::Bool(false))
        );
        assert_eq!(
            app.sim.plant.controls().get("sel_3"),
            Some(&Value::Bool(true))
        );
        Ok(())
    }
}
