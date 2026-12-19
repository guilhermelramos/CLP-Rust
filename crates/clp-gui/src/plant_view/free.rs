//! Free I/O panel: the devices the student chose, laid out on a grid and operated like the real ones.
use super::*;
use clp_core::Value;
use clp_plant::{ContactForm, IoElement, IoKind, intern};
use eframe::egui::Response;

/// Virtual milliseconds a momentary button stays down at least, so a quick click spans a scan.
const MIN_HOLD_MS: u64 = 120;
/// Real seconds after which a released button lets go even if virtual time is not running.
const MAX_HOLD_S: f64 = 1.0;

/// Cell of the device grid, in scene units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Cell {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Cell {
    fn center_x(self) -> f32 {
        self.x + self.w * 0.5
    }
    /// Room for the drawing: everything above the caption line.
    fn icon_y(self) -> f32 {
        self.y + (self.h - 14.0) * 0.5
    }
    fn unit(self) -> f32 {
        self.w.min(self.h - 14.0)
    }
}

/// Grid for `count` devices inside the 400 × 246 scene, centred and with bounded cell size.
pub(super) fn layout(count: usize) -> Vec<Cell> {
    if count == 0 {
        return vec![];
    }
    let cols = ((count as f32 * 400.0 / 246.0).sqrt().ceil() as usize).clamp(1, count);
    let rows = count.div_ceil(cols);
    let w = (384.0 / cols as f32).min(116.0);
    let h = (230.0 / rows as f32).min(92.0);
    let left = (400.0 - w * cols as f32) * 0.5;
    let top = (246.0 - h * rows as f32) * 0.5;
    (0..count)
        .map(|i| Cell {
            x: left + w * (i % cols) as f32,
            y: top + h * (i / cols) as f32,
            w,
            h,
        })
        .collect()
}

/// Where a fault on `port` is drawn: the top of the device that owns the signal.
pub(super) fn anchor(panel: &clp_plant::IoPanel, port: &str) -> Option<(f32, f32)> {
    let at = panel
        .elements
        .iter()
        .position(|e| e.ports().iter().any(|p| p.name == port))?;
    let cell = *layout(panel.elements.len()).get(at)?;
    Some((cell.center_x() - 8.0, cell.y + 22.0))
}

fn tip(kind: IoKind) -> &'static str {
    match kind {
        IoKind::Button {
            form: ContactForm::NormallyOpen,
            latching: false,
        } => "Botão NA: segure para fechar o contato",
        IoKind::Button {
            form: ContactForm::NormallyClosed,
            latching: false,
        } => "Botão NF: segure para abrir o contato",
        IoKind::Button {
            form: ContactForm::NormallyOpen,
            latching: true,
        } => "Botão NA com retenção: clique para alternar",
        IoKind::Button {
            form: ContactForm::NormallyClosed,
            latching: true,
        } => "Botão NF com retenção: clique para alternar",
        IoKind::Switch => "Chave: clique para ligar ou desligar",
        IoKind::Selector { .. } => "Seletora: clique na posição desejada",
        IoKind::Potentiometer => "Potenciômetro: arraste de 0 a 100",
        IoKind::Lamp => "Lâmpada",
        IoKind::Buzzer => "Buzina",
        IoKind::Display => "Display numérico",
        IoKind::Motor => "Motor",
        IoKind::Cylinder { .. } => "Cilindro de simples ação com retorno por mola",
    }
}

impl Scene<'_> {
    pub(super) fn free(&self) {
        let Some(panel) = self.sim.panel.as_ref() else {
            self.text(200.0, 112.0, "Painel de E/S livre", 15.0, INK);
            return;
        };
        if panel.elements.is_empty() {
            self.text(200.0, 108.0, "Painel de E/S livre", 15.0, INK);
            self.text(
                200.0,
                130.0,
                "Adicione botões, lâmpadas e motores abaixo",
                11.0,
                SUB,
            );
            return;
        }
        for (element, cell) in panel.elements.iter().zip(layout(panel.elements.len())) {
            self.device(element, cell);
        }
    }

    fn device(&self, element: &IoElement, cell: Cell) {
        let name = intern(&element.name);
        self.fill(
            cell.x + 2.0,
            cell.y + 2.0,
            cell.w - 4.0,
            cell.h - 4.0,
            6.0,
            Color::from_white_alpha(120),
        );
        match element.kind {
            IoKind::Button { form, latching } => self.dev_button(name, cell, form, latching),
            IoKind::Switch => self.dev_switch(name, cell),
            IoKind::Selector { positions } => self.dev_selector(name, cell, positions),
            IoKind::Potentiometer => self.potentiometer(name, cell),
            IoKind::Lamp => self.dev_lamp(name, cell),
            IoKind::Buzzer => self.buzzer(name, cell),
            IoKind::Display => self.display(name, cell),
            IoKind::Motor => self.motor_device(name, cell),
            IoKind::Cylinder { limit_switches } => self.cylinder_device(name, cell, limit_switches),
        }
        self.text(
            cell.center_x(),
            cell.y + cell.h - 8.0,
            &element.name,
            9.5,
            INK,
        );
        if !matches!(element.kind, IoKind::Selector { .. }) && !is_control(element.kind) {
            self.inspect(
                name,
                (cell.x + 2.0, cell.y + 2.0, cell.w - 4.0, cell.h - 16.0),
                tip(element.kind),
            );
        }
    }

    fn control_bool(&self, name: &str) -> bool {
        self.held(name)
    }

    fn icon_zone(&self, key: &'static str, cell: Cell, sense: Sense, tip: &str) -> Response {
        self.zone(
            key,
            self.rect(cell.x + 3.0, cell.y + 3.0, cell.w - 6.0, cell.h - 18.0),
            sense,
            tip,
        )
    }

    fn dev_button(&self, name: &'static str, cell: Cell, form: ContactForm, latching: bool) {
        let kind = IoKind::Button { form, latching };
        let r = self.icon_zone(name, cell, Sense::click(), tip(kind));
        // The control value is the device position: true while pressed/operated, whatever the
        // contact form; the terminal strip turns that position into the field signal.
        let pressed = self.control_bool(name);
        if latching {
            if r.clicked() {
                self.push(Touch::Set(name, Value::Bool(!pressed)));
            }
        } else {
            self.momentary(name, &r, pressed);
        }
        let radius = (cell.unit() * 0.3).clamp(7.0, 17.0);
        let contact = match form {
            ContactForm::NormallyOpen => Contact::Open,
            ContactForm::NormallyClosed => Contact::Closed,
        };
        self.cap(
            cell.center_x(),
            cell.icon_y(),
            radius,
            contact,
            pressed,
            r.hovered(),
        );
        let tag = match (form, latching) {
            (ContactForm::NormallyOpen, false) => "NA",
            (ContactForm::NormallyClosed, false) => "NF",
            (ContactForm::NormallyOpen, true) => "NA ret.",
            (ContactForm::NormallyClosed, true) => "NF ret.",
        };
        self.text(cell.center_x(), cell.y + 9.0, tag, 8.5, SUB);
    }

    /// Hold the contact while the pointer is down; release after the minimum hold time. Only the
    /// view that took the press releases it, so a second view of the same panel (the sidebar next
    /// to the enlarged plant) cannot cut a hold short while the button is still down.
    fn momentary(&self, name: &'static str, r: &Response, operated: bool) {
        let id = Id::unique(("free_hold", name));
        let now = (self.sim.now_ms, self.ui.input(|i| i.time));
        if r.is_pointer_button_down_on() {
            if !operated {
                self.ctx
                    .data_mut(|d| d.insert_temp(id, (now.0, now.1, r.id)));
                self.push(Touch::Set(name, Value::Bool(true)));
            }
        } else if operated {
            let (since_ms, since_s, owner) = self
                .ctx
                .data(|d| d.get_temp::<(u64, f64, Id)>(id))
                .unwrap_or((0, 0.0, r.id));
            let held_elsewhere = owner != r.id && self.ctx.input(|i| i.pointer.primary_down());
            if held_elsewhere {
                return;
            }
            if now.0.saturating_sub(since_ms) >= MIN_HOLD_MS || now.1 - since_s >= MAX_HOLD_S {
                self.push(Touch::Set(name, Value::Bool(false)));
            } else {
                self.ctx.request_repaint();
            }
        }
    }

    fn dev_switch(&self, name: &'static str, cell: Cell) {
        let r = self.icon_zone(name, cell, Sense::click(), tip(IoKind::Switch));
        let on = self.control_bool(name);
        if r.clicked() {
            self.push(Touch::Set(name, Value::Bool(!on)));
        }
        let (cx, cy) = (cell.center_x(), cell.icon_y());
        let face = if r.hovered() {
            mix(if on { LIVE } else { SUB }, WHITE, 0.2)
        } else if on {
            LIVE
        } else {
            SUB
        };
        self.fill(cx - 13.0, cy - 9.0, 26.0, 18.0, 9.0, face);
        let knob = self.ease(&format!("sw{name}"), if on { 1.0 } else { 0.0 }, 0.12);
        self.dot(cx - 5.0 + 10.0 * knob, cy, 6.5, WHITE);
        self.text(cx, cell.y + 9.0, if on { "1" } else { "0" }, 8.5, SUB);
    }

    fn dev_selector(&self, name: &'static str, cell: Cell, positions: u8) {
        let positions = usize::from(positions);
        let (cx, cy) = (cell.center_x(), cell.icon_y() + 6.0);
        let radius = (cell.unit() * 0.3).clamp(9.0, 20.0);
        let ports: Vec<&'static str> = (1..=positions)
            .map(|n| intern(&format!("{name}_{n}")))
            .collect();
        let current = ports.iter().position(|p| self.control_bool(p)).unwrap_or(0);
        let angle = |n: usize| {
            let t = if positions > 1 {
                n as f32 / (positions - 1) as f32
            } else {
                0.5
            };
            (-150.0 + 120.0 * t).to_radians()
        };
        self.dot(cx, cy, radius + 2.0, INK);
        self.dot(cx, cy, radius, mix(STEEL, WHITE, 0.4));
        for (n, port) in ports.iter().enumerate() {
            let (sx, sy) = (
                cx + angle(n).cos() * (radius + 7.0),
                cy + angle(n).sin() * (radius + 7.0),
            );
            let r = self.zone(
                port,
                Rect::from_center_size(self.xy(sx, sy), vec2(16.0, 16.0) * self.z),
                Sense::click(),
                &format!("Posição {}", n + 1),
            );
            if r.clicked() {
                for (k, other) in ports.iter().enumerate() {
                    self.push(Touch::Set(other, Value::Bool(k == n)));
                }
            }
            self.dot(
                sx,
                sy,
                3.0,
                if n == current {
                    LIVE
                } else if r.hovered() {
                    BLUE
                } else {
                    SUB
                },
            );
            self.text(sx, sy - 7.0, n + 1, 7.0, SUB);
        }
        let a = angle(current);
        self.line(
            (cx, cy),
            (cx + a.cos() * radius, cy + a.sin() * radius),
            4.0,
            INK,
        );
        self.dot(cx, cy, 3.0, INK);
    }

    fn potentiometer(&self, name: &'static str, cell: Cell) {
        let width = cell.w - 24.0;
        let value = self.signal(name);
        self.slider(
            name,
            (cell.x + 12.0, cell.icon_y() + 4.0, width),
            100.0,
            tip(IoKind::Potentiometer),
        );
        self.text(
            cell.center_x(),
            cell.y + 12.0,
            format!("{value:.0}"),
            10.0,
            INK,
        );
    }

    fn dev_lamp(&self, name: &'static str, cell: Cell) {
        let lit = self.on(name);
        let (cx, cy) = (cell.center_x(), cell.icon_y());
        let radius = (cell.unit() * 0.28).clamp(7.0, 15.0);
        if lit {
            self.dot(cx, cy, radius + 5.0, mix(WARM, PALE, 0.6));
        }
        self.dot(cx, cy, radius + 2.0, INK);
        self.dot(
            cx,
            cy,
            radius,
            if lit { WARM } else { mix(WARM, PALE, 0.75) },
        );
        if lit {
            self.dot(cx - radius * 0.3, cy - radius * 0.3, radius * 0.25, WHITE);
        }
    }

    fn buzzer(&self, name: &'static str, cell: Cell) {
        let on = self.on(name);
        let (cx, cy) = (cell.center_x() - 4.0, cell.icon_y());
        self.fill(cx - 9.0, cy - 7.0, 9.0, 14.0, 2.0, INK);
        self.poly(
            &[
                (cx, cy - 7.0),
                (cx + 10.0, cy - 13.0),
                (cx + 10.0, cy + 13.0),
                (cx, cy + 7.0),
            ],
            if on { RED } else { SUB },
        );
        if on {
            let phase = (self.time() * 4.0).fract();
            for i in 0..2 {
                let k = (phase + i as f32 * 0.5).fract();
                let reach = 6.0 + 12.0 * k;
                for s in [-1.0, 1.0] {
                    self.line(
                        (cx + 14.0 + reach * 0.5, cy + s * reach * 0.6),
                        (cx + 14.0 + reach, cy + s * reach * 0.9),
                        1.6,
                        mix(RED, PALE, k),
                    );
                }
            }
        }
    }

    fn display(&self, name: &'static str, cell: Cell) {
        let value = self.signal(name);
        let (cx, cy) = (cell.center_x(), cell.icon_y());
        let w = (cell.w - 16.0).min(80.0);
        self.fill(cx - w * 0.5, cy - 11.0, w, 22.0, 3.0, INK);
        let text = if value.fract() == 0.0 {
            format!("{value:.0}")
        } else {
            format!("{value:.1}")
        };
        self.text(cx, cy, text, 13.0, Color::from_rgb(120, 235, 190));
    }

    fn motor_device(&self, name: &'static str, cell: Cell) {
        let speed = self.state(&format!("{name}_speed"));
        let (cx, cy) = (cell.center_x(), cell.icon_y());
        let radius = (cell.unit() * 0.3).clamp(8.0, 20.0);
        self.dot(
            cx,
            cy,
            radius + 5.0,
            if self.on(name) { TEAL } else { STEEL },
        );
        self.rotor(cx, cy, radius, self.time() * speed * 0.14);
        self.text(cx, cell.y + 9.0, format!("{speed:.0}%"), 8.5, SUB);
    }

    fn cylinder_device(&self, name: &'static str, cell: Cell, limit_switches: bool) {
        let position = self.state(&format!("{name}_pos"));
        let (cx, cy) = (cell.center_x(), cell.icon_y());
        let body = (cell.w * 0.45).min(48.0);
        let stroke = (cell.w * 0.3).min(32.0);
        let left = cx - (body + stroke) * 0.5;
        self.fill(left, cy - 7.0, body, 14.0, 3.0, DEEP);
        let tip_x = left + body + stroke * position;
        self.line((left + body, cy), (tip_x, cy), 4.0, STEEL);
        self.fill(tip_x - 2.0, cy - 8.0, 4.0, 16.0, 1.0, INK);
        if limit_switches {
            for (key, x) in [("ret", left + 2.0), ("ext", left + body - 2.0)] {
                let lit = self.on(&format!("{name}_{key}"));
                self.dot(x, cy + 11.0, 3.2, INK);
                self.dot(x, cy + 11.0, 2.2, if lit { LIVE } else { LINE });
            }
        }
    }
}

fn is_control(kind: IoKind) -> bool {
    matches!(
        kind,
        IoKind::Button { .. } | IoKind::Switch | IoKind::Potentiometer
    )
}

#[cfg(test)]
mod tests {
    use super::{Touch, layout};
    use clp_core::Value;
    use clp_plant::{ContactForm, IoElement, IoKind};
    use clp_scenario::{Project, Simulation};
    use eframe::egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, vec2};

    type Result = std::result::Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn cells_stay_inside_the_scene_without_overlapping() {
        for count in 1..=64 {
            let cells = layout(count);
            assert_eq!(cells.len(), count);
            for (i, a) in cells.iter().enumerate() {
                assert!(a.x >= 0.0 && a.y >= 0.0, "{count}: {a:?}");
                assert!(a.x + a.w <= 400.01 && a.y + a.h <= 246.01, "{count}: {a:?}");
                assert!(a.w >= 30.0 && a.h >= 28.0, "{count}: cells too small {a:?}");
                for b in &cells[i + 1..] {
                    let apart = a.x + a.w <= b.x + 0.01
                        || b.x + b.w <= a.x + 0.01
                        || a.y + a.h <= b.y + 0.01
                        || b.y + b.h <= a.y + 0.01;
                    assert!(apart, "{count}: {a:?} overlaps {b:?}");
                }
            }
        }
        assert!(layout(0).is_empty());
    }

    fn sim_with(kind: IoKind) -> std::result::Result<Simulation, Box<dyn std::error::Error>> {
        let mut project = Project::free("Teste", "iec")?;
        project.add_io(IoElement::new("dev", kind))?;
        Ok(Simulation::new(&project)?)
    }

    fn frame(ctx: &Context, sim: &Simulation, time: f64, events: Vec<Event>) -> Vec<Touch> {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut touches = Vec::new();
        let mut out = ctx.run_ui(input, |ui| {
            touches = crate::plant_view::draw(ui, "free", sim)
        });
        out.textures_delta.clear();
        touches
    }

    fn button(at: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    /// The only device of a one-device panel sits at the middle of the scene.
    const MIDDLE: Pos2 = Pos2::new(200.0, 116.0);

    fn apply(sim: &mut Simulation, touches: &[Touch]) -> Result {
        for touch in touches {
            if let Touch::Set(name, value) = touch {
                sim.plant.set_control(name, *value)?;
            }
        }
        Ok(())
    }

    #[test]
    fn a_pushbutton_holds_while_pressed_and_lets_go_after_a_short_hold() -> Result {
        for form in [ContactForm::NormallyOpen, ContactForm::NormallyClosed] {
            let mut sim = sim_with(IoKind::Button {
                form,
                latching: false,
            })?;
            let ctx = Context::default();
            frame(&ctx, &sim, 0.0, vec![Event::PointerMoved(MIDDLE)]);
            let touches = frame(&ctx, &sim, 0.05, vec![button(MIDDLE, true)]);
            assert_eq!(touches, [Touch::Set("dev", Value::Bool(true))], "{form:?}");
            apply(&mut sim, &touches)?;
            let touches = frame(&ctx, &sim, 0.10, vec![button(MIDDLE, false)]);
            assert!(touches.is_empty(), "too soon to let go: {touches:?}");
            let touches = frame(&ctx, &sim, 1.5, vec![]);
            assert_eq!(touches, [Touch::Set("dev", Value::Bool(false))], "{form:?}");
        }
        Ok(())
    }

    #[test]
    fn latching_buttons_and_switches_toggle_on_click() -> Result {
        for kind in [
            IoKind::Button {
                form: ContactForm::NormallyOpen,
                latching: true,
            },
            IoKind::Button {
                form: ContactForm::NormallyClosed,
                latching: true,
            },
            IoKind::Switch,
        ] {
            let mut sim = sim_with(kind)?;
            let ctx = Context::default();
            for (round, expected) in [true, false].into_iter().enumerate() {
                let t = round as f64;
                frame(&ctx, &sim, t, vec![Event::PointerMoved(MIDDLE)]);
                frame(&ctx, &sim, t + 0.05, vec![button(MIDDLE, true)]);
                let touches = frame(&ctx, &sim, t + 0.10, vec![button(MIDDLE, false)]);
                assert_eq!(
                    touches,
                    [Touch::Set("dev", Value::Bool(expected))],
                    "{kind:?}"
                );
                apply(&mut sim, &touches)?;
            }
        }
        Ok(())
    }

    #[test]
    fn a_selector_closes_only_the_clicked_position() -> Result {
        let sim = sim_with(IoKind::Selector { positions: 3 })?;
        let ctx = Context::default();
        let at = Pos2::new(200.0, 95.0);
        frame(&ctx, &sim, 0.0, vec![Event::PointerMoved(at)]);
        frame(&ctx, &sim, 0.05, vec![button(at, true)]);
        let touches = frame(&ctx, &sim, 0.10, vec![button(at, false)]);
        assert_eq!(
            touches,
            [
                Touch::Set("dev_1", Value::Bool(false)),
                Touch::Set("dev_2", Value::Bool(true)),
                Touch::Set("dev_3", Value::Bool(false)),
            ]
        );
        Ok(())
    }

    #[test]
    fn the_potentiometer_slider_sets_a_value_between_zero_and_one_hundred() -> Result {
        let sim = sim_with(IoKind::Potentiometer)?;
        let ctx = Context::default();
        let at = Pos2::new(200.0, 120.0);
        frame(&ctx, &sim, 0.0, vec![Event::PointerMoved(at)]);
        frame(&ctx, &sim, 0.05, vec![button(at, true)]);
        let touches = frame(&ctx, &sim, 0.10, vec![button(at, false)]);
        assert!(
            touches.iter().any(
                |t| matches!(t, Touch::Set("dev", Value::Real(v)) if (45.0..=55.0).contains(v))
            ),
            "{touches:?}"
        );
        Ok(())
    }

    #[test]
    fn every_device_kind_and_fault_renders() -> Result {
        let mut project = Project::free("Tudo", "iec")?;
        for (n, kind) in clp_plant::IoKind::CATALOG.into_iter().enumerate() {
            project.add_io(IoElement::new(format!("dev{n}"), kind))?;
        }
        let mut sim = Simulation::new(&project)?;
        sim.mode(clp_core::Mode::Run)?;
        let ctx = Context::default();
        let clean = frame(&ctx, &sim, 0.0, vec![]);
        assert!(clean.is_empty());
        for port in sim.plant.ports().to_vec() {
            for fault in clp_plant::Fault::PORT_FAULTS {
                if fault.allowed(&port) {
                    sim.inject(port.name, Some(fault))?;
                    frame(&ctx, &sim, 0.1, vec![]);
                    sim.inject(port.name, None)?;
                }
            }
        }
        Ok(())
    }
}
