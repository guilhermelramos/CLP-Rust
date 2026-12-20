use super::*;
use clp_ladder::{Diagnostic as LadderDiagnostic, Severity, UdtDefs, diagnose_with_udts};
use clp_scenario::PouOrigin;
use std::hash::{Hash, Hasher};

const DEBOUNCE_SECONDS: f64 = 0.18;

/// One diagnostic shown in the panel, mapped to the Ladder rung and the text line.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Issue {
    severity: Severity,
    /// 0-based rung index in the current diagram.
    rung: Option<usize>,
    /// 1-based line in the Ladder/ST text source.
    line: Option<usize>,
    /// 1-based character column in Structured Text.
    column: Option<u32>,
    /// True when the diagnostic comes from the Structured Text compiler.
    st: bool,
    /// Source buffer for POU/ST diagnostics (`Main` or a POU name).
    origin: Option<PouOrigin>,
    message: String,
}

/// Identifies the project inputs that can change diagnostics. Text edits do not
/// bump the editor revision, so the source hash is part of the key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Key {
    revision: u64,
    text_mode: bool,
    source: u64,
}

/// Debounced state of the diagnostics panel and status-bar counters.
#[derive(Default)]
pub(super) struct DiagnosticsState {
    issues: Vec<Issue>,
    errors: usize,
    warnings: usize,
    applied: Option<Key>,
    scheduled: Option<Key>,
    due: Option<f64>,
    selected: Option<usize>,
    /// Pending 1-based text line selected in the editor.
    text_jump: Option<usize>,
}

impl DiagnosticsState {
    fn counts(&self) -> (usize, usize) {
        (self.errors, self.warnings)
    }

    #[cfg(test)]
    pub(super) fn has_st_issue_at(&self, line: usize) -> bool {
        self.issues
            .iter()
            .any(|issue| issue.st && issue.line == Some(line) && issue.column.is_some())
    }

    #[cfg(test)]
    pub(super) fn has_st_issue_from(&self, name: &str, line: usize) -> bool {
        self.issues.iter().any(|issue| {
            issue.st
                && issue.line == Some(line)
                && matches!(&issue.origin, Some(PouOrigin::Pou(pou)) if pou == name)
        })
    }

    fn apply(&mut self, key: Key, issues: Vec<Issue>) {
        self.errors = issues
            .iter()
            .filter(|issue| issue.severity == Severity::Error)
            .count();
        self.warnings = issues.len() - self.errors;
        self.issues = issues;
        self.applied = Some(key);
        self.selected = None;
        self.due = None;
    }
}

impl Workbench {
    fn diagnostics_key(&self) -> Key {
        let text_mode = self.page == Page::Text;
        let source = if text_mode {
            source_hash(&self.source)
        } else {
            0
        };
        Key {
            revision: self.editor.revision,
            text_mode,
            source,
        }
    }

    fn st_issues(&self) -> Vec<Issue> {
        self.editor
            .project
            .diagnose_pous_and_st()
            .into_iter()
            .map(|diagnostic| Issue {
                severity: diagnostic.severity,
                rung: None,
                line: Some(diagnostic.line as usize),
                column: Some(diagnostic.col),
                st: true,
                origin: Some(diagnostic.origin),
                message: diagnostic.msg,
            })
            .collect()
    }

    fn compute_issues(&self) -> Vec<Issue> {
        let profile = &self.editor.project.profile;
        let tags = &self.editor.project.tags;
        let udts = &self.editor.project.udts;
        let mut issues = if self.page == Page::Text {
            match Diagram::parse_for_profile(&self.source, profile) {
                Ok(diagram) => {
                    issues_from_diagram(&diagram, profile, tags, udts, Some(&self.source))
                }
                Err(clp_ladder::Error::Syntax { line, reason }) => vec![Issue {
                    severity: Severity::Error,
                    rung: None,
                    line: Some(line.max(1)),
                    column: None,
                    st: false,
                    origin: None,
                    message: reason,
                }],
                Err(error) => vec![Issue {
                    severity: Severity::Error,
                    rung: None,
                    line: None,
                    column: None,
                    st: false,
                    origin: None,
                    message: error.to_string(),
                }],
            }
        } else {
            issues_from_diagram(&self.editor.project.program, profile, tags, udts, None)
        };
        issues.extend(self.st_issues());
        issues
    }

    /// Recompute diagnostics immediately, bypassing the idle debounce, for
    /// actions like pasting external Ladder text that must report errors at once.
    pub(super) fn refresh_diagnostics_now(&mut self) {
        let key = self.diagnostics_key();
        let issues = self.compute_issues();
        self.diagnostics.scheduled = Some(key);
        self.diagnostics.apply(key, issues);
    }

    /// Recompute diagnostics after a short idle delay, so typing never blocks.
    /// Returns the delay until the next pending recomputation, if any.
    fn diagnostics_advance(&mut self, now: f64) -> Option<f64> {
        let key = self.diagnostics_key();
        if self.diagnostics.scheduled != Some(key) {
            let first = self.diagnostics.applied.is_none();
            self.diagnostics.scheduled = Some(key);
            self.diagnostics.due = Some(if first { now } else { now + DEBOUNCE_SECONDS });
        }
        if self.diagnostics.due.is_some_and(|due| now >= due)
            && self.diagnostics.applied != self.diagnostics.scheduled
        {
            let issues = self.compute_issues();
            self.diagnostics.apply(key, issues);
        }
        if self.diagnostics.applied == self.diagnostics.scheduled {
            self.diagnostics.due = None;
            None
        } else {
            self.diagnostics.due.map(|due| (due - now).max(0.0))
        }
    }

    pub(super) fn diagnostics_tick(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|input| input.time);
        if let Some(delay) = self.diagnostics_advance(now) {
            ctx.request_repaint_after(Duration::from_secs_f64(delay));
        }
    }

    pub(super) fn diagnostics_open(&self) -> bool {
        self.is_pane_active(Pane::Diagnostics)
    }

    pub(super) fn diagnostic_counts(&self) -> (usize, usize) {
        self.diagnostics.counts()
    }

    /// Error diagnostics currently applied to the program, as
    /// `(0-based rung, message)` pairs.
    #[cfg(test)]
    pub(super) fn diagnostic_errors(&self) -> Vec<(Option<usize>, String)> {
        self.diagnostics
            .issues
            .iter()
            .filter(|issue| issue.severity == Severity::Error)
            .map(|issue| (issue.rung, issue.message.clone()))
            .collect()
    }

    pub(super) fn toggle_diagnostics(&mut self) {
        self.toggle_panel(Pane::Diagnostics);
    }

    fn jump_to_issue(&mut self, index: usize) {
        let Some(issue) = self.diagnostics.issues.get(index).cloned() else {
            return;
        };
        self.diagnostics.selected = Some(index);
        if issue.st {
            self.reveal(Pane::Editor);
            let opened = match issue.origin {
                Some(PouOrigin::Pou(name)) => self.open_st_pou(&name),
                _ => {
                    self.open_st_main();
                    true
                }
            };
            if opened {
                self.diagnostics.selected = Some(index);
            }
            return;
        }
        if self.page == Page::Text {
            let Some(line) = issue.line.or_else(|| {
                issue
                    .rung
                    .and_then(|rung| nth_nonempty_line(&self.source, rung))
            }) else {
                return;
            };
            self.jump_to_text_line(line);
            return;
        }
        let Some(rung) = issue.rung else {
            return;
        };
        self.jump_to_ladder_rung(rung);
    }

    /// Reveals the editor at a 0-based Ladder rung and scrolls the grid to it.
    pub(super) fn jump_to_ladder_rung(&mut self, rung: usize) -> bool {
        if rung >= self.editor.project.program.rungs.len() {
            return false;
        }
        if self.page != Page::Ladder && !self.switch_page(Page::Ladder) {
            return false;
        }
        self.reveal(Pane::Editor);
        self.editor.selected = Cursor::root(rung, 0);
        self.scroll_to_rung = Some(rung);
        true
    }

    /// Opens the Ladder text tab and asks its editor to reveal a 1-based line.
    pub(super) fn jump_to_text_line(&mut self, line: usize) -> bool {
        if self.page != Page::Text && !self.switch_page(Page::Text) {
            return false;
        }
        self.reveal(Pane::Editor);
        self.diagnostics.text_jump = Some(line.max(1));
        true
    }

    /// Opens the Structured Text tab on the Main ST source and asks its editor
    /// to reveal a 1-based line. If a user POU body is open in the ST tab, the
    /// tab returns to Main first so main-origin diagnostics never land in the
    /// POU buffer.
    pub(super) fn jump_to_st_line(&mut self, line: usize) -> bool {
        if self.page != Page::St {
            if !self.switch_page(Page::St) {
                return false;
            }
        } else if self.st_target != super::st::StTarget::Main {
            self.open_st_main();
        }
        if self.page != Page::St || self.st_target != super::st::StTarget::Main {
            return false;
        }
        self.reveal(Pane::Editor);
        self.st_jump_line = Some(line.max(1));
        true
    }

    /// Consume a diagnostic click that targets a line in the text editor and
    /// return the character offset where that line starts.
    pub(super) fn take_diagnostic_line_jump(&mut self) -> Option<usize> {
        let line = self.diagnostics.text_jump.take()?;
        Some(line_start_char(&self.source, line))
    }

    pub(super) fn diagnostics_panel(&mut self, ui: &mut Ui) {
        let mut clicked = None;
        let issues = self.diagnostics.issues.clone();
        let errors = self.diagnostics.errors;
        let warnings = self.diagnostics.warnings;
        let selected = self.diagnostics.selected;
        let pending = self.diagnostics.applied != self.diagnostics.scheduled;
        let text_mode = self.page == Page::Text;
        let look = self.look;
        let errors_text = count_label(errors, look.term("erro"), look.term("erros"));
        let warnings_text = count_label(warnings, look.term("aviso"), look.term("avisos"));

        let p = palette(ui);
        ui.horizontal_wrapped(|ui| {
            let items = if issues.is_empty() {
                format!("{errors_text} · {warnings_text}")
            } else {
                format!("✖ {errors_text} · ⚠ {warnings_text}")
            };
            let color = if errors > 0 {
                p.red
            } else if warnings > 0 {
                p.amber
            } else {
                p.live
            };
            ui.label(label(items, 13.0, color));
            if pending {
                ui.label(
                    RichText::new(look.term("Atualizando…"))
                        .size(12.0)
                        .color(p.sub),
                );
            }
        });
        ui.separator();
        if issues.is_empty() {
            let message = if pending {
                look.term("Analisando o programa…")
            } else {
                look.term("Nenhum erro ou aviso encontrado.")
            };
            ui.label(RichText::new(message).size(13.5).color(p.live));
            if !pending {
                ui.label(
                    RichText::new("O programa está consistente com o perfil e as tags.")
                        .size(12.0)
                        .color(p.sub),
                );
            }
            return;
        }
        let footer = if self.look.explanations() { 30.0 } else { 0.0 };
        ScrollArea::vertical()
            .id_salt("diagnostics_list")
            .max_height((ui.available_height() - footer).max(45.0))
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                for (index, issue) in issues.iter().enumerate() {
                    let (icon, severity, color) = match issue.severity {
                        Severity::Error => ("✖", look.term("Erro"), p.red),
                        Severity::Warning => ("⚠", look.term("Aviso"), p.amber),
                    };
                    let location = location_label(issue, text_mode, look);
                    let background = if selected == Some(index) {
                        p.rung_selected
                    } else {
                        Color32::TRANSPARENT
                    };
                    let row = Frame::NONE
                        .fill(background)
                        .corner_radius(4)
                        .inner_margin(Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.label(label(icon, 14.0, color));
                                ui.label(label(severity, 12.0, color));
                                if let Some(location) = &location {
                                    ui.label(
                                        RichText::new(location).monospace().size(11.5).color(p.sub),
                                    );
                                }
                                ui.label(RichText::new(&issue.message).size(13.0).color(p.ink));
                            });
                        });
                    let response = row
                        .response
                        .interact(egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if response.clicked() {
                        clicked = Some(index);
                    }
                }
            });
        if self.look.explanations() {
            ui.separator();
            ui.label(
                RichText::new("Clique em um item para ir à rede ou linha correspondente.")
                    .size(11.5)
                    .color(p.sub),
            );
        }
        if let Some(index) = clicked {
            self.jump_to_issue(index);
        }
    }
}

pub(super) fn source_hash(source: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    source.hash(&mut hasher);
    hasher.finish()
}

fn count_label(count: usize, singular: &str, plural: &str) -> String {
    format!("{count} {}", if count == 1 { singular } else { plural })
}

fn issues_from_diagram(
    diagram: &Diagram,
    profile: &Profile,
    tags: &clp_ladder::Tags,
    udts: &UdtDefs,
    source: Option<&str>,
) -> Vec<Issue> {
    diagnose_with_udts(diagram, profile, tags, udts)
        .into_iter()
        .map(|diagnostic| issue_from_diagnostic(diagnostic, source))
        .collect()
}

fn issue_from_diagnostic(diagnostic: LadderDiagnostic, source: Option<&str>) -> Issue {
    let line = match (diagnostic.rung, source) {
        (Some(rung), Some(text)) => nth_nonempty_line(text, rung),
        _ => None,
    };
    Issue {
        severity: diagnostic.severity,
        rung: diagnostic.rung,
        line,
        column: None,
        st: false,
        origin: None,
        message: diagnostic.message,
    }
}

/// 1-based line number of the `rung`-th non-empty source line.
fn nth_nonempty_line(source: &str, rung: usize) -> Option<usize> {
    source
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .nth(rung)
        .map(|(index, _)| index + 1)
}

/// Character offset at the start of a 1-based line, clamped to the source end.
fn line_start_char(source: &str, line: usize) -> usize {
    let target = line.max(1) - 1;
    let mut offset = 0usize;
    for (index, text) in source.split_inclusive('\n').enumerate() {
        if index == target {
            return offset;
        }
        offset += text.chars().count();
    }
    offset
}

fn location_label(issue: &Issue, text_mode: bool, look: Look) -> Option<String> {
    let line = look.term("Linha");
    if issue.st {
        let location = issue.line.map(|source_line| {
            let column = issue.column.unwrap_or(1);
            format!("{line} {source_line}, coluna {column}")
        })?;
        return Some(match &issue.origin {
            Some(PouOrigin::Pou(name)) => format!("POU {name} · {location}"),
            _ => location,
        });
    }
    let rung = |index: usize| {
        if look.industrial() {
            look.network_label(index)
        } else {
            format!("Rede {}", index + 1)
        }
    };
    match (issue.rung, issue.line) {
        (Some(index), Some(source_line)) if text_mode => {
            Some(format!("{line} {source_line} · {}", rung(index)))
        }
        (Some(index), _) => Some(rung(index)),
        (None, Some(source_line)) => Some(format!("{line} {source_line}")),
        (None, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clp_scenario::Project;
    use std::error::Error;

    type TestResult<T = ()> = std::result::Result<T, Box<dyn Error>>;

    fn sample_project() -> TestResult<Project> {
        let mut project = Project::free("Diagnósticos", "siemens")?;
        project.tags.insert("Start".into(), "I0.0".into());
        project.tags.insert("Spare".into(), "M0.0".into());
        project.program = "NO(Q0.9) COIL(Q0.0)\nNO(Start) COIL(Q0.0)".parse()?;
        Ok(project)
    }

    fn sample_app() -> TestResult<Workbench> {
        Ok(Workbench::new(sample_project()?)?)
    }

    #[test]
    fn counts_errors_and_warnings_and_maps_rungs() -> TestResult {
        let mut app = sample_app()?;
        assert_eq!(app.diagnostics_advance(0.0), None);
        assert_eq!(app.diagnostic_counts(), (1, 2));
        assert_eq!(app.diagnostics.issues.len(), 3);
        let error = &app.diagnostics.issues[0];
        assert_eq!(error.severity, Severity::Error);
        assert_eq!(error.rung, Some(0));
        assert_eq!(error.line, None);
        assert!(error.message.contains("Q0.9"), "{}", error.message);
        let duplicate = app
            .diagnostics
            .issues
            .iter()
            .find(|issue| issue.message.contains("Bobina dupla"))
            .ok_or("missing duplicate coil warning")?;
        assert_eq!(duplicate.rung, Some(1));
        let unused = app
            .diagnostics
            .issues
            .iter()
            .find(|issue| issue.message.contains("sem uso"))
            .ok_or("missing unused tag warning")?;
        assert_eq!(unused.rung, None);
        assert!(unused.message.contains("Spare"), "{}", unused.message);
        // Same inputs do not schedule another computation.
        assert_eq!(app.diagnostics_advance(0.1), None);
        assert_eq!(app.diagnostic_counts(), (1, 2));
        Ok(())
    }

    #[test]
    fn debounce_waits_after_program_changes() -> TestResult {
        let mut app = sample_app()?;
        assert_eq!(app.diagnostics_advance(0.0), None);
        let before = app.diagnostic_counts();
        let program: Diagram = "NO(Start) COIL(Q0.0)".parse()?;
        app.editor.change(|project, _| {
            project.program = program;
            project.tags.remove("Spare");
        });
        let delay = app
            .diagnostics_advance(1.0)
            .ok_or("expected pending recomputation")?;
        assert!((delay - DEBOUNCE_SECONDS).abs() < 1e-9, "{delay}");
        assert_eq!(app.diagnostic_counts(), before);
        assert!(app.diagnostics_advance(1.1).is_some());
        assert_eq!(app.diagnostic_counts(), before);
        assert_eq!(app.diagnostics_advance(1.2), None);
        assert_eq!(app.diagnostic_counts(), (0, 0));
        Ok(())
    }

    #[test]
    fn text_mode_maps_nonempty_lines_and_syntax_errors() -> TestResult {
        let mut app = sample_app()?;
        assert_eq!(app.diagnostics_advance(0.0), None);
        app.page = Page::Text;
        app.source = "\n// rede de teste\nNO(Q0.9) COIL(Q0.0)\nNO(Start) COIL(Q0.0)\n".into();
        assert_eq!(app.diagnostics_advance(1.0).map(|d| d > 0.0), Some(true));
        assert_eq!(app.diagnostics_advance(1.18 + 1e-6), None);
        let error = app
            .diagnostics
            .issues
            .iter()
            .find(|issue| issue.severity == Severity::Error)
            .ok_or("missing address error")?;
        assert_eq!(error.rung, Some(1));
        assert_eq!(error.line, Some(3));
        assert_eq!(
            location_label(error, true, Look::default()).as_deref(),
            Some("Linha 3 · Rede 2")
        );
        let duplicate = app
            .diagnostics
            .issues
            .iter()
            .find(|issue| issue.message.contains("Bobina dupla"))
            .ok_or("missing duplicate coil warning")?;
        assert_eq!(duplicate.rung, Some(2));
        assert_eq!(duplicate.line, Some(4));

        app.source = "\n\nNO(BROKEN".into();
        let _ = app.diagnostics_advance(2.0);
        assert_eq!(app.diagnostics_advance(2.2), None);
        let issue = app
            .diagnostics
            .issues
            .first()
            .ok_or("missing syntax error")?;
        assert_eq!(issue.severity, Severity::Error);
        assert_eq!(issue.rung, None);
        assert_eq!(issue.line, Some(3));
        assert!(issue.message.contains("Esperado"), "{}", issue.message);
        assert_eq!(
            location_label(issue, true, Look::default()).as_deref(),
            Some("Linha 3")
        );
        Ok(())
    }

    #[test]
    fn clicking_issues_jumps_to_rung_or_text_line() -> TestResult {
        let mut app = sample_app()?;
        let _ = app.diagnostics_advance(0.0);
        app.jump_to_issue(0);
        assert_eq!(app.editor.selected.rung, 0);
        assert_eq!(app.editor.selected.path, Vec::new());
        assert_eq!(app.scroll_to_rung, Some(0));
        let duplicate_index = app
            .diagnostics
            .issues
            .iter()
            .position(|issue| issue.message.contains("Bobina dupla"))
            .ok_or("missing duplicate coil warning")?;
        app.jump_to_issue(duplicate_index);
        assert_eq!(app.editor.selected.rung, 1);
        assert_eq!(app.scroll_to_rung, Some(1));

        app.page = Page::Text;
        app.source = "\n// rede de teste\nNO(Q0.9) COIL(Q0.0)\nNO(Start) COIL(Q0.0)\n".into();
        let _ = app.diagnostics_advance(3.0);
        let _ = app.diagnostics_advance(3.2);
        let error_index = app
            .diagnostics
            .issues
            .iter()
            .position(|issue| issue.severity == Severity::Error)
            .ok_or("missing address error in text")?;
        app.jump_to_issue(error_index);
        assert!(matches!(app.page, Page::Text));
        let offset = app
            .take_diagnostic_line_jump()
            .ok_or("missing text line jump")?;
        let tail: String = app.source.chars().skip(offset).take(8).collect();
        assert_eq!(tail, "NO(Q0.9)");
        assert_eq!(app.take_diagnostic_line_jump(), None);
        Ok(())
    }

    #[test]
    fn line_helpers_clamp_and_skip_blank_lines() -> TestResult {
        let source = "\n// c\nNO(A)\n\nNO(B)\n";
        assert_eq!(nth_nonempty_line(source, 0), Some(2));
        assert_eq!(nth_nonempty_line(source, 1), Some(3));
        assert_eq!(nth_nonempty_line(source, 2), Some(5));
        assert_eq!(nth_nonempty_line(source, 3), None);
        assert_eq!(line_start_char(source, 1), 0);
        assert_eq!(line_start_char("abc\ndef", 2), 4);
        assert_eq!(line_start_char("abc", 99), 3);
        assert_eq!(line_start_char("", 1), 0);
        Ok(())
    }
    #[test]
    fn udt_projects_use_udt_definitions_and_keep_label_and_coil_diagnostics() -> TestResult {
        use clp_core::DataType;
        use clp_ladder::UdtDef;

        let mut project = Project::free("UDT", "siemens")?;
        project.udts.insert(
            "Motor".into(),
            UdtDef {
                fields: [("Run".into(), DataType::Bool)].into(),
            },
        );
        project.tags.insert("Motor1".into(), "Motor".into());
        project.tags.insert("Start".into(), "I0.0".into());
        project.tags.insert("Out".into(), "Q0.0".into());
        project.program = "\
NO(Start) COIL(Motor1.Run)
JMP(Alvo)
LABEL(Alvo)
LABEL(Alvo)
NO(Start) COIL(Out)
NO(Start) COIL(Out)"
            .parse()?;
        let mut app = Workbench::new(project)?;
        assert_eq!(app.diagnostics_advance(0.0), None);
        assert!(
            !app.diagnostics.issues.iter().any(|issue| {
                issue.message.contains("UDT")
                    || issue.message.contains("Campo")
                    || issue.message.contains("Motor")
            }),
            "{:#?}",
            app.diagnostics.issues
        );
        assert_eq!(app.diagnostic_counts(), (1, 1));
        let duplicate_label = app
            .diagnostics
            .issues
            .iter()
            .find(|issue| issue.message.contains("Rótulo duplicado"))
            .ok_or("missing duplicate label error")?;
        assert_eq!(duplicate_label.severity, Severity::Error);
        assert_eq!(duplicate_label.rung, Some(3));
        let duplicate_coil = app
            .diagnostics
            .issues
            .iter()
            .find(|issue| issue.message.contains("Bobina dupla"))
            .ok_or("missing duplicate coil warning")?;
        assert_eq!(duplicate_coil.rung, Some(5));
        Ok(())
    }

    #[test]
    fn udt_projects_keep_duplicate_definition_error() -> TestResult {
        use clp_core::DataType;
        use clp_ladder::UdtDef;

        let mut project = Project::free("UDT", "siemens")?;
        project.udts.insert(
            "Motor".into(),
            UdtDef {
                fields: [("Run".into(), DataType::Bool)].into(),
            },
        );
        project.tags.insert("Motor1".into(), "Motor".into());
        project.tags.insert("Start".into(), "I0.0".into());
        project.tags.insert("Out".into(), "Q0.0".into());
        project.program = "\
NO(Start) COIL(Motor1.Run)
SUBROUTINE(Work)
NO(Start) COIL(Out)
END()
SUBROUTINE(Work)
NO(Start) COIL(Out)
END()"
            .parse()?;
        let mut app = Workbench::new(project)?;
        assert_eq!(app.diagnostics_advance(0.0), None);
        let errors: Vec<_> = app
            .diagnostics
            .issues
            .iter()
            .filter(|issue| issue.severity == Severity::Error)
            .collect();
        assert_eq!(errors.len(), 1, "{errors:#?}");
        assert!(
            errors[0].message.contains("Definição duplicada"),
            "{}",
            errors[0].message
        );
        assert_eq!(errors[0].rung, Some(6));
        Ok(())
    }

    fn frame_texts(app: &mut Workbench, ctx: &egui::Context) -> Vec<String> {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                vec2(1200.0, 800.0),
            )),
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| app.show(ui));
        output.textures_delta.clear();
        output
            .shapes
            .iter()
            .filter_map(|item| match &item.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn panel_and_status_bar_render_counts_and_severities() -> TestResult {
        let mut app = sample_app()?;
        app.reveal(Pane::Diagnostics);
        let ctx = egui::Context::default();
        Workbench::configure(&ctx);
        let _ = frame_texts(&mut app, &ctx);
        let texts = frame_texts(&mut app, &ctx);
        assert!(
            texts.iter().any(|text| text.contains("Erros 1 · Avisos 2")),
            "{texts:?}"
        );
        assert!(
            texts.iter().any(|text| text.contains("Diagnósticos")),
            "{texts:?}"
        );
        assert!(texts.iter().any(|text| text == "Erro"), "{texts:?}");
        assert!(texts.iter().any(|text| text == "Aviso"), "{texts:?}");
        assert!(texts.iter().any(|text| text.contains("Q0.9")), "{texts:?}");
        assert!(
            texts.iter().any(|text| text.contains("Rede 1")),
            "{texts:?}"
        );
        Ok(())
    }

    #[test]
    fn clicking_pou_diagnostic_opens_pou_st_buffer_with_origin_label() -> TestResult {
        let mut project = Project::free("Diagnóstico POU", "siemens")?;
        project.program = Diagram::default();
        project.st = Some("VAR Inst : Latch; END_VAR\nInst(In := I0.0, Out => Q0.0);".into());
        let interface = clp_scenario::PouInterface {
            inputs: vec![clp_scenario::PouVar::new("In", clp_scenario::PouType::Bool)],
            outputs: vec![clp_scenario::PouVar::new(
                "Out",
                clp_scenario::PouType::Bool,
            )],
            ..clp_scenario::PouInterface::default()
        };
        project.pous = vec![clp_scenario::Pou::function_block(
            "Latch",
            interface,
            clp_scenario::PouBody::St("Out := ;".into()),
        )];
        let mut app = Workbench::new(project)?;
        app.refresh_diagnostics_now();
        let index = app
            .diagnostics
            .issues
            .iter()
            .position(|issue| issue.st && issue.origin == Some(PouOrigin::Pou("Latch".into())))
            .ok_or("missing POU diagnostic")?;
        assert_eq!(
            location_label(&app.diagnostics.issues[index], false, Look::default()).as_deref(),
            Some("POU Latch · Linha 1, coluna 8")
        );
        app.reveal(Pane::Diagnostics);
        let ctx = egui::Context::default();
        Workbench::configure(&ctx);
        let texts = frame_texts(&mut app, &ctx);
        assert!(
            texts
                .iter()
                .any(|text| text.contains("POU Latch · Linha 1, coluna 8")),
            "{texts:?}"
        );
        app.jump_to_issue(index);
        assert!(matches!(app.page, Page::St));
        assert_eq!(app.st_source, "Out := ;");
        assert_eq!(app.st_diagnostics.len(), 1);
        assert_eq!(app.diagnostics.selected, Some(index));
        Ok(())
    }
}
