use super::*;
use std::collections::VecDeque;

pub(super) struct Motor {
    star_delta: bool,
    rate: f64,
    rpm: f64,
    turns: f64,
    conflict: bool,
}

impl Motor {
    pub fn new(star_delta: bool, rate: f64) -> Self {
        Self {
            star_delta,
            rate,
            rpm: 0.0,
            turns: 0.0,
            conflict: false,
        }
    }
}
impl Plant for Motor {
    fn ports(&self) -> Vec<Port> {
        let mut ports = vec![
            control("start"),
            control("stop"),
            sensor("thermal"),
            sensor("running"),
            output("main"),
        ];
        if self.star_delta {
            ports.extend([output("star"), output("delta")]);
        } else {
            ports.push(Port::new("permit", Direction::Control, Bool(true)));
        }
        ports
    }
    fn advance(&mut self, dt_ms: u64, a: &Signals) {
        let star = active(a, "star");
        let delta = active(a, "delta");
        self.conflict = star && delta;
        let target = if !active(a, "main") || self.conflict {
            0.0
        } else if !self.star_delta || delta {
            1750.0
        } else if star {
            1180.0
        } else {
            0.0
        };
        let dt = seconds(dt_ms);
        self.rpm = approach(
            self.rpm,
            target,
            if target > 0.0 {
                0.32 / self.rate
            } else {
                0.6 / self.rate
            },
            dt,
        );
        self.turns = (self.turns + self.rpm * dt / 60.0).fract();
    }
    fn sensors(&self) -> Signals {
        signals([
            ("thermal", Bool(false)),
            ("running", Bool(self.rpm > 120.0)),
        ])
    }
    fn state(&self) -> Signals {
        signals([
            ("rpm", real(self.rpm)),
            ("turns", real(self.turns)),
            ("conflict", Bool(self.conflict)),
        ])
    }
}

/// Motor behind a control panel: emergency mushroom, Manual-0-Auto selector, lamps and horn.
pub(super) struct Panel {
    rate: f64,
    rpm: f64,
    turns: f64,
}

impl Panel {
    pub fn new(rate: f64) -> Self {
        Self {
            rate,
            rpm: 0.0,
            turns: 0.0,
        }
    }
}
impl Plant for Panel {
    fn ports(&self) -> Vec<Port> {
        vec![
            control("start"),
            control("stop"),
            control("sel_manual"),
            control("sel_auto"),
            // Normally closed contact of the mushroom: true while released, false once latched down.
            Port::new("estop", Direction::Control, Bool(true)),
            sensor("thermal"),
            sensor("running"),
            output("main"),
            output("lamp_run"),
            output("lamp_fault"),
            output("lamp_manual"),
            output("horn"),
        ]
    }
    fn advance(&mut self, dt_ms: u64, a: &Signals) {
        let target = if active(a, "main") { 1750.0 } else { 0.0 };
        let dt = seconds(dt_ms);
        let tau = if target > 0.0 { 0.32 } else { 0.6 };
        self.rpm = approach(self.rpm, target, tau / self.rate, dt);
        self.turns = (self.turns + self.rpm * dt / 60.0).fract();
    }
    fn sensors(&self) -> Signals {
        signals([
            ("thermal", Bool(false)),
            ("running", Bool(self.rpm > 120.0)),
        ])
    }
    fn state(&self) -> Signals {
        signals([("rpm", real(self.rpm)), ("turns", real(self.turns))])
    }
}

struct Piece {
    pos: f64,
    bad: bool,
}
pub(super) struct Conveyor {
    rate: f64,
    travel: f64,
    next: f64,
    made: i32,
    accepted: i32,
    rejected: i32,
    pieces: VecDeque<Piece>,
}

impl Conveyor {
    pub fn new(rate: f64) -> Self {
        Self {
            rate,
            travel: 0.0,
            next: 0.0,
            made: 0,
            accepted: 0,
            rejected: 0,
            pieces: VecDeque::new(),
        }
    }
}

impl Plant for Conveyor {
    fn ports(&self) -> Vec<Port> {
        vec![
            control("start"),
            control("stop"),
            sensor("entry"),
            sensor("defective"),
            sensor("exit"),
            sensor("thermal"),
            output("belt"),
            output("reject"),
        ]
    }
    fn advance(&mut self, dt_ms: u64, a: &Signals) {
        let dx = if active(a, "belt") {
            seconds(dt_ms) * 0.30 * self.rate
        } else {
            0.0
        };
        if dx > 0.0 && self.travel >= self.next {
            self.next += 0.43;
            self.made = self.made.saturating_add(1);
            self.pieces.push_back(Piece {
                pos: 0.0,
                bad: self.made % 3 == 0,
            });
        }
        self.travel += dx;
        self.pieces.retain_mut(|piece| {
            let last = piece.pos;
            piece.pos += dx;
            if active(a, "reject") && last <= 0.71 && piece.pos >= 0.60 {
                self.rejected = self.rejected.saturating_add(1);
                return false;
            }
            if piece.pos >= 1.0 {
                self.accepted = self.accepted.saturating_add(1);
                return false;
            }
            true
        });
    }

    fn sensors(&self) -> Signals {
        signals([
            (
                "entry",
                Bool(self.pieces.iter().any(|p| (0.08..0.17).contains(&p.pos))),
            ),
            (
                "defective",
                Bool(
                    self.pieces
                        .iter()
                        .any(|p| p.bad && (0.58..0.70).contains(&p.pos)),
                ),
            ),
            (
                "exit",
                Bool(self.pieces.iter().any(|p| (0.85..0.96).contains(&p.pos))),
            ),
            ("thermal", Bool(false)),
        ])
    }

    fn state(&self) -> Signals {
        let mut state = signals([
            ("accepted", DInt(self.accepted)),
            ("rejected", DInt(self.rejected)),
            ("travel", real(self.travel)),
        ]);
        for i in 0..3 {
            let p = self.pieces.get(i);
            state.insert(format!("part{i}"), real(p.map_or(-1.0, |p| p.pos)));
            state.insert(format!("bad{i}"), Bool(p.is_some_and(|p| p.bad)));
        }
        state
    }
}

pub(super) struct Traffic {
    rate: f64,
    car_a: f64,
    car_b: f64,
    pedestrian: f64,
    conflict: bool,
}

impl Traffic {
    pub fn new(rate: f64) -> Self {
        Self {
            rate,
            car_a: 0.03,
            car_b: 0.2,
            pedestrian: 0.0,
            conflict: false,
        }
    }
}

impl Plant for Traffic {
    fn ports(&self) -> Vec<Port> {
        vec![
            control("request"),
            output("red_a"),
            output("yellow_a"),
            output("green_a"),
            output("red_b"),
            output("yellow_b"),
            output("green_b"),
            output("walk"),
        ]
    }

    fn advance(&mut self, dt_ms: u64, a: &Signals) {
        let step = seconds(dt_ms) * self.rate;
        let (ga, gb, walk) = (
            active(a, "green_a"),
            active(a, "green_b"),
            active(a, "walk"),
        );
        self.conflict = (ga && gb) || ((ga || gb) && walk);
        for (car, green) in [(&mut self.car_a, ga), (&mut self.car_b, gb)] {
            if green || *car > 0.32 {
                *car = (*car + 0.65 * step).fract();
            } else {
                *car = (*car + 0.3 * step).min(0.32);
            }
        }
        if walk {
            self.pedestrian = (self.pedestrian + step * 0.6).min(1.0);
        } else {
            self.pedestrian = 0.0;
        }
    }
    fn sensors(&self) -> Signals {
        Signals::new()
    }
    fn state(&self) -> Signals {
        signals([
            ("car_a", real(self.car_a)),
            ("car_b", real(self.car_b)),
            ("pedestrian", real(self.pedestrian)),
            ("conflict", Bool(self.conflict)),
        ])
    }
}

pub(super) struct Cylinders {
    rate: f64,
    a: f64,
    b: f64,
}
impl Cylinders {
    pub fn new(rate: f64) -> Self {
        Self {
            rate,
            a: 0.0,
            b: 0.0,
        }
    }
}
impl Plant for Cylinders {
    fn ports(&self) -> Vec<Port> {
        vec![
            control("start"),
            sensor("a_in"),
            sensor("a_out"),
            sensor("b_in"),
            sensor("b_out"),
            output("extend_a"),
            output("extend_b"),
        ]
    }
    fn advance(&mut self, dt_ms: u64, a: &Signals) {
        let dx = seconds(dt_ms) * self.rate;
        for (pos, cmd, rate) in [
            (&mut self.a, "extend_a", 1.25),
            (&mut self.b, "extend_b", 1.0),
        ] {
            let direction = if active(a, cmd) { 1.0 } else { -1.0 };
            *pos = (*pos + direction * dx * rate).clamp(0.0, 1.0);
        }
    }
    fn sensors(&self) -> Signals {
        signals([
            ("a_in", Bool(self.a <= 0.0)),
            ("a_out", Bool(self.a >= 1.0)),
            ("b_in", Bool(self.b <= 0.0)),
            ("b_out", Bool(self.b >= 1.0)),
        ])
    }
    fn state(&self) -> Signals {
        signals([("a", real(self.a)), ("b", real(self.b))])
    }
}

pub(super) struct Elevator {
    rate: f64,
    height: f64,
    door: f64,
    conflict: bool,
}
impl Elevator {
    pub fn new(rate: f64) -> Self {
        Self {
            rate,
            height: 1.0,
            door: 0.0,
            conflict: false,
        }
    }
}
impl Plant for Elevator {
    fn ports(&self) -> Vec<Port> {
        vec![
            control("call1"),
            control("call2"),
            control("call3"),
            sensor("floor1"),
            sensor("floor2"),
            sensor("floor3"),
            measurement("position", 1.0, 3.0, "º andar"),
            output("up"),
            output("down"),
            output("open"),
        ]
    }
    fn advance(&mut self, dt_ms: u64, a: &Signals) {
        let (up, down, open) = (active(a, "up"), active(a, "down"), active(a, "open"));
        self.conflict = (up && down) || ((up || down) && open);
        let dt = seconds(dt_ms);
        self.door = (self.door + if open { dt * 2.0 } else { -dt * 2.0 }).clamp(0.0, 1.0);
        if self.door == 0.0 && !self.conflict {
            self.height = (self.height
                + (i32::from(up) - i32::from(down)) as f64 * 0.65 * self.rate * dt)
                .clamp(1.0, 3.0);
        }
    }
    fn sensors(&self) -> Signals {
        let at = |floor: f64| Bool((self.height - floor).abs() <= 0.025);
        signals([
            ("floor1", at(1.0)),
            ("floor2", at(2.0)),
            ("floor3", at(3.0)),
            ("position", real(self.height)),
        ])
    }
    fn state(&self) -> Signals {
        signals([
            ("height", real(self.height)),
            ("door", real(self.door)),
            ("conflict", Bool(self.conflict)),
        ])
    }
}
