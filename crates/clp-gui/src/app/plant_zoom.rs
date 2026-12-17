//! Enlarged plant: a floating window or a full-screen overlay with zoom, pan, and labels that
//! pair each sensor and actuator with its tag and address. It also owns the shared routine that
//! draws a plant and applies what the student does on it, used by the side panel too.
use super::*;
use crate::plant_view::{
    self, HEIGHT, Info, LabelMode, Options, Placement, PortInfo, Touch, WIDTH,
};
use clp_core::Address;
use eframe::egui::{Id, Pos2, Rect, Sense};

const ZOOM_MIN: f32 = 0.5;
const ZOOM_MAX: f32 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Mode {
    #[default]
    Closed,
    Window,
    Full,
}

/// View state of the enlarged plant. `zoom` 1.0 fits the drawing in its frame.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PlantZoom {
    pub mode: Mode,
    pub zoom: f32,
    pub pan: egui::Vec2,
    pub labels: LabelMode,
}

impl Default for PlantZoom {
    fn default() -> Self {
        Self {
            mode: Mode::Closed,
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
            labels: LabelMode::Tag,
        }
    }
}

impl PlantZoom {
    pub fn reset_view(&mut self) {
        self.zoom = 1.0;
        self.pan = egui::Vec2::ZERO;
    }

    /// Esc leaves the full-screen overlay and goes back to the floating window.
    pub fn leave_full(&mut self) {
        if self.mode == Mode::Full {
            self.mode = Mode::Window;
        }
    }
}

/// Origin of the board after zooming from `scale` to `next` while `anchor` stays under the cursor.
fn zoom_origin(origin: Pos2, anchor: Pos2, scale: f32, next: f32) -> Pos2 {
    anchor - (anchor - origin) * (next / scale)
}

/// Keep at least `keep` pixels of the board inside the viewport so it cannot be lost.
fn clamp_origin(origin: Pos2, viewport: Rect, size: egui::Vec2, keep: f32) -> Pos2 {
    let keep = keep.min(size.x).min(size.y);
    Pos2::new(
        origin
            .x
            .clamp(viewport.left() + keep - size.x, viewport.right() - keep),
        origin
            .y
            .clamp(viewport.top() + keep - size.y, viewport.bottom() - keep),
    )
}

impl Workbench {
    pub(super) fn plant_zoom_open(&self) -> bool {
        self.plant_zoom.mode != Mode::Closed
    }

    pub(super) fn plant_zoom_toggle(&mut self) {
        self.plant_zoom.mode = if self.plant_zoom.mode == Mode::Closed {
            Mode::Window
        } else {
            Mode::Closed
        };
    }

    /// Tag, address and Ladder networks of every wired port.
    fn plant_info(&self) -> Info {
        let sim = &self.sim;
        let tags: Vec<(Address, &String)> = sim
            .tags
            .keys()
            .filter_map(|name| {
                clp_ladder::resolve(&sim.profile, &sim.tags, name)
                    .ok()
                    .map(|a| (a, name))
            })
            .collect();
        sim.links
            .iter()
            .map(|(port, &addr)| {
                let mut rungs = self.references.readers(addr);
                rungs.extend(self.references.writers(addr));
                rungs.sort_unstable();
                rungs.dedup();
                let info = PortInfo {
                    tag: tags
                        .iter()
                        .find(|(a, _)| *a == addr)
                        .map(|(_, name)| (*name).clone()),
                    address: sim.profile.format(addr),
                    rungs,
                };
                (port.clone(), info)
            })
            .collect()
    }

    /// Port of the plant that matches the address hovered in the Ladder or a table.
    fn plant_highlight(&self) -> Option<String> {
        let target = self.hovered_address?;
        self.sim
            .links
            .iter()
            .find(|(_, a)| grid::same_instance(**a, target))
            .map(|(port, _)| port.clone())
    }

    /// Draw the plant in `placement`, then pass hover and clicks on to the Ladder and the controls.
    pub(super) fn plant_canvas(
        &mut self,
        ui: &mut Ui,
        plant: &str,
        placement: Placement,
        labels: LabelMode,
    ) {
        let highlight = self.plant_highlight();
        let info = self.plant_info();
        let options = Options {
            highlight: highlight.as_deref(),
            show_faults: self.hunt.active.is_none(),
            placement,
            info: Some(&info),
            labels,
        };
        let report = plant_view::draw_with(ui, plant, &self.sim, &options);
        if let Some(port) = report.hovered
            && let Some(&addr) = self.sim.links.get(port)
        {
            self.next_hovered_address = Some(addr);
        }
        if let Some(port) = report.inspected
            && let Some(&addr) = self.sim.links.get(port)
        {
            // The Ladder is behind the full-screen overlay: go back to the window to show it.
            self.plant_zoom.leave_full();
            self.jump_to_address(addr);
            let now = ui.input(|i| i.time);
            self.open_equipment_at_plant(plant, port, now);
        }
        for touch in report.touches {
            match touch {
                Touch::Press(name) => self.press(name),
                Touch::Set(name, value) => {
                    self.release_at.remove(name);
                    self.control(name, value);
                }
            }
        }
    }

    /// The enlarged plant, as a floating window or a full-screen overlay.
    pub(super) fn plant_zoom_ui(&mut self, ctx: &egui::Context) {
        match self.plant_zoom.mode {
            Mode::Closed => {}
            Mode::Window => {
                let mut open = true;
                let screen = ctx.content_rect();
                let width = (screen.width() - 40.0).clamp(300.0, 660.0);
                let height = (screen.height() - 40.0).clamp(220.0, 480.0);
                egui::Window::new("Planta ampliada")
                    .id(Id::unique("plant_zoom_window"))
                    .open(&mut open)
                    .fade_in(false)
                    .collapsible(false)
                    .resizable(true)
                    .default_size(vec2(width, height))
                    // Right side by default, so the Ladder stays in view for the cross-highlight.
                    .default_pos(egui::pos2(
                        (screen.right() - width - 20.0).max(screen.left() + 8.0),
                        90.0_f32
                            .min(screen.bottom() - height - 12.0)
                            .max(screen.top() + 8.0),
                    ))
                    .show(ctx, |ui| self.plant_zoom_body(ui));
                if !open {
                    self.plant_zoom.mode = Mode::Closed;
                }
            }
            Mode::Full => {
                let p = palette_of(ctx);
                let screen = ctx.content_rect();
                egui::Area::new(Id::unique("plant_zoom_full"))
                    .order(egui::Order::Middle)
                    .fade_in(false)
                    .fixed_pos(screen.min)
                    .show(ctx, |ui| {
                        Frame::NONE
                            .fill(p.paper)
                            .inner_margin(Margin::symmetric(14, 10))
                            .show(ui, |ui| {
                                ui.set_min_size(screen.size() - vec2(28.0, 20.0));
                                ui.set_max_size(screen.size() - vec2(28.0, 20.0));
                                self.plant_zoom_body(ui);
                            });
                    });
            }
        }
    }

    fn plant_zoom_body(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        let Ok((name, plant)) = self
            .editor
            .project
            .scenario()
            .map(|s| (s.name.to_string(), s.plant.to_string()))
        else {
            return;
        };
        let full = self.plant_zoom.mode == Mode::Full;
        let mut zoom_step = 1.0_f32;
        ui.horizontal_wrapped(|ui| {
            if !name.is_empty() {
                ui.label(label(&name, 15.0, p.ink));
            }
            if !self.sim.plant.powered() {
                ui.label(label("Sem energia", 12.0, p.red));
            }
            if !name.is_empty() || !self.sim.plant.powered() {
                ui.separator();
            }
            if ui
                .button("−")
                .on_hover_text("Diminuir (Ctrl + roda do mouse)")
                .clicked()
            {
                zoom_step = 1.0 / 1.25;
            }
            ui.label(label(
                format!("{:.0}%", self.plant_zoom.zoom * 100.0),
                13.0,
                p.sub,
            ));
            if ui
                .button("+")
                .on_hover_text("Aumentar (Ctrl + roda do mouse)")
                .clicked()
            {
                zoom_step = 1.25;
            }
            if ui
                .button("Ajustar")
                .on_hover_text("Cabe tudo na janela. Duplo clique no fundo faz o mesmo.")
                .clicked()
            {
                self.plant_zoom.reset_view();
            }
            ui.separator();
            for (mode, text, tip) in [
                (LabelMode::Off, "Sem rótulos", "Só o desenho"),
                (
                    LabelMode::Tag,
                    "TAG · endereço",
                    "Cada sensor e atuador mostra a tag do programa e o endereço no CLP",
                ),
                (
                    LabelMode::Full,
                    "Com nomes",
                    "Acrescenta o nome do equipamento acima da tag",
                ),
            ] {
                if ui
                    .selectable_label(self.plant_zoom.labels == mode, text)
                    .on_hover_text(tip)
                    .clicked()
                {
                    self.plant_zoom.labels = mode;
                }
            }
            ui.separator();
            if ui
                .button(if full {
                    "Voltar à janela"
                } else {
                    "Tela cheia"
                })
                .on_hover_text(if full {
                    "Esc"
                } else {
                    "Ocupa a tela toda. Esc volta à janela."
                })
                .clicked()
            {
                self.plant_zoom.mode = if full { Mode::Window } else { Mode::Full };
            }
            if full && ui.button("Fechar").clicked() {
                self.plant_zoom.mode = Mode::Closed;
            }
        });
        if self.plant_zoom.labels != LabelMode::Off {
            ui.horizontal_wrapped(|ui| {
                ui.label(label("●", 12.0, Color32::from_rgb(37, 99, 235)));
                ui.label(label("Entrada: o campo avisa o CLP", 12.0, p.sub));
                ui.label(label("●", 12.0, Color32::from_rgb(217, 119, 6)));
                ui.label(label("Saída: o CLP aciona o campo", 12.0, p.sub));
                self.explain(
                    ui,
                    "Passe o mouse num equipamento para ver as redes que o usam.",
                    12.0,
                    p.sub,
                );
            });
        }
        // The free panel operates its own devices on the drawing: nothing to list here.
        if self.editor.project.panel.is_none() {
            egui::CollapsingHeader::new(label("Comandos da planta", 12.0, p.sub))
                .id_salt("plant_zoom_controls")
                .default_open(false)
                .show(ui, |ui| self.controls(ui));
        }
        ui.add_space(4.0);
        let size = ui.available_size().max(vec2(160.0, 100.0));
        let (viewport, background) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let fit = (viewport.width() / WIDTH).min(viewport.height() / HEIGHT);
        let board = |scale: f32| vec2(WIDTH, HEIGHT) * scale;
        let scale = fit * self.plant_zoom.zoom;
        let mut origin = viewport.center() - board(scale) * 0.5 + self.plant_zoom.pan;
        let mut next = self.plant_zoom.zoom * zoom_step;
        // Not `background.hovered()`: equipment and labels sit on top and would swallow the wheel.
        if ui.rect_contains_pointer(viewport) {
            let wheel = ui.input(|i| i.zoom_delta());
            if (wheel - 1.0).abs() > f32::EPSILON {
                next = self.plant_zoom.zoom * wheel;
            }
        }
        let anchor = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|pos| viewport.contains(*pos) && zoom_step == 1.0)
            .unwrap_or_else(|| viewport.center());
        let next = next.clamp(ZOOM_MIN, ZOOM_MAX);
        if (next - self.plant_zoom.zoom).abs() > f32::EPSILON {
            origin = zoom_origin(origin, anchor, scale, fit * next);
            self.plant_zoom.zoom = next;
        }
        let scale = fit * self.plant_zoom.zoom;
        if background.dragged() {
            origin += background.drag_delta();
        }
        origin = clamp_origin(origin, viewport, board(scale), 80.0);
        self.plant_zoom.pan = origin - (viewport.center() - board(scale) * 0.5);
        if background.double_clicked() {
            self.plant_zoom.reset_view();
        }
        let mut canvas = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(viewport)
                .layout(Layout::top_down(Align::Min)),
        );
        canvas.set_clip_rect(viewport.intersect(ui.clip_rect()));
        let labels = self.plant_zoom.labels;
        self.plant_canvas(
            &mut canvas,
            &plant,
            Placement::Free {
                viewport,
                origin,
                scale,
            },
            labels,
        );
    }
}

fn palette_of(ctx: &egui::Context) -> Palette {
    if ctx.global_style().visuals.dark_mode {
        DARK
    } else {
        LIGHT
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::BufWriter, path::Path};

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn theme_of(dark: bool) -> egui::ThemePreference {
        if dark {
            egui::ThemePreference::Dark
        } else {
            egui::ThemePreference::Light
        }
    }

    fn shot(app: &mut Workbench, dark: bool, path: &Path) -> TestResult {
        let (w, h) = (1280, 800);
        let mut renderer = crate::capture::Renderer::new(w, h, dark)?;
        let pixels = renderer.render(app, 4)?;
        let mut encoder =
            png::Encoder::new(BufWriter::new(fs::File::create(path)?), w as u32, h as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(pixels)?;
        Ok(())
    }

    /// Documentation captures of the enlarged plant, both themes: `CLPSIM_PLANT_SHOTS=/tmp/x`.
    #[test]
    fn render_enlarged_plants() -> TestResult {
        let Some(folder) = std::env::var_os("CLPSIM_PLANT_SHOTS") else {
            return Ok(());
        };
        fs::create_dir_all(&folder)?;
        let only = std::env::var("CLPSIM_PLANT_ONLY").ok();
        for (plant, _) in clp_plant::PLANTS {
            if only.as_deref().is_some_and(|o| o != plant) {
                continue;
            }
            for (dark, theme) in [(false, "claro"), (true, "escuro")] {
                let mut app = Workbench::new(super::super::new_project::template("iec", plant)?)?;
                app.theme = theme_of(dark);
                app.plant_zoom.mode = Mode::Full;
                app.plant_zoom.labels = LabelMode::Full;
                shot(
                    &mut app,
                    dark,
                    &Path::new(&folder).join(format!("{plant}-{theme}.png")),
                )?;
            }
        }
        Ok(())
    }

    /// The window next to the Ladder while an address is hovered: `CLPSIM_PLANT_SHOTS=/tmp/x`.
    #[test]
    fn render_cross_highlight() -> TestResult {
        let Some(folder) = std::env::var_os("CLPSIM_PLANT_SHOTS") else {
            return Ok(());
        };
        fs::create_dir_all(&folder)?;
        for (dark, theme) in [(false, "claro"), (true, "escuro")] {
            let lesson = clp_scenario::LESSONS
                .iter()
                .find(|l| l.id == "tank")
                .ok_or("missing tank lesson")?;
            let mut app = Workbench::new(lesson.project()?)?;
            app.theme = theme_of(dark);
            app.plant_zoom.mode = Mode::Window;
            let (w, h) = (1280, 800);
            let mut renderer = crate::capture::Renderer::new(w, h, dark)?;
            renderer.render(&mut app, 4)?;
            let used = app
                .sim
                .links
                .values()
                .copied()
                .find(|a| !app.references.readers(*a).is_empty())
                .ok_or("no linked address is used by the program")?;
            app.hovered_address = Some(used);
            let pixels = renderer.render(&mut app, 1)?;
            let path = Path::new(&folder).join(format!("cruzado-{theme}.png"));
            let mut encoder =
                png::Encoder::new(BufWriter::new(fs::File::create(path)?), w as u32, h as u32);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.write_header()?.write_image_data(pixels)?;
        }
        Ok(())
    }

    #[test]
    fn escape_steps_back_from_full_screen_to_the_window_and_no_further() {
        let mut zoom = PlantZoom {
            mode: Mode::Full,
            ..PlantZoom::default()
        };
        zoom.leave_full();
        assert_eq!(zoom.mode, Mode::Window);
        zoom.leave_full();
        assert_eq!(zoom.mode, Mode::Window);
    }

    #[test]
    fn the_toggle_opens_and_closes_the_window() -> TestResult {
        let mut app = Workbench::new(super::super::new_project::template("iec", "tank")?)?;
        assert_eq!(app.plant_zoom.mode, Mode::Closed);
        app.plant_zoom_toggle();
        assert_eq!(app.plant_zoom.mode, Mode::Window);
        app.plant_zoom_toggle();
        assert_eq!(app.plant_zoom.mode, Mode::Closed);
        Ok(())
    }

    #[test]
    fn plant_info_gives_every_wired_port_its_tag_and_address() -> TestResult {
        let app = Workbench::new(super::super::new_project::template("iec", "tank")?)?;
        let info = app.plant_info();
        assert!(!info.is_empty());
        let level = info.get("level").ok_or("level is not wired")?;
        assert_eq!(level.tag.as_deref(), Some("LEVEL"));
        assert!(level.address.starts_with('%'), "{}", level.address);
        Ok(())
    }

    #[test]
    fn hovering_an_address_highlights_its_equipment() -> TestResult {
        let mut app = Workbench::new(super::super::new_project::template("iec", "tank")?)?;
        let addr = *app.sim.links.get("pump").ok_or("pump is not wired")?;
        app.hovered_address = Some(addr);
        assert_eq!(app.plant_highlight().as_deref(), Some("pump"));
        app.hovered_address = None;
        assert_eq!(app.plant_highlight(), None);
        Ok(())
    }

    #[test]
    fn zoom_keeps_the_point_under_the_cursor_fixed() {
        let origin = Pos2::new(40.0, 30.0);
        let anchor = Pos2::new(200.0, 120.0);
        let next = zoom_origin(origin, anchor, 1.0, 2.0);
        // The scene point under the cursor is the same before and after.
        let before = (anchor - origin) / 1.0;
        let after = (anchor - next) / 2.0;
        assert!((before - after).length() < 1e-4);
    }

    #[test]
    fn the_board_cannot_leave_the_viewport() {
        let viewport = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0));
        let size = vec2(800.0, 500.0);
        let far = clamp_origin(Pos2::new(5000.0, -5000.0), viewport, size, 80.0);
        assert_eq!(far, Pos2::new(320.0, 80.0 - 500.0));
        let near = clamp_origin(Pos2::new(-100.0, -100.0), viewport, size, 80.0);
        assert_eq!(near, Pos2::new(-100.0, -100.0));
    }
}
