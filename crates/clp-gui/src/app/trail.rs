use super::*;
use clp_ladder::{ProgramMetrics, program_metrics_with_udts};
use clp_scenario::hunt::{Hunt, Verdict};

fn small_button_width(ui: &Ui, text: &str) -> f32 {
    let font = egui::TextStyle::Small.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, ui.visuals().text_color());
    galley.size().x + 2.0 * ui.spacing().button_padding.x + 8.0
}

/// Evaluation summary for a passing exercise submission using N6 metrics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StarAward {
    pub(super) stars: u8,
    pub(super) metrics: ProgramMetrics,
    pub(super) target_instructions: usize,
    pub(super) feedback: String,
}

/// Active or recently finished fault-hunting round (P6).
pub(super) struct HuntSession {
    pub(super) active: Option<Hunt>,
    pub(super) seed: u64,
    pub(super) guess_port: String,
    pub(super) guess_fault: Fault,
    pub(super) last_verdict: Option<Verdict>,
    pub(super) revealed: Option<(&'static str, Fault)>,
    pub(super) started_ms: u64,
}

impl Default for HuntSession {
    fn default() -> Self {
        Self {
            active: None,
            seed: 1,
            guess_port: String::new(),
            guess_fault: Fault::StuckLow,
            last_verdict: None,
            revealed: None,
            started_ms: 0,
        }
    }
}

/// Compute 1..=3 stars for a passing solution based on duplicate coils and instruction compactness.
pub(super) fn evaluate_stars(
    project: &Project,
    reference_instructions: Option<usize>,
) -> Option<StarAward> {
    let metrics = program_metrics_with_udts(
        &project.program,
        &project.profile,
        &project.tags,
        &project.udts,
    )
    .ok()?;
    let target = reference_instructions
        .unwrap_or(metrics.instructions)
        .saturating_add(2);
    let (stars, feedback) = if metrics.has_duplicate_coils() {
        (
            1,
            format!(
                "1/3 estrelas · {} instruções, {} bobina(s) duplicada(s). Remova bobinas duplicadas para a 2ª estrela.",
                metrics.instructions, metrics.duplicate_coils
            ),
        )
    } else if metrics.instructions <= target {
        (
            3,
            format!(
                "3/3 estrelas · Solução limpa e compacta ({} instruções, sem bobinas duplicadas).",
                metrics.instructions
            ),
        )
    } else {
        (
            2,
            format!(
                "2/3 estrelas · Sem bobinas duplicadas ({} instruções). Reduza para ≤ {target} para a 3ª estrela.",
                metrics.instructions
            ),
        )
    };
    Some(StarAward {
        stars,
        metrics,
        target_instructions: target,
        feedback,
    })
}

pub(super) fn star_glyphs(stars: u8) -> String {
    let filled = usize::from(stars.min(3));
    format!("{}{}", "★".repeat(filled), "☆".repeat(3 - filled))
}

impl Workbench {
    /// Load best scores and save improvements immediately, including before a web reload.
    pub fn enable_progress_persistence(&mut self) {
        self.progress_persist = true;
        self.progress = platform::load_progress();
    }

    pub(super) fn active_lesson_id(&self) -> Option<&'static str> {
        let current = self.editor.project.scenario().ok()?;
        // A personal project can have the exact name and plant of a lesson.
        if current.assertions.is_empty() {
            return None;
        }
        LESSONS
            .iter()
            .find(|lesson| {
                clp_scenario::Scenario::parse(lesson.scenario)
                    .is_ok_and(|s| s.name == current.name && s.plant == current.plant)
            })
            .map(|lesson| lesson.id)
    }

    fn reference_instructions_for_active(&self) -> Option<usize> {
        let id = self.active_lesson_id()?;
        let lesson = LESSONS.iter().find(|l| l.id == id)?;
        let reference = lesson.project().ok()?;
        program_metrics_with_udts(
            &reference.program,
            &reference.profile,
            &reference.tags,
            &reference.udts,
        )
        .ok()
        .map(|m| m.instructions)
    }

    fn passes_official_lesson(&self, lesson_id: &str) -> bool {
        let Some(lesson) = LESSONS.iter().find(|l| l.id == lesson_id) else {
            return false;
        };
        let Ok(official_scenario) = clp_scenario::Scenario::parse(lesson.scenario) else {
            return false;
        };
        let mut candidate = self.editor.project.clone();
        candidate.scenarios = vec![official_scenario];
        candidate.active = 0;
        clp_scenario::verify(&candidate)
            .is_ok_and(|official| !official.checks.is_empty() && official.passed())
    }

    pub(super) fn verify_exercise(&mut self) {
        self.reveal(Pane::Exercise);
        self.clear_verification();
        if !self.commit_text() {
            return;
        }
        let result = clp_scenario::verify(&self.editor.project);
        // Keep the scenario editor open when verification fails so its inline errors stay visible.
        if !(result.is_err() && self.exercise_subtab == ExerciseTab::Scenario) {
            self.exercise_subtab = ExerciseTab::Verify;
        }
        self.report = self.record_result(result);
        self.verified_revision = Some(self.editor.revision);
        self.advance_tutorial(TutorialStep::Verify);
        if let Some(report) = &self.report
            && !report.checks.is_empty()
            && report.passed()
        {
            if let Some(id) = self.active_lesson_id() {
                if self.passes_official_lesson(id) {
                    let target = self.reference_instructions_for_active();
                    if let Some(award) = evaluate_stars(&self.editor.project, target) {
                        if self.progress.record_stars(id, award.stars) && self.progress_persist {
                            self.record_result(platform::save_progress(&self.progress));
                        }
                        self.star_award = Some(award);
                    }
                }
            } else {
                self.star_award = evaluate_stars(&self.editor.project, None);
            }
        }
    }

    pub(super) fn start_fault_hunt(&mut self, seed: u64) {
        // Ensure a plant with injectable suspects is loaded (defaulting to motor if needed).
        if Hunt::suspects(&self.sim).is_empty() {
            if let Some(motor) = LESSONS.iter().find(|l| l.id == "motor")
                && let Some(project) = self.record_result(motor.project())
            {
                self.request_open_then(project, None, AfterOpen::StartHunt(seed));
            }
            return;
        }
        if !self.recompile_inner(None) {
            return;
        }
        let suspects = Hunt::suspects(&self.sim);
        let Some((first_port, first_fault)) = suspects.first().copied() else {
            self.log("A planta atual não suporta caça-falhas", true);
            return;
        };
        let result = Hunt::start(&mut self.sim, seed);
        if let Some(hunt) = self.record_result(result) {
            self.hunt = HuntSession {
                active: Some(hunt),
                seed,
                guess_port: first_port.to_owned(),
                guess_fault: first_fault,
                last_verdict: None,
                revealed: None,
                started_ms: self.sim.now_ms,
            };
            self.reveal(Pane::Exercise);
            self.exercise_subtab = ExerciseTab::Hunt;
            self.mode(Mode::Run);
            self.last_notice = None;
            self.log(
                format!("Caça-falhas iniciado (seed {seed}) — encontre a falha escondida"),
                false,
            );
        }
    }

    pub(super) fn submit_hunt_answer(&mut self) {
        let port = self.hunt.guess_port.clone();
        let fault = self.hunt.guess_fault;
        let Some(mut hunt) = self.hunt.active.take() else {
            return;
        };
        let verdict = hunt.answer(&self.sim, &port, fault);
        self.hunt.last_verdict = Some(verdict.clone());
        if verdict.correct() {
            self.hunt.revealed = Some(hunt.reveal());
            if self.progress.record_hunt(verdict.score) && self.progress_persist {
                self.record_result(platform::save_progress(&self.progress));
            }
            self.log(
                format!("Caça-falhas resolvido! Pontuação: {} pts", verdict.score),
                false,
            );
        } else {
            self.hunt.active = Some(hunt);
            self.log(
                if verdict.port_ok {
                    "Porta correta, mas o tipo de falha é outro"
                } else {
                    "Diagnóstico incorreto — continue investigando"
                },
                true,
            );
        }
    }

    pub(super) fn reveal_hunt_answer(&mut self) {
        if let Some(hunt) = self.hunt.active.take() {
            let (port, fault) = hunt.reveal();
            self.hunt.revealed = Some((port, fault));
            self.log(
                format!(
                    "Gabarito do caça-falhas: {} — {}",
                    process::caption(port),
                    self.fault_label(port, fault)
                ),
                false,
            );
        }
    }

    pub(super) fn exercise_and_hunt_ui(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        ui.horizontal_wrapped(|ui| {
            if tab(
                ui,
                self.exercise_subtab == ExerciseTab::Verify,
                "Verificar e dicas",
            ) {
                self.exercise_subtab = ExerciseTab::Verify;
            }
            let hunt_title = if self.hunt.active.is_some() {
                "Caça-falhas (ativo)"
            } else {
                "Caça-falhas"
            };
            if tab(ui, self.exercise_subtab == ExerciseTab::Hunt, hunt_title) {
                self.exercise_subtab = ExerciseTab::Hunt;
            }
            if tab(ui, self.exercise_subtab == ExerciseTab::Scenario, "Cenário") {
                self.exercise_subtab = ExerciseTab::Scenario;
            }
            if !self.is_free_project() {
                let mini_width = small_button_width(ui, "Mini-aula");
                let spacing = ui.spacing().item_spacing.x;
                let remaining = ui.available_size_before_wrap().x;
                if remaining > mini_width + spacing {
                    ui.add_space(remaining - mini_width - spacing);
                }
                if ui
                    .small_button("Mini-aula")
                    .on_hover_text("Explicação rápida desta planta e desafio de 1 passo")
                    .clicked()
                {
                    self.start_current_plant_mini_lesson();
                }
            }
        });
        ui.separator();
        match self.exercise_subtab {
            ExerciseTab::Verify => self.verify_tab_ui(ui, p),
            ExerciseTab::Hunt => self.hunt_tab_ui(ui, p),
            ExerciseTab::Scenario => self.scenario_tab_ui(ui, p),
        }
    }

    fn verify_tab_ui(&mut self, ui: &mut Ui, p: Palette) {
        let has_assertions = self
            .editor
            .project
            .scenario()
            .is_ok_and(|scenario| !scenario.assertions.is_empty());
        if !has_assertions {
            ui.label("Este cenário ainda não tem verificações. Abra a aba Cenário para adicionar eventos e verificações ao seu projeto.");
            return;
        }
        ScrollArea::vertical()
            .id_salt("exercise")
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                if let Ok(s) = self.editor.project.scenario() {
                    ui.label(&s.description);
                }
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button(if self.exercise.is_some() {
                            "Restaurar programa original"
                        } else {
                            "Começar com programa em branco"
                        })
                        .clicked()
                    {
                        self.exercise_toggle();
                        self.hint_level = 0;
                        self.star_award = None;
                    }
                    let verify_resp = ui.add(button("Verificar", LIVE));
                    self.tutorial_anchors.verify_btn = Some(verify_resp.rect);
                    if verify_resp.clicked() {
                        self.verify_exercise();
                    }
                    if let Some(report) = &self.report {
                        let good = report.checks.iter().filter(|c| c.passed).count();
                        ui.label(label(
                            format!("{good} de {} verificações passaram", report.checks.len()),
                            13.0,
                            if report.passed() { p.live } else { p.red },
                        ));
                        let max_levels = report
                            .checks
                            .iter()
                            .filter(|c| !c.passed)
                            .map(|c| c.assertion.hint_levels())
                            .max()
                            .unwrap_or(0);
                        if !report.passed() && max_levels > 0 {
                            if self.hint_level < max_levels {
                                let next = self.hint_level + 1;
                                if ui
                                    .add(button(
                                        &format!("Pedir dica ({next}/{max_levels})"),
                                        p.blue,
                                    ))
                                    .clicked()
                                {
                                    self.hint_level = next;
                                }
                            } else {
                                ui.label(label("Todas as dicas exibidas", 12.0, p.sub));
                            }
                        }
                    }
                });
                if let Some(award) = &self.star_award {
                    ui.add_space(4.0);
                    Frame::NONE
                        .fill(p.amber.gamma_multiply(0.16))
                        .stroke(Stroke::new(1.2, p.amber))
                        .corner_radius(5)
                        .inner_margin(Margin::symmetric(10, 5))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(label(star_glyphs(award.stars), 15.0, p.amber));
                                ui.label(label(&award.feedback, 12.5, p.ink));
                            });
                        });
                }
                if let Some(report) = &self.report {
                    if self.hint_level > 0 {
                        let hints: Vec<&str> = report
                            .checks
                            .iter()
                            .filter_map(|c| c.hint(self.hint_level - 1))
                            .collect();
                        if !hints.is_empty() {
                            ui.add_space(4.0);
                            Frame::NONE
                                .fill(p.rung_selected)
                                .stroke(Stroke::new(1.0, p.blue.gamma_multiply(0.5)))
                                .corner_radius(5)
                                .inner_margin(Margin::symmetric(10, 5))
                                .show(ui, |ui| {
                                    ui.label(label(
                                        format!("Dica (nível {}):", self.hint_level),
                                        12.5,
                                        p.blue,
                                    ));
                                    for hint_text in hints {
                                        ui.label(
                                            RichText::new(format!("• {hint_text}"))
                                                .size(12.5)
                                                .color(p.ink),
                                        );
                                    }
                                });
                        }
                    }
                    ui.add_space(3.0);
                    for check in &report.checks {
                        ui.colored_label(
                            if check.passed { p.live } else { p.red },
                            check.to_string(),
                        );
                    }
                }
            });
    }

    fn hunt_tab_ui(&mut self, ui: &mut Ui, p: Palette) {
        ScrollArea::vertical()
            .id_salt("hunt")
            .auto_shrink([false; 2])
            .show(ui, |ui| {
            if self.hunt.active.is_some() {
                // The answer controls are the first row so they stay visible even in a short
                // bottom strip (920×620 or 1366×768); seed, time and verdict can scroll.
                let elapsed_s = self.sim.now_ms.saturating_sub(self.hunt.started_ms) as f64 / 1000.0;
                let forcings = self
                    .hunt
                    .active
                    .as_ref()
                    .map_or(0, |hunt| hunt.forcings());
                let suspects = Hunt::suspects(&self.sim);
                let mut ports: Vec<&'static str> = Vec::new();
                for (port, _) in &suspects {
                    if !ports.contains(port) {
                        ports.push(port);
                    }
                }
                if !ports.iter().any(|p| *p == self.hunt.guess_port)
                    && let Some(&first) = ports.first()
                {
                    self.hunt.guess_port = first.to_owned();
                }
                let allowed_faults: Vec<Fault> = suspects
                    .iter()
                    .filter(|(port, _)| *port == self.hunt.guess_port)
                    .map(|(_, f)| *f)
                    .collect();
                if !allowed_faults.contains(&self.hunt.guess_fault)
                    && let Some(&first) = allowed_faults.first()
                {
                    self.hunt.guess_fault = first;
                }
                ui.horizontal_wrapped(|ui| {
                    ComboBox::from_id_salt("hunt-port")
                        .selected_text(process::caption(&self.hunt.guess_port))
                        .show_ui(ui, |ui| {
                            for port in &ports {
                                let text = format!("{} ({port})", process::caption(port));
                                ui.selectable_value(
                                    &mut self.hunt.guess_port,
                                    (*port).to_owned(),
                                    text,
                                );
                            }
                        });
                    let fault_names: Vec<String> = allowed_faults
                        .iter()
                        .map(|f| self.fault_label(&self.hunt.guess_port, *f))
                        .collect();
                    ComboBox::from_id_salt("hunt-fault")
                        .selected_text(
                            self.fault_label(&self.hunt.guess_port, self.hunt.guess_fault),
                        )
                        .show_ui(ui, |ui| {
                            for (fault, name) in allowed_faults.iter().zip(fault_names) {
                                ui.selectable_value(&mut self.hunt.guess_fault, *fault, name);
                            }
                        });
                    if ui.add(button("Enviar diagnóstico", LIVE)).clicked() {
                        self.submit_hunt_answer();
                    }
                    if ui.button("Revelar gabarito").clicked() {
                        self.reveal_hunt_answer();
                    }
                });
                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(label("Seed:", 12.5, p.sub));
                    ui.add(egui::DragValue::new(&mut self.hunt.seed).range(1..=9999));
                    if ui.add(button("Nova rodada", p.blue)).clicked() {
                        let seed = self.hunt.seed;
                        self.start_fault_hunt(seed);
                    }
                    ui.label(label(
                        format!("Tempo virtual: {elapsed_s:.1} s   ·   Forçamentos: {forcings}"),
                        12.5,
                        p.sub,
                    ));
                    if self.progress.hunt_best > 0 {
                        ui.label(label(
                            format!("Melhor pontuação: {} pts", self.progress.hunt_best),
                            12.0,
                            p.amber,
                        ));
                    }
                });
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.label(label("Seed:", 12.5, p.sub));
                    ui.add(egui::DragValue::new(&mut self.hunt.seed).range(1..=9999));
                    if ui.add(button("Iniciar caça-falhas", p.blue)).clicked() {
                        let seed = self.hunt.seed;
                        self.start_fault_hunt(seed);
                    }
                    if self.progress.hunt_best > 0 {
                        ui.label(label(
                            format!("Melhor pontuação: {} pts", self.progress.hunt_best),
                            12.0,
                            p.amber,
                        ));
                    }
                });
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "Uma falha escondida é injetada na planta pela seed. Investigue pelo Ladder, gráficos e forçamentos (cada forçamento custa 50 pts) e envie o diagnóstico.",
                    )
                    .color(p.sub),
                );
            }

            if let Some(verdict) = &self.hunt.last_verdict {
                ui.add_space(4.0);
                let (msg, color) = if verdict.correct() {
                    (
                        format!(
                            "Correto! {} pts ({:.1} s, {} forçamento(s))",
                            verdict.score,
                            verdict.elapsed_ms as f64 / 1000.0,
                            verdict.forcings
                        ),
                        p.live,
                    )
                } else if verdict.port_ok {
                    (
                        "Porta certa, mas o tipo de falha é outro. Tente novamente ou revele o gabarito.".into(),
                        p.amber,
                    )
                } else {
                    (
                        "Diagnóstico incorreto. Continue investigando pela planta e pelo Ladder.".into(),
                        p.red,
                    )
                };
                ui.label(label(msg, 13.0, color));
            }
            if let Some((port, fault)) = self.hunt.revealed {
                ui.label(label(
                    format!("Gabarito: {} ({port}) — {}", process::caption(port), self.fault_label(port, fault)),
                    12.5,
                    p.ink,
                ));
            }
        });
    }

    pub(super) fn trail_window(&mut self, ctx: &egui::Context) {
        if !self.show_trail {
            return;
        }
        let mut open = self.show_trail;
        let mut open_lesson: Option<(&'static str, bool)> = None;
        let mut launch_hunt = false;
        let mut launch_tour: Option<String> = None;
        let mut launch_classic_tutorial = false;
        let mut launch_mini: Option<String> = None;
        let active_id = self.active_lesson_id();
        let active_plant = self.editor.project.scenario().ok().map(|s| s.plant.clone());
        let total_possible = LESSONS.len() * 3;
        let earned = self.progress.total_stars();
        let completed = self.progress.stars.values().filter(|&&s| s > 0).count();
        if self.guided.trail_tab == tutorial::TrailTab::MiniLessons
            && self.guided.selected_plant.is_empty()
        {
            self.sync_selected_mini_plant();
        }
        let mut active_tab = self.guided.trail_tab;
        let mut selected_plant = self.guided.selected_plant.clone();
        let screen = ctx.content_rect();
        let width = (screen.width() - 40.0).clamp(320.0, 640.0);
        let height = (screen.height() - 36.0).clamp(200.0, 490.0);
        // Keep the list/detail scroll areas inside the window instead of nesting fixed 320..380
        // px heights inside a shorter window.
        let body_height = (height - 56.0).max(80.0);
        let lessons_height = (body_height - 130.0).clamp(80.0, 320.0);
        let tours_height = (body_height - 130.0).clamp(80.0, 350.0);
        let plants_height = (body_height - 70.0).clamp(80.0, 380.0);
        let mini_height = (body_height - 105.0).clamp(80.0, 330.0);

        egui::Window::new("Trilha de aulas")
            .open(&mut open)
            .collapsible(false)
            .vscroll(true)
            .default_size(egui::vec2(width, height))
            .show(ctx, |ui| {
                let p = palette(ui);
                ui.horizontal(|ui| {
                    if tab(ui, active_tab == tutorial::TrailTab::Lessons, "Trilha de aulas") {
                        active_tab = tutorial::TrailTab::Lessons;
                    }
                    if tab(ui, active_tab == tutorial::TrailTab::Tours, "Tours guiados (30–60 s)") {
                        active_tab = tutorial::TrailTab::Tours;
                    }
                    if tab(ui, active_tab == tutorial::TrailTab::MiniLessons, "Mini-aulas (15 plantas)") {
                        active_tab = tutorial::TrailTab::MiniLessons;
                        if selected_plant.is_empty()
                            && let Some(plant) = &active_plant
                            && clp_scenario::tours::find_mini_lesson(plant).ok().flatten().is_some()
                        {
                            selected_plant = plant.clone();
                        }
                    }
                });
                ui.separator();

                match active_tab {
                    tutorial::TrailTab::Lessons => {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(label(
                                format!("★ {earned} / {total_possible} estrelas"),
                                15.0,
                                p.amber,
                            ));
                            ui.separator();
                            ui.label(label(
                                format!("{completed} de {} aulas concluídas", LESSONS.len()),
                                13.0,
                                p.sub,
                            ));
                            if self.progress.hunt_best > 0 {
                                ui.separator();
                                ui.label(label(
                                    format!("Caça-falhas: {} pts", self.progress.hunt_best),
                                    13.0,
                                    p.blue,
                                ));
                            }
                        });
                        let frac = if total_possible > 0 {
                            earned as f32 / total_possible as f32
                        } else {
                            0.0
                        };
                        ui.add(egui::ProgressBar::new(frac).show_percentage());
                        ui.add_space(6.0);
                        ScrollArea::vertical()
                            .id_salt("trail-lessons-list")
                            .max_height(lessons_height)
                            .show(ui, |ui| {
                                for (idx, lesson) in LESSONS.iter().enumerate() {
                                    let parsed = clp_scenario::Scenario::parse(lesson.scenario).ok();
                                    let name = parsed
                                        .as_ref()
                                        .map_or_else(|| lesson.id.to_owned(), |s| s.name.clone());
                                    let plant_id = parsed.as_ref().map(|s| s.plant.clone());
                                    let stars = self.progress.stars.get(lesson.id).copied().unwrap_or(0);
                                    let is_current = active_id == Some(lesson.id);
                                    Frame::NONE
                                        .fill(if is_current {
                                            p.rung_selected
                                        } else {
                                            p.surface
                                        })
                                        .stroke(Stroke::new(
                                            1.0,
                                            if is_current { p.blue } else { p.line },
                                        ))
                                        .corner_radius(6)
                                        .inner_margin(Margin::symmetric(10, 6))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(format!("{:02}", idx + 1))
                                                        .monospace()
                                                        .color(p.sub),
                                                );
                                                ui.label(label(&name, 13.5, p.ink));
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        if ui.small_button("Praticar").clicked() {
                                                            open_lesson = Some((lesson.id, true));
                                                        }
                                                        if ui.small_button("Abrir").clicked() {
                                                            open_lesson = Some((lesson.id, false));
                                                        }
                                                        if let Some(plant) = plant_id
                                                            && ui
                                                                .small_button("Mini-aula")
                                                                .on_hover_text(
                                                                    "Tour guiado desta planta com sensores, atuadores e desafio",
                                                                )
                                                                .clicked()
                                                        {
                                                            launch_mini = Some(plant);
                                                        }
                                                        ui.label(label(
                                                            star_glyphs(stars),
                                                            14.0,
                                                            if stars > 0 { p.amber } else { p.line },
                                                        ));
                                                    },
                                                );
                                            });
                                        });
                                    ui.add_space(3.0);
                                }
                            });
                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui
                                .add(button("Iniciar Caça-falhas (motor)", p.blue))
                                .clicked()
                            {
                                launch_hunt = true;
                            }
                            ui.label(
                                RichText::new(
                                    "1★ passa nas verificações · 2★ sem bobina dupla · 3★ solução compacta",
                                )
                                .size(11.5)
                                .color(p.sub),
                            );
                        });
                    }
                    tutorial::TrailTab::Tours => {
                        ui.label(
                            RichText::new(
                                "Escolha um tour rápido: cada passo destaca a área real na tela e explica em linguagem simples. Aperte Esc ou Fechar quando quiser.",
                            )
                            .size(12.5)
                            .color(p.sub),
                        );
                        ui.add_space(6.0);
                        ScrollArea::vertical()
                            .id_salt("trail-tours-list")
                            .max_height(tours_height)
                            .show(ui, |ui| {
                                for tour in Self::bundled_tours() {
                                    Frame::NONE
                                        .fill(p.surface)
                                        .stroke(Stroke::new(1.0, p.line))
                                        .corner_radius(6)
                                        .inner_margin(Margin::symmetric(10, 8))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.vertical(|ui| {
                                                    ui.horizontal(|ui| {
                                                        ui.label(label(&tour.title, 14.0, p.ink));
                                                        ui.label(label(
                                                            format!(
                                                                "{} · {} passos",
                                                                tour.duration,
                                                                tour.steps.len()
                                                            ),
                                                            11.5,
                                                            p.blue,
                                                        ));
                                                    });
                                                    ui.label(
                                                        RichText::new(&tour.summary)
                                                            .size(12.0)
                                                            .color(p.sub),
                                                    );
                                                });
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        if ui
                                                            .add(button("Iniciar tour", p.blue))
                                                            .clicked()
                                                        {
                                                            launch_tour = Some(tour.id.clone());
                                                        }
                                                    },
                                                );
                                            });
                                        });
                                    ui.add_space(4.0);
                                }
                            });
                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui.button("Tutorial inicial (3 passos)").clicked() {
                                launch_classic_tutorial = true;
                            }
                            ui.label(
                                RichText::new("Executar → Forçar sinais → Verificar exercício")
                                    .size(11.5)
                                    .color(p.sub),
                            );
                        });
                    }
                    tutorial::TrailTab::MiniLessons => {
                        let items = Self::bundled_mini_lessons();
                        if selected_plant.is_empty()
                            && let Some(first) = items.first()
                        {
                            selected_plant = first.plant.clone();
                        }
                        ui.columns(2, |cols| {
                            cols[0].label(label("Escolha a planta", 12.5, p.sub));
                            cols[0].add_space(4.0);
                            ScrollArea::vertical()
                                .id_salt("mini-lesson-plants")
                                .max_height(plants_height)
                                .show(&mut cols[0], |ui| {
                                    for item in items {
                                        let is_sel = selected_plant == item.plant;
                                        let is_open = active_plant.as_deref() == Some(item.plant.as_str());
                                        let text = if is_open {
                                            format!("{} (aberta)", item.title)
                                        } else {
                                            item.title.clone()
                                        };
                                        if ui.selectable_label(is_sel, text).clicked() {
                                            selected_plant = item.plant.clone();
                                        }
                                    }
                                });

                            let chosen = items
                                .iter()
                                .find(|m| m.plant == selected_plant)
                                .or_else(|| items.first());
                            if let Some(mini) = chosen {
                                let col = &mut cols[1];
                                col.horizontal_wrapped(|ui| {
                                    ui.label(label(&mini.title, 15.0, p.ink));
                                    ui.label(label(&mini.duration, 12.0, p.blue));
                                });
                                col.add_space(4.0);
                                ScrollArea::vertical()
                                    .id_salt("mini-lesson-detail")
                                    .max_height(mini_height)
                                    .show(col, |ui| {
                                        ui.label(label("O que é a máquina", 12.5, p.ink));
                                        ui.label(
                                            RichText::new(&mini.machine).size(12.0).color(p.sub),
                                        );
                                        ui.add_space(6.0);
                                        tutorial::draw_signal_list(
                                            ui,
                                            "Sensores (entradas)",
                                            &mini.sensors,
                                            p.blue,
                                            p,
                                        );
                                        ui.add_space(4.0);
                                        tutorial::draw_signal_list(
                                            ui,
                                            "Atuadores (saídas)",
                                            &mini.actuators,
                                            p.amber,
                                            p,
                                        );
                                        ui.add_space(6.0);
                                        ui.label(label("O que o programa deve fazer", 12.5, p.ink));
                                        ui.label(RichText::new(&mini.goal).size(12.0).color(p.sub));
                                        ui.add_space(6.0);
                                        Frame::NONE
                                            .fill(p.pale)
                                            .stroke(Stroke::new(1.0, p.blue))
                                            .corner_radius(6)
                                            .inner_margin(Margin::same(8))
                                            .show(ui, |ui| {
                                                ui.label(label(
                                                    format!("Desafio de 1 passo: {}", mini.challenge.title),
                                                    12.5,
                                                    p.blue,
                                                ));
                                                ui.label(
                                                    RichText::new(&mini.challenge.prompt)
                                                        .size(12.0)
                                                        .color(p.ink),
                                                );
                                            });
                                    });
                                col.add_space(6.0);
                                col.horizontal_wrapped(|ui| {
                                    if ui.add(button("Guiar na tela", p.blue)).clicked() {
                                        launch_mini = Some(mini.plant.clone());
                                    }
                                    if ui.button("Praticar do zero").clicked()
                                        && let Some(lesson) =
                                            LESSONS.iter().find(|l| l.id == mini.lesson_id)
                                    {
                                        open_lesson = Some((lesson.id, true));
                                    }
                                });
                            }
                        });
                    }
                }
            });

        self.guided.trail_tab = active_tab;
        self.guided.selected_plant = selected_plant;
        self.show_trail = open
            && open_lesson.is_none()
            && !launch_hunt
            && launch_tour.is_none()
            && !launch_classic_tutorial
            && launch_mini.is_none();
        if let Some(tour_id) = launch_tour {
            self.start_tour(&tour_id);
        }
        if launch_classic_tutorial {
            self.start_tutorial_persisted();
        }
        if let Some(plant) = launch_mini {
            self.start_mini_lesson(&plant);
        }
        if let Some((id, practice)) = open_lesson
            && let Some(lesson) = LESSONS.iter().find(|l| l.id == id)
            && let Some(project) = self.record_result(lesson.project())
        {
            let after = if practice {
                AfterOpen::Practice
            } else {
                AfterOpen::None
            };
            self.request_open_then(project, None, after);
        }
        if launch_hunt {
            let seed = self.hunt.seed;
            if (self.active_lesson_id() != Some("motor") || self.exercise.is_some())
                && let Some(motor) = LESSONS.iter().find(|l| l.id == "motor")
                && let Some(project) = self.record_result(motor.project())
            {
                self.request_open_then(project, None, AfterOpen::StartHunt(seed));
            } else {
                self.start_fault_hunt(seed);
            }
        }
    }
}
