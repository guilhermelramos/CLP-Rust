use crate::{ClipKind, Cursor, Editor, editor::Placement, style::*};
use clp_core::{Address, Area, Clock, Node, Operation, ProcessImage, ScanPhase, Value};
use clp_ladder::{CrossReference, Element, literal, resolve};
use clp_scenario::{Project, Simulation};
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
const RISE_DURATION_S: f64 = 0.12;
const FALL_DURATION_S: f64 = 0.18;
const BAR_DURATION_S: f64 = 0.09;

#[derive(Clone, Copy)]
struct PulseMark {
    stamp: Clock,
    value: Value,
    started_at: f64,
}

#[derive(Clone, Copy)]
struct SmoothValue {
    current: f32,
    start: f32,
    target: f32,
    started_at: f64,
    duration: f64,
    seen_gen: u64,
}

impl SmoothValue {
    fn sample(&mut self, target: f32, now: f64, rise: f64, fall: f64, frame: u64) -> (f32, bool) {
        self.seen_gen = frame;
        if (self.target - target).abs() > 1e-4 {
            self.start = self.current;
            self.target = target;
            self.started_at = now;
            self.duration = if target > self.start { rise } else { fall };
        }
        if self.duration <= 0.0 || now < self.started_at {
            self.current = self.target;
            return (self.current, false);
        }
        let elapsed = now - self.started_at;
        if elapsed >= self.duration {
            self.current = self.target;
            self.duration = 0.0;
            (self.current, false)
        } else {
            let u = (elapsed / self.duration).clamp(0.0, 1.0) as f32;
            // Cubic ease-out: snappy onset, gentle settle.
            let eased = 1.0 - (1.0 - u).powi(3);
            self.current = self.start + (self.target - self.start) * eased;
            (self.current, true)
        }
    }
}

#[derive(Default)]
pub struct PulseTracker {
    marks: BTreeMap<Address, PulseMark>,
    conduction: BTreeMap<u64, SmoothValue>,
    bars: BTreeMap<u64, SmoothValue>,
    frame_gen: u64,
}

impl PulseTracker {
    pub fn clear(&mut self) {
        self.marks.clear();
        self.conduction.clear();
        self.bars.clear();
    }

    fn clear_conduction(&mut self) {
        self.conduction.clear();
        self.bars.clear();
    }

    fn begin_frame(&mut self) {
        self.frame_gen = self.frame_gen.wrapping_add(1);
    }

    fn prune_stale(&mut self) {
        let frame = self.frame_gen;
        if self.conduction.len() > 2048 {
            self.conduction
                .retain(|_, v| frame.wrapping_sub(v.seen_gen) <= 600);
        }
        if self.bars.len() > 512 {
            self.bars
                .retain(|_, v| frame.wrapping_sub(v.seen_gen) <= 600);
        }
    }

    fn conduction_level(&mut self, key: u64, on: bool, now: f64) -> (f32, bool) {
        let target = if on { 1.0 } else { 0.0 };
        let frame = self.frame_gen;
        let entry = self.conduction.entry(key).or_insert(SmoothValue {
            current: target,
            start: target,
            target,
            started_at: now,
            duration: 0.0,
            seen_gen: frame,
        });
        entry.sample(target, now, RISE_DURATION_S, FALL_DURATION_S, frame)
    }

    fn bar_ratio(&mut self, key: u64, target: f32, now: f64) -> (f32, bool) {
        let target = target.clamp(0.0, 1.0);
        let frame = self.frame_gen;
        let entry = self.bars.entry(key).or_insert(SmoothValue {
            current: target,
            start: target,
            target,
            started_at: now,
            duration: 0.0,
            seen_gen: frame,
        });
        entry.sample(target, now, BAR_DURATION_S, BAR_DURATION_S, frame)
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

fn anim_key(cursor: &Cursor, slot: u8, extra: usize) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    let mix = |h: &mut u64, v: u64| {
        *h ^= v;
        *h = h.wrapping_mul(0x0100_0000_01b3);
    };
    mix(&mut h, cursor.rung as u64);
    mix(&mut h, cursor.path.len() as u64);
    for &(elem, branch) in &cursor.path {
        mix(&mut h, elem as u64);
        mix(&mut h, branch as u64);
    }
    mix(&mut h, cursor.index as u64);
    mix(&mut h, u64::from(slot));
    mix(&mut h, extra as u64);
    h
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    if t <= 0.0 {
        return a;
    }
    if t >= 1.0 {
        return b;
    }
    let [ar, ag, ab, aa] = a.to_srgba_unmultiplied();
    let [br, bg, bb, ba] = b.to_srgba_unmultiplied();
    let mix = |x: u8, y: u8| -> u8 {
        (f32::from(x) + (f32::from(y) - f32::from(x)) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgba_unmultiplied(mix(ar, br), mix(ag, bg), mix(ab, bb), mix(aa, ba))
}

#[derive(Clone, Copy)]
pub(crate) enum Drag {
    Instruction(&'static str),
    Rung(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ContextAction {
    CopyRung,
    CutRung,
    PasteRung,
    DuplicateRung,
    CopyElement,
    PasteElement,
    CopyBranch,
    PasteBranch,
}

pub enum Gesture {
    Place(&'static str, Placement),
    MoveRung(usize, usize),
    Select(Cursor),
    Edit(Cursor),
    Insert(Cursor),
    Delete(Cursor),
    Branch(Cursor),
    Action(Cursor, ContextAction),
    Move(Cursor, Cursor),
    Breakpoint(usize),
    Comment(usize),
    AddRung,
    RemoveRung(usize),
}

fn block_width(op: &str) -> f32 {
    if simple(op) {
        1.0
    } else if matches!(
        op,
        "LIMIT" | "MIN" | "MAX" | "SEL" | "NORM_X" | "SCALE_X" | "PID"
    ) {
        1.88
    } else if matches!(
        op,
        "EQ" | "NE"
            | "GT"
            | "GE"
            | "LT"
            | "LE"
            | "ADD"
            | "SUB"
            | "MUL"
            | "DIV"
            | "MOD"
            | "EXPT"
            | "AND"
            | "OR"
            | "XOR"
            | "SHL"
            | "SHR"
            | "ROL"
            | "ROR"
    ) {
        1.68
    } else {
        1.52
    }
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
        Element::Block { op, .. } => (block_width(op), 1.0),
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
fn flow_control(op: &str) -> bool {
    matches!(
        op,
        "LABEL" | "JMP" | "SUBROUTINE" | "CALL" | "RET" | "END" | "FB" | "USE"
    )
}

fn fit_text(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_owned()
    } else if max_chars <= 2 {
        text.chars().take(max_chars).collect()
    } else {
        format!("{}…", text.chars().take(max_chars - 1).collect::<String>())
    }
}

fn compact_value(value: Value) -> String {
    match value {
        Value::Bool(b) => if b { "1" } else { "0" }.into(),
        Value::Int(v) => v.to_string(),
        Value::DInt(v) => v.to_string(),
        Value::Time(ms) => format!("{ms}ms"),
        Value::Real(v) => {
            let formatted = format!("{v:.2}");
            let trimmed = formatted.trim_end_matches('0').trim_end_matches('.');
            if trimmed == "-0" || trimmed.is_empty() {
                "0".into()
            } else {
                trimmed.into()
            }
        }
    }
}

fn compare_symbol(op: &str) -> Option<&'static str> {
    Some(match op {
        "EQ" => "=",
        "NE" => "≠",
        "GT" => ">",
        "GE" => "≥",
        "LT" => "<",
        "LE" => "≤",
        _ => return None,
    })
}

fn binary_symbol(op: &str) -> Option<&'static str> {
    Some(match op {
        "ADD" => "+",
        "SUB" => "−",
        "MUL" => "×",
        "DIV" => "÷",
        "MOD" => "%",
        "EXPT" => "^",
        "AND" => "&",
        "OR" => "|",
        "XOR" => "⊕",
        "SHL" => "<<",
        "SHR" => ">>",
        "ROL" => "ROL",
        "ROR" => "ROR",
        _ => return None,
    })
}

fn bit_value_of(word: Value, bit_idx: Value) -> Option<(u32, u8)> {
    let (bits, width) = match word {
        Value::Int(v) => (u64::from(v as u16), 16_u32),
        Value::DInt(v) => (u64::from(v as u32), 32_u32),
        _ => return None,
    };
    let n = bit_idx.as_number();
    if !(0.0..f64::from(width)).contains(&n) {
        return None;
    }
    let idx = n as u32;
    Some((idx, ((bits >> idx) & 1) as u8))
}

struct BlockLive {
    expr: String,
    live: String,
    progress: Option<f32>,
    active: bool,
    invalid: bool,
}

pub struct GridOutput {
    pub gesture: Option<Gesture>,
    pub hovered: Option<Address>,
}

struct Grid<'a> {
    ui: &'a mut Ui,
    editor: &'a Editor,
    sim: &'a Simulation,
    formal_pins: &'a [String],
    references: &'a CrossReference,
    event: Option<Gesture>,
    hovered: Option<Address>,
    linked_hover: Option<Address>,
    zoom: f32,
    online: bool,
    active_phase: Option<ScanPhase>,
    instruction: Option<(&'static str, Pos2)>,
    any_live_wire: Cell<bool>,
    any_pulse: Cell<bool>,
    any_smooth: Cell<bool>,
    pulses: RefCell<&'a mut PulseTracker>,
    palette: Palette,
    highlighted: &'a [Cursor],
    clipboard: Option<ClipKind>,
    network_label: &'a dyn Fn(usize) -> String,
    accent: Option<Color32>,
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
    fn smooth_level(&self, key: u64, powered: bool) -> f32 {
        if !self.online {
            return 0.0;
        }
        let now = self.ui.input(|i| i.time);
        let (level, animating) = self.pulses.borrow_mut().conduction_level(key, powered, now);
        if animating {
            self.any_smooth.set(true);
        }
        level
    }

    fn smooth_bar(&self, key: u64, ratio: f32) -> f32 {
        if !self.online {
            return 0.0;
        }
        let now = self.ui.input(|i| i.time);
        let (smooth, animating) = self.pulses.borrow_mut().bar_ratio(key, ratio, now);
        if animating {
            self.any_smooth.set(true);
        }
        smooth
    }

    fn wire(&self, key: u64, a: Pos2, b: Pos2, powered: bool) {
        let level = self.smooth_level(key, powered);
        let p = self.palette;
        let painter = self.ui.painter();
        if level > 0.05 {
            painter.line_segment(
                [a, b],
                Stroke::new(6.0 * self.zoom, p.live.gamma_multiply(0.20 * level)),
            );
        }
        painter.line_segment(
            [a, b],
            Stroke::new(lerp(1.6, 2.9, level), lerp_color(p.sub, p.live, level)),
        );
        if level > 0.08
            && (b - a).length() > 0.5
            && self
                .ui
                .is_rect_visible(Rect::from_two_pos(a, b).expand(2.0))
        {
            if powered && self.online {
                self.any_live_wire.set(true);
            }
            // Global phase along the wire keeps dashes aligned across segments
            // and flowing in the current direction. Paused mode skips repaints so it freezes.
            let t = self.ui.input(|i| i.time) as f32;
            let phase = wire_phase(a, b, t, self.zoom);
            let alpha = (150.0 * level).round().clamp(0.0, 150.0) as u8;
            painter.extend(egui::Shape::dashed_line_with_offset(
                &[a, b],
                Stroke::new(1.3 * self.zoom, Color32::from_white_alpha(alpha)),
                &[4.0 * self.zoom],
                &[10.0 * self.zoom],
                phase,
            ));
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
        // egui takes the payload before downcasting, even if its type differs.
        if dropping && let Some(source) = response.dnd_release_payload::<Cursor>() {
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
        let element = c.element(&self.editor.project.program);
        let in_branch = !c.path.is_empty();
        let on_parallel = matches!(element, Some(Element::Parallel(_)));
        let can_paste_element = self.clipboard == Some(ClipKind::Element);
        let can_paste_branch =
            self.clipboard == Some(ClipKind::Branch) && (in_branch || on_parallel);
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
            ui.separator();
            if ui
                .add_enabled(!empty, egui::Button::new("Copiar elemento"))
                .clicked()
            {
                self.event = Some(Gesture::Action(c.clone(), ContextAction::CopyElement));
                ui.close();
            }
            if ui
                .add_enabled(can_paste_element, egui::Button::new("Colar elemento"))
                .clicked()
            {
                self.event = Some(Gesture::Action(c.clone(), ContextAction::PasteElement));
                ui.close();
            }
            if in_branch && ui.button("Copiar ramo").clicked() {
                self.event = Some(Gesture::Action(c.clone(), ContextAction::CopyBranch));
                ui.close();
            }
            if ui
                .add_enabled(can_paste_branch, egui::Button::new("Colar ramo"))
                .clicked()
            {
                self.event = Some(Gesture::Action(c.clone(), ContextAction::PasteBranch));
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

    fn preview(&mut self, start: Pos2, end: Pos2, label: &str, gesture: Gesture) {
        let painter = self
            .ui
            .ctx()
            .layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                self.ui.scope_id().with("drop-preview"),
            ))
            .with_clip_rect(self.ui.clip_rect());
        let p = self.palette;
        painter.line_segment([start, end], Stroke::new(3.0, p.blue));
        for point in [start, end] {
            painter.circle_filled(point, 3.5, p.blue);
        }
        let galley = painter.layout_no_wrap(label.to_owned(), bold(12.0), p.ink);
        let bounds = self.ui.clip_rect();
        let size = galley.size() + vec2(14.0, 6.0);
        let pos = (start + vec2(6.0, -size.y))
            .min(bounds.max - size)
            .max(bounds.min);
        painter.rect(
            Rect::from_min_size(pos, size),
            4,
            p.surface,
            Stroke::new(1.0, p.blue),
            StrokeKind::Inside,
        );
        painter.galley(pos + vec2(7.0, 3.0), galley, p.ink);
        if self.ui.input(|i| i.pointer.primary_released()) {
            egui::DragAndDrop::clear_payload(self.ui.ctx());
            self.event = Some(gesture);
        }
    }

    /// Use the same cell geometry as drawing, including stretched wires before coils.
    fn insertion(&mut self, c: &Cursor, rect: Rect, block: bool) {
        let Some((op, pos)) = self.instruction else {
            return;
        };
        if !rect.contains(pos) || pos.x >= rect.right() || pos.y >= rect.bottom() {
            return;
        }
        let parallel = block
            && c.path.len() < 32
            && matches!(
                c.element(&self.editor.project.program),
                Some(Element::Block { .. })
            )
            && pos.y > rect.bottom() - rect.height() * 0.25;
        let mut at = c.clone();
        let (start, end, label) = if parallel {
            let line = rect.shrink(5.0);
            (line.left_bottom(), line.right_bottom(), "Novo ramo")
        } else {
            let after = block && pos.x >= rect.center().x;
            at.index += usize::from(after);
            let x = if after { rect.right() } else { rect.left() };
            let label = if !block {
                "Inserir"
            } else if after {
                "Depois"
            } else {
                "Antes"
            };
            (
                pos2(x, rect.top() + 6.0),
                pos2(x, rect.bottom() - 6.0),
                label,
            )
        };
        self.preview(
            start,
            end,
            label,
            Gesture::Place(op, Placement { at, parallel }),
        );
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
            self.wire(
                anim_key(&c, 9, 0),
                pos2(x, y),
                rect.right_top() + vec2(0.0, 37.5 * z),
                false,
            );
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
            self.insertion(&c, rect, false);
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
                self.wire(anim_key(&c, 3, 0), pos2(x, y), pos2(next, y), power);
                self.insertion(
                    &c,
                    Rect::from_min_max(pos2(x, rect.top()), pos2(next, rect.top() + 75.0 * z)),
                    false,
                );
                x = next;
            }
            let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(width, 75.0 * z * h));
            match element {
                Element::Block { op, args } => {
                    let hit = cell.shrink2(vec2(4.0, 3.0) * z);
                    let response = self.target(&c, hit, false);
                    let block_addr = self.primary_address(args);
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
                    self.block(&c, cell, op, args, power, on);
                    self.insertion(&c, cell, true);
                    if response.hovered() {
                        if let Some(addr) = block_addr {
                            self.hovered = Some(addr);
                        }
                        let tip = build_tooltip(
                            op,
                            args,
                            self.sim,
                            self.references,
                            self.online,
                            power,
                            on,
                        );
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
                    if let Some((_, pos)) = self.instruction
                        && cell.contains(pos)
                        && (pos.x < l || pos.x >= r)
                    {
                        self.insertion(&c, cell, true);
                    }
                    self.wire(anim_key(&c, 4, 0), pos2(cell.left(), y), pos2(l, y), power);
                    self.wire(anim_key(&c, 5, 0), pos2(r, y), pos2(cell.right(), y), on);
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
                            self.wire(anim_key(&c, 6, j), pos2(l, prev_cy), pos2(l, cy), power);
                            let right_powered = branch_on[j..].iter().any(|&p| p);
                            self.wire(
                                anim_key(&c, 7, j),
                                pos2(r, cy),
                                pos2(r, prev_cy),
                                right_powered,
                            );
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
                    for (idx, (px, powered)) in [(l, power), (r, on)].into_iter().enumerate() {
                        let p = self.palette;
                        let level = self.smooth_level(anim_key(&c, 11, idx), powered);
                        self.ui.painter().circle_filled(
                            pos2(px, y),
                            lerp(3.5, 4.1, level) * z,
                            lerp_color(p.sub, p.live, level),
                        );
                    }
                }
            }
            power = on;
            x += width;
        }
        if x < rect.right() {
            self.wire(
                anim_key(&c, 8, series.len()),
                pos2(x, y),
                pos2(rect.right(), y),
                power,
            );
            c.index = series.len();
            self.insertion(
                &c,
                Rect::from_min_max(
                    pos2(x, rect.top()),
                    pos2(rect.right(), rect.top() + 75.0 * z),
                ),
                false,
            );
        }
    }

    fn block(
        &self,
        cursor: &Cursor,
        cell: Rect,
        op: &str,
        args: &[String],
        before: bool,
        on: bool,
    ) {
        let z = self.zoom;
        let p = self.palette;
        let painter = self.ui.painter();
        let mnemonic = clp_ladder::op_mnemonic(&self.sim.profile, op);
        let center = cell.center();
        let point = |x, y| center + vec2(x, y) * z;
        let before_level = self.smooth_level(anim_key(cursor, 12, 0), before);
        let on_level = self.smooth_level(anim_key(cursor, 0, 0), on);
        let color = lerp_color(p.ink, p.live, on_level);
        let stroke = Stroke::new(lerp(2.2, 2.8, on_level) * z, color);
        let name = args.first().map(String::as_str).unwrap_or("");
        let formal_pin = self.is_formal_pin(name);
        let addr = if formal_pin {
            None
        } else {
            self.project_address(name).ok()
        };
        let invalid_operand =
            !name.is_empty() && !formal_pin && addr.is_none() && literal(name).is_none();
        let force = addr.and_then(|a| self.sim.plc.memory.forced(a)).is_some();
        let title = if invalid_operand && simple(op) {
            p.red
        } else if force {
            p.amber
        } else {
            color
        };
        if simple(op) {
            self.wire(
                anim_key(cursor, 1, 0),
                cell.left_center(),
                point(-12.0, 0.0),
                before,
            );
            self.wire(
                anim_key(cursor, 2, 0),
                point(12.0, 0.0),
                cell.right_center(),
                on,
            );
            let symbol_box = Rect::from_center_size(center, vec2(27.0, 24.0) * z);
            if on_level > 0.02 {
                painter.rect_filled(symbol_box, 3, p.mint.gamma_multiply(on_level));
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
            } else if formal_pin {
                body.text(
                    point(0.0, 23.5),
                    Align2::CENTER_CENTER,
                    "parâmetro",
                    FontId::monospace(11.0 * z),
                    p.sub,
                );
            }
        } else {
            let body = cell.shrink2(vec2(10.0, 6.0) * z);
            self.wire(
                anim_key(cursor, 1, 0),
                cell.left_center(),
                body.left_center(),
                before,
            );
            self.wire(
                anim_key(cursor, 2, 0),
                body.right_center(),
                cell.right_center(),
                on,
            );
            let live = self.block_live(op, args, before, on);
            let border_color = if live.invalid {
                p.red
            } else {
                lerp_color(p.line, p.live, on_level)
            };
            painter.rect_filled(body, 4, lerp_color(p.surface, p.mint, on_level));
            painter.rect_stroke(
                body,
                4,
                Stroke::new(lerp(1.4, 2.0, on_level) * z, border_color),
                StrokeKind::Inside,
            );
            // EN (left) and ENO/Q (right) pin indicators show live power flow across the block.
            painter.circle_filled(
                body.left_center(),
                2.6 * z,
                lerp_color(p.sub, p.live, before_level),
            );
            painter.circle_filled(
                body.right_center(),
                2.6 * z,
                lerp_color(p.sub, p.live, on_level),
            );
            let text = painter.with_clip_rect(body.shrink(2.0).intersect(painter.clip_rect()));
            let title_color = if live.invalid { p.red } else { color };
            if let Some(ratio) = live.progress {
                let smooth_ratio = self.smooth_bar(anim_key(cursor, 10, 0), ratio);
                text.text(
                    point(0.0, -20.5),
                    Align2::CENTER_CENTER,
                    &mnemonic,
                    bold(12.0 * z),
                    title_color,
                );
                text.text(
                    point(0.0, -6.0),
                    Align2::CENTER_CENTER,
                    live.expr,
                    FontId::monospace(10.5 * z),
                    p.ink,
                );
                let value_color = if on {
                    p.live
                } else if live.active {
                    p.blue
                } else {
                    p.sub
                };
                text.text(
                    point(0.0, 8.0),
                    Align2::CENTER_CENTER,
                    live.live,
                    FontId::monospace(10.5 * z),
                    value_color,
                );
                let track = Rect::from_min_max(
                    pos2(body.left() + 8.0 * z, center.y + 17.5 * z),
                    pos2(body.right() - 8.0 * z, center.y + 23.5 * z),
                );
                painter.rect_filled(track, 3.0 * z, p.line.gamma_multiply(0.55));
                if smooth_ratio > 0.0 {
                    let fill_w = (track.width() * smooth_ratio)
                        .max(3.0 * z)
                        .min(track.width());
                    let fill_rect = Rect::from_min_size(track.min, vec2(fill_w, track.height()));
                    painter.rect_filled(fill_rect, 3.0 * z, if on { p.live } else { p.blue });
                }
            } else if self.online && !live.live.is_empty() {
                text.text(
                    point(0.0, -19.5),
                    Align2::CENTER_CENTER,
                    &mnemonic,
                    bold(12.5 * z),
                    title_color,
                );
                text.text(
                    point(0.0, -3.0),
                    Align2::CENTER_CENTER,
                    live.expr,
                    FontId::monospace(10.5 * z),
                    p.sub,
                );
                let pill = Rect::from_min_max(
                    pos2(body.left() + 6.0 * z, center.y + 6.0 * z),
                    pos2(body.right() - 6.0 * z, center.y + 24.0 * z),
                );
                let base_pill = if live.active {
                    lerp_color(p.pale, p.blue, 0.12)
                } else {
                    p.pale
                };
                let pill_fill = lerp_color(base_pill, lerp_color(p.mint, p.live, 0.16), on_level);
                painter.rect_filled(pill, 3.0 * z, pill_fill);
                let live_color = if on {
                    p.live
                } else if live.active {
                    p.ink
                } else {
                    p.sub
                };
                text.text(
                    point(0.0, 15.0),
                    Align2::CENTER_CENTER,
                    live.live,
                    FontId::monospace(10.8 * z),
                    live_color,
                );
            } else {
                text.text(
                    point(0.0, if live.invalid { -19.0 } else { -13.0 }),
                    Align2::CENTER_CENTER,
                    &mnemonic,
                    bold(12.5 * z),
                    title_color,
                );
                text.text(
                    point(0.0, if live.invalid { 0.0 } else { 7.5 }),
                    Align2::CENTER_CENTER,
                    live.expr,
                    FontId::monospace(11.0 * z),
                    if live.invalid { p.red } else { p.ink },
                );
                if live.invalid {
                    text.text(
                        point(0.0, 18.5),
                        Align2::CENTER_CENTER,
                        "inválido",
                        FontId::monospace(10.5 * z),
                        p.red,
                    );
                }
            }
        }
    }

    fn is_formal_pin(&self, token: &str) -> bool {
        let base = token.split(['.', '[']).next().unwrap_or(token).trim();
        !base.is_empty() && self.formal_pins.iter().any(|pin| pin == base)
    }

    fn project_address(&self, token: &str) -> Result<Address, clp_ladder::Error> {
        project_address(&self.editor.project, self.sim, token)
    }

    fn live_address(&self, token: &str) -> Option<Address> {
        if self.is_formal_pin(token) {
            None
        } else {
            live_address(self.sim, token).ok()
        }
    }

    fn primary_address(&self, args: &[String]) -> Option<Address> {
        let resolve = |token: &str| {
            if self.is_formal_pin(token) {
                None
            } else {
                self.project_address(token).ok()
            }
        };
        args.first()
            .and_then(|token| resolve(token))
            .or_else(|| args.iter().rev().find_map(|token| resolve(token)))
    }

    fn operand_value(&self, token: &str) -> Option<Value> {
        if self.is_formal_pin(token) {
            None
        } else {
            operand_value(self.sim, token)
        }
    }

    fn has_invalid_operand(&self, op: &str, args: &[String]) -> bool {
        if flow_control(op) {
            return false;
        }
        args.iter().any(|tok| {
            !tok.is_empty()
                && !self.is_formal_pin(tok)
                && literal(tok).is_none()
                && self.project_address(tok).is_err()
        })
    }

    fn block_live(&self, op: &str, args: &[String], before: bool, on: bool) -> BlockLive {
        let width = block_width(op);
        let max_chars = if width >= 1.85 {
            29
        } else if width >= 1.65 {
            25
        } else {
            22
        };
        let invalid = self.has_invalid_operand(op, args);
        let has_formal = args.iter().any(|tok| self.is_formal_pin(tok));
        let expr = fit_text(&format_block_expr(op, args), max_chars);
        if !self.online || has_formal {
            return BlockLive {
                expr,
                live: String::new(),
                progress: None,
                active: false,
                invalid,
            };
        }

        let val = |idx: usize| -> String {
            args.get(idx)
                .and_then(|tok| self.operand_value(tok))
                .map(compact_value)
                .unwrap_or_else(|| "?".into())
        };

        match op {
            "TON" | "TOF" | "TP" | "RTO" | "TONR" => {
                if let Some(instance) = args.first().and_then(|t| self.live_address(t))
                    && let Ok(Value::Time(et)) = self
                        .sim
                        .plc
                        .memory
                        .read(Address::new(Area::TimerEt, instance.index))
                {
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
                    return BlockLive {
                        expr,
                        live: summary,
                        progress: Some(ratio),
                        active: et > 0,
                        invalid,
                    };
                }
            }
            "CTU" | "CTD" | "CTUD" => {
                if let Some(instance) = args.first().and_then(|t| self.live_address(t))
                    && let Ok(Value::Int(cv)) = self
                        .sim
                        .plc
                        .memory
                        .read(Address::new(Area::CounterCv, instance.index))
                {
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
                    return BlockLive {
                        expr,
                        live: summary,
                        progress: Some(ratio),
                        active: cv > 0,
                        invalid,
                    };
                }
            }
            _ if compare_symbol(op).is_some() => {
                if let Some(sym) = compare_symbol(op)
                    && args.len() >= 2
                {
                    let summary = format!("{} {sym} {} → {}", val(0), val(1), u8::from(on));
                    return BlockLive {
                        expr,
                        live: fit_text(&summary, max_chars),
                        progress: None,
                        active: before,
                        invalid,
                    };
                }
            }
            "MOVE" | "NEG" | "ABS" | "NOT" | "CONV" | "ROUND" | "TRUNC" | "SQRT" => {
                if args.len() >= 2 {
                    let summary = format!("{} → {}", val(0), val(1));
                    return BlockLive {
                        expr,
                        live: fit_text(&summary, max_chars),
                        progress: None,
                        active: before,
                        invalid,
                    };
                }
            }
            _ if binary_symbol(op).is_some() => {
                if let Some(sym) = binary_symbol(op)
                    && args.len() >= 3
                {
                    let summary = format!("{} {sym} {} → {}", val(0), val(1), val(2));
                    return BlockLive {
                        expr,
                        live: fit_text(&summary, max_chars),
                        progress: None,
                        active: before,
                        invalid,
                    };
                }
            }
            "LIMIT" if args.len() >= 4 => {
                let summary = format!("[{}..{}] {} → {}", val(0), val(2), val(1), val(3));
                return BlockLive {
                    expr,
                    live: fit_text(&summary, max_chars),
                    progress: None,
                    active: before,
                    invalid,
                };
            }
            "MIN" | "MAX" if args.len() >= 3 => {
                let last = args.len() - 1;
                let inputs = if last <= 3 {
                    (0..last).map(val).collect::<Vec<_>>().join(", ")
                } else {
                    format!("{last} ent.")
                };
                let summary = format!("{inputs} → {}", val(last));
                return BlockLive {
                    expr,
                    live: fit_text(&summary, max_chars),
                    progress: None,
                    active: before,
                    invalid,
                };
            }
            "SEL" if args.len() >= 4 => {
                let summary = format!("G={} ({}|{}) → {}", val(0), val(1), val(2), val(3));
                return BlockLive {
                    expr,
                    live: fit_text(&summary, max_chars),
                    progress: None,
                    active: before,
                    invalid,
                };
            }
            "NORM_X" | "SCALE_X" if args.len() >= 4 => {
                let norm_val = if op == "NORM_X" {
                    args.get(3).and_then(|t| self.operand_value(t))
                } else {
                    args.get(1).and_then(|t| self.operand_value(t))
                };
                let ratio = norm_val.map_or(0.0, |v| v.as_number().clamp(0.0, 1.0) as f32);
                let summary = format!("{} → {}", val(1), val(3));
                return BlockLive {
                    expr,
                    live: fit_text(&summary, max_chars),
                    progress: Some(ratio),
                    active: before,
                    invalid,
                };
            }
            "PID" if args.len() >= 8 => {
                let low = args
                    .get(8)
                    .and_then(|t| self.operand_value(t))
                    .map_or(0.0, Value::as_number);
                let high = args
                    .get(9)
                    .and_then(|t| self.operand_value(t))
                    .map_or(100.0, Value::as_number);
                let out_num = args
                    .get(7)
                    .and_then(|t| self.operand_value(t))
                    .map_or(0.0, Value::as_number);
                let auto = args
                    .get(5)
                    .and_then(|t| self.operand_value(t))
                    .is_none_or(|v| v.as_number() != 0.0);
                let ratio = if high > low {
                    ((out_num - low) / (high - low)).clamp(0.0, 1.0) as f32
                } else {
                    0.0
                };
                let suffix = if auto { "" } else { " M" };
                let summary = format!("{} / {} → {}{suffix}", val(0), val(1), val(7));
                return BlockLive {
                    expr,
                    live: fit_text(&summary, max_chars),
                    progress: Some(ratio),
                    active: before,
                    invalid,
                };
            }
            "SR" | "RS" if args.len() >= 2 => {
                let summary = format!("S={} R={} → Q={}", u8::from(before), val(1), val(0));
                return BlockLive {
                    expr,
                    live: fit_text(&summary, max_chars),
                    progress: None,
                    active: on,
                    invalid,
                };
            }
            "TEST_BIT" | "SET_BIT" | "RESET_BIT" | "OUT_BIT" if args.len() >= 2 => {
                let w = args.first().and_then(|t| self.operand_value(t));
                let b = args.get(1).and_then(|t| self.operand_value(t));
                let (summary, bit_on) = match (w, b) {
                    (Some(wv), Some(bv)) => match bit_value_of(wv, bv) {
                        Some((idx, bit)) => {
                            (format!("b{idx} = {bit} ({})", compact_value(wv)), bit == 1)
                        }
                        None => (
                            format!("{}[{}] ?", compact_value(wv), compact_value(bv)),
                            false,
                        ),
                    },
                    _ => (format!("{}[{}]", val(0), val(1)), false),
                };
                return BlockLive {
                    expr,
                    live: fit_text(&summary, max_chars),
                    progress: None,
                    active: before || bit_on,
                    invalid,
                };
            }
            "LABEL" | "JMP" | "CALL" | "RET" | "END" | "SUBROUTINE" => {
                let summary = if on { "ativo".into() } else { String::new() };
                return BlockLive {
                    expr,
                    live: summary,
                    progress: None,
                    active: on,
                    invalid: false,
                };
            }
            _ => {}
        }

        // Fallback for any custom/future block: show the first resolved operand value.
        for token in args {
            if let Some(a) = self.live_address(token) {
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
                    return BlockLive {
                        expr,
                        live: fit_text(&format!("{key} = {}", compact_value(v)), max_chars),
                        progress: None,
                        active: before,
                        invalid,
                    };
                }
            }
        }
        BlockLive {
            expr,
            live: String::new(),
            progress: None,
            active: false,
            invalid,
        }
    }

    fn rung(&mut self, number: usize, rect: Rect) {
        let z = self.zoom;
        let rung = &self.editor.project.program.rungs[number];
        let selected = self.editor.selected.rung == number;
        let bp = self.sim.plc.breakpoints.contains(&number);
        let stopped = self.sim.plc.breakpoint() == Some(number);
        let executing = self.active_phase == Some(ScanPhase::ExecuteRung(number));
        let label = (self.network_label)(number);
        let label_w = self
            .ui
            .painter()
            .layout_no_wrap(label.clone(), FontId::monospace(12.0), self.palette.sub)
            .size()
            .x;
        let marker_w = (label_w + 32.0).max(48.0);
        let x = rect.left() + marker_w + 7.0;
        let right = rect.right() - 20.0;
        let body = Rect::from_min_max(pos2(x, rect.top() + 29.0), pos2(right, rect.bottom() - 5.0));
        let painter = self.ui.painter().clone();
        let p = self.palette;
        let network = self
            .sim
            .plc
            .program
            .networks
            .iter()
            .find(|n| n.source == number && n.visited);
        let input_powered = self.online && network.is_some();
        let output_powered =
            self.online && network.is_some_and(|n| n.nodes.last().is_some_and(|node| node.powered));
        if output_powered {
            painter.rect_filled(
                Rect::from_min_max(pos2(x, rect.top() + 27.0), pos2(right, rect.bottom() - 2.0)),
                0,
                p.live.gamma_multiply(0.045),
            );
        }
        if executing {
            painter.rect_filled(rect, 0, p.blue.gamma_multiply(0.11));
            painter.rect_filled(
                Rect::from_min_size(rect.min, vec2(4.5, rect.height())),
                0,
                p.blue,
            );
        }
        // The hovered tag or plant equipment is used by this network.
        let linked = !executing
            && self.linked_hover.is_some_and(|target| {
                self.references
                    .in_rung(number)
                    .any(|(address, _)| same_instance(address, target))
            });
        if linked {
            painter.rect_filled(rect, 0, p.blue.gamma_multiply(0.07));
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
            } else if executing || linked {
                p.blue.gamma_multiply(0.22)
            } else if selected {
                self.accent
                    .map_or(p.rung_selected, |accent| accent.gamma_multiply(0.16))
            } else {
                p.pale
            },
        );
        let marker = Rect::from_min_size(head.min, vec2(marker_w, head.height()));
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
            label,
            FontId::monospace(12.0),
            if selected {
                self.accent.unwrap_or(p.blue)
            } else {
                p.sub
            },
        );
        let title =
            Rect::from_min_max(pos2(x + 6.0, head.top()), pos2(right - 20.0, head.bottom()));
        let response = self
            .ui
            .interact(
                title,
                self.ui.make_persistent_id(("rung", number)),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(egui::CursorIcon::Grab)
            .on_hover_text("Arraste para mover a rede. Clique duplo para editar o comentário.");
        response.dnd_set_drag_payload(Drag::Rung(number));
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
        let cursor = Cursor::root(number, 0);
        let can_paste_rung = self.clipboard == Some(ClipKind::Rung);
        response.context_menu(|ui| {
            if ui.button("Editar comentário").clicked() {
                self.event = Some(Gesture::Comment(number));
                ui.close();
            }
            ui.separator();
            if ui.button("Copiar rede").clicked() {
                self.event = Some(Gesture::Action(cursor.clone(), ContextAction::CopyRung));
                ui.close();
            }
            if ui.button("Recortar rede").clicked() {
                self.event = Some(Gesture::Action(cursor.clone(), ContextAction::CutRung));
                ui.close();
            }
            if ui
                .add_enabled(can_paste_rung, egui::Button::new("Colar rede"))
                .clicked()
            {
                self.event = Some(Gesture::Action(cursor.clone(), ContextAction::PasteRung));
                ui.close();
            }
            if ui.button("Duplicar rede").clicked() {
                self.event = Some(Gesture::Action(
                    cursor.clone(),
                    ContextAction::DuplicateRung,
                ));
                ui.close();
            }
            ui.separator();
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
        let left_segment = [pos2(x, body.top() + 3.0), pos2(x, body.bottom() - 4.0)];
        let right_segment = [
            pos2(right, body.top() + 3.0),
            pos2(right, body.bottom() - 4.0),
        ];
        if input_powered {
            painter.line_segment(
                left_segment,
                Stroke::new(7.0 * z, p.live.gamma_multiply(0.16)),
            );
        }
        if output_powered {
            painter.line_segment(
                right_segment,
                Stroke::new(7.0 * z, p.live.gamma_multiply(0.16)),
            );
        }
        let left_rail = if self.active_phase == Some(ScanPhase::ReadInputs) {
            Stroke::new(4.5 * z, p.amber)
        } else if input_powered {
            Stroke::new(3.0 * z, p.live)
        } else {
            Stroke::new(3.0 * z, p.ink)
        };
        let right_rail = if self.active_phase == Some(ScanPhase::WriteOutputs) {
            Stroke::new(4.5 * z, p.live)
        } else if output_powered {
            Stroke::new(3.0 * z, p.live)
        } else {
            Stroke::new(3.0 * z, p.ink)
        };
        painter.line_segment(left_segment, left_rail);
        painter.line_segment(right_segment, right_rail);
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
    pub clipboard: Option<ClipKind>,
    pub linked_hover: Option<Address>,
    pub scroll_to_rung: Option<usize>,
    pub active_phase: Option<ScanPhase>,
    pub network_label: &'a dyn Fn(usize) -> String,
    pub accent: Option<Color32>,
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
        clipboard,
        linked_hover,
        scroll_to_rung,
        active_phase,
        network_label,
        accent,
    } = view;
    let mut output = GridOutput {
        gesture: None,
        hovered: None,
    };
    let formal_pins = fb_formal_pins(&editor.project.program);
    // Measure nested branches once. Keep every height for scroll targets outside the clip.
    let mut width = ui.available_width();
    let heights: Vec<_> = editor
        .project
        .program
        .rungs
        .iter()
        .map(|rung| {
            let (columns, rows) = series_size(&rung.elements);
            width = width.max(columns * 116.0 * zoom + 76.0);
            rows * 75.0 * zoom + 34.0
        })
        .collect();
    egui::ScrollArea::both()
        .id_salt("ladder")
        .auto_shrink([false; 2])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let p = palette(ui);
            if !online {
                pulses.clear_conduction();
            } else {
                pulses.begin_frame();
            }
            let drag = egui::DragAndDrop::payload::<Drag>(ui.ctx());
            let clip = ui.clip_rect();
            if drag.is_some()
                && ui.rect_contains_pointer(clip)
                && let Some(pos) = ui.input(|i| {
                    i.pointer
                        .interact_pos()
                        .filter(|_| i.pointer.primary_down())
                })
            {
                let inner = clip.shrink(20.0_f32.min(clip.width().min(clip.height()) * 0.25));
                let delta = inner.clamp(pos) - pos;
                if delta != egui::Vec2::ZERO {
                    ui.scroll_with_delta(delta);
                    ui.ctx().request_repaint();
                }
            }
            let instruction = drag.as_deref().and_then(|drag| {
                if let Drag::Instruction(op) = *drag
                    && ui.rect_contains_pointer(ui.clip_rect())
                {
                    ui.input(|i| i.pointer.interact_pos()).map(|pos| (op, pos))
                } else {
                    None
                }
            });
            let mut grid = Grid {
                instruction,
                ui,
                editor,
                sim,
                formal_pins: &[],
                references,
                event: None,
                hovered: None,
                linked_hover,
                zoom,
                online,
                active_phase,
                any_live_wire: Cell::new(false),
                any_pulse: Cell::new(false),
                any_smooth: Cell::new(false),
                pulses: RefCell::new(pulses),
                palette: p,
                highlighted,
                clipboard,
                network_label,
                accent,
            };
            for (i, h) in heights.into_iter().enumerate() {
                let (_, rect) = grid.ui.allocate_space(vec2(width, h));
                if scroll_to_rung == Some(i) {
                    grid.ui.scroll_to_rect(rect, Some(egui::Align::Center));
                }
                if grid.ui.is_rect_visible(rect) {
                    grid.formal_pins = formal_pins[i];
                    grid.rung(i, rect);
                    if let Some(Drag::Rung(from)) = drag.as_deref().copied()
                        && grid.ui.rect_contains_pointer(rect)
                        && let Some(pos) = grid.ui.input(|i| i.pointer.interact_pos())
                    {
                        let after = pos.y >= rect.center().y;
                        let gap = i + usize::from(after);
                        let to = gap - usize::from(from < gap);
                        if from != to {
                            let y = if after {
                                rect.bottom() - 3.0
                            } else {
                                rect.top() + 3.0
                            };
                            let visible = rect.intersect(grid.ui.clip_rect());
                            grid.preview(
                                pos2(visible.left() + 5.0, y),
                                pos2(visible.right() - 5.0, y),
                                &format!("Rede {} → {}", from + 1, to + 1),
                                Gesture::MoveRung(from, to),
                            );
                        }
                    }
                }
            }
            if online {
                grid.pulses.borrow_mut().prune_stale();
            }
            if online
                && (grid.any_pulse.get()
                    || grid.any_smooth.get()
                    || (grid.any_live_wire.get()
                        && !sim.plc.paused()
                        && sim.plc.breakpoint().is_none()))
            {
                grid.ui.ctx().request_repaint_after(Duration::from_millis(
                    if cfg!(target_arch = "wasm32") { 33 } else { 16 },
                ));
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

fn live_address(sim: &Simulation, token: &str) -> Result<Address, clp_ladder::Error> {
    clp_ladder::resolve_typed_with_index(&sim.profile, &sim.tags, &sim.udts, token, &|a| {
        sim.plc.memory.read(a)
    })
}

fn project_address(
    project: &Project,
    sim: &Simulation,
    token: &str,
) -> Result<Address, clp_ladder::Error> {
    clp_ladder::resolve_typed_with_index(
        &project.profile,
        &project.tags,
        &project.udts,
        token,
        &|a| sim.plc.memory.read(a),
    )
}

fn fb_formal_pins<'a>(diagram: &'a clp_ladder::Diagram) -> Vec<&'a [String]> {
    let empty: &'a [String] = &[];
    let mut contexts = vec![empty; diagram.rungs.len()];
    let mut active: Option<&'a [String]> = None;
    for (index, rung) in diagram.rungs.iter().enumerate() {
        if let [Element::Block { op, args }] = rung.elements.as_slice() {
            match op.as_str() {
                "FB" if active.is_none() && args.len() >= 2 => {
                    active = Some(&args[1..]);
                    continue;
                }
                "END" if active.is_some() => {
                    active = None;
                    continue;
                }
                _ => {}
            }
        }
        if let Some(pins) = active {
            contexts[index] = pins;
        }
    }
    contexts
}

fn primary_address(args: &[String], sim: &Simulation) -> Option<Address> {
    args.first()
        .and_then(|first| live_address(sim, first).ok())
        .or_else(|| {
            args.iter()
                .rev()
                .find_map(|token| live_address(sim, token).ok())
        })
}

pub fn find_in_rung(
    diagram: &clp_ladder::Diagram,
    rung: usize,
    sim: &Simulation,
    target: Address,
) -> Option<Cursor> {
    let series = &diagram.rungs.get(rung)?.elements;
    find_in_series(series, Cursor::root(rung, 0), sim, target)
}

fn find_in_series(
    series: &[Element],
    mut cursor: Cursor,
    sim: &Simulation,
    target: Address,
) -> Option<Cursor> {
    let mut fallback = None;
    for (i, element) in series.iter().enumerate() {
        cursor.index = i;
        match element {
            Element::Block { op, args } => {
                let uses_target = args.iter().any(|tok| {
                    live_address(sim, tok)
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
                    if let Some(found) = find_in_series(path, cursor.child(branch), sim, target) {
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

fn format_block_expr(op: &str, args: &[String]) -> String {
    let arg = |idx: usize| args.get(idx).map(String::as_str).unwrap_or("");
    if let Some(sym) = compare_symbol(op)
        && args.len() >= 2
    {
        return format!("{} {sym} {}", arg(0), arg(1));
    }
    if let Some(sym) = binary_symbol(op)
        && args.len() >= 3
    {
        return format!("{} {sym} {} → {}", arg(0), arg(1), arg(2));
    }
    match op {
        "MOVE" | "NEG" | "ABS" | "NOT" | "CONV" | "ROUND" | "TRUNC" | "SQRT" if args.len() >= 2 => {
            format!("{} → {}", arg(0), arg(1))
        }
        "LIMIT" if args.len() >= 4 => {
            format!("[{}..{}] {} → {}", arg(0), arg(2), arg(1), arg(3))
        }
        "MIN" | "MAX" if args.len() >= 3 => {
            let last = args.len() - 1;
            let ins = args[..last].join(",");
            format!("{ins} → {}", arg(last))
        }
        "SEL" if args.len() >= 4 => {
            format!("{}? {}:{} → {}", arg(0), arg(1), arg(2), arg(3))
        }
        "NORM_X" | "SCALE_X" if args.len() >= 4 => {
            format!("{} [{}..{}] → {}", arg(1), arg(0), arg(2), arg(3))
        }
        "PID" if args.len() >= 8 => {
            format!("SP:{} PV:{} → {}", arg(0), arg(1), arg(7))
        }
        "SR" | "RS" if args.len() >= 2 => {
            format!("{}, R:{}", arg(0), arg(1))
        }
        "TEST_BIT" | "SET_BIT" | "RESET_BIT" | "OUT_BIT" if args.len() >= 2 => {
            format!("{}[{}]", arg(0), arg(1))
        }
        _ => args.join(", "),
    }
}

fn operand_value(sim: &Simulation, token: &str) -> Option<Value> {
    if let Ok(addr) = live_address(sim, token) {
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
    before: bool,
    on: bool,
) -> BlockTooltip {
    let (name, summary) = instruction_summary(op);
    let mnemonic = clp_ladder::op_mnemonic(&sim.profile, op);
    let title = format!("{mnemonic} — {name}");
    let mut address = None;
    let mut live_lines = Vec::new();
    let mut forced = None;
    let mut writers = None;
    let mut readers = None;

    let first_arg = args.first().map(String::as_str).unwrap_or("");
    let primary = primary_address(args, sim);

    let push_arg = |lines: &mut Vec<(String, String)>, label: &str, idx: usize| {
        if let Some(tok) = args.get(idx)
            && let Some(v) = operand_value(sim, tok)
        {
            lines.push((format!("{label} ({tok})"), display(v)));
        }
    };

    if let Some(addr) = primary {
        let canonical = sim.label(addr);
        let tag_label = if !first_arg.is_empty()
            && !first_arg.eq_ignore_ascii_case(&canonical)
            && live_address(sim, first_arg).ok() == Some(addr)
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

    match op {
        "TON" | "TOF" | "TP" | "RTO" | "TONR" => {
            if let Some(addr) = primary {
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
        }
        "CTU" | "CTD" | "CTUD" => {
            if let Some(addr) = primary {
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
        }
        _ if compare_symbol(op).is_some() => {
            push_arg(&mut live_lines, "Entrada A", 0);
            push_arg(&mut live_lines, "Entrada B", 1);
            if online {
                live_lines.push((
                    "Resultado".into(),
                    if !before {
                        "0 (EN desligado)".into()
                    } else if on {
                        "1 (verdadeiro)".into()
                    } else {
                        "0 (falso)".into()
                    },
                ));
            }
        }
        "MOVE" | "NEG" | "ABS" | "NOT" | "CONV" | "ROUND" | "TRUNC" | "SQRT" => {
            push_arg(&mut live_lines, "Entrada", 0);
            push_arg(&mut live_lines, "Saída", 1);
            if online {
                live_lines.push((
                    "EN / ENO".into(),
                    format!("{} / {}", u8::from(before), u8::from(on)),
                ));
            }
        }
        _ if binary_symbol(op).is_some() => {
            push_arg(&mut live_lines, "Entrada A", 0);
            push_arg(&mut live_lines, "Entrada B", 1);
            push_arg(&mut live_lines, "Saída", 2);
            if online {
                live_lines.push((
                    "EN / ENO".into(),
                    format!("{} / {}", u8::from(before), u8::from(on)),
                ));
            }
        }
        "LIMIT" => {
            push_arg(&mut live_lines, "Mínimo", 0);
            push_arg(&mut live_lines, "Entrada", 1);
            push_arg(&mut live_lines, "Máximo", 2);
            push_arg(&mut live_lines, "Saída", 3);
        }
        "MIN" | "MAX" => {
            if args.len() >= 3 {
                let last = args.len() - 1;
                for i in 0..last {
                    push_arg(&mut live_lines, &format!("Entrada {}", i + 1), i);
                }
                push_arg(&mut live_lines, "Saída", last);
            }
        }
        "SEL" => {
            push_arg(&mut live_lines, "Seletor G", 0);
            push_arg(&mut live_lines, "IN0", 1);
            push_arg(&mut live_lines, "IN1", 2);
            push_arg(&mut live_lines, "Saída", 3);
        }
        "NORM_X" | "SCALE_X" => {
            push_arg(&mut live_lines, "Mínimo", 0);
            push_arg(&mut live_lines, "Valor", 1);
            push_arg(&mut live_lines, "Máximo", 2);
            push_arg(&mut live_lines, "Saída", 3);
        }
        "PID" => {
            push_arg(&mut live_lines, "Setpoint (SP)", 0);
            push_arg(&mut live_lines, "Processo (PV)", 1);
            if let Some(auto) = args.get(5).and_then(|t| operand_value(sim, t)) {
                live_lines.push((
                    "Modo".into(),
                    if auto.as_number() != 0.0 {
                        "Automático".into()
                    } else {
                        "Manual".into()
                    },
                ));
            }
            push_arg(&mut live_lines, "Saída", 7);
        }
        "SR" | "RS" => {
            if online {
                live_lines.push(("Entrada S".into(), u8::from(before).to_string()));
            }
            push_arg(&mut live_lines, "Reset R", 1);
            push_arg(&mut live_lines, "Saída Q", 0);
        }
        "TEST_BIT" | "SET_BIT" | "RESET_BIT" | "OUT_BIT" => {
            push_arg(&mut live_lines, "Palavra", 0);
            push_arg(&mut live_lines, "Bit", 1);
            if let (Some(w), Some(b)) = (
                args.first().and_then(|t| operand_value(sim, t)),
                args.get(1).and_then(|t| operand_value(sim, t)),
            ) && let Some((idx, bit)) = bit_value_of(w, b)
            {
                live_lines.push((format!("Estado bit {idx}"), bit.to_string()));
            }
        }
        _ => {
            if let Some(addr) = primary
                && let Ok(val) = sim.plc.memory.read(addr)
            {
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
        "CONV" => (
            "Conversão de tipo",
            "Converte o valor numérico para o tipo do destino.",
        ),
        "ROUND" => (
            "Arredondar",
            "Arredonda o valor REAL para o inteiro mais próximo.",
        ),
        "TRUNC" => (
            "Truncar",
            "Descarta a parte decimal do valor REAL em direção a zero.",
        ),
        "LIMIT" => (
            "Limitar faixa",
            "Mantém a entrada entre o mínimo e o máximo no destino.",
        ),
        "MIN" => ("Mínimo", "Grava o menor valor entre as entradas."),
        "MAX" => ("Máximo", "Grava o maior valor entre as entradas."),
        "SEL" => (
            "Seletor (MUX 2:1)",
            "Copia IN0 quando G = 0 ou IN1 quando G = 1.",
        ),
        "SQRT" => ("Raiz quadrada", "Calcula √X e grava como REAL no destino."),
        "EXPT" => (
            "Potência",
            "Calcula base elevada ao expoente e grava como REAL.",
        ),
        "TEST_BIT" => (
            "Testar bit na palavra",
            "Conduz quando o bit selecionado na palavra está em 1.",
        ),
        "SET_BIT" => (
            "Ligar bit na palavra",
            "Coloca o bit selecionado da palavra em 1 quando energizada.",
        ),
        "RESET_BIT" => (
            "Desligar bit na palavra",
            "Zera o bit selecionado da palavra quando energizada.",
        ),
        "OUT_BIT" => (
            "Escrever bit na palavra",
            "Grava a continuidade da rede no bit selecionado da palavra.",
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
                let mnemonic = clp_ladder::op_mnemonic(profile, op);
                let mut matched = op.to_ascii_uppercase().contains(needle)
                    || mnemonic.to_ascii_uppercase().contains(needle);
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
                        // Reserve space and stable IDs, but register only visible rows for input.
                        let size = vec2(inner_w, row_h);
                        let (id, slot) = ui.allocate_space(size);
                        let rect = ui.layout().align_size_within_rect(size, slot);
                        if ui.is_rect_visible(rect) {
                            // Keep pointer navigation without a Tab stop for every rung.
                            let response = ui.interact(slot, id, Sense::CLICK | Sense::DRAG);
                            if response.clicked() || response.dragged() {
                                jump = Some(i);
                            }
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
                            response
                                .on_hover_text(format!("Ir para a rede {:02}", i + 1))
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                        }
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

    /// Run explicitly in release mode. Force frames even when paused to compare
    /// drawing cost, independently of the event loop, scan work and GPU.
    #[test]
    #[ignore = "manual redraw benchmark"]
    fn redraw_200_rungs() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = LESSONS
            .iter()
            .find(|l| l.id == "motor")
            .ok_or("motor")?
            .project()?;
        project.program = (0..200)
            .map(|i| {
                format!(
                    "NC(START) NC(STOP) NC(THERMAL) NC(START) NC(STOP) COIL(M{}.{})",
                    i / 8,
                    i % 8
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
            .parse()?;
        let mut sim = Simulation::new(&project)?;
        let refs =
            clp_ladder::compile(&project.program, &project.profile, &project.tags)?.references;
        let editor = Editor::new(project);
        sim.mode(Mode::Run)?;
        sim.tick(false)?;
        assert_eq!(
            sim.plc
                .program
                .networks
                .iter()
                .filter(|n| n.nodes.last().is_some_and(|node| node.powered))
                .count(),
            200
        );
        let ctx = Context::default();
        let mut pulses = PulseTracker::default();
        for paused in [false, true] {
            if paused {
                sim.plc.pause();
            }
            let mut times = Vec::new();
            for frame in 0..1100 {
                let start = std::time::Instant::now();
                let raw = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 500.0))),
                    time: Some((frame + if paused { 1100 } else { 0 }) as f64 / 30.0),
                    ..Default::default()
                };
                let out = ctx.run_ui(raw, |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            ui.allocate_ui_with_layout(
                                vec2(860.0, 470.0),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    show(
                                        ui,
                                        &editor,
                                        &sim,
                                        &refs,
                                        View {
                                            online: true,
                                            zoom: 1.0,
                                            highlighted: &[],
                                            clipboard: None,
                                            linked_hover: None,
                                            scroll_to_rung: None,
                                            active_phase: sim.plc.phase(),
                                            network_label: &|i| format!("{:02}", i + 1),
                                            accent: None,
                                        },
                                        &mut pulses,
                                    );
                                },
                            );
                            ui.vertical(|ui| {
                                minimap(ui, &editor, &sim, true, &[]);
                            });
                        });
                    });
                });
                if frame == 100 {
                    assert!(!current_dashes(&out.shapes).is_empty());
                    assert_eq!(
                        out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
                            < Duration::from_millis(100),
                        !paused
                    );
                }
                drop(std::hint::black_box(
                    ctx.tessellate(out.shapes, out.pixels_per_point),
                ));
                if frame >= 100 {
                    times.push(start.elapsed().as_micros());
                }
            }
            times.sort_unstable();
            println!(
                "paused={paused} median={} us p95={} us",
                times[500], times[949]
            );
        }
        Ok(())
    }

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
                            clipboard: None,
                            linked_hover: None,
                            scroll_to_rung: None,
                            active_phase: sim.plc.phase(),
                            network_label: &|i| format!("{:02}", i + 1),
                            accent: None,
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
    fn power_flow_colors_energized_rails_and_clears_when_offline()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = LESSONS
            .iter()
            .find(|l| l.id == "motor")
            .ok_or("missing motor lesson")?
            .project()?;
        project.program = "NO(START) COIL(KM)".parse()?;
        let editor = Editor::new(project.clone());
        let mut sim = Simulation::new(&project)?;
        let refs =
            clp_ladder::compile(&project.program, &project.profile, &project.tags)?.references;
        sim.mode(Mode::Run)?;
        let live_colors = [crate::style::LIGHT.live, crate::style::DARK.live];
        let vertical_live = |shapes: &[egui::epaint::ClippedShape]| -> usize {
            shapes
                .iter()
                .filter(|item| match &item.shape {
                    Shape::LineSegment { points, stroke } => {
                        live_colors.contains(&stroke.color)
                            && (points[0].x - points[1].x).abs() < 0.1
                            && (points[0].y - points[1].y).abs() > 40.0
                    }
                    _ => false,
                })
                .count()
        };

        // Open contact: only the left supply rail is energized; the path stops at the contact.
        sim.plant.set_control("start", Value::Bool(false))?;
        sim.tick(false)?;
        let ctx = Context::default();
        let mut pulses = PulseTracker::default();
        let (open_shapes, _) = run_grid(&ctx, &editor, &sim, &refs, true, 0.2, &mut pulses);
        assert_eq!(
            vertical_live(&open_shapes),
            1,
            "left rail must be green while the rung is open"
        );

        // Closed contact: both rails light up and the coil closes the path in RUN.
        sim.plant.set_control("start", Value::Bool(true))?;
        sim.tick(false)?;
        assert_eq!(sim.plant.signal("main")?, Value::Bool(true));
        let (closed_shapes, _) = run_grid(&ctx, &editor, &sim, &refs, true, 0.3, &mut pulses);
        assert_eq!(
            vertical_live(&closed_shapes),
            2,
            "both rails must be green with the rung energized"
        );

        // Offline (STOP/PROGRAM) keeps the plain dark rails.
        let (off_shapes, _) = run_grid(&ctx, &editor, &sim, &refs, false, 0.4, &mut pulses);
        assert_eq!(vertical_live(&off_shapes), 0);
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
        let ton_tip = build_tooltip(
            "TON",
            &["T0".into(), "T#2s".into()],
            &sim,
            &refs,
            true,
            true,
            false,
        );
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
        let main_tip = build_tooltip("NO", &["MAIN".into()], &sim, &refs, true, true, true);
        assert_eq!(main_tip.writers.as_deref(), Some("Escrito na rede 01"));
        assert!(
            main_tip
                .live_lines
                .iter()
                .any(|(k, v)| k == "Valor" && v == "1")
        );

        // Input contact without Ladder writer explains it comes from field I/O.
        let start_tip = build_tooltip("NO", &["START".into()], &sim, &refs, true, true, true);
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

    #[test]
    fn live_values_render_in_comparators_move_math_l1_and_analog_blocks()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = LESSONS
            .iter()
            .find(|l| l.id == "motor")
            .ok_or("missing motor lesson")?
            .project()?;
        project.program = [
            "NO($ON) MOVE(12, MW0)",
            "NO($ON) ADD(MW0, 8, MW1)",
            "GT(MW1, 15) COIL(M0.0)",
            "LT(MW1, 10) COIL(M0.1)",
            "NO($ON) LIMIT(0, MW1, 18, MW2)",
            "NO($ON) SEL(M0.0, 100, 200, MW3)",
            "NO($ON) SET_BIT(MW4, 3)",
            "NO($ON) NORM_X(0, MW1, 40, MR0)",
        ]
        .join("\n")
        .parse()?;
        let editor = Editor::new(project.clone());
        let mut sim = Simulation::new(&project)?;
        let refs =
            clp_ladder::compile(&project.program, &project.profile, &project.tags)?.references;
        sim.mode(Mode::Run)?;
        sim.tick(false)?;

        let ctx = Context::default();
        crate::style::configure(&ctx);
        let mut pulses = PulseTracker::default();
        // Tall viewport ensures all 8 rungs are visible and rendered in one pass.
        let mut shapes_on = Vec::new();
        for _ in 0..3 {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(960.0, 1100.0))),
                time: Some(0.2),
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    show(
                        ui,
                        &editor,
                        &sim,
                        &refs,
                        View {
                            online: true,
                            zoom: 1.0,
                            highlighted: &[],
                            clipboard: None,
                            linked_hover: None,
                            scroll_to_rung: None,
                            active_phase: sim.plc.phase(),
                            network_label: &|i| format!("{:02}", i + 1),
                            accent: None,
                        },
                        &mut pulses,
                    );
                });
            });
            out.textures_delta.clear();
            shapes_on = out.shapes;
        }
        let texts: Vec<String> = shapes_on
            .iter()
            .filter_map(|item| match &item.shape {
                Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect();

        assert!(
            texts.iter().any(|t| t == "12 → 12"),
            "expected MOVE live values, got {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == "12 + 8 → 20"),
            "expected ADD live values, got {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == "20 > 15 → 1"),
            "expected conducting GT live values, got {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == "20 < 10 → 0"),
            "expected non-conducting LT live values, got {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == "[0..18] 20 → 18"),
            "expected LIMIT live values, got {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == "G=1 (100|200) → 200"),
            "expected SEL live values, got {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == "b3 = 1 (8)"),
            "expected SET_BIT live values, got {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == "20 → 0.5"),
            "expected NORM_X live values, got {texts:?}"
        );

        // Tooltips also report all inputs and output for functional blocks.
        let add_tip = build_tooltip(
            "ADD",
            &["MW0".into(), "8".into(), "MW1".into()],
            &sim,
            &refs,
            true,
            true,
            true,
        );
        assert!(
            add_tip
                .live_lines
                .iter()
                .any(|(k, v)| k.starts_with("Entrada A") && v == "12")
        );
        assert!(
            add_tip
                .live_lines
                .iter()
                .any(|(k, v)| k.starts_with("Entrada B") && v == "8")
        );
        assert!(
            add_tip
                .live_lines
                .iter()
                .any(|(k, v)| k.starts_with("Saída") && v == "20")
        );

        let gt_tip = build_tooltip(
            "GT",
            &["MW1".into(), "15".into()],
            &sim,
            &refs,
            true,
            true,
            true,
        );
        assert!(
            gt_tip
                .live_lines
                .iter()
                .any(|(k, v)| k == "Resultado" && v.contains("verdadeiro"))
        );

        // Offline mode omits live evaluation lines.
        let (shapes_off, _) = run_grid(&ctx, &editor, &sim, &refs, false, 0.2, &mut pulses);
        let texts_off: Vec<String> = shapes_off
            .iter()
            .filter_map(|item| match &item.shape {
                Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        assert!(
            !texts_off.iter().any(|t| t == "12 + 8 → 20"),
            "offline mode must not display live math values"
        );
        Ok(())
    }

    #[test]
    fn pid_and_scale_blocks_render_live_values_and_progress_bars()
    -> Result<(), Box<dyn std::error::Error>> {
        let project = LESSONS
            .iter()
            .find(|l| l.id == "oven")
            .ok_or("missing oven lesson")?
            .project()?;
        let editor = Editor::new(project.clone());
        let mut sim = Simulation::new(&project)?;
        let refs =
            clp_ladder::compile(&project.program, &project.profile, &project.tags)?.references;
        sim.mode(Mode::Run)?;
        for _ in 0..30 {
            sim.tick(false)?;
        }

        let ctx = Context::default();
        crate::style::configure(&ctx);
        let mut pulses = PulseTracker::default();
        let (shapes, _) = run_grid(&ctx, &editor, &sim, &refs, true, 0.2, &mut pulses);
        let texts: Vec<String> = shapes
            .iter()
            .filter_map(|item| match &item.shape {
                Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        assert!(
            texts.iter().any(|t| t.contains(" / ") && t.contains(" → ")),
            "expected PID live SP/PV -> OUT line, got {texts:?}"
        );
        let bars = shapes
            .iter()
            .filter(|item| {
                matches!(
                    &item.shape,
                    Shape::Rect(r) if (r.fill == BLUE || r.fill == LIVE) && (r.rect.height() - 6.0).abs() < 0.5
                )
            })
            .count();
        assert!(
            bars >= 2,
            "expected progress bars on PID / NORM_X / SCALE_X, got {bars}"
        );
        Ok(())
    }

    #[test]
    fn conduction_animations_ease_smoothly_and_settle() {
        let mut tracker = PulseTracker::default();
        let key = anim_key(&Cursor::root(0, 0), 1, 0);

        // Initial observation snaps directly to the current state without animation.
        tracker.begin_frame();
        let (v0, anim0) = tracker.conduction_level(key, false, 1.0);
        assert_eq!(v0, 0.0);
        assert!(!anim0);

        // Turning on starts a 120 ms ease-out rise.
        tracker.begin_frame();
        let (v1, anim1) = tracker.conduction_level(key, true, 1.0);
        assert_eq!(v1, 0.0);
        assert!(anim1);

        tracker.begin_frame();
        let (mid_up, anim_up) = tracker.conduction_level(key, true, 1.06);
        assert!(
            mid_up > 0.5 && mid_up < 1.0,
            "expected ease-out > 0.5 at halfway, got {mid_up}"
        );
        assert!(anim_up);

        tracker.begin_frame();
        let (done_up, anim_done) = tracker.conduction_level(key, true, 1.15);
        assert_eq!(done_up, 1.0);
        assert!(!anim_done);

        // Turning off starts a 180 ms ease-out decay and settles cleanly.
        tracker.begin_frame();
        let (_, anim_fall0) = tracker.conduction_level(key, false, 2.0);
        assert!(anim_fall0);
        tracker.begin_frame();
        let (mid_down, anim_down) = tracker.conduction_level(key, false, 2.09);
        assert!(
            mid_down > 0.0 && mid_down < 0.5,
            "expected smooth fall < 0.5 at halfway, got {mid_down}"
        );
        assert!(anim_down);

        // Interrupting mid-fall reverses smoothly from the current intermediate level.
        tracker.begin_frame();
        let (rev_start, anim_rev) = tracker.conduction_level(key, true, 2.09);
        assert!((rev_start - mid_down).abs() < 1e-4);
        assert!(anim_rev);

        tracker.begin_frame();
        let (rev_done, anim_rev_done) = tracker.conduction_level(key, true, 2.25);
        assert_eq!(rev_done, 1.0);
        assert!(!anim_rev_done);

        // Progress bar smoothing also settles cleanly.
        let bar_key = anim_key(&Cursor::root(0, 0), 10, 0);
        tracker.begin_frame();
        let (b0, ba0) = tracker.bar_ratio(bar_key, 0.2, 3.0);
        assert!((b0 - 0.2).abs() < 1e-4 && !ba0);
        tracker.begin_frame();
        let (_, ba1) = tracker.bar_ratio(bar_key, 0.8, 3.0);
        assert!(ba1);
        tracker.begin_frame();
        let (b_mid, ba_mid) = tracker.bar_ratio(bar_key, 0.8, 3.045);
        assert!(b_mid > 0.5 && b_mid < 0.8 && ba_mid);
        tracker.begin_frame();
        let (b_done, ba_done) = tracker.bar_ratio(bar_key, 0.8, 3.12);
        assert!((b_done - 0.8).abs() < 1e-4 && !ba_done);
    }

    #[test]
    fn grid_renders_intermediate_wire_transition_and_settles_after_fall()
    -> Result<(), Box<dyn std::error::Error>> {
        let project = LESSONS
            .iter()
            .find(|l| l.id == "motor")
            .ok_or("missing motor lesson")?
            .project()?;
        let editor = Editor::new(project.clone());
        let mut sim = Simulation::new(&project)?;
        let refs = CrossReference::default();
        sim.mode(Mode::Run)?;
        sim.plant.set_control("start", Value::Bool(true))?;
        sim.tick(false)?;
        sim.plc.pause();

        let ctx = Context::default();
        crate::style::configure(&ctx);
        let mut pulses = PulseTracker::default();

        // Stabilize energized state at t = 1.0 (beyond 300ms pulse window once we settle).
        let _ = run_grid(&ctx, &editor, &sim, &refs, true, 1.0, &mut pulses);

        // Turn off START + STOP to drop conduction on the coil, then advance 1 scan while paused.
        sim.plant.set_control("start", Value::Bool(false))?;
        sim.plant.set_control("stop", Value::Bool(true))?;
        sim.tick(true)?;

        // Start fall at t = 2.0, sample halfway at t = 2.09 (inside 180 ms fall).
        let _ = run_grid(&ctx, &editor, &sim, &refs, true, 2.0, &mut pulses);
        let (mid_shapes, mid_delay) = run_grid(&ctx, &editor, &sim, &refs, true, 2.09, &mut pulses);
        let has_blended_wire = mid_shapes.iter().any(|item| match item.shape {
            Shape::LineSegment { stroke, .. } => {
                stroke.width > 1.7
                    && stroke.width < 2.8
                    && stroke.color != LIVE
                    && stroke.color != SUB
            }
            _ => false,
        });
        assert!(
            has_blended_wire,
            "expected smoothly interpolated wire width/color during fall transition"
        );
        assert!(
            mid_delay <= Duration::from_millis(20),
            "active conduction fade must request repaint"
        );

        // Once both the 180 ms conduction fall and 300 ms pulse complete, repaints stop.
        let (_, settled_delay) = run_grid(&ctx, &editor, &sim, &refs, true, 2.45, &mut pulses);
        assert!(
            settled_delay > Duration::from_millis(100),
            "paused grid should stop repainting once conduction fade settles"
        );
        Ok(())
    }
    #[test]
    fn profile_mnemonics_appear_in_tooltips_and_search() -> Result<(), Box<dyn std::error::Error>> {
        let p = clp_profiles::Profile::builtin("slc")?;
        let mut project = clp_scenario::Project::free("SLC", "slc")?;
        project.tags.insert("Start".into(), "I:0/0".into());
        project.tags.insert("Lamp".into(), "O:0/0".into());
        project.program = clp_ladder::Diagram::parse_for_profile(
            "XIC(Start) OTE(Lamp)\nMOV(5, N7:0)\nEQU(N7:0, 5) OTE(Lamp)",
            &p,
        )?;
        let refs = clp_ladder::compile(&project.program, &p, &project.tags)?.references;
        let sim = Simulation::new(&project)?;
        let coil = build_tooltip("COIL", &["Lamp".into()], &sim, &refs, false, false, false);
        assert_eq!(coil.title, "OTE — Bobina");
        let mov = build_tooltip(
            "MOVE",
            &["5".into(), "N7:0".into()],
            &sim,
            &refs,
            false,
            false,
            false,
        );
        assert!(mov.title.starts_with("MOV"), "{}", mov.title);
        assert!(!search(&project.program, &p, &project.tags, "XIC").is_empty());
        assert!(!search(&project.program, &p, &project.tags, "OTE").is_empty());
        Ok(())
    }
}
