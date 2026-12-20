use super::*;
use crate::grid::{ContextAction, Gesture};
use clp_profiles::AddressStatus;

/// Focus a newly shown field once. Ask before drawing so egui checks the previous pass,
/// then grant focus after drawing to avoid typing the shortcut that opened the editor.
pub(super) fn initial_field(
    ui: &mut Ui,
    salt: &'static str,
    edit: TextEdit<'_>,
) -> egui::text_edit::TextEditOutput {
    let id = ui.make_persistent_id(salt);
    let opening = ui.ctx().read_response(id).is_none();
    let output = edit.id(id).show(ui);
    if opening {
        output.response.request_focus();
    }
    output
}

fn unsupported_instruction(diagram: &Diagram, profile: &Profile) -> Option<String> {
    fn check(elements: &[Element], profile: &Profile) -> Option<String> {
        for element in elements {
            match element {
                Element::Block { op, .. } if !profile.instructions.contains(op) => {
                    return Some(op.clone());
                }
                Element::Block { .. } => {}
                Element::Parallel(paths) => {
                    if let Some(op) = paths.iter().find_map(|path| check(path, profile)) {
                        return Some(op);
                    }
                }
            }
        }
        None
    }
    diagram
        .rungs
        .iter()
        .find_map(|rung| check(&rung.elements, profile))
}

fn semantic_errors(diagram: &Diagram, project: &Project) -> Vec<clp_ladder::Diagnostic> {
    clp_ladder::diagnose_with_udts(diagram, &project.profile, &project.tags, &project.udts)
        .into_iter()
        .filter(|diagnostic| diagnostic.severity == clp_ladder::Severity::Error)
        .collect()
}

/// Semantic errors introduced by inserting `diagram` after `at`, ignoring
/// errors already present in the project. Returned rungs refer to the
/// resulting program.
fn pasted_semantic_errors(
    diagram: &Diagram,
    project: &Project,
    at: usize,
) -> Vec<clp_ladder::Diagnostic> {
    let inserted = diagram.rungs.len();
    let mut candidate = project.program.clone();
    candidate
        .rungs
        .splice(at..at, diagram.rungs.iter().cloned());
    let mut baseline = semantic_errors(&project.program, project);
    let mut introduced = Vec::new();
    for error in semantic_errors(&candidate, project) {
        let in_pasted = error
            .rung
            .is_some_and(|rung| rung >= at && rung < at + inserted);
        if !in_pasted {
            let mapped = match error.rung {
                Some(rung) if rung >= at + inserted => Some(rung - inserted),
                other => other,
            };
            if let Some(index) = baseline
                .iter()
                .position(|old| old.rung == mapped && old.message == error.message)
            {
                baseline.remove(index);
                continue;
            }
        }
        introduced.push(error);
    }
    introduced
}

impl Workbench {
    pub(super) fn editor_ui(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        let width = ui.available_width();
        Frame::NONE
            .fill(p.surface)
            .inner_margin(Margin::symmetric(14, 8))
            .show(ui, |ui| {
                ui.set_width((width - 28.0).max(250.0));
                let accent = self.look.accent(ui.visuals().dark_mode);
                ui.horizontal(|ui| {
                    ui.label(label(
                        self.look.term("Programa"),
                        16.0,
                        accent.unwrap_or(p.ink),
                    ));
                    ui.add_space(7.0);
                    for (page, title) in [
                        (Page::Ladder, self.look.term("Ladder")),
                        (Page::Text, self.look.term("Texto")),
                        (Page::St, self.look.term("Texto Estruturado")),
                    ] {
                        if crate::style::tab_with(ui, self.page == page, title, accent)
                            && self.page != page
                        {
                            self.switch_page(page);
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if width > 650.0 && self.page == Page::Ladder {
                            if ui
                                .selectable_label(self.show_minimap, "Mapa")
                                .on_hover_text("Mostrar ou ocultar o minimapa")
                                .clicked()
                            {
                                self.show_minimap = !self.show_minimap;
                            }
                            if ui
                                .selectable_label(self.search_open, "Buscar")
                                .on_hover_text("Buscar tag ou endereço (Ctrl+F)")
                                .clicked()
                            {
                                self.search_open = !self.search_open;
                                self.search_focus = self.search_open;
                            }
                            if ui.small_button("+").on_hover_text("Ampliar").clicked() {
                                self.zoom = (self.zoom + 0.1).min(1.8);
                            }
                            ui.label(
                                RichText::new(format!("{:.0}%", self.zoom * 100.0))
                                    .size(13.0)
                                    .color(p.sub),
                            );
                            if ui.small_button("−").on_hover_text("Reduzir").clicked() {
                                self.zoom = (self.zoom - 0.1).max(0.6);
                            }
                        }
                    });
                });
            });
        match self.page {
            Page::Ladder => {
                let matches = if self.search_open {
                    self.search_bar(ui)
                } else {
                    Vec::new()
                };
                let inspecting = self.inspected_snapshot().cloned();
                let live_snapshot = inspecting.as_ref().map(|past| {
                    let live = self.sim.plc.snapshot();
                    let _ = self.sim.plc.restore(past);
                    self.sim.plc.pause();
                    live
                });
                let online = live_snapshot.is_some()
                    || (self.compiled == Some(self.editor.revision)
                        && self.sim.plc.mode() == Mode::Run);
                let scroll_to = self.scroll_to_rung.take();
                let active_phase = if self.slow_scan || self.sim.plc.phase_active() {
                    self.sim.plc.phase()
                } else {
                    None
                };
                let show_map = self.show_minimap
                    && ui.available_width() >= 480.0
                    && !self.editor.project.program.rungs.is_empty();
                let look = self.look;
                let network_label = move |index: usize| look.network_label(index);
                let accent = self.look.accent(ui.visuals().dark_mode);
                let view = grid::View {
                    online,
                    zoom: self.zoom,
                    highlighted: &matches,
                    clipboard: self.clipboard.as_ref().map(Clip::kind),
                    linked_hover: self.hovered_address,
                    scroll_to_rung: scroll_to,
                    active_phase,
                    network_label: &network_label,
                    accent,
                };
                let out = if show_map {
                    let map_w = 104.0;
                    let total_h = ui.available_height();
                    let grid_w = (ui.available_width() - map_w - 6.0).max(200.0);
                    let mut grid_out = grid::GridOutput {
                        gesture: None,
                        hovered: None,
                    };
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.allocate_ui_with_layout(
                            vec2(grid_w, total_h),
                            Layout::top_down(Align::Min),
                            |ui| {
                                grid_out = grid::show(
                                    ui,
                                    &self.editor,
                                    &self.sim,
                                    &self.references,
                                    view,
                                    &mut self.pulses,
                                );
                            },
                        );
                        ui.allocate_ui_with_layout(
                            vec2(map_w, total_h),
                            Layout::top_down(Align::Min),
                            |ui| {
                                if let Some(rung) =
                                    grid::minimap(ui, &self.editor, &self.sim, online, &matches)
                                {
                                    self.editor.selected = Cursor::root(rung, 0);
                                    self.scroll_to_rung = Some(rung);
                                }
                            },
                        );
                    });
                    grid_out
                } else {
                    grid::show(
                        ui,
                        &self.editor,
                        &self.sim,
                        &self.references,
                        view,
                        &mut self.pulses,
                    )
                };
                if let Some(live) = live_snapshot {
                    let _ = self.sim.plc.restore(&live);
                }
                if let Some(addr) = out.hovered {
                    self.next_hovered_address = Some(addr);
                }
                if let Some(gesture) = out.gesture {
                    match gesture {
                        Gesture::Select(c) => self.editor.selected = c,
                        Gesture::Edit(c) => {
                            self.editor.selected = c;
                            self.edit_selected();
                        }
                        Gesture::Insert(c) => {
                            self.editor.selected = c;
                            self.new_block("NO");
                        }
                        Gesture::Delete(c) => {
                            self.editor.selected = c;
                            self.editor.remove();
                        }
                        Gesture::Branch(c) => {
                            self.editor.selected = c;
                            self.editor.branch();
                        }
                        Gesture::Action(c, action) => {
                            self.editor.selected = c;
                            self.context_action(ui.ctx(), action);
                        }
                        Gesture::Move(from, to) => self.editor.drag(from, to),
                        Gesture::Place(op, placement) => {
                            let Some(original) = self
                                .editor
                                .project
                                .program
                                .rungs
                                .get(placement.at.rung)
                                .cloned()
                            else {
                                self.log("A rede mudou. Arraste a peça novamente.", true);
                                return;
                            };
                            self.block = Some(BlockDialog {
                                op: op.into(),
                                args: String::new(),
                                replace: false,
                                placement: Some((placement, original)),
                            });
                        }
                        Gesture::MoveRung(from, to) => self.editor.move_rung(from, to),
                        Gesture::Breakpoint(i) => self.toggle_breakpoint(i),
                        Gesture::Comment(i) => self.comment_dialog(i),
                        Gesture::AddRung => self.editor.add_rung(),
                        Gesture::RemoveRung(i) => {
                            self.editor.selected = Cursor::root(i, 0);
                            self.editor.delete_rung();
                        }
                    }
                }
            }
            Page::Text => {
                ui.horizontal(|ui| {
                    ui.add_space(9.0);
                    if ui.add(button("Aplicar texto", BLUE)).clicked() {
                        self.apply_edits();
                    }
                    if ui.button("Reverter texto").clicked() {
                        self.source = formatted_program(&self.editor.project);
                    }
                    ui.label(RichText::new("Uma rede por linha").color(p.sub));
                });
                ScrollArea::both().id_salt("text").show(ui, |ui| {
                    let width = ui.available_width();
                    let mut output = initial_field(
                        ui,
                        "program_text",
                        TextEdit::multiline(&mut self.source)
                            .code_editor()
                            .desired_rows(30)
                            .desired_width(width),
                    );
                    self.source_id = Some(output.response.id);
                    if let Some(index) = self.take_diagnostic_line_jump() {
                        let cursor = egui::text::CCursor::new(index);
                        output
                            .state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::one(cursor)));
                        output.state.store(ui.ctx(), output.response.id);
                        output.response.request_focus();
                        ui.ctx().request_repaint();
                    }
                    if output.response.changed() {
                        self.panel_history.source_edited();
                        self.clear_verification();
                    }
                });
            }
            Page::St => self.st_page(ui),
        }
    }

    fn search_bar(&mut self, ui: &mut Ui) -> Vec<Cursor> {
        let p = palette(ui);
        let mut matches = Vec::new();
        Frame::NONE
            .fill(p.pale)
            .inner_margin(Margin::symmetric(14, 5))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(label("Buscar", 12.5, p.ink));
                    let field = ui.add(
                        TextEdit::singleline(&mut self.search_query)
                            .hint_text("Tag, endereço ou instrução…")
                            .desired_width(210.0),
                    );
                    if self.search_focus {
                        field.request_focus();
                        self.search_focus = false;
                    }
                    matches = if self.search_query.trim().is_empty() {
                        Vec::new()
                    } else {
                        grid::search(
                            &self.editor.project.program,
                            &self.sim.profile,
                            &self.sim.tags,
                            &self.search_query,
                        )
                    };
                    if matches.is_empty() {
                        self.search_index = 0;
                    } else if self.search_index >= matches.len() {
                        self.search_index %= matches.len();
                    }
                    let mut step: isize = 0;
                    if field.changed() && !matches.is_empty() {
                        self.search_index = 0;
                        self.editor.selected = matches[0].clone();
                        self.scroll_to_rung = Some(matches[0].rung);
                    }
                    let enter_modifiers = ui.input(|i| {
                        i.events.iter().rev().find_map(|event| match event {
                            egui::Event::Key {
                                key: Key::Enter,
                                pressed: true,
                                modifiers,
                                ..
                            } => Some(*modifiers),
                            _ => None,
                        })
                    });
                    if (field.lost_focus() || field.has_focus()) && enter_modifiers.is_some() {
                        let shift = enter_modifiers.is_some_and(|modifiers| modifiers.shift);
                        step = if shift { -1 } else { 1 };
                        field.request_focus();
                    }
                    if ui
                        .add_enabled(!matches.is_empty(), egui::Button::new("Anterior"))
                        .on_hover_text("Shift+Enter")
                        .clicked()
                    {
                        step = -1;
                    }
                    if ui
                        .add_enabled(!matches.is_empty(), egui::Button::new("Próximo"))
                        .on_hover_text("Enter")
                        .clicked()
                    {
                        step = 1;
                    }
                    if step != 0 && !matches.is_empty() {
                        let len = matches.len();
                        self.search_index = if step > 0 {
                            (self.search_index + 1) % len
                        } else {
                            (self.search_index + len - 1) % len
                        };
                        let target = matches[self.search_index].clone();
                        self.scroll_to_rung = Some(target.rung);
                        self.editor.selected = target;
                    }
                    if !self.search_query.trim().is_empty() {
                        if matches.is_empty() {
                            ui.label(RichText::new("Sem resultados").size(12.5).color(p.red));
                        } else {
                            let current = self.search_index + 1;
                            ui.label(
                                RichText::new(format!("{current} / {}", matches.len()))
                                    .monospace()
                                    .size(12.5)
                                    .color(p.sub),
                            );
                        }
                    }
                    if ui.small_button("×").on_hover_text("Fechar (Esc)").clicked() {
                        self.search_open = false;
                    }
                });
            });
        matches
    }

    pub(super) fn instruction_panel(&mut self, ui: &mut Ui) {
        if self.page != Page::Ladder {
            if ui.button(self.look.term("Voltar ao Ladder")).clicked() && self.commit_text() {
                self.page = Page::Ladder;
                self.reveal(Pane::Editor);
            }
            return;
        }
        ScrollArea::vertical()
            .id_salt("instruction_palette")
            .show(ui, |ui| self.tools(ui));
    }

    fn tools(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.spacing_mut().button_padding.x = 7.0;
            for (accessible, op, hint) in [
                ("Contato NA", "NO", "Contato normalmente aberto  I"),
                ("Contato NF", "NC", "Contato normalmente fechado  N"),
                ("Borda de subida P", "P", "Borda de subida"),
                ("Borda de descida N", "N", "Borda de descida"),
                ("Bobina", "COIL", "Bobina  O"),
                ("Bobina SET", "SET", "Memorizar"),
                ("Bobina RESET", "RESET", "Desligar"),
            ] {
                let (accessible, hint) = {
                    let profile = &self.editor.project.profile;
                    let mnemonic = clp_ladder::op_mnemonic(profile, op);
                    if mnemonic == op {
                        (accessible.to_owned(), hint.to_owned())
                    } else {
                        (
                            format!("{accessible} ({mnemonic})"),
                            format!("{hint} · {mnemonic}"),
                        )
                    }
                };
                let icon_resp = palette_icon_button(ui, op, &accessible, &hint, self.look);
                let help_click = self.look.help_badges()
                    && icon_resp.interact_pointer_pos().is_some_and(|pos| {
                        pos.x >= icon_resp.rect.right() - 15.0
                            && pos.y <= icon_resp.rect.top() + 14.0
                    });
                if op == "NO" {
                    self.tutorial_anchors.palette_contacts = Some(icon_resp.rect);
                } else if op == "COIL" {
                    self.tutorial_anchors.palette_coil = Some(icon_resp.rect);
                }
                if icon_resp.clicked() && help_click || icon_resp.secondary_clicked() {
                    let now = ui.input(|i| i.time);
                    self.open_instruction_card(op, now);
                } else if icon_resp.clicked() {
                    self.new_block(op);
                }
            }
            ui.separator();
            let block = ui
                .add(
                    egui::Button::new(format!("+ {}", self.look.term("Bloco")))
                        .sense(egui::Sense::click_and_drag()),
                )
                .on_hover_text("Clique ou arraste para a rede e escolha uma instrução");
            block.dnd_set_drag_payload(grid::Drag::Instruction("TON"));
            if block.clicked() {
                self.new_block("TON");
            }
            if ui
                .button(format!("+ {}", self.look.term("Ramo")))
                .on_hover_text("Envolver seleção ou expandir junção  B")
                .clicked()
            {
                self.reveal(Pane::Editor);
                self.editor.branch();
            }
        });
    }

    pub(super) fn commit_text(&mut self) -> bool {
        if self.page == Page::Text && self.source != formatted_program(&self.editor.project) {
            let Some(diagram) = self.record_result(Diagram::parse_for_profile(
                &self.source,
                &self.editor.project.profile,
            )) else {
                return false;
            };
            self.editor.change(|p, c| {
                p.program = diagram;
                *c = Cursor::default();
            });
            self.source = formatted_program(&self.editor.project);
            self.edited();
        }
        true
    }

    pub(super) fn change_profile(&mut self, profile: Profile) {
        if self.hunt.active.is_some() && self.editor.project.profile != profile {
            self.profile_confirm = Some(profile);
            return;
        }
        self.apply_profile_change(profile);
    }

    fn apply_profile_change(&mut self, profile: Profile) {
        if !self.commit_text() {
            return;
        }
        let result = self.editor.project.converted(profile);
        let Some(project) = self.record_result(result) else {
            return;
        };
        self.inspector
            .restore_tag_form(&self.editor.project, &project);
        self.editor.change(|p, _| *p = project);
        self.refresh_profile();
    }

    pub(super) fn edit_history(&mut self, undo: bool) {
        let Some(target) = self.editor.history_target(undo) else {
            return;
        };
        self.inspector
            .restore_tag_form(&self.editor.project, target);
        self.editor.history(undo);
        // Undo/Redo can restore project.st from any tab; keep the ST buffer,
        // compiler verdict and diagnostics on the restored text.
        self.sync_st_from_project();
        self.sync_properties();
        self.refresh_profile();
        // Undo/Redo can change the wiring without changing the profile; the open
        // wiring window must show the restored addresses instead of the undone ones.
        self.wiring_edit.clone_from(&self.editor.project.wiring);
        self.refresh_diagnostics_now();
    }

    /// The status bar, grid and watches all read the compiled profile. A profile change
    /// (including undo/redo) needs a fresh simulation, but must not start a scan.
    fn refresh_profile(&mut self) {
        if !self.online {
            self.wiring_edit.clone_from(&self.editor.project.wiring);
            self.sync_brand();
            self.source = formatted_program(&self.editor.project);
            self.refresh_st_diagnostics();
            self.refresh_diagnostics_now();
            return;
        }
        if self.sim.profile == self.editor.project.profile {
            return;
        }
        self.wiring_edit.clone_from(&self.editor.project.wiring);
        self.sync_brand();
        self.source = formatted_program(&self.editor.project);
        self.edited();
        if self.recompile_inner(Some("o perfil do CLP foi trocado")) {
            self.mode(Mode::Program);
            self.capture_snapshot();
        }
    }

    /// Floating editor for the wiring between plant ports and PLC addresses.
    pub(super) fn wiring_window(&mut self, ctx: &egui::Context) {
        if !self.wiring_open {
            return;
        }
        let mut open = true;
        let screen = ctx.content_rect();
        let width = (screen.width() - 32.0).clamp(240.0, 380.0);
        let rows_height = (screen.height() - 170.0).clamp(90.0, 360.0);
        egui::Window::new("Fiação da planta")
            .id(egui::Id::NULL.with("wiring-window"))
            .collapsible(false)
            .vscroll(true)
            .default_width(width)
            .open(&mut open)
            .show(ctx, |ui| {
                let p = palette(ui);
                self.explain(
                    ui,
                    "Cada porta da planta aponta para um endereço do CLP. Troque o endereço e aplique.",
                    13.0,
                    p.sub,
                );
                ScrollArea::vertical()
                    .id_salt("wiring-scroll")
                    .max_height(rows_height)
                    .show(ui, |ui| {
                        egui::Grid::new("wire-edit")
                            .striped(true)
                            .min_col_width(118.0)
                            .show(ui, |ui| {
                                for (name, token) in &mut self.wiring_edit {
                                    ui.label(name);
                                    ui.add(TextEdit::singleline(token).desired_width(110.0));
                                    ui.end_row();
                                }
                            });
                    });
                if ui.button("Aplicar fiação").clicked() {
                    self.apply_wiring_edit();
                }
            });
        if !open {
            self.wiring_open = false;
        }
    }

    pub(super) fn apply_wiring_edit(&mut self) {
        let result = wiring_update(&self.editor.project, &self.wiring_edit).and_then(|project| {
            Simulation::new(&project)?;
            Ok(project)
        });
        if let Some(project) = self.record_result(result) {
            self.editor.change(|p, _| *p = project);
            self.wiring_edit.clone_from(&self.editor.project.wiring);
        }
    }

    pub(super) fn toggle_breakpoint(&mut self, index: usize) {
        if !self.sim.plc.breakpoints.remove(&index) {
            self.sim.plc.breakpoints.insert(index);
            self.log(format!("Ponto de parada na rede {}", index + 1), false);
        }
    }

    pub(super) fn new_block(&mut self, op: &str) {
        self.reveal(Pane::Editor);
        self.block = Some(BlockDialog {
            placement: None,
            op: op.into(),
            args: String::new(),
            replace: false,
        });
    }
    fn clipboard_text(&self, clip: &Clip) -> String {
        let rung = match clip {
            Clip::Rung(rung) => rung.clone(),
            Clip::Element(element) => clp_ladder::Rung {
                elements: vec![element.clone()],
                comment: String::new(),
            },
            Clip::Branch(branch) => clp_ladder::Rung {
                elements: branch.clone(),
                comment: String::new(),
            },
        };
        Diagram { rungs: vec![rung] }
            .format_for_profile(&self.editor.project.profile)
            .trim_end_matches('\n')
            .to_owned()
    }
    fn store_clipboard(&mut self, ctx: &egui::Context, clip: Clip) {
        let text = self.clipboard_text(&clip);
        ctx.copy_text(text);
        self.clipboard = Some(clip);
    }

    pub(super) fn copy_rung(&mut self, ctx: &egui::Context) -> bool {
        let Some(rung) = self.editor.selected_rung().cloned() else {
            self.log("Selecione uma rede para copiar.", true);
            return false;
        };
        self.store_clipboard(ctx, Clip::Rung(rung));
        true
    }

    pub(super) fn cut_rung(&mut self, ctx: &egui::Context) -> bool {
        let Some(rung) = self.editor.selected_rung().cloned() else {
            self.log("Selecione uma rede para recortar.", true);
            return false;
        };
        self.store_clipboard(ctx, Clip::Rung(rung));
        self.editor.delete_rung();
        self.source = formatted_program(&self.editor.project);
        true
    }

    pub(super) fn paste_rung(&mut self) -> bool {
        let Some(Clip::Rung(rung)) = self.clipboard.clone() else {
            self.log("Copie uma rede antes de colar (Ctrl+C).", true);
            return false;
        };
        if !self.editor.paste_rungs(vec![rung]) {
            return false;
        }
        self.source = formatted_program(&self.editor.project);
        true
    }

    pub(super) fn paste_clipboard(&mut self) -> bool {
        match self.clipboard.clone() {
            Some(Clip::Rung(rung)) => {
                if !self.editor.paste_rungs(vec![rung]) {
                    return false;
                }
                self.source = formatted_program(&self.editor.project);
                true
            }
            Some(Clip::Element(_)) => self.paste_element(),
            Some(Clip::Branch(_)) => self.paste_branch(),
            None => {
                self.log("Nada para colar.", true);
                false
            }
        }
    }

    /// Pastes text received from the system clipboard. If the text still matches the
    /// internal copy, the typed clip (rung, element or branch) is pasted; otherwise the
    /// Ladder text is parsed and checked against the active profile. Syntax errors,
    /// instructions unavailable in the profile and empty text are refused without
    /// changing anything; semantic errors are pasted like in an industrial editor,
    /// reported with a notice and marked by the diagnostics panel.
    pub(super) fn paste_from_text(&mut self, text: &str) -> bool {
        let text = text.replace("\r\n", "\n");
        if self
            .clipboard
            .as_ref()
            .is_some_and(|clip| text.trim() == self.clipboard_text(clip))
        {
            return self.paste_clipboard();
        }
        if text.trim().is_empty() {
            self.log("Nada para colar: a área de transferência está vazia.", true);
            return false;
        }
        let profile = self.editor.project.profile.clone();
        let diagram = match Diagram::parse_for_profile(&text, &profile) {
            Ok(diagram) => diagram,
            Err(error) => {
                self.log(
                    format!(
                        "O texto colado não é Ladder válido para o perfil {}: {error}.",
                        profile.name
                    ),
                    true,
                );
                return false;
            }
        };
        if let Some(op) = unsupported_instruction(&diagram, &profile) {
            self.log(
                format!(
                    "O texto colado não é Ladder válido para o perfil {}: instrução {op} não disponível.",
                    profile.name
                ),
                true,
            );
            return false;
        }
        if diagram.rungs.is_empty() {
            self.log(
                format!(
                    "O texto colado não é Ladder válido para o perfil {}: nenhuma rede encontrada.",
                    profile.name
                ),
                true,
            );
            return false;
        }
        let len = self.editor.project.program.rungs.len();
        let at = if len == 0 {
            0
        } else {
            (self.editor.selected.rung + 1).min(len)
        };
        let errors = pasted_semantic_errors(&diagram, &self.editor.project, at);
        if !self.editor.paste_rungs(diagram.rungs) {
            return false;
        }
        self.source = formatted_program(&self.editor.project);
        self.refresh_diagnostics_now();
        if let Some(first) = errors.first() {
            self.log(
                format!(
                    "Rede colada com {} erro(s): {}",
                    errors.len(),
                    first.message
                ),
                true,
            );
        }
        true
    }

    pub(super) fn duplicate_rung(&mut self) -> bool {
        if !self.editor.duplicate_rung() {
            self.log("Selecione uma rede para duplicar.", true);
            return false;
        }
        self.source = formatted_program(&self.editor.project);
        true
    }

    pub(super) fn copy_element(&mut self, ctx: &egui::Context) -> bool {
        let Some(element) = self
            .editor
            .selected
            .element(&self.editor.project.program)
            .cloned()
        else {
            self.log("Selecione um elemento para copiar.", true);
            return false;
        };
        self.store_clipboard(ctx, Clip::Element(element));
        true
    }

    pub(super) fn paste_element(&mut self) -> bool {
        let Some(Clip::Element(element)) = self.clipboard.clone() else {
            self.log(
                "Copie um elemento antes de colar (Editar → Elemento → Copiar elemento).",
                true,
            );
            return false;
        };
        if let Err(error) = self.editor.paste_element(element) {
            self.log(error, true);
            return false;
        }
        self.source = formatted_program(&self.editor.project);
        true
    }

    pub(super) fn copy_branch(&mut self, ctx: &egui::Context) -> bool {
        let Some(branch) = self.editor.selected_branch() else {
            self.log("Selecione um ramo paralelo para copiar.", true);
            return false;
        };
        self.store_clipboard(ctx, Clip::Branch(branch));
        true
    }

    pub(super) fn paste_branch(&mut self) -> bool {
        let Some(Clip::Branch(branch)) = self.clipboard.clone() else {
            self.log(
                "Copie um ramo antes de colar (Editar → Ramo → Copiar ramo).",
                true,
            );
            return false;
        };
        if let Err(error) = self.editor.paste_branch(branch) {
            self.log(error, true);
            return false;
        }
        self.source = formatted_program(&self.editor.project);
        true
    }

    pub(super) fn context_action(&mut self, ctx: &egui::Context, action: ContextAction) {
        match action {
            ContextAction::CopyRung => {
                self.copy_rung(ctx);
            }
            ContextAction::CutRung => {
                self.cut_rung(ctx);
            }
            ContextAction::PasteRung => {
                self.paste_rung();
            }
            ContextAction::DuplicateRung => {
                self.duplicate_rung();
            }
            ContextAction::CopyElement => {
                self.copy_element(ctx);
            }
            ContextAction::PasteElement => {
                self.paste_element();
            }
            ContextAction::CopyBranch => {
                self.copy_branch(ctx);
            }
            ContextAction::PasteBranch => {
                self.paste_branch();
            }
        }
    }

    pub(super) fn edit_selected(&mut self) {
        match self.editor.selected.element(&self.editor.project.program) {
            Some(Element::Block { op, args }) => {
                self.block = Some(BlockDialog {
                    placement: None,
                    op: op.clone(),
                    args: args.join(", "),
                    replace: true,
                })
            }
            Some(Element::Parallel(_)) => self.editor.branch(),
            _ => self.new_block("NO"),
        }
    }
    pub(super) fn comment_dialog(&mut self, index: usize) {
        if let Some(r) = self.editor.project.program.rungs.get(index) {
            self.comment = Some((index, r.comment.clone()));
        }
    }

    pub(super) fn dialogs(&mut self, ctx: &egui::Context) {
        if let Some(mut block) = self.block.take() {
            let mut keep = true;
            let mut apply = false;
            let mut open_card: Option<String> = None;
            let screen = ctx.content_rect();
            let window_width = (screen.width() - 24.0)
                .clamp(240.0, if self.look.industrial() { 470.0 } else { 400.0 });
            egui::Window::new(if block.replace {
                "Editar elemento"
            } else {
                "Inserir elemento"
            })
            .collapsible(false)
            .resizable(false)
            .vscroll(true)
            .default_width(window_width)
            .show(ctx, |ui| {
                let p = palette(ui);
                let profile = &self.editor.project.profile;
                if self.look.industrial() {
                    instruction_picker(ui, self.look, profile, &mut block.op, p);
                } else {
                    ui.horizontal(|ui| {
                        let selected = clp_ladder::op_mnemonic(profile, &block.op);
                        ComboBox::from_id_salt("ops")
                            .selected_text(selected)
                            .show_ui(ui, |ui| {
                                for op in &profile.instructions {
                                    let label = clp_ladder::op_mnemonic(profile, op);
                                    ui.selectable_value(&mut block.op, op.clone(), label);
                                }
                            });
                        self.explain(
                            ui,
                            hint(&clp_ladder::canonical_op(profile, &block.op)),
                            14.0,
                            p.sub,
                        );
                        if self.look.help_badges()
                            && ui
                                .small_button("?")
                                .on_hover_text("Abrir a carta desta instrução")
                                .clicked()
                        {
                            open_card = Some(clp_ladder::canonical_op(profile, &block.op));
                            keep = false;
                        }
                    });
                }
                let assist = assist_operands(
                    &block.op,
                    &block.args,
                    &self.editor.project.profile,
                    &self.editor.project.tags,
                    &self.editor.project.udts,
                );
                // egui moves focus as soon as it draws the field. Accept a suggestion before
                // that happens, but leave Tab and Shift+Tab alone when there is nothing to add.
                let id = ui.make_persistent_id("operands");
                let mut completed = false;
                if let Some((insert, _)) = assist.suggestions.first()
                    && ui.memory(|m| m.has_focus(id))
                    && ui.input(|i| i.events.iter().any(|event| matches!(
                        event,
                        egui::Event::Key { key: Key::Tab, pressed: true, modifiers, .. } if !modifiers.any()
                    )))
                    && block.args.rsplit(',').next().map(str::trim) != Some(insert.as_str())
                    && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Tab))
                {
                    ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
                    block.args = replace_last_operand(&block.args, insert);
                    completed = true;
                }
                let field_width = ui.available_width().clamp(140.0, 370.0);
                let mut edit = TextEdit::singleline(&mut block.args)
                    .desired_width(field_width)
                    .hint_text("Separe os operandos por vírgula");
                if assist.invalid.is_some() {
                    edit = edit.text_color(p.red);
                }
                let mut output = initial_field(ui, "operands", edit);
                if completed {
                    let end = egui::text::CCursor::new(block.args.chars().count());
                    output
                        .state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::one(end)));
                    output.state.store(ui.ctx(), id);
                }
                let field = output.response;
                if assist.invalid.is_some() {
                    ui.painter().rect_stroke(
                        field.rect,
                        4.0,
                        Stroke::new(1.5, p.red),
                        egui::StrokeKind::Outside,
                    );
                }
                if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    apply = true;
                }
                if let Some(bad) = &assist.invalid {
                    ui.label(
                        RichText::new(format!("Operando inválido: {bad}"))
                            .size(12.5)
                            .color(p.red),
                    );
                }
                if let Some((arg_index, candidate)) = inspector::unknown_tag_candidate(
                    &block.op,
                    &block.args,
                    &self.editor.project.profile,
                    &self.editor.project.tags,
                ) {
                    self.inline_tag_creator_ui(ui, &block.op, &block.args, arg_index, &candidate);
                }
                if !assist.suggestions.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        for (insert, caption) in &assist.suggestions {
                            if ui
                                .small_button(caption)
                                .on_hover_text("Clique ou pressione Tab para completar")
                                .clicked()
                            {
                                block.args = replace_last_operand(&block.args, insert);
                                field.request_focus();
                            }
                        }
                    });
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.add(button("Aplicar", BLUE)).clicked() {
                        apply = true;
                    }
                    if ui.button("Cancelar").clicked() {
                        keep = false;
                    }
                });
            });
            if let Some(op) = open_card {
                let now = ctx.input(|i| i.time);
                self.open_instruction_card(&op, now);
            }
            if apply {
                let code = format!("{}({})", block.op, block.args);
                if let Some(d) = self.record_result(Diagram::parse_for_profile(
                    &code,
                    &self.editor.project.profile,
                )) && let [r] = d.rungs.as_slice()
                    && let [el] = r.elements.as_slice()
                {
                    if let Some((placement, original)) = block.placement.take() {
                        if self.editor.project.program.rungs.get(placement.at.rung)
                            == Some(&original)
                        {
                            self.editor.place(placement, el.clone());
                        } else {
                            self.log("A rede mudou. Arraste a peça novamente.", true);
                        }
                    } else {
                        self.editor.insert(el.clone(), block.replace);
                    }
                    keep = false;
                }
            }
            if keep {
                self.block = Some(block);
            }
        }
        if let Some((i, mut text)) = self.comment.take() {
            let mut keep = true;
            let comment_width = (ctx.content_rect().width() - 80.0).clamp(160.0, 360.0);
            egui::Window::new("Comentário da rede")
                .collapsible(false)
                .vscroll(true)
                .show(ctx, |ui| {
                    let field = initial_field(
                        ui,
                        "rung_comment",
                        TextEdit::singleline(&mut text).desired_width(comment_width),
                    )
                    .response;
                    if ui.button("Aplicar").clicked()
                        || (field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                    {
                        self.editor.change(|p, _| {
                            if let Some(r) = p.program.rungs.get_mut(i) {
                                r.comment = text.trim().to_owned();
                            }
                        });
                        keep = false;
                    }
                    if ui.button("Cancelar").clicked() {
                        keep = false;
                    }
                });
            if keep {
                self.comment = Some((i, text));
            }
        }
        if let Some(profile) = self.profile_confirm.take() {
            let mut keep = true;
            let mut confirm = false;
            egui::Modal::new(egui::Id::unique("profile-hunt-confirm")).show(ctx, |ui| {
                ui.heading("Trocar o perfil do CLP");
                ui.label("Trocar o perfil encerra o Caça-falhas em andamento. Continuar?");
                ui.horizontal(|ui| {
                    if ui.button("Cancelar").clicked() {
                        keep = false;
                    }
                    if ui.add(button("Continuar", BLUE)).clicked() {
                        keep = false;
                        confirm = true;
                    }
                });
            });
            if keep {
                self.profile_confirm = Some(profile);
            } else if confirm {
                self.apply_profile_change(profile);
            }
        }
        if self.pending.is_some() {
            egui::Modal::new(egui::Id::unique("unsaved")).show(ctx, |ui| {
                ui.heading("Alterações não salvas");
                if platform::DOWNLOADS {
                    ui.label(
                        "Ao iniciar o download, a bancada continuará. Confira o arquivo no navegador.",
                    );
                } else {
                    ui.label("Deseja salvar o projeto antes de continuar?");
                }
                ui.horizontal(|ui| {
                    if ui.button("Voltar").clicked() {
                        self.pending = None;
                    }
                    let discard = ui.button("Descartar").clicked();
                    let save = ui
                        .add(button(
                            if platform::DOWNLOADS {
                                "Baixar .clpsim"
                            } else {
                                "Salvar"
                            },
                            BLUE,
                        ))
                        .clicked();
                    if (discard || save && self.save(false))
                        && let Some(next) = self.pending.take()
                    {
                        match next {
                            Pending::Open(project, path, after) => {
                                if self.load(*project, path) {
                                    self.apply_after_open(after);
                                }
                            }
                            Pending::Close => {
                                self.clear_autosave_state();
                                self.closing = true;
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        }
                    }
                });
            });
        }
        self.shortcuts_window(ctx);
    }
}

/// Instruction picker of the block dialog. Educational keeps the flat list; Industrial groups
/// the instructions in the active family's folders (tabs) and shows an address-format hint.
fn instruction_picker(ui: &mut Ui, look: Look, profile: &Profile, op: &mut String, p: Palette) {
    let canonical = clp_ladder::canonical_op(profile, op);
    let folders = super::brand::available_folders(look.brand(), profile);
    let mut chosen = folders
        .iter()
        .find(|(_, ops)| ops.iter().any(|candidate| *candidate == canonical))
        .or_else(|| folders.first())
        .map(|(name, _)| *name);
    let accent = look.accent(ui.visuals().dark_mode).unwrap_or(p.blue);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (name, ops) in &folders {
            let active = chosen == Some(*name);
            let text = if active {
                RichText::new(*name).size(12.0).color(accent).strong()
            } else {
                RichText::new(*name).size(12.0).color(p.sub)
            };
            if ui.selectable_label(active, text).clicked() && !active {
                chosen = Some(*name);
                if let Some(first) = ops.first() {
                    *op = (*first).to_owned();
                }
            }
        }
    });
    let available = chosen
        .and_then(|name| folders.iter().find(|(folder, _)| *folder == name))
        .map(|(_, ops)| ops.clone())
        .unwrap_or_default();
    let current_mnemonic = clp_ladder::op_mnemonic(profile, op);
    ComboBox::from_id_salt("ops")
        .selected_text(current_mnemonic)
        .width(150.0)
        .show_ui(ui, |ui| {
            for candidate in &available {
                let label = clp_ladder::op_mnemonic(profile, candidate);
                ui.selectable_value(op, (*candidate).to_owned(), label);
            }
        });
    ui.label(
        RichText::new(super::brand::address_hint(profile))
            .monospace()
            .size(11.5)
            .color(p.sub),
    );
}

fn palette_icon_button(
    ui: &mut Ui,
    op: &'static str,
    accessible: &str,
    hint: &str,
    look: Look,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(42.0, 27.0), egui::Sense::click_and_drag());
    response.dnd_set_drag_payload(grid::Drag::Instruction(op));
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), accessible));
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact(&response);
        let painter = ui.painter();
        painter.rect(
            rect,
            visuals.corner_radius,
            visuals.bg_fill,
            visuals.bg_stroke,
            egui::StrokeKind::Inside,
        );
        if response.has_focus() {
            painter.rect_stroke(
                rect,
                visuals.corner_radius,
                ui.visuals().selection.stroke,
                egui::StrokeKind::Outside,
            );
        }
        draw_palette_symbol(painter, rect.center(), op, visuals.fg_stroke.color);
    }
    if ui.is_rect_visible(rect) && look.help_badges() {
        let color = ui.style().interact(&response).fg_stroke.color;
        let badge = rect.right_top() + vec2(-7.0, 7.0);
        ui.painter()
            .circle_filled(badge, 5.2, ui.visuals().extreme_bg_color);
        ui.painter()
            .text(badge, egui::Align2::CENTER_CENTER, "?", bold(8.5), color);
    }
    let tip = if look.long_tips() {
        format!(
            "{hint}\nArraste para inserir. Solte na base da peça para criar um ramo.\nClique no ? do canto ou use o botão direito para abrir a carta."
        )
    } else {
        hint.to_owned()
    };
    response
        .on_hover_text(tip)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn draw_palette_symbol(painter: &egui::Painter, center: egui::Pos2, op: &str, color: Color32) {
    let pt = |x, y| center + vec2(x, y);
    let wire = Stroke::new(1.4, color);
    let is_coil = matches!(op, "COIL" | "SET" | "RESET");
    let lead = if is_coil { 7.6 } else { 6.5 };
    painter.line_segment([pt(-14.5, 0.0), pt(-lead, 0.0)], wire);
    painter.line_segment([pt(lead, 0.0), pt(14.5, 0.0)], wire);
    if is_coil {
        let stroke = Stroke::new(1.85, color);
        for sign in [-1.0_f32, 1.0] {
            let points = (0..=12)
                .map(|i| {
                    let angle = (i as f32 / 12.0 - 0.5) * 2.35;
                    pt(sign * (3.5 + angle.cos() * 4.2), angle.sin() * 7.6)
                })
                .collect();
            painter.add(egui::Shape::line(points, stroke));
        }
    } else {
        let stroke = Stroke::new(1.95, color);
        for x in [-6.5, 6.5] {
            painter.line_segment([pt(x, -7.0), pt(x, 7.0)], stroke);
        }
        if op == "NC" {
            painter.line_segment([pt(-4.8, 7.0), pt(4.8, -7.0)], Stroke::new(1.75, color));
        }
    }
    let badge = match op {
        "P" => "P",
        "N" => "N",
        "SET" => "S",
        "RESET" => "R",
        _ => "",
    };
    if !badge.is_empty() {
        painter.text(
            center,
            egui::Align2::CENTER_CENTER,
            badge,
            bold(10.5),
            color,
        );
    }
}

#[derive(Default)]
pub(super) struct OperandAssist {
    pub invalid: Option<String>,
    pub suggestions: Vec<(String, String)>,
}

fn is_literal_prefix(token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    let upper = token.to_ascii_uppercase();
    if upper.starts_with("T#")
        || upper == "T"
        || upper.starts_with("TIME#")
        || upper.starts_with("DINT#")
        || upper.starts_with("INT#")
        || upper.starts_with("REAL#")
        || "TRUE".starts_with(&upper)
        || "FALSE".starts_with(&upper)
    {
        return true;
    }
    let rest = token.strip_prefix('-').unwrap_or(token);
    !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit() || c == '.')
}

pub(super) fn replace_last_operand(args: &str, replacement: &str) -> String {
    if let Some((head, _)) = args.rsplit_once(',') {
        let head = head.trim_end();
        if head.is_empty() {
            replacement.to_owned()
        } else {
            format!("{head}, {replacement}")
        }
    } else {
        replacement.to_owned()
    }
}

pub(super) fn assist_operands(
    op: &str,
    args_text: &str,
    profile: &Profile,
    tags: &BTreeMap<String, String>,
    defs: &clp_ladder::UdtDefs,
) -> OperandAssist {
    let op = clp_ladder::canonical_op(profile, op);
    if matches!(op.as_str(), "RET" | "END") {
        let trimmed = args_text.trim();
        return OperandAssist {
            invalid: (!trimmed.is_empty()).then(|| trimmed.to_owned()),
            suggestions: vec![],
        };
    }
    if matches!(
        op.as_str(),
        "LABEL" | "JMP" | "SUBROUTINE" | "CALL" | "FB" | "USE"
    ) {
        return OperandAssist {
            invalid: None,
            suggestions: vec![],
        };
    }

    let parts: Vec<&str> = args_text.split(',').collect();
    let (completed, current_raw) = if let Some((last, head)) = parts.split_last() {
        (head, *last)
    } else {
        (&[][..], "")
    };

    let member = |tok: &str| {
        tok.contains(['[', '.'])
            && tags.contains_key(structured::base(tok))
            && clp_ladder::resolve_typed_with_index(profile, tags, defs, tok, &|_| {
                // A dynamic index is type-checked by the resolver. Its runtime
                // value is unknown while editing, so use the first legal index.
                clp_ladder::symbols(profile, tags, defs)
                    .ok()
                    .and_then(|s| {
                        s.arrays
                            .get(structured::base(tok))
                            .map(|a| Value::DInt(a.low))
                    })
                    .ok_or_else(|| clp_core::Error::Invalid("Índice inválido".into()))
            })
            .is_ok()
    };
    let mut invalid = None;
    for raw in completed {
        let tok = raw.trim();
        if tok.is_empty() {
            invalid = Some("(vazio)".into());
            break;
        }
        let valid = tags.contains_key(tok)
            || member(tok)
            || clp_ladder::literal(tok).is_some()
            || matches!(profile.check_address(tok), AddressStatus::Valid(_));
        if !valid {
            invalid = Some(tok.to_owned());
            break;
        }
    }

    let current = current_raw.trim();
    let upper = current.to_ascii_uppercase();
    let mut suggestions = Vec::new();
    let mut matched_tag_prefix = false;

    for (name, addr) in tags {
        if current.is_empty() || name.to_ascii_uppercase().starts_with(&upper) {
            if !current.is_empty() {
                matched_tag_prefix = true;
            }
            suggestions.push((name.clone(), format!("{name} · {addr}")));
        }
    }
    if !current.is_empty() {
        for (name, addr) in tags {
            let name_up = name.to_ascii_uppercase();
            if !name_up.starts_with(&upper) && name_up.contains(&upper) {
                suggestions.push((name.clone(), format!("{name} · {addr}")));
            }
        }
    }

    if current.contains(['[', '.'])
        && let Ok(symbols) = clp_ladder::symbols(profile, tags, defs)
    {
        for (name, addr) in structured::groups(&symbols)
            .into_values()
            .flatten()
            .filter(|(name, _)| name.to_ascii_uppercase().starts_with(&upper))
            .take(10)
        {
            matched_tag_prefix = true;
            suggestions.push((name.clone(), format!("{name} · {}", profile.format(addr))));
        }
    }
    let addr_assist = profile.assist_address(current, 8);
    if invalid.is_none()
        && !current.is_empty()
        && !tags.contains_key(current)
        && !member(current)
        && !matched_tag_prefix
        && clp_ladder::literal(current).is_none()
        && !is_literal_prefix(current)
        && addr_assist.status == AddressStatus::Invalid
    {
        invalid = Some(current.to_owned());
    }

    for cand in addr_assist.suggestions {
        if !suggestions.iter().any(|(val, _)| val == &cand) {
            suggestions.push((cand.clone(), cand));
        }
    }
    suggestions.truncate(10);

    OperandAssist {
        invalid,
        suggestions,
    }
}

/// Apply an edited wiring map to a copy of the project. Like `Project::rewire` on
/// the free panel, each signal's own tag follows when it pointed at the old address.
/// A moved tag cannot land on an address already named by another tag.
fn wiring_update(
    project: &Project,
    edited: &BTreeMap<String, String>,
) -> clp_scenario::Result<Project> {
    let resolve = |tags: &BTreeMap<String, String>, token: &str| {
        clp_ladder::resolve_typed(&project.profile, tags, &project.udts, token.trim())
    };
    let mut next = project.clone();
    let mut wiring = BTreeMap::new();
    let mut changed = Vec::new();
    for (port, token) in edited {
        let address = resolve(&project.tags, token)?;
        let formatted = project.profile.format(address);
        let tag = port.to_ascii_uppercase();
        let old = project
            .wiring
            .get(port)
            .and_then(|old| resolve(&project.tags, old).ok());
        let follows = matches!(
            (
                old,
                project
                    .tags
                    .get(&tag)
                    .map(|current| resolve(&project.tags, current)),
            ),
            (Some(old), Some(Ok(current))) if old == current
        );
        if follows {
            next.tags.insert(tag.clone(), formatted.clone());
        }
        if old != Some(address) {
            changed.push((port.clone(), tag, address));
        }
        wiring.insert(port.clone(), formatted);
    }
    for (port, tag, address) in &changed {
        let conflict = next.tags.iter().find_map(|(other, token)| {
            (other != tag && resolve(&next.tags, token).ok() == Some(*address))
                .then_some(other.clone())
        });
        if let Some(other) = conflict {
            return Err(clp_scenario::Error::Invalid(format!(
                "Conflito na fiação: {} já está ligado à tag {other}; a porta {port} precisa de outro endereço e a fiação não foi aplicada",
                project.profile.format(*address)
            )));
        }
    }
    next.wiring = wiring;
    Ok(next)
}

pub(super) fn hint(op: &str) -> &'static str {
    match op {
        "TON" | "TOF" | "TP" | "RTO" | "TONR" => "Timer, TIME, reset opcional",
        "CTU" | "CTD" => "Contador, PV, reset ou carga",
        "CTUD" => "Contador, PV, CD, reset, carga",
        "PID" => "SP, PV, Kp, Ki, Kd, auto, manual, saída",
        "ADD" | "SUB" | "MUL" | "DIV" | "MOD" | "AND" | "OR" | "XOR" | "SHL" | "SHR" | "ROL"
        | "ROR" => "A, B, destino",
        "NOT" | "NEG" | "ABS" | "MOVE" => "Valor, destino",
        "NORM_X" | "SCALE_X" => "Mínimo, entrada, máximo, destino",
        "EQ" | "NE" | "GT" | "GE" | "LT" | "LE" => "Dois valores do mesmo tipo",
        "RET" | "END" => "Sem operandos",
        "SR" | "RS" => "Saída, reset",
        "LABEL" | "JMP" | "SUBROUTINE" | "CALL" => "Nome do destino",
        "FB" => "Nome do bloco, parâmetros",
        "USE" => "Instância, tipo, argumentos",
        "SQRT" => "Valor REAL, destino REAL",
        "EXPT" => "Base, expoente, destino REAL",
        "ROUND" | "TRUNC" => "Valor REAL, destino inteiro/REAL",
        "CONV" => "Valor, destino do tipo desejado",
        "LIMIT" => "Mínimo, entrada, máximo, destino",
        "MIN" | "MAX" => "Duas ou mais entradas, destino",
        "SEL" => "Seletor BOOL, valor se 0, valor se 1, destino",
        "TEST_BIT" | "SET_BIT" | "RESET_BIT" | "OUT_BIT" => "Palavra, índice do bit",
        _ => "Endereço ou tag BOOL",
    }
}
