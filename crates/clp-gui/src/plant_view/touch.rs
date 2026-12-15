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

/// Result of drawing the plant with cross-highlighting and click-to-rung inspection.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawReport {
    pub touches: Vec<Touch>,
    pub hovered: Option<&'static str>,
    pub inspected: Option<&'static str>,
}

/// Geometry of a rectangle in scene units: x, y, width, height.
type Area = (f32, f32, f32, f32);

impl Scene<'_> {
    pub(super) fn zone(&self, key: &'static str, rect: Rect, sense: Sense, tip: &str) -> Response {
        let id = Id::unique(("plant_touch", self.plant, key));
        let response = self.ui.interact(rect, id, sense).on_hover_text(tip);
        if response.hovered() {
            *self.hovered.borrow_mut() = Some(key);
        }
        if response.hovered() || response.dragged() {
            self.ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        if self.highlight == Some(key) {
            self.p.rect_stroke(
                rect.expand(2.0 * self.z),
                5.0 * self.z,
                Stroke::new(2.2 * self.z, BLUE),
                StrokeKind::Outside,
            );
        }
        response
    }

    pub(super) fn held(&self, key: &str) -> bool {
        self.sim.plant.controls().get(key) == Some(&Value::Bool(true))
    }

    pub(super) fn push(&self, touch: Touch) {
        self.touches.borrow_mut().push(touch);
    }

    /// Round pushbutton with its caption beside it. Click sends a momentary press.
    fn key(&self, name: &'static str, rect: Area, text: &str) {
        let (x, y, w, h) = rect;
        let r = self.zone(name, self.rect(x, y, w, h), Sense::click(), text);
        let down = self.held(name) || r.is_pointer_button_down_on();
        let center = (x + 11.0, y + h * 0.5);
        self.cap(
            center.0,
            center.1,
            10.0,
            Contact::of(name),
            down,
            r.hovered(),
        );
        let half = 2.9 * text.chars().count() as f32;
        self.text(x + 25.0 + half, center.1 + 1.0, text, 11.0, INK);
        if r.clicked() {
            self.push(Touch::Press(name));
        }
    }

    /// Round call button with a label on its cap.
    fn call(&self, name: &'static str, x: f32, y: f32, text: &str) {
        let r = self.zone(
            name,
            Rect::from_center_size(self.xy(x, y), vec2(28.0, 28.0) * self.z),
            Sense::click(),
            "Chamar o elevador",
        );
        let down = self.held(name) || r.is_pointer_button_down_on();
        self.cap(x, y, 13.5, Contact::Open, down, r.hovered());
        self.text(x, y - if down { 0.0 } else { 1.5 }, text, 12.0, WHITE);
        if r.clicked() {
            self.push(Touch::Press(name));
        }
    }

    /// Horizontal slider: drag the knob or click the track.
    pub(super) fn slider(&self, name: &'static str, track: (f32, f32, f32), max: f32, tip: &str) {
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
        let top: (Area, Area) = ((14.0, 8.0, 54.0, 20.0), (82.0, 8.0, 64.0, 20.0));
        let bottom: (Area, Area) = ((14.0, 222.0, 54.0, 20.0), (82.0, 222.0, 64.0, 20.0));
        match self.plant {
            "motor" | "star_delta" => {
                self.key("start", top.0, "Liga");
                self.key("stop", top.1, "Desliga");
            }
            "conveyor" | "tank" => {
                self.key("start", bottom.0, "Liga");
                self.key("stop", bottom.1, "Desliga");
            }
            "mixer" | "pneumatic" => self.key("start", bottom.0, "Iniciar"),
            "traffic" => self.key("request", (14.0, 222.0, 74.0, 20.0), "Pedestre"),
            "elevator" => {
                for (i, name) in ["call1", "call2", "call3"].into_iter().enumerate() {
                    self.call(name, 75.0, 191.0 - 70.0 * i as f32, &format!("{}º", i + 1));
                }
            }
            "gate" => {
                self.key("remote", bottom.0, "Abre");
                self.toggle("car", (96.0, 222.0, 64.0, 18.0), "CARRO", "SEM CARRO");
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

    pub(super) fn inspect(&self, port: &'static str, area: Area, label: &str) {
        if !self.sim.links.contains_key(port) {
            return;
        }
        let (x, y, w, h) = area;
        let rect = self.rect(x, y, w, h);
        let id = Id::unique(("plant_inspect", self.plant, port));
        let tip = format!("{label} — clique para ver a rede no Ladder");
        let response = self
            .ui
            .interact(rect, id, Sense::click())
            .on_hover_text(tip);
        let active = response.hovered() || self.highlight == Some(port);
        if response.hovered() {
            *self.hovered.borrow_mut() = Some(port);
            self.ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        if active {
            self.p
                .rect_filled(rect, 6.0 * self.z, BLUE.gamma_multiply(0.11));
            self.p.rect_stroke(
                rect,
                6.0 * self.z,
                Stroke::new(2.2 * self.z, BLUE),
                StrokeKind::Inside,
            );
        }
        if response.clicked() {
            *self.inspected.borrow_mut() = Some(port);
        }
    }

    /// Clickable and hoverable equipment regions linked to Ladder addresses.
    pub(super) fn inspect_zones(&self) {
        match self.plant {
            "tank" => {
                let pump_port = if self.sim.links.contains_key("pump") {
                    "pump"
                } else {
                    "speed"
                };
                self.inspect(pump_port, (36.0, 118.0, 60.0, 78.0), "Bomba");
                self.inspect("valve", (292.0, 160.0, 52.0, 56.0), "Válvula");
                self.inspect("high", (274.0, 58.0, 40.0, 28.0), "Sensor nível alto");
                self.inspect("low", (274.0, 148.0, 40.0, 28.0), "Sensor nível baixo");
                self.inspect("level", (111.0, 37.0, 162.0, 161.0), "Nível do tanque");
            }
            "motor" | "star_delta" => {
                self.inspect("main", (80.0, 55.0, 238.0, 125.0), "Motor principal");
                if self.plant == "star_delta" {
                    self.inspect("star", (142.0, 204.0, 95.0, 24.0), "Contator estrela");
                    self.inspect("delta", (258.0, 204.0, 105.0, 24.0), "Contator triângulo");
                } else {
                    self.inspect("thermal", (142.0, 204.0, 95.0, 24.0), "Relé térmico");
                    self.inspect("running", (258.0, 204.0, 105.0, 24.0), "Sensor de rotação");
                }
            }
            "mixer" => {
                self.inspect("dose_a", (76.0, 36.0, 44.0, 40.0), "Válvula A");
                self.inspect("dose_b", (280.0, 36.0, 44.0, 40.0), "Válvula B");
                self.inspect("mix", (140.0, 95.0, 120.0, 90.0), "Misturador");
                self.inspect("drain", (174.0, 198.0, 54.0, 38.0), "Descarga");
            }
            "oven" => {
                self.inspect("heat", (66.0, 47.0, 175.0, 143.0), "Aquecimento do forno");
                self.inspect("temperature", (94.0, 96.0, 119.0, 44.0), "Temperatura");
            }
            "conveyor" => {
                self.inspect("belt", (22.0, 124.0, 356.0, 53.0), "Correia da esteira");
                self.inspect("reject", (246.0, 54.0, 34.0, 68.0), "Pistão de rejeito");
                self.inspect("entry", (54.0, 42.0, 32.0, 42.0), "Sensor de entrada");
                self.inspect("defective", (226.0, 42.0, 22.0, 42.0), "Sensor de defeito");
                self.inspect("exit", (321.0, 42.0, 32.0, 42.0), "Sensor de saída");
            }
            "pneumatic" => {
                self.inspect("extend_a", (52.0, 45.0, 190.0, 52.0), "Cilindro A");
                self.inspect("extend_b", (52.0, 148.0, 190.0, 52.0), "Cilindro B");
            }
            "traffic" => {
                self.inspect("green_a", (7.0, 21.0, 78.0, 34.0), "Semáforo A");
                self.inspect("green_b", (265.0, 190.0, 78.0, 34.0), "Semáforo B");
                self.inspect("walk", (96.0, 64.0, 44.0, 120.0), "Travessia de pedestres");
            }
            "elevator" => {
                self.inspect("up", (145.0, 14.0, 111.0, 217.0), "Cabine do elevador");
                self.inspect("floor1", (94.0, 180.0, 22.0, 22.0), "Sensor 1º andar");
                self.inspect("floor2", (94.0, 110.0, 22.0, 22.0), "Sensor 2º andar");
                self.inspect("floor3", (94.0, 40.0, 22.0, 22.0), "Sensor 3º andar");
            }
            "panel" => {
                self.inspect("main", (20.0, 68.0, 128.0, 88.0), "Motor principal");
                self.inspect("running", (156.0, 82.0, 62.0, 58.0), "Sensor de rotação");
                self.inspect("estop", (229.0, 41.0, 58.0, 58.0), "Botão de emergência");
                self.inspect("sel_manual", (316.0, 42.0, 30.0, 58.0), "Seletora manual");
                self.inspect("sel_auto", (346.0, 42.0, 30.0, 58.0), "Seletora automático");
                self.inspect("start", (240.0, 134.0, 36.0, 36.0), "Botão Liga");
                self.inspect("stop", (284.0, 134.0, 36.0, 36.0), "Botão Desliga");
                self.inspect("horn", (344.0, 134.0, 36.0, 36.0), "Buzina");
                self.inspect("lamp_run", (244.0, 190.0, 28.0, 28.0), "Lâmpada ligado");
                self.inspect("lamp_manual", (288.0, 190.0, 28.0, 28.0), "Lâmpada manual");
                self.inspect("lamp_fault", (332.0, 190.0, 28.0, 28.0), "Lâmpada falha");
            }
            _ => {}
        }
    }
}
