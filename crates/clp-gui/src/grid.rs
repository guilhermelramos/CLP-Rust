use crate::{Cursor, Editor, style::*};
use clp_core::{Address, Area, Clock, Node, Operation, ProcessImage, ScanPhase, Value};
use clp_ladder::{CrossReference, Element, literal, resolve};
use clp_scenario::Simulation;
use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui,
    pos2, vec2,
};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    time::Duration,
};

const PULSE_DURATION_S: f64 = 0.30;

#[derive(Clone, Copy)]
struct PulseMark {
    stamp: Clock,
    value: Value,
    started_at: f64,
}

#[derive(Default)]
pub struct PulseTracker {
    marks: BTreeMap<Address, PulseMark>,
}

impl PulseTracker {
    pub fn clear(&mut self) {
        self.marks.clear();
    }

    fn ratio(&mut self, memory: &clp_core::Memory, addr: Address, now: f64) -> Option<f32> {
        let Some(stamp) = memory.last_change(addr) else {
            self.marks.remove(&addr);
            return None;
        };
        let value = memory.read(addr).ok()?;
        let mark = self.marks.entry(addr).or_insert(PulseMark {
            stamp,
            value,
            started_at: now,
        });
        if mark.stamp != stamp || mark.value != value {
            *mark = PulseMark {
                stamp,
                value,
                started_at: now,
            };
        }
        let elapsed = now - mark.started_at;
        if (0.0..PULSE_DURATION_S).contains(&elapsed) {
            Some((elapsed / PULSE_DURATION_S) as f32)
        } else {
            None
        }
    }
}

pub enum Gesture {
    Select(Cursor),
    Edit(Cursor),
    Insert(Cursor),
    Delete(Cursor),
    Branch(Cursor),
    Move(Cursor, Cursor),
    Breakpoint(usize),
    Comment(usize),
    AddRung,
    RemoveRung(usize),
}

fn size(element: &Element) -> (f32, f32) {
    match element {
        Element::Parallel(paths) => {
            let (mut width, mut rows) = (1.0_f32, 0.0);
            for path in paths {
                let dim = series_size(path);
                width = width.max(dim.0);
                rows += dim.1;
            }
            (width + 0.32, rows.max(1.0))
        }
        Element::Block { op, .. } if !simple(op) => (1.48, 1.0),
        _ => (1.0, 1.0),
    }
}
fn series_size(series: &[Element]) -> (f32, f32) {
    let (mut columns, mut rows) = (0.0_f32, 1.0_f32);
    for el in series {
        let (w, h) = size(el);
        columns += w;
        rows = rows.max(h);
    }
    (columns.max(1.0), rows)
}

fn simple(op: &str) -> bool {
    matches!(
        op,
        "NO" | "NC" | "P" | "N" | "COIL" | "NOT_COIL" | "SET" | "RESET"
    )
}
fn coil(op: &str) -> bool {
    matches!(op, "COIL" | "NOT_COIL" | "SET" | "RESET")
}

struct BlockProgress {
    ratio: f32,
    summary: String,
    active: bool,
}

pub struct GridOutput {
    pub gesture: Option<Gesture>,
    pub hovered: Option<Address>,
}

struct Grid<'a> {
    ui: &'a mut Ui,
    editor: &'a Editor,
    sim: &'a Simulation,
    references: &'a CrossReference,
    event: Option<Gesture>,
    hovered: Option<Address>,
    linked_hover: Option<Address>,
    zoom: f32,
    online: bool,
    active_phase: Option<ScanPhase>,
    any_live_wire: Cell<bool>,
    any_pulse: Cell<bool>,
    pulses: RefCell<&'a mut PulseTracker>,
    palette: Palette,
    highlighted: &'a [Cursor],
}

fn wire_phase(a: Pos2, b: Pos2, time: f32, zoom: f32) -> f32 {
    let period = 14.0 * zoom;
    let delta = b - a;
    let origin = if delta.x.abs() >= delta.y.abs() {
        if delta.x >= 0.0 { a.x } else { -a.x }
    } else if delta.y >= 0.0 {
        a.x + a.y
    } else {
        a.x - a.y
    };
    (time * 45.0 * zoom - origin).rem_euclid(period)
}

impl Grid<'_> {
    fn wire(&self, a: Pos2, b: Pos2, powered: bool) {
        let on = powered && self.online;
        let p = self.palette;
        let painter = self.ui.painter();
        painter.line_segment(
            [a, b],
            Stroke::new(if on { 2.9 } else { 1.6 }, if on { p.live } else { p.sub }),
        );
        if on {
            self.any_live_wire.set(true);
            if (b - a).length() > 0.5 {
                // Global phase along the wire keeps dashes aligned across segments
                // and flowing in the current direction. Paused mode skips repaints so it freezes.
                let t = self.ui.input(|i| i.time) as f32;
                let phase = wire_phase(a, b, t, self.zoom);
                painter.extend(egui::Shape::dashed_line_with_offset(
                    &[a, b],
                    Stroke::new(1.3 * self.zoom, Color32::from_white_alpha(150)),
                    &[4.0 * self.zoom],
                    &[10.0 * self.zoom],
                    phase,
                ));
            }
        }
    }

    fn target(&mut self, c: &Cursor, rect: Rect, empty: bool) -> Response {
        let response = self.ui.interact(
            rect,
            self.ui.make_persistent_id(("grid", c)),
            Sense::click_and_drag(),
        );
        let selected = &self.editor.selected == c;
        if !empty {
            response.dnd_set_drag_payload(c.clone());
        }
        let dropping = response
            .dnd_hover_payload::<Cursor>()
            .is_some_and(|source| source.as_ref() != c);
        if let Some(source) = response.dnd_release_payload::<Cursor>() {
            self.event = Some(Gesture::Move((*source).clone(), c.clone()));
        } else if response.double_clicked() {
            self.event = Some(if empty {
                Gesture::Insert(c.clone())
            } else {
                Gesture::Edit(c.clone())
            });
        } else if response.clicked() {
            self.event = Some(if empty {
                Gesture::Insert(c.clone())
            } else {
                Gesture::Select(c.clone())
            });
        }
        if response.dragged() {
            self.ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        response.context_menu(|ui| {
            if !empty && ui.button("Editar elemento").clicked() {
                self.event = Some(Gesture::Edit(c.clone()));
                ui.close();
            }
            if ui.button("Inserir elemento").clicked() {
                self.event = Some(Gesture::Insert(c.clone()));
                ui.close();
            }
            if ui.button("Criar ramo").clicked() {
                self.event = Some(Gesture::Branch(c.clone()));
                ui.close();
            }
            if !empty && ui.button("Remover elemento").clicked() {
                self.event = Some(Gesture::Delete(c.clone()));
                ui.close();
            }
        });
        let hover = response.hovered();
        let matched = !empty && self.highlighted.contains(c);
        if selected || matched || hover || dropping {
            let p = self.palette;
            let color = if dropping {
                p.live
            } else if selected {
                p.blue
            } else if matched {
                p.amber
            } else {
                p.line
            };
            let painter = self.ui.painter();
            let alpha = if matched && !selected { 0.16 } else { 0.07 };
            painter.rect_filled(rect, 5, color.gamma_multiply(alpha));
            painter.rect_stroke(
                rect,
                5,
                Stroke::new(if selected || matched { 1.6 } else { 1.0 }, color),
                StrokeKind::Inside,
            );
        }
        response
    }

    fn series(
        &mut self,
        series: &[Element],
        nodes: &[Node],
        mut c: Cursor,
        rect: Rect,
        initial: bool,
    ) {
        let z = self.zoom;
        let mut x = rect.left();
        let y = rect.top() + 37.5 * z;
        let mut power = initial;
        if series.is_empty() {
            let p = self.palette;
            self.wire(pos2(x, y), rect.right_top() + vec2(0.0, 37.5 * z), false);
            let box_rect = Rect::from_center_size(pos2(x + 55.0 * z, y), vec2(96.0, 54.0) * z);
            self.target(&c, box_rect, true);
            self.ui
                .painter()
                .rect_filled(box_rect.shrink(3.0), 4, p.pale);
            self.ui.painter().text(
                box_rect.center(),
                Align2::CENTER_CENTER,
                "+ Inserir",
                bold(12.0 * z),
                p.blue,
            );
            return;
        }
        for (i, element) in series.iter().enumerate() {
            c.index = i;
            let node = nodes.get(i);
            let on = node.is_some_and(|n| n.powered) && self.online;
            let (w, h) = size(element);
            let width = w * 116.0 * z;
            if i + 1 == series.len() && matches!(element,Element::Block{op,..} if coil(op)) {
                let next = (rect.right() - width).max(x);
                self.wire(pos2(x, y), pos2(next, y), power);
                x = next;
            }
            let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(width, 75.0 * z * h));
            match element {
                Element::Block { op, args } => {
                    let hit = cell.shrink2(vec2(4.0, 3.0) * z);
                    let response = self.target(&c, hit, false);
                    let block_addr = primary_address(args, &self.sim.profile, &self.sim.tags);
                    if let (Some(target), Some(addr)) = (self.linked_hover, block_addr)
                        && same_instance(target, addr)
                    {
                        let p = self.palette;
                        let painter = self.ui.painter();
                        painter.rect_filled(hit, 5, p.blue.gamma_multiply(0.16));
                        painter.rect_stroke(
                            hit,
                            5,
                            Stroke::new(2.0 * z, p.blue),
                            StrokeKind::Inside,
                        );
                    }
                    self.block(cell, op, args, power, on);
                    if response.hovered() {
                        if let Some(addr) = block_addr {
                            self.hovered = Some(addr);
                        }
                        let tip = build_tooltip(op, args, self.sim, self.references, self.online);
                        let pal = self.palette;
                        response.on_hover_ui(|ui| render_tooltip(ui, &tip, pal));
                    }
                }
                Element::Parallel(paths) => {
                    let live_paths = node.and_then(|n| match &n.operation {
                        Operation::Parallel(children) => Some(children),
                        _ => None,
                    });
                    let l = cell.left() + 12.0 * z;
                    let r = cell.right() - 12.0 * z;
                    let mut top = cell.top();
                    self.wire(pos2(cell.left(), y), pos2(l, y), power);
                    self.wire(pos2(r, y), pos2(cell.right(), y), on);
                    let branch_on: Vec<bool> = paths
                        .iter()
                        .enumerate()
                        .map(|(j, path)| {
                            if !self.online {
                                false
                            } else if path.is_empty() {
                                power
                            } else {
                                live_paths
                                    .and_then(|p| p.get(j))
                                    .and_then(|nodes| nodes.last())
                                    .is_some_and(|n| n.powered)
                            }
                        })
                        .collect();
                    let mut prev_cy = y;
                    for (j, path) in paths.iter().enumerate() {
                        let bottom = top + 75.0 * z * series_size(path).1;
                        let branch = Rect::from_min_max(pos2(l, top), pos2(r, bottom));
                        let right = live_paths
                            .and_then(|p| p.get(j))
                            .map(Vec::as_slice)
                            .unwrap_or_default();
                        let cy = top + 37.5 * z;
                        if j != 0 {
                            self.wire(pos2(l, prev_cy), pos2(l, cy), power);
                            let right_powered = branch_on[j..].iter().any(|&p| p);
                            self.wire(pos2(r, cy), pos2(r, prev_cy), right_powered);
                        }
                        self.series(path, right, c.child(j), branch, power);
                        prev_cy = cy;
                        top = bottom;
                    }
                    let handle = Rect::from_min_max(
                        pos2(l - 9.0 * z, cell.top() + 10.0 * z),
                        pos2(l + 9.0 * z, cell.bottom() - 10.0 * z),
                    );
                    self.target(&c, handle, false);
                    for px in [l, r] {
                        let p = self.palette;
                        self.ui.painter().circle_filled(
                            pos2(px, y),
                            3.7 * z,
                            if (px == l && power) || (px == r && on) {
                                p.live
                            } else {
                                p.sub
                            },
                        );
                    }
                }
            }
            power = on;
            x += width;
        }
        if x < rect.right() {
            self.wire(pos2(x, y), pos2(rect.right(), y), power);
        }
    }

    fn block(&self, cell: Rect, op: &str, args: &[String], before: bool, on: bool) {
        let z = self.zoom;
        let p = self.palette;
        let painter = self.ui.painter();
        let center = cell.center();
        let point = |x, y| center + vec2(x, y) * z;
        let color = if on { p.live } else { p.ink };
        let stroke = Stroke::new(if on { 2.8 * z } else { 2.2 * z }, color);
        let name = args.first().map(String::as_str).unwrap_or("");
        let addr = resolve(&self.sim.profile, &self.sim.tags, name).ok();
        let invalid_operand = !name.is_empty() && addr.is_none() && literal(name).is_none();
        let force = addr.and_then(|a| self.sim.plc.memory.forced(a)).is_some();
        let title = if invalid_operand && simple(op) {
            p.red
        } else if force {
            p.amber
        } else {
            color
        };
        if simple(op) {
            self.wire(cell.left_center(), point(-12.0, 0.0), before);
            self.wire(point(12.0, 0.0), cell.right_center(), on);
            let symbol_box = Rect::from_center_size(center, vec2(27.0, 24.0) * z);
            if on {
                painter.rect_filled(symbol_box, 3, p.mint);
            }
            if self.online
                && let Some(a) = addr
            {
                let now = self.ui.input(|i| i.time);
                if let Some(ratio) = self.pulses.borrow_mut().ratio(&self.sim.plc.memory, a, now) {
                    self.any_pulse.set(true);
                    let strength = (1.0 - ratio).powi(2);
                    let is_true = self
                        .sim
                        .plc
                        .memory
                        .read(a)
                        .is_ok_and(|v| v.as_number() != 0.0);
                    let pulse_color = if is_true { p.live } else { p.blue };
                    let halo = symbol_box.expand((2.0 + 6.0 * ratio) * z);
                    painter.rect_filled(halo, 5, pulse_color.gamma_multiply(0.24 * strength));
                    painter.rect_stroke(
                        halo,
                        5,
                        Stroke::new(
                            (2.2 * strength + 0.6) * z,
                            pulse_color.gamma_multiply(0.85 * strength),
                        ),
                        StrokeKind::Outside,
                    );
                }
            }
            if coil(op) {
                for sign in [-1.0, 1.0] {
                    let points = (0..=16)
                        .map(|i| {
                            let angle = (i as f32 / 16.0 - 0.5) * 2.45;
                            point(sign * (6.0 + angle.cos() * 7.5), angle.sin() * 13.0)
                        })
                        .collect();
                    painter.add(egui::Shape::line(points, stroke));
                }
            } else {
                for x in [-12.0, 12.0] {
                    painter.line_segment([point(x, -11.0), point(x, 11.0)], stroke);
                }
            }
            if matches!(op, "NC" | "NOT_COIL") {
                painter.line_segment([point(-9.0, 11.0), point(9.0, -11.0)], stroke);
            }
            let symbol = match op {
                "P" => "P",
                "N" => "N",
                "SET" => "S",
                "RESET" => "R",
                _ => "",
            };
            painter.text(center, Align2::CENTER_CENTER, symbol, bold(13.0 * z), color);
            let body = painter.with_clip_rect(cell.intersect(painter.clip_rect()));
            body.text(
                point(0.0, -23.5),
                Align2::CENTER_CENTER,
                name,
                bold(12.5 * z),
                title,
            );
            if let Some(a) = addr {
                let token = self.sim.profile.format(a);
                let img = self.sim.plc.memory.read(a).ok();
                let fld = self.sim.plc.memory.field(a).ok();
                let diverges = self.online
                    && !force
                    && (a.area.is_input() || a.area.is_output())
                    && img.is_some()
                    && fld.is_some()
                    && img != fld;
                if diverges {
                    painter.rect_stroke(
                        symbol_box.expand(3.0 * z),
                        4,
                        Stroke::new(1.8 * z, p.amber),
                        StrokeKind::Inside,
                    );
                }
                let value = img.map(display).unwrap_or_default();
                let note = if force {
                    format!("F {token} = {value}")
                } else if diverges {
                    format!(
                        "Img {} ≠ Cmp {}",
                        value,
                        fld.map(display).unwrap_or_default()
                    )
                } else if self.online {
                    format!("{token} = {value}")
                } else {
                    token
                };
                body.text(
                    point(0.0, 23.5),
                    Align2::CENTER_CENTER,
                    note,
                    FontId::monospace(if diverges { 10.5 * z } else { 11.5 * z }),
                    if force || diverges { p.amber } else { p.sub },
                );
            } else if invalid_operand {
                body.text(
                    point(0.0, 23.5),
                    Align2::CENTER_CENTER,
                    "inválido",
                    FontId::monospace(11.0 * z),
                    p.red,
                );
            }
        } else {
            let body = cell.shrink2(vec2(12.0, 7.0) * z);
            self.wire(cell.left_center(), body.left_center(), before);
            self.wire(body.right_center(), cell.right_center(), on);
            painter.rect_filled(body, 4, if on { p.mint } else { p.surface });
            painter.rect_stroke(
                body,
                4,
                Stroke::new(1.4 * z, if on { p.live } else { p.line }),
                StrokeKind::Inside,
            );
            let text = painter.with_clip_rect(body.shrink(2.0).intersect(painter.clip_rect()));
            if let Some(prog) = self.block_progress(op, args) {
                let (first, _) = self.details(args);
                text.text(
                    point(0.0, -20.5),
                    Align2::CENTER_CENTER,
                    op,
                    bold(12.5 * z),
                    color,
                );
                text.text(
                    point(0.0, -5.5),
                    Align2::CENTER_CENTER,
                    first,
                    FontId::monospace(11.0 * z),
                    p.ink,
                );
                let value_color = if on {
                    p.live
                } else if prog.active {
                    p.blue
                } else {
                    p.sub
                };
                text.text(
                    point(0.0, 8.5),
                    Align2::CENTER_CENTER,
                    prog.summary,
                    FontId::monospace(11.0 * z),
                    value_color,
                );
                let track = Rect::from_min_max(
                    pos2(body.left() + 8.0 * z, center.y + 17.5 * z),
                    pos2(body.right() - 8.0 * z, center.y + 23.5 * z),
                );
                painter.rect_filled(track, 3.0 * z, p.line.gamma_multiply(0.55));
                if prog.ratio > 0.0 {
                    let fill_w = (track.width() * prog.ratio).max(3.0 * z).min(track.width());
                    let fill_rect = Rect::from_min_size(track.min, vec2(fill_w, track.height()));
                    painter.rect_filled(fill_rect, 3.0 * z, if on { p.live } else { p.blue });
                }
            } else {
                text.text(
                    point(0.0, -22.0),
                    Align2::CENTER_CENTER,
                    op,
                    bold(12.5 * z),
                    color,
                );
                let (first, second) = self.details(args);
                text.text(
                    point(0.0, 0.0),
                    Align2::CENTER_CENTER,
                    first,
                    FontId::monospace(11.5 * z),
                    p.ink,
                );
                text.text(
                    point(0.0, 21.0),
                    Align2::CENTER_CENTER,
                    second,
                    FontId::monospace(11.5 * z),
                    if on { p.live } else { p.sub },
                );
            }
        }
    }

    fn operand_value(&self, token: &str) -> Option<Value> {
        if let Ok(addr) = resolve(&self.sim.profile, &self.sim.tags, token) {
            self.sim.plc.memory.read(addr).ok()
        } else {
            literal(token)
        }
    }

    fn block_progress(&self, op: &str, args: &[String]) -> Option<BlockProgress> {
        if !self.online {
            return None;
        }
        let instance = resolve(&self.sim.profile, &self.sim.tags, args.first()?).ok()?;
        match op {
            "TON" | "TOF" | "TP" | "RTO" | "TONR" => {
                let Value::Time(et) = self
                    .sim
                    .plc
                    .memory
                    .read(Address::new(Area::TimerEt, instance.index))
                    .ok()?
                else {
                    return None;
                };
                let pt = args
                    .get(1)
                    .and_then(|tok| self.operand_value(tok))
                    .or_else(|| {
                        self.sim
                            .plc
                            .memory
                            .read(Address::new(Area::TimerPt, instance.index))
                            .ok()
                    })
                    .and_then(|v| match v {
                        Value::Time(ms) => Some(ms),
                        _ => None,
                    })
                    .unwrap_or(0);
                let ratio = if pt > 0 {
                    (et as f32 / pt as f32).clamp(0.0, 1.0)
                } else {
                    f32::from(et > 0)
                };
                let summary = if pt > 0 {
                    format!("{et}/{pt} ms")
                } else {
                    format!("ET = {et} ms")
                };
                Some(BlockProgress {
                    ratio,
                    summary,
                    active: et > 0,
                })
            }
            "CTU" | "CTD" | "CTUD" => {
                let Value::Int(cv) = self
                    .sim
                    .plc
                    .memory
                    .read(Address::new(Area::CounterCv, instance.index))
                    .ok()?
                else {
                    return None;
                };
                let pv = args
                    .get(1)
                    .and_then(|tok| self.operand_value(tok))
                    .and_then(|v| match v {
                        Value::Int(n) => Some(i32::from(n)),
                        Value::DInt(n) => Some(n),
                        _ => None,
                    })
                    .unwrap_or(0);
                let ratio = if pv > 0 {
                    (f32::from(cv.max(0)) / pv as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let summary = if pv > 0 {
                    format!("CV {cv}/{pv}")
                } else {
                    format!("CV = {cv}")
                };
                Some(BlockProgress {
                    ratio,
                    summary,
                    active: cv > 0,
                })
            }
            _ => None,
        }
    }

    fn details(&self, args: &[String]) -> (String, String) {
        let input = args.join(", ");
        let brief = if input.chars().count() > 19 {
            format!("{}…", input.chars().take(17).collect::<String>())
        } else {
            input
        };
        if self.online {
            for token in args {
                if let Ok(a) = resolve(&self.sim.profile, &self.sim.tags, token) {
                    let mut actual = a;
                    let key = match a.area {
                        Area::TimerQ => {
                            actual.area = Area::TimerEt;
                            "ET"
                        }
                        Area::CounterQ => {
                            actual.area = Area::CounterCv;
                            "CV"
                        }
                        _ => token,
                    };
                    if let Ok(v) = self.sim.plc.memory.read(actual) {
                        return (brief, format!("{key} = {}", display(v)));
                    }
                }
            }
        }
        (brief, String::new())
    }

    fn rung(&mut self, number: usize, rect: Rect) {
        let z = self.zoom;
        let rung = &self.editor.project.program.rungs[number];
        let selected = self.editor.selected.rung == number;
        let bp = self.sim.plc.breakpoints.contains(&number);
        let stopped = self.sim.plc.breakpoint() == Some(number);
        let executing = self.active_phase == Some(ScanPhase::ExecuteRung(number));
        let x = rect.left() + 55.0;
        let right = rect.right() - 20.0;
        let body = Rect::from_min_max(pos2(x, rect.top() + 29.0), pos2(right, rect.bottom() - 5.0));
        let painter = self.ui.painter().clone();
        let p = self.palette;
        if executing {
            painter.rect_filled(rect, 0, p.blue.gamma_multiply(0.11));
            painter.rect_filled(
                Rect::from_min_size(rect.min, vec2(4.5, rect.height())),
                0,
                p.blue,
            );
        }
        let head = Rect::from_min_size(rect.min, vec2(rect.width(), 27.0));
        painter.rect_filled(
            head,
            0,
            if stopped {
                p.rung_stopped
            } else if executing {
                p.blue.gamma_multiply(0.22)
            } else if selected {
                p.rung_selected
            } else {
                p.pale
            },
        );
        let marker = Rect::from_min_size(head.min, vec2(48.0, head.height()));
        let hit = self
            .ui
            .interact(
                marker,
                self.ui.make_persistent_id(("stop", number)),
                Sense::click(),
            )
            .on_hover_text("Alternar ponto de parada (F9)");
        if hit.clicked() {
            self.event = Some(Gesture::Breakpoint(number));
        }
        painter.circle_filled(
            marker.left_center() + vec2(12.0, 0.0),
            5.0,
            if bp { p.red } else { p.line },
        );
        painter.text(
            marker.right_center(),
            Align2::RIGHT_CENTER,
            format!("{:02}", number + 1),
            FontId::monospace(13.0),
            if selected { p.blue } else { p.sub },
        );
        let title =
            Rect::from_min_max(pos2(x + 6.0, head.top()), pos2(right - 20.0, head.bottom()));
        let response = self
            .ui
            .interact(
                title,
                self.ui.make_persistent_id(("rung", number)),
                Sense::click(),
            )
            .on_hover_text("Clique duplo para editar o comentário");
        if response.double_clicked() {
            self.event = Some(Gesture::Comment(number));
        } else if response.clicked() {
            self.event = Some(Gesture::Select(Cursor::root(number, 0)));
        }
        let comment = if rung.comment.is_empty() {
            "Adicionar comentário…"
        } else {
            &rung.comment
        };
        painter
            .with_clip_rect(title.intersect(painter.clip_rect()))
            .text(
                title.left_center(),
                Align2::LEFT_CENTER,
                comment,
                FontId::proportional(14.0),
                if rung.comment.is_empty() {
                    p.sub
                } else {
                    p.ink
                },
            );
        response.context_menu(|ui| {
            if ui.button("Editar comentário").clicked() {
                self.event = Some(Gesture::Comment(number));
                ui.close();
            }
            if ui.button("Remover rede").clicked() {
                self.event = Some(Gesture::RemoveRung(number));
                ui.close();
            }
        });
        if executing {
            painter.text(
                pos2(right - 4.0, head.center().y),
                Align2::RIGHT_CENTER,
                "FASE · EXECUTANDO",
                bold(11.0),
                p.blue,
            );
        }
        let left_rail = if self.active_phase == Some(ScanPhase::ReadInputs) {
            Stroke::new(4.5 * z, p.amber)
        } else {
            Stroke::new(3.0 * z, p.ink)
        };
        let right_rail = if self.active_phase == Some(ScanPhase::WriteOutputs) {
            Stroke::new(4.5 * z, p.live)
        } else {
            Stroke::new(3.0 * z, p.ink)
        };
        painter.line_segment(
            [pos2(x, body.top() + 3.0), pos2(x, body.bottom() - 4.0)],
            left_rail,
        );
        painter.line_segment(
            [
                pos2(right, body.top() + 3.0),
                pos2(right, body.bottom() - 4.0),
            ],
            right_rail,
        );
        let network = self
            .sim
            .plc
            .program
            .networks
            .iter()
            .find(|n| n.source == number && n.visited);
        let nodes = if self.online {
            network.map_or(&[][..], |n| n.nodes.as_slice())
        } else {
            &[]
        };
        self.series(
            &rung.elements,
            nodes,
            Cursor::root(number, 0),
            body,
            self.online && network.is_some(),
        );
    }
}

pub struct View<'a> {
    pub online: bool,
    pub zoom: f32,
    pub highlighted: &'a [Cursor],
    pub linked_hover: Option<Address>,
    pub scroll_to_rung: Option<usize>,
    pub active_phase: Option<ScanPhase>,
}

pub fn show(
    ui: &mut Ui,
    editor: &Editor,
    sim: &Simulation,
    references: &CrossReference,
    view: View<'_>,
    pulses: &mut PulseTracker,
) -> GridOutput {
    let View {
        online,
        zoom,
        highlighted,
        linked_hover,
        scroll_to_rung,
        active_phase,
    } = view;
    let mut output = GridOutput {
        gesture: None,
        hovered: None,
    };
    let available = ui.available_width();
    let width = editor
        .project
        .program
        .rungs
        .iter()
        .map(|r| series_size(&r.elements).0 * 116.0 * zoom + 76.0)
        .fold(available, f32::max);
    egui::ScrollArea::both()
        .id_salt("ladder")
        .auto_shrink([false; 2])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let p = palette(ui);
            let mut grid = Grid {
                ui,
                editor,
                sim,
                references,
                event: None,
                hovered: None,
                linked_hover,
                zoom,
                online,
                active_phase,
                any_live_wire: Cell::new(false),
                any_pulse: Cell::new(false),
                pulses: RefCell::new(pulses),
                palette: p,
                highlighted,
            };
            for (i, rung) in editor.project.program.rungs.iter().enumerate() {
                let h = series_size(&rung.elements).1 * 75.0 * zoom + 34.0;
                let (_, rect) = grid.ui.allocate_space(vec2(width, h));
                if scroll_to_rung == Some(i) {
                    grid.ui.scroll_to_rect(rect, Some(egui::Align::Center));
                }
                if grid.ui.is_rect_visible(rect) {
                    grid.rung(i, rect);
                }
            }
            if online
                && (grid.any_pulse.get()
                    || (grid.any_live_wire.get()
                        && !sim.plc.paused()
                        && sim.plc.breakpoint().is_none()))
            {
                grid.ui
                    .ctx()
                    .request_repaint_after(Duration::from_millis(16));
            }
            grid.ui.add_space(10.0);
            grid.ui.horizontal(|ui| {
                ui.add_space(47.0);
                if ui
                    .button("+ Nova rede")
                    .on_hover_text("Ctrl + Enter")
                    .clicked()
                {
                    grid.event = Some(Gesture::AddRung);
                }
                ui.label(
                    egui::RichText::new("Clique duplo para editar. Arraste para mover.")
                        .color(p.sub)
                        .size(13.0),
                );
            });
            output.gesture = grid.event;
            output.hovered = grid.hovered;
        });
    output
}

pub fn same_instance(a: Address, b: Address) -> bool {
    clp_ladder::instance(a) == clp_ladder::instance(b)
}

fn primary_address(
    args: &[String],
    profile: &clp_profiles::Profile,
    tags: &std::collections::BTreeMap<String, String>,
) -> Option<Address> {
    let first = args.first().map(String::as_str).unwrap_or("");
    resolve(profile, tags, first).ok().or_else(|| {
        args.iter()
            .rev()
            .find_map(|tok| resolve(profile, tags, tok).ok())
    })
}

pub fn find_in_rung(
    diagram: &clp_ladder::Diagram,
    rung: usize,
    profile: &clp_profiles::Profile,
    tags: &std::collections::BTreeMap<String, String>,
    target: Address,
) -> Option<Cursor> {
    let series = &diagram.rungs.get(rung)?.elements;
    find_in_series(series, Cursor::root(rung, 0), profile, tags, target)
}

fn find_in_series(
    series: &[Element],
    mut cursor: Cursor,
    profile: &clp_profiles::Profile,
    tags: &std::collections::BTreeMap<String, String>,
    target: Address,
) -> Option<Cursor> {
    let mut fallback = None;
    for (i, element) in series.iter().enumerate() {
        cursor.index = i;
        match element {
            Element::Block { op, args } => {
                let uses_target = args.iter().any(|tok| {
                    resolve(profile, tags, tok)
                        .ok()
                        .is_some_and(|a| same_instance(a, target))
                });
                if uses_target {
                    if coil(op) || !simple(op) {
                        return Some(cursor);
                    }
                    fallback.get_or_insert_with(|| cursor.clone());
                }
            }
            Element::Parallel(paths) => {
                for (branch, path) in paths.iter().enumerate() {
                    if let Some(found) =
                        find_in_series(path, cursor.child(branch), profile, tags, target)
                    {
                        return Some(found);
                    }
                }
            }
        }
    }
    fallback
}

struct BlockTooltip {
    title: String,
    summary: &'static str,
    address: Option<String>,
    live_lines: Vec<(String, String)>,
    forced: Option<String>,
    writers: Option<String>,
    readers: Option<String>,
}

fn operand_value(sim: &Simulation, token: &str) -> Option<Value> {
    if let Ok(addr) = resolve(&sim.profile, &sim.tags, token) {
        sim.plc.memory.read(addr).ok()
    } else {
        literal(token)
    }
}

fn format_rungs(rungs: &[usize]) -> String {
    rungs
        .iter()
        .map(|r| format!("{:02}", r + 1))
        .collect::<Vec<_>>()
        .join(", ")
}

fn build_tooltip(
    op: &str,
    args: &[String],
    sim: &Simulation,
    references: &CrossReference,
    online: bool,
) -> BlockTooltip {
    let (name, summary) = instruction_summary(op);
    let title = format!("{op} — {name}");
    let mut address = None;
    let mut live_lines = Vec::new();
    let mut forced = None;
    let mut writers = None;
    let mut readers = None;

    let first_arg = args.first().map(String::as_str).unwrap_or("");
    let primary = resolve(&sim.profile, &sim.tags, first_arg)
        .ok()
        .or_else(|| {
            args.iter()
                .rev()
                .find_map(|tok| resolve(&sim.profile, &sim.tags, tok).ok())
        });

    if let Some(addr) = primary {
        let canonical = sim.profile.format(addr);
        let tag_label = if !first_arg.is_empty()
            && !first_arg.eq_ignore_ascii_case(&canonical)
            && resolve(&sim.profile, &sim.tags, first_arg).ok() == Some(addr)
        {
            format!("{first_arg} · {canonical}")
        } else {
            canonical
        };
        address = Some(format!(
            "{tag_label} ({})",
            format!("{:?}", addr.area.kind()).to_uppercase()
        ));

        if let Some(fval) = sim.plc.memory.forced(addr) {
            forced = Some(format!("Forçado em {}", display(fval)));
        }

        match op {
            "TON" | "TOF" | "TP" | "RTO" | "TONR" => {
                let et = sim
                    .plc
                    .memory
                    .read(Address::new(Area::TimerEt, addr.index))
                    .ok()
                    .and_then(|v| match v {
                        Value::Time(ms) => Some(ms),
                        _ => None,
                    });
                let pt = args
                    .get(1)
                    .and_then(|tok| operand_value(sim, tok))
                    .or_else(|| {
                        sim.plc
                            .memory
                            .read(Address::new(Area::TimerPt, addr.index))
                            .ok()
                    })
                    .and_then(|v| match v {
                        Value::Time(ms) => Some(ms),
                        _ => None,
                    });
                if let (Some(et), Some(pt)) = (et, pt) {
                    live_lines.push(("ET / PT".into(), format!("{et} ms / {pt} ms")));
                } else if let Some(et) = et {
                    live_lines.push(("ET".into(), format!("{et} ms")));
                }
                if online {
                    if let Ok(q) = sim.plc.memory.read(Address::new(Area::TimerQ, addr.index)) {
                        live_lines.push(("Saída Q".into(), display(q)));
                    }
                    if let Ok(in_val) = sim.plc.memory.read(Address::new(Area::TimerIn, addr.index))
                    {
                        live_lines.push(("Entrada IN".into(), display(in_val)));
                    }
                }
            }
            "CTU" | "CTD" | "CTUD" => {
                let cv = sim
                    .plc
                    .memory
                    .read(Address::new(Area::CounterCv, addr.index))
                    .ok()
                    .and_then(|v| match v {
                        Value::Int(n) => Some(n),
                        _ => None,
                    });
                let pv = args
                    .get(1)
                    .and_then(|tok| operand_value(sim, tok))
                    .and_then(|v| match v {
                        Value::Int(n) => Some(i32::from(n)),
                        Value::DInt(n) => Some(n),
                        _ => None,
                    });
                if let (Some(cv), Some(pv)) = (cv, pv) {
                    live_lines.push(("CV / PV".into(), format!("{cv} / {pv}")));
                } else if let Some(cv) = cv {
                    live_lines.push(("CV".into(), cv.to_string()));
                }
                if online
                    && let Ok(q) = sim
                        .plc
                        .memory
                        .read(Address::new(Area::CounterQ, addr.index))
                {
                    live_lines.push(("Saída Q".into(), display(q)));
                }
            }
            _ => {
                if let Ok(val) = sim.plc.memory.read(addr) {
                    live_lines.push(("Valor".into(), display(val)));
                    if (addr.area.is_input() || addr.area.is_output())
                        && let Ok(field) = sim.plc.memory.field(addr)
                        && field != val
                    {
                        live_lines.push(("Campo".into(), display(field)));
                    }
                }
            }
        }

        let w = references.writers(addr);
        if !w.is_empty() {
            let prefix = if w.len() == 1 {
                "Escrito na rede"
            } else {
                "Escrito nas redes"
            };
            writers = Some(format!("{prefix} {}", format_rungs(&w)));
        } else if addr.area.is_input() {
            writers = Some("Entrada de campo (planta / E/S)".into());
        } else if addr.area == Area::System {
            writers = Some("Bit de sistema do CLP".into());
        }

        let r = references.readers(addr);
        if !r.is_empty() {
            let prefix = if r.len() == 1 {
                "Lido na rede"
            } else {
                "Lido nas redes"
            };
            readers = Some(format!("{prefix} {}", format_rungs(&r)));
        }
    }

    BlockTooltip {
        title,
        summary,
        address,
        live_lines,
        forced,
        writers,
        readers,
    }
}

fn render_tooltip(ui: &mut Ui, tip: &BlockTooltip, p: Palette) {
    ui.set_max_width(300.0);
    ui.label(label(&tip.title, 13.0, p.ink));
    ui.label(RichText::new(tip.summary).size(12.5).color(p.sub));
    if let Some(addr) = &tip.address {
        ui.separator();
        ui.label(RichText::new(addr).monospace().size(12.5).color(p.ink));
    }
    for (k, v) in &tip.live_lines {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{k}:")).size(12.5).color(p.sub));
            ui.label(RichText::new(v).monospace().size(12.5).color(p.live));
        });
    }
    if let Some(f) = &tip.forced {
        ui.label(label(f, 12.0, p.amber));
    }
    if tip.writers.is_some() || tip.readers.is_some() {
        ui.separator();
        if let Some(w) = &tip.writers {
            ui.label(RichText::new(w).size(12.5).color(p.blue));
        }
        if let Some(r) = &tip.readers {
            ui.label(RichText::new(r).size(12.5).color(p.sub));
        }
    }
}

fn instruction_summary(op: &str) -> (&'static str, &'static str) {
    match op {
        "NO" => ("Contato NA", "Conduz quando o operando está em 1."),
        "NC" => ("Contato NF", "Conduz quando o operando está em 0."),
        "P" => (
            "Borda de subida",
            "Gera pulso de 1 scan na transição 0 → 1 do operando.",
        ),
        "N" => (
            "Borda de descida",
            "Gera pulso de 1 scan na transição 1 → 0 do operando.",
        ),
        "COIL" => ("Bobina", "Grava a continuidade da rede no operando."),
        "NOT_COIL" => (
            "Bobina negada",
            "Grava o inverso da continuidade da rede no operando.",
        ),
        "SET" => ("Memorizar (SET)", "Fixa o operando em 1 quando energizada."),
        "RESET" => (
            "Desligar (RESET)",
            "Zera o operando para 0 quando energizada.",
        ),
        "TON" => (
            "Temporizador na energização",
            "Liga a saída Q após IN permanecer em 1 pelo tempo PT.",
        ),
        "TOF" => (
            "Temporizador na desenergização",
            "Mantém Q em 1 por PT após a queda de IN.",
        ),
        "TP" => (
            "Temporizador de pulso",
            "Mantém Q em 1 por exatamente PT a partir da subida de IN.",
        ),
        "RTO" | "TONR" => (
            "Temporizador retentivo",
            "Acumula o tempo ET enquanto IN está em 1 até atingir PT.",
        ),
        "CTU" => (
            "Contador crescente",
            "Incrementa CV a cada borda de subida; liga Q quando CV ≥ PV.",
        ),
        "CTD" => (
            "Contador decrescente",
            "Decrementa CV a cada borda de subida; liga Q quando CV ≤ 0.",
        ),
        "CTUD" => (
            "Contador bidirecional",
            "Conta para cima em CU e para baixo em CD com limite PV.",
        ),
        "SR" => ("Biestável SR", "Memoriza o bit com prioridade de SET."),
        "RS" => ("Biestável RS", "Memoriza o bit com prioridade de RESET."),
        "ADD" => ("Soma", "Calcula A + B e grava no destino."),
        "SUB" => ("Subtração", "Calcula A − B e grava no destino."),
        "MUL" => ("Multiplicação", "Calcula A × B e grava no destino."),
        "DIV" => ("Divisão", "Calcula A ÷ B e grava no destino."),
        "MOD" => ("Resto", "Calcula o resto de A ÷ B no destino."),
        "MOVE" => ("Transferência", "Copia o valor de entrada para o destino."),
        "NORM_X" => ("Normalização", "Converte um valor da faixa para 0,0..1,0."),
        "SCALE_X" => ("Escala", "Converte 0,0..1,0 para a faixa mínima..máxima."),
        "PID" => (
            "Controlador PID",
            "Calcula a saída proporcional, integral e derivativa entre SP e PV.",
        ),
        "EQ" => ("Igual (=)", "Conduz quando os dois valores são iguais."),
        "NE" => ("Diferente (≠)", "Conduz quando os valores diferem."),
        "GT" => ("Maior (>)", "Conduz quando o primeiro valor é maior."),
        "GE" => ("Maior ou igual (≥)", "Conduz quando A ≥ B."),
        "LT" => ("Menor (<)", "Conduz quando o primeiro valor é menor."),
        "LE" => ("Menor ou igual (≤)", "Conduz quando A ≤ B."),
        "AND" | "OR" | "XOR" | "NOT" | "SHL" | "SHR" | "ROL" | "ROR" => (
            "Operação lógica/bits",
            "Opera bit a bit sobre os operandos e grava no destino.",
        ),
        "NEG" | "ABS" => (
            "Operação numérica",
            "Transforma o valor e grava no destino.",
        ),
        "LABEL" | "JMP" | "SUBROUTINE" | "CALL" | "RET" | "END" => (
            "Controle de fluxo",
            "Desvia ou encerra a execução do programa Ladder.",
        ),
        "FB" | "USE" => (
            "Bloco de função",
            "Declara ou instancia um bloco de função reutilizável.",
        ),
        _ => ("Instrução Ladder", "Executa a operação sobre os operandos."),
    }
}

pub fn search(
    diagram: &clp_ladder::Diagram,
    profile: &clp_profiles::Profile,
    tags: &std::collections::BTreeMap<String, String>,
    query: &str,
) -> Vec<Cursor> {
    let needle = query.trim().to_ascii_uppercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut found = Vec::new();
    for (rung_idx, rung) in diagram.rungs.iter().enumerate() {
        let before = found.len();
        search_series(
            &rung.elements,
            Cursor::root(rung_idx, 0),
            profile,
            tags,
            &needle,
            &mut found,
        );
        if found.len() == before && rung.comment.to_ascii_uppercase().contains(&needle) {
            found.push(Cursor::root(rung_idx, 0));
        }
    }
    found
}

fn search_series(
    series: &[Element],
    mut cursor: Cursor,
    profile: &clp_profiles::Profile,
    tags: &std::collections::BTreeMap<String, String>,
    needle: &str,
    found: &mut Vec<Cursor>,
) {
    for (i, element) in series.iter().enumerate() {
        cursor.index = i;
        match element {
            Element::Block { op, args } => {
                let mut matched = op.to_ascii_uppercase().contains(needle);
                if !matched {
                    for arg in args {
                        if arg.to_ascii_uppercase().contains(needle) {
                            matched = true;
                            break;
                        }
                        if let Ok(addr) = resolve(profile, tags, arg) {
                            let canonical = profile.format(addr);
                            if canonical.to_ascii_uppercase().contains(needle) {
                                matched = true;
                                break;
                            }
                            if tags.iter().any(|(name, tok)| {
                                tok.eq_ignore_ascii_case(&canonical)
                                    && name.to_ascii_uppercase().contains(needle)
                            }) {
                                matched = true;
                                break;
                            }
                        }
                    }
                }
                if matched {
                    found.push(cursor.clone());
                }
            }
            Element::Parallel(paths) => {
                for (branch, path) in paths.iter().enumerate() {
                    search_series(path, cursor.child(branch), profile, tags, needle, found);
                }
            }
        }
    }
}

pub fn minimap(
    ui: &mut Ui,
    editor: &Editor,
    sim: &Simulation,
    online: bool,
    highlighted: &[Cursor],
) -> Option<usize> {
    let p = palette(ui);
    let mut jump = None;
    let map_w = ui.available_width().max(76.0);
    let map_h = ui.available_height().max(80.0);
    egui::Frame::NONE
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.line))
        .inner_margin(egui::Margin::symmetric(5, 6))
        .show(ui, |ui| {
            ui.set_width((map_w - 12.0).max(64.0));
            ui.set_min_height((map_h - 14.0).max(60.0));
            ui.label(label("Mapa", 11.5, p.sub));
            egui::ScrollArea::vertical()
                .id_salt("ladder-minimap")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    let inner_w = ui.available_width().max(56.0);
                    for (i, rung) in editor.project.program.rungs.iter().enumerate() {
                        let (_, rows) = series_size(&rung.elements);
                        let row_h = (rows * 16.0).clamp(18.0, 42.0);
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(inner_w, row_h), Sense::click_and_drag());
                        if response.clicked() || response.dragged() {
                            jump = Some(i);
                        }
                        if ui.is_rect_visible(rect) {
                            let painter = ui.painter();
                            let selected = editor.selected.rung == i;
                            let has_match = highlighted.iter().any(|c| c.rung == i);
                            let bp = sim.plc.breakpoints.contains(&i);
                            let network = sim
                                .plc
                                .program
                                .networks
                                .iter()
                                .find(|n| n.source == i && n.visited);
                            let rung_live = online
                                && network
                                    .is_some_and(|n| n.nodes.last().is_some_and(|nd| nd.powered));
                            let fill = if selected {
                                p.rung_selected
                            } else if has_match {
                                p.amber.gamma_multiply(0.20)
                            } else {
                                p.pale
                            };
                            let border = if selected {
                                p.blue
                            } else if has_match {
                                p.amber
                            } else if response.hovered() {
                                p.sub
                            } else {
                                p.line
                            };
                            painter.rect_filled(rect, 3.0, fill);
                            painter.rect_stroke(
                                rect,
                                3.0,
                                Stroke::new(if selected || has_match { 1.2 } else { 0.8 }, border),
                                StrokeKind::Inside,
                            );
                            if bp {
                                painter.circle_filled(
                                    pos2(rect.left() + 4.5, rect.center().y),
                                    2.5,
                                    p.red,
                                );
                            }
                            painter.text(
                                pos2(rect.left() + 10.0, rect.center().y),
                                Align2::LEFT_CENTER,
                                format!("{:02}", i + 1),
                                FontId::monospace(9.5),
                                if selected { p.blue } else { p.sub },
                            );
                            let rail_l = rect.left() + 26.0;
                            let rail_r = rect.right() - 5.0;
                            if rail_r > rail_l + 6.0 {
                                let mid_y = rect.center().y;
                                painter.line_segment(
                                    [pos2(rail_l, mid_y), pos2(rail_r, mid_y)],
                                    Stroke::new(1.0, if rung_live { p.live } else { p.line }),
                                );
                                let count = rung.elements.len().max(1);
                                let span = rail_r - rail_l;
                                let step = span / count as f32;
                                for (idx, _) in rung.elements.iter().enumerate() {
                                    let node_on = online
                                        && network
                                            .and_then(|n| n.nodes.get(idx))
                                            .is_some_and(|n| n.powered);
                                    let el_match = highlighted.iter().any(|c| {
                                        c.rung == i && c.path.is_empty() && c.index == idx
                                    });
                                    let cx = rail_l + step * (idx as f32 + 0.5);
                                    let bw = (step * 0.6).clamp(4.0, 12.0);
                                    let pill = Rect::from_center_size(
                                        pos2(cx, mid_y),
                                        vec2(bw, (row_h * 0.42).clamp(6.0, 11.0)),
                                    );
                                    let color = if el_match {
                                        p.amber
                                    } else if node_on {
                                        p.live
                                    } else {
                                        p.sub
                                    };
                                    painter.rect_filled(pill, 1.5, color);
                                }
                            }
                        }
                        response
                            .on_hover_text(format!("Ir para a rede {:02}", i + 1))
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                    }
                });
        });
    jump
}

#[cfg(test)]
mod tests {
    use super::*;
    use clp_core::{Mode, Value};
    use clp_scenario::LESSONS;
    use eframe::egui::{Context, RawInput, Shape};

    fn run_grid(
        ctx: &Context,
        editor: &Editor,
        sim: &Simulation,
        references: &CrossReference,
        online: bool,
        time: f64,
        pulses: &mut PulseTracker,
    ) -> (Vec<egui::epaint::ClippedShape>, Duration) {
        let mut shapes = Vec::new();
        let mut delay = Duration::MAX;
        for _ in 0..3 {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 500.0))),
                time: Some(time),
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    show(
                        ui,
                        editor,
                        sim,
                        references,
                        View {
                            online,
                            zoom: 1.0,
                            highlighted: &[],
                            linked_hover: None,
                            scroll_to_rung: None,
                            active_phase: sim.plc.phase(),
                        },
                        pulses,
                    );
                });
            });
            out.textures_delta.clear();
            delay = out
                .viewport_output
                .values()
                .next()
                .map_or(Duration::MAX, |v| v.repaint_delay);
            shapes = out.shapes;
        }
        (shapes, delay)
    }

    fn current_dashes(shapes: &[egui::epaint::ClippedShape]) -> Vec<[Pos2; 2]> {
        let dash_color = Color32::from_white_alpha(150);
        shapes
            .iter()
            .filter_map(|item| match item.shape {
                Shape::LineSegment { points, stroke } if stroke.color == dash_color => Some(points),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn wire_phase_aligns_across_connected_segments() {
        let period = 14.0_f32;
        let t = 0.35;
        // Horizontal continuity: end of segment 1 matches start of segment 2
        let p1 = wire_phase(pos2(10.0, 50.0), pos2(60.0, 50.0), t, 1.0);
        let p2 = wire_phase(pos2(60.0, 50.0), pos2(120.0, 50.0), t, 1.0);
        let global1 = (10.0 + p1).rem_euclid(period);
        let global2 = (60.0 + p2).rem_euclid(period);
        assert!((global1 - global2).abs() < 1e-4);

        // Vertical upward continuity (seal-in return bus)
        let u1 = wire_phase(pos2(200.0, 180.0), pos2(200.0, 105.0), t, 1.0);
        let u2 = wire_phase(pos2(200.0, 105.0), pos2(200.0, 30.0), t, 1.0);
        let y1 = (180.0 - u1).rem_euclid(period);
        let y2 = (105.0 - u2).rem_euclid(period);
        assert!((y1 - y2).abs() < 1e-4);
    }

    #[test]
    fn energized_seal_in_wires_animate_in_run_and_stop_when_offline()
    -> Result<(), Box<dyn std::error::Error>> {
        let project = LESSONS
            .iter()
            .find(|l| l.id == "motor")
            .ok_or("missing motor lesson")?
            .project()?;
        let editor = Editor::new(project.clone());
        let mut sim = Simulation::new(&project)?;
        let refs =
            clp_ladder::compile(&project.program, &project.profile, &project.tags)?.references;
        sim.mode(Mode::Run)?;
        // Press start to latch KM, then release so only the seal-in branch conducts.
        sim.plant.set_control("start", Value::Bool(true))?;
        sim.tick(false)?;
        sim.plant.set_control("start", Value::Bool(false))?;
        sim.tick(false)?;
        assert_eq!(sim.plant.signal("start")?, Value::Bool(false));
        assert_eq!(sim.plant.signal("main")?, Value::Bool(true));

        let ctx = Context::default();
        let mut pulses = PulseTracker::default();
        let (shapes_t0, delay_run) = run_grid(&ctx, &editor, &sim, &refs, true, 0.0, &mut pulses);
        let (shapes_t1, _) = run_grid(&ctx, &editor, &sim, &refs, true, 0.1, &mut pulses);
        let dashes_t0 = current_dashes(&shapes_t0);
        let dashes_t1 = current_dashes(&shapes_t1);

        assert!(!dashes_t0.is_empty(), "expected current dashes in RUN");
        assert_ne!(dashes_t0, dashes_t1, "dashes must advance with time");
        assert!(
            dashes_t0
                .iter()
                .any(|[a, b]| (a.x - b.x).abs() < 0.1 && (a.y - b.y).abs() > 0.5),
            "expected dashes on vertical seal-in wires"
        );
        assert!(
            delay_run <= Duration::from_millis(20),
            "RUN must schedule repaint for wire current animation"
        );

        // Pausing freezes repaint requests once active pulses settle (> 300 ms).
        sim.plc.pause();
        let (shapes_paused, delay_paused) =
            run_grid(&ctx, &editor, &sim, &refs, true, 0.5, &mut pulses);
        assert!(!current_dashes(&shapes_paused).is_empty());
        assert!(delay_paused > Duration::from_millis(100));

        // Offline mode shows no current dashes.
        let (shapes_off, _) = run_grid(&ctx, &editor, &sim, &refs, false, 0.5, &mut pulses);
        assert!(current_dashes(&shapes_off).is_empty());
        Ok(())
    }

    #[test]
    fn timer_and_counter_blocks_render_progress_bars_when_online()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = LESSONS
            .iter()
            .find(|l| l.id == "motor")
            .ok_or("missing motor lesson")?
            .project()?;
        project.program = "NO($ON) TON(T0, T#1s)\nNO($ON) TP(T1, T#500ms)\nNO(START) CTU(C0, 4)\nNO(START) TOF(T2, T#1s)"
            .parse()?;
        let editor = Editor::new(project.clone());
        let mut sim = Simulation::new(&project)?;
        let refs = CrossReference::default();
        sim.mode(Mode::Run)?;

        // Pulse START twice to advance CTU to 2/4 and run ~500 ms so TON is mid-way.
        sim.plant.set_control("start", Value::Bool(true))?;
        sim.tick(false)?;
        sim.plant.set_control("start", Value::Bool(false))?;
        sim.tick(false)?;
        sim.plant.set_control("start", Value::Bool(true))?;
        for _ in 0..48 {
            sim.tick(false)?;
        }

        let ctx = Context::default();
        crate::style::configure(&ctx);
        let mut pulses = PulseTracker::default();
        let (shapes_on, _) = run_grid(&ctx, &editor, &sim, &refs, true, 0.2, &mut pulses);
        let texts: Vec<String> = shapes_on
            .iter()
            .filter_map(|item| match &item.shape {
                Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        assert!(
            texts.iter().any(|t| t.contains("/1000 ms")),
            "expected ET/PT label for TON/TOF, got {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == "CV 2/4"),
            "expected CV 2/4 label for CTU, got {texts:?}"
        );
        let progress_fills = shapes_on
            .iter()
            .filter(|item| {
                matches!(
                    &item.shape,
                    Shape::Rect(r) if (r.fill == BLUE || r.fill == LIVE) && (r.rect.height() - 6.0).abs() < 0.5
                )
            })
            .count();
        assert!(
            progress_fills >= 2,
            "expected filled progress bars for active timer/counter blocks, got {progress_fills}"
        );

        // Offline mode does not render progress bars.
        let (shapes_off, _) = run_grid(&ctx, &editor, &sim, &refs, false, 0.2, &mut pulses);
        let offline_bars = shapes_off
            .iter()
            .filter(|item| {
                matches!(
                    &item.shape,
                    Shape::Rect(r) if (r.fill == BLUE || r.fill == LIVE) && (r.rect.height() - 6.0).abs() < 0.5
                )
            })
            .count();
        assert_eq!(offline_bars, 0);
        Ok(())
    }

    #[test]
    fn tooltip_reports_timer_et_pt_values_and_writer_rungs()
    -> Result<(), Box<dyn std::error::Error>> {
        let project = LESSONS
            .iter()
            .find(|l| l.id == "star_delta")
            .ok_or("missing star_delta lesson")?
            .project()?;
        let refs =
            clp_ladder::compile(&project.program, &project.profile, &project.tags)?.references;
        let mut sim = Simulation::new(&project)?;
        sim.mode(Mode::Run)?;
        sim.plant.set_control("start", Value::Bool(true))?;
        for _ in 0..50 {
            sim.tick(false)?;
        }

        // Timer block tooltip shows ET / PT, summary, and writer rung 02.
        let ton_tip = build_tooltip("TON", &["T0".into(), "T#2s".into()], &sim, &refs, true);
        assert!(ton_tip.title.starts_with("TON"));
        assert!(
            ton_tip
                .live_lines
                .iter()
                .any(|(k, v)| k == "ET / PT" && v.contains("/ 2000 ms")),
            "expected ET / PT in timer tooltip, got {:?}",
            ton_tip.live_lines
        );
        assert_eq!(ton_tip.writers.as_deref(), Some("Escrito na rede 02"));

        // Contact reading MAIN points to writer rung 01 and live value 1.
        let main_tip = build_tooltip("NO", &["MAIN".into()], &sim, &refs, true);
        assert_eq!(main_tip.writers.as_deref(), Some("Escrito na rede 01"));
        assert!(
            main_tip
                .live_lines
                .iter()
                .any(|(k, v)| k == "Valor" && v == "1")
        );

        // Input contact without Ladder writer explains it comes from field I/O.
        let start_tip = build_tooltip("NO", &["START".into()], &sim, &refs, true);
        assert_eq!(
            start_tip.writers.as_deref(),
            Some("Entrada de campo (planta / E/S)")
        );
        Ok(())
    }

    #[test]
    fn state_change_pulses_for_300ms_and_then_settles() -> Result<(), Box<dyn std::error::Error>> {
        let project = LESSONS
            .iter()
            .find(|l| l.id == "motor")
            .ok_or("missing motor lesson")?
            .project()?;
        let editor = Editor::new(project.clone());
        let mut sim = Simulation::new(&project)?;
        let refs = CrossReference::default();
        sim.mode(Mode::Run)?;
        sim.plc.pause();

        let ctx = Context::default();
        crate::style::configure(&ctx);
        let mut pulses = PulseTracker::default();
        let pulse_halos = |shapes: &[egui::epaint::ClippedShape]| -> usize {
            shapes
                .iter()
                .filter(|item| {
                    matches!(
                        &item.shape,
                        Shape::Rect(r)
                            if r.stroke_kind == StrokeKind::Outside && r.stroke.width > 0.5
                    )
                })
                .count()
        };

        // Before any change, no pulse halos are drawn.
        let (before, _) = run_grid(&ctx, &editor, &sim, &refs, true, 1.0, &mut pulses);
        assert_eq!(pulse_halos(&before), 0);

        // Forcing KM while paused stamps the change immediately and triggers a ~300 ms pulse.
        let km = resolve(&sim.profile, &sim.tags, "KM")?;
        sim.plc.memory.force(km, Some(Value::Bool(true)))?;
        let (during, delay_during) = run_grid(&ctx, &editor, &sim, &refs, true, 1.05, &mut pulses);
        assert!(
            pulse_halos(&during) >= 2,
            "expected pulse halos on KM contact and coil"
        );
        assert!(
            delay_during <= Duration::from_millis(20),
            "active pulse must schedule repaint even while paused"
        );

        // After 300 ms the pulse settles and stops requesting repaints.
        let (after, delay_after) = run_grid(&ctx, &editor, &sim, &refs, true, 1.40, &mut pulses);
        assert_eq!(pulse_halos(&after), 0);
        assert!(delay_after > Duration::from_millis(100));
        Ok(())
    }

    #[test]
    fn search_matches_tags_canonical_addresses_branches_and_instructions()
    -> Result<(), Box<dyn std::error::Error>> {
        let project = LESSONS
            .iter()
            .find(|l| l.id == "star_delta")
            .ok_or("missing star_delta lesson")?
            .project()?;
        let by_tag = search(&project.program, &project.profile, &project.tags, "MAIN");
        assert!(by_tag.len() >= 4, "expected MAIN in seal-in and coils");
        assert!(
            by_tag.iter().any(|c| !c.path.is_empty()),
            "expected match inside parallel seal-in branch"
        );
        // Searching by canonical address resolves to the same usages as the tag.
        let by_addr = search(&project.program, &project.profile, &project.tags, "%QX0.0");
        assert_eq!(by_tag, by_addr);

        let timers = search(&project.program, &project.profile, &project.tags, "TON");
        assert!(!timers.is_empty());
        Ok(())
    }
}
