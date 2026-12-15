//! "Visão elétrica": the plant as a panel drawing. Three views of the same signals: the control
//! circuit (push buttons, sensors, the PLC terminals and the loads), the command diagram that
//! mirrors the Ladder program with relay symbols, and the three-phase power circuit.
use super::*;
use crate::plant_view::electrical::{self as sym, HALF, Ink};
use clp_core::{Node, Operation};
use clp_scenario::{DeviceSymbol, Electrical, ElectricalDevice};
use eframe::egui::{Align2, Pos2, Rect, pos2};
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
}

/// What a click on a drawn device does.
#[derive(Clone)]
enum Action {
    None,
    Press(String),
    Toggle(String, bool),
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
            Some(Action::Press(port)) => self.press(&port),
            Some(Action::Toggle(port, on)) => self.control(&port, Value::Bool(!on)),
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

    fn device_action(&self, device: &ElectricalDevice, on: bool) -> (Action, &'static str) {
        let control = self
            .sim
            .plant
            .ports()
            .iter()
            .any(|port| port.name == device.port && port.direction == Direction::Control);
        if !control || self.editor.project.panel.is_some() {
            return (Action::None, "");
        }
        if matches!(
            device.port,
            "permit" | "automatic" | "estop" | "sel_manual" | "sel_auto" | "car"
        ) {
            (
                Action::Toggle(device.port.to_owned(), on),
                "Clique para ligar ou desligar.",
            )
        } else {
            (
                Action::Press(device.port.to_owned()),
                "Clique para apertar (pulso de 180 ms).",
            )
        }
    }

    fn device_tip(&self, device: &ElectricalDevice, value: Value, extra: &str) -> String {
        let state = match (device.symbol, value) {
            (DeviceSymbol::Analog | DeviceSymbol::Drive, Value::Real(r)) => format!("{r:.1}"),
            (_, v) if truth(v) => "1 (acionado)".to_owned(),
            _ => "0 (repouso)".to_owned(),
        };
        let nf = if device.symbol == DeviceSymbol::PushNc {
            "\nContato NF. Aqui o sinal vale 1 enquanto o botão está apertado, por isso o Ladder usa NC."
        } else {
            ""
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
            sym::device(&painter, device.symbol, c, on, ink);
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
            let (action, hint) = self.device_action(device, on);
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
            sym::device(&painter, device.symbol, c, on, ink);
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
        let mut hits = Vec::new();
        let ink = ink_of(p);
        let Some(motor) = model.motor else {
            return;
        };
        let (rect, _) = ui.allocate_exact_size(
            vec2(
                ui.available_width().max(400.0),
                if motor.star_delta { 470.0 } else { 360.0 },
            ),
            egui::Sense::hover(),
        );
        let painter = ui.painter_at(rect);
        let find = |port: &str| model.outputs.iter().find(|d| d.port == port);
        let state = |port: &str| truth(self.signal_of(port).1);
        let main = state("main");
        let tripped = motor.thermal && truth(self.signal_of("thermal").1);
        let supply = self.sim.plant.powered();
        let cx = rect.left() + 190.0;
        let xs = [cx - 50.0, cx, cx + 50.0];
        painter.text(
            pos2(rect.left() + 16.0, rect.top() + 8.0),
            Align2::LEFT_CENTER,
            "Circuito de força · 3~ 380 V",
            bold(12.0),
            p.ink,
        );
        for (x, name) in xs.iter().zip(["L1", "L2", "L3"]) {
            painter.text(
                pos2(*x, rect.top() + 30.0),
                Align2::CENTER_CENTER,
                name,
                bold(11.5),
                p.ink,
            );
        }
        let q1 = rect.top() + 76.0;
        let k1 = q1 + 62.0;
        let f1 = k1 + 62.0;
        let top_motor = f1 + if motor.thermal { 62.0 } else { 0.0 };
        let motor_c = pos2(cx, top_motor + 36.0);
        // phase wires: lit up to the first open contact
        let mut live = supply;
        let mut stages = vec![(q1, "Q1", "Disjuntor-motor", true, None)];
        stages.push((k1, "K1", "Contator principal", main, find("main")));
        if motor.thermal {
            stages.push((f1, "F1", "Relé térmico", !tripped, None));
        }
        let mut previous = rect.top() + 40.0;
        for (y, name, text, closed, device) in &stages {
            for x in xs {
                sym::wire(&painter, pos2(x, previous), pos2(x, y - 14.0), live, ink);
            }
            live = live && *closed;
            sym::power_contact(&painter, xs, *y, *closed, live, ink);
            painter.text(
                pos2(xs[0] - 28.0, *y),
                Align2::RIGHT_CENTER,
                name,
                bold(12.0),
                p.ink,
            );
            painter.text(
                pos2(xs[0] - 28.0, *y + 12.0),
                Align2::RIGHT_CENTER,
                text,
                egui::FontId::proportional(10.5),
                p.sub,
            );
            if let Some(device) = device {
                let (address, value) = self.signal_of(device.port);
                hits.push(Hit {
                    rect: Rect::from_center_size(pos2(cx, *y), vec2(150.0, 34.0)),
                    address,
                    tip: self.device_tip(
                        device,
                        value,
                        "Contator de força: fecha quando a bobina recebe 1.",
                    ),
                    action: Action::None,
                });
            }
            previous = y + 14.0;
        }
        for x in xs {
            sym::wire(
                &painter,
                pos2(x, previous),
                pos2(x, motor_c.y - 15.0),
                live,
                ink,
            );
        }
        sym::motor(&painter, motor_c, live, ink);
        painter.text(
            motor_c + vec2(60.0, 0.0),
            Align2::LEFT_CENTER,
            "Motor 3~",
            egui::FontId::proportional(11.0),
            p.sub,
        );
        if motor.star_delta {
            let star = state("star");
            let delta = state("delta");
            let mut y = motor_c.y + 62.0;
            for (name, text, closed, port) in [
                ("K2", "Contator estrela", star, "star"),
                ("K3", "Contator triângulo", delta, "delta"),
            ] {
                sym::power_contact(
                    &painter,
                    xs,
                    y,
                    closed,
                    closed && main && supply && !tripped,
                    ink,
                );
                painter.text(
                    pos2(xs[0] - 28.0, y - 4.0),
                    Align2::RIGHT_CENTER,
                    name,
                    bold(12.0),
                    p.ink,
                );
                painter.text(
                    pos2(xs[0] - 28.0, y + 10.0),
                    Align2::RIGHT_CENTER,
                    text,
                    egui::FontId::proportional(10.5),
                    p.sub,
                );
                if let Some(device) = find(port) {
                    let (address, value) = self.signal_of(port);
                    hits.push(Hit {
                        rect: Rect::from_center_size(pos2(cx, y), vec2(150.0, 34.0)),
                        address,
                        tip: self.device_tip(device, value, ""),
                        action: Action::None,
                    });
                }
                y += 60.0;
            }
            let phase = if star {
                "Partida em estrela: K1 e K2 fechados, o motor recebe tensão reduzida."
            } else if delta {
                "Em triângulo: K1 e K3 fechados, o motor recebe a tensão plena."
            } else {
                "Parado: nenhum contator de partida fechado."
            };
            painter.text(
                pos2(rect.left() + 16.0, y + 4.0),
                Align2::LEFT_CENTER,
                phase,
                bold(11.5),
                p.ink,
            );
        }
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
            let push = device
                .is_some_and(|d| matches!(d.symbol, DeviceSymbol::Push | DeviceSymbol::PushNc));
            self.wire(pos2(cell.left(), y), c - vec2(HALF, 0.0), power);
            self.wire(c + vec2(HALF, 0.0), pos2(cell.right(), y), out);
            sym::contact(
                self.painter,
                c,
                closed,
                op == "NC",
                push,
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
            sym::device(self.painter, symbol, c, out && on, self.ink);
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

fn op_text(op: &str) -> &'static str {
    match op {
        "NO" => "NA: fecha quando o sinal vale 1",
        "NC" => "NF: fecha quando o sinal vale 0",
        "P" => "borda de subida: fecha por um scan",
        _ => "borda de descida: fecha por um scan",
    }
}
