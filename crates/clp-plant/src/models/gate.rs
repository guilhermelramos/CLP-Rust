use super::*;

/// Sliding gate: a leaf on a rail, two limit switches, a warning lamp and a car that may block the beam.
///
/// The car is a command (`car`) read straight by the program as the photocell, so the model only
/// sees the actuators. `strain` grows while a motor keeps pushing a leaf that already reached its end.
pub(super) struct Gate {
    rate: f64,
    position: f64,
    strain: f64,
    conflict: bool,
}

/// Seconds the leaf needs to cover the whole rail at nominal speed.
const TRAVEL_S: f64 = 6.0;

impl Gate {
    pub fn new(rate: f64) -> Self {
        Self {
            rate,
            position: 0.0,
            strain: 0.0,
            conflict: false,
        }
    }
}

impl Plant for Gate {
    fn ports(&self) -> Vec<Port> {
        vec![
            control("remote"),
            control("car"),
            sensor("closed"),
            sensor("opened"),
            output("opening"),
            output("closing"),
            output("lamp"),
        ]
    }

    fn advance(&mut self, dt_ms: u64, a: &Signals) {
        let dt = seconds(dt_ms) * self.rate;
        let (opening, closing) = (active(a, "opening"), active(a, "closing"));
        self.conflict = opening && closing;
        if self.conflict || !(opening || closing) {
            return;
        }
        let direction = if opening { 1.0 } else { -1.0 };
        let next = (self.position + direction * dt / TRAVEL_S).clamp(0.0, 1.0);
        if next == self.position {
            self.strain += dt;
        } else {
            self.strain = 0.0;
        }
        self.position = next;
    }

    fn sensors(&self) -> Signals {
        signals([
            ("closed", Bool(self.position <= 0.0)),
            ("opened", Bool(self.position >= 1.0)),
        ])
    }

    fn state(&self) -> Signals {
        signals([
            ("position", real(self.position)),
            ("strain", real(self.strain)),
            ("conflict", Bool(self.conflict)),
        ])
    }
}
