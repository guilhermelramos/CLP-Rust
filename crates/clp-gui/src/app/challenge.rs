//! Challenge screen (L15): list of challenges, statement, requirements, progressive hints and the
//! "Avaliar" button with 1..=3 stars. The grading itself lives in `clp_scenario::challenge`; this
//! file only picks the challenge, runs it against the open project and presents the outcome.

use super::trail::star_glyphs;
use super::*;
use clp_scenario::challenge::{CHALLENGES, Challenge, Outcome, Spec};
use std::sync::OnceLock;

/// A bundled challenge with its parsed statement.
pub(super) struct Entry {
    pub(super) challenge: &'static Challenge,
    pub(super) spec: Spec,
}

/// The bundled challenges, parsed once.
pub(super) fn entries() -> &'static [Entry] {
    static ENTRIES: OnceLock<Vec<Entry>> = OnceLock::new();
    ENTRIES.get_or_init(|| {
        CHALLENGES
            .iter()
            .filter_map(|challenge| challenge.spec().ok().map(|spec| Entry { challenge, spec }))
            .collect()
    })
}

/// Which bundled challenge `project` was started from, if any. The link lives in the project
/// metadata (`challenge`) so editing the scenario name or statement keeps it; files saved before
/// that field existed fall back to matching the original title and statement.
pub(super) fn identify(project: &Project) -> Option<usize> {
    if let Some(id) = project.challenge.as_deref()
        && let Some(index) = entries().iter().position(|e| e.challenge.id == id)
    {
        return Some(index);
    }
    let scenario = project.scenario().ok()?;
    entries()
        .iter()
        .position(|e| e.spec.title == scenario.name && e.spec.statement == scenario.description)
}

/// Stamps the challenge id on a project saved before the metadata field existed, so later edits
/// to the scenario text do not unlink it either.
pub(super) fn adopt_legacy(mut project: Project) -> Project {
    if project.challenge.is_none()
        && let Some(scenario) = project.scenario().ok()
        && let Some(entry) = entries()
            .iter()
            .find(|e| e.spec.title == scenario.name && e.spec.statement == scenario.description)
    {
        project.challenge = Some(entry.challenge.id.to_owned());
    }
    project
}

/// Highest hint tier among the requirements that are still failing.
fn hint_levels(spec: &Spec, outcome: &Outcome) -> usize {
    outcome
        .requirements
        .iter()
        .enumerate()
        .filter(|(_, r)| !r.passed)
        .map(|(i, _)| spec.hint_levels(i))
        .max()
        .unwrap_or(0)
}

/// Hints to show at `level` (1 is the vaguest), one per failing requirement that has any.
fn visible_hints<'a>(spec: &'a Spec, outcome: &Outcome, level: usize) -> Vec<(usize, &'a str)> {
    let Some(tier) = level.checked_sub(1) else {
        return Vec::new();
    };
    outcome
        .requirements
        .iter()
        .enumerate()
        .filter(|(_, r)| !r.passed)
        .filter_map(|(i, _)| spec.hint(i, tier).map(|text| (i, text)))
        .collect()
}

struct Graded {
    revision: u64,
    outcome: Outcome,
}

#[derive(Default)]
pub(super) struct ChallengeScreen {
    pub(super) open: bool,
    selected: usize,
    /// Hint tiers asked for since the challenge was opened; it only costs stars.
    hints: usize,
    graded: Option<Graded>,
    notice: Option<String>,
    /// Challenge the open project was recognised as on the last frame, to notice when it changes.
    followed: Option<usize>,
}

impl ChallengeScreen {
    /// What survives opening another project: the window and the selected row.
    pub(super) fn carried(&self) -> Self {
        Self {
            open: self.open,
            selected: self.selected,
            ..Self::default()
        }
    }
}

enum Action {
    Open(usize),
    Grade,
    Hint,
}

impl Workbench {
    pub(super) fn active_challenge(&self) -> Option<usize> {
        identify(&self.editor.project)
    }

    /// Pick a row of the list; a notice about another challenge no longer applies.
    fn select_challenge(&mut self, index: usize) {
        if self.challenge.selected != index {
            self.challenge.selected = index;
            self.challenge.notice = None;
        }
    }

    /// Follow the open project: when it turns out to be another challenge (a saved file opened,
    /// a recovered session), select that one instead of leaving the old row highlighted.
    fn sync_challenge_selection(&mut self) {
        let active = self.active_challenge();
        if active != self.challenge.followed {
            self.challenge.followed = active;
            if let Some(index) = active {
                self.select_challenge(index);
            }
        }
    }

    /// Load the empty program, plant and wiring of a challenge, keeping the current profile.
    pub(super) fn open_challenge(&mut self, index: usize) {
        let Some(entry) = entries().get(index) else {
            return;
        };
        self.select_challenge(index);
        self.challenge.notice = None;
        match entry
            .challenge
            .starter_in(self.editor.project.profile.clone())
        {
            Ok(project) => self.request_open(project, None),
            Err(error) => {
                let text = format!("Não foi possível abrir este desafio no perfil atual: {error}");
                self.log(text.clone(), true);
                self.challenge.notice = Some(text);
            }
        }
    }

    /// Run every hidden requirement against the open project and record the best stars.
    pub(super) fn grade_challenge(&mut self) {
        let Some(index) = self.active_challenge() else {
            return;
        };
        self.challenge.notice = None;
        if !self.commit_text() {
            self.challenge.notice =
                Some("O texto Ladder tem um erro. Corrija-o antes de avaliar.".into());
            return;
        }
        let entry = &entries()[index];
        match entry
            .challenge
            .grade(&self.editor.project, self.challenge.hints)
        {
            Ok(outcome) => {
                if self
                    .progress
                    .record_challenge(entry.challenge.id, outcome.stars)
                    && self.progress_persist
                {
                    let saved = platform::save_progress(&self.progress);
                    self.record_result(saved);
                }
                self.challenge.graded = Some(Graded {
                    revision: self.editor.revision,
                    outcome,
                });
            }
            Err(error) => {
                self.log(error.to_string(), true);
                self.challenge.notice = Some(error.to_string());
            }
        }
    }

    /// Hint tiers the open challenge can still reveal.
    fn challenge_hint_levels(&self) -> usize {
        let (Some(index), Some(graded)) = (self.active_challenge(), &self.challenge.graded) else {
            return 0;
        };
        hint_levels(&entries()[index].spec, &graded.outcome)
    }

    /// Reveal the next hint tier of the failing requirements.
    pub(super) fn request_challenge_hint(&mut self) {
        if self.challenge.hints < self.challenge_hint_levels() {
            self.challenge.hints += 1;
        }
    }

    pub(super) fn challenge_window(&mut self, ctx: &egui::Context) {
        if !self.challenge.open {
            return;
        }
        let mut open = true;
        let mut action = None;
        // Size and position the window inside the visible part of the screen (on the web
        // `content_rect` excludes the browser chrome and page overflow), keeping the historical
        // geometry when there is room; the body scrolls when the screen is shorter.
        let screen = ctx.content_rect();
        let width = (screen.width() - 80.0).clamp(300.0, 580.0);
        let height = (screen.height() - 60.0).clamp(200.0, 560.0);
        let list_height = (screen.height() - 250.0).clamp(96.0, 170.0);
        let pos = egui::pos2(
            40.0_f32
                .min(screen.right() - width - 8.0)
                .max(screen.left() + 8.0),
            96.0_f32
                .min(screen.bottom() - height - 12.0)
                .max(screen.top() + 8.0),
        );
        egui::Window::new("Desafios")
            .open(&mut open)
            .collapsible(false)
            .vscroll(true)
            .default_size(egui::vec2(width, height))
            .default_pos(pos)
            .show(ctx, |ui| {
                action = self.challenge_ui(ui, list_height);
            });
        self.challenge.open = open;
        match action {
            Some(Action::Open(index)) => self.open_challenge(index),
            Some(Action::Grade) => self.grade_challenge(),
            Some(Action::Hint) => self.request_challenge_hint(),
            None => {}
        }
    }

    fn challenge_ui(&mut self, ui: &mut Ui, list_height: f32) -> Option<Action> {
        let p = palette(ui);
        let all = entries();
        self.sync_challenge_selection();
        let active = self.active_challenge();
        let earned = self.progress.challenge_total();
        let solved = self
            .progress
            .challenges
            .values()
            .filter(|&&s| s > 0)
            .count();
        let mut action = None;

        ui.horizontal_wrapped(|ui| {
            ui.label(label(
                format!("★ {earned} / {} estrelas", all.len() * 3),
                15.0,
                p.amber,
            ));
            ui.separator();
            ui.label(label(
                format!("{solved} de {} desafios resolvidos", all.len()),
                13.0,
                p.sub,
            ));
        });
        ui.add_space(4.0);
        ScrollArea::vertical()
            .id_salt("challenge_list")
            .max_height(list_height)
            .show(ui, |ui| {
                for (index, entry) in all.iter().enumerate() {
                    let stars = self
                        .progress
                        .challenges
                        .get(entry.challenge.id)
                        .copied()
                        .unwrap_or(0);
                    let chosen = index == self.challenge.selected.min(all.len().saturating_sub(1));
                    let text = format!(
                        "{:02}  {}    {}",
                        index + 1,
                        entry.spec.title,
                        star_glyphs(stars)
                    );
                    let row = egui::Button::new(label(text, 13.5, p.ink))
                        .fill(if chosen { p.rung_selected } else { p.surface })
                        .stroke(Stroke::new(
                            1.0,
                            if active == Some(index) {
                                p.blue
                            } else {
                                p.line
                            },
                        ))
                        .min_size(vec2(ui.available_width(), 28.0));
                    if ui.add(row).clicked() {
                        self.select_challenge(index);
                    }
                }
            });
        ui.separator();

        let index = self.challenge.selected.min(all.len().checked_sub(1)?);
        let entry = all.get(index)?;
        let loaded = active == Some(index);
        ScrollArea::vertical()
            .id_salt("challenge_detail")
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                ui.label(label(&entry.spec.title, 15.0, p.ink));
                ui.label(RichText::new(&entry.spec.statement).size(13.0).color(p.ink));
                ui.add_space(4.0);
                if let Some(notice) = &self.challenge.notice {
                    ui.colored_label(p.red, notice);
                }
                ui.horizontal_wrapped(|ui| {
                    if loaded {
                        if ui.add(button("Avaliar", LIVE)).clicked() {
                            action = Some(Action::Grade);
                        }
                        let levels = self.challenge_hint_levels();
                        let asked = self.challenge.hints;
                        let solved_stars = self
                            .challenge
                            .graded
                            .as_ref()
                            .filter(|_| loaded)
                            .filter(|graded| graded.outcome.solved())
                            .map(|graded| graded.outcome.stars);
                        if self.challenge.graded.is_none() {
                            ui.label(label("Avalie para ver as dicas", 12.0, p.sub));
                        } else if let Some(stars) = solved_stars {
                            ui.label(label(
                                format!("Desafio concluído · {}", star_glyphs(stars)),
                                12.0,
                                p.live,
                            ));
                        } else if levels == 0 {
                            ui.label(label("Sem dicas para o que falta", 12.0, p.sub));
                        } else if asked < levels {
                            let next = asked + 1;
                            if ui
                                .add(button(&format!("Pedir dica ({next}/{levels})"), p.blue))
                                .clicked()
                            {
                                action = Some(Action::Hint);
                            }
                        } else {
                            ui.label(label("Todas as dicas exibidas", 12.0, p.sub));
                        }
                        if ui.button("Recomeçar").clicked() {
                            action = Some(Action::Open(index));
                        }
                    } else if ui.add(button("Abrir desafio", p.blue)).clicked() {
                        action = Some(Action::Open(index));
                    }
                });
                if !loaded {
                    ui.label(label(
                        "Abre o programa em branco com a planta e a fiação deste desafio.",
                        12.0,
                        p.sub,
                    ));
                }

                let graded = self.challenge.graded.as_ref().filter(|_| loaded);
                ui.add_space(6.0);
                ui.label(label("Requisitos", 13.0, p.sub));
                for (i, requirement) in entry.spec.requirements.iter().enumerate() {
                    let result = graded.and_then(|g| g.outcome.requirements.get(i));
                    let (mark, color) = match result {
                        None => ("•", p.sub),
                        Some(r) if r.passed => ("OK", p.live),
                        Some(_) => ("Falta", p.red),
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(label(format!("{mark:<5}"), 12.5, color));
                        ui.label(RichText::new(&requirement.text).size(13.0).color(p.ink));
                        if let Some(ms) = result.and_then(|r| r.failed_at_ms) {
                            ui.label(label(
                                format!("(falhou em {:.1} s)", ms as f64 / 1000.0),
                                12.0,
                                p.sub,
                            ));
                        }
                    });
                }

                let Some(graded) = graded else {
                    ui.add_space(6.0);
                    Self::challenge_footer(ui, p, entry.spec.par_instructions);
                    return;
                };
                let outcome = &graded.outcome;
                ui.add_space(6.0);
                if graded.revision != self.editor.revision {
                    ui.label(label(
                        "O programa mudou desde a última avaliação. Avalie de novo.",
                        12.0,
                        p.sub,
                    ));
                }
                if let Some(error) = &outcome.error {
                    ui.colored_label(p.red, format!("O programa não pôde rodar: {error}"));
                }
                let hints = visible_hints(&entry.spec, outcome, self.challenge.hints);
                if !hints.is_empty() {
                    Frame::NONE
                        .fill(p.rung_selected)
                        .stroke(Stroke::new(1.0, p.blue.gamma_multiply(0.5)))
                        .corner_radius(5)
                        .inner_margin(Margin::symmetric(10, 5))
                        .show(ui, |ui| {
                            ui.label(label(
                                format!("Dica (nível {}):", self.challenge.hints),
                                12.5,
                                p.blue,
                            ));
                            for (i, text) in hints {
                                ui.label(
                                    RichText::new(format!("{}. {text}", i + 1))
                                        .size(12.5)
                                        .color(p.ink),
                                );
                            }
                        });
                    ui.add_space(4.0);
                }
                let (fill, stroke) = if outcome.solved() {
                    (p.amber.gamma_multiply(0.16), p.amber)
                } else {
                    (p.surface, p.line)
                };
                Frame::NONE
                    .fill(fill)
                    .stroke(Stroke::new(1.2, stroke))
                    .corner_radius(5)
                    .inner_margin(Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(label(star_glyphs(outcome.stars), 15.0, p.amber));
                            ui.label(label(&outcome.feedback, 12.5, p.ink));
                        });
                    });
                ui.add_space(4.0);
                Self::challenge_footer(ui, p, entry.spec.par_instructions);
            });
        action
    }

    fn challenge_footer(ui: &mut Ui, p: Palette, par: usize) {
        ui.label(
            RichText::new(format!(
                "3★ sem dicas, sem bobina repetida e até {par} instruções · 2★ com 1 dica ou acima desse limite · 1★ os demais casos que resolvem"
            ))
            .size(11.5)
            .color(p.sub),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;

    type TestResult = Result<(), Box<dyn Error>>;

    fn iec_app() -> Result<Workbench, Box<dyn Error>> {
        Ok(Workbench::new(LESSONS[0].project()?)?)
    }

    fn index_of(id: &str) -> Result<usize, Box<dyn Error>> {
        entries()
            .iter()
            .position(|e| e.challenge.id == id)
            .ok_or_else(|| format!("desafio {id} ausente").into())
    }

    /// Put the reference solution of `index` in the open project, as if the student wrote it.
    fn solve(app: &mut Workbench, index: usize) -> TestResult {
        let solution = entries()[index].challenge.solution("iec")?;
        app.editor.change(|p, _| p.program = solution.program);
        Ok(())
    }

    #[test]
    fn every_bundled_challenge_is_listed_and_recognised_after_opening() -> TestResult {
        assert_eq!(entries().len(), CHALLENGES.len());
        assert_eq!(entries().len(), 8);
        let mut app = iec_app()?;
        assert_eq!(app.active_challenge(), None);
        for index in 0..entries().len() {
            app.open_challenge(index);
            assert_eq!(
                app.active_challenge(),
                Some(index),
                "{}",
                entries()[index].spec.title
            );
            assert!(app.editor.project.program.to_string().trim().is_empty());
            assert_eq!(app.challenge.selected, index);
        }
        Ok(())
    }

    #[test]
    fn opening_keeps_the_profile_and_reports_a_profile_that_does_not_fit() -> TestResult {
        let mut app = iec_app()?;
        let clic = clp_profiles::Profile::builtin("clic")?;
        app.change_profile(clic);
        app.saved = app.editor.revision;
        app.open_challenge(index_of("partida_direta")?);
        assert_eq!(
            app.editor.project.profile.name,
            clp_profiles::Profile::builtin("clic")?.name
        );
        assert_eq!(app.active_challenge(), Some(index_of("partida_direta")?));

        // The traffic light needs 7 outputs and the CLIC has 4: the project is left alone.
        let before = app.editor.project.clone();
        app.open_challenge(index_of("semaforo")?);
        assert!(app.challenge.notice.is_some());
        assert_eq!(app.editor.project, before);
        assert!(app.logs.iter().any(|entry| entry.warning));
        Ok(())
    }

    #[test]
    fn grading_the_empty_starter_gives_no_stars_and_no_progress() -> TestResult {
        let mut app = iec_app()?;
        let index = index_of("partida_direta")?;
        app.grade_challenge();
        assert!(app.challenge.graded.is_none(), "no challenge open yet");
        app.open_challenge(index);
        app.grade_challenge();
        let graded = app.challenge.graded.as_ref().ok_or("sem resultado")?;
        assert_eq!(graded.outcome.stars, 0);
        assert!(!graded.outcome.solved());
        assert!(app.progress.challenges.is_empty());
        Ok(())
    }

    #[test]
    fn the_reference_solution_earns_three_stars_that_are_kept() -> TestResult {
        let mut app = iec_app()?;
        let index = index_of("reversao")?;
        app.open_challenge(index);
        solve(&mut app, index)?;
        app.grade_challenge();
        let graded = app.challenge.graded.as_ref().ok_or("sem resultado")?;
        assert!(graded.outcome.solved(), "{}", graded.outcome.feedback);
        assert_eq!(graded.outcome.stars, 3);
        assert_eq!(app.progress.challenges.get("reversao"), Some(&3));
        assert_eq!(
            app.progress.total_stars(),
            0,
            "lesson trail total is separate"
        );

        // A worse attempt later does not take stars away.
        app.editor
            .change(|p, _| p.program = clp_ladder::Diagram::default());
        app.grade_challenge();
        assert_eq!(app.progress.challenges.get("reversao"), Some(&3));
        Ok(())
    }

    #[test]
    fn hints_cost_stars_and_stop_at_the_last_tier() -> TestResult {
        let mut app = iec_app()?;
        let index = index_of("partida_direta")?;
        app.open_challenge(index);
        app.request_challenge_hint();
        assert_eq!(app.challenge.hints, 0, "nothing to hint before grading");

        app.grade_challenge();
        let levels = app.challenge_hint_levels();
        assert!(
            levels >= 2,
            "an empty program fails requirements with tiered hints"
        );
        for _ in 0..levels + 3 {
            app.request_challenge_hint();
        }
        assert_eq!(app.challenge.hints, levels);

        let graded = app.challenge.graded.as_ref().ok_or("sem resultado")?;
        let spec = &entries()[index].spec;
        let shown = visible_hints(spec, &graded.outcome, 1);
        assert!(!shown.is_empty());
        let deeper = visible_hints(spec, &graded.outcome, levels);
        assert_ne!(shown, deeper, "later tiers are more specific");
        assert!(visible_hints(spec, &graded.outcome, 0).is_empty());

        solve(&mut app, index)?;
        app.grade_challenge();
        let stars = app.challenge.graded.as_ref().map(|g| g.outcome.stars);
        assert!(
            matches!(stars, Some(1 | 2)),
            "{stars:?} with {levels} hints"
        );
        Ok(())
    }

    #[test]
    fn hints_only_cover_requirements_that_still_fail() -> TestResult {
        let mut app = iec_app()?;
        let index = index_of("partida_direta")?;
        app.open_challenge(index);
        solve(&mut app, index)?;
        app.grade_challenge();
        assert_eq!(app.challenge_hint_levels(), 0, "solved: nothing to hint");
        let graded = app.challenge.graded.as_ref().ok_or("sem resultado")?;
        assert!(visible_hints(&entries()[index].spec, &graded.outcome, 1).is_empty());
        Ok(())
    }

    #[test]
    fn a_changed_program_makes_the_old_result_stale() -> TestResult {
        let mut app = iec_app()?;
        let index = index_of("partida_direta")?;
        app.open_challenge(index);
        app.grade_challenge();
        let revision = app.challenge.graded.as_ref().map(|g| g.revision);
        assert_eq!(revision, Some(app.editor.revision));
        solve(&mut app, index)?;
        assert_ne!(revision, Some(app.editor.revision));
        Ok(())
    }

    #[test]
    fn grading_does_nothing_while_no_challenge_is_open() -> TestResult {
        let mut app = iec_app()?;
        // The project is a lesson, so selecting a challenge in the list does not make it gradable.
        app.challenge.selected = index_of("semaforo")?;
        app.grade_challenge();
        assert!(app.challenge.graded.is_none());
        Ok(())
    }

    #[test]
    fn solved_challenge_shows_completed_line_with_stars() -> TestResult {
        let ctx = egui::Context::default();
        Workbench::configure(&ctx);
        let render_texts = |app: &mut Workbench| -> Vec<String> {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1100.0, 820.0),
                )),
                ..Default::default()
            };
            for _ in 0..2 {
                let mut out = ctx.run_ui(raw.clone(), |ui| app.show(ui));
                out.textures_delta.clear();
            }
            let mut out = ctx.run_ui(raw, |ui| app.show(ui));
            out.textures_delta.clear();
            out.shapes
                .iter()
                .filter_map(|item| match &item.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                    _ => None,
                })
                .collect()
        };
        for (use_hint, expected_stars, glyphs) in [(false, 3, "★★★"), (true, 2, "★★☆")]
        {
            let mut app = iec_app()?;
            let index = index_of("partida_direta")?;
            app.challenge.open = true;
            app.open_challenge(index);
            if use_hint {
                app.grade_challenge();
                assert!(app.challenge_hint_levels() >= 1);
                app.request_challenge_hint();
                assert_eq!(app.challenge.hints, 1);
            }
            solve(&mut app, index)?;
            app.grade_challenge();
            let graded = app.challenge.graded.as_ref().ok_or("sem resultado")?;
            assert!(graded.outcome.solved(), "{}", graded.outcome.feedback);
            assert_eq!(
                graded.outcome.stars, expected_stars,
                "{}",
                graded.outcome.feedback
            );
            let texts = render_texts(&mut app);
            let completed = format!("Desafio concluído · {glyphs}");
            assert!(
                texts.iter().any(|text| text == &completed),
                "missing {completed:?} in {texts:?}"
            );
            assert!(
                !texts
                    .iter()
                    .any(|text| text.contains("Sem dicas para o que falta")),
                "solved challenge still shows missing hints: {texts:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn the_window_renders_with_and_without_a_result() -> TestResult {
        let ctx = egui::Context::default();
        Workbench::configure(&ctx);
        let mut app = iec_app()?;
        app.challenge.open = true;
        let viewport = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                vec2(920.0, 700.0),
            )),
            ..Default::default()
        };
        let shapes = |app: &mut Workbench| {
            let mut frame = ctx.run_ui(viewport(), |ui| app.show(ui));
            frame.textures_delta.clear();
            frame.shapes.len()
        };
        assert!(shapes(&mut app) > 25);
        for id in ["partida_direta", "dosagem_tempo"] {
            let index = index_of(id)?;
            app.open_challenge(index);
            assert!(shapes(&mut app) > 25);
            app.grade_challenge();
            assert!(shapes(&mut app) > 25);
            app.request_challenge_hint();
            assert!(shapes(&mut app) > 25);
            solve(&mut app, index)?;
            app.grade_challenge();
            assert!(shapes(&mut app) > 25);
            app.saved = app.editor.revision;
        }
        Ok(())
    }

    #[test]
    fn opening_another_project_keeps_only_the_window_and_the_selection() -> TestResult {
        let mut app = iec_app()?;
        app.challenge.open = true;
        let index = index_of("alarme_reconhecimento")?;
        app.open_challenge(index);
        app.grade_challenge();
        app.request_challenge_hint();
        assert!(app.challenge.graded.is_some());
        let carried = app.challenge.carried();
        assert!(carried.open);
        assert_eq!(carried.selected, index);
        assert_eq!(carried.hints, 0);
        assert!(carried.graded.is_none());
        Ok(())
    }

    #[test]
    fn selecting_another_row_clears_the_notice_of_the_previous_one() -> TestResult {
        let mut app = iec_app()?;
        app.change_profile(clp_profiles::Profile::builtin("clic")?);
        app.saved = app.editor.revision;
        app.open_challenge(index_of("semaforo")?);
        assert!(app.challenge.notice.is_some());
        app.select_challenge(index_of("semaforo")?);
        assert!(app.challenge.notice.is_some(), "same row keeps its notice");
        app.select_challenge(index_of("reversao")?);
        assert!(app.challenge.notice.is_none());
        Ok(())
    }

    #[test]
    fn the_selection_follows_a_challenge_opened_from_a_saved_file() -> TestResult {
        let mut app = iec_app()?;
        app.challenge.selected = index_of("partida_direta")?;
        app.sync_challenge_selection();
        assert_eq!(
            app.challenge.selected,
            index_of("partida_direta")?,
            "lesson: stays"
        );

        let wanted = index_of("dosagem_tempo")?;
        let starter = entries()[wanted].challenge.starter("iec")?;
        assert!(app.load(starter, None));
        app.sync_challenge_selection();
        assert_eq!(app.challenge.selected, wanted);
        assert_eq!(app.challenge.followed, Some(wanted));

        // Picking another row by hand is not undone on the next frame.
        let other = index_of("reversao")?;
        app.select_challenge(other);
        app.sync_challenge_selection();
        assert_eq!(app.challenge.selected, other);
        Ok(())
    }

    #[test]
    fn editing_scenario_name_and_statement_keeps_the_challenge_linked_and_gradable() -> TestResult {
        let mut app = iec_app()?;
        let index = index_of("reversao")?;
        app.open_challenge(index);
        solve(&mut app, index)?;
        app.editor.change(|project, _| {
            project.scenarios[0].name = "Meu cenário".into();
            project.scenarios[0].description = "Enunciado personalizado".into();
        });
        assert_eq!(app.active_challenge(), Some(index));
        app.grade_challenge();
        let graded = app.challenge.graded.as_ref().ok_or("sem resultado")?;
        assert!(graded.outcome.solved(), "{}", graded.outcome.feedback);

        // The link is saved with the project, even after the scenario text changed.
        let saved = Project::parse_ron(&app.editor.project.to_ron()?)?;
        assert_eq!(saved.scenarios[0].name, "Meu cenário");
        assert_eq!(saved.challenge.as_deref(), Some("reversao"));
        assert_eq!(identify(&saved), Some(index));
        Ok(())
    }

    #[test]
    fn a_legacy_saved_challenge_is_adopted_and_survives_text_edits() -> TestResult {
        let index = index_of("partida_direta")?;
        let mut starter = entries()[index].challenge.starter("iec")?;
        starter.challenge = None;
        let legacy_ron = starter.to_ron()?;
        assert!(!legacy_ron.contains("challenge"), "{legacy_ron}");
        let mut app = Workbench::new(Project::parse_ron(&legacy_ron)?)?;
        assert_eq!(app.active_challenge(), Some(index));
        assert_eq!(
            app.editor.project.challenge.as_deref(),
            Some("partida_direta")
        );
        app.editor.change(|project, _| {
            project.scenarios[0].name = "Outro nome".into();
            project.scenarios[0].description = "Outro enunciado".into();
        });
        assert_eq!(app.active_challenge(), Some(index));
        Ok(())
    }

    #[test]
    fn a_ladder_text_that_does_not_compile_is_reported_in_the_window() -> TestResult {
        let mut app = iec_app()?;
        app.open_challenge(index_of("partida_direta")?);
        app.page = Page::Text;
        app.source = "isto não é ladder".into();
        app.grade_challenge();
        assert!(app.challenge.graded.is_none());
        let notice = app.challenge.notice.as_deref().ok_or("sem aviso")?;
        assert!(notice.contains("Ladder"), "{notice}");

        // Fixing the text clears the notice on the next grade.
        app.source = app.editor.project.program.to_string();
        app.grade_challenge();
        assert!(app.challenge.notice.is_none());
        assert!(app.challenge.graded.is_some());
        Ok(())
    }
}
