use super::*;

/// Bottle filling line: a belt carries bottles under a nozzle with a presence sensor.
///
/// The model only sees `belt`, `valve` and `batch`. Bottles enter at one end at a fixed spacing
/// along the belt (so nothing spawns while the belt is stopped), the valve fills the one under
/// the nozzle and `filled` closes when it is full. `spill` latches if the valve opens with no
/// bottle there and `overflow` if a bottle gets more than it holds.
pub(super) struct Filling {
    rate: f64,
    bottles: Vec<Bottle>,
    until_next: f64,
    packed: u32,
    empty: u32,
    spill: bool,
    overflow: bool,
}

struct Bottle {
    x: f64,
    fill: f64,
}

/// Belt speed in belt lengths per second and distance between bottles.
const SPEED: f64 = 0.2;
const SPACING: f64 = 0.25;
/// The nozzle is at 0.5 and reaches this far to each side.
const NOZZLE: f64 = 0.5;
const REACH: f64 = 0.04;
/// Fraction of a bottle that the valve fills per second, and when it counts as full.
const FLOW: f64 = 0.25;
const FULL: f64 = 0.95;
/// Bottles that fit on the belt at once, and so how many the state can describe.
const SLOTS: usize = 6;

impl Filling {
    pub fn new(rate: f64) -> Self {
        Self {
            rate,
            bottles: vec![Bottle { x: 0.0, fill: 0.0 }],
            until_next: SPACING,
            packed: 0,
            empty: 0,
            spill: false,
            overflow: false,
        }
    }

    fn under_nozzle(&mut self) -> Option<&mut Bottle> {
        self.bottles
            .iter_mut()
            .find(|b| (b.x - NOZZLE).abs() <= REACH)
    }
}

impl Plant for Filling {
    fn ports(&self) -> Vec<Port> {
        vec![
            control("start"),
            control("stop"),
            sensor("present"),
            sensor("filled"),
            output("belt"),
            output("valve"),
            output("batch"),
        ]
    }

    fn advance(&mut self, dt_ms: u64, a: &Signals) {
        let dt = seconds(dt_ms) * self.rate;
        if active(a, "valve") {
            match self.under_nozzle() {
                Some(bottle) => {
                    bottle.fill += FLOW * dt;
                    if bottle.fill > 1.0 {
                        bottle.fill = 1.0;
                        self.overflow = true;
                    }
                }
                None => self.spill = true,
            }
        }
        if active(a, "belt") {
            let step = SPEED * dt;
            for bottle in &mut self.bottles {
                bottle.x += step;
            }
            self.until_next -= step;
            if self.until_next <= 0.0 {
                self.bottles.push(Bottle { x: 0.0, fill: 0.0 });
                self.until_next += SPACING;
            }
            let (gone, kept): (Vec<_>, Vec<_>) = self.bottles.drain(..).partition(|b| b.x > 1.0);
            self.bottles = kept;
            for bottle in gone {
                if bottle.fill >= FULL {
                    self.packed += 1;
                } else {
                    self.empty += 1;
                }
            }
        }
    }

    fn sensors(&self) -> Signals {
        let near = |b: &&Bottle| (b.x - NOZZLE).abs() <= REACH;
        let here = self.bottles.iter().find(near);
        signals([
            ("present", Bool(here.is_some())),
            ("filled", Bool(here.is_some_and(|b| b.fill >= FULL))),
        ])
    }

    fn state(&self) -> Signals {
        let mut state = signals([
            ("packed", DInt(self.packed as i32)),
            ("empty", DInt(self.empty as i32)),
            ("spill", Bool(self.spill)),
            ("overflow", Bool(self.overflow)),
            ("bottles", DInt(self.bottles.len() as i32)),
        ]);
        // Fixed slots keep the trace columns the same on every row; -1 marks an empty slot.
        for i in 0..SLOTS {
            let bottle = self.bottles.get(i);
            state.insert(format!("x{i}"), real(bottle.map_or(-1.0, |b| b.x)));
            state.insert(format!("fill{i}"), real(bottle.map_or(0.0, |b| b.fill)));
        }
        state
    }
}
