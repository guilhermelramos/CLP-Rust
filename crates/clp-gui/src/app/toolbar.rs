use super::icons::Icon;
use super::menubar::Tool;
use super::palette::CommandAction;
use super::*;
use egui::{Align2, CornerRadius, FontId, Response, Sense, pos2};

const BUTTON_FILL: Color32 = Color32::from_rgb(44, 76, 99);
const BUTTON_HOVER: Color32 = Color32::from_rgb(73, 109, 132);
const BUTTON_ON: Color32 = Color32::from_rgb(22, 100, 169);
const SWITCH_OFF: Color32 = Color32::from_rgb(30, 50, 66);
const GROUP_LINE: Color32 = Color32::from_rgb(70, 98, 118);
const HEIGHT: f32 = 30.0;
/// Narrower bars keep only the icons; the full names stay in the tooltips.
const LABELS_FROM: f32 = 1330.0;

/// Look of one toolbar button.
struct Btn {
    tool: Tool,
    icon: Icon,
    enabled: bool,
    selected: bool,
    badge: bool,
    disabled_reason: Option<&'static str>,
}

impl Btn {
    fn new(tool: Tool, icon: Icon) -> Self {
        Self {
            tool,
            icon,
            enabled: true,
            selected: false,
            badge: false,
            disabled_reason: None,
        }
    }
    fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    fn disabled_reason(mut self, reason: Option<&'static str>) -> Self {
        self.disabled_reason = reason;
        self
    }
    fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    fn badge(mut self, badge: bool) -> Self {
        self.badge = badge;
        self
    }
}

impl Workbench {
    pub(super) fn header(&mut self, ui: &mut Ui) {
        self.hover_tool = None;
        let p = palette(ui);
        let compact = ui.available_width() < LABELS_FROM || !self.look.toolbar_labels();
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                logo(ui, p);
                self.menu_bar(ui);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    self.project_title(ui, p);
                });
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                self.toolbar(ui, p, compact);
            });
        });
    }

    fn project_title(&mut self, ui: &mut Ui, p: Palette) {
        let title = self
            .editor
            .project
            .scenario()
            .map_or("Projeto", |s| s.name.as_str())
            .to_owned();
        let title = if self.is_free_project() {
            format!("Projeto · {title}")
        } else {
            title
        };
        let title = if self.dirty() {
            format!("{title} *")
        } else {
            title
        };
        ui.add(egui::Label::new(label(title, 14.0, p.header_fg)).truncate());
    }

    fn toolbar(&mut self, ui: &mut Ui, p: Palette, compact: bool) {
        // File.
        let ctx = ui.ctx().clone();
        let dirty = self.dirty();
        if self.tool_button(ui, compact, Btn::new(Tool::New, Icon::New)) {
            self.execute_command(&ctx, CommandAction::NewProject);
        }
        if self.tool_button(ui, compact, Btn::new(Tool::Open, Icon::Open)) {
            self.execute_command(&ctx, CommandAction::Open);
        }
        if self.tool_button(ui, compact, Btn::new(Tool::Save, Icon::Save).badge(dirty)) {
            self.execute_command(&ctx, CommandAction::Save(false));
        }
        group_gap(ui);
        // Edit.
        let (can_undo, can_redo) = self.history_availability();
        let undo_reason = (!can_undo)
            .then(|| self.history_block_reason(true))
            .flatten();
        let redo_reason = (!can_redo)
            .then(|| self.history_block_reason(false))
            .flatten();
        if self.tool_button(
            ui,
            compact,
            Btn::new(Tool::Undo, Icon::Undo)
                .enabled(can_undo)
                .disabled_reason(undo_reason),
        ) {
            self.execute_command(&ctx, CommandAction::Undo);
        }
        if self.tool_button(
            ui,
            compact,
            Btn::new(Tool::Redo, Icon::Redo)
                .enabled(can_redo)
                .disabled_reason(redo_reason),
        ) {
            self.execute_command(&ctx, CommandAction::Redo);
        }
        group_gap(ui);
        // Simulation.
        self.mode_switch(ui);
        let running = self.sim.plc.mode() == Mode::Run;
        let paused = running && self.sim.plc.paused();
        let (tool, icon) = if paused {
            (Tool::Resume, Icon::Resume)
        } else {
            (Tool::Pause, Icon::Pause)
        };
        if self.tool_button(ui, compact, Btn::new(tool, icon).enabled(running)) {
            self.execute_command(&ctx, CommandAction::PauseResume);
        }
        let mut selected = self.speed;
        let combo = ComboBox::from_id_salt("rate")
            .width(62.0)
            .selected_text(speed_name(selected))
            .show_ui(ui, |ui| {
                for speed in [Speed::Slow, Speed::Normal, Speed::Fast, Speed::Max] {
                    ui.selectable_value(&mut selected, speed, speed_name(speed));
                }
            });
        self.feature_rects.insert(
            super::cards_view::feature_for_tool(Tool::Speed).to_owned(),
            combo.response.rect,
        );
        self.tool_tip(combo.response, Tool::Speed, None);
        self.set_speed(selected);
        let time = format!(
            "{:02}:{:05.2}",
            self.sim.now_ms / 60_000,
            (self.sim.now_ms % 60_000) as f64 / 1000.0
        );
        let clock = ui.label(
            RichText::new(time)
                .font(FontId::monospace(16.0))
                .color(p.header_fg),
        );
        self.feature_rects.insert(
            super::cards_view::feature_for_tool(Tool::Clock).to_owned(),
            clock.rect,
        );
        self.tool_tip(clock, Tool::Clock, None);
        group_gap(ui);
        // Debug.
        let (step_resp, step_clicked) =
            self.tool_button_response(ui, compact, Btn::new(Tool::Step, Icon::Step));
        self.tutorial_anchors.step = Some(step_resp.rect);
        if step_clicked {
            self.execute_command(&ctx, CommandAction::Step);
        }
        let marked = self
            .sim
            .plc
            .breakpoints
            .contains(&self.editor.selected.rung);
        if self.tool_button(
            ui,
            compact,
            Btn::new(Tool::Breakpoint, Icon::Breakpoint).selected(marked),
        ) {
            self.execute_command(&ctx, CommandAction::ToggleBreakpoint);
        }
        let slow = self.slow_scan;
        let (phases_resp, phases_clicked) = self.tool_button_response(
            ui,
            compact,
            Btn::new(Tool::Phases, Icon::Phases).selected(slow),
        );
        self.tutorial_anchors.phases = Some(phases_resp.rect);
        if phases_clicked {
            self.execute_command(&ctx, CommandAction::TogglePhases);
        }
        group_gap(ui);
        // View.
        if self.tool_button(ui, compact, Btn::new(Tool::Theme, Icon::Theme)) {
            self.execute_command(&ctx, CommandAction::ToggleTheme);
        }
        let zoomed = self.plant_zoom_open();
        if self.tool_button(
            ui,
            compact,
            Btn::new(Tool::PlantZoom, Icon::Plant).selected(zoomed),
        ) {
            self.execute_command(&ctx, CommandAction::PlantZoom);
        }
    }

    /// Tooltip of a toolbar widget, plus the F1 and right-click path to its help card.
    fn tool_tip(
        &mut self,
        response: Response,
        tool: Tool,
        reason: Option<&'static str>,
    ) -> Response {
        let help = tool.help();
        if response.hovered() {
            self.hover_tool = Some(tool);
        }
        let long = self.look.long_tips();
        let response = response.on_hover_ui(|ui| {
            let p = palette(ui);
            ui.set_max_width(270.0);
            ui.label(label(help.name, 13.5, p.ink));
            if long {
                ui.label(RichText::new(help.what).size(13.0).color(p.ink));
            }
            if let Some(reason) = reason {
                ui.label(RichText::new(reason).size(12.5).color(p.amber));
            }
            ui.label(
                RichText::new(help.shortcut_line())
                    .monospace()
                    .size(12.0)
                    .color(p.sub),
            );
            if long {
                ui.label(
                    RichText::new("F1 ou botão direito: abre a ficha")
                        .size(11.5)
                        .color(p.sub),
                );
            }
        });
        response.context_menu(|ui| {
            if ui.button("O que é isto?    F1").clicked() {
                self.open_tool_card(tool);
                ui.close();
            }
        });
        response
    }

    /// One toolbar button with a drawn icon and, when there is room, a short label.
    fn tool_button(&mut self, ui: &mut Ui, compact: bool, btn: Btn) -> bool {
        self.tool_button_response(ui, compact, btn).1
    }

    /// Like `tool_button`, also returning the drawn response so tours can anchor to its rect.
    fn tool_button_response(&mut self, ui: &mut Ui, compact: bool, btn: Btn) -> (Response, bool) {
        let help = btn.tool.help();
        let button_label = self.look.term(help.label);
        let text_width = if compact {
            0.0
        } else {
            ui.painter()
                .layout_no_wrap(button_label.to_owned(), FontId::proportional(14.0), WHITE)
                .size()
                .x
        };
        let width = if compact {
            34.0
        } else {
            34.0 + text_width + 6.0
        };
        let (rect, response) = ui.allocate_exact_size(vec2(width, HEIGHT), Sense::click());
        let hot = response.hovered() || response.has_focus();
        let hc = palette(ui) == HIGH_CONTRAST;
        let active_fill = if hc {
            Color32::from_rgb(0, 79, 145)
        } else {
            self.look
                .accent(ui.visuals().dark_mode)
                .unwrap_or(BUTTON_ON)
        };
        let fill = match (btn.selected, hot) {
            (true, _) => active_fill,
            (false, true) if hc => Color32::from_rgb(28, 58, 84),
            (false, true) => BUTTON_HOVER,
            (false, false) if hc => Color32::from_rgb(16, 28, 40),
            (false, false) => BUTTON_FILL,
        };
        let ink = if btn.enabled {
            WHITE
        } else {
            WHITE.gamma_multiply(0.38)
        };
        let painter = ui.painter();
        painter.rect_filled(
            rect,
            5,
            if btn.enabled {
                fill
            } else {
                BUTTON_FILL.gamma_multiply(0.6)
            },
        );
        if hc && btn.enabled {
            painter.rect_stroke(
                rect,
                5,
                egui::Stroke::new(
                    2.0,
                    if btn.selected || hot {
                        HIGH_CONTRAST.blue
                    } else {
                        HIGH_CONTRAST.line
                    },
                ),
                egui::StrokeKind::Inside,
            );
        }
        let center = if compact {
            rect.center()
        } else {
            pos2(rect.left() + 17.0, rect.center().y)
        };
        btn.icon.paint(painter, center, ink);
        if btn.badge {
            painter.circle_filled(
                pos2(rect.left() + 26.0, rect.top() + 7.0),
                3.5,
                Color32::from_rgb(255, 176, 64),
            );
        }
        if !compact {
            painter.text(
                pos2(rect.left() + 31.0, rect.center().y),
                Align2::LEFT_CENTER,
                button_label,
                FontId::proportional(14.0),
                ink,
            );
        }
        self.feature_rects.insert(
            super::cards_view::feature_for_tool(btn.tool).to_owned(),
            rect,
        );
        let response = self.tool_tip(response, btn.tool, btn.disabled_reason);
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        let clicked = btn.enabled && response.clicked();
        (response, clicked)
    }

    /// PLC-style selector: three positions, the active one lit.
    fn mode_switch(&mut self, ui: &mut Ui) {
        let current = self.sim.plc.mode();
        let hc = palette(ui) == HIGH_CONTRAST;
        let segments = if hc {
            [
                (Mode::Program, "PROG", Tool::Program, HIGH_CONTRAST.amber),
                (Mode::Stop, "STOP", Tool::Stop, HIGH_CONTRAST.red),
                (Mode::Run, "RUN", Tool::Run, HIGH_CONTRAST.live),
            ]
        } else {
            [
                (Mode::Program, "PROG", Tool::Program, AMBER),
                (Mode::Stop, "STOP", Tool::Stop, RED),
                (Mode::Run, "RUN", Tool::Run, LIVE),
            ]
        };
        let mut chosen = None;
        let previous_gap = ui.spacing().item_spacing.x;
        ui.spacing_mut().item_spacing.x = 1.0;
        for (index, (mode, text, tool, color)) in segments.into_iter().enumerate() {
            let (rect, response) = ui.allocate_exact_size(vec2(60.0, HEIGHT), Sense::click());
            self.feature_rects
                .insert(super::cards_view::feature_for_tool(tool).to_owned(), rect);
            let active = current == mode;
            let radius = match index {
                0 => CornerRadius {
                    nw: 5,
                    sw: 5,
                    ne: 0,
                    se: 0,
                },
                2 => CornerRadius {
                    nw: 0,
                    sw: 0,
                    ne: 5,
                    se: 5,
                },
                _ => CornerRadius::ZERO,
            };
            let active_fill = if hc {
                match mode {
                    Mode::Program => Color32::from_rgb(94, 62, 0),
                    Mode::Stop => Color32::from_rgb(122, 22, 42),
                    Mode::Run => Color32::from_rgb(0, 86, 64),
                }
            } else {
                color
            };
            let fill = if active {
                active_fill
            } else if hc && response.hovered() {
                Color32::from_rgb(28, 58, 84)
            } else if response.hovered() {
                BUTTON_HOVER
            } else if hc {
                Color32::from_rgb(16, 28, 40)
            } else {
                SWITCH_OFF
            };
            let painter = ui.painter();
            painter.rect_filled(rect, radius, fill);
            if hc {
                painter.rect_stroke(
                    rect,
                    radius,
                    egui::Stroke::new(
                        2.0,
                        if active {
                            HIGH_CONTRAST.ink
                        } else {
                            HIGH_CONTRAST.line
                        },
                    ),
                    egui::StrokeKind::Inside,
                );
            }
            let led = pos2(rect.left() + 12.0, rect.center().y);
            painter.circle_filled(
                led,
                4.0,
                if active {
                    if hc { color } else { WHITE }
                } else if hc {
                    color.gamma_multiply(0.7)
                } else {
                    color.gamma_multiply(0.55)
                },
            );
            painter.text(
                pos2(rect.left() + 22.0, rect.center().y),
                Align2::LEFT_CENTER,
                text,
                FontId::proportional(14.5),
                if hc {
                    HIGH_CONTRAST.ink
                } else if active {
                    WHITE
                } else {
                    Color32::from_rgb(170, 192, 207)
                },
            );
            if mode == Mode::Run {
                self.tutorial_anchors.run = Some(rect);
            }
            let response = self.tool_tip(response, tool, None);
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                chosen = Some(mode);
            }
        }
        ui.spacing_mut().item_spacing.x = previous_gap;
        if let Some(mode) = chosen {
            self.mode(mode);
        }
    }

    pub(super) fn slow_scan_bar(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        let phase = self.sim.plc.phase();
        let divergences = self.image_field_divergences();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(label("Ciclo de scan:", 12.5, p.sub));
            let rung_text = match phase {
                Some(ScanPhase::ExecuteRung(k)) => format!("2. Executar rede {:02}", k + 1),
                _ => "2. Executar redes".into(),
            };
            let stages = [
                (
                    "1. Ler entradas".to_owned(),
                    phase == Some(ScanPhase::ReadInputs),
                    p.amber,
                ),
                (
                    rung_text,
                    matches!(phase, Some(ScanPhase::ExecuteRung(_))),
                    p.blue,
                ),
                (
                    "3. Escrever saídas".to_owned(),
                    phase == Some(ScanPhase::WriteOutputs),
                    p.live,
                ),
            ];
            for (idx, (text, active, accent)) in stages.into_iter().enumerate() {
                if idx > 0 {
                    ui.label(RichText::new("→").color(p.sub));
                }
                let fill = if active {
                    accent
                } else {
                    p.surface
                };
                let fg = if active { WHITE } else { p.sub };
                Frame::NONE
                    .fill(fill)
                    .stroke(Stroke::new(1.0, if active { accent } else { p.line }))
                    .corner_radius(4)
                    .inner_margin(Margin::symmetric(8, 2))
                    .show(ui, |ui| {
                        ui.label(label(text, 12.0, fg));
                    });
            }
            ui.separator();
            if ui
                .add(button("Próx. fase", p.blue))
                .on_hover_text("Avançar uma fase do scan (Shift+F10)")
                .clicked()
            {
                self.slow_scan = true;
                self.slow_auto = false;
                self.step_phase();
            }
            let auto_label = if self.slow_auto {
                "Pausar fases"
            } else {
                "Auto fases"
            };
            if ui
                .button(auto_label)
                .on_hover_text("Avançar fases automaticamente em câmera lenta")
                .clicked()
            {
                self.slow_scan = true;
                self.slow_auto = !self.slow_auto;
                self.slow_elapsed = 0.0;
                if self.slow_auto {
                    self.step_phase();
                }
            }
            if !divergences.is_empty() {
                let mut tip = String::from(
                    "A imagem de E/S do CLP difere do valor físico no campo até a fase 'Escrever saídas' (ou por forçamento):\n",
                );
                for (a, img, fld) in &divergences {
                    tip.push_str(&format!(
                        "• {}: imagem {} ≠ campo {}\n",
                        self.address_label(*a),
                        display(*img),
                        display(*fld)
                    ));
                }
                Frame::NONE
                    .fill(p.amber.gamma_multiply(0.18))
                    .stroke(Stroke::new(1.0, p.amber))
                    .corner_radius(4)
                    .inner_margin(Margin::symmetric(8, 2))
                    .show(ui, |ui| {
                        ui.label(label(
                            format!("Imagem ≠ Campo ({})", divergences.len()),
                            12.0,
                            p.amber,
                        ))
                        .on_hover_text(tip.trim_end());
                    });
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("Sair").clicked() {
                    self.exit_slow_scan();
                }
            });
        });
    }

    pub(super) fn time_travel_bar(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        let Some(entry) = self.inspected_entry().cloned() else {
            return;
        };
        let total = self.timeline.len();
        let mut idx = self
            .timeline
            .iter()
            .position(|e| e.id == entry.id)
            .unwrap_or(total.saturating_sub(1));
        let heading = if entry.powered {
            format!(
                "Voltar no tempo · t = {:.2} s (Scan {})",
                entry.time_ms as f64 / 1000.0,
                entry.scan
            )
        } else {
            format!(
                "Voltar no tempo · t = {:.2} s (Sem energia)",
                entry.time_ms as f64 / 1000.0
            )
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(label(heading, 13.0, p.amber));
            if ui
                .small_button("◀")
                .on_hover_text("Instante anterior")
                .clicked()
            {
                self.step_scrub(-1);
            }
            if total > 1 {
                let mut pos = idx;
                if ui
                    .add(egui::Slider::new(&mut pos, 0..=(total - 1)).show_value(false))
                    .changed()
                {
                    idx = pos;
                    self.scrub_id = Some(self.timeline[idx].id);
                    self.scrub_clamped = false;
                }
            }
            if ui
                .small_button("▶")
                .on_hover_text("Próximo instante")
                .clicked()
            {
                self.step_scrub(1);
            }
            let note = if self.scrub_clamped {
                "Instante mais antigo mantido no histórico (600 amostras)."
            } else if !entry.powered {
                "CLP sem energia nesse instante (saídas desligadas)."
            } else {
                "O Ladder exibe o estado gravado nesse instante."
            };
            ui.label(RichText::new(note).size(12.0).color(p.sub));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(button("Voltar ao presente", p.blue)).clicked() {
                    self.exit_time_travel();
                }
            });
        });
    }

    pub(super) fn dirty(&self) -> bool {
        self.saved != self.editor.revision
            || self.page == Page::Text && self.source != formatted_program(&self.editor.project)
    }
    pub(super) fn request_open(&mut self, project: Project, path: Option<PathBuf>) {
        self.request_open_then(project, path, AfterOpen::None);
    }
    pub(super) fn request_open_then(
        &mut self,
        project: Project,
        path: Option<PathBuf>,
        after: AfterOpen,
    ) {
        if self.dirty() {
            self.pending = Some(Pending::Open(Box::new(project), path, after));
        } else if self.load(project, path) {
            self.apply_after_open(after);
        }
    }
    pub(super) fn apply_after_open(&mut self, after: AfterOpen) {
        match after {
            AfterOpen::None => {}
            AfterOpen::NewProject => {
                self.saved = u64::MAX;
                self.tutorial = None;
                self.mode(Mode::Program);
            }
            AfterOpen::Practice => {
                self.reveal(Pane::Exercise);
                self.exercise_subtab = ExerciseTab::Verify;
                if self.exercise.is_none() {
                    self.exercise_toggle();
                }
            }
            AfterOpen::StartHunt(seed) => {
                self.start_fault_hunt(seed);
            }
            AfterOpen::StartMiniLesson(plant) => {
                self.start_mini_lesson_now(plant);
            }
        }
    }
    /// Project changes, including draft recovery, keep the student's workspace and results.
    fn carry_workspace(&mut self, app: &mut Self) {
        app.look = self.look;
        app.sync_brand();
        app.theme = self.theme;
        app.show_minimap = self.show_minimap;
        app.online = self.online;
        app.panels = std::mem::take(&mut self.panels);
        app.focus_default_monitor();
        #[cfg(not(target_arch = "wasm32"))]
        {
            app.share = self.share.take();
        }
        app.progress = std::mem::take(&mut self.progress);
        app.progress_persist = self.progress_persist;
        app.storage = self.storage.clone();
        app.recent_files = std::mem::take(&mut self.recent_files);
        app.recovery = self.recovery.take();
        app.tutorial = self.tutorial;
        app.tutorial_persist = self.tutorial_persist;
        app.challenge = self.challenge.carried();
        let mut lesson_screen = std::mem::take(&mut self.lesson_screen);
        lesson_screen.result = None;
        lesson_screen.hint_level = 0;
        lesson_screen.notice = None;
        app.lesson_screen = lesson_screen;
    }

    pub(super) fn load(&mut self, project: Project, path: Option<PathBuf>) -> bool {
        if let Some(mut app) = self.record_result(Self::new(project)) {
            self.carry_workspace(&mut app);
            if let Some(file) = path {
                app.set_path(file);
            }
            app.clear_autosave_state();
            *self = app;
            true
        } else {
            false
        }
    }

    pub(super) fn recovery_banner(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        let Some(label_text) = self.recovery.as_ref().map(|d| d.label.clone()) else {
            return;
        };
        let mut restore = false;
        let mut discard = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(label(
                format!("Sessão anterior encontrada: {label_text} (rascunho não salvo)."),
                13.5,
                p.ink,
            ));
            if ui.add(button("Recuperar sessão", p.blue)).clicked() {
                restore = true;
            }
            if ui.button("Descartar").clicked() {
                discard = true;
            }
        });
        if restore && let Some(draft) = self.recovery.take() {
            if let Some(mut app) = self.record_result(Self::new(draft.project)) {
                self.carry_workspace(&mut app);
                app.open_path = draft.origin;
                if let Some(text) = draft.pending_text {
                    app.autosaved_source = Some(text.clone());
                    app.source = text;
                    app.page = Page::Text;
                }
                // Mark as unsaved so the student is prompted to save the recovered draft.
                app.saved = u64::MAX;
                app.autosaved_revision = Some(app.editor.revision);
                app.autosaved_notice = true;
                app.log("Sessão anterior recuperada", false);
                *self = app;
            }
        } else if discard {
            self.discard_recovery();
        }
    }

    pub(super) fn receive_file(&mut self) {
        let Some(selection) = &self.selection else {
            return;
        };
        let result = selection.try_recv();
        if matches!(result, Err(std::sync::mpsc::TryRecvError::Empty)) {
            return;
        }
        self.selection = None;
        let Ok(result) = result else { return };
        match self.record_result(result) {
            Some(platform::Import::Project(project, path)) => self.request_open(*project, path),
            Some(platform::Import::Ladder(text)) => {
                self.source = text;
                self.page = Page::Text;
                self.commit_text();
            }
            Some(platform::Import::Profile(profile)) => self.change_profile(*profile),
            None => {}
        }
    }
    pub(super) fn save(&mut self, choose_path: bool) -> bool {
        if !self.commit_text() {
            return false;
        }
        let path = if choose_path {
            None
        } else {
            self.open_path.clone()
        };
        let result = platform::save_project(&self.editor.project, path);
        self.finish_save(result, platform::DOWNLOADS)
    }

    pub(super) fn finish_save(
        &mut self,
        result: clp_scenario::Result<Option<PathBuf>>,
        downloads: bool,
    ) -> bool {
        // On the web a successful handoff has no path. On desktop no path means Cancel.
        match self.record_result(result) {
            Some(Some(path)) => {
                self.record_recent(&path);
                self.log(format!("Projeto salvo em {}", path.display()), false);
                self.open_path = Some(path);
            }
            Some(None) if downloads => self.log("Download de projeto .clpsim iniciado.", false),
            _ => return false,
        }
        self.saved = self.editor.revision;
        self.clear_autosave_state();
        true
    }
    pub(super) fn status(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        // Wide status bars keep the scan metrics right-aligned on one line next to the base
        // readouts. Narrower windows and any extra readout (active forces, scenario controls, a
        // share job or an autosave label) use two rows, so the right-hand metrics/notice can
        // never paint over the readouts on the left. A notice or pending-changes text alone
        // stays on the right of the single row, truncated before the metrics, so it appears in
        // the same frame (the bottom panel only learns a taller height for the next frame).
        let has_share = {
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.share_progress().is_some()
            }
            #[cfg(target_arch = "wasm32")]
            {
                false
            }
        };
        let stacked = ui.available_width() < 880.0
            || self.forced_count() > 0
            || self.demonstration.is_some()
            || (self.autosaved_notice && self.dirty())
            || has_share;
        if stacked {
            ui.horizontal_wrapped(|ui| self.status_readouts(ui, p));
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    self.status_metrics(ui, p);
                    self.status_issue(ui, p);
                });
            });
        } else {
            ui.horizontal(|ui| {
                self.status_readouts(ui, p);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    self.status_metrics(ui, p);
                    self.status_issue(ui, p);
                });
            });
        }
    }

    fn status_readouts(&mut self, ui: &mut Ui, p: Palette) {
        #[cfg(not(target_arch = "wasm32"))]
        let share = self.share_progress();
        let mode = self.sim.plc.mode();
        let (name, color) = if self.inspected_snapshot().is_some() {
            ("Inspeção", p.amber)
        } else if !self.sim.plant.powered() {
            ("Sem energia", p.red)
        } else if self.sim.plc.fault().is_some() {
            ("Falha", p.red)
        } else if mode == Mode::Run && self.sim.plc.paused() {
            ("Pausa", p.amber)
        } else {
            (
                mode_name(mode),
                if mode == Mode::Run { p.live } else { p.sub },
            )
        };
        led(ui, true, color);
        ui.label(label(name, 12.0, color));
        ui.separator();
        self.online_badge(ui, p);
        ui.separator();
        let profile = self.sim.profile.name.clone();
        let brand_name = self.look.brand().name();
        ui.menu_button(RichText::new(profile).color(p.sub).size(13.0), |ui| {
            self.profile_menu(ui);
        })
        .response
        .on_hover_text(format!("Perfil do CLP · {brand_name}. Clique para trocar"));
        ui.separator();
        ui.label(
            RichText::new(format!("Scan {}", self.sim.plc.clock.scans))
                .color(p.sub)
                .size(13.0),
        );
        ui.separator();
        let forced = self.forced_count();
        if forced > 0 {
            let text = format!("Force ativo ({forced})");
            let response = Frame::NONE
                .fill(p.amber.gamma_multiply(0.2))
                .stroke(Stroke::new(1.0, p.amber))
                .corner_radius(4)
                .inner_margin(Margin::symmetric(8, 1))
                .show(ui, |ui| {
                    ui.add(egui::Label::new(label(text, 12.0, p.amber)).sense(Sense::click()))
                })
                .inner
                .on_hover_text(
                    "Há entradas ou saídas presas por forçamento. Clique para ver a tabela de forçamentos",
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.clicked() {
                self.reveal(Pane::Forces);
            }
            ui.separator();
        }
        let (errors, warnings) = self.diagnostic_counts();
        let count_color = if errors > 0 {
            p.red
        } else if warnings > 0 {
            p.amber
        } else {
            p.live
        };
        let count_text = format!(
            "{} {errors} · {} {warnings}",
            self.look.term("Erros"),
            self.look.term("Avisos")
        );
        if ui
            .selectable_label(
                self.diagnostics_open(),
                label(count_text, 12.0, count_color),
            )
            .on_hover_text(match (errors, warnings) {
                (0, 0) => "Nenhum erro ou aviso. Abrir diagnósticos".to_owned(),
                _ => {
                    format!("{errors} erro(s) e {warnings} aviso(s). Abrir ou fechar diagnósticos")
                }
            })
            .clicked()
        {
            self.toggle_diagnostics();
        }
        if self.demonstration.is_some() {
            ui.label(label("Cenário", 12.0, p.blue));
            if ui
                .small_button("Encerrar")
                .on_hover_text("Para a reprodução do cenário e devolve o controle a você")
                .clicked()
            {
                self.demonstration = None;
                self.pause();
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some((done, total)) = share {
            ui.label(label(format!("GIF {done}/{total}"), 12.0, p.amber));
        }
        if self.autosaved_notice && self.dirty() {
            ui.label(label("Rascunho salvo", 12.0, p.sub));
        }
    }

    fn status_metrics(&self, ui: &mut Ui, p: Palette) {
        let metrics = self.sim.metrics();
        let enabled = self.sim.plc.metrics_enabled();
        let period_ms = self.sim.plc.timing.period_ms;
        let value = |v: u64| {
            if enabled {
                format!("{v} µs")
            } else {
                "—".to_owned()
            }
        };
        let overruns = if enabled {
            metrics.overrun_count.to_string()
        } else {
            "—".to_owned()
        };
        let overrunning = enabled && metrics.overrun_count > 0;
        let response = ui.label(
            RichText::new(format!(
                "Atual: {} · Máx: {} · Jitter: {} · Ciclo: {period_ms} ms · Estouros: {overruns}",
                value(metrics.last_scan_us),
                value(metrics.max_scan_us),
                value(metrics.jitter_us),
            ))
            .color(if overrunning { p.amber } else { p.sub })
            .size(13.0),
        );
        let clock_note = if enabled {
            format!(
                "Estouros de ciclo desde o início: {}",
                metrics.overrun_count
            )
        } else {
            "Relógio de parede indisponível neste ambiente: métricas reais desativadas.".to_owned()
        };
        response.on_hover_text(format!(
            "Tempo real de parede dos scans, fora do tempo virtual.\nCusto simulado do último scan: {} µs · limite do watchdog: {} µs\n{clock_note}",
            self.sim.plc.last_cost_us, self.sim.plc.timing.watchdog_us,
        ));
    }

    fn status_issue(&mut self, ui: &mut Ui, p: Palette) {
        if let Some(notice) = self.last_notice.clone() {
            // The trailing row is laid out right-to-left: the first widget goes rightmost.
            // Reserve the close button before the truncated notice so a long text can never
            // push it off screen (or over the readouts).
            if ui.small_button("×").on_hover_text("Fechar aviso").clicked() {
                self.last_notice = None;
            }
            ui.add(egui::Label::new(RichText::new(&notice).color(p.red)).truncate())
                .on_hover_text(notice);
        } else if self.compiled != Some(self.editor.revision) {
            let pending = if self.sim.plc.mode() == Mode::Run {
                "Alterações pendentes. O CLP segue com o último programa válido."
            } else {
                "Alterações pendentes. Coloque em RUN para compilar."
            };
            ui.add(egui::Label::new(label(pending, 12.0, p.amber)).truncate());
        }
    }

    pub(super) fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.wizard.is_some() {
            return;
        }
        // Every chord below consumes the modifiers of its own key event (never the
        // end-of-frame `input.modifiers` snapshot), so fast chords delivered in a single frame
        // behave like a slow keyboard, and no modified key falls through to its plain shortcut.
        let plain = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.show_shortcuts = false;
            self.wiring_open = false;
            self.show_trail = false;
            self.challenge.open = false;
            self.plant_zoom.leave_full();
            self.block = None;
            self.comment = None;
            self.pending = None;
            self.profile_confirm = None;
            self.search_open = false;
            self.command_palette = false;
            self.close_guided();
            self.exit_time_travel();
            return;
        }
        // Modal dialogs and confirmations own the keyboard: Ctrl+K must not open the command
        // palette (or run a command through it) while one of them is waiting for an answer.
        // Escape above still closes them, and the palette itself can still be toggled shut.
        if self.block.is_some()
            || self.comment.is_some()
            || self.pending.is_some()
            || self.profile_confirm.is_some()
            || self.rename_dialog_open()
        {
            return;
        }
        if ctx.input_mut(|i| {
            i.consume_shortcut(&egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                Key::K,
            ))
        }) {
            if self.command_palette {
                self.command_palette = false;
            } else {
                self.open_command_palette();
            }
            return;
        }
        if self.command_palette {
            return;
        }
        if self.panel_shortcuts(ctx) {
            return;
        }
        if ctx.input_mut(|i| {
            i.consume_shortcut(&egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                Key::F,
            ))
        }) {
            self.open_search();
            return;
        }
        if ctx.input_mut(|i| {
            i.consume_shortcut(&egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                Key::N,
            ))
        }) {
            self.new_project();
            return;
        }
        let command = egui::Modifiers::COMMAND;
        let save_as = ctx.input_mut(|i| i.consume_key(command | egui::Modifiers::SHIFT, Key::S));
        if save_as || ctx.input_mut(|i| i.consume_key(command, Key::S)) {
            self.save(save_as);
            return;
        }
        if ctx.input_mut(|i| i.consume_key(command, Key::O)) {
            self.selection = Some(platform::select(platform::Kind::Project, ctx));
            return;
        }
        if plain(Key::F5) {
            self.mode(Mode::Run);
        }
        if plain(Key::F6) {
            self.mode(Mode::Stop);
        }
        let step_out = ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, Key::F11));
        let step_over = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::F10));
        if step_out {
            self.execute_command(ctx, CommandAction::StepOut);
        } else if step_over {
            self.execute_command(ctx, CommandAction::StepOver);
        } else if plain(Key::F11) {
            self.execute_command(ctx, CommandAction::StepInto);
        }
        let slow_step = ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, Key::F10));
        if slow_step || plain(Key::F10) {
            if slow_step {
                self.slow_scan = true;
                self.slow_auto = false;
                self.step_phase();
            } else {
                self.step();
            }
        }
        if plain(Key::F1) {
            // Over a toolbar button F1 opens the card of that feature; elsewhere, the shortcut list.
            if let Some(tool) = self.hover_tool {
                self.open_tool_card(tool);
            } else {
                self.show_shortcuts = true;
            }
        }
        // Filters, addresses and other text fields keep their own undo/redo events.
        let source_focused = self.page == Page::Text
            && self
                .source_id
                .is_some_and(|id| ctx.memory(|m| m.has_focus(id)));
        if ctx.egui_wants_keyboard_input() && !source_focused {
            return;
        }
        let history = ctx.input_mut(|i| {
            if i.consume_key(command | egui::Modifiers::SHIFT, Key::Z)
                || i.consume_key(command, Key::Y)
            {
                Some(CommandAction::Redo)
            } else if i.consume_key(command, Key::Z) {
                Some(CommandAction::Undo)
            } else {
                None
            }
        });
        if let Some(action) = history {
            if self.page == Page::Text && !source_focused {
                self.step_layout_history(action == CommandAction::Undo);
            } else {
                self.execute_command(ctx, action);
            }
            return;
        }
        if self.page == Page::Text {
            if source_focused && ctx.input_mut(|i| i.consume_key(command, Key::Enter)) {
                self.execute_command(ctx, CommandAction::AddRung);
            }
            return;
        }
        if self.clipboard_shortcuts(ctx) {
            return;
        }
        if plain(Key::F9) {
            self.toggle_breakpoint(self.editor.selected.rung);
        }
        if plain(Key::Space) {
            if self.playing {
                self.pause();
            } else {
                self.mode(Mode::Run);
            }
        }
        if ctx.input_mut(|i| i.consume_key(command, Key::Enter)) {
            self.editor.add_rung();
            return;
        }
        if ctx.input_mut(|i| i.consume_key(command, Key::Delete)) {
            self.editor.delete_rung();
            return;
        }
        let alt = egui::Modifiers::ALT;
        let alt_shift = alt | egui::Modifiers::SHIFT;
        let mut dx = 0isize;
        let mut dy = 0isize;
        let mut handled_alt = false;
        let mut alt_branch = false;
        for (key, x, y) in [
            (Key::ArrowLeft, -1isize, 0isize),
            (Key::ArrowRight, 1, 0),
            (Key::ArrowUp, 0, -1),
            (Key::ArrowDown, 0, 1),
        ] {
            if ctx.input_mut(|i| i.consume_key(alt_shift, key)) {
                dx += x;
                dy += y;
                handled_alt = true;
                alt_branch = true;
            } else if ctx.input_mut(|i| i.consume_key(alt, key)) {
                dx += x;
                dy += y;
                handled_alt = true;
            } else if plain(key) {
                dx += x;
                dy += y;
            }
        }
        if handled_alt {
            if dx != 0 {
                self.editor.shift(dx);
            }
            if dy != 0 {
                if alt_branch {
                    self.editor.shift_branch(dy);
                } else {
                    self.editor.shift_rung(dy);
                }
            }
            return;
        }
        // Alt with another key used to stop the plain Ladder shortcuts; keep that guard now
        // that the modifier comes from the event instead of the global snapshot.
        if ctx.input(|i| {
            i.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Key {
                        pressed: true,
                        modifiers,
                        ..
                    } if modifiers.alt
                )
            })
        }) {
            return;
        }
        if dx != 0 || dy != 0 {
            self.editor.move_selection(dx, dy);
        }
        let remove_branch = ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, Key::Delete));
        if remove_branch || plain(Key::Delete) {
            if remove_branch {
                self.editor.remove_branch();
            } else {
                self.editor.remove();
            }
        }
        if plain(Key::B) {
            self.editor.branch();
        }
        if plain(Key::F2) {
            self.comment_dialog(self.editor.selected.rung);
        }
        if plain(Key::Enter) {
            self.edit_selected();
        }
        for (key, op) in [
            (Key::I, "NO"),
            (Key::O, "COIL"),
            (Key::N, "NC"),
            (Key::T, "TON"),
        ] {
            if plain(key) {
                self.new_block(op);
            }
        }
    }

    /// Desktop sends Ctrl+C/X/V as clipboard events; the web fires paste events with the
    /// system text and delivers the shortcuts as keys, where the app's internal clipboard applies.
    fn clipboard_shortcuts(&mut self, ctx: &egui::Context) -> bool {
        let paste_text = ctx.input(|i| {
            i.events.iter().find_map(|event| match event {
                egui::Event::Paste(text) => Some(text.clone()),
                _ => None,
            })
        });
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (copy, cut) = ctx.input(|i| {
                let mut copy = false;
                let mut cut = false;
                for event in &i.events {
                    match event {
                        egui::Event::Copy => copy = true,
                        egui::Event::Cut => cut = true,
                        _ => {}
                    }
                }
                (copy, cut)
            });
            if cut {
                self.cut_rung(ctx);
                return true;
            }
            if copy {
                self.copy_rung(ctx);
                return true;
            }
        }
        if let Some(text) = paste_text {
            self.paste_from_text(&text);
            return true;
        }
        let command = egui::Modifiers::COMMAND;
        if ctx.input_mut(|i| i.consume_key(command, Key::X)) {
            self.cut_rung(ctx);
            return true;
        }
        if ctx.input_mut(|i| i.consume_key(command, Key::C)) {
            self.copy_rung(ctx);
            return true;
        }
        if ctx.input_mut(|i| i.consume_key(command, Key::V)) {
            self.paste_clipboard();
            return true;
        }
        if ctx.input_mut(|i| i.consume_key(command, Key::D)) {
            self.duplicate_rung();
            return true;
        }
        false
    }
}

pub(super) fn speed_name(speed: Speed) -> &'static str {
    match speed {
        Speed::Paused => "Pausa",
        Speed::Slow => "0,1×",
        Speed::Normal => "1×",
        Speed::Fast => "10×",
        Speed::Max => "Máx.",
    }
}

/// The clpsim mark: two rails with two rungs.
fn logo(ui: &mut Ui, p: Palette) {
    let (r, _) = ui.allocate_exact_size(vec2(112.0, 30.0), Sense::hover());
    let painter = ui.painter();
    let x = r.left();
    let y = r.center().y;
    let mint = Color32::from_rgb(80, 224, 187);
    for offset in [4.0, 25.0] {
        painter.line_segment(
            [pos2(x + offset, y - 11.0), pos2(x + offset, y + 11.0)],
            Stroke::new(2.8, mint),
        );
    }
    for offset in [0.0, 8.0] {
        painter.line_segment(
            [
                pos2(x + 4.0, y - 4.0 + offset),
                pos2(x + 25.0, y - 4.0 + offset),
            ],
            Stroke::new(2.1, mint),
        );
    }
    painter.text(
        pos2(x + 36.0, y),
        Align2::LEFT_CENTER,
        "clpsim",
        bold(22.0),
        p.header_fg,
    );
}

/// Thin vertical line between two groups of buttons.
fn group_gap(ui: &mut Ui) {
    ui.add_space(4.0);
    let (rect, _) = ui.allocate_exact_size(vec2(1.0, 22.0), Sense::hover());
    ui.painter().rect_filled(rect, 0, GROUP_LINE);
    ui.add_space(4.0);
}
