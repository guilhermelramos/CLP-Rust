//! Electrical symbols for the "Visão elétrica" panel: contacts, coils, lamps and sensors drawn
//! with the same colours as the plant, so a lit wire means a signal that is on.
use super::*;
use clp_scenario::DeviceSymbol;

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
    pub(super) fn stroke(self, on: bool) -> Stroke {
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

/// What operates a contact, drawn above it with a dashed link.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Actuator {
    None,
    /// A push button: the dashed stem and the flat head.
    Push,
    /// A selector: the stem ends in a knob.
    Knob,
    /// An overload relay: the bimetal strip that bends with the heat.
    Bimetal,
}

/// A switching contact: closed bridge or lifted blade. `nc` adds the bar of a normally closed
/// contact and `actuator` the way it is operated.
pub fn contact(
    p: &Painter,
    c: Pos2,
    closed: bool,
    nc: bool,
    actuator: Actuator,
    on: bool,
    ink: Ink,
) {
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
    let guide = Stroke::new(1.0, ink.idle);
    let top = c + vec2(0.0, -17.0);
    match actuator {
        Actuator::None => {}
        Actuator::Push => {
            p.line_segment([c + vec2(-1.0, -9.0), top], guide);
            p.line_segment([top + vec2(-5.0, 0.0), top + vec2(5.0, 0.0)], guide);
        }
        Actuator::Knob => {
            p.line_segment([c + vec2(-1.0, -9.0), top + vec2(0.0, 4.0)], guide);
            p.circle_stroke(top, 4.0, guide);
        }
        Actuator::Bimetal => {
            // Bimetal strip: the zigzag of the thermal element above the contact.
            let strip: Vec<Pos2> = [(-8.0, -17.0), (-4.0, -23.0), (0.0, -17.0), (4.0, -23.0)]
                .iter()
                .map(|(dx, dy)| c + vec2(*dx, *dy))
                .collect();
            p.add(Shape::line(strip, Stroke::new(1.3, ink.text)));
            p.line_segment([c + vec2(-1.0, -9.0), c + vec2(0.0, -17.0)], guide);
        }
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

/// The symbol of one field device. `active` means the signal is 1 (or an analog value above 0);
/// a contact is closed exactly then, so the wire after it is lit exactly when the tag is 1.
/// `normally_closed` marks the contact of a device that rests at 1 (the emergency stop).
pub fn device(
    p: &Painter,
    symbol: DeviceSymbol,
    c: Pos2,
    active: bool,
    normally_closed: bool,
    ink: Ink,
) {
    let s = ink.stroke(active);
    match symbol {
        DeviceSymbol::Push | DeviceSymbol::PushNc => {
            contact(p, c, active, normally_closed, Actuator::Push, active, ink)
        }
        DeviceSymbol::Selector => contact(p, c, active, false, Actuator::Knob, active, ink),
        DeviceSymbol::Thermal => contact(p, c, active, false, Actuator::Bimetal, active, ink),
        DeviceSymbol::Sensor => {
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
            device(
                ui.painter(),
                symbol,
                Pos2::new(40.0, 40.0),
                active,
                false,
                ink,
            );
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

    /// The blade of a contact drawn at `centre`: whether it reaches the far terminal.
    fn blade_closed(symbol: DeviceSymbol, active: bool, nc: bool) -> Option<bool> {
        let centre = Pos2::new(40.0, 40.0);
        let ctx = Context::default();
        let mut out = ctx.run_ui(RawInput::default(), |ui| {
            let ink = Ink {
                idle: Color::GRAY,
                live: LIVE,
                warm: Color::YELLOW,
                text: Color::BLACK,
            };
            device(ui.painter(), symbol, centre, active, nc, ink);
        });
        out.textures_delta.clear();
        let hinge = centre + vec2(-9.0, 0.0);
        out.shapes.iter().find_map(|clipped| match &clipped.shape {
            Shape::LineSegment { points, .. } if points[0] == hinge && points[1] != hinge => {
                Some(points[1] == centre + vec2(9.0, 0.0))
            }
            _ => None,
        })
    }

    #[test]
    fn a_contact_is_closed_exactly_while_its_signal_is_one() {
        for (symbol, nc) in [
            (DeviceSymbol::Push, false),
            (DeviceSymbol::PushNc, true),
            (DeviceSymbol::Selector, false),
            (DeviceSymbol::Thermal, false),
        ] {
            assert_eq!(
                blade_closed(symbol, true, nc),
                Some(true),
                "{symbol:?} at 1"
            );
            assert_eq!(
                blade_closed(symbol, false, nc),
                Some(false),
                "{symbol:?} at 0"
            );
        }
    }

    #[test]
    fn only_the_normally_closed_contact_carries_the_bar() {
        let bars = |nc: bool| {
            let ctx = Context::default();
            let mut out = ctx.run_ui(RawInput::default(), |ui| {
                let ink = Ink {
                    idle: Color::GRAY,
                    live: LIVE,
                    warm: Color::YELLOW,
                    text: Color::BLACK,
                };
                device(
                    ui.painter(),
                    DeviceSymbol::PushNc,
                    Pos2::new(40.0, 40.0),
                    true,
                    nc,
                    ink,
                );
            });
            out.textures_delta.clear();
            let bar = (Pos2::new(43.0, 33.0), Pos2::new(51.0, 45.0));
            out.shapes.iter().any(|c| {
                matches!(&c.shape, Shape::LineSegment { points, .. }
                    if points[0] == bar.0 && points[1] == bar.1)
            })
        };
        assert!(bars(true));
        assert!(!bars(false));
    }
}
