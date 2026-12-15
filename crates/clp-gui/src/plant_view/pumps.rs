//! Sump drained by two pumps: float switches, flow switches, hour meters and the alarm lamp.
use super::*;

const TANK_X: f32 = 130.0;
const TANK_W: f32 = 100.0;
const TOP: f32 = 70.0;
const BOTTOM: f32 = 190.0;
const PUMPS: [(&str, f32); 2] = [("1", 170.0), ("2", 90.0)];

impl Scene<'_> {
    pub(super) fn pumps(&self) {
        self.fill(0.0, 200.0, 400.0, 46.0, 0.0, PALE);
        self.line((0.0, 200.0), (400.0, 200.0), 2.0, LINE);
        self.sump();
        self.pipe(&[(20.0, 40.0), (180.0, 40.0), (180.0, 74.0)], true);
        for (i, (name, y)) in PUMPS.into_iter().enumerate() {
            self.pump(i + 1, name, y);
        }
        self.pipe(
            &[(372.0, 170.0), (372.0, 90.0), (398.0, 90.0)],
            self.on("pump1") || self.on("pump2"),
        );
        self.alarm_lamp();
    }

    /// Tank with the water level and the two float switches that close at 20 % and 80 %.
    fn sump(&self) {
        let level = self.ease("level", self.state("level"), 0.1);
        let h = BOTTOM - TOP;
        let top = BOTTOM - level * h;
        self.fill(TANK_X, TOP, TANK_W, h, 3.0, mix(LINE, WHITE, 0.5));
        self.fill(TANK_X, top, TANK_W, BOTTOM - top, 3.0, COOL);
        self.line(
            (TANK_X, top),
            (TANK_X + TANK_W, top),
            2.0,
            mix(COOL, WHITE, 0.5),
        );
        self.outline(TANK_X, TOP, TANK_W, h, 3.0);
        for (port, at, label) in [("high", 0.8, "ALTO"), ("low", 0.2, "BAIXO")] {
            let y = BOTTOM - at * h;
            self.dot(TANK_X, y, 6.0, INK);
            self.dot(TANK_X, y, 4.4, if self.on(port) { LIVE } else { LINE });
            self.text(TANK_X - 26.0, y, label, 9.0, SUB);
        }
    }

    fn pump(&self, number: usize, name: &str, y: f32) {
        let key = format!("pump{name}");
        let spin = self.state(&format!("spin{name}"));
        let hours = self.state(&format!("hours{name}"));
        self.pipe(&[(TANK_X + TANK_W, y), (272.0, y)], self.on(&key));
        self.pipe(&[(308.0, y), (372.0, y)], self.on(&key));
        self.rotor(290.0, y, 18.0, self.time() * 14.0 * spin);
        let running = self.on(&format!("run{name}"));
        self.dot(290.0, y - 28.0, 4.0, if running { LIVE } else { LINE });
        self.text(290.0, y + 31.0, format!("Bomba {number}"), 10.0, INK);
        self.text(290.0, y + 42.0, format!("{hours:.0} s ligada"), 9.0, SUB);
    }

    fn alarm_lamp(&self) {
        let lit = self.on("alarm") && (self.time() * 2.0).fract() < 0.5;
        if lit {
            self.dot(366.0, 30.0, 14.0, mix(RED, PALE, 0.6));
        }
        self.dot(366.0, 30.0, 8.0, INK);
        self.dot(
            366.0,
            30.0,
            6.2,
            if lit { RED } else { mix(RED, PALE, 0.75) },
        );
        self.text(366.0, 46.0, "Falha", 9.0, SUB);
    }
}
