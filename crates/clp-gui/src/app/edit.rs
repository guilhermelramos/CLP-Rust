use super::*;
use crate::grid::Gesture;
use clp_profiles::AddressStatus;

impl Workbench {
    pub(super) fn editor_ui(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        let width = ui.available_width();
        Frame::NONE
            .fill(p.surface)
            .inner_margin(Margin::symmetric(14, 8))
            .show(ui, |ui| {
                ui.set_width((width - 28.0).max(250.0));
                ui.horizontal(|ui| {
                    ui.label(label("Programa", 16.0, p.ink));
                    ui.add_space(7.0);
                    for (page, title) in [
                        (Page::Ladder, "Ladder"),
                        (Page::Text, "Texto"),
                        (Page::Symbols, "Símbolos"),
                    ] {
                        if tab(ui, self.page == page, title)
                            && self.page != page
                            && self.commit_text()
                        {
                            self.page = page;
                            self.source = formatted_program(&self.editor.project);
                            self.wiring_edit = self.editor.project.wiring.clone();
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .button(if self.show_plant {
                                "Ocultar planta"
                            } else {
                                "Mostrar planta"
                            })
                            .clicked()
                        {
                            self.show_plant = !self.show_plant;
                        }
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
                if self.page == Page::Ladder {
                    self.tools(ui);
                }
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
                let view = grid::View {
                    online,
                    zoom: self.zoom,
                    highlighted: &matches,
                    linked_hover: self.hovered_address,
                    scroll_to_rung: scroll_to,
                    active_phase,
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
                    if ui.add(button("Aplicar texto", BLUE)).clicked() && self.commit_text() {
                        self.recompile();
                    }
                    if ui.button("Reverter texto").clicked() {
                        self.source = formatted_program(&self.editor.project);
                    }
                    ui.label(RichText::new("Uma rede por linha").color(p.sub));
                });
                ScrollArea::both().id_salt("text").show(ui, |ui| {
                    let mut output = TextEdit::multiline(&mut self.source)
                        .id(ui.make_persistent_id("program_text"))
                        .code_editor()
                        .desired_rows(30)
                        .desired_width(ui.available_width())
                        .show(ui);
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
                        if self.playing || self.sim.plc.mode() != Mode::Program {
                            self.mode(Mode::Program);
                        }
                        self.clear_verification();
                    }
                });
            }
            Page::Symbols => {
                ScrollArea::vertical()
                    .id_salt("symbols")
                    .show(ui, |ui| self.symbols(ui))
                    .inner
            }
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
                    let enter_pressed = (field.lost_focus() || field.has_focus())
                        && ui.input(|i| i.key_pressed(Key::Enter));
                    if enter_pressed {
                        let shift = ui.input(|i| i.modifiers.shift);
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
                if palette_icon_button(ui, op, &accessible, &hint).clicked() {
                    self.new_block(op);
                }
            }
            ui.separator();
            let block = ui
                .add(egui::Button::new("+ Bloco").sense(egui::Sense::click_and_drag()))
                .on_hover_text("Clique ou arraste para a rede e escolha uma instrução");
            block.dnd_set_drag_payload(grid::Drag::Instruction("TON"));
            if block.clicked() {
                self.new_block("TON");
            }
            if ui
                .button("+ Ramo")
                .on_hover_text("Envolver seleção ou expandir junção  B")
                .clicked()
            {
                self.editor.branch();
            }
            ui.menu_button("Editar", |ui| {
                if ui.button("Editar elemento    Enter").clicked() {
                    self.edit_selected();
                    ui.close();
                }
                if ui.button("Propriedades do elemento").clicked() {
                    self.show_plant = true;
                    self.sidebar = Sidebar::Properties;
                    ui.close();
                }
                if ui.button("Remover elemento    Del").clicked() {
                    self.editor.remove();
                    ui.close();
                }
                for (dx, label) in [(-1, "Mover à esquerda"), (1, "Mover à direita")] {
                    if ui.button(label).clicked() {
                        self.editor.shift(dx);
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button("Novo ramo paralelo").clicked() {
                    self.editor.branch();
                    ui.close();
                }
                if !self.editor.selected.path.is_empty() {
                    if ui.button("Selecionar junção").clicked() {
                        if let Some(parent) = self.editor.selected.parent() {
                            self.editor.selected = parent;
                        }
                        ui.close();
                    }
                    if ui.button("Subir ramo").clicked() {
                        self.editor.shift_branch(-1);
                        ui.close();
                    }
                    if ui.button("Descer ramo").clicked() {
                        self.editor.shift_branch(1);
                        ui.close();
                    }
                    if ui.button("Remover ramo    Shift+Del").clicked() {
                        self.editor.remove_branch();
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button("Editar comentário    F2").clicked() {
                    self.comment_dialog(self.editor.selected.rung);
                    ui.close();
                }
                if ui.button("Nova rede    Ctrl+Enter").clicked() {
                    self.editor.add_rung();
                    ui.close();
                }
                if ui.button("Subir rede").clicked() {
                    self.editor.shift_rung(-1);
                    ui.close();
                }
                if ui.button("Descer rede").clicked() {
                    self.editor.shift_rung(1);
                    ui.close();
                }
                if ui.button("Remover rede    Ctrl+Del").clicked() {
                    self.editor.delete_rung();
                    ui.close();
                }
            });
            ui.separator();
            for (undo, text, enabled) in [
                (true, "Desfazer", self.editor.can_undo()),
                (false, "Refazer", self.editor.can_redo()),
            ] {
                if ui.add_enabled(enabled, egui::Button::new(text)).clicked() {
                    self.editor.history(undo);
                }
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
        if !self.commit_text() {
            return;
        }
        let result = self.editor.project.converted(profile);
        let Some(project) = self.record_result(result) else {
            return;
        };
        self.wiring_edit = project.wiring.clone();
        self.editor.change(|p, _| *p = project);
        self.source = formatted_program(&self.editor.project);
        self.edited();
    }

    fn symbols(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        Frame::NONE.inner_margin(14).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(label("Perfil", 14.0, p.ink));
                ComboBox::from_id_salt("model")
                    .width(235.0)
                    .selected_text(self.editor.project.profile.name.clone())
                    .show_ui(ui, |ui| {
                        for &(id, _) in BUILTINS {
                            if let Ok(profile) = Profile::builtin(id)
                                && ui.button(&profile.name).clicked()
                            {
                                self.change_profile(profile);
                                ui.close();
                            }
                        }
                    });
                if ui.button("Validar e compilar").clicked() {
                    self.recompile();
                }
            });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.label(label("Símbolos", 15.0, p.ink));
                if ui.small_button("Abrir no painel lateral").clicked() {
                    self.page = Page::Ladder;
                    self.show_plant = true;
                    self.sidebar = Sidebar::Tags;
                }
            });
            let addr_assist = self
                .editor
                .project
                .profile
                .assist_address(self.symbol_address.trim(), 6);
            let addr_invalid = !structured::declaration(&self.editor.project, &self.symbol_address)
                && addr_assist.status == AddressStatus::Invalid;
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    TextEdit::singleline(&mut self.symbol_name)
                        .hint_text("Nome")
                        .desired_width(145.0),
                );
                let mut addr_edit = TextEdit::singleline(&mut self.symbol_address)
                    .hint_text("Endereço")
                    .desired_width(115.0);
                if addr_invalid {
                    addr_edit = addr_edit.text_color(p.red);
                }
                ui.add(addr_edit);
                if ui.button("Adicionar ou atualizar").clicked() {
                    let name = self.symbol_name.trim().to_string();
                    let token = self.symbol_address.trim().to_string();
                    let meta = self
                        .editor
                        .project
                        .tag_meta
                        .get(&name)
                        .cloned()
                        .unwrap_or_default();
                    let result = self.upsert_tag(
                        &name,
                        &token,
                        meta.initial.as_deref().unwrap_or_default(),
                        &meta.comment,
                    );
                    if self.record_result(result).is_some() {
                        self.symbol_name.clear();
                        self.symbol_address.clear();
                    }
                }
            });
            if addr_invalid {
                ui.label(
                    RichText::new("Endereço inválido para o perfil atual.")
                        .size(12.5)
                        .color(p.red),
                );
            } else if !self.symbol_address.trim().is_empty()
                && !addr_assist.suggestions.is_empty()
                && !matches!(addr_assist.status, AddressStatus::Valid(_))
            {
                ui.horizontal_wrapped(|ui| {
                    for suggestion in &addr_assist.suggestions {
                        if ui.small_button(suggestion).clicked() {
                            self.symbol_address = suggestion.clone();
                        }
                    }
                });
            }
            egui::Grid::new("tag-list")
                .striped(true)
                .min_col_width(110.0)
                .show(ui, |ui| {
                    let mut remove = None;
                    for (name, address) in &self.editor.project.tags {
                        if ui.selectable_label(false, name).clicked() {
                            self.symbol_name = name.clone();
                            self.symbol_address = address.clone();
                        }
                        ui.monospace(address);
                        if ui.small_button("Remover").clicked() {
                            remove = Some(name.clone());
                        }
                        ui.end_row();
                    }
                    if let Some(name) = remove {
                        self.remove_tag(&name);
                    }
                });
            ui.separator();
            ui.label(label("Fiação da planta", 15.0, p.ink));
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
            if ui.button("Aplicar fiação").clicked() {
                let mut project = self.editor.project.clone();
                project.wiring = self.wiring_edit.clone();
                let check = Simulation::new(&project);
                if self.record_result(check).is_some() {
                    self.editor.change(|p, _| *p = project);
                }
            }
        });
    }

    pub(super) fn toggle_breakpoint(&mut self, index: usize) {
        if !self.sim.plc.breakpoints.remove(&index) {
            self.sim.plc.breakpoints.insert(index);
            self.log(format!("Ponto de parada na rede {}", index + 1), false);
        }
    }

    pub(super) fn new_block(&mut self, op: &str) {
        self.block = Some(BlockDialog {
            placement: None,
            op: op.into(),
            args: String::new(),
            replace: false,
        });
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
            egui::Window::new(if block.replace {
                "Editar elemento"
            } else {
                "Inserir elemento"
            })
            .collapsible(false)
            .resizable(false)
            .default_width(400.0)
            .show(ctx, |ui| {
                let p = palette(ui);
                ui.horizontal(|ui| {
                    let profile = &self.editor.project.profile;
                    let selected = clp_ladder::op_mnemonic(profile, &block.op);
                    ComboBox::from_id_salt("ops")
                        .selected_text(selected)
                        .show_ui(ui, |ui| {
                            for op in &profile.instructions {
                                let label = clp_ladder::op_mnemonic(profile, op);
                                ui.selectable_value(&mut block.op, op.clone(), label);
                            }
                        });
                    ui.label(
                        RichText::new(hint(&clp_ladder::canonical_op(profile, &block.op)))
                            .color(p.sub),
                    );
                });
                let assist = assist_operands(
                    &block.op,
                    &block.args,
                    &self.editor.project.profile,
                    &self.editor.project.tags,
                    &self.editor.project.udts,
                );
                let mut edit = TextEdit::singleline(&mut block.args)
                    .desired_width(370.0)
                    .hint_text("Separe os operandos por vírgula");
                if assist.invalid.is_some() {
                    edit = edit.text_color(p.red);
                }
                let field = ui.add(edit);
                if assist.invalid.is_some() {
                    ui.painter().rect_stroke(
                        field.rect,
                        4.0,
                        Stroke::new(1.5, p.red),
                        egui::StrokeKind::Outside,
                    );
                }
                if field.has_focus()
                    && !assist.suggestions.is_empty()
                    && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Tab))
                {
                    block.args = replace_last_operand(&block.args, &assist.suggestions[0].0);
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
            egui::Window::new("Comentário da rede")
                .collapsible(false)
                .show(ctx, |ui| {
                    let field = ui.add(TextEdit::singleline(&mut text).desired_width(360.0));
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
        if self.pending.is_some() {
            egui::Modal::new(egui::Id::unique("unsaved")).show(ctx, |ui| {
                ui.heading("Alterações não salvas");
                if platform::DOWNLOADS {
                    ui.label(
                        "Baixe o projeto e confira o arquivo antes de descartar as alterações.",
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
                                "Baixar .ron"
                            } else {
                                "Salvar"
                            },
                            BLUE,
                        ))
                        .clicked();
                    if save {
                        self.save(false);
                    }
                    if (discard || save && !self.dirty())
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
        let mut show_shortcuts = self.show_shortcuts;
        let mut launch_tutorial = false;
        egui::Window::new("Atalhos da bancada").open(&mut show_shortcuts).show(ctx, |ui| {
            egui::Grid::new("keys").striped(true).show(ui, |ui| {
                for (keys, action) in [
                    ("F5 / F6 / Espaço", "Executar, parar ou pausar"),
                    ("F9 / F10", "Ponto de parada ou um scan"),
                    ("I / N / O / T", "Contato NA, NF, bobina ou TON"),
                    ("B / Shift+Del", "Criar ou remover ramo"),
                    ("Enter / Del / F2", "Editar, remover ou comentar"),
                    ("Ctrl+Enter / Ctrl+Del", "Nova rede ou remover rede"),
                    ("Alt + setas", "Mover elemento ou rede"),
                    ("Alt+Shift + cima/baixo", "Reordenar ramo"),
                    ("Ctrl+Z / Ctrl+Y", "Desfazer ou refazer"),
                    ("Ctrl+F", "Buscar tag ou endereço"),
                    ("Ctrl+K", "Paleta de comandos"),
                    ("Ctrl+N", "Novo projeto"),
                    ("Ctrl+O / Ctrl+S", "Abrir ou salvar"),
                    ("Esc", "Fechar diálogo"),
                ] {
                    ui.monospace(keys);
                    ui.label(action);
                    ui.end_row();
                }
            });
            ui.separator();
            ui.label("Clique em um elemento para selecionar e arraste para mover. O menu de contexto permite editar. Clique na junção vertical para manipular o conjunto dos ramos.");
            ui.monospace("{ NO(START) | NO(KM) } NC(STOP) COIL(KM)");
            ui.add_space(6.0);
            if ui.button("Iniciar tutorial interativo").clicked() {
                launch_tutorial = true;
            }
        });
        self.show_shortcuts = show_shortcuts && !launch_tutorial;
        if launch_tutorial {
            self.start_tutorial_persisted();
        }
    }
}

fn palette_icon_button(
    ui: &mut Ui,
    op: &'static str,
    accessible: &str,
    hint: &str,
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
    response
        .on_hover_text(format!(
            "{hint}\nArraste para inserir. Solte na base da peça para criar um ramo."
        ))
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
