//! Three-phase power circuit of the "Visão elétrica": breaker Q1, main contactor K1, overload
//! relay F1 and a motor with six terminals (U1 V1 W1 / W2 U2 V2) fed directly or by the K2 star
//! and K3 delta contactors. The drawing is pure geometry (`layout`), so a test can walk the
//! wires and prove that every terminal is joined to the right phase, and `paint` only turns the
//! geometry into strokes. Symbols follow IEC 60617: contacts with a blade, the cross of a circuit
//! breaker, the half circle of a contactor and the bimetal box of an overload relay.
use super::electrical::Ink;
use super::*;
use eframe::egui::{Vec2, pos2};
use std::collections::BTreeSet;

/// Horizontal position of the three phases L1, L2 and L3.
const X: [f32; 3] = [150.0, 196.0, 242.0];
/// Height of the symbol of one pole.
const POLE: f32 = 36.0;
/// Where the supply enters the drawing.
const SOURCE_Y: f32 = 26.0;

/// An equipment of the power circuit, drawn as one pole per phase.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Q1,
    K1,
    F1,
    K2,
    K3,
}

impl Part {
    pub fn name(self) -> &'static str {
        match self {
            Self::Q1 => "Q1",
            Self::K1 => "K1",
            Self::F1 => "F1",
            Self::K2 => "K2",
            Self::K3 => "K3",
        }
    }

    pub fn caption(self) -> &'static str {
        match self {
            Self::Q1 => "Disjuntor-motor",
            Self::K1 => "Contator principal",
            Self::F1 => "Relé térmico",
            Self::K2 => "Contator estrela",
            Self::K3 => "Contator triângulo",
        }
    }
}

/// One pole of a [`Part`]: the equipment connects `top` to `bottom` while it conducts.
#[derive(Clone, Copy, Debug)]
pub struct Pole {
    pub part: Part,
    pub x: f32,
    pub top: f32,
    pub bottom: f32,
}

impl Pole {
    fn ends(&self) -> [Pos2; 2] {
        [pos2(self.x, self.top), pos2(self.x, self.bottom)]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Anchor {
    Left,
    Right,
    Center,
}

/// A text of the drawing, with the position the layout wants it at.
#[derive(Clone, Copy, Debug)]
pub struct Label {
    pub text: &'static str,
    pub at: Pos2,
    pub anchor: Anchor,
    pub strong: bool,
    pub size: f32,
}

impl Label {
    /// Where the text lands, estimated from its length (no font is needed for the layout test).
    #[cfg(test)]
    pub fn bounds(&self) -> Rect {
        let per_char = self.size * if self.strong { 0.66 } else { 0.56 };
        let width = self.text.chars().count() as f32 * per_char;
        let left = match self.anchor {
            Anchor::Left => self.at.x,
            Anchor::Right => self.at.x - width,
            Anchor::Center => self.at.x - width * 0.5,
        };
        Rect::from_min_size(
            pos2(left, self.at.y - self.size * 0.6),
            vec2(width, self.size * 1.2),
        )
    }
}

/// A named terminal of the motor.
#[derive(Clone, Copy, Debug)]
pub struct Terminal {
    #[cfg_attr(not(test), allow(dead_code))]
    pub name: &'static str,
    pub at: Pos2,
}

/// The whole circuit in drawing units.
pub struct Layout {
    pub size: Vec2,
    pub wires: Vec<[Pos2; 2]>,
    pub poles: Vec<Pole>,
    pub terminals: Vec<Terminal>,
    pub dots: Vec<Pos2>,
    pub labels: Vec<Label>,
    pub sources: [Pos2; 3],
    pub motor: Rect,
    pub star_delta: bool,
}

/// Which parts conduct, and whether the line is energised.
#[derive(Clone, Copy, Default, Debug)]
pub struct PowerState {
    pub supply: bool,
    pub k1: bool,
    pub k2: bool,
    pub k3: bool,
    pub tripped: bool,
}

impl PowerState {
    fn closed(self, part: Part) -> bool {
        match part {
            Part::Q1 | Part::F1 => true,
            Part::K1 => self.k1,
            Part::K2 => self.k2,
            Part::K3 => self.k3,
        }
    }
}

fn key(p: Pos2) -> (i32, i32) {
    (p.x.round() as i32, p.y.round() as i32)
}

fn label(text: &'static str, at: Pos2, anchor: Anchor, strong: bool, size: f32) -> Label {
    Label {
        text,
        at,
        anchor,
        strong,
        size,
    }
}

/// Build the circuit: breaker, contactor and (when wired) the overload relay in series, then
/// the motor. For a star-delta starter the delta contactor K3 joins every phase to the end of
/// the next winding and K2 ties the three winding ends together into the star point.
pub fn layout(thermal: bool, star_delta: bool) -> Layout {
    let mut wires: Vec<[Pos2; 2]> = Vec::new();
    let mut poles = Vec::new();
    let mut terminals = Vec::new();
    let mut dots = Vec::new();
    let mut labels = Vec::new();
    let sources = X.map(|x| pos2(x, SOURCE_Y));
    for (x, name) in X.into_iter().zip(["L1", "L2", "L3"]) {
        labels.push(label(name, pos2(x, 10.0), Anchor::Center, true, 11.5));
    }
    let mut stages = vec![Part::Q1, Part::K1];
    if thermal {
        stages.push(Part::F1);
    }
    let mut y = SOURCE_Y;
    for part in stages {
        let (top, bottom) = (y + 16.0, y + 16.0 + POLE);
        for x in X {
            wires.push([pos2(x, y), pos2(x, top)]);
            poles.push(Pole {
                part,
                x,
                top,
                bottom,
            });
        }
        labels.extend(stage_labels(part, X[0] - 30.0, (top + bottom) * 0.5));
        y = bottom;
    }
    let line_end = y;
    let motor_top = line_end + if star_delta { 48.0 } else { 16.0 };
    let height = if star_delta { 88.0 } else { 72.0 };
    let motor_bottom = motor_top + height;
    // The phases go down to the motor; the delta contactor taps them on the way.
    let taps = [12.0, 22.0, 32.0].map(|d| line_end + d);
    for (i, x) in X.into_iter().enumerate() {
        if star_delta {
            wires.push([pos2(x, line_end), pos2(x, taps[i])]);
            wires.push([pos2(x, taps[i]), pos2(x, motor_top)]);
            dots.push(pos2(x, taps[i]));
        } else {
            wires.push([pos2(x, line_end), pos2(x, motor_top)]);
        }
    }
    let motor = Rect::from_min_max(
        pos2(X[0] - 24.0, motor_top),
        pos2(X[2] + 30.0, motor_bottom),
    );
    for (x, name) in X.into_iter().zip(["U1", "V1", "W1"]) {
        terminals.push(Terminal {
            name,
            at: pos2(x, motor_top),
        });
        labels.push(label(
            name,
            pos2(x + 5.0, motor_top + 12.0),
            Anchor::Left,
            false,
            10.0,
        ));
    }
    let mut bottom_edge = motor_bottom + 22.0;
    if star_delta {
        for (x, name) in X.into_iter().zip(["W2", "U2", "V2"]) {
            terminals.push(Terminal {
                name,
                at: pos2(x, motor_bottom),
            });
            labels.push(label(
                name,
                pos2(x + 5.0, motor_bottom - 12.0),
                Anchor::Left,
                false,
                10.0,
            ));
        }
        // K3: link i joins phase i (U1, V1, W1) to the bottom terminal below it (W2, U2, V2).
        // The three links are nested rectangles, so no two of them cross.
        let pole_top = motor_top + 20.0;
        let pole_bottom = pole_top + POLE;
        let columns = [X[2] + 106.0, X[2] + 80.0, X[2] + 54.0];
        let lows = [36.0, 24.0, 12.0].map(|d| motor_bottom + d);
        let k2_top = motor_bottom + 52.0;
        let k2_bottom = k2_top + POLE;
        let bus = k2_bottom + 16.0;
        for i in 0..3 {
            let (x, d) = (X[i], columns[i]);
            wires.push([pos2(x, taps[i]), pos2(d, taps[i])]);
            wires.push([pos2(d, taps[i]), pos2(d, pole_top)]);
            poles.push(Pole {
                part: Part::K3,
                x: d,
                top: pole_top,
                bottom: pole_bottom,
            });
            wires.push([pos2(d, pole_bottom), pos2(d, lows[i])]);
            wires.push([pos2(d, lows[i]), pos2(x, lows[i])]);
            dots.push(pos2(x, lows[i]));
            // The bottom terminal goes down to the star contactor, passing the link.
            wires.push([pos2(x, motor_bottom), pos2(x, lows[i])]);
            wires.push([pos2(x, lows[i]), pos2(x, k2_top)]);
            poles.push(Pole {
                part: Part::K2,
                x,
                top: k2_top,
                bottom: k2_bottom,
            });
            wires.push([pos2(x, k2_bottom), pos2(x, bus)]);
        }
        wires.push([pos2(X[0], bus), pos2(X[1], bus)]);
        wires.push([pos2(X[1], bus), pos2(X[2], bus)]);
        dots.push(pos2(X[1], bus));
        labels.extend(stage_labels(
            Part::K2,
            X[0] - 30.0,
            (k2_top + k2_bottom) * 0.5,
        ));
        let mid = (pole_top + pole_bottom) * 0.5;
        let k3_at = pos2(columns[0] + 20.0, mid);
        labels.push(label(
            "K3",
            k3_at - vec2(0.0, 6.0),
            Anchor::Left,
            true,
            12.0,
        ));
        labels.push(label(
            Part::K3.caption(),
            k3_at + vec2(0.0, 8.0),
            Anchor::Left,
            false,
            10.5,
        ));
        bottom_edge = bus + 14.0;
    }
    let width = if star_delta {
        X[2] + 106.0 + 20.0 + 116.0
    } else {
        X[2] + 150.0
    };
    Layout {
        size: vec2(width, bottom_edge),
        wires,
        poles,
        terminals,
        dots,
        labels,
        sources,
        motor,
        star_delta,
    }
}

fn stage_labels(part: Part, x: f32, y: f32) -> [Label; 2] {
    [
        label(part.name(), pos2(x, y - 6.0), Anchor::Right, true, 12.0),
        label(part.caption(), pos2(x, y + 8.0), Anchor::Right, false, 10.5),
    ]
}

impl Layout {
    /// The poles of one part.
    pub fn poles_of(&self, part: Part) -> impl Iterator<Item = &Pole> {
        self.poles.iter().filter(move |p| p.part == part)
    }

    /// The area of all poles of `part`, for hit testing.
    pub fn part_rect(&self, part: Part) -> Option<Rect> {
        self.poles_of(part)
            .map(|p| Rect::from_two_pos(pos2(p.x - 14.0, p.top), pos2(p.x + 14.0, p.bottom)))
            .reduce(|a, b| a.union(b))
    }

    /// Terminal by name.
    #[cfg(test)]
    pub fn terminal(&self, name: &str) -> Option<Pos2> {
        self.terminals.iter().find(|t| t.name == name).map(|t| t.at)
    }

    /// The graph of conducting paths: the wires and the poles that are closed. The motor
    /// windings are not part of it, so the star point stays dark while the motor runs in star.
    fn edges(&self, state: PowerState) -> Vec<((i32, i32), (i32, i32))> {
        let wires = self.wires.iter().map(|w| (key(w[0]), key(w[1])));
        let poles = self
            .poles
            .iter()
            .filter(|p| state.closed(p.part))
            .map(|p| (key(p.ends()[0]), key(p.ends()[1])));
        wires.chain(poles).collect()
    }

    /// Points of the drawing that carry current.
    pub fn live(&self, state: PowerState) -> BTreeSet<(i32, i32)> {
        let edges = self.edges(state);
        let mut live: BTreeSet<(i32, i32)> = if state.supply {
            self.sources.iter().map(|s| key(*s)).collect()
        } else {
            BTreeSet::new()
        };
        loop {
            let before = live.len();
            for (a, b) in &edges {
                if live.contains(a) {
                    live.insert(*b);
                }
                if live.contains(b) {
                    live.insert(*a);
                }
            }
            if live.len() == before {
                return live;
            }
        }
    }

    /// Whether the conducting paths join the two points.
    #[cfg(test)]
    pub fn joined(&self, state: PowerState, a: Pos2, b: Pos2) -> bool {
        let edges = self.edges(state);
        let mut reached = BTreeSet::from([key(a)]);
        loop {
            let before = reached.len();
            for (x, y) in &edges {
                if reached.contains(x) {
                    reached.insert(*y);
                }
                if reached.contains(y) {
                    reached.insert(*x);
                }
            }
            if reached.len() == before {
                return reached.contains(&key(b));
            }
        }
    }

    /// Whether the motor is turning. In star-delta, K2 and K3 closed together short the windings
    /// and the plant model holds the motor stopped even though current reaches the terminals.
    pub fn running(&self, state: PowerState) -> bool {
        let live = self.live(state);
        let fed = self
            .terminals
            .iter()
            .take(3)
            .all(|t| live.contains(&key(t.at)));
        fed && (!self.star_delta || state.k2 != state.k3)
    }
}

/// Maps drawing units to the screen: where the origin lands and how much everything shrinks.
#[derive(Clone, Copy)]
pub struct Xf {
    pub origin: Pos2,
    pub k: f32,
}

impl Xf {
    /// The scale that fits `size` in `avail`, never magnifying and never below 60 %.
    pub fn fit(avail: Vec2, size: Vec2) -> f32 {
        (avail.x / size.x).min(avail.y / size.y).clamp(0.6, 1.0)
    }

    pub fn pt(self, p: Pos2) -> Pos2 {
        self.origin + p.to_vec2() * self.k
    }

    pub fn rect(self, r: Rect) -> Rect {
        Rect::from_min_max(self.pt(r.min), self.pt(r.max))
    }

    fn d(self, v: f32) -> f32 {
        v * self.k
    }
}

fn dashed(p: &Painter, a: Pos2, b: Pos2, ink: Ink) {
    p.extend(Shape::dashed_line(
        &[a, b],
        Stroke::new(1.0, ink.idle),
        4.0,
        3.0,
    ));
}

/// One pole as a blade contact: stubs, fixed contact, blade open or closed.
fn blade(p: &Painter, xf: Xf, pole: &Pole, closed: bool, lit: (bool, bool), ink: Ink) {
    let (x, top, bottom) = (pole.x, pole.top, pole.bottom);
    let top_s = ink.stroke(lit.0);
    let bottom_s = ink.stroke(lit.1);
    let blade_s = ink.stroke(lit.0 && closed);
    let fixed = pos2(x, top + 8.0);
    let hinge = pos2(x, bottom - 8.0);
    p.line_segment([xf.pt(pos2(x, top)), xf.pt(fixed)], top_s);
    p.line_segment([xf.pt(hinge), xf.pt(pos2(x, bottom))], bottom_s);
    let tip = if closed {
        fixed
    } else {
        pos2(x + 9.0, top + 13.0)
    };
    p.line_segment([xf.pt(hinge), xf.pt(tip)], blade_s);
    p.circle_filled(xf.pt(fixed), xf.d(2.2).max(1.6), top_s.color);
    p.circle_filled(xf.pt(hinge), xf.d(2.2).max(1.6), bottom_s.color);
    match pole.part {
        Part::Q1 => {
            // Circuit breaker: a cross on the free end of the contact.
            let c = xf.pt(fixed + vec2(0.0, -1.0));
            let r = xf.d(4.5);
            let cross = Stroke::new(1.4, ink.text);
            p.line_segment([c + vec2(-r, -r), c + vec2(r, r)], cross);
            p.line_segment([c + vec2(-r, r), c + vec2(r, -r)], cross);
        }
        _ => {
            // Contactor: the half circle on the moving blade.
            let mid = pos2(x, (top + bottom) * 0.5 + 2.0);
            let arc: Vec<Pos2> = (0..=8)
                .map(|i| {
                    let a = (i as f32 / 8.0 - 0.5) * std::f32::consts::PI;
                    xf.pt(mid + vec2(-a.cos() * 5.5, a.sin() * 5.5))
                })
                .collect();
            p.add(Shape::line(arc, Stroke::new(1.3, ink.text)));
        }
    }
}

/// Overload relay: a box with the bimetal strip in it.
fn bimetal(p: &Painter, xf: Xf, pole: &Pole, lit: bool, hot: bool, ink: Ink) {
    let (x, top, bottom) = (pole.x, pole.top, pole.bottom);
    let s = ink.stroke(lit);
    p.line_segment([xf.pt(pos2(x, top)), xf.pt(pos2(x, top + 6.0))], s);
    p.line_segment([xf.pt(pos2(x, bottom - 6.0)), xf.pt(pos2(x, bottom))], s);
    let rect = xf.rect(Rect::from_min_max(
        pos2(x - 8.0, top + 6.0),
        pos2(x + 8.0, bottom - 6.0),
    ));
    if hot {
        p.rect_filled(rect, 2.0, ink.warm.gamma_multiply(0.55));
    }
    p.rect_stroke(rect, 2.0, s, StrokeKind::Inside);
    let strip: Vec<Pos2> = [
        (0.0, 9.0),
        (4.0, 13.0),
        (-4.0, 18.0),
        (4.0, 23.0),
        (-4.0, 27.0),
        (0.0, 29.0),
    ]
    .iter()
    .map(|(dx, dy)| xf.pt(pos2(x + dx, top + dy)))
    .collect();
    p.add(Shape::line(strip, Stroke::new(1.3, ink.text)));
}

fn text(p: &Painter, xf: Xf, l: &Label, ink: Ink) {
    let (align, color) = match l.anchor {
        Anchor::Left => (Align2::LEFT_CENTER, ink.idle),
        Anchor::Right => (Align2::RIGHT_CENTER, ink.idle),
        Anchor::Center => (Align2::CENTER_CENTER, ink.text),
    };
    let color = if l.strong { ink.text } else { color };
    let size = (l.size * xf.k).max(8.5);
    let font = if l.strong {
        bold(size)
    } else {
        FontId::proportional(size)
    };
    p.text(xf.pt(l.at), align, l.text, font, color);
}

/// Draw the circuit at `xf`, lighting every wire the current reaches.
pub fn paint(p: &Painter, layout: &Layout, xf: Xf, state: PowerState, ink: Ink) {
    let live = layout.live(state);
    let on = |at: Pos2| live.contains(&key(at));
    for w in &layout.wires {
        p.line_segment([xf.pt(w[0]), xf.pt(w[1])], ink.stroke(on(w[0]) && on(w[1])));
    }
    for part in [Part::Q1, Part::K1, Part::K2, Part::K3] {
        let poles: Vec<&Pole> = layout.poles_of(part).collect();
        if let (Some(first), Some(last)) = (poles.first(), poles.last()) {
            let (a, b) = if first.x <= last.x {
                (first, last)
            } else {
                (last, first)
            };
            let mid = (a.top + a.bottom) * 0.5;
            dashed(
                p,
                xf.pt(pos2(a.x + 6.0, mid)),
                xf.pt(pos2(b.x + 6.0, mid)),
                ink,
            );
            if part == Part::Q1 {
                // Magnetic and thermal trip of the motor breaker.
                let at = pos2(b.x + 22.0, mid);
                dashed(p, xf.pt(pos2(b.x + 6.0, mid)), xf.pt(at), ink);
                let r = xf.rect(Rect::from_center_size(
                    at + vec2(10.0, 0.0),
                    vec2(20.0, 12.0),
                ));
                p.rect_stroke(r, 2.0, Stroke::new(1.2, ink.idle), StrokeKind::Inside);
                p.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    "I>",
                    FontId::proportional((9.0 * xf.k).max(8.0)),
                    ink.text,
                );
            }
        }
    }
    for pole in &layout.poles {
        let lit = (on(pole.ends()[0]), on(pole.ends()[1]));
        match pole.part {
            Part::F1 => bimetal(p, xf, pole, lit.0, state.tripped, ink),
            part => blade(p, xf, pole, state.closed(part), lit, ink),
        }
    }
    for dot in &layout.dots {
        p.circle_filled(xf.pt(*dot), xf.d(3.0).max(2.2), ink.stroke(on(*dot)).color);
    }
    for source in &layout.sources {
        p.circle_filled(
            xf.pt(*source),
            xf.d(3.0).max(2.2),
            ink.stroke(on(*source)).color,
        );
    }
    let running = layout.running(state);
    let fed = layout.terminals.iter().take(3).any(|t| on(t.at));
    let motor = xf.rect(layout.motor);
    p.rect_stroke(motor, 3.0, ink.stroke(fed), StrokeKind::Inside);
    for t in &layout.terminals {
        p.circle_filled(xf.pt(t.at), xf.d(3.2).max(2.4), ink.stroke(on(t.at)).color);
    }
    let c = motor.center();
    let radius = xf.d(17.0);
    if running {
        p.circle_filled(c, radius, ink.live.gamma_multiply(0.35));
    }
    p.circle_stroke(c, radius, ink.stroke(running));
    p.text(
        c - vec2(0.0, xf.d(4.0)),
        Align2::CENTER_CENTER,
        "M",
        FontId::proportional((13.0 * xf.k).max(9.0)),
        ink.text,
    );
    p.text(
        c + vec2(0.0, xf.d(8.0)),
        Align2::CENTER_CENTER,
        "3~",
        FontId::proportional((9.0 * xf.k).max(8.0)),
        ink.text,
    );
    for l in &layout.labels {
        text(p, xf, l, ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VARIANTS: [(bool, bool); 3] = [(false, false), (true, false), (true, true)];

    fn all_open() -> PowerState {
        PowerState {
            supply: true,
            ..PowerState::default()
        }
    }

    fn inside(layout: &Layout, r: Rect) -> bool {
        let area = Rect::from_min_size(Pos2::ZERO, layout.size);
        area.contains_rect(r)
    }

    #[test]
    fn everything_stays_inside_the_drawing() {
        for (thermal, star_delta) in VARIANTS {
            let l = layout(thermal, star_delta);
            let name = format!("thermal={thermal} star_delta={star_delta}");
            for w in &l.wires {
                assert!(
                    inside(&l, Rect::from_two_pos(w[0], w[1])),
                    "{name}: wire {w:?}"
                );
            }
            for pole in &l.poles {
                let r = Rect::from_two_pos(
                    pos2(pole.x - 14.0, pole.top),
                    pos2(pole.x + 14.0, pole.bottom),
                );
                assert!(inside(&l, r), "{name}: {:?}", pole.part);
            }
            assert!(inside(&l, l.motor), "{name}: motor");
            for label in &l.labels {
                assert!(
                    inside(&l, label.bounds()),
                    "{name}: label {} {:?}",
                    label.text,
                    label.bounds()
                );
            }
        }
    }

    #[test]
    fn every_wire_end_lands_on_a_wire_pole_dot_or_terminal() {
        for (thermal, star_delta) in VARIANTS {
            let l = layout(thermal, star_delta);
            let ends: Vec<(i32, i32)> = l
                .wires
                .iter()
                .flat_map(|w| [key(w[0]), key(w[1])])
                .collect();
            for (i, w) in l.wires.iter().enumerate() {
                for end in w {
                    let count = ends.iter().filter(|e| **e == key(*end)).count();
                    let at_pole = l
                        .poles
                        .iter()
                        .any(|p| p.ends().iter().any(|e| key(*e) == key(*end)));
                    let at_source = l.sources.iter().any(|s| key(*s) == key(*end));
                    let at_terminal = l.terminals.iter().any(|t| key(t.at) == key(*end));
                    assert!(
                        count > 1 || at_pole || at_source || at_terminal,
                        "thermal={thermal} star_delta={star_delta}: wire {i} dangles at {end:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_three_phases_reach_the_motor_in_every_variant() {
        for (thermal, star_delta) in VARIANTS {
            let l = layout(thermal, star_delta);
            let state = PowerState {
                k1: true,
                k2: star_delta,
                ..all_open()
            };
            let live = l.live(state);
            for name in ["U1", "V1", "W1"] {
                let at = l.terminal(name);
                assert!(
                    at.is_some_and(|a| live.contains(&key(a))),
                    "{name} (thermal={thermal} star_delta={star_delta})"
                );
            }
            for (name, source) in ["U1", "V1", "W1"].iter().zip(l.sources) {
                let at = l.terminal(name);
                assert!(
                    at.is_some_and(|a| l.joined(state, a, source)),
                    "{name} joins its phase"
                );
            }
            // Open K1: the motor is dead.
            let off = PowerState { k1: false, ..state };
            assert!(!l.running(off));
        }
    }

    #[test]
    fn star_delta_has_six_terminals_and_the_right_connections() {
        let l = layout(true, true);
        let names: Vec<&str> = l.terminals.iter().map(|t| t.name).collect();
        for want in ["U1", "V1", "W1", "U2", "V2", "W2"] {
            assert!(names.contains(&want), "{want}");
        }
        assert_eq!(names.len(), 6);
        assert_eq!(l.poles_of(Part::K1).count(), 3);
        assert_eq!(l.poles_of(Part::K2).count(), 3);
        assert_eq!(l.poles_of(Part::K3).count(), 3);
        let at = |n: &str| l.terminal(n).unwrap_or(pos2(-1.0, -1.0));
        let base = all_open();
        // Delta: K1 and K3 join U1-W2, V1-U2 and W1-V2 and tie nothing else.
        let delta = PowerState {
            k1: true,
            k3: true,
            ..base
        };
        for (a, b) in [("U1", "W2"), ("V1", "U2"), ("W1", "V2")] {
            assert!(l.joined(delta, at(a), at(b)), "delta {a}-{b}");
        }
        assert!(!l.joined(delta, at("W2"), at("U2")));
        assert!(!l.joined(delta, at("U1"), at("V1")));
        // Star: K2 ties W2, U2 and V2 into one point, away from the supply.
        let star = PowerState {
            k1: true,
            k2: true,
            ..base
        };
        assert!(l.joined(star, at("W2"), at("U2")));
        assert!(l.joined(star, at("U2"), at("V2")));
        assert!(!l.joined(star, at("U1"), at("W2")));
        assert!(!l.joined(star, at("U1"), at("V1")));
        // Everything open: nothing is joined.
        assert!(!l.joined(base, at("W2"), at("U2")));
        assert!(!l.joined(base, at("U1"), at("W2")));
    }

    #[test]
    fn current_follows_the_closed_contacts() {
        let l = layout(true, true);
        let at = |n: &str| l.terminal(n).unwrap_or(pos2(-1.0, -1.0));
        let lit = |state: PowerState, n: &str| l.live(state).contains(&key(at(n)));
        let base = all_open();
        for n in ["U1", "V1", "W1", "U2", "V2", "W2"] {
            let no_supply = PowerState {
                supply: false,
                k1: true,
                k3: true,
                ..base
            };
            assert!(!lit(no_supply, n), "{n} without supply");
        }
        assert!(!lit(base, "U1"), "K1 open: the motor is dead");
        let star = PowerState {
            k1: true,
            k2: true,
            ..base
        };
        assert!(lit(star, "U1"));
        assert!(!lit(star, "W2"), "the star point carries no current");
        let delta = PowerState {
            k1: true,
            k3: true,
            ..base
        };
        for n in ["U1", "V1", "W1", "U2", "V2", "W2"] {
            assert!(lit(delta, n), "{n} in delta");
        }
        assert!(l.running(star));
        assert!(l.running(delta));
        assert!(!l.running(PowerState { k1: true, ..base }));
        assert!(!l.running(PowerState { k1: false, ..star }));
    }

    #[test]
    fn star_delta_conflict_stops_the_motor_but_a_tripped_relay_does_not() {
        let l = layout(true, true);
        let base = all_open();
        let conflict = PowerState {
            k1: true,
            k2: true,
            k3: true,
            ..base
        };
        assert!(!l.running(conflict), "K2 and K3 together stop the motor");
        let bypassed_overload = PowerState {
            k1: true,
            k2: true,
            tripped: true,
            ..base
        };
        assert!(
            l.running(bypassed_overload),
            "a tripped relay does not stop the motor while K1 stays closed"
        );
        assert!(!l.running(PowerState { k1: true, ..base }));
    }

    #[test]
    fn the_scale_never_magnifies_and_keeps_a_floor() {
        let size = vec2(480.0, 440.0);
        assert!((Xf::fit(vec2(2000.0, 2000.0), size) - 1.0).abs() < f32::EPSILON);
        let half = Xf::fit(vec2(480.0, 308.0), size);
        assert!((half - 0.7).abs() < 1e-3, "{half}");
        assert!((Xf::fit(vec2(10.0, 10.0), size) - 0.6).abs() < f32::EPSILON);
    }
}
