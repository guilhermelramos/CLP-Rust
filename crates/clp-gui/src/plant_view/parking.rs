//! Parking lot: two barriers on the road, presence loops, a row of spaces and the FULL sign.
use super::*;

const GROUND: f32 = 190.0;
const ENTRY_POST: f32 = 100.0;
const EXIT_POST: f32 = 330.0;
const ARM_LEN: f32 = 48.0;
const SPACES: usize = 4;

impl Scene<'_> {
    pub(super) fn parking(&self) {
        let cars = self.state("cars").round().max(0.0) as usize;
        self.fill(0.0, GROUND, 400.0, 56.0, 0.0, PALE);
        self.line((0.0, GROUND), (400.0, GROUND), 2.0, LINE);
        self.spaces(cars);
        self.loops();
        self.barrier(ENTRY_POST, self.state("entry_arm"), "Entrada");
        self.barrier(EXIT_POST, self.state("exit_arm"), "Saída");
        if self.on("entry_wait") {
            self.sedan(0.0, COOL);
        } else if self.on("entry_loop") {
            self.sedan(self.state("entry_progress") * 150.0, COOL);
        }
        if self.on("exit_wait") {
            self.sedan(230.0, WARM);
        } else if self.on("exit_loop") {
            self.sedan(230.0 + self.state("exit_progress") * 170.0, WARM);
        }
        self.sign(cars);
    }

    /// Four marked spaces; each occupied one shows a parked car.
    fn spaces(&self, cars: usize) {
        for i in 0..SPACES {
            let x = 128.0 + i as f32 * 36.0;
            self.fill(x, 112.0, 32.0, 52.0, 2.0, mix(LINE, WHITE, 0.4));
            self.outline(x, 112.0, 32.0, 52.0, 2.0);
            if i < cars {
                self.fill(x + 5.0, 118.0, 22.0, 40.0, 5.0, COOL);
                self.fill(x + 8.0, 126.0, 16.0, 12.0, 3.0, mix(COOL, WHITE, 0.4));
            }
            self.text(x + 16.0, 174.0, i + 1, 10.0, SUB);
        }
    }

    /// Induction loops buried in the road: lit while the PLC reads a car over them.
    fn loops(&self) {
        let marks = [
            ("entry_wait", 12.0),
            ("entry_loop", ENTRY_POST - 12.0),
            ("exit_wait", 258.0),
            ("exit_loop", EXIT_POST - 12.0),
        ];
        for (port, x) in marks {
            let c = if self.on(port) { LIVE } else { LINE };
            self.fill(x, 206.0, 28.0, 8.0, 2.0, c);
        }
    }

    /// Barrier post with an arm that swings up from lying across the lane.
    fn barrier(&self, x: f32, raised: f32, label: &str) {
        let angle = raised.clamp(0.0, 1.0) * 1.35;
        let end = (x - ARM_LEN * angle.cos(), 158.0 - ARM_LEN * angle.sin());
        self.fill(x - 6.0, 150.0, 12.0, 40.0, 2.0, INK);
        self.line((x, 158.0), end, 4.0, if raised > 0.5 { LIVE } else { RED });
        self.dot(x, 158.0, 4.0, STEEL);
        self.text(x, 229.0, label, 10.0, SUB);
    }

    fn sedan(&self, x: f32, color: Color) {
        self.fill(x, 164.0, 52.0, 22.0, 6.0, color);
        self.fill(x + 12.0, 152.0, 28.0, 14.0, 5.0, mix(color, WHITE, 0.35));
        for wheel in [x + 12.0, x + 40.0] {
            self.dot(wheel, 188.0, 7.0, INK);
            self.dot(wheel, 188.0, 3.0, LIGHT);
        }
    }

    /// FULL sign driven by the PLC output, plus the free-space count the model really has.
    fn sign(&self, cars: usize) {
        let full = self.on("full_sign");
        let fill = if full { RED } else { mix(LINE, WHITE, 0.4) };
        self.fill(150.0, 40.0, 100.0, 26.0, 4.0, fill);
        self.text(200.0, 53.0, "LOTADO", 13.0, if full { WHITE } else { SUB });
        let free = SPACES.saturating_sub(cars);
        self.text(200.0, 82.0, format!("Vagas livres: {free}"), 12.0, INK);
    }
}
