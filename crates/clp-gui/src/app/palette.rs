use super::*;

#[derive(Clone, PartialEq, Eq)]
pub(super) enum CommandAction {
    Run,
    Pause,
    Step,
    Stop,
    WarmRestart,
    ColdRestart,
    PlayScenario,
    ToggleExercise,
    VerifyExercise,
    OpenTrail,
    OpenFaultHunt,
    InsertOp(&'static str),
    Branch,
    AddRung,
    Undo,
    Redo,
    Page(Page),
    Panel(Pane),
    RestoreLayout,
    TogglePlant,
    ToggleTheme,
    NewProject,
    Open,
    Save(bool),
    Shortcuts,
    Lesson(&'static str),
    Profile(&'static str),
}

pub(super) struct CommandItem {
    pub category: &'static str,
    pub title: String,
    pub shortcut: &'static str,
    pub keywords: String,
    pub action: CommandAction,
}

pub(super) fn all_commands() -> Vec<CommandItem> {
    let mut items = vec![
        item(
            "Simulação",
            "Executar programa (RUN)",
            "F5",
            "run play rodar iniciar",
            CommandAction::Run,
        ),
        item(
            "Simulação",
            "Pausar execução",
            "Espaço",
            "pause pausar congelar",
            CommandAction::Pause,
        ),
        item(
            "Simulação",
            "Avançar um scan (Passo)",
            "F10",
            "step ciclo scan passo",
            CommandAction::Step,
        ),
        item(
            "Simulação",
            "Parar CLP (STOP)",
            "F6",
            "stop parar desligar",
            CommandAction::Stop,
        ),
        item(
            "Simulação",
            "Reproduzir cenário da aula",
            "",
            "demo cenario eventos reproduzir",
            CommandAction::PlayScenario,
        ),
        item(
            "Simulação",
            "Partida a quente",
            "",
            "warm restart reiniciar quente retencao",
            CommandAction::WarmRestart,
        ),
        item(
            "Simulação",
            "Partida a frio",
            "",
            "cold restart reiniciar frio zerar",
            CommandAction::ColdRestart,
        ),
        item(
            "Simulação",
            "Alternar modo exercício",
            "",
            "exercicio pratica branco",
            CommandAction::ToggleExercise,
        ),
        item(
            "Simulação",
            "Verificar solução do exercício",
            "",
            "verify verificar testar notas",
            CommandAction::VerifyExercise,
        ),
        item(
            "Aulas",
            "Abrir trilha de aulas e estrelas",
            "",
            "trilha estrelas progresso aulas",
            CommandAction::OpenTrail,
        ),
        item(
            "Aulas",
            "Abrir modo caça-falhas",
            "",
            "caca falhas diagnostico desafio",
            CommandAction::OpenFaultHunt,
        ),
        item(
            "Edição",
            "Inserir contato NA",
            "I",
            "no contato aberto inserir",
            CommandAction::InsertOp("NO"),
        ),
        item(
            "Edição",
            "Inserir contato NF",
            "N",
            "nc contato fechado negado",
            CommandAction::InsertOp("NC"),
        ),
        item(
            "Edição",
            "Inserir bobina",
            "O",
            "coil saida bobina",
            CommandAction::InsertOp("COIL"),
        ),
        item(
            "Edição",
            "Inserir temporizador TON",
            "T",
            "timer ton temporizador atraso",
            CommandAction::InsertOp("TON"),
        ),
        item(
            "Edição",
            "Inserir contador CTU",
            "",
            "counter ctu contador",
            CommandAction::InsertOp("CTU"),
        ),
        item(
            "Edição",
            "Criar ramo paralelo (selo)",
            "B",
            "branch ramo paralelo selo",
            CommandAction::Branch,
        ),
        item(
            "Edição",
            "Adicionar nova rede",
            "Ctrl+Enter",
            "rung rede nova linha",
            CommandAction::AddRung,
        ),
        item(
            "Edição",
            "Desfazer última alteração",
            "Ctrl+Z",
            "undo desfazer",
            CommandAction::Undo,
        ),
        item(
            "Edição",
            "Refazer alteração",
            "Ctrl+Y",
            "redo refazer",
            CommandAction::Redo,
        ),
        item(
            "Visão",
            "Abrir aba Ladder",
            "",
            "ladder grade diagrama",
            CommandAction::Page(Page::Ladder),
        ),
        item(
            "Visão",
            "Abrir aba Texto (.ld)",
            "",
            "texto codigo ld",
            CommandAction::Page(Page::Text),
        ),
        item(
            "Visão",
            "Abrir aba Símbolos e fiação",
            "",
            "simbolos tags fiacao perfil",
            CommandAction::Page(Page::Symbols),
        ),
        item(
            "Visão",
            "Mostrar ou ocultar painel da planta",
            "",
            "planta processo lateral",
            CommandAction::TogglePlant,
        ),
        item(
            "Visão",
            "Painel lateral: Planta",
            "",
            "planta animacao",
            CommandAction::Panel(Pane::Plant),
        ),
        item(
            "Visão",
            "Painel lateral: Entradas e saídas (E/S)",
            "",
            "io entradas saidas forcar",
            CommandAction::Panel(Pane::Io),
        ),
        item(
            "Visão",
            "Painel lateral: Injeção de falhas",
            "",
            "falhas defeito cabo energia",
            CommandAction::Panel(Pane::Faults),
        ),
        item(
            "Visão",
            "Painel lateral: Tags",
            "",
            "tags simbolos tabela variaveis endereco inicial comentario",
            CommandAction::Panel(Pane::Tags),
        ),
        item(
            "Visão",
            "Painel lateral: Propriedades do elemento",
            "",
            "propriedades elemento operando preset comentario editar",
            CommandAction::Panel(Pane::Properties),
        ),
        item(
            "Visão",
            "Monitor: Tendências",
            "",
            "grafico tendencias analogico",
            CommandAction::Panel(Pane::Trend),
        ),
        item(
            "Visão",
            "Monitor: Diagrama de bits",
            "",
            "bits onda digital tempo",
            CommandAction::Panel(Pane::Bits),
        ),
        item(
            "Visão",
            "Monitor: Observação e força",
            "",
            "watch force observacao forca",
            CommandAction::Panel(Pane::Watch),
        ),
        item(
            "Visão",
            "Monitor: Eventos",
            "",
            "log eventos historico",
            CommandAction::Panel(Pane::Events),
        ),
        item(
            "Visão",
            "Monitor: Exercício",
            "",
            "exercicio verificacao",
            CommandAction::Panel(Pane::Exercise),
        ),
        item(
            "Visão",
            "Painel: Referência cruzada",
            "",
            "referencia cruzada xref enderecos leitura escrita degrau uso",
            CommandAction::Panel(Pane::Xref),
        ),
        item(
            "Visão",
            "Restaurar layout padrão dos painéis",
            "",
            "layout paineis restaurar padrao resetar docas",
            CommandAction::RestoreLayout,
        ),
        item(
            "Visão",
            "Alternar tema claro / escuro",
            "",
            "tema escuro claro dark light aparencia",
            CommandAction::ToggleTheme,
        ),
        item(
            "Visão",
            "Mostrar atalhos da bancada",
            "F1",
            "ajuda atalhos teclado",
            CommandAction::Shortcuts,
        ),
        item(
            "Arquivo",
            "Novo projeto…",
            "Ctrl+N",
            "criar programa vazio painel livre planta",
            CommandAction::NewProject,
        ),
        item(
            "Arquivo",
            "Abrir projeto ou cenário…",
            "Ctrl+O",
            "abrir arquivo ron toml",
            CommandAction::Open,
        ),
        item(
            "Arquivo",
            "Salvar projeto",
            "Ctrl+S",
            "salvar gravar",
            CommandAction::Save(false),
        ),
        item(
            "Arquivo",
            "Salvar projeto como…",
            "Ctrl+Shift+S",
            "salvar como exportar",
            CommandAction::Save(true),
        ),
    ];

    for lesson in LESSONS {
        let name = clp_scenario::Scenario::parse(lesson.scenario)
            .map_or_else(|_| lesson.id.to_string(), |s| s.name);
        items.push(CommandItem {
            category: "Aula",
            title: format!("Abrir aula: {name}"),
            shortcut: "",
            keywords: format!("aula cenario {} {}", lesson.id, name.to_lowercase()),
            action: CommandAction::Lesson(lesson.id),
        });
    }

    for &(id, _) in BUILTINS {
        if let Ok(profile) = Profile::builtin(id) {
            items.push(CommandItem {
                category: "Perfil",
                title: format!("Converter perfil: {}", profile.name),
                shortcut: "",
                keywords: format!("perfil clp {} {}", id, profile.name.to_lowercase()),
                action: CommandAction::Profile(id),
            });
        }
    }

    items
}

/// Show the profile mnemonic in instruction commands and let search match it.
pub(super) fn apply_profile_mnemonics(items: &mut [CommandItem], profile: &Profile) {
    for item in items {
        if let CommandAction::InsertOp(op) = item.action {
            let mnemonic = clp_ladder::op_mnemonic(profile, op);
            if mnemonic != op {
                item.title = format!("{} ({})", item.title, mnemonic);
                item.keywords.push(' ');
                item.keywords.push_str(&mnemonic.to_lowercase());
            }
        }
    }
}

fn item(
    category: &'static str,
    title: &str,
    shortcut: &'static str,
    keywords: &str,
    action: CommandAction,
) -> CommandItem {
    CommandItem {
        category,
        title: title.to_owned(),
        shortcut,
        keywords: keywords.to_owned(),
        action,
    }
}

pub(super) fn filter_commands<'a>(items: &'a [CommandItem], query: &str) -> Vec<&'a CommandItem> {
    let terms: Vec<String> = query
        .split_whitespace()
        .map(str::to_lowercase)
        .filter(|s| !s.is_empty())
        .collect();
    if terms.is_empty() {
        return items.iter().collect();
    }
    items
        .iter()
        .filter(|item| {
            let haystack = format!(
                "{} {} {}",
                item.category.to_lowercase(),
                item.title.to_lowercase(),
                item.keywords
            );
            terms.iter().all(|t| haystack.contains(t))
        })
        .collect()
}

impl Workbench {
    pub(super) fn open_command_palette(&mut self) {
        self.command_palette = true;
        self.command_query.clear();
        self.command_index = 0;
        self.command_focus = true;
    }

    pub(super) fn command_palette_ui(&mut self, ctx: &egui::Context) {
        if !self.command_palette {
            return;
        }
        let mut items = all_commands();
        apply_profile_mnemonics(&mut items, &self.editor.project.profile);
        if self.is_free_project() {
            items.retain(|item| {
                !matches!(
                    item.action,
                    CommandAction::PlayScenario
                        | CommandAction::ToggleExercise
                        | CommandAction::VerifyExercise
                )
            });
        }
        let mut chosen: Option<CommandAction> = None;
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("command-palette")).show(ctx, |ui| {
            let p = palette(ui);
            ui.set_width(470.0);
            ui.horizontal(|ui| {
                ui.label(label("Paleta de comandos", 15.0, p.ink));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new("↑↓ navegar · Enter executar · Esc fechar")
                            .size(11.5)
                            .color(p.sub),
                    );
                });
            });
            let field = ui.add(
                TextEdit::singleline(&mut self.command_query)
                    .hint_text("Digite um comando, aula ou perfil…")
                    .desired_width(ui.available_width()),
            );
            if self.command_focus {
                field.request_focus();
                self.command_focus = false;
            }
            if field.changed() {
                self.command_index = 0;
            }
            let filtered = filter_commands(&items, &self.command_query);
            if filtered.is_empty() {
                self.command_index = 0;
            } else if self.command_index >= filtered.len() {
                self.command_index = filtered.len() - 1;
            }
            if !filtered.is_empty() {
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowDown)) {
                    self.command_index = (self.command_index + 1) % filtered.len();
                }
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowUp)) {
                    self.command_index = (self.command_index + filtered.len() - 1) % filtered.len();
                }
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter)) {
                    chosen = Some(filtered[self.command_index].action.clone());
                }
            }
            ui.separator();
            if filtered.is_empty() {
                ui.label(RichText::new("Nenhum comando encontrado.").color(p.sub));
            } else {
                ScrollArea::vertical()
                    .id_salt("command-palette-list")
                    .max_height(310.0)
                    .show(ui, |ui| {
                        for (idx, cmd) in filtered.iter().enumerate() {
                            let selected = idx == self.command_index;
                            let row = Frame::NONE
                                .fill(if selected {
                                    p.rung_selected
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .corner_radius(4)
                                .inner_margin(Margin::symmetric(8, 5))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(cmd.category)
                                                .size(11.5)
                                                .color(if selected { p.blue } else { p.sub }),
                                        );
                                        ui.label(RichText::new(&cmd.title).size(14.0).color(p.ink));
                                        if !cmd.shortcut.is_empty() {
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new(cmd.shortcut)
                                                            .monospace()
                                                            .size(11.5)
                                                            .color(p.sub),
                                                    );
                                                },
                                            );
                                        }
                                    });
                                })
                                .response
                                .interact(egui::Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if selected {
                                row.scroll_to_me(None);
                            }
                            if row.hovered() {
                                self.command_index = idx;
                            }
                            if row.clicked() {
                                chosen = Some(cmd.action.clone());
                            }
                        }
                    });
            }
        });

        if modal.should_close() {
            close = true;
        }
        if let Some(action) = chosen {
            self.command_palette = false;
            self.execute_command(ctx, action);
        } else if close {
            self.command_palette = false;
        }
    }

    pub(super) fn execute_command(&mut self, ctx: &egui::Context, action: CommandAction) {
        match action {
            CommandAction::Run => self.mode(Mode::Run),
            CommandAction::Pause => self.pause(),
            CommandAction::Step => self.step(),
            CommandAction::Stop => self.mode(Mode::Stop),
            CommandAction::WarmRestart | CommandAction::ColdRestart => {
                let cold = matches!(action, CommandAction::ColdRestart);
                let title = if cold {
                    "Partida a frio"
                } else {
                    "Partida a quente"
                };
                self.restart_plc(cold, title);
            }
            CommandAction::PlayScenario => self.play_lesson(),
            CommandAction::ToggleExercise => self.exercise_toggle(),
            CommandAction::VerifyExercise => {
                self.verify_exercise();
            }
            CommandAction::OpenTrail => {
                self.show_trail = true;
            }
            CommandAction::OpenFaultHunt => {
                self.reveal(Pane::Exercise);
                self.exercise_subtab = ExerciseTab::Hunt;
            }
            CommandAction::InsertOp(op) => {
                if !self.commit_text() {
                    return;
                }
                self.page = Page::Ladder;
                self.source = formatted_program(&self.editor.project);
                self.new_block(op);
            }
            CommandAction::Branch => {
                if !self.commit_text() {
                    return;
                }
                self.page = Page::Ladder;
                self.editor.branch();
                self.source = formatted_program(&self.editor.project);
            }
            CommandAction::AddRung => {
                if !self.commit_text() {
                    return;
                }
                self.page = Page::Ladder;
                self.editor.add_rung();
                self.source = formatted_program(&self.editor.project);
            }
            CommandAction::Undo => {
                if !self.commit_text() {
                    return;
                }
                self.page = Page::Ladder;
                self.editor.history(true);
                self.source = formatted_program(&self.editor.project);
            }
            CommandAction::Redo => {
                if !self.commit_text() {
                    return;
                }
                self.page = Page::Ladder;
                self.editor.history(false);
                self.source = formatted_program(&self.editor.project);
            }
            CommandAction::Page(page) => {
                if self.page != page && self.commit_text() {
                    self.page = page;
                    self.source = formatted_program(&self.editor.project);
                    self.wiring_edit = self.editor.project.wiring.clone();
                }
            }
            CommandAction::Panel(pane) => self.reveal(pane),
            CommandAction::TogglePlant => self.toggle_panel(Pane::Plant),
            CommandAction::RestoreLayout => self.restore_default_layout(),
            CommandAction::ToggleTheme => {
                let dark = ctx.theme() == egui::Theme::Dark;
                self.theme = if dark {
                    egui::ThemePreference::Light
                } else {
                    egui::ThemePreference::Dark
                };
                ctx.set_theme(self.theme);
            }
            CommandAction::NewProject => self.new_project(),
            CommandAction::Open => {
                self.selection = Some(platform::select(platform::Kind::Project, ctx));
            }
            CommandAction::Save(choose_path) => self.save(choose_path),
            CommandAction::Shortcuts => self.show_shortcuts = true,
            CommandAction::Lesson(id) => {
                if let Some(lesson) = LESSONS.iter().find(|l| l.id == id)
                    && let Some(project) = self.record_result(lesson.project())
                {
                    self.request_open(project, None);
                }
            }
            CommandAction::Profile(id) => {
                if let Some(profile) = self.record_result(Profile::builtin(id)) {
                    self.change_profile(profile);
                }
            }
        }
    }
}
