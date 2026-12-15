//! Particles placed purely from virtual time: same time, same picture. No random source.
use super::*;
use std::f32::consts::PI;

/// Stable value in `[0, 1)` from two integers (splitmix-style mixing).
fn unit(a: u32, b: u32) -> f32 {
    let mut x = u64::from(a) << 32 | u64::from(b);
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^= x >> 31;
    (x >> 40) as f32 / (1u64 << 24) as f32
}

fn fade(c: Color, a: f32) -> Color {
    Color::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0.0, 1.0) * 255.0) as u8)
}

impl Scene<'_> {
    /// Phase in `[0, 1)` and cycle counter of particle `i` out of `n` at `rate` cycles/s.
    fn phase(&self, i: u32, n: u32, rate: f32) -> (f32, u32) {
        let t = self.time() * rate + i as f32 / n as f32;
        (t.fract(), t.floor() as u32)
    }

    /// Dots that travel along a polyline, e.g. fluid inside a pipe.
    pub(super) fn flow(&self, path: &[(f32, f32)], n: u32, rate: f32, color: Color) {
        let lengths: Vec<f32> = path
            .windows(2)
            .map(|w| ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt())
            .collect();
        let total: f32 = lengths.iter().sum();
        if total <= 0.0 {
            return;
        }
        for i in 0..n {
            let mut left = self.phase(i, n, rate).0 * total;
            for (seg, len) in path.windows(2).zip(&lengths) {
                if left <= *len {
                    let k = left / len.max(0.001);
                    self.dot(
                        seg[0].0 + (seg[1].0 - seg[0].0) * k,
                        seg[0].1 + (seg[1].1 - seg[0].1) * k,
                        2.0,
                        color,
                    );
                    break;
                }
                left -= len;
            }
        }
    }

    /// Droplets falling from a nozzle, with a small horizontal scatter per drop.
    pub(super) fn drops(&self, x: f32, y: f32, fall: f32, n: u32, color: Color) {
        for i in 0..n {
            let (p, cycle) = self.phase(i, n, 1.7);
            let spread = (unit(i, cycle) - 0.5) * 5.0 * p;
            self.dot(
                x + spread,
                y + p * p * fall,
                1.9,
                fade(color, 1.0 - 0.4 * p),
            );
        }
    }

    /// Particles that rise inside a box and fade out near the top.
    pub(super) fn rise(&self, area: (f32, f32, f32, f32), n: u32, rate: f32, r: f32, color: Color) {
        let (x, y, w, h) = area;
        for i in 0..n {
            let (p, cycle) = self.phase(i, n, rate);
            let sway = (p * PI * 2.0 + unit(i, 7)).sin() * 3.0;
            let px = x + unit(i, cycle) * w + sway;
            self.dot(px, y + h * (1.0 - p), r, fade(color, (p * PI).sin()));
        }
    }

    /// Smoke: puffs grow while they climb and thin out.
    pub(super) fn smoke(&self, x: f32, y: f32) {
        for i in 0..6 {
            let (p, cycle) = self.phase(i, 6, 0.55);
            let drift = (unit(i, cycle) - 0.3) * 26.0 * p;
            self.dot(
                x + drift,
                y - 46.0 * p,
                3.0 + 8.0 * p,
                fade(Color::from_gray(70), 0.65 * (1.0 - p)),
            );
        }
    }

    pub(super) fn tank_particles(&self, surface: f32, pump: bool, valve: bool) {
        if pump {
            self.flow(
                &[
                    (22.0, 145.0),
                    (66.0, 145.0),
                    (66.0, 26.0),
                    (159.0, 26.0),
                    (159.0, 54.0),
                ],
                9,
                0.5,
                WHITE,
            );
            if surface < 186.0 {
                self.rise(
                    (122.0, surface + 4.0, 146.0, 186.0 - surface),
                    7,
                    0.4,
                    1.8,
                    WHITE,
                );
            }
        }
        if valve {
            self.flow(
                &[(258.0, 182.0), (360.0, 182.0), (360.0, 212.0)],
                7,
                0.6,
                WHITE,
            );
            self.drops(360.0, 214.0, 26.0, 5, COOL);
        }
    }

    pub(super) fn mixer_particles(&self, surface: f32) {
        let floor = (surface - 94.0).max(10.0);
        for (name, x, c) in [("dose_a", 141.0, BLUE), ("dose_b", 259.0, WARM)] {
            if self.on(name) {
                self.drops(x, 96.0, floor, 5, c);
            }
        }
        if self.on("drain") {
            self.flow(
                &[(304.0, 189.0), (366.0, 189.0), (366.0, 219.0)],
                7,
                0.6,
                WHITE,
            );
            self.drops(366.0, 221.0, 22.0, 5, COOL);
        }
        if self.on("mix") && surface < 190.0 {
            self.rise(
                (104.0, surface + 3.0, 192.0, 190.0 - surface),
                9,
                0.7,
                2.0,
                WHITE,
            );
        }
    }

    pub(super) fn oven_particles(&self, heat: f32) {
        if heat > 2.0 {
            let strength = (heat / 100.0).clamp(0.2, 1.0);
            self.rise(
                (82.0, 62.0, 142.0, 112.0),
                12,
                0.3 + 0.4 * strength,
                2.2,
                WARM,
            );
            self.rise((60.0, 12.0, 180.0, 22.0), 5, 0.5, 2.6, fade(WHITE, 0.7));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_is_stable_and_in_range() {
        for a in 0..50 {
            for b in 0..50 {
                let v = unit(a, b);
                assert!((0.0..1.0).contains(&v));
                assert_eq!(v, unit(a, b));
            }
        }
        assert_ne!(unit(1, 2), unit(2, 1));
    }
}
