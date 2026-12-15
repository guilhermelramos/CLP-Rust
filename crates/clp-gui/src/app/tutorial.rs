use super::*;
use clp_scenario::tours::{
    MiniLesson, SignalNote, Tour, TourTarget, all_mini_lessons, all_tours, find_mini_lesson,
    find_tour,
};
use egui::{Align2, Area, Id, LayerId, Order, Pos2, Rect, Shape, StrokeKind, pos2};

/// Guided three-step onboarding callouts anchored to Run, Force, and Verify.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum TutorialStep {
    Run,
    Force,
    Verify,
}

impl TutorialStep {
    pub(super) fn index(self) -> usize {
        match self {
            Self::Run => 1,
            Self::Force => 2,
            Self::Verify => 3,
        }
    }

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Run => "1. Executar o programa",
            Self::Force => "2. Forçar sinais",
            Self::Verify => "3. Verificar exercício",
        }
    }

    pub(super) fn body(self) -> &'static str {
        match self {
            Self::Run => {
                "Use o seletor RUN (ou F5) para colocar ou retomar o CLP em RUN e acompanhar a corrente no Ladder e a planta ao vivo."
            }
            Self::Force => {
                "Em Observação e força, clique em 0 ou 1 (ou Forçar) na coluna Forçamento para simular falhas de sensor e testar proteções sem mexer na planta."
            }
            Self::Verify => {
                "Na aba Exercício, clique em Verificar para testar sua lógica automaticamente contra os requisitos da aula."
            }
        }
    }

    pub(super) fn prev(self) -> Option<Self> {
        match self {
            Self::Run => None,
            Self::Force => Some(Self::Run),
            Self::Verify => Some(Self::Force),
        }
    }

    pub(super) fn next(self) -> Option<Self> {
        match self {
            Self::Run => Some(Self::Force),
            Self::Force => Some(Self::Verify),
            Self::Verify => None,
        }
    }
}

/// Tabs of the learning window (`Trilha de aulas`, `Tours guiados`, `Mini-aulas`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum TrailTab {
    #[default]
    Lessons,
    Tours,
    MiniLessons,
}

/// Active guided tour or per-plant mini-lesson rendered with the shared callout engine.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum GuidedSession {
    Tour { id: String, step: usize },
    MiniLesson { plant: String, step: usize },
}

/// State for U7 guided tours, mini-lessons and the learning window tabs.
#[derive(Default)]
pub(super) struct GuidedState {
    pub(super) active: Option<GuidedSession>,
    pub(super) trail_tab: TrailTab,
    pub(super) selected_plant: String,
}

/// Screen rectangles captured while rendering the real target controls and panels.
#[derive(Default, Clone, Copy)]
pub(super) struct TutorialAnchors {
    pub(super) run: Option<Rect>,
    pub(super) step: Option<Rect>,
    pub(super) phases: Option<Rect>,
    pub(super) force_tab: Option<Rect>,
    pub(super) force_btn: Option<Rect>,
    pub(super) verify_tab: Option<Rect>,
    pub(super) verify_btn: Option<Rect>,
    pub(super) ladder: Option<Rect>,
    pub(super) plant: Option<Rect>,
    pub(super) status_bar: Option<Rect>,
    pub(super) palette_contacts: Option<Rect>,
    pub(super) palette_coil: Option<Rect>,
    pub(super) watch_panel: Option<Rect>,
    pub(super) expand_plant: Option<Rect>,
    pub(super) panel_tabs: Option<Rect>,
    pub(super) tags_panel: Option<Rect>,
    pub(super) events_panel: Option<Rect>,
    pub(super) io_panel: Option<Rect>,
}

impl TutorialAnchors {
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(super) fn rect_for(self, step: TutorialStep) -> Option<Rect> {
        match step {
            TutorialStep::Run => self.run,
            TutorialStep::Force => self.force_btn.or(self.force_tab),
            TutorialStep::Verify => self.verify_btn.or(self.verify_tab),
        }
    }

    pub(super) fn rect_for_target(self, target: TourTarget) -> Option<Rect> {
        match target {
            TourTarget::Ladder => self.ladder,
            TourTarget::Plant => self.plant,
            TourTarget::StatusBar => self.status_bar,
            TourTarget::PaletteContacts => self.palette_contacts,
            TourTarget::PaletteCoil => self.palette_coil,
            TourTarget::RunButton => self.run,
            TourTarget::StepButton => self.step,
            TourTarget::PhasesButton => self.phases,
            TourTarget::WatchPanel => self.watch_panel.or(self.force_tab),
            TourTarget::ForceControl => self.force_btn.or(self.watch_panel).or(self.force_tab),
            TourTarget::VerifyButton => self.verify_btn.or(self.verify_tab),
            TourTarget::ExpandPlant => self.expand_plant.or(self.plant),
            TourTarget::PanelTabs => self.panel_tabs,
            TourTarget::TagsPanel => self.tags_panel,
            TourTarget::EventsPanel => self.events_panel,
            TourTarget::IoPanel => self.io_panel,
        }
    }
}

const MINI_LESSON_STEPS: usize = 4;

fn mini_lesson_target(mini: &MiniLesson, step: usize) -> TourTarget {
    match step {
        0 => TourTarget::Plant,
        1 => TourTarget::TagsPanel,
        2 => TourTarget::Ladder,
        _ => mini.challenge.target,
    }
}

impl Workbench {
    /// Start the interactive three-step tutorial from step 1 (Executar).
    pub fn start_tutorial(&mut self) {
        self.guided.active = None;
        self.tutorial = Some(TutorialStep::Run);
    }

    /// Start the tutorial from a UI action, persisting completion so first-run does not repeat it.
    pub(super) fn start_tutorial_persisted(&mut self) {
        self.tutorial_persist = true;
        self.start_tutorial();
    }

    /// Start the tutorial automatically only on the very first run of the app.
    pub fn start_tutorial_if_first_run(&mut self) {
        self.tutorial_persist = true;
        if self.experience_prompt || !self.look.first_run_tutorial() {
            return;
        }
        if !platform::tutorial_seen() {
            self.start_tutorial();
        }
    }

    pub(super) fn set_tutorial_step(&mut self, step: TutorialStep) {
        self.tutorial = Some(step);
        match step {
            TutorialStep::Run => {}
            TutorialStep::Force => self.reveal(Pane::Watch),
            TutorialStep::Verify => {
                self.reveal(Pane::Exercise);
                self.exercise_subtab = ExerciseTab::Verify;
            }
        }
    }

    pub(super) fn advance_tutorial(&mut self, expected: TutorialStep) {
        if self.tutorial != Some(expected) {
            return;
        }
        if let Some(next) = expected.next() {
            self.set_tutorial_step(next);
        } else {
            self.finish_tutorial();
        }
    }

    pub(super) fn finish_tutorial(&mut self) {
        self.tutorial = None;
        if self.tutorial_persist {
            platform::mark_tutorial_seen();
        }
    }

    /// Open the learning window directly on a given tab (`Lessons`, `Tours`, or `MiniLessons`).
    pub(super) fn open_learn_tab(&mut self, tab: TrailTab) {
        self.guided.trail_tab = tab;
        if tab == TrailTab::MiniLessons {
            self.sync_selected_mini_plant();
        }
        self.show_trail = true;
    }

    pub(super) fn sync_selected_mini_plant(&mut self) {
        if let Ok(scenario) = self.editor.project.scenario()
            && find_mini_lesson(&scenario.plant).ok().flatten().is_some()
        {
            self.guided.selected_plant = scenario.plant.clone();
            return;
        }
        if self.guided.selected_plant.is_empty()
            && let Ok(items) = all_mini_lessons()
            && let Some(first) = items.first()
        {
            self.guided.selected_plant = first.plant.clone();
        }
    }

    /// Start one of the short guided tours from `examples/tours/tours.toml`.
    pub fn start_tour(&mut self, id: &str) -> bool {
        let Ok(Some(tour)) = find_tour(id) else {
            return false;
        };
        let Some(first) = tour.steps.first() else {
            return false;
        };
        self.tutorial = None;
        self.show_trail = false;
        self.guided.active = Some(GuidedSession::Tour {
            id: tour.id.clone(),
            step: 0,
        });
        self.prepare_tour_target(first.target);
        true
    }

    /// Start the guided mini-lesson for `plant`, opening its official lesson first when needed.
    pub fn start_mini_lesson(&mut self, plant: &str) -> bool {
        let Ok(Some(mini)) = find_mini_lesson(plant) else {
            return false;
        };
        self.show_trail = false;
        self.guided.selected_plant = mini.plant.clone();
        let on_target_plant = !self.is_free_project()
            && self
                .editor
                .project
                .scenario()
                .is_ok_and(|s| s.plant == mini.plant);
        if on_target_plant {
            self.start_mini_lesson_now(&mini.plant);
            return true;
        }
        if let Some(lesson) = LESSONS.iter().find(|l| l.id == mini.lesson_id)
            && let Some(project) = self.record_result(lesson.project())
        {
            self.request_open_then(
                project,
                None,
                AfterOpen::StartMiniLesson(mini.plant.as_str()),
            );
            return true;
        }
        false
    }

    /// Start the mini-lesson overlay immediately on the already-open plant.
    pub(super) fn start_mini_lesson_now(&mut self, plant: &str) {
        let Ok(Some(mini)) = find_mini_lesson(plant) else {
            return;
        };
        self.tutorial = None;
        self.show_trail = false;
        self.guided.selected_plant = mini.plant.clone();
        self.guided.active = Some(GuidedSession::MiniLesson {
            plant: mini.plant.clone(),
            step: 0,
        });
        self.prepare_tour_target(mini_lesson_target(mini, 0));
    }

    /// Start the mini-lesson for the currently open plant (or open the mini-lessons picker if free).
    pub(super) fn start_current_plant_mini_lesson(&mut self) {
        let plant = self.editor.project.scenario().ok().map(|s| s.plant.clone());
        if let Some(plant) = plant
            && find_mini_lesson(&plant).ok().flatten().is_some()
        {
            self.start_mini_lesson(&plant);
            return;
        }
        self.open_learn_tab(TrailTab::MiniLessons);
    }

    pub(super) fn close_guided(&mut self) {
        self.guided.active = None;
    }

    /// Ensure the panel or view that contains `target` is visible before highlighting it.
    pub(super) fn prepare_tour_target(&mut self, target: TourTarget) {
        match target {
            TourTarget::Ladder | TourTarget::PaletteContacts | TourTarget::PaletteCoil => {
                self.reveal(if matches!(target, TourTarget::Ladder) {
                    Pane::Editor
                } else {
                    Pane::Instructions
                });
                if self.page != Page::Ladder && self.commit_text() {
                    self.page = Page::Ladder;
                    self.source = formatted_program(&self.editor.project);
                    self.wiring_edit = self.editor.project.wiring.clone();
                }
            }
            TourTarget::Plant | TourTarget::ExpandPlant => self.reveal(Pane::Plant),
            TourTarget::WatchPanel | TourTarget::ForceControl => self.reveal(Pane::Watch),
            TourTarget::VerifyButton => {
                self.reveal(Pane::Exercise);
                self.exercise_subtab = ExerciseTab::Verify;
            }
            TourTarget::TagsPanel => self.reveal(Pane::Tags),
            TourTarget::EventsPanel => self.reveal(Pane::Events),
            TourTarget::IoPanel => self.reveal(Pane::Io),
            TourTarget::PanelTabs => {
                let any_visible = Pane::OPTIONAL.into_iter().any(|p| self.is_pane_active(p));
                if !any_visible {
                    self.reveal(Pane::Plant);
                }
            }
            TourTarget::StatusBar
            | TourTarget::RunButton
            | TourTarget::StepButton
            | TourTarget::PhasesButton => {}
        }
    }

    fn set_guided_step(&mut self, next_step: usize) {
        let Some(session) = self.guided.active.clone() else {
            return;
        };
        match session {
            GuidedSession::Tour { id, .. } => {
                if let Ok(Some(tour)) = find_tour(&id)
                    && let Some(step_data) = tour.steps.get(next_step)
                {
                    self.guided.active = Some(GuidedSession::Tour {
                        id,
                        step: next_step,
                    });
                    self.prepare_tour_target(step_data.target);
                }
            }
            GuidedSession::MiniLesson { plant, .. } => {
                if let Ok(Some(mini)) = find_mini_lesson(&plant)
                    && next_step < MINI_LESSON_STEPS
                {
                    self.guided.active = Some(GuidedSession::MiniLesson {
                        plant,
                        step: next_step,
                    });
                    self.prepare_tour_target(mini_lesson_target(mini, next_step));
                }
            }
        }
    }

    pub(super) fn tutorial_overlay(&mut self, ctx: &egui::Context) {
        if let Some(step) = self.tutorial {
            let target = self.tutorial_anchors.rect_for(step);
            let card = CalloutData {
                kicker: None,
                step_index: step.index(),
                step_count: 3,
                skip_label: "Pular tutorial",
                title: step.title(),
                body: step.body(),
                hint: None,
                signals: None,
                extra_action: None,
            };
            if let Some(act) = draw_callout(ctx, target, &card) {
                match act {
                    CalloutAction::Prev => {
                        if let Some(prev) = step.prev() {
                            self.set_tutorial_step(prev);
                        }
                    }
                    CalloutAction::Next => {
                        if let Some(next) = step.next() {
                            self.set_tutorial_step(next);
                        } else {
                            self.finish_tutorial();
                        }
                    }
                    CalloutAction::Close => self.finish_tutorial(),
                    CalloutAction::Practice => {}
                }
            }
            return;
        }
        self.guided_overlay(ctx);
    }

    fn guided_overlay(&mut self, ctx: &egui::Context) {
        let Some(session) = self.guided.active.clone() else {
            return;
        };
        match session {
            GuidedSession::Tour { id, step } => {
                let Ok(Some(tour)) = find_tour(&id) else {
                    self.guided.active = None;
                    return;
                };
                let Some(step_data) = tour.steps.get(step) else {
                    self.guided.active = None;
                    return;
                };
                let target = self.tutorial_anchors.rect_for_target(step_data.target);
                let kicker = format!("{} · {}", tour.title, tour.duration);
                let hint = (!step_data.hint.is_empty()).then_some(step_data.hint.as_str());
                let card = CalloutData {
                    kicker: Some(&kicker),
                    step_index: step + 1,
                    step_count: tour.steps.len(),
                    skip_label: "Fechar",
                    title: &step_data.title,
                    body: &step_data.body,
                    hint,
                    signals: None,
                    extra_action: None,
                };
                if let Some(act) = draw_callout(ctx, target, &card) {
                    self.apply_guided_action(step, tour.steps.len(), None, act);
                }
            }
            GuidedSession::MiniLesson { plant, step } => {
                let Ok(Some(mini)) = find_mini_lesson(&plant) else {
                    self.guided.active = None;
                    return;
                };
                let target_kind = mini_lesson_target(mini, step);
                let target = self.tutorial_anchors.rect_for_target(target_kind);
                let kicker = format!("Mini-aula · {} ({})", mini.title, mini.duration);
                let challenge_title = format!("4. Desafio: {}", mini.challenge.title);
                let (title, body, hint, signals, extra_action) = match step {
                    0 => (
                        "1. O que é esta máquina",
                        mini.machine.as_str(),
                        Some(
                            "Observe a planta destacada: clique nos botões dela para ver como responde.",
                        ),
                        None,
                        None,
                    ),
                    1 => (
                        "2. Sensores e atuadores",
                        "Cada peça física liga em uma entrada ou saída do CLP. Confira os nomes (tags) e endereços usados nesta aula:",
                        Some(
                            "Você pode consultar ou filtrar todos estes sinais na aba Tags (Ctrl+3).",
                        ),
                        Some((mini.sensors.as_slice(), mini.actuators.as_slice())),
                        None,
                    ),
                    2 => (
                        "3. O que o programa deve fazer",
                        mini.goal.as_str(),
                        Some(
                            "Leia os degraus da esquerda para a direita para ligar cada condição à saída.",
                        ),
                        None,
                        None,
                    ),
                    _ => (
                        challenge_title.as_str(),
                        mini.challenge.prompt.as_str(),
                        Some(mini.challenge.hint.as_str()),
                        None,
                        Some("Praticar do zero"),
                    ),
                };
                let card = CalloutData {
                    kicker: Some(&kicker),
                    step_index: step + 1,
                    step_count: MINI_LESSON_STEPS,
                    skip_label: "Fechar",
                    title,
                    body,
                    hint,
                    signals,
                    extra_action,
                };
                if let Some(act) = draw_callout(ctx, target, &card) {
                    self.apply_guided_action(
                        step,
                        MINI_LESSON_STEPS,
                        Some(mini.lesson_id.as_str()),
                        act,
                    );
                }
            }
        }
    }

    fn apply_guided_action(
        &mut self,
        step: usize,
        total: usize,
        lesson_id: Option<&str>,
        act: CalloutAction,
    ) {
        match act {
            CalloutAction::Prev => {
                if let Some(prev) = step.checked_sub(1) {
                    self.set_guided_step(prev);
                }
            }
            CalloutAction::Next => {
                if step + 1 < total {
                    self.set_guided_step(step + 1);
                } else {
                    self.guided.active = None;
                }
            }
            CalloutAction::Close => self.guided.active = None,
            CalloutAction::Practice => {
                self.guided.active = None;
                if let Some(id) = lesson_id
                    && let Some(lesson) = LESSONS.iter().find(|l| l.id == id)
                    && let Some(project) = self.record_result(lesson.project())
                {
                    self.request_open_then(project, None, AfterOpen::Practice);
                }
            }
        }
    }

    /// Expose loaded tours for the learning window without panicking.
    pub(super) fn bundled_tours() -> &'static [Tour] {
        all_tours().unwrap_or(&[])
    }

    /// Expose loaded mini-lessons for the learning window without panicking.
    pub(super) fn bundled_mini_lessons() -> &'static [MiniLesson] {
        all_mini_lessons().unwrap_or(&[])
    }
}

struct CalloutData<'a> {
    kicker: Option<&'a str>,
    step_index: usize,
    step_count: usize,
    skip_label: &'a str,
    title: &'a str,
    body: &'a str,
    hint: Option<&'a str>,
    signals: Option<(&'a [SignalNote], &'a [SignalNote])>,
    extra_action: Option<&'a str>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CalloutAction {
    Prev,
    Next,
    Close,
    Practice,
}

fn draw_callout(
    ctx: &egui::Context,
    target: Option<Rect>,
    card: &CalloutData<'_>,
) -> Option<CalloutAction> {
    let screen = ctx.content_rect();
    let p = if ctx.theme() == egui::Theme::Dark {
        DARK
    } else {
        LIGHT
    };

    let desired_w: f32 = if card.signals.is_some() { 390.0 } else { 324.0 };
    let card_width = desired_w.min((screen.width() - 24.0).max(220.0));
    let margin = 12.0;

    let (card_pos, pivot, place_below, draw_beak) = if let Some(anchor) = target {
        let tall_panel = anchor.height() > screen.height() * 0.42;
        if tall_panel {
            // For large panels (Ladder, Plant, Tags), place the card neatly on the opposite side
            // so the student can see both the highlighted panel and the explanation at once.
            let anchor_on_left = anchor.center().x < screen.center().x;
            let x = if anchor_on_left {
                (anchor.right() + 14.0).min(screen.right() - card_width - margin)
            } else {
                (anchor.left() - card_width - 14.0).max(screen.left() + margin)
            };
            let y = (anchor.top() + 18.0).clamp(
                screen.top() + margin,
                (screen.bottom() - 240.0).max(screen.top() + margin),
            );
            (pos2(x, y), Align2::LEFT_TOP, false, false)
        } else {
            let below = anchor.center().y < screen.center().y;
            let raw_x = anchor.center().x - card_width * 0.5;
            let x = raw_x.clamp(
                screen.left() + margin,
                (screen.right() - card_width - margin).max(screen.left() + margin),
            );
            if below {
                (
                    pos2(x, (anchor.bottom() + 14.0).max(screen.top() + margin)),
                    Align2::LEFT_TOP,
                    true,
                    true,
                )
            } else {
                (
                    pos2(x, (anchor.top() - 14.0).min(screen.bottom() - margin)),
                    Align2::LEFT_BOTTOM,
                    false,
                    true,
                )
            }
        }
    } else {
        (screen.center(), Align2::CENTER_CENTER, true, false)
    };

    // Highlight ring around the real widget or panel without intercepting pointer clicks.
    if let Some(anchor) = target {
        let ring_painter =
            ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("tutorial-ring")));
        let inset = if anchor.height() > screen.height() * 0.42 {
            anchor.shrink(2.0)
        } else {
            anchor.expand(3.5)
        };
        ring_painter.rect_stroke(
            inset.expand(2.5),
            8.0,
            Stroke::new(4.0, p.blue.gamma_multiply(0.24)),
            StrokeKind::Outside,
        );
        ring_painter.rect_stroke(inset, 6.0, Stroke::new(2.4, p.blue), StrokeKind::Outside);
    }

    let mut action: Option<CalloutAction> = None;
    let area_resp = Area::new(Id::unique("tutorial-balloon"))
        .order(Order::Foreground)
        .fade_in(false)
        .pivot(pivot)
        .fixed_pos(card_pos)
        .show(ctx, |ui| {
            Frame::NONE
                .fill(p.surface)
                .stroke(Stroke::new(1.8, p.blue))
                .corner_radius(8)
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(card_width - 24.0);
                    if let Some(kicker) = card.kicker {
                        ui.label(label(kicker, 11.5, p.sub));
                        ui.add_space(2.0);
                    }
                    ui.horizontal(|ui| {
                        ui.label(label(
                            format!("Passo {} de {}", card.step_index, card.step_count),
                            11.5,
                            p.blue,
                        ));
                        for i in 1..=card.step_count {
                            let (dot_rect, _) =
                                ui.allocate_exact_size(vec2(8.0, 8.0), egui::Sense::hover());
                            let fill = if i <= card.step_index { p.blue } else { p.line };
                            ui.painter().circle_filled(dot_rect.center(), 3.2, fill);
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button(card.skip_label).clicked() {
                                action = Some(CalloutAction::Close);
                            }
                        });
                    });
                    ui.add_space(4.0);
                    ui.label(label(card.title, 15.0, p.ink));
                    ui.add_space(3.0);
                    ui.label(RichText::new(card.body).size(13.0).color(p.sub));
                    if let Some((sensors, actuators)) = card.signals {
                        ui.add_space(6.0);
                        ScrollArea::vertical()
                            .id_salt("mini-lesson-signals")
                            .max_height(190.0)
                            .show(ui, |ui| {
                                draw_signal_list(ui, "Sensores (entradas)", sensors, p.blue, p);
                                ui.add_space(4.0);
                                draw_signal_list(ui, "Atuadores (saídas)", actuators, p.amber, p);
                            });
                    }
                    if let Some(hint) = card.hint {
                        ui.add_space(6.0);
                        Frame::NONE
                            .fill(p.pale)
                            .corner_radius(5)
                            .inner_margin(Margin::symmetric(8, 5))
                            .show(ui, |ui| {
                                ui.label(RichText::new(hint).size(12.0).color(p.ink));
                            });
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if card.step_index > 1 && ui.button("Anterior").clicked() {
                            action = Some(CalloutAction::Prev);
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if card.step_index < card.step_count {
                                if ui.add(button("Próximo", p.blue)).clicked() {
                                    action = Some(CalloutAction::Next);
                                }
                            } else if ui.add(button("Concluir", p.live)).clicked() {
                                action = Some(CalloutAction::Close);
                            }
                            if let Some(extra) = card.extra_action
                                && ui.button(extra).clicked()
                            {
                                action = Some(CalloutAction::Practice);
                            }
                        });
                    });
                });
        });

    // Paint a pointer beak linking the card to small highlighted controls.
    if draw_beak && let Some(anchor) = target {
        let card_rect = area_resp.response.rect;
        let painter =
            ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("tutorial-beak")));
        let tip_x = anchor
            .center()
            .x
            .clamp(card_rect.left() + 18.0, card_rect.right() - 18.0);
        let (tip, base_a, base_b) = if place_below && card_rect.top() >= anchor.bottom() {
            (
                Pos2::new(tip_x, card_rect.top() - 9.0),
                Pos2::new(tip_x - 8.0, card_rect.top() + 1.0),
                Pos2::new(tip_x + 8.0, card_rect.top() + 1.0),
            )
        } else if !place_below && card_rect.bottom() <= anchor.top() {
            (
                Pos2::new(tip_x, card_rect.bottom() + 9.0),
                Pos2::new(tip_x - 8.0, card_rect.bottom() - 1.0),
                Pos2::new(tip_x + 8.0, card_rect.bottom() - 1.0),
            )
        } else {
            let mid = card_rect.center();
            (mid, mid, mid)
        };
        if tip != base_a {
            painter.add(Shape::convex_polygon(
                vec![tip, base_a, base_b],
                p.surface,
                Stroke::NONE,
            ));
            painter.line_segment([base_a, tip], Stroke::new(1.8, p.blue));
            painter.line_segment([tip, base_b], Stroke::new(1.8, p.blue));
        }
        let badge_pos = pos2(anchor.right() + 6.0, anchor.top());
        if badge_pos.x + 18.0 < screen.right() {
            painter.text(
                badge_pos,
                Align2::LEFT_TOP,
                format!("{}", card.step_index),
                bold(11.0),
                p.blue,
            );
        }
    }

    action
}

pub(super) fn draw_signal_list(
    ui: &mut Ui,
    heading: &str,
    items: &[SignalNote],
    accent: egui::Color32,
    p: Palette,
) {
    ui.label(label(heading, 12.0, accent));
    for sig in items {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!("{} · {}", sig.tag, sig.address))
                    .monospace()
                    .strong()
                    .size(11.5)
                    .color(p.ink),
            );
            ui.label(RichText::new(&sig.role).size(11.5).color(p.sub));
        });
    }
}

#[cfg(test)]
mod tests;
