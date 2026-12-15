use super::*;
use egui::{Align2, FontId, Rect, Sense, Shape, pos2};

#[derive(Clone, Copy)]
enum HeaderControl {
    Run,
    Pause,
    Step,
    Stop,
    Rate,
    Phases,
    Theme,
    Trail,
    Shortcuts,
}

const HEADER_CONTROLS: [HeaderControl; 9] = [
    HeaderControl::Run,
    HeaderControl::Pause,
    HeaderControl::Step,
    HeaderControl::Stop,
    HeaderControl::Rate,
    HeaderControl::Phases,
    HeaderControl::Theme,
    HeaderControl::Trail,
    HeaderControl::Shortcuts,
];

impl Workbench {
    pub(super) fn header(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        let avail = ui.available_width();
        // Viewport >= 1280 px (minus 28 px panel horizontal margin) keeps the single-row header.
        let single_row = avail >= 1252.0;
        let roomy = avail >= 1340.0;
        let spacing = if single_row && !roomy { 6.0 } else { 8.0 };
        let logo_width = if single_row && !roomy { 110.0 } else { 120.0 };
        let rate_width = if single_row && !roomy { 68.0 } else { 83.0 };
        let compact = !single_row && avail < 760.0;
        if single_row {
            let combo_width = if roomy { 218.0 } else { 150.0 };
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = spacing;
                self.header_navigation(ui, p, logo_width, true, combo_width);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    for control in HEADER_CONTROLS.into_iter().rev() {
                        self.header_control(ui, control, compact, rate_width);
                    }
                });
            });
        } else {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = spacing;
                    let combo_width = if avail >= 660.0 { 218.0 } else { 160.0 };
                    self.header_navigation(ui, p, logo_width, true, combo_width);
                });
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = spacing;
                    for control in HEADER_CONTROLS {
                        self.header_control(ui, control, compact, rate_width);
                    }
                });
            });
        }
    }

    fn header_navigation(
        &mut self,
        ui: &mut Ui,
        p: Palette,
        logo_width: f32,
        show_clock: bool,
        combo_width: f32,
    ) {
        let (r, _) = ui.allocate_exact_size(vec2(logo_width, 34.0), Sense::hover());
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
        ui.menu_button("Arquivo", |ui| self.file_menu(ui));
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
        ComboBox::from_id_salt("lesson")
            .width(combo_width)
            .truncate()
            .selected_text(label(title, 13.0, p.ink))
            .show_ui(ui, |ui| {
                ui.label(label("Aulas e processos", 13.0, p.sub));
                for lesson in LESSONS {
                    let base_name = clp_scenario::Scenario::parse(lesson.scenario)
                        .map_or_else(|_| lesson.id.to_string(), |s| s.name);
                    let stars = self.progress.stars.get(lesson.id).copied().unwrap_or(0);
                    let label_name = if stars > 0 {
                        format!("{base_name}  {}", trail::star_glyphs(stars))
                    } else {
                        base_name
                    };
                    if ui.button(label_name).clicked() {
                        if let Some(project) = self.record_result(lesson.project()) {
                            self.request_open(project, None);
                        }
                        ui.close();
                    }
                }
            });
        ui.menu_button("Simulação", |ui| {
            for (name, mode) in [
                ("RUN · Executar", Mode::Run),
                ("STOP · Parar", Mode::Stop),
                ("PROGRAM · Editar", Mode::Program),
            ] {
                if ui.button(name).clicked() {
                    self.mode(mode);
                    ui.close();
                }
            }
            ui.separator();
            for (cold, title) in [(false, "Partida a quente"), (true, "Partida a frio")] {
                if ui.button(title).clicked() {
                    self.restart_plc(cold, title);
                    ui.close();
                }
            }
            if !self.is_free_project() && ui.button("Reproduzir cenário").clicked() {
                self.play_lesson();
                ui.close();
            }
            if !self.is_free_project() && ui.button("Modo exercício").clicked() {
                self.exercise_toggle();
                ui.close();
            }
            if ui.button("Trilha de aulas").clicked() {
                self.show_trail = true;
                ui.close();
            }
            if ui.button("Desafios").clicked() {
                self.challenge.open = true;
                ui.close();
            }
            if ui.button("Caça-falhas").clicked() {
                self.reveal(Pane::Exercise);
                self.exercise_subtab = ExerciseTab::Hunt;
                ui.close();
            }
            ui.separator();
            let mut slow = self.slow_scan;
            if ui.checkbox(&mut slow, "Scan em câmera lenta").changed() {
                self.toggle_slow_scan();
                ui.close();
            }
            if ui.button("Avançar fase    Shift+F10").clicked() {
                self.slow_scan = true;
                self.slow_auto = false;
                self.step_phase();
                ui.close();
            }
            ui.menu_button("Painéis", |ui| self.panels_menu(ui));
            if ui
                .button("Ampliar a planta")
                .on_hover_text("Janela maior, com zoom e rótulos de cada sensor e atuador")
                .clicked()
            {
                self.plant_zoom_toggle();
                ui.close();
            }
            ui.separator();
            ui.label(label("Tema", 12.0, p.sub));
            let mut pref = self.theme;
            for (value, name) in [
                (egui::ThemePreference::Light, "Claro"),
                (egui::ThemePreference::Dark, "Escuro"),
                (egui::ThemePreference::System, "Seguir sistema"),
            ] {
                ui.selectable_value(&mut pref, value, name);
            }
            if pref != self.theme {
                self.theme = pref;
                ui.ctx().set_theme(pref);
                if self.is_platform_storage() {
                    platform::save_theme(pref);
                }
                ui.close();
            }
        });
        if show_clock {
            ui.add_space(5.0);
            let time = format!(
                "{:02}:{:05.2}",
                self.sim.now_ms / 60_000,
                (self.sim.now_ms % 60_000) as f64 / 1000.0
            );
            ui.label(
                RichText::new(time)
                    .font(FontId::monospace(16.0))
                    .color(p.header_fg),
            )
            .on_hover_text("Tempo virtual em minutos e segundos");
        }
    }

    fn header_control(
        &mut self,
        ui: &mut Ui,
        control: HeaderControl,
        compact: bool,
        rate_width: f32,
    ) {
        let dark = ui.visuals().dark_mode;
        match control {
            HeaderControl::Run => {
                let run_resp = transport(ui, 0, "Executar", true).on_hover_text("RUN · F5");
                self.tutorial_anchors.run = Some(run_resp.rect);
                if run_resp.clicked() {
                    self.mode(Mode::Run);
                }
            }
            HeaderControl::Pause => {
                if transport(ui, 1, if compact { "" } else { "Pausa" }, false)
                    .on_hover_text("Pausar · Espaço")
                    .clicked()
                {
                    self.pause();
                }
            }
            HeaderControl::Step => {
                if transport(ui, 2, if compact { "" } else { "Passo" }, false)
                    .on_hover_text("Um scan · F10")
                    .clicked()
                {
                    self.step();
                }
            }
            HeaderControl::Stop => {
                if transport(ui, 3, if compact { "" } else { "Parar" }, false)
                    .on_hover_text("STOP · F6")
                    .clicked()
                {
                    self.mode(Mode::Stop);
                }
            }
            HeaderControl::Rate => {
                let mut selected = self.speed;
                ComboBox::from_id_salt("rate")
                    .width(rate_width)
                    .selected_text(speed_name(selected))
                    .show_ui(ui, |ui| {
                        for speed in [
                            Speed::Paused,
                            Speed::Slow,
                            Speed::Normal,
                            Speed::Fast,
                            Speed::Max,
                        ] {
                            ui.selectable_value(&mut selected, speed, speed_name(speed));
                        }
                    });
                if selected != self.speed {
                    self.speed = selected;
                    if selected == Speed::Paused {
                        self.pause();
                    } else if self.sim.plc.mode() == Mode::Run {
                        self.mode(Mode::Run);
                    }
                }
            }
            HeaderControl::Phases => {
                let slow_label = if self.slow_scan { "Fases ✓" } else { "Fases" };
                if ui
                    .button(slow_label)
                    .on_hover_text("Scan em câmera lenta (Ler entradas → Redes → Escrever saídas)")
                    .clicked()
                {
                    self.toggle_slow_scan();
                }
            }
            HeaderControl::Theme => {
                let next_theme = if dark {
                    egui::ThemePreference::Light
                } else {
                    egui::ThemePreference::Dark
                };
                if ui
                    .button(if dark { "Claro" } else { "Escuro" })
                    .on_hover_text("Alternar tema claro/escuro")
                    .clicked()
                {
                    self.theme = next_theme;
                    ui.ctx().set_theme(next_theme);
                    if self.is_platform_storage() {
                        platform::save_theme(next_theme);
                    }
                }
            }
            HeaderControl::Trail => {
                let trail_label = if self.progress.total_stars() > 0 {
                    format!("Trilha ★{}", self.progress.total_stars())
                } else {
                    "Trilha".into()
                };
                if ui
                    .button(trail_label)
                    .on_hover_text("Trilha de aulas, estrelas e caça-falhas")
                    .clicked()
                {
                    self.show_trail = !self.show_trail;
                }
            }
            HeaderControl::Shortcuts => {
                if ui.button("?").on_hover_text("Teclas de atalho").clicked() {
                    self.show_shortcuts = true;
                }
            }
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
        }
    }
    pub(super) fn load(&mut self, project: Project, path: Option<PathBuf>) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        let share = self.share.take();
        if let Some(mut app) = self.record_result(Self::new(project)) {
            app.theme = self.theme;
            app.show_minimap = self.show_minimap;
            app.panels = std::mem::take(&mut self.panels);
            app.focus_default_monitor();
            #[cfg(not(target_arch = "wasm32"))]
            {
                app.share = share;
            }
            app.progress = self.progress.clone();
            app.progress_persist = self.progress_persist;
            app.storage = self.storage.clone();
            app.recent_files = self.recent_files.clone();
            app.recovery = self.recovery.take();
            app.tutorial = self.tutorial;
            app.tutorial_persist = self.tutorial_persist;
            app.challenge = self.challenge.carried();
            if let Some(file) = path {
                app.set_path(file);
            }
            app.clear_autosave_state();
            *self = app;
            true
        } else {
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.share = share;
            }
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
            let storage = self.storage.clone();
            let recent = self.recent_files.clone();
            let theme = self.theme;
            if let Some(mut app) = self.record_result(Self::new(draft.project)) {
                app.theme = theme;
                app.storage = storage;
                app.recent_files = recent;
                app.open_path = draft.origin;
                if let Some(text) = draft.pending_text {
                    app.source = text;
                    app.page = Page::Text;
                }
                // Mark as unsaved so the student is prompted to save the recovered draft.
                app.saved = u64::MAX;
                app.autosaved_notice = true;
                app.log("Sessão anterior recuperada", false);
                *self = app;
            }
        } else if discard {
            self.discard_recovery();
        }
    }

    fn file_menu(&mut self, ui: &mut Ui) {
        if ui
            .add(egui::Button::new("Novo projeto…").shortcut_text("Ctrl+N"))
            .clicked()
        {
            self.new_project();
            ui.close();
        }
        if ui.button(platform::OPEN_LABEL).clicked() {
            self.selection = Some(platform::select(platform::Kind::Project, ui.ctx()));
            ui.close();
        }
        if !platform::DOWNLOADS {
            ui.menu_button("Recentes", |ui| {
                let recent = self.recent_files.clone();
                if recent.is_empty() {
                    ui.add_enabled(false, egui::Button::new("Nenhum arquivo recente"));
                    return;
                }
                for path in recent {
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(ToOwned::to_owned)
                        .unwrap_or_else(|| path.display().to_string());
                    let full = path.display().to_string();
                    if ui.button(name).on_hover_text(full).clicked() {
                        if let Some(p) = self.record_result(Project::load(&path)) {
                            self.request_open(p, Some(path));
                        }
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button("Limpar recentes").clicked() {
                    self.recent_files.clear();
                    if self.is_platform_storage() {
                        platform::clear_recent();
                    }
                    ui.close();
                }
            });
        }
        let save_label = if platform::DOWNLOADS {
            "Baixar projeto .ron    Ctrl+S"
        } else {
            "Salvar projeto    Ctrl+S"
        };
        if ui.button(save_label).clicked() {
            self.save(false);
            ui.close();
        }
        if !platform::DOWNLOADS && ui.button("Salvar como…").clicked() {
            self.save(true);
            ui.close();
        }
        ui.separator();
        if ui.button("Importar programa .ld…").clicked() {
            self.selection = Some(platform::select(platform::Kind::Ladder, ui.ctx()));
            ui.close();
        }
        if ui.button("Exportar programa .ld…").clicked() {
            if self.commit_text() {
                let text = formatted_program(&self.editor.project);
                self.record_result(platform::export("ld", &text));
            }
            ui.close();
        }
        if ui.button("Exportar PLCopen XML…").clicked() {
            if self.commit_text() {
                let p = &self.editor.project;
                let result = clp_ladder::export_xml(&p.program, &p.profile, &p.tags);
                if let Some(xml) = self.record_result(result)
                    && let Some(Some(path)) = self.record_result(platform::export("xml", &xml))
                {
                    self.log(format!("PLCopen XML salvo em {}", path.display()), false);
                }
            }
            ui.close();
        }
        if ui.button("Carregar perfil TOML…").clicked() {
            self.selection = Some(platform::select(platform::Kind::Profile, ui.ctx()));
            ui.close();
        }
        if ui.button("Exportar trace CSV…").clicked() {
            if self.commit_text()
                && let Some(Some(report)) =
                    self.record_result(platform::trace(&self.editor.project))
            {
                self.log(
                    format!("Trace exportado com {} amostras", report.samples),
                    false,
                );
            }
            ui.close();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if ui
            .button("Compartilhar experimento (GIF, até 6 s)…")
            .clicked()
        {
            if self.commit_text() {
                let dark = ui.visuals().dark_mode;
                if let Some(path) = platform::save("gif") {
                    self.start_share(path, dark);
                }
            }
            ui.close();
        }
        ui.separator();
        if ui.button("Paleta de comandos    Ctrl+K").clicked() {
            self.open_command_palette();
            ui.close();
        }
        if ui.button("Tutorial interativo").clicked() {
            self.start_tutorial_persisted();
            ui.close();
        }
        if ui.button("Atalhos e instruções").clicked() {
            self.show_shortcuts = true;
            ui.close();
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
    pub(super) fn save(&mut self, choose_path: bool) {
        if !self.commit_text() {
            return;
        }
        let path = if choose_path {
            None
        } else {
            self.open_path.clone()
        };
        if let Some(Some(path)) =
            self.record_result(platform::save_project(&self.editor.project, path))
        {
            self.saved = self.editor.revision;
            self.record_recent(&path);
            self.clear_autosave_state();
            self.log(format!("Projeto salvo em {}", path.display()), false);
            self.open_path = Some(path);
        }
    }
    pub(super) fn status(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        #[cfg(not(target_arch = "wasm32"))]
        let share = self.share_progress();
        ui.horizontal(|ui| {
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
            ui.label(
                RichText::new(&self.sim.profile.name)
                    .color(p.sub)
                    .size(13.0),
            );
            ui.separator();
            ui.label(
                RichText::new(format!(
                    "Scan {}   /   {} ms",
                    self.sim.plc.clock.scans, self.sim.plc.timing.period_ms
                ))
                .color(p.sub)
                .size(13.0),
            );
            ui.separator();
            let (errors, warnings) = self.diagnostic_counts();
            let count_color = if errors > 0 {
                p.red
            } else if warnings > 0 {
                p.amber
            } else {
                p.live
            };
            let count_text = format!("Erros {errors} · Avisos {warnings}");
            if ui
                .selectable_label(
                    self.diagnostics_open(),
                    label(count_text, 12.0, count_color),
                )
                .on_hover_text(match (errors, warnings) {
                    (0, 0) => "Nenhum erro ou aviso. Abrir diagnósticos".to_owned(),
                    _ => format!(
                        "{errors} erro(s) e {warnings} aviso(s). Abrir ou fechar diagnósticos"
                    ),
                })
                .clicked()
            {
                self.toggle_diagnostics();
            }
            if self.demonstration.is_some() {
                ui.label(label("Cenário", 12.0, p.blue));
            }
            #[cfg(not(target_arch = "wasm32"))]
            if let Some((done, total)) = share {
                ui.label(label(format!("GIF {done}/{total}"), 12.0, p.amber));
            }
            if self.autosaved_notice && self.dirty() {
                ui.label(label("Rascunho salvo", 12.0, p.sub));
            }
            if let Some(notice) = self.last_notice.clone() {
                if ui.small_button("×").clicked() {
                    self.last_notice = None;
                }
                ui.add(egui::Label::new(RichText::new(&notice).color(p.red)).truncate())
                    .on_hover_text(notice);
            } else if self.compiled != Some(self.editor.revision) {
                ui.label(label(
                    "Alterações pendentes. Execute para compilar.",
                    12.0,
                    p.amber,
                ));
            } else {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!(
                            "Custo {} µs   /   limite {} µs",
                            self.sim.plc.last_cost_us, self.sim.plc.timing.watchdog_us
                        ))
                        .color(p.sub)
                        .size(13.0),
                    );
                });
            }
        });
    }

    pub(super) fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.wizard.is_some() {
            return;
        }
        let mods = ctx.input(|i| i.modifiers);
        let pressed = |key| ctx.input(|i| i.key_pressed(key));
        if pressed(Key::Escape) {
            self.show_shortcuts = false;
            self.show_trail = false;
            self.challenge.open = false;
            self.plant_zoom.leave_full();
            self.block = None;
            self.comment = None;
            self.pending = None;
            self.search_open = false;
            self.command_palette = false;
            self.exit_time_travel();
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
        if self.command_palette
            || self.block.is_some()
            || self.comment.is_some()
            || self.pending.is_some()
        {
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
            if self.page != Page::Ladder {
                if !self.commit_text() {
                    return;
                }
                self.page = Page::Ladder;
                self.source = formatted_program(&self.editor.project);
                self.wiring_edit = self.editor.project.wiring.clone();
            }
            self.search_open = true;
            self.search_focus = true;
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
        if mods.command && pressed(Key::S) {
            self.save(mods.shift);
        }
        if mods.command && pressed(Key::O) {
            self.selection = Some(platform::select(platform::Kind::Project, ctx));
        }
        if pressed(Key::F5) {
            self.mode(Mode::Run);
        }
        if pressed(Key::F6) {
            self.mode(Mode::Stop);
        }
        if pressed(Key::F10) {
            if mods.shift {
                self.slow_scan = true;
                self.slow_auto = false;
                self.step_phase();
            } else {
                self.step();
            }
        }
        if pressed(Key::F1) {
            self.show_shortcuts = true;
        }
        if ctx.egui_wants_keyboard_input() || self.page != Page::Ladder {
            return;
        }
        if pressed(Key::F9) {
            self.toggle_breakpoint(self.editor.selected.rung);
        }
        if pressed(Key::Space) {
            if self.playing {
                self.pause();
            } else {
                self.mode(Mode::Run);
            }
        }
        if mods.command {
            if pressed(Key::Z) {
                self.editor.history(!mods.shift);
            }
            if pressed(Key::Y) {
                self.editor.history(false);
            }
            if pressed(Key::Enter) {
                self.editor.add_rung();
            }
            if pressed(Key::Delete) {
                self.editor.delete_rung();
            }
            return;
        }
        let dx = isize::from(pressed(Key::ArrowRight)) - isize::from(pressed(Key::ArrowLeft));
        let dy = isize::from(pressed(Key::ArrowDown)) - isize::from(pressed(Key::ArrowUp));
        if mods.alt {
            if dx != 0 {
                self.editor.shift(dx);
            }
            if dy != 0 {
                if mods.shift {
                    self.editor.shift_branch(dy);
                } else {
                    self.editor.shift_rung(dy);
                }
            }
            return;
        }
        if dx != 0 || dy != 0 {
            self.editor.move_selection(dx, dy);
        }
        if pressed(Key::Delete) {
            if mods.shift {
                self.editor.remove_branch();
            } else {
                self.editor.remove();
            }
        }
        if pressed(Key::B) {
            self.editor.branch();
        }
        if pressed(Key::F2) {
            self.comment_dialog(self.editor.selected.rung);
        }
        if pressed(Key::Enter) {
            self.edit_selected();
        }
        for (key, op) in [
            (Key::I, "NO"),
            (Key::O, "COIL"),
            (Key::N, "NC"),
            (Key::T, "TON"),
        ] {
            if pressed(key) {
                self.new_block(op);
            }
        }
    }
}

fn speed_name(speed: Speed) -> &'static str {
    match speed {
        Speed::Paused => "Pausa",
        Speed::Slow => "0,1×",
        Speed::Normal => "1×",
        Speed::Fast => "10×",
        Speed::Max => "Máx.",
    }
}

fn transport(ui: &mut Ui, kind: u8, text: &str, primary: bool) -> egui::Response {
    let w = if primary {
        100.0
    } else if text.is_empty() {
        34.0
    } else {
        78.0
    };
    let (r, response) = ui.allocate_exact_size(vec2(w, 32.0), Sense::click());
    let p = ui.painter();
    let fill = match (primary, response.hovered() || response.has_focus()) {
        (true, true) => Color32::from_rgb(4, 148, 120),
        (true, false) => LIVE,
        (false, true) => Color32::from_rgb(73, 109, 132),
        _ => Color32::from_rgb(44, 76, 99),
    };
    p.rect_filled(r, 5, fill);
    let origin = r.left_center() + vec2(17.0, 0.0);
    let point = |x, y| origin + vec2(x, y);
    if kind == 0 || kind == 2 {
        p.add(Shape::convex_polygon(
            vec![point(-5.0, -6.0), point(5.0, 0.0), point(-5.0, 6.0)],
            WHITE,
            Stroke::NONE,
        ));
        if kind == 2 {
            p.line_segment([point(6.0, -6.0), point(6.0, 6.0)], Stroke::new(1.8, WHITE));
        }
    } else if kind == 1 {
        for x in [-3.0, 3.0] {
            p.rect_filled(
                Rect::from_center_size(point(x, 0.0), vec2(3.0, 11.0)),
                0,
                WHITE,
            );
        }
    } else {
        p.rect_filled(Rect::from_center_size(origin, vec2(10.0, 10.0)), 1, WHITE);
    }
    p.text(
        point(12.0, 0.0),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(14.5),
        WHITE,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
