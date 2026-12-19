//! Structured Text tab: live compilation, diagnostics and the shared project source.
use super::*;
use crate::st_editor::{StDiagnostic, StEditor, StSeverity};

impl Workbench {
    /// Compiles the current ST source with the same reservations the simulation
    /// will use, so preview diagnostics match what RUN accepts.
    pub(super) fn st_compile(&self) -> Result<clp_st::Compiled, Vec<clp_st::Diagnostic>> {
        let project = &self.editor.project;
        let mut reserved = BTreeSet::new();
        if let Ok(ladder) = clp_ladder::compile_with_udts(
            &project.program,
            &project.profile,
            &project.tags,
            &project.udts,
        ) {
            reserved.clone_from(&ladder.addresses);
            for (address, _) in ladder.internal_instances.iter() {
                reserved.insert(address);
            }
        }
        clp_st::compile_with_reservations(
            project.st.as_deref().unwrap_or(""),
            &project.profile,
            &project.tags,
            &project.udts,
            &reserved,
        )
    }

    fn st_source_key(&self) -> (u64, u64) {
        (
            self.editor.revision,
            super::diagnostics::source_hash(&self.st_source),
        )
    }

    /// Reloads the ST editor buffer from `project.st` after undo/redo restored a
    /// different project, so diagnostics and the tab never show a stale draft.
    pub(super) fn sync_st_from_project(&mut self) {
        self.st_source = self.editor.project.st.clone().unwrap_or_default();
        self.refresh_st_diagnostics();
    }

    pub(super) fn refresh_st_diagnostics(&mut self) {
        self.st_diagnostics = match self.st_compile() {
            Ok(compiled) => compiled
                .warnings
                .iter()
                .map(|diagnostic| {
                    StDiagnostic::warning(diagnostic.line, diagnostic.col, diagnostic.msg.clone())
                })
                .collect(),
            Err(errors) => errors
                .iter()
                .map(|error| StDiagnostic::error(error.line, error.col, error.msg.clone()))
                .collect(),
        };
        self.st_diag_key = Some(self.st_source_key());
    }

    /// Applies an edited ST source to the project (one undo step) and refreshes
    /// compiler diagnostics and simulation staleness.
    pub(super) fn apply_st_edit(&mut self) {
        let source = self.st_source.clone();
        self.editor.change(|project, _| {
            project.st = if source.trim().is_empty() {
                None
            } else {
                Some(source)
            };
        });
        self.refresh_st_diagnostics();
        self.refresh_diagnostics_now();
        self.edited();
    }

    /// Switches the central editor tab, committing a pending Ladder text draft.
    pub(super) fn switch_page(&mut self, page: Page) -> bool {
        if self.page == page || !self.commit_text() {
            return false;
        }
        self.page = page;
        if page == Page::St {
            self.sync_st_from_project();
            self.refresh_diagnostics_now();
        } else {
            self.source = formatted_program(&self.editor.project);
        }
        true
    }

    pub(super) fn st_page(&mut self, ui: &mut Ui) {
        let key = self.st_source_key();
        if self.st_diag_key != Some(key) {
            self.refresh_st_diagnostics();
        }
        let p = palette(ui);
        let errors = self
            .st_diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.severity == StSeverity::Error)
            .count();
        let warnings = self.st_diagnostics.len().saturating_sub(errors);
        Frame::NONE
            .fill(p.surface)
            .inner_margin(Margin::symmetric(14, 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (text, color) = if errors > 0 {
                        (format!("{errors} erro(s) de compilação"), p.red)
                    } else if warnings > 0 {
                        (format!("Compila com {warnings} aviso(s)"), p.amber)
                    } else {
                        ("Compila ao editar · sem erros".to_owned(), p.live)
                    };
                    ui.label(label(text, 13.0, color));
                    ui.label(
                        RichText::new(
                            "O programa roda no mesmo scan do Ladder (Ladder e depois ST).",
                        )
                        .size(12.0)
                        .color(p.sub),
                    );
                });
            });
        if !self.st_diagnostics.is_empty() {
            Frame::NONE
                .fill(p.pale)
                .inner_margin(Margin::symmetric(10, 4))
                .show(ui, |ui| {
                    ScrollArea::vertical()
                        .id_salt("st_diagnostics")
                        .max_height(104.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for diagnostic in &self.st_diagnostics {
                                let (tag, color) = match diagnostic.severity {
                                    StSeverity::Error => ("Erro", p.red),
                                    StSeverity::Warning => ("Aviso", p.amber),
                                };
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    ui.label(label(tag, 12.0, color));
                                    ui.label(
                                        RichText::new(format!(
                                            "Linha {}, coluna {}",
                                            diagnostic.line, diagnostic.column
                                        ))
                                        .monospace()
                                        .size(11.5)
                                        .color(p.sub),
                                    );
                                    ui.label(
                                        RichText::new(&diagnostic.message).size(12.5).color(p.ink),
                                    );
                                });
                            }
                        });
                });
        }
        let diagnostics = self.st_diagnostics.clone();
        let mut source = std::mem::take(&mut self.st_source);
        let output = StEditor::new(&mut source)
            .id_salt("project_st")
            .desired_rows(24)
            .diagnostics(&diagnostics)
            .show(ui);
        self.st_source = source;
        if output.changed {
            self.apply_st_edit();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clp_core::{Address, Area, Value};
    use clp_scenario::Project;
    use eframe::egui::{Context, RawInput, Rect, pos2, vec2};
    use std::error::Error;

    type TestResult = Result<(), Box<dyn Error>>;

    fn render(app: &mut Workbench, ctx: &Context) -> Vec<eframe::egui::epaint::ClippedShape> {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 880.0))),
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| app.show(ui));
        output.textures_delta.clear();
        output.shapes
    }

    fn has_text(shapes: &[eframe::egui::epaint::ClippedShape], needle: &str) -> bool {
        shapes
            .iter()
            .any(|item| matches!(&item.shape, eframe::egui::Shape::Text(t) if t.galley.text().contains(needle)))
    }

    fn project_with_st(st: Option<&str>) -> Result<Project, Box<dyn Error>> {
        let mut project = Project::free("ST na GUI", "siemens")?;
        project.program = "NO(I0.0) COIL(Q0.0)".parse()?;
        project.st = st.map(str::to_owned);
        Ok(project)
    }

    #[test]
    fn st_tab_compiles_on_edit_shows_line_column_and_runs_like_ladder() -> TestResult {
        let project = project_with_st(None)?;
        let mut app = Workbench::new(project)?;
        let ctx = Context::default();
        Workbench::configure(&ctx);
        for _ in 0..2 {
            render(&mut app, &ctx);
        }
        assert!(app.switch_page(Page::St));
        let shapes = render(&mut app, &ctx);
        assert!(has_text(&shapes, "Texto Estruturado"));
        assert!(has_text(&shapes, "sem erros"));

        // Editing compiles immediately and reports line/column both in the tab
        // and in the global diagnostics panel.
        app.st_source = "VAR X : INT; END_VAR\nX := ;".into();
        app.apply_st_edit();
        assert_eq!(
            app.editor.project.st.as_deref(),
            Some(app.st_source.as_str())
        );
        assert_eq!(app.st_diagnostics.len(), 1);
        assert_eq!(app.st_diagnostics[0].line, 2);
        assert!(app.st_diagnostics[0].column > 1);
        let shapes = render(&mut app, &ctx);
        assert!(has_text(&shapes, "Linha 2, coluna"));
        assert!(has_text(&shapes, "erro(s) de compilação"));
        let (errors, _) = app.diagnostic_counts();
        assert!(errors >= 1, "diagnostics panel must count the ST error");
        assert!(app.diagnostics.has_st_issue_at(2));
        // Online edit: an invalid ST draft never stops a running PLC; it stays on
        // the last valid program and logs the rejection once.
        let running_revision = app.editor.revision;
        assert_eq!(app.sim.plc.mode(), Mode::Run);
        assert!(app.playing);
        assert_ne!(app.compiled, Some(running_revision));
        assert_eq!(app.edit_rejected, Some(running_revision));
        assert!(
            app.logs.iter().any(|entry| entry
                .text
                .contains("o CLP continua com o último programa válido")),
            "expected invalid draft log"
        );
        app.sim
            .input(Address::new(Area::Input, 0), Value::Bool(true))?;
        app.sim
            .input(Address::new(Area::Input, 1), Value::Bool(false))?;
        app.scan(false);
        assert_eq!(
            app.sim.plc.memory.read(Address::new(Area::Output, 0))?,
            Value::Bool(true)
        );
        assert_eq!(
            app.sim.plc.memory.read(Address::new(Area::Output, 1))?,
            Value::Bool(false),
            "the old valid program keeps running"
        );
        let scans = app.sim.plc.clock.scans;

        // Fixing the text clears diagnostics and swaps Ladder + ST online,
        // between two scans, without resetting the clock or stopping the run.
        app.st_source = "VAR X : BOOL; END_VAR\nX := I0.1;\nQ0.1 := Q0.0;".into();
        app.apply_st_edit();
        assert!(app.st_diagnostics.is_empty());
        assert_eq!(app.compiled, Some(app.editor.revision));
        assert_eq!(app.sim.plc.mode(), Mode::Run);
        assert!(app.playing, "valid ST edit stays in RUN via online edit");
        assert_eq!(app.sim.plc.clock.scans, scans, "hot-swap keeps the clock");
        assert!(
            app.logs
                .iter()
                .any(|entry| entry.text.contains("Programa atualizado em RUN"))
        );
        let shapes = render(&mut app, &ctx);
        assert!(has_text(&shapes, "sem erros"));
        app.scan(false);
        assert_eq!(app.sim.plc.clock.scans, scans + 1);
        assert_eq!(
            app.sim.plc.memory.read(Address::new(Area::Output, 0))?,
            Value::Bool(true)
        );
        assert_eq!(
            app.sim.plc.memory.read(Address::new(Area::Output, 1))?,
            Value::Bool(true),
            "the swapped ST program runs in the same scan as Ladder"
        );

        // STOP and RUN behave like Ladder.
        app.mode(Mode::Stop);
        assert_eq!(app.sim.plc.mode(), Mode::Stop);
        app.mode(Mode::Run);
        assert_eq!(app.sim.plc.mode(), Mode::Run);
        Ok(())
    }

    #[test]
    fn undo_redo_outside_st_tab_resyncs_source_diagnostics_and_run() -> TestResult {
        let project = project_with_st(Some("Q0.1 := Q0.0;"))?;
        let mut app = Workbench::new(project)?;
        let ctx = Context::default();
        Workbench::configure(&ctx);
        for _ in 0..2 {
            render(&mut app, &ctx);
        }
        let initial = app.editor.revision;
        assert_eq!(app.sim.plc.mode(), Mode::Run);
        app.sim
            .input(Address::new(Area::Input, 0), Value::Bool(true))?;
        app.sim
            .input(Address::new(Area::Input, 1), Value::Bool(false))?;
        assert!(app.switch_page(Page::St));
        render(&mut app, &ctx);

        // History: A (valid, initial) -> B (invalid draft, rejected) -> C (valid, online swap).
        app.st_source = "Q0.2 := ;".into();
        app.apply_st_edit();
        let broken = app.editor.revision;
        assert_eq!(app.st_diagnostics.len(), 1);
        assert_eq!(app.sim.plc.mode(), Mode::Run);
        app.st_source = "Q0.1 := Q0.0;\nQ0.2 := Q0.1;".into();
        app.apply_st_edit();
        let good = app.editor.revision;
        assert!(app.st_diagnostics.is_empty());
        assert_eq!(app.compiled, Some(good));
        assert_eq!(app.sim.plc.mode(), Mode::Run);
        app.scan(false);
        assert_eq!(
            app.sim.plc.memory.read(Address::new(Area::Output, 1))?,
            Value::Bool(true)
        );

        // Undo from the Ladder tab restores the invalid draft in project.st:
        // the ST buffer, diagnostics and compiler verdict must follow it, and
        // the running PLC must keep the last valid program instead of dropping.
        assert!(app.switch_page(Page::Ladder));
        app.execute_command(&ctx, palette::CommandAction::Undo);
        assert!(app.page == Page::Ladder);
        assert_eq!(app.editor.revision, broken);
        assert_eq!(app.editor.project.st.as_deref(), Some("Q0.2 := ;"));
        assert_eq!(app.st_source, "Q0.2 := ;");
        assert_eq!(app.st_diagnostics.len(), 1);
        assert_eq!(app.st_diagnostics[0].line, 1);
        assert!(!app.program_compiles());
        assert!(app.diagnostics.has_st_issue_at(1));
        render(&mut app, &ctx);
        assert_eq!(app.sim.plc.mode(), Mode::Run);
        assert_eq!(app.compiled, Some(good));
        app.scan(false);
        assert_eq!(
            app.sim.plc.memory.read(Address::new(Area::Output, 1))?,
            Value::Bool(true),
            "the last valid ST program keeps running after undo to an invalid draft"
        );

        // Redo restores C and clears the ST diagnostics everywhere.
        app.execute_command(&ctx, palette::CommandAction::Redo);
        assert_eq!(app.editor.revision, good);
        assert_eq!(
            app.editor.project.st.as_deref(),
            Some("Q0.1 := Q0.0;\nQ0.2 := Q0.1;")
        );
        assert_eq!(app.st_source, "Q0.1 := Q0.0;\nQ0.2 := Q0.1;");
        assert!(app.st_diagnostics.is_empty());
        assert!(app.program_compiles());
        assert!(!app.diagnostics.has_st_issue_at(1));

        // Undo through the invalid draft back to A: a valid restored draft
        // swaps online in RUN again and the diagnostics panel stays clean.
        app.execute_command(&ctx, palette::CommandAction::Undo);
        assert_eq!(app.editor.revision, broken);
        assert_eq!(app.st_source, "Q0.2 := ;");
        app.execute_command(&ctx, palette::CommandAction::Undo);
        assert_eq!(app.editor.revision, initial);
        assert_eq!(app.editor.project.st.as_deref(), Some("Q0.1 := Q0.0;"));
        assert_eq!(app.st_source, "Q0.1 := Q0.0;");
        assert!(app.st_diagnostics.is_empty());
        assert!(app.program_compiles());
        let (errors, _) = app.diagnostic_counts();
        assert_eq!(errors, 0);
        render(&mut app, &ctx);
        assert_eq!(app.compiled, Some(initial));
        assert_eq!(app.sim.plc.mode(), Mode::Run);
        Ok(())
    }

    #[test]
    fn st_project_roundtrips_in_clpsim_and_invalid_saved_st_opens_for_fixing() -> TestResult {
        let project = project_with_st(Some("Q0.1 := Q0.0;"))?;
        let saved = project.to_clpsim()?;
        let loaded = Project::parse_clpsim(&saved)?;
        assert_eq!(loaded.st.as_deref(), Some("Q0.1 := Q0.0;"));
        let mut app = Workbench::new(loaded)?;
        assert_eq!(app.st_source, "Q0.1 := Q0.0;");
        app.mode(Mode::Run);
        app.sim
            .input(Address::new(Area::Input, 0), Value::Bool(true))?;
        app.scan(false);
        assert_eq!(
            app.sim.plc.memory.read(Address::new(Area::Output, 1))?,
            Value::Bool(true)
        );

        // A saved project with broken ST still opens in the editor with errors
        // visible instead of failing the whole load.
        let broken = project_with_st(Some("Q0.1 := ;"))?;
        let loaded = Project::parse_clpsim(&broken.to_clpsim()?)?;
        let app = Workbench::new(loaded)?;
        assert_eq!(app.st_source, "Q0.1 := ;");
        assert!(!app.st_diagnostics.is_empty());
        assert_eq!(app.sim.plc.mode(), Mode::Program);
        assert!(
            app.last_notice
                .as_deref()
                .is_some_and(|notice| notice.contains("Erro de ST")
                    || notice.contains("Texto Estruturado")
                    || notice.contains("Linha 1"))
        );
        Ok(())
    }
}
