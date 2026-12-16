//! Vector equipment drawings, scaled uniformly in a 400 × 246 workspace.
mod coldroom;
mod command;
pub mod electrical;
mod equipment;
mod faults;
mod filling;
mod free;
mod free_editor;
mod gate;
mod labels;
mod panel;
mod parking;
mod particles;
pub mod power;
mod pumps;
mod touch;
use crate::style::*;
use clp_scenario::Simulation;
use eframe::egui::{
    Align2, Color32 as Color, Context, FontId, Id, Painter, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, Ui, vec2,
};
pub use labels::{Info, LabelMode, PortInfo};
use std::{cell::RefCell, f32::consts::TAU};
pub use touch::{DrawReport, Touch};

pub use command::{Contact, command_button};
pub use free_editor::free_panel_editor;

/// Width and height of the drawing workspace, in scene units.
pub const WIDTH: f32 = 400.0;
pub const HEIGHT: f32 = 246.0;
/// Paper colour of the drawing board, the same in both themes.
const BOARD: Color = Color::from_rgb(236, 244, 248);

/// Where the drawing goes.
#[derive(Debug, Clone, Copy, Default)]
pub enum Placement {
    /// Fill the width of the parent, with the height following the aspect ratio.
    #[default]
    Width,
    /// Paint into `viewport` with the board's corner at `origin`, `scale` pixels per scene unit.
    Free {
        viewport: Rect,
        origin: Pos2,
        scale: f32,
    },
}

/// Everything that changes how one plant is drawn.
#[derive(Debug, Clone)]
pub struct Options<'a> {
    pub highlight: Option<&'a str>,
    pub show_faults: bool,
    pub placement: Placement,
    /// Per-port tag, address and Ladder networks, for tooltips and labels.
    pub info: Option<&'a Info>,
    pub labels: LabelMode,
}

impl Default for Options<'_> {
    fn default() -> Self {
        Self {
            highlight: None,
            show_faults: true,
            placement: Placement::Width,
            info: None,
            labels: LabelMode::Off,
        }
    }
}

const STEEL: Color = Color::from_rgb(128, 156, 174);
const LIGHT: Color = Color::from_rgb(214, 228, 235);
const COOL: Color = Color::from_rgb(43, 149, 206);
const TEAL: Color = Color::from_rgb(16, 177, 148);
const WARM: Color = Color::from_rgb(246, 155, 54);
const DEEP: Color = Color::from_rgb(32, 80, 113);

/// Draw the plant and return what the student touched on it.
#[allow(dead_code)]
pub fn draw(ui: &mut Ui, id: &str, sim: &Simulation) -> Vec<Touch> {
    draw_linked(ui, id, sim, None).touches
}

/// Draw the plant with optional cross-highlighting from Ladder or charts,
/// reporting touches, hovered port, and clicked inspection port.
pub fn draw_linked(ui: &mut Ui, id: &str, sim: &Simulation, highlight: Option<&str>) -> DrawReport {
    draw_linked_with_faults(ui, id, sim, highlight, true)
}

/// Draw the plant like [`draw_linked`], allowing callers (such as fault-hunt mode) to hide fault overlays.
pub fn draw_linked_with_faults(
    ui: &mut Ui,
    id: &str,
    sim: &Simulation,
    highlight: Option<&str>,
    show_faults: bool,
) -> DrawReport {
    let options = Options {
        highlight,
        show_faults,
        ..Options::default()
    };
    draw_with(ui, id, sim, &options)
}

/// Draw the plant with every display option: placement, labels and hover details.
pub fn draw_with(ui: &mut Ui, id: &str, sim: &Simulation, options: &Options<'_>) -> DrawReport {
    let (rect, origin, scale) = match options.placement {
        Placement::Width => {
            let w = ui.available_width();
            let scale = w / WIDTH;
            let (rect, _) = ui.allocate_exact_size(vec2(w, HEIGHT * scale), Sense::hover());
            (rect, rect.min, scale)
        }
        Placement::Free {
            viewport,
            origin,
            scale,
        } => (viewport, origin, scale),
    };
    let s = Scene {
        ui,
        touches: RefCell::default(),
        hovered: RefCell::default(),
        inspected: RefCell::default(),
        highlight: options.highlight,
        info: options.info,
        labels: options.labels,
        ctx: ui.ctx().clone(),
        plant: id,
        p: ui.painter_at(rect),
        area: rect,
        origin,
        z: scale,
        sim,
    };
    let board = Rect::from_min_size(origin, vec2(WIDTH, HEIGHT) * scale);
    s.p.rect_filled(rect, 8, BOARD);
    for x in (10..400).step_by(16) {
        for y in (10..246).step_by(16) {
            s.dot(x as f32, y as f32, 0.85, LINE);
        }
    }
    if board != rect {
        s.p.rect_stroke(board, 0, Stroke::new(1.0, LINE), StrokeKind::Outside);
    }
    match id {
        "tank" => s.tank(),
        "mixer" => s.mixer(),
        "oven" => s.oven(),
        "motor" | "star_delta" => s.motor(id == "star_delta"),
        "panel" => s.panel(),
        "parking" => s.parking(),
        "pumps" => s.pumps(),
        "filling" => s.filling(),
        "conveyor" => s.conveyor(),
        "traffic" => s.traffic(),
        "pneumatic" => s.cylinders(),
        "elevator" => s.elevator(),
        "gate" => s.gate(),
        "coldroom" => s.coldroom(),
        clp_plant::FREE => s.free(),
        _ => s.text(200.0, 120.0, "Processo externo", 15.0, SUB),
    }
    if options.show_faults {
        s.faults();
    }
    s.zones();
    s.inspect_zones();
    s.labels();
    DrawReport {
        touches: s.touches.into_inner(),
        hovered: s.hovered.into_inner(),
        inspected: s.inspected.into_inner(),
    }
}

/// Seconds for a bistable part (valve, reject piston) to travel between its ends.
const TRAVEL: f32 = 0.22;

struct Scene<'a> {
    ui: &'a Ui,
    touches: RefCell<Vec<Touch>>,
    hovered: RefCell<Option<&'static str>>,
    inspected: RefCell<Option<&'static str>>,
    highlight: Option<&'a str>,
    info: Option<&'a Info>,
    labels: LabelMode,
    ctx: Context,
    plant: &'a str,
    p: Painter,
    area: Rect,
    origin: Pos2,
    z: f32,
    sim: &'a Simulation,
}

impl Scene<'_> {
    fn xy(&self, x: f32, y: f32) -> Pos2 {
        self.origin + vec2(x, y) * self.z
    }
    fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.xy(x, y), vec2(w, h) * self.z)
    }
    fn fill(&self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color) {
        self.p.rect_filled(self.rect(x, y, w, h), r * self.z, c);
    }
    fn outline(&self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        self.p.rect_stroke(
            self.rect(x, y, w, h),
            r * self.z,
            Stroke::new(1.7 * self.z, INK),
            StrokeKind::Inside,
        );
    }
    fn dot(&self, x: f32, y: f32, r: f32, c: Color) {
        self.p.circle_filled(self.xy(x, y), r * self.z, c);
    }
    fn line(&self, a: (f32, f32), b: (f32, f32), w: f32, c: Color) {
        self.p.line_segment(
            [self.xy(a.0, a.1), self.xy(b.0, b.1)],
            Stroke::new(w * self.z, c),
        );
    }
    fn poly(&self, points: &[(f32, f32)], c: Color) {
        self.p.add(Shape::convex_polygon(
            points.iter().map(|&(x, y)| self.xy(x, y)).collect(),
            c,
            Stroke::NONE,
        ));
    }
    fn text(&self, x: f32, y: f32, text: impl ToString, size: f32, color: Color) {
        self.p.text(
            self.xy(x, y),
            Align2::CENTER_CENTER,
            text.to_string(),
            bold((size * self.z).max(10.0)),
            color,
        );
    }
    fn tag(&self, x: f32, y: f32, text: impl ToString) {
        self.p.text(
            self.xy(x, y),
            Align2::CENTER_CENTER,
            text.to_string(),
            FontId::monospace((12.5 * self.z).max(10.0)),
            INK,
        );
    }
    fn state(&self, k: &str) -> f32 {
        self.sim.state.get(k).map_or(0.0, |v| v.as_number() as f32)
    }
    fn signal(&self, k: &str) -> f32 {
        self.sim
            .plant
            .signal(k)
            .map_or(0.0, |v| v.as_number() as f32)
    }
    fn on(&self, k: &str) -> bool {
        self.signal(k) != 0.0
    }
    /// Eased value that follows `target` over `secs` of UI time; visual only, never fed back.
    fn ease(&self, key: &str, target: f32, secs: f32) -> f32 {
        self.ctx
            .animate_value_with_time(Id::unique(("plant_view", self.plant, key)), target, secs)
    }
    /// Eased 0..1 opening for an on/off signal.
    fn opening(&self, key: &str, on: bool) -> f32 {
        self.ease(key, if on { 1.0 } else { 0.0 }, TRAVEL)
    }
    fn time(&self) -> f32 {
        self.sim.now_ms as f32 * 0.001
    }
    fn rotor(&self, x: f32, y: f32, r: f32, angle: f32) {
        self.dot(x, y, r + 2.0, INK);
        self.dot(x, y, r, WHITE);
        for i in 0..4 {
            let a = angle + i as f32 * TAU * 0.25;
            self.line(
                (x, y),
                (x + a.cos() * r * 0.75, y + a.sin() * r * 0.75),
                r * 0.32,
                DEEP,
            );
        }
        self.dot(x, y, r * 0.3, INK);
        self.dot(x, y, r * 0.16, LIGHT);
    }
    fn pipe(&self, path: &[(f32, f32)], active: bool) {
        for (w, c) in [
            (12.0, INK),
            (9.0, if active { COOL } else { STEEL }),
            (2.0, if active { WHITE } else { LIGHT }),
        ] {
            for pts in path.windows(2) {
                self.line(pts[0], pts[1], w, c);
            }
            for &(x, y) in path {
                self.dot(x, y, w * 0.5, c);
            }
        }
    }
    /// Gate valve whose stem lifts and colour fades as `open` goes from 0 to 1.
    fn valve(&self, x: f32, y: f32, open: f32) {
        let k = open.clamp(0.0, 1.0);
        let c = mix(DEEP, LIVE, k);
        self.poly(
            &[(x - 13.0, y - 10.0), (x + 1.0, y), (x - 13.0, y + 10.0)],
            c,
        );
        self.poly(
            &[(x + 13.0, y - 10.0), (x - 1.0, y), (x + 13.0, y + 10.0)],
            c,
        );
        let lift = 5.0 * k;
        self.line((x, y), (x, y - 16.0 - lift), 3.0, c);
        self.fill(x - 8.0, y - 21.0 - lift, 16.0, 8.0, 2.0, c);
    }
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    let f = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

impl Scene<'_> {
    fn tank(&self) {
        let v = self.state("volume");
        let y = 192.0 - 1.49 * v;
        let pump = self.on("pump") || self.signal("speed") > 0.0;
        let valve = self.on("valve");
        self.fill(101.0, 202.0, 193.0, 10.0, 5.0, LIGHT);
        for x in [132.0, 252.0] {
            self.fill(x, 184.0, 12.0, 23.0, 2.0, DEEP);
        }
        self.pipe(
            &[
                (22.0, 145.0),
                (66.0, 145.0),
                (66.0, 26.0),
                (159.0, 26.0),
                (159.0, 54.0),
            ],
            pump,
        );
        self.pipe(&[(258.0, 182.0), (360.0, 182.0), (360.0, 212.0)], valve);
        self.fill(111.0, 37.0, 169.0, 161.0, 14.0, WHITE);
        self.fill(
            117.0,
            43.0,
            157.0,
            149.0,
            9.0,
            Color::from_rgb(219, 234, 241),
        );
        self.fill(117.0, y, 157.0, 192.0 - y, 4.0, COOL);
        if pump {
            self.line((159.0, 42.0), (159.0, y.max(44.0)), 7.0, COOL);
            for i in 0..5 {
                let drop = (self.time() * 1.6 + i as f32 / 5.0).fract();
                self.dot(159.0, 44.0 + drop * (y - 44.0).max(0.0), 1.8, WHITE);
            }
        }
        if v > 0.0 {
            for i in 0..26 {
                let x = 119.0 + 6.0 * i as f32;
                let wave = ((self.time() * 3.0 + i as f32 * 0.45).sin() * 1.5).min(192.0 - y);
                self.line(
                    (x, y + wave),
                    (x + 6.0, y + wave),
                    3.5,
                    Color::from_rgb(94, 191, 229),
                );
            }
        }
        self.fill(122.0, 48.0, 6.0, 136.0, 3.0, Color::from_white_alpha(95));
        self.outline(111.0, 37.0, 169.0, 161.0, 14.0);
        self.fill(106.0, 34.0, 179.0, 10.0, 3.0, DEEP);
        self.fill(110.0, 35.0, 171.0, 3.0, 1.0, STEEL);
        for i in 1..10 {
            let tick = 192.0 - 14.9 * i as f32;
            self.line(
                (if i % 5 == 0 { 253.0 } else { 261.0 }, tick),
                (272.0, tick),
                1.4,
                INK,
            );
        }
        self.fill(144.0, 95.0, 101.0, 41.0, 6.0, WHITE);
        self.text(194.0, 115.0, format!("{v:.1}%"), 19.0, INK);
        for (height, name, mark) in [(72.8, "high", "80%"), (162.2, "low", "20%")] {
            let c = if self.on(name) { LIVE } else { STEEL };
            self.fill(277.0, height - 5.0, 18.0, 10.0, 2.0, INK);
            self.dot(295.0, height, 7.5, WHITE);
            self.dot(295.0, height, 5.0, c);
            self.tag(349.0, height, mark);
        }
        self.dot(66.0, 145.0, 25.0, if pump { TEAL } else { STEEL });
        self.rotor(
            66.0,
            145.0,
            18.0,
            if pump { self.time() * 8.0 } else { 0.0 },
        );
        self.text(63.0, 187.0, "Bomba", 12.5, if pump { LIVE } else { SUB });
        self.text(
            65.0,
            204.0,
            format!("{:.1} %/s", self.state("inflow")),
            11.5,
            SUB,
        );
        self.valve(318.0, 182.0, self.opening("valve", valve));
        self.text(
            308.0,
            208.0,
            "Válvula",
            12.0,
            if valve { LIVE } else { SUB },
        );
        self.tank_particles(y, pump, valve);
        self.tag(198.0, 227.0, "LT-01");
    }

    fn motor(&self, star_delta: bool) {
        let rpm = self.state("rpm");
        let on = self.on("main");
        let color = if on { LIVE } else { DEEP };
        for x in [104.0, 243.0] {
            self.fill(x, 158.0, 29.0, 28.0, 2.0, INK);
        }
        self.fill(75.0, 180.0, 222.0, 11.0, 3.0, STEEL);
        self.fill(254.0, 110.0, 91.0, 16.0, 2.0, STEEL);
        self.fill(275.0, 113.0, 70.0, 3.0, 2.0, LIGHT);
        self.fill(80.0, 65.0, 208.0, 108.0, 17.0, color);
        self.fill(93.0, 69.0, 164.0, 100.0, 12.0, COOL);
        for x in (107..245).step_by(13) {
            self.fill(x as f32, 74.0, 6.0, 91.0, 2.0, color);
        }
        self.fill(134.0, 44.0, 64.0, 27.0, 5.0, DEEP);
        self.fill(130.0, 41.0, 72.0, 7.0, 2.0, STEEL);
        self.fill(116.0, 99.0, 94.0, 37.0, 4.0, WHITE);
        self.text(163.0, 117.0, "M  3~", 19.0, INK);
        self.dot(261.0, 119.0, 55.0, INK);
        self.dot(261.0, 119.0, 49.0, LIGHT);
        self.rotor(261.0, 119.0, 38.0, self.state("turns") * TAU);
        self.text(271.0, 30.0, format!("{rpm:.0} rpm"), 17.0, INK);
        if self.on("thermal") {
            self.smoke(166.0, 40.0);
        }
        let indicators = if star_delta {
            vec![
                ("main", "Geral"),
                ("star", "Estrela"),
                ("delta", "Triângulo"),
            ]
        } else {
            vec![
                ("main", "Contator"),
                ("thermal", "Térmico"),
                ("running", "Rotação"),
            ]
        };
        for (i, (key, name)) in indicators.into_iter().enumerate() {
            let x = 55.0 + i as f32 * 116.0;
            self.dot(
                x - 15.0,
                216.0,
                6.0,
                if self.on(key) {
                    if key == "thermal" { RED } else { LIVE }
                } else {
                    LINE
                },
            );
            self.text(x + 30.0, 216.0, name, 12.0, INK);
        }
    }

    fn mixer(&self) {
        let level = self.state("volume_a") + self.state("volume_b");
        let mixing = self.on("mix");
        let y = 193.0 - level * 1.2;
        self.pipe(
            &[(42.0, 30.0), (42.0, 56.0), (141.0, 56.0), (141.0, 92.0)],
            self.on("dose_a"),
        );
        self.pipe(
            &[(358.0, 30.0), (358.0, 56.0), (259.0, 56.0), (259.0, 92.0)],
            self.on("dose_b"),
        );
        self.text(42.0, 16.0, "A", 13.0, BLUE);
        self.text(358.0, 16.0, "B", 13.0, AMBER);
        self.valve(97.0, 56.0, self.opening("dose_a", self.on("dose_a")));
        self.valve(303.0, 56.0, self.opening("dose_b", self.on("dose_b")));
        self.fill(97.0, 77.0, 206.0, 123.0, 14.0, WHITE);
        self.fill(
            102.0,
            y,
            196.0,
            193.0 - y,
            6.0,
            if self.state("mixing_s") > 0.2 {
                TEAL
            } else {
                COOL
            },
        );
        if self.state("mixing_s") <= 0.2 {
            self.fill(102.0, y, 196.0, self.state("volume_b") * 1.2, 3.0, WARM);
        }
        self.outline(97.0, 77.0, 206.0, 123.0, 14.0);
        self.fill(
            173.0,
            17.0,
            54.0,
            43.0,
            6.0,
            if mixing { LIVE } else { DEEP },
        );
        for x in (180..225).step_by(8) {
            self.fill(x as f32, 22.0, 3.0, 30.0, 1.0, STEEL);
        }
        self.line((200.0, 60.0), (200.0, 175.0), 6.0, INK);
        let length = if mixing {
            55.0 * (self.time() * 12.0).cos()
        } else {
            55.0
        };
        self.line((200.0 - length, 173.0), (200.0 + length, 161.0), 10.0, DEEP);
        self.fill(90.0, 72.0, 220.0, 10.0, 3.0, STEEL);
        self.pipe(
            &[(304.0, 189.0), (366.0, 189.0), (366.0, 219.0)],
            self.on("drain"),
        );
        self.valve(335.0, 189.0, self.opening("drain", self.on("drain")));
        self.text(47.0, 121.0, format!("{level:.0}%"), 18.0, INK);
        self.text(
            352.0,
            116.0,
            format!("{:.1} s", self.state("mixing_s")),
            14.0,
            INK,
        );
        self.mixer_particles(y);
        self.tag(198.0, 222.0, format!("Lotes  {:.0}", self.state("cycles")));
    }

    fn oven(&self) {
        let t = self.state("actual_temp");
        let heat = self.signal("heat");
        let glow = Color::from_rgb(
            (65.0 + t * 0.85).min(255.0) as u8,
            (52.0 + t * 0.28) as u8,
            40,
        );
        self.fill(49.0, 29.0, 302.0, 183.0, 13.0, DEEP);
        self.fill(57.0, 37.0, 286.0, 166.0, 9.0, STEEL);
        self.fill(66.0, 47.0, 175.0, 143.0, 6.0, INK);
        self.fill(74.0, 55.0, 159.0, 127.0, 6.0, glow);
        for y in [74.0, 163.0] {
            for i in 0..13 {
                let x = 88.0 + i as f32 * 10.0;
                let d = if i % 2 == 0 { 7.0 } else { -7.0 };
                self.line(
                    (x, y - d),
                    (x + 10.0, y + d),
                    3.5,
                    if heat > 2.0 { WARM } else { STEEL },
                );
            }
        }
        self.fill(94.0, 96.0, 119.0, 44.0, 4.0, INK);
        self.text(154.0, 117.0, format!("{t:.1} °C"), 19.0, WHITE);
        self.fill(253.0, 48.0, 79.0, 143.0, 4.0, WHITE);
        self.text(293.0, 65.0, "Ref.", 12.0, SUB);
        self.text(
            293.0,
            85.0,
            format!("{:.0} °C", self.signal("setpoint")),
            14.0,
            INK,
        );
        self.line((263.0, 102.0), (323.0, 102.0), 1.0, LINE);
        self.text(293.0, 123.0, "Potência", 12.0, SUB);
        self.text(293.0, 143.0, format!("{heat:.0}%"), 15.0, INK);
        self.fill(265.0, 164.0, 56.0, 8.0, 3.0, LINE);
        self.fill(265.0, 164.0, 0.56 * heat.clamp(0.0, 100.0), 8.0, 3.0, WARM);
        self.oven_particles(heat);
        for x in [80.0, 284.0] {
            self.fill(x, 212.0, 36.0, 9.0, 2.0, INK);
        }
    }
}

impl Scene<'_> {
    fn conveyor(&self) {
        for x in [58.0, 326.0] {
            self.fill(x, 165.0, 14.0, 36.0, 2.0, INK);
        }
        self.fill(22.0, 124.0, 356.0, 53.0, 27.0, DEEP);
        for i in 0..8 {
            self.rotor(
                49.0 + i as f32 * 43.0,
                150.0,
                16.0,
                self.state("travel") * 18.0,
            );
        }
        for (x, name) in [(70.0, "entry"), (242.0, "defective"), (337.0, "exit")] {
            let color = if self.on(name) { LIVE } else { STEEL };
            self.fill(x - 10.0, 46.0, 20.0, 24.0, 3.0, INK);
            self.dot(x, 57.0, 4.5, color);
            self.line((x, 70.0), (x, 123.0), 2.0, color);
        }
        for i in 0..3 {
            let pos = self.state(&format!("part{i}"));
            if pos < 0.0 {
                continue;
            }
            let x = 30.0 + pos * 340.0;
            self.fill(
                x - 16.0,
                89.0,
                34.0,
                34.0,
                3.0,
                if self.state(&format!("bad{i}")) > 0.0 {
                    RED
                } else {
                    WARM
                },
            );
            self.outline(x - 16.0, 89.0, 34.0, 34.0, 3.0);
            self.fill(x - 3.0, 90.0, 7.0, 12.0, 1.0, WHITE);
        }
        let extension = 38.0 * self.opening("reject", self.on("reject"));
        self.fill(259.0, 56.0, 7.0, 21.0 + extension, 1.0, STEEL);
        self.fill(248.0, 73.0 + extension, 29.0, 7.0, 2.0, INK);
        self.text(
            79.0,
            25.0,
            format!("Boas  {:.0}", self.state("accepted")),
            14.0,
            LIVE,
        );
        self.text(
            289.0,
            25.0,
            format!("Rejeitadas  {:.0}", self.state("rejected")),
            14.0,
            RED,
        );
        self.text(
            195.0,
            211.0,
            if self.on("belt") {
                "Esteira em movimento"
            } else {
                "Esteira parada"
            },
            14.0,
            INK,
        );
    }

    fn cylinders(&self) {
        for (y, name, key, drive) in [(71.0, "A", "a", "extend_a"), (174.0, "B", "b", "extend_b")] {
            let extension = self.ease(key, self.state(key), 0.12) * 132.0;
            let x = 80.0 + extension;
            self.text(29.0, y, name, 19.0, INK);
            self.fill(52.0, y - 26.0, 190.0, 52.0, 4.0, WHITE);
            self.fill(
                57.0,
                y - 21.0,
                x - 57.0,
                42.0,
                0.0,
                if self.on(drive) { COOL } else { LIGHT },
            );
            self.fill(
                x,
                y - 21.0,
                237.0 - x,
                42.0,
                0.0,
                if self.on(drive) { LIGHT } else { COOL },
            );
            self.fill(x, y - 7.0, 157.0, 14.0, 2.0, STEEL);
            self.fill(x, y - 4.0, 155.0, 4.0, 1.0, WHITE);
            self.fill(x + 150.0, y - 16.0, 11.0, 32.0, 2.0, DEEP);
            self.fill(x - 7.0, y - 22.0, 14.0, 44.0, 1.0, INK);
            self.outline(52.0, y - 26.0, 190.0, 52.0, 4.0);
            for (pos, sensor) in [(80.0, "in"), (212.0, "out")] {
                self.fill(pos - 9.0, y - 36.0, 18.0, 13.0, 2.0, DEEP);
                self.dot(
                    pos,
                    y - 30.0,
                    4.0,
                    if self.on(&format!("{key}_{sensor}")) {
                        TEAL
                    } else {
                        STEEL
                    },
                );
            }
            self.tag(
                307.0,
                y + 32.0,
                format!("{:.0}% do curso", extension / 1.32),
            );
        }
    }

    fn traffic(&self) {
        self.fill(146.0, 0.0, 108.0, 246.0, 0.0, SUB);
        self.fill(0.0, 75.0, 400.0, 96.0, 0.0, SUB);
        for i in (4..390).step_by(24) {
            if !(130..255).contains(&i) {
                self.fill(i as f32, 121.0, 12.0, 3.0, 0.0, WHITE);
            }
        }
        for y in [9.0, 34.0, 59.0, 179.0, 204.0, 229.0] {
            self.fill(199.0, y, 3.0, 12.0, 0.0, WHITE);
        }
        for y in (81..171).step_by(11) {
            self.fill(104.0, y as f32, 30.0, 5.0, 0.0, WHITE);
        }
        for (x, y, a) in [(46.0, 38.0, "a"), (304.0, 207.0, "b")] {
            self.fill(x - 39.0, y - 17.0, 78.0, 34.0, 6.0, INK);
            for (i, (name, c)) in [("red", RED), ("yellow", WARM), ("green", TEAL)]
                .into_iter()
                .enumerate()
            {
                self.dot(
                    x - 23.0 + 23.0 * i as f32,
                    y,
                    8.5,
                    if self.on(&format!("{name}_{a}")) {
                        c
                    } else {
                        SUB
                    },
                );
            }
            self.text(x + 54.0, y, a.to_uppercase(), 14.0, INK);
        }
        let x = self.state("car_a") * 400.0;
        let y = self.state("car_b") * 246.0;
        self.fill(x - 18.0, 135.0, 36.0, 22.0, 5.0, WARM);
        self.fill(x - 6.0, 137.0, 13.0, 18.0, 3.0, INK);
        self.fill(162.0, y - 18.0, 22.0, 36.0, 5.0, TEAL);
        self.fill(164.0, y - 6.0, 18.0, 13.0, 3.0, INK);
        self.dot(
            119.0,
            67.0 + 114.0 * self.state("pedestrian"),
            7.5,
            if self.on("walk") { TEAL } else { WARM },
        );
        self.text(
            73.0,
            206.0,
            if self.on("walk") {
                "Atravesse"
            } else {
                "Aguarde"
            },
            14.0,
            if self.on("walk") { LIVE } else { RED },
        );
    }

    fn elevator(&self) {
        self.fill(132.0, 11.0, 137.0, 224.0, 6.0, DEEP);
        self.fill(145.0, 14.0, 111.0, 217.0, 0.0, STEEL);
        for i in 0..3 {
            let y = 191.0 - 70.0 * i as f32;
            self.line((52.0, y + 32.0), (348.0, y + 32.0), 4.0, INK);
            self.text(75.0, y, format!("{}º", i + 1), 18.0, INK);
            self.dot(
                104.0,
                y,
                6.0,
                if self.on(&format!("floor{}", i + 1)) {
                    LIVE
                } else {
                    LINE
                },
            );
        }
        let y = 191.0 - 70.0 * (self.state("height") - 1.0);
        let panel = 42.0 - 37.0 * self.ease("door", self.state("door"), 0.12);
        self.line((200.0, 11.0), (200.0, y - 31.0), 3.0, INK);
        self.fill(151.0, y - 32.0, 99.0, 62.0, 3.0, INK);
        self.fill(158.0, y - 26.0, 85.0, 56.0, 0.0, WHITE);
        self.fill(158.0, y - 26.0, panel, 56.0, 0.0, COOL);
        self.fill(243.0 - panel, y - 26.0, panel, 56.0, 0.0, COOL);
        self.text(
            325.0,
            117.0,
            if self.on("up") {
                "Subindo"
            } else if self.on("down") {
                "Descendo"
            } else {
                "Parado"
            },
            14.0,
            INK,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clp_plant::Fault;
    use clp_scenario::LESSONS;
    use eframe::egui::{Context, RawInput};

    #[test]
    fn mix_blends_between_the_ends() {
        assert_eq!(mix(DEEP, LIVE, 0.0), DEEP);
        assert_eq!(mix(DEEP, LIVE, 1.0), LIVE);
        let half = mix(Color::from_rgb(0, 0, 0), Color::from_rgb(200, 100, 50), 0.5);
        assert_eq!(half, Color::from_rgb(100, 50, 25));
    }

    fn render(sim: &Simulation, id: &str) -> usize {
        let ctx = Context::default();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420.0, 300.0))),
            ..Default::default()
        };
        let mut frame = ctx.run_ui(input, |ui| {
            draw(ui, id, sim);
        });
        frame.textures_delta.clear();
        frame.shapes.len()
    }

    #[test]
    fn every_fault_kind_renders_on_every_plant() -> Result<(), Box<dyn std::error::Error>> {
        for lesson in LESSONS {
            let project = lesson.project()?;
            let mut sim = Simulation::new(&project)?;
            let id = project.scenario()?.plant.clone();
            let clean = render(&sim, &id);
            let ports = sim.plant.ports().to_vec();
            for port in &ports {
                for fault in Fault::PORT_FAULTS {
                    if fault.allowed(port) {
                        sim.inject(port.name, Some(fault))?;
                        assert!(render(&sim, &id) > clean, "{id}/{} {fault:?}", port.name);
                        sim.inject(port.name, None)?;
                    }
                }
            }
            sim.inject("power", Some(Fault::PowerLoss))?;
            assert!(render(&sim, &id) > clean, "{id} blackout");
        }
        Ok(())
    }

    #[test]
    fn particles_depend_only_on_virtual_time() -> Result<(), Box<dyn std::error::Error>> {
        let lesson = LESSONS
            .iter()
            .find(|l| l.id == "tank")
            .ok_or("tank lesson missing")?;
        let project = lesson.project()?;
        let mut sim = Simulation::new(&project)?;
        let idle = render(&sim, "tank");
        sim.mode(clp_core::Mode::Run)?;
        sim.plant
            .set_control("start", clp_core::Value::Bool(true))?;
        for _ in 0..100 {
            sim.tick(false)?;
        }
        assert!(sim.plant.signal("pump").is_ok_and(|v| v.as_number() > 0.0));
        let busy = render(&sim, "tank");
        assert!(busy > idle + 20, "{busy} vs {idle}");
        assert_eq!(render(&sim, "tank"), busy);
        Ok(())
    }

    /// Run one frame of `draw` with the given pointer events and collect the touches.
    fn frame(
        ctx: &Context,
        sim: &Simulation,
        id: &str,
        time: f64,
        events: Vec<eframe::egui::Event>,
    ) -> DrawReport {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut report = DrawReport {
            touches: Vec::new(),
            hovered: None,
            inspected: None,
        };
        let mut out = ctx.run_ui(input, |ui| report = draw_linked(ui, id, sim, None));
        out.textures_delta.clear();
        report
    }

    fn click(ctx: &Context, sim: &Simulation, id: &str, at: Pos2) -> Vec<Touch> {
        click_report(ctx, sim, id, at, eframe::egui::PointerButton::Primary).touches
    }

    fn click_report(
        ctx: &Context,
        sim: &Simulation,
        id: &str,
        at: Pos2,
        button: eframe::egui::PointerButton,
    ) -> DrawReport {
        use eframe::egui::{Event, Modifiers};
        let button = |pressed| Event::PointerButton {
            pos: at,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(ctx, sim, id, 0.0, vec![Event::PointerMoved(at)]);
        frame(ctx, sim, id, 0.05, vec![button(true)]);
        frame(ctx, sim, id, 0.10, vec![button(false)])
    }

    #[test]
    fn panel_selector_latch_and_inspection() -> Result<(), Box<dyn std::error::Error>> {
        use clp_core::Value::Bool;
        let lesson = LESSONS.iter().find(|l| l.id == "panel").ok_or("panel")?;
        let mut sim = Simulation::new(&lesson.project()?)?;
        let mushroom = Pos2::new(258.0, 70.0);
        let report = click_report(
            &Context::default(),
            &sim,
            "panel",
            mushroom,
            eframe::egui::PointerButton::Secondary,
        );
        assert_eq!(report.inspected, Some("estop"));
        assert!(report.touches.is_empty());
        sim.plant.set_control("estop", Bool(false))?;
        assert_eq!(
            click(&Context::default(), &sim, "panel", mushroom),
            vec![Touch::Set("estop", Bool(true))]
        );
        for (x, manual, auto) in [
            (325.0, true, false),
            (366.0, false, true),
            (346.0, false, false),
        ] {
            for touch in click(&Context::default(), &sim, "panel", Pos2::new(x, 70.0)) {
                if let Touch::Set(port, value) = touch {
                    sim.plant.set_control(port, value)?;
                }
            }
            assert_eq!(sim.plant.controls()["sel_manual"], Bool(manual));
            assert_eq!(sim.plant.controls()["sel_auto"], Bool(auto));
        }
        Ok(())
    }

    #[test]
    fn clicking_a_drawn_button_presses_the_control() -> Result<(), Box<dyn std::error::Error>> {
        for (plant, at, expected) in [
            ("motor", Pos2::new(36.0, 18.0), Touch::Press("start")),
            ("motor", Pos2::new(90.0, 18.0), Touch::Press("stop")),
            ("elevator", Pos2::new(75.0, 121.0), Touch::Press("call2")),
            ("traffic", Pos2::new(40.0, 232.0), Touch::Press("request")),
        ] {
            let lesson = LESSONS
                .iter()
                .find(|l| l.id == plant)
                .ok_or("lesson missing")?;
            let sim = Simulation::new(&lesson.project()?)?;
            let ctx = Context::default();
            assert_eq!(click(&ctx, &sim, plant, at), vec![expected], "{plant}");
        }
        Ok(())
    }

    #[test]
    fn dragging_the_oven_slider_sets_the_reference() -> Result<(), Box<dyn std::error::Error>> {
        use eframe::egui::{Event, Modifiers, PointerButton};
        let ctx = Context::default();
        let lesson = LESSONS
            .iter()
            .find(|l| l.id == "oven")
            .ok_or("oven lesson missing")?;
        let sim = Simulation::new(&lesson.project()?)?;
        let start = Pos2::new(293.0, 102.0);
        let end = Pos2::new(323.0, 102.0);
        frame(&ctx, &sim, "oven", 0.0, vec![Event::PointerMoved(start)]);
        let press = Event::PointerButton {
            pos: start,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        };
        frame(&ctx, &sim, "oven", 0.05, vec![press]);
        let touches = frame(&ctx, &sim, "oven", 0.10, vec![Event::PointerMoved(end)]).touches;
        assert!(
            touches.iter().any(
                |t| matches!(t, Touch::Set("setpoint", clp_core::Value::Real(v)) if *v >= 235.0)
            ),
            "{touches:?}"
        );
        Ok(())
    }
}
