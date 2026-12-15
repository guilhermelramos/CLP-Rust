//! Bottle filling line: tank and nozzle over a belt, bottles that fill, sensors and batch lamp.
use super::*;

const BELT_X: f32 = 20.0;
const BELT_W: f32 = 360.0;
const BELT_Y: f32 = 160.0;
const BOTTLE_H: f32 = 58.0;
const BOTTLE_W: f32 = 30.0;
const SLOTS: usize = 6;

impl Scene<'_> {
    pub(super) fn filling(&self) {
        let nozzle_x = BELT_X + BELT_W * 0.5;
        self.fill(0.0, BELT_Y + 14.0, 400.0, 72.0, 0.0, PALE);
        self.belt();
        self.supply(nozzle_x);
        for i in 0..SLOTS {
            let x = self.state(&format!("x{i}"));
            if x >= 0.0 {
                self.bottle(BELT_X + x * BELT_W, self.state(&format!("fill{i}")));
            }
        }
        self.sensors(nozzle_x);
        self.batch_lamp();
        let packed = self.state("packed").round();
        self.text(80.0, 30.0, format!("Garrafas prontas: {packed}"), 12.0, INK);
    }

    fn belt(&self) {
        self.fill(BELT_X, BELT_Y, BELT_W, 12.0, 4.0, INK);
        self.fill(BELT_X, BELT_Y, BELT_W, 4.0, 2.0, STEEL);
        for i in 0..18 {
            self.dot(BELT_X + 10.0 + i as f32 * 20.0, BELT_Y + 18.0, 4.0, STEEL);
        }
    }

    /// Supply tank, valve and nozzle; the stream shows only while the valve is open.
    fn supply(&self, x: f32) {
        let open = self.opening("valve", self.on("valve"));
        self.fill(x - 34.0, 10.0, 68.0, 36.0, 4.0, mix(COOL, WHITE, 0.45));
        self.outline(x - 34.0, 10.0, 68.0, 36.0, 4.0);
        self.pipe(&[(x, 46.0), (x, 74.0)], self.on("valve"));
        self.valve(x, 62.0, open);
        self.fill(x - 6.0, 74.0, 12.0, 12.0, 2.0, INK);
        if self.on("valve") {
            self.line((x, 86.0), (x, BELT_Y - 2.0), 3.0, COOL);
        }
    }

    fn bottle(&self, cx: f32, fill: f32) {
        let top = BELT_Y - BOTTLE_H;
        let neck = BOTTLE_W * 0.34;
        self.fill(
            cx - BOTTLE_W * 0.5,
            top + 12.0,
            BOTTLE_W,
            BOTTLE_H - 12.0,
            5.0,
            mix(LINE, WHITE, 0.5),
        );
        self.fill(cx - neck * 0.5, top, neck, 16.0, 2.0, mix(LINE, WHITE, 0.5));
        let level = (BOTTLE_H - 14.0) * fill.clamp(0.0, 1.0);
        if level > 0.5 {
            self.fill(
                cx - BOTTLE_W * 0.5 + 2.0,
                BELT_Y - 2.0 - level,
                BOTTLE_W - 4.0,
                level,
                3.0,
                COOL,
            );
        }
        self.outline(
            cx - BOTTLE_W * 0.5,
            top + 12.0,
            BOTTLE_W,
            BOTTLE_H - 12.0,
            5.0,
        );
    }

    /// Photocell on the nozzle line and the bottle level probe, lit while the PLC reads them.
    fn sensors(&self, x: f32) {
        for (port, y, label) in [
            ("present", BELT_Y - 14.0, "Presença"),
            ("filled", BELT_Y - 34.0, "Cheia"),
        ] {
            self.dot(x + 44.0, y, 5.0, INK);
            self.dot(x + 44.0, y, 3.6, if self.on(port) { LIVE } else { LINE });
            self.text(x + 78.0, y, label, 9.0, SUB);
        }
    }

    fn batch_lamp(&self) {
        let on = self.on("batch");
        self.dot(360.0, 40.0, 11.0, INK);
        self.dot(
            360.0,
            40.0,
            9.0,
            if on { LIVE } else { mix(LIVE, PALE, 0.8) },
        );
        self.text(360.0, 60.0, "Lote", 9.5, SUB);
    }
}
