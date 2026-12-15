//! Control panel drawing: mushroom emergency stop with latch, Manual-0-Auto selector, lamps and horn.
use super::*;

/// Panel plate, in scene units: x, y, width, height.
const PLATE: (f32, f32, f32, f32) = (214.0, 16.0, 178.0, 214.0);

impl Scene<'_> {
    /// Value of a pushbutton or switch as the student left it.
    fn held_control(&self, key: &str) -> bool {
        self.sim.plant.controls().get(key) == Some(&clp_core::Value::Bool(true))
    }

    pub(super) fn panel(&self) {
        self.panel_motor();
        let (x, y, w, h) = PLATE;
        self.fill(x - 3.0, y - 3.0, w + 6.0, h + 6.0, 12.0, INK);
        self.fill(x, y, w, h, 10.0, STEEL);
        self.fill(x + 4.0, y + 4.0, w - 8.0, h - 8.0, 8.0, PALE);
        self.mushroom(258.0, 70.0);
        self.selector(346.0, 70.0);
        self.push_button(258.0, 152.0, "start", LIVE);
        self.push_button(302.0, 152.0, "stop", RED);
        self.horn(360.0, 152.0);
        for (i, (key, color)) in [
            ("lamp_run", LIVE),
            ("lamp_manual", AMBER),
            ("lamp_fault", RED),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 258.0 + i as f32 * 44.0;
            self.lamp(x, 204.0, color, self.on(key));
        }
    }

    fn panel_motor(&self) {
        let on = self.on("main");
        let color = if on { LIVE } else { DEEP };
        for x in [34.0, 112.0] {
            self.fill(x, 150.0, 20.0, 12.0, 2.0, INK);
        }
        self.fill(20.0, 70.0, 124.0, 84.0, 14.0, color);
        self.fill(30.0, 74.0, 104.0, 76.0, 10.0, COOL);
        for x in (40..126).step_by(12) {
            self.fill(x as f32, 79.0, 5.0, 66.0, 2.0, color);
        }
        self.fill(52.0, 98.0, 60.0, 28.0, 4.0, WHITE);
        self.text(82.0, 112.0, "M  3~", 16.0, INK);
        self.fill(144.0, 106.0, 26.0, 10.0, 2.0, STEEL);
        self.dot(188.0, 111.0, 27.0, INK);
        self.dot(188.0, 111.0, 23.0, LIGHT);
        self.rotor(188.0, 111.0, 20.0, self.state("turns") * TAU);
        self.text(
            100.0,
            40.0,
            format!("{:.0} rpm", self.state("rpm")),
            17.0,
            INK,
        );
        // Feeder cable: lit while the contactor is closed.
        let wire = if on { WARM } else { LINE };
        self.line((82.0, 160.0), (82.0, 204.0), 4.0, INK);
        self.line((82.0, 204.0), (214.0, 204.0), 4.0, INK);
        self.line((82.0, 160.0), (82.0, 204.0), 2.0, wire);
        self.line((82.0, 204.0), (214.0, 204.0), 2.0, wire);
    }

    /// Red mushroom head. Latched down while the NC contact is open; clicking again twists it free.
    fn mushroom(&self, x: f32, y: f32) {
        let k = self.ease(
            "estop",
            if self.held_control("estop") { 0.0 } else { 1.0 },
            0.14,
        );
        self.dot(x, y, 29.0, INK);
        self.dot(x, y, 27.0, WARM);
        self.dot(x, y, 20.0, INK);
        let drop = 3.5 * k;
        let head = mix(RED, Color::from_rgb(110, 20, 34), k);
        self.dot(x, y + drop + 1.5, 17.5 - 1.5 * k, INK);
        self.dot(x, y + drop, 16.0 - 1.5 * k, head);
        self.dot(
            x - 5.0,
            y + drop - 6.0,
            4.0 * (1.0 - 0.5 * k),
            mix(head, WHITE, 0.45),
        );
        self.text(x, y + 38.0, "EMERG.", 9.5, INK);
    }

    /// Three-position selector, Manual (left), 0 (centre) and Auto (right).
    fn selector(&self, x: f32, y: f32) {
        let manual = self.held_control("sel_manual");
        let auto = self.held_control("sel_auto");
        let target = match (manual, auto) {
            (true, false) => -1.0,
            (false, true) => 1.0,
            _ => 0.0,
        };
        let angle = self.ease("selector", target, 0.14) * 0.85;
        self.dot(x, y, 27.0, INK);
        self.dot(x, y, 24.0, STEEL);
        for (dx, name) in [(-28.0, "M"), (0.0, "0"), (28.0, "A")] {
            self.text(x + dx, y + 38.0, name, 9.5, INK);
        }
        for step in [-1.0_f32, 0.0, 1.0] {
            let a = step * 0.85;
            self.line(
                (x + a.sin() * 21.0, y - a.cos() * 21.0),
                (x + a.sin() * 26.0, y - a.cos() * 26.0),
                2.4,
                if step == target { LIVE } else { SUB },
            );
        }
        let tip = (x + angle.sin() * 18.0, y - angle.cos() * 18.0);
        let tail = (x - angle.sin() * 8.0, y + angle.cos() * 8.0);
        self.line(tail, tip, 11.0, INK);
        self.line(tail, tip, 8.0, LIGHT);
        self.dot(x, y, 7.0, INK);
        self.dot(x, y, 4.5, WHITE);
    }

    fn push_button(&self, x: f32, y: f32, key: &str, color: Color) {
        let down = self.held_control(key);
        self.dot(x, y, 17.0, INK);
        self.dot(x, y, 14.0, if down { mix(color, INK, 0.4) } else { color });
        if !down {
            self.dot(x - 4.0, y - 5.0, 3.5, mix(color, WHITE, 0.5));
        }
    }

    fn lamp(&self, x: f32, y: f32, color: Color, lit: bool) {
        if lit {
            self.dot(x, y, 14.0, mix(color, PALE, 0.7));
        }
        self.dot(x, y, 10.5, INK);
        self.dot(x, y, 8.5, if lit { color } else { mix(color, PALE, 0.8) });
        if lit {
            self.dot(x - 2.5, y - 3.0, 2.4, mix(color, WHITE, 0.6));
        }
    }

    /// Horn with sound waves that travel with the virtual clock.
    fn horn(&self, x: f32, y: f32) {
        let on = self.on("horn");
        let body = if on { RED } else { SUB };
        self.poly(
            &[
                (x - 12.0, y - 5.0),
                (x - 4.0, y - 5.0),
                (x + 7.0, y - 13.0),
                (x + 7.0, y + 13.0),
                (x - 4.0, y + 5.0),
                (x - 12.0, y + 5.0),
            ],
            body,
        );
        if !on {
            return;
        }
        for i in 0..3 {
            let phase = (self.time() * 2.5 + i as f32 / 3.0).fract();
            let r = 8.0 + 14.0 * phase;
            let alpha = ((1.0 - phase) * 255.0) as u8;
            let points: Vec<Pos2> = (-4..=4)
                .map(|n| {
                    let a = n as f32 * 0.16;
                    self.xy(x + 8.0 + r * a.cos(), y + r * a.sin())
                })
                .collect();
            self.p.add(Shape::line(
                points,
                Stroke::new(
                    2.0 * self.z,
                    Color::from_rgba_unmultiplied(RED.r(), RED.g(), RED.b(), alpha),
                ),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clp_core::{Mode, Value};
    use clp_scenario::LESSONS;
    use eframe::egui::{Context, RawInput};

    fn shapes(sim: &Simulation) -> usize {
        let ctx = Context::default();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420.0, 300.0))),
            ..Default::default()
        };
        let mut frame = ctx.run_ui(input, |ui| {
            super::super::draw(ui, "panel", sim);
        });
        frame.textures_delta.clear();
        frame.shapes.len()
    }

    #[test]
    fn latched_emergency_and_sounding_horn_change_the_drawing()
    -> Result<(), Box<dyn std::error::Error>> {
        let lesson = LESSONS
            .iter()
            .find(|l| l.id == "panel")
            .ok_or("panel lesson")?;
        let mut sim = Simulation::new(&lesson.project()?)?;
        sim.mode(Mode::Run)?;
        let quiet = shapes(&sim);
        sim.plant.set_control("estop", Value::Bool(false))?;
        for _ in 0..50 {
            sim.tick(false)?;
        }
        assert!(shapes(&sim) > quiet, "horn waves and the pressed head");
        Ok(())
    }
}
