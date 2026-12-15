use super::*;

/// Sump with two pumps that drain it: the program has to alternate them and use the standby.
///
/// The model only sees the pump outputs. Each pump spins up in a fraction of a second, drains the
/// tank while it runs and reports "running" through a flow switch (`run1`, `run2`). The hour meter
/// of each pump (`hours1`, `hours2`, in seconds of virtual time) lives in the physical state, with their
/// difference in `gap`, so scenarios can check the wear is shared.
pub(super) struct Pumps {
    rate: f64,
    level: f64,
    spin: [f64; 2],
    hours: [f64; 2],
    overflow: bool,
}

/// Fraction of the tank that flows in per second, and that one running pump drains per second.
const INFLOW: f64 = 0.06;
const DRAIN: f64 = 0.15;
/// Time constant of a pump reaching speed, and the speed that counts as flowing.
const SPIN_TAU: f64 = 0.25;
const FLOWING: f64 = 0.9;
/// Levels at which the float switches close.
const LOW_AT: f64 = 0.2;
const HIGH_AT: f64 = 0.8;

impl Pumps {
    pub fn new(rate: f64) -> Self {
        Self {
            rate,
            level: 0.5,
            spin: [0.0; 2],
            hours: [0.0; 2],
            overflow: false,
        }
    }
}

impl Plant for Pumps {
    fn ports(&self) -> Vec<Port> {
        vec![
            control("ack"),
            sensor("low"),
            sensor("high"),
            sensor("run1"),
            sensor("run2"),
            output("pump1"),
            output("pump2"),
            output("alarm"),
        ]
    }

    fn advance(&mut self, dt_ms: u64, a: &Signals) {
        let dt = seconds(dt_ms) * self.rate;
        for (i, name) in ["pump1", "pump2"].into_iter().enumerate() {
            let target = if active(a, name) { 1.0 } else { 0.0 };
            self.spin[i] = approach(self.spin[i], target, SPIN_TAU, dt);
            if self.spin[i] > 0.5 {
                self.hours[i] += dt;
            }
        }
        let outflow: f64 = self.spin.iter().sum::<f64>() * DRAIN;
        self.level = (self.level + (INFLOW - outflow) * dt).clamp(0.0, 1.0);
        self.overflow |= self.level >= 1.0;
    }

    fn sensors(&self) -> Signals {
        signals([
            ("low", Bool(self.level >= LOW_AT)),
            ("high", Bool(self.level >= HIGH_AT)),
            ("run1", Bool(self.spin[0] >= FLOWING)),
            ("run2", Bool(self.spin[1] >= FLOWING)),
        ])
    }

    fn state(&self) -> Signals {
        signals([
            ("level", real(self.level)),
            ("hours1", real(self.hours[0])),
            ("hours2", real(self.hours[1])),
            ("gap", real((self.hours[0] - self.hours[1]).abs())),
            ("spin1", real(self.spin[0])),
            ("spin2", real(self.spin[1])),
            ("overflow", Bool(self.overflow)),
        ])
    }
}
