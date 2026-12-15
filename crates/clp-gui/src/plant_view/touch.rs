//! Touch zones drawn on the plant: pushbuttons, call buttons, sliders and toggles.
use super::*;
use clp_core::Value;
use eframe::egui::{CursorIcon, Response};

/// What the student did to the drawing; the application turns it into `control()` calls.
#[derive(Debug, Clone, PartialEq)]
pub enum Touch {
    /// Momentary pushbutton: pressed and then released by the application.
    Press(&'static str),
    /// Hold a control at a value (toggle or slider position).
    Set(&'static str, Value),
}

/// Geometry of a rectangle in scene units: x, y, width, height.
type Area = (f32, f32, f32, f32);

impl Scene<'_> {
    fn zone(&self, key: &str, rect: Rect, sense: Sense, tip: &str) -> Response {
        let id = Id::unique(("plant_touch", self.plant, key));
        let response = self.ui.interact(rect, id, sense).on_hover_text(tip);
        if response.hovered() || response.dragged() {
            self.ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        response
    }

    fn held(&self, key: &str) -> bool {
        self.sim.plant.controls().get(key) == Some(&Value::Bool(true))
    }

    fn push(&self, touch: Touch) {
        self.touches.borrow_mut().push(touch);
    }

    /// Rectangular key with a caption. Click sends a momentary press.
    fn key(&self, name: &'static str, rect: Area, text: &str, base: Color) {
        let (x, y, w, h) = rect;
        let r = self.zone(name, self.rect(x, y, w, h), Sense::click(), text);
        let down = self.held(name) || r.is_pointer_button_down_on();
        let face = if down {
            mix(base, INK, 0.35)
        } else if r.hovered() {
            mix(base, WHITE, 0.2)
        } else {
            base
        };
        let drop = if down { 0.0 } else { 2.0 };
        self.fill(x, y + 2.0, w, h, 5.0, INK);
        self.fill(x, y + 2.0 - drop, w, h, 5.0, face);
        self.text(x + w * 0.5, y + h * 0.5 + 2.0 - drop, text, 11.0, WHITE);
        if r.clicked() {
            self.push(Touch::Press(name));
        }
    }

    /// Round call button with a label inside.
    fn call(&self, name: &'static str, x: f32, y: f32, text: &str) {
        let r = self.zone(
            name,
            Rect::from_center_size(self.xy(x, y), vec2(26.0, 26.0) * self.z),
            Sense::click(),
            "Chamar o elevador",
        );
        let lit = self.held(name) || r.is_pointer_button_down_on();
        self.dot(x, y, 13.5, INK);
        self.dot(x, y, 11.5, if lit { WARM } else { WHITE });
        self.text(x, y, text, 12.0, INK);
        if r.hovered() {
            self.p.circle_stroke(
                self.xy(x, y),
                15.5 * self.z,
                Stroke::new(1.6 * self.z, COOL),
            );
        }
        if r.clicked() {
            self.push(Touch::Press(name));
        }
    }

    /// Horizontal slider: drag the knob or click the track.
    fn slider(&self, name: &'static str, track: (f32, f32, f32), max: f32, tip: &str) {
        let (x, y, w) = track;
        let value = self
            .sim
            .plant
            .controls()
            .get(name)
            .map_or(0.0, |v| v.as_number() as f32);
        let r = self.zone(
            name,
            self.rect(x - 6.0, y - 8.0, w + 12.0, 16.0),
            Sense::click_and_drag(),
            tip,
        );
        let mut shown = value;
        if (r.dragged() || r.clicked())
            && let Some(p) = r.interact_pointer_pos()
        {
            let k = ((p.x - self.xy(x, y).x) / (w * self.z)).clamp(0.0, 1.0);
            shown = (k * max).round();
            if (shown - value).abs() >= 1.0 {
                self.push(Touch::Set(name, Value::Real(shown)));
            }
        }
        let fraction = (shown / max).clamp(0.0, 1.0);
        self.fill(x, y - 2.0, w, 4.0, 2.0, LINE);
        self.fill(x, y - 2.0, w * fraction, 4.0, 2.0, COOL);
        self.dot(x + w * fraction, y, 6.5, INK);
        let knob = if r.hovered() || r.dragged() {
            WARM
        } else {
            WHITE
        };
        self.dot(x + w * fraction, y, 4.8, knob);
    }

    /// Two-state switch that holds its value until clicked again.
    fn toggle(&self, name: &'static str, rect: Area, on_text: &str, off_text: &str) {
        let (x, y, w, h) = rect;
        let on = self.held(name);
        let r = self.zone(name, self.rect(x, y, w, h), Sense::click(), "Alternar");
        let face = if on { LIVE } else { SUB };
        let face = if r.hovered() {
            mix(face, WHITE, 0.2)
        } else {
            face
        };
        self.fill(x, y, w, h, 4.0, face);
        let text = if on { on_text } else { off_text };
        self.text(x + w * 0.5, y + h * 0.5, text, 10.5, WHITE);
        if r.clicked() {
            self.push(Touch::Set(name, Value::Bool(!on)));
        }
    }

    /// Place the touch zones that belong to the current plant.
    pub(super) fn zones(&self) {
        let top: (Area, Area) = ((14.0, 8.0, 44.0, 20.0), (64.0, 8.0, 58.0, 20.0));
        let bottom: (Area, Area) = ((14.0, 222.0, 44.0, 20.0), (64.0, 222.0, 58.0, 20.0));
        match self.plant {
            "motor" | "star_delta" => {
                self.key("start", top.0, "Liga", LIVE);
                self.key("stop", top.1, "Desliga", RED);
            }
            "conveyor" | "tank" => {
                self.key("start", bottom.0, "Liga", LIVE);
                self.key("stop", bottom.1, "Desliga", RED);
            }
            "mixer" | "pneumatic" => self.key("start", bottom.0, "Iniciar", LIVE),
            "traffic" => self.key("request", (14.0, 222.0, 66.0, 20.0), "Pedestre", BLUE),
            "elevator" => {
                for (i, name) in ["call1", "call2", "call3"].into_iter().enumerate() {
                    self.call(name, 75.0, 191.0 - 70.0 * i as f32, &format!("{}º", i + 1));
                }
            }
            "oven" => {
                let tip = "Arraste para mudar a referência";
                self.slider("setpoint", (263.0, 102.0, 60.0), 240.0, tip);
                self.toggle("automatic", (263.0, 175.0, 60.0, 16.0), "AUTO", "MANUAL");
                if !self.held("automatic") {
                    let tip = "Arraste para mudar a potência manual";
                    self.slider("manual", (265.0, 168.0, 56.0), 100.0, tip);
                }
            }
            _ => {}
        }
    }
}
