use super::*;

/// Parking lot with an entry and an exit barrier and a fixed number of spaces.
///
/// Cars arrive and leave on a fixed virtual-time schedule, so the program only has to react to
/// the presence sensors. `cars` is the real occupancy; `overflow` latches if a car enters a full lot.
pub(super) struct Parking {
    rate: f64,
    cars: u32,
    entry_arm: f64,
    exit_arm: f64,
    entry_wait: bool,
    exit_wait: bool,
    entry_cross: Option<f64>,
    exit_cross: Option<f64>,
    since_arrival: f64,
    since_leave: f64,
    overflow: bool,
}

/// Real number of spaces in the lot.
const CAPACITY: u32 = 4;
/// Seconds between arrivals at the entry and between departures at the exit.
const ARRIVE_S: f64 = 2.0;
const LEAVE_S: f64 = 14.0;
/// Seconds the barrier arm needs to rise and a car needs to cross it.
const ARM_S: f64 = 1.0;
const CROSS_S: f64 = 1.5;
/// A raised arm is at least this far up.
const UP: f64 = 0.95;

impl Parking {
    pub fn new(rate: f64) -> Self {
        Self {
            rate,
            cars: 0,
            entry_arm: 0.0,
            exit_arm: 0.0,
            entry_wait: false,
            exit_wait: false,
            entry_cross: None,
            exit_cross: None,
            since_arrival: 0.0,
            since_leave: 0.0,
            overflow: false,
        }
    }
}

fn arm(position: f64, raised: bool, dt: f64) -> f64 {
    let step = dt / ARM_S;
    if raised {
        (position + step).min(1.0)
    } else {
        (position - step).max(0.0)
    }
}

/// Move a car through a barrier; true when it has fully crossed.
fn cross(progress: &mut Option<f64>, dt: f64) -> bool {
    let Some(p) = progress else {
        return false;
    };
    *p += dt / CROSS_S;
    let done = *p >= 1.0;
    if done {
        *progress = None;
    }
    done
}

impl Plant for Parking {
    fn ports(&self) -> Vec<Port> {
        vec![
            sensor("entry_wait"),
            sensor("entry_loop"),
            sensor("exit_wait"),
            sensor("exit_loop"),
            output("entry_arm"),
            output("exit_arm"),
            output("full_sign"),
        ]
    }

    fn advance(&mut self, dt_ms: u64, a: &Signals) {
        let dt = seconds(dt_ms) * self.rate;
        self.entry_arm = arm(self.entry_arm, active(a, "entry_arm"), dt);
        self.exit_arm = arm(self.exit_arm, active(a, "exit_arm"), dt);
        self.since_arrival += dt;
        self.since_leave += dt;

        if !self.entry_wait && self.entry_cross.is_none() && self.since_arrival >= ARRIVE_S {
            self.entry_wait = true;
        }
        if self.entry_wait && self.entry_arm >= UP {
            self.entry_wait = false;
            self.entry_cross = Some(0.0);
            self.since_arrival = 0.0;
        }
        if cross(&mut self.entry_cross, dt) {
            self.cars += 1;
            self.overflow |= self.cars > CAPACITY;
        }

        if !self.exit_wait
            && self.exit_cross.is_none()
            && self.cars > 0
            && self.since_leave >= LEAVE_S
        {
            self.exit_wait = true;
        }
        if self.exit_wait && self.exit_arm >= UP {
            self.exit_wait = false;
            self.exit_cross = Some(0.0);
            self.since_leave = 0.0;
        }
        if cross(&mut self.exit_cross, dt) {
            self.cars = self.cars.saturating_sub(1);
        }
    }

    fn sensors(&self) -> Signals {
        signals([
            ("entry_wait", Bool(self.entry_wait)),
            ("entry_loop", Bool(self.entry_cross.is_some())),
            ("exit_wait", Bool(self.exit_wait)),
            ("exit_loop", Bool(self.exit_cross.is_some())),
        ])
    }

    fn state(&self) -> Signals {
        signals([
            ("cars", Value::DInt(self.cars as i32)),
            (
                "free",
                Value::DInt(CAPACITY.saturating_sub(self.cars) as i32),
            ),
            ("overflow", Bool(self.overflow)),
            ("entry_arm", real(self.entry_arm)),
            ("exit_arm", real(self.exit_arm)),
            ("entry_progress", real(self.entry_cross.unwrap_or(0.0))),
            ("exit_progress", real(self.exit_cross.unwrap_or(0.0))),
        ])
    }
}
