//! Fault overlay: broken cable with sparks, padlocks, blackout. Driven only by virtual time.
use super::*;
use clp_plant::Fault;
use std::f32::consts::PI;

/// Where each wired port is drawn, in the 400 × 246 workspace of the scene.
fn anchor(plant: &str, port: &str) -> Option<(f32, f32)> {
    Some(match (plant, port) {
        ("motor" | "star_delta", "main") => (40.0, 216.0),
        ("motor", "thermal") | ("star_delta", "star") => (156.0, 216.0),
        ("motor", "running") | ("star_delta", "delta") => (272.0, 216.0),
        ("panel", "main") => (148.0, 204.0),
        ("panel", "thermal") => (82.0, 60.0),
        ("panel", "running") => (188.0, 150.0),
        ("panel", "start") => (258.0, 152.0),
        ("panel", "stop") => (302.0, 152.0),
        ("panel", "sel_manual" | "sel_auto") => (346.0, 70.0),
        ("panel", "estop") => (258.0, 70.0),
        ("panel", "lamp_run") => (258.0, 204.0),
        ("panel", "lamp_manual") => (302.0, 204.0),
        ("panel", "lamp_fault") => (346.0, 204.0),
        ("panel", "horn") => (360.0, 152.0),
        ("conveyor", "entry") => (70.0, 57.0),
        ("conveyor", "defective") => (242.0, 57.0),
        ("conveyor", "exit") => (337.0, 57.0),
        ("conveyor", "belt") => (200.0, 150.0),
        ("conveyor", "reject") => (262.0, 66.0),
        ("traffic", "red_a") => (23.0, 38.0),
        ("traffic", "yellow_a") => (46.0, 38.0),
        ("traffic", "green_a") => (69.0, 38.0),
        ("traffic", "red_b") => (281.0, 207.0),
        ("traffic", "yellow_b") => (304.0, 207.0),
        ("traffic", "green_b") => (327.0, 207.0),
        ("traffic", "walk") => (119.0, 120.0),
        ("pneumatic", "a_in") => (80.0, 41.0),
        ("pneumatic", "a_out") => (212.0, 41.0),
        ("pneumatic", "b_in") => (80.0, 144.0),
        ("pneumatic", "b_out") => (212.0, 144.0),
        ("pneumatic", "extend_a") => (52.0, 71.0),
        ("pneumatic", "extend_b") => (52.0, 174.0),
        ("elevator", "floor1") => (104.0, 191.0),
        ("elevator", "floor2") => (104.0, 121.0),
        ("elevator", "floor3") => (104.0, 51.0),
        ("elevator", "up" | "down" | "open") => (200.0, 22.0),
        ("tank", "low") => (295.0, 162.0),
        ("tank", "high") => (295.0, 73.0),
        ("tank", "pump" | "speed") => (66.0, 145.0),
        ("tank", "valve") => (318.0, 182.0),
        ("mixer", "dose_a") => (97.0, 56.0),
        ("mixer", "dose_b") => (303.0, 56.0),
        ("mixer", "mix") => (200.0, 38.0),
        ("mixer", "drain") => (335.0, 189.0),
        ("gate", "remote") => (36.0, 232.0),
        ("gate", "car") => (262.0, 171.0),
        ("gate", "closed") => (340.0, 156.0),
        ("gate", "opened") => (166.0, 156.0),
        ("gate", "opening" | "closing") => (166.0, 128.0),
        ("gate", "lamp") => (340.0, 82.0),
        ("oven", "heat") => (154.0, 75.0),
        ("oven", "temperature") => (154.0, 117.0),
        ("parking", "entry_wait") => (26.0, 210.0),
        ("parking", "entry_loop") => (88.0, 210.0),
        ("parking", "exit_wait") => (272.0, 210.0),
        ("parking", "exit_loop") => (318.0, 210.0),
        ("parking", "entry_arm") => (100.0, 158.0),
        ("parking", "exit_arm") => (330.0, 158.0),
        ("parking", "full_sign") => (200.0, 53.0),
        ("pumps", "low") => (130.0, 166.0),
        ("pumps", "high") => (130.0, 94.0),
        ("pumps", "run1") => (290.0, 142.0),
        ("pumps", "run2") => (290.0, 62.0),
        ("pumps", "pump1") => (290.0, 170.0),
        ("pumps", "pump2") => (290.0, 90.0),
        ("pumps", "alarm") => (366.0, 30.0),
        ("filling", "present") => (244.0, 146.0),
        ("filling", "filled") => (244.0, 126.0),
        ("filling", "belt") => (200.0, 172.0),
        ("filling", "valve") => (200.0, 62.0),
        ("filling", "batch") => (360.0, 40.0),
        ("coldroom", "temp") => (321.0, 158.0),
        ("coldroom", "door") => (220.0, 150.0),
        ("coldroom", "ice") => (120.0, 96.0),
        ("coldroom", "compressor") => (300.0, 80.0),
        ("coldroom", "heater") => (120.0, 86.0),
        ("coldroom", "warning") => (346.0, 222.0),
        _ => return None,
    })
}

impl Scene<'_> {
    pub(super) fn faults(&self) {
        let mut spare = 0.0;
        for (name, fault) in self.sim.plant.faults() {
            if name == "power" {
                continue;
            }
            let free = self
                .sim
                .panel
                .as_ref()
                .and_then(|panel| super::free::anchor(panel, name));
            let (x, y) = free
                .or_else(|| anchor(self.plant, name))
                .unwrap_or_else(|| {
                    spare += 1.0;
                    (394.0 - 24.0 * spare, 26.0)
                });
            let analog = self
                .sim
                .plant
                .port(name)
                .is_ok_and(clp_plant::Port::is_analog);
            match fault {
                Fault::BrokenWire => self.broken_wire(x, y),
                Fault::StuckLow => self.padlock(x, y, Some(if analog { "mín" } else { "0" })),
                Fault::StuckHigh => self.padlock(x, y, Some(if analog { "máx" } else { "1" })),
                Fault::ShortTo24V => self.padlock(x, y, Some("24V")),
                Fault::Frozen => self.padlock(x, y, Some("II")),
                Fault::ValveStuck => self.padlock(x, y, None),
                Fault::Intermittent => self.flicker(x, y),
                Fault::Unresponsive => self.dead(x, y),
                Fault::Overload => self.overheat(x, y),
                Fault::PowerLoss => {}
            }
        }
        self.blackout();
    }

    /// A cable that hangs cut in two, with sparks that flash at the gap.
    fn broken_wire(&self, x: f32, y: f32) {
        let dir = if x < 200.0 { 1.0 } else { -1.0 };
        let (ax, ay) = (x + dir * 8.0, y + 4.0);
        let (bx, by) = (x + dir * 22.0, y + 6.0);
        let (cx, cy) = (x + dir * 32.0, y + 10.0);
        let (ex, ey) = (x + dir * 44.0, y + 20.0);
        self.line((x, y), (ax, ay), 3.4, INK);
        self.line((ax, ay), (bx, by), 3.4, INK);
        self.line((cx, cy), (ex, ey), 3.4, INK);
        for (px, py) in [(bx, by), (cx, cy)] {
            self.dot(px, py, 2.4, WARM);
        }
        let phase = (self.time() * 6.0).fract();
        if phase < 0.45 {
            let (mx, my) = ((bx + cx) * 0.5, (by + cy) * 0.5);
            let reach = 5.0 + 9.0 * phase;
            for i in 0..5 {
                let a = PI * 0.2 + i as f32 * PI * 0.4 + self.time().floor() * 0.7;
                self.line(
                    (mx + a.cos() * 2.0, my + a.sin() * 2.0),
                    (mx + a.cos() * reach, my + a.sin() * reach),
                    1.8,
                    if i % 2 == 0 { WARM } else { WHITE },
                );
            }
            self.dot(mx, my, 3.0, WHITE);
        }
    }

    fn padlock(&self, x: f32, y: f32, state: Option<&str>) {
        let (bx, by) = (x + 8.0, y - 13.0);
        for i in 0..8 {
            let (a0, a1) = (PI + PI * i as f32 / 8.0, PI + PI * (i + 1) as f32 / 8.0);
            self.line(
                (bx + a0.cos() * 4.0, by + a0.sin() * 4.0),
                (bx + a1.cos() * 4.0, by + a1.sin() * 4.0),
                1.8,
                INK,
            );
        }
        self.fill(bx - 7.0, by, 14.0, 10.0, 2.0, AMBER);
        self.dot(bx, by + 5.0, 1.6, WHITE);
        if let Some(text) = state {
            let width = 6.0 + 6.0 * text.chars().count() as f32;
            self.fill(bx + 8.0, by - 3.0, width, 13.0, 3.0, INK);
            self.text(bx + 8.0 + width * 0.5, by + 3.5, text, 11.0, WHITE);
        }
    }

    /// Zig-zag that blinks, for a signal that comes and goes.
    fn flicker(&self, x: f32, y: f32) {
        if (self.time() * 4.0).fract() < 0.55 {
            let bolt = [
                (x + 6.0, y - 20.0),
                (x + 1.0, y - 12.0),
                (x + 7.0, y - 12.0),
                (x + 2.0, y - 3.0),
            ];
            for pair in bolt.windows(2) {
                self.line(pair[0], pair[1], 2.6, WARM);
            }
        }
    }

    fn dead(&self, x: f32, y: f32) {
        self.dot(x + 9.0, y - 11.0, 7.5, RED);
        for s in [-1.0, 1.0] {
            self.line(
                (x + 9.0 - 3.5, y - 11.0 - 3.5 * s),
                (x + 9.0 + 3.5, y - 11.0 + 3.5 * s),
                1.9,
                WHITE,
            );
        }
    }

    fn overheat(&self, x: f32, y: f32) {
        let pulse = 0.5 + 0.5 * (self.time() * 6.0).sin();
        self.dot(
            x + 9.0,
            y - 12.0,
            8.0 + 3.0 * pulse,
            mix(RED, WHITE, 0.6 - 0.4 * pulse),
        );
        self.dot(x + 9.0, y - 12.0, 7.0, RED);
        self.text(x + 9.0, y - 12.0, "!", 11.0, WHITE);
    }

    /// Dim the whole scene when the plant has lost its supply.
    fn blackout(&self) {
        let dark = self.ease("blackout", f32::from(!self.sim.plant.powered()), 0.5);
        if dark <= 0.0 {
            return;
        }
        self.p
            .rect_filled(self.area, 8, Color::from_black_alpha((165.0 * dark) as u8));
        let alpha = (255.0 * dark) as u8;
        let tint = Color::from_rgba_unmultiplied(255, 205, 80, alpha);
        let bolt = [
            (206.0, 92.0),
            (186.0, 126.0),
            (200.0, 126.0),
            (190.0, 154.0),
            (216.0, 116.0),
            (202.0, 116.0),
        ];
        self.poly(&bolt, tint);
        self.text(
            200.0,
            176.0,
            "Sem energia",
            16.0,
            Color::from_rgba_unmultiplied(255, 255, 255, alpha),
        );
    }
}
