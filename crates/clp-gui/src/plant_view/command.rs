//! Realistic round pushbutton used for the command controls (visual only, no new ports).
use super::*;
use eframe::egui::Response;

/// Which contact the pushbutton carries; it decides the cap color and the small tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Contact {
    /// Normally open, green: closes while pressed (start, call, request).
    Open,
    /// Normally closed, red: opens while pressed (emergency stop).
    Closed,
    /// Normally open contact under a red cap: the plant sends 1 while the stop is pressed and
    /// the program reads "not pressed" with `NC(STOP)`.
    Stop,
}

impl Contact {
    /// The contact comes from the same rule as the electrical view: only a port that rests
    /// closed is NF. `stop` is a red NA; every other momentary command is a green NA.
    pub fn of(control: &str) -> Self {
        if clp_scenario::control_rests_closed(control) {
            Self::Closed
        } else if control == "stop" {
            Self::Stop
        } else {
            Self::Open
        }
    }

    fn cap(self) -> Color {
        match self {
            Self::Open => Color::from_rgb(34, 160, 86),
            Self::Closed | Self::Stop => Color::from_rgb(205, 45, 58),
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            Self::Open | Self::Stop => "NA",
            Self::Closed => "NF",
        }
    }
}

/// Paint the bezel and the cap. A pressed cap sinks, loses its highlight and darkens.
pub fn paint_cap(
    p: &Painter,
    center: Pos2,
    radius: f32,
    contact: Contact,
    pressed: bool,
    hot: bool,
) {
    p.circle_filled(
        center + vec2(0.0, radius * 0.12),
        radius * 1.08,
        Color::from_black_alpha(70),
    );
    p.circle_filled(center, radius * 1.05, Color::from_rgb(92, 104, 114));
    p.circle_stroke(center, radius * 1.05, Stroke::new(1.0, INK));
    p.circle_filled(center, radius * 0.88, Color::from_rgb(52, 62, 70));
    let base = contact.cap();
    let (lift, face) = if pressed {
        (0.0, mix(base, INK, 0.38))
    } else if hot {
        (radius * 0.12, mix(base, WHITE, 0.18))
    } else {
        (radius * 0.12, base)
    };
    let top = center - vec2(0.0, lift);
    p.circle_filled(
        top + vec2(0.0, lift * 0.5),
        radius * 0.74,
        mix(base, INK, 0.55),
    );
    p.circle_filled(top, radius * 0.7, face);
    if !pressed {
        p.circle_filled(
            top - vec2(radius * 0.22, radius * 0.26),
            radius * 0.22,
            Color::from_white_alpha(70),
        );
    }
}

impl Scene<'_> {
    /// Pushbutton cap in scene units; `r` is the bezel radius before scaling.
    pub(super) fn cap(&self, x: f32, y: f32, r: f32, contact: Contact, pressed: bool, hot: bool) {
        paint_cap(&self.p, self.xy(x, y), r * self.z, contact, pressed, hot);
    }
}

/// Pushbutton with its caption and contact tag below. `pressed` shows a held command.
pub fn command_button(ui: &mut Ui, caption: &str, contact: Contact, pressed: bool) -> Response {
    let ink = palette(ui).ink;
    let sub = palette(ui).sub;
    let font = FontId::proportional(12.5);
    let name = ui.painter().layout_no_wrap(caption.to_owned(), font, ink);
    let size = vec2(name.size().x.max(46.0) + 8.0, 66.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let down = pressed || response.is_pointer_button_down_on();
        let p = ui.painter();
        let center = Pos2::new(rect.center().x, rect.top() + 21.0);
        paint_cap(p, center, 17.0, contact, down, response.hovered());
        p.galley(
            Pos2::new(rect.center().x - name.size().x * 0.5, rect.top() + 41.0),
            name,
            ink,
        );
        p.text(
            Pos2::new(rect.center().x, rect.bottom() - 2.0),
            Align2::CENTER_BOTTOM,
            contact.tag(),
            FontId::proportional(10.0),
            sub,
        );
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Context, RawInput};

    fn shapes(contact: Contact, pressed: bool) -> Vec<Shape> {
        let ctx = Context::default();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(200.0, 100.0))),
            ..Default::default()
        };
        let mut frame = ctx.run_ui(input, |ui| {
            command_button(ui, "Partida", contact, pressed);
        });
        frame.textures_delta.clear();
        frame.shapes.into_iter().map(|s| s.shape).collect()
    }

    #[test]
    fn the_emergency_stop_is_the_only_normally_closed_command() {
        assert_eq!(Contact::of("stop"), Contact::Stop);
        assert_eq!(Contact::of("estop"), Contact::Closed);
        for name in ["start", "request", "call1", "call2", "call3"] {
            assert_eq!(Contact::of(name), Contact::Open);
        }
        assert_ne!(Contact::Open.cap(), Contact::Closed.cap());
        assert_eq!(Contact::Stop.cap(), Contact::Closed.cap());
        assert_eq!(Contact::Stop.tag(), "NA");
        assert_eq!((Contact::Open.tag(), Contact::Closed.tag()), ("NA", "NF"));
    }

    #[test]
    fn pressing_and_the_contact_change_the_drawing() {
        let released = shapes(Contact::Open, false);
        let pressed = shapes(Contact::Open, true);
        assert!(!released.is_empty());
        assert_ne!(format!("{released:?}"), format!("{pressed:?}"));
        assert_ne!(
            format!("{released:?}"),
            format!("{:?}", shapes(Contact::Closed, false))
        );
        assert_eq!(
            format!("{released:?}"),
            format!("{:?}", shapes(Contact::Open, false))
        );
    }
}
