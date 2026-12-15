//! Sliding gate: leaf on a rail, limit switches, photocell beam, car and flashing lamp.
use super::*;

const POST_X: f32 = 332.0;
const HOUSING_X: f32 = 158.0;
const LEAF_W: f32 = 158.0;
const GROUND: f32 = 190.0;

impl Scene<'_> {
    pub(super) fn gate(&self) {
        let position = self.ease("leaf", self.state("position"), 0.1);
        let car = self.sim.plant.controls().get("car") == Some(&clp_core::Value::Bool(true));
        let moving = self.on("opening") || self.on("closing");
        self.fill(0.0, GROUND, 400.0, 56.0, 0.0, PALE);
        self.line((0.0, GROUND), (400.0, GROUND), 2.0, LINE);
        // Fence the leaf slides in front of when open.
        for x in (20..150).step_by(14) {
            self.fill(x as f32, 142.0, 6.0, 48.0, 1.0, LIGHT);
        }
        self.fill(14.0, 150.0, 140.0, 5.0, 1.0, STEEL);
        self.fill(14.0, 176.0, 140.0, 5.0, 1.0, STEEL);
        self.rail();
        self.car(car);
        self.leaf(position, moving);
        self.housing();
        self.beam(car);
        self.post();
        self.lamp_head(self.on("lamp"));
        self.status_text(position);
    }

    fn rail(&self) {
        self.fill(14.0, GROUND - 4.0, POST_X - 14.0, 4.0, 1.0, INK);
    }

    fn leaf(&self, position: f32, moving: bool) {
        let x0 = HOUSING_X + 16.0 - position * LEAF_W;
        let body = if moving { mix(DEEP, WARM, 0.25) } else { DEEP };
        self.fill(x0, 126.0, LEAF_W, 5.0, 1.0, body);
        self.fill(x0, 176.0, LEAF_W, 5.0, 1.0, body);
        for i in 0..=10 {
            let x = x0 + 2.0 + i as f32 * (LEAF_W - 8.0) / 10.0;
            self.fill(x, 126.0, 4.0, 55.0, 1.0, mix(body, LIGHT, 0.25));
        }
        self.fill(x0, 181.0, 14.0, 5.0, 1.0, INK);
        self.fill(x0 + LEAF_W - 14.0, 181.0, 14.0, 5.0, 1.0, INK);
    }

    fn housing(&self) {
        self.fill(HOUSING_X, 112.0, 16.0, 78.0, 3.0, INK);
        self.fill(HOUSING_X + 3.0, 116.0, 10.0, 28.0, 2.0, STEEL);
        self.dot(
            HOUSING_X + 8.0,
            156.0,
            4.0,
            if self.on("opened") { LIVE } else { LINE },
        );
        self.text(HOUSING_X + 8.0, 104.0, "FC aberto", 9.5, SUB);
    }

    fn post(&self) {
        self.fill(POST_X, 112.0, 16.0, 78.0, 3.0, INK);
        self.dot(
            POST_X + 8.0,
            156.0,
            4.0,
            if self.on("closed") { LIVE } else { LINE },
        );
        self.text(POST_X + 8.0, 104.0, "FC fechado", 9.5, SUB);
    }

    /// Photocell beam: green and whole while the PLC reads it clear, red and cut by the car.
    fn beam(&self, car: bool) {
        let blocked = self.on("car");
        self.fill(HOUSING_X + 16.0, 166.0, 5.0, 10.0, 1.0, DEEP);
        self.fill(POST_X - 5.0, 166.0, 5.0, 10.0, 1.0, DEEP);
        let color = if blocked { RED } else { LIVE };
        let end = if car { 240.0 } else { POST_X - 6.0 };
        self.line((HOUSING_X + 22.0, 171.0), (end, 171.0), 1.6, color);
        if blocked {
            self.text(272.0, 136.0, "feixe cortado", 10.0, RED);
        }
    }

    fn car(&self, here: bool) {
        if !here {
            return;
        }
        self.fill(214.0, 160.0, 96.0, 24.0, 6.0, COOL);
        self.fill(232.0, 148.0, 52.0, 18.0, 5.0, mix(COOL, WHITE, 0.35));
        for x in [234.0, 290.0] {
            self.dot(x, 186.0, 8.0, INK);
            self.dot(x, 186.0, 3.5, LIGHT);
        }
    }

    /// Warning lamp that flashes at 2 Hz from the virtual clock while it is on.
    fn lamp_head(&self, on: bool) {
        let (x, y) = (POST_X + 8.0, 82.0);
        let lit = on && (self.time() * 2.0).fract() < 0.5;
        if lit {
            self.dot(x, y, 14.0, mix(WARM, PALE, 0.65));
        }
        self.dot(x, y, 8.0, INK);
        self.dot(x, y, 6.2, if lit { WARM } else { mix(WARM, PALE, 0.75) });
    }

    fn status_text(&self, position: f32) {
        let text = if self.on("opening") {
            "Abrindo"
        } else if self.on("closing") {
            "Fechando"
        } else if position >= 0.99 {
            "Aberto"
        } else if position <= 0.01 {
            "Fechado"
        } else {
            "Parado no meio"
        };
        self.text(90.0, 34.0, text, 16.0, INK);
        self.text(90.0, 54.0, format!("{:.0}%", position * 100.0), 12.0, SUB);
    }
}
