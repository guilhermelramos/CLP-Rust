//! Electrical symbols for the "Visão elétrica" panel: contacts, coils, lamps and sensors drawn
//! with the same colours as the plant, so a lit wire means a signal that is on.
use super::*;
use clp_scenario::DeviceSymbol;
use eframe::egui::pos2;

/// Half of the width of every glyph: the terminals sit at `±HALF` from the centre.
pub const HALF: f32 = 24.0;

/// Colours of one drawing, taken from the theme by the caller.
#[derive(Clone, Copy)]
pub struct Ink {
    /// A wire or symbol with no current.
    pub idle: Color,
    /// A wire or symbol carrying current.
    pub live: Color,
    /// Lamps and energised loads.
    pub warm: Color,
    pub text: Color,
}

impl Ink {
    fn stroke(self, on: bool) -> Stroke {
        if on {
            Stroke::new(2.6, self.live)
        } else {
            Stroke::new(1.6, self.idle)
        }
    }
}

/// A wire between two points, lit when it carries current.
pub fn wire(p: &Painter, a: Pos2, b: Pos2, on: bool, ink: Ink) {
    p.line_segment([a, b], ink.stroke(on));
}

/// A junction dot.
pub fn junction(p: &Painter, at: Pos2, on: bool, ink: Ink) {
    p.circle_filled(at, 3.0, ink.stroke(on).color);
}

fn terminals(p: &Painter, c: Pos2, on: bool, ink: Ink) {
    let s = ink.stroke(on);
    p.line_segment([c + vec2(-HALF, 0.0), c + vec2(-9.0, 0.0)], s);
    p.line_segment([c + vec2(9.0, 0.0), c + vec2(HALF, 0.0)], s);
}

/// A switching contact: closed bridge or lifted blade. `nc` adds the slash of a normally closed
/// contact and `push` the dashed push-button actuator.
pub fn contact(p: &Painter, c: Pos2, closed: bool, nc: bool, push: bool, on: bool, ink: Ink) {
    let s = ink.stroke(on);
    terminals(p, c, on, ink);
    p.circle_filled(c + vec2(-9.0, 0.0), 2.2, s.color);
    p.circle_filled(c + vec2(9.0, 0.0), 2.2, s.color);
    let tip = if closed {
        c + vec2(9.0, 0.0)
    } else {
        c + vec2(7.0, -11.0)
    };
    p.line_segment([c + vec2(-9.0, 0.0), tip], s);
    if nc {
        p.line_segment(
            [c + vec2(3.0, -7.0), c + vec2(11.0, 5.0)],
            Stroke::new(1.4, ink.idle),
        );
    }
    if push {
        let top = c + vec2(0.0, -17.0);
        let guide = Stroke::new(1.0, ink.idle);
        p.line_segment([c + vec2(-1.0, -9.0), top], guide);
        p.line_segment([top + vec2(-5.0, 0.0), top + vec2(5.0, 0.0)], guide);
    }
}

fn boxed(p: &Painter, c: Pos2, half: eframe::egui::Vec2, on: bool, ink: Ink, fill: Color) {
    let rect = Rect::from_center_size(c, half * 2.0);
    if on {
        p.rect_filled(rect, 3.0, fill.gamma_multiply(0.45));
    }
    p.rect_stroke(rect, 3.0, ink.stroke(on), StrokeKind::Inside);
}

fn wave(p: &Painter, c: Pos2, on: bool, ink: Ink) {
    let points: Vec<Pos2> = (0..=12)
        .map(|i| {
            let t = i as f32 / 12.0;
            c + vec2((t - 0.5) * 18.0, -(t * TAU).sin() * 4.5)
        })
        .collect();
    p.add(Shape::line(points, Stroke::new(1.3, ink.stroke(on).color)));
}

/// The symbol of one field device. `active` means the signal is 1 (or an analog value above 0).
pub fn device(p: &Painter, symbol: DeviceSymbol, c: Pos2, active: bool, ink: Ink) {
    let s = ink.stroke(active);
    match symbol {
        DeviceSymbol::Push => contact(p, c, active, false, true, active, ink),
        DeviceSymbol::PushNc => contact(p, c, active, true, true, active, ink),
        DeviceSymbol::Selector => {
            contact(p, c, active, false, false, active, ink);
            p.circle_stroke(c + vec2(0.0, -15.0), 4.0, Stroke::new(1.2, ink.idle));
        }
        DeviceSymbol::Sensor | DeviceSymbol::Thermal => {
            terminals(p, c, active, ink);
            let diamond = vec![
                c + vec2(-9.0, 0.0),
                c + vec2(0.0, -10.0),
                c + vec2(9.0, 0.0),
                c + vec2(0.0, 10.0),
            ];
            if active {
                p.add(Shape::convex_polygon(
                    diamond.clone(),
                    ink.live.gamma_multiply(0.35),
                    Stroke::NONE,
                ));
            }
            p.add(Shape::closed_line(diamond, s));
        }
        DeviceSymbol::Analog | DeviceSymbol::Drive => {
            terminals(p, c, active, ink);
            boxed(p, c, vec2(13.0, 9.0), active, ink, ink.live);
            wave(p, c, active, ink);
        }
        DeviceSymbol::Coil => {
            terminals(p, c, active, ink);
            boxed(p, c, vec2(14.0, 10.0), active, ink, ink.live);
        }
        DeviceSymbol::Lamp | DeviceSymbol::Horn => {
            terminals(p, c, active, ink);
            if active {
                p.circle_filled(c, 11.0, ink.warm.gamma_multiply(0.7));
            }
            p.circle_stroke(c, 11.0, s);
            let k = 11.0 * std::f32::consts::FRAC_1_SQRT_2;
            p.line_segment([c + vec2(-k, -k), c + vec2(k, k)], s);
            p.line_segment([c + vec2(-k, k), c + vec2(k, -k)], s);
        }
        DeviceSymbol::Solenoid => {
            terminals(p, c, active, ink);
            boxed(p, c, vec2(14.0, 10.0), active, ink, ink.live);
            p.line_segment([c + vec2(-14.0, 10.0), c + vec2(14.0, -10.0)], s);
        }
    }
}

/// A box for any other instruction (timer, counter, comparison...) in the command diagram.
pub fn block(p: &Painter, rect: Rect, title: &str, args: &str, on: bool, ink: Ink) {
    if on {
        p.rect_filled(rect, 4.0, ink.live.gamma_multiply(0.18));
    }
    p.rect_stroke(rect, 4.0, ink.stroke(on), StrokeKind::Inside);
    p.text(
        rect.center_top() + vec2(0.0, 11.0),
        Align2::CENTER_CENTER,
        title,
        FontId::proportional(11.5),
        ink.text,
    );
    p.text(
        rect.center_bottom() - vec2(0.0, 11.0),
        Align2::CENTER_CENTER,
        args,
        FontId::monospace(10.5),
        ink.idle,
    );
}

/// A three-pole contact of the power circuit, drawn between the phase wires at `xs`.
pub fn power_contact(p: &Painter, xs: [f32; 3], y: f32, closed: bool, on: bool, ink: Ink) {
    for x in xs {
        let s = ink.stroke(on);
        p.line_segment([pos2(x, y - 14.0), pos2(x, y - 8.0)], s);
        p.line_segment([pos2(x, y + 8.0), pos2(x, y + 14.0)], s);
        let tip = if closed {
            pos2(x, y - 8.0)
        } else {
            pos2(x + 8.0, y - 6.0)
        };
        p.line_segment([pos2(x, y + 8.0), tip], s);
    }
    p.line_segment(
        [pos2(xs[0] + 5.0, y), pos2(xs[2] + 5.0, y)],
        Stroke::new(1.0, ink.idle),
    );
}

/// The motor ring `M 3~`, filled while it runs.
pub fn motor(p: &Painter, c: Pos2, running: bool, ink: Ink) {
    if running {
        p.circle_filled(c, 15.0, ink.live.gamma_multiply(0.35));
    }
    p.circle_stroke(c, 15.0, ink.stroke(running));
    p.text(
        c,
        Align2::CENTER_CENTER,
        "M",
        FontId::proportional(14.0),
        ink.text,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Context, RawInput};

    const LIVE: Color = Color::from_rgb(0, 200, 90);

    fn uses_live_colour(symbol: DeviceSymbol, active: bool) -> bool {
        let ctx = Context::default();
        let mut out = ctx.run_ui(RawInput::default(), |ui| {
            let ink = Ink {
                idle: Color::GRAY,
                live: LIVE,
                warm: Color::YELLOW,
                text: Color::BLACK,
            };
            device(ui.painter(), symbol, Pos2::new(40.0, 40.0), active, ink);
        });
        out.textures_delta.clear();
        let text = format!("{:?}", out.shapes);
        text.contains("#00_C8_5A")
    }

    #[test]
    fn every_symbol_lights_only_when_active() {
        for symbol in [
            DeviceSymbol::Push,
            DeviceSymbol::PushNc,
            DeviceSymbol::Selector,
            DeviceSymbol::Sensor,
            DeviceSymbol::Thermal,
            DeviceSymbol::Analog,
            DeviceSymbol::Coil,
            DeviceSymbol::Lamp,
            DeviceSymbol::Horn,
            DeviceSymbol::Solenoid,
            DeviceSymbol::Drive,
        ] {
            assert!(uses_live_colour(symbol, true), "{symbol:?} active");
            assert!(!uses_live_colour(symbol, false), "{symbol:?} idle");
        }
    }
}
