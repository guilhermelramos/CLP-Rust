use super::*;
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

/// Screen rectangles captured while rendering the real target controls.
#[derive(Default, Clone, Copy)]
pub(super) struct TutorialAnchors {
    pub(super) run: Option<Rect>,
    pub(super) force_tab: Option<Rect>,
    pub(super) force_btn: Option<Rect>,
    pub(super) verify_tab: Option<Rect>,
    pub(super) verify_btn: Option<Rect>,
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
}

impl Workbench {
    /// Start the interactive three-step tutorial from step 1 (Executar).
    pub fn start_tutorial(&mut self) {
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

    pub(super) fn tutorial_overlay(&mut self, ctx: &egui::Context) {
        let Some(step) = self.tutorial else {
            return;
        };
        let screen = ctx.content_rect();
        let target = self.tutorial_anchors.rect_for(step);
        let p = if ctx.theme() == egui::Theme::Dark {
            DARK
        } else {
            LIGHT
        };

        let card_width = 308.0_f32.min((screen.width() - 24.0).max(200.0));
        let margin = 12.0;

        let (card_pos, pivot, place_below) = if let Some(anchor) = target {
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
                )
            } else {
                (
                    pos2(x, (anchor.top() - 14.0).min(screen.bottom() - margin)),
                    Align2::LEFT_BOTTOM,
                    false,
                )
            }
        } else {
            (screen.center(), Align2::CENTER_CENTER, true)
        };

        // Highlight ring around the real widget without intercepting pointer clicks on it.
        if let Some(anchor) = target {
            let ring_painter =
                ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("tutorial-ring")));
            let ring = anchor.expand(3.5);
            ring_painter.rect_stroke(
                ring.expand(2.5),
                8.0,
                Stroke::new(4.0, p.blue.gamma_multiply(0.24)),
                StrokeKind::Outside,
            );
            ring_painter.rect_stroke(ring, 6.0, Stroke::new(2.4, p.blue), StrokeKind::Outside);
        }

        let mut action: Option<TutorialAction> = None;
        let area_resp = Area::new(Id::unique("tutorial-balloon"))
            .order(Order::Foreground)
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
                        ui.horizontal(|ui| {
                            ui.label(label(format!("Passo {} de 3", step.index()), 11.5, p.blue));
                            for i in 1..=3 {
                                let (dot_rect, _) =
                                    ui.allocate_exact_size(vec2(8.0, 8.0), egui::Sense::hover());
                                let fill = if i <= step.index() { p.blue } else { p.line };
                                ui.painter().circle_filled(dot_rect.center(), 3.2, fill);
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("Pular tutorial").clicked() {
                                    action = Some(TutorialAction::Skip);
                                }
                            });
                        });
                        ui.add_space(4.0);
                        ui.label(label(step.title(), 15.0, p.ink));
                        ui.add_space(2.0);
                        ui.label(RichText::new(step.body()).size(13.0).color(p.sub));
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if let Some(prev) = step.prev()
                                && ui.button("Anterior").clicked()
                            {
                                action = Some(TutorialAction::Go(prev));
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if let Some(next) = step.next() {
                                    if ui.add(button("Próximo", p.blue)).clicked() {
                                        action = Some(TutorialAction::Go(next));
                                    }
                                } else if ui.add(button("Concluir", p.live)).clicked() {
                                    action = Some(TutorialAction::Skip);
                                }
                            });
                        });
                    });
            });

        // Paint a pointer beak linking the card to the highlighted target.
        if let Some(anchor) = target {
            let card = area_resp.response.rect;
            let painter =
                ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("tutorial-beak")));
            let tip_x = anchor
                .center()
                .x
                .clamp(card.left() + 18.0, card.right() - 18.0);
            let (tip, base_a, base_b) = if place_below && card.top() >= anchor.bottom() {
                (
                    Pos2::new(tip_x, card.top() - 9.0),
                    Pos2::new(tip_x - 8.0, card.top() + 1.0),
                    Pos2::new(tip_x + 8.0, card.top() + 1.0),
                )
            } else if !place_below && card.bottom() <= anchor.top() {
                (
                    Pos2::new(tip_x, card.bottom() + 9.0),
                    Pos2::new(tip_x - 8.0, card.bottom() - 1.0),
                    Pos2::new(tip_x + 8.0, card.bottom() - 1.0),
                )
            } else {
                let mid = card.center();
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
            // Small step tag near the top-right of the highlight ring when there is room.
            let badge_pos = pos2(anchor.right() + 6.0, anchor.top());
            if badge_pos.x + 18.0 < screen.right() {
                painter.text(
                    badge_pos,
                    Align2::LEFT_TOP,
                    format!("{}", step.index()),
                    bold(11.0),
                    p.blue,
                );
            }
        }

        if let Some(act) = action {
            match act {
                TutorialAction::Go(next) => self.set_tutorial_step(next),
                TutorialAction::Skip => self.finish_tutorial(),
            }
        }
    }
}

enum TutorialAction {
    Go(TutorialStep),
    Skip,
}
