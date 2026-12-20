//! The eight menus of the top bar, the help text of every toolbar button and the help-card hook.
use super::palette::{CommandAction, EditCmd};
use super::*;

/// Every button of the toolbar. Each one has a tooltip text and a topic for its help card.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Tool {
    New,
    Open,
    Save,
    Undo,
    Redo,
    Run,
    Stop,
    Program,
    Pause,
    Resume,
    Step,
    Breakpoint,
    Phases,
    Speed,
    Clock,
    Theme,
    PlantZoom,
}

pub(super) const ALL_TOOLS: [Tool; 17] = [
    Tool::New,
    Tool::Open,
    Tool::Save,
    Tool::Undo,
    Tool::Redo,
    Tool::Run,
    Tool::Stop,
    Tool::Program,
    Tool::Pause,
    Tool::Resume,
    Tool::Step,
    Tool::Breakpoint,
    Tool::Phases,
    Tool::Speed,
    Tool::Clock,
    Tool::Theme,
    Tool::PlantZoom,
];

/// What a toolbar button says about itself.
#[derive(Clone, Copy)]
pub(super) struct ToolHelp {
    /// Short label drawn next to the icon; hidden when the bar is compact.
    pub label: &'static str,
    /// Full name shown at the top of the tooltip.
    pub name: &'static str,
    /// One sentence about what the button does.
    pub what: &'static str,
    pub shortcut: &'static str,
    /// Identifier of the help card of this feature (see `open_help_card`).
    #[allow(dead_code)]
    pub topic: &'static str,
}

impl ToolHelp {
    /// The shortcut line of the tip and of the card: every button states it, even when absent.
    pub(super) fn shortcut_line(&self) -> String {
        if self.shortcut.is_empty() {
            "Atalho: sem atalho direto".to_owned()
        } else {
            format!("Atalho: {}", self.shortcut)
        }
    }
}

impl Tool {
    pub(super) fn help(self) -> ToolHelp {
        let (label, name, what, shortcut, topic) = match self {
            Self::New => (
                "Novo",
                "Novo projeto",
                "Cria um projeto novo, vazio ou com uma planta de exemplo.",
                "Ctrl+N",
                "projeto",
            ),
            Self::Open => (
                "Abrir",
                "Abrir projeto",
                "Abre um projeto ou cenário que você guardou antes.",
                "Ctrl+O",
                "projeto",
            ),
            Self::Save => (
                "Salvar",
                "Salvar projeto",
                "Guarda o projeto no arquivo; o asterisco no título avisa que há mudanças.",
                "Ctrl+S",
                "projeto",
            ),
            Self::Undo => (
                "Desfazer",
                "Desfazer",
                "Desfaz a última mudança no programa ou no layout dos painéis.",
                "Ctrl+Z",
                "historico",
            ),
            Self::Redo => (
                "Refazer",
                "Refazer",
                "Refaz a alteração que você acabou de desfazer.",
                "Ctrl+Y",
                "historico",
            ),
            Self::Run => (
                "RUN",
                "RUN, executar",
                "Coloca o CLP para rodar: ele lê as entradas, executa o programa e escreve as saídas, sem parar.",
                "F5",
                "run-stop",
            ),
            Self::Stop => (
                "STOP",
                "STOP, parar",
                "Para o programa e desliga as saídas, como tirar o CLP de serviço.",
                "F6",
                "run-stop",
            ),
            Self::Program => (
                "PROG",
                "PROG, editar",
                "Modo de edição: o programa não roda e você pode mudar o Ladder com calma.",
                "",
                "run-stop",
            ),
            Self::Pause => (
                "Pausar",
                "Pausar",
                "Congela a simulação sem sair do modo RUN, para você olhar com calma.",
                "Espaço",
                "pausa",
            ),
            Self::Resume => (
                "Retomar",
                "Retomar",
                "Continua a simulação do ponto em que ela parou.",
                "Espaço",
                "pausa",
            ),
            Self::Step => (
                "Passo",
                "Passo",
                "Executa um único scan, que é um ciclo completo do CLP, e para de novo.",
                "F10",
                "scan",
            ),
            Self::Breakpoint => (
                "Breakpoint",
                "Ponto de parada",
                "Marca a rede selecionada: a simulação pausa quando o CLP chega nela.",
                "F9",
                "breakpoint",
            ),
            Self::Phases => (
                "Fases",
                "Fases do scan",
                "Câmera lenta: mostra uma de cada vez as três fases do scan, ler entradas, executar redes e escrever saídas.",
                "Shift+F10 avança",
                "fases-do-scan",
            ),
            Self::Speed => (
                "Velocidade",
                "Velocidade",
                "Escolhe quão rápido o tempo virtual corre em relação ao relógio de verdade.",
                "",
                "velocidade",
            ),
            Self::Clock => (
                "Tempo",
                "Tempo virtual",
                "Mostra quanto tempo simulado já passou, em minutos e segundos.",
                "",
                "tempo-virtual",
            ),
            Self::Theme => (
                "Tema",
                "Tema claro, escuro ou alto contraste",
                "Alterna entre claro, escuro e alto contraste; no menu também há Seguir o sistema.",
                "",
                "tema",
            ),
            Self::PlantZoom => (
                "Planta",
                "Planta ampliada",
                "Abre a planta numa janela maior, com zoom e o nome de cada sensor e atuador.",
                "",
                "planta",
            ),
        };
        ToolHelp {
            label,
            name,
            what,
            shortcut,
            topic,
        }
    }

    pub(super) fn from_topic(topic: &str) -> Option<Self> {
        ALL_TOOLS.into_iter().find(|t| t.help().topic == topic)
    }
}

/// A menu entry that closes the menu when clicked.
fn menu_item(
    ui: &mut Ui,
    enabled: bool,
    title: &str,
    shortcut: &str,
    hint: Option<&'static str>,
) -> bool {
    let mut button = egui::Button::new(title);
    if !shortcut.is_empty() {
        button = button.shortcut_text(shortcut);
    }
    let response = ui.add_enabled(enabled, button);
    let response = match (enabled, hint) {
        (false, Some(hint)) => response.on_disabled_hover_text(hint),
        _ => response,
    };
    let clicked = response.clicked();
    if clicked {
        ui.close();
    }
    clicked
}

impl Workbench {
    /// Hook for the help cards. A click on "?" or F1 over a feature opens the real feature card.
    #[allow(dead_code)]
    pub(super) fn open_help_card(&mut self, topic: &'static str) {
        if let Some(id) = cards_view::feature_for_topic(topic) {
            self.open_feature_card(id, 0.0);
        }
    }

    /// Opens the card of one exact toolbar button (buttons such as Salvar and Novo share a topic).
    pub(super) fn open_tool_card(&mut self, tool: Tool) {
        let id = cards_view::feature_for_tool(tool);
        self.open_feature_card(id, 0.0);
    }

    /// Runs `action` as if it had been chosen in the command palette.
    fn command(
        &mut self,
        ui: &mut Ui,
        enabled: bool,
        title: &str,
        shortcut: &str,
        action: CommandAction,
    ) {
        self.command_with_hint(ui, enabled, title, shortcut, None, action);
    }

    /// Like `command`, showing why a disabled entry cannot run right now.
    fn command_with_hint(
        &mut self,
        ui: &mut Ui,
        enabled: bool,
        title: &str,
        shortcut: &str,
        hint: Option<&'static str>,
        action: CommandAction,
    ) {
        if menu_item(ui, enabled, title, shortcut, hint) {
            self.execute_command(&ui.ctx().clone(), action);
        }
    }

    pub(super) fn menu_bar(&mut self, ui: &mut Ui) {
        let arquivo = ui.menu_button("Arquivo", |ui| self.file_menu(ui));
        let editar = ui.menu_button("Editar", |ui| self.edit_menu(ui));
        let exibir = ui.menu_button("Exibir", |ui| self.view_menu(ui));
        let projeto = ui.menu_button("Projeto", |ui| self.project_menu(ui));
        let simulacao = ui.menu_button("Simulação", |ui| self.simulation_menu(ui));
        let depurar = ui.menu_button("Depurar", |ui| self.debug_menu(ui));
        let aprender = ui.menu_button("Aprender", |ui| self.learn_menu(ui));
        let ajuda = ui.menu_button("Ajuda", |ui| self.help_menu(ui));
        for (label, response) in [
            ("Arquivo", arquivo.response),
            ("Editar", editar.response),
            ("Exibir", exibir.response),
            ("Projeto", projeto.response),
            ("Simulação", simulacao.response),
            ("Depurar", depurar.response),
            ("Aprender", aprender.response),
            ("Ajuda", ajuda.response),
        ] {
            self.feature_rects.insert(label.to_owned(), response.rect);
        }
    }

    fn file_menu(&mut self, ui: &mut Ui) {
        self.command(
            ui,
            true,
            "Novo projeto…",
            "Ctrl+N",
            CommandAction::NewProject,
        );
        self.command(
            ui,
            true,
            platform::OPEN_LABEL,
            "Ctrl+O",
            CommandAction::Open,
        );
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
                    if self.uses_native_settings() {
                        platform::clear_recent();
                    }
                    ui.close();
                }
            });
        }
        ui.separator();
        let save_label = if platform::DOWNLOADS {
            "Baixar projeto .clpsim"
        } else {
            "Salvar projeto"
        };
        self.command(ui, true, save_label, "Ctrl+S", CommandAction::Save(false));
        if !platform::DOWNLOADS {
            self.command(
                ui,
                true,
                "Salvar como…",
                "Ctrl+Shift+S",
                CommandAction::Save(true),
            );
        }
        ui.separator();
        self.command(
            ui,
            true,
            "Importar programa .ld…",
            "",
            CommandAction::ImportLadder,
        );
        ui.menu_button("Exportar", |ui| {
            self.command(ui, true, "Programa .ld…", "", CommandAction::ExportLadder);
            self.command(ui, true, "PLCopen XML…", "", CommandAction::ExportXml);
            self.command(ui, true, "Trace CSV…", "", CommandAction::ExportTrace);
            #[cfg(not(target_arch = "wasm32"))]
            self.command(
                ui,
                true,
                "GIF do experimento (até 6 s)…",
                "",
                CommandAction::ShareGif,
            );
        });
    }

    fn edit_menu(&mut self, ui: &mut Ui) {
        let (can_undo, can_redo) = self.history_availability();
        let undo_hint = (!can_undo)
            .then(|| self.history_block_reason(true))
            .flatten();
        let redo_hint = (!can_redo)
            .then(|| self.history_block_reason(false))
            .flatten();
        self.command_with_hint(
            ui,
            can_undo,
            "Desfazer",
            "Ctrl+Z",
            undo_hint,
            CommandAction::Undo,
        );
        self.command_with_hint(
            ui,
            can_redo,
            "Refazer",
            "Ctrl+Y",
            redo_hint,
            CommandAction::Redo,
        );
        ui.separator();
        self.command(ui, true, "Buscar…", "Ctrl+F", CommandAction::Search);
        ui.separator();
        let in_branch = !self.editor.selected.path.is_empty();
        ui.menu_button("Elemento", |ui| {
            for cmd in [
                EditCmd::Insert,
                EditCmd::EditElement,
                EditCmd::Properties,
                EditCmd::CopyElement,
                EditCmd::PasteElement,
                EditCmd::RemoveElement,
                EditCmd::MoveLeft,
                EditCmd::MoveRight,
            ] {
                let (_, title, shortcut, _) = cmd.info();
                self.command(ui, true, title, shortcut, CommandAction::Edit(cmd));
            }
        });
        let selected_parallel = matches!(
            self.editor.selected.element(&self.editor.project.program),
            Some(Element::Parallel(_))
        );
        let can_paste_branch = matches!(self.clipboard, Some(Clip::Branch(_)));
        ui.menu_button("Ramo", |ui| {
            self.command(ui, true, "Novo ramo paralelo", "B", CommandAction::Branch);
            for cmd in [
                EditCmd::SelectJunction,
                EditCmd::BranchUp,
                EditCmd::BranchDown,
                EditCmd::CopyBranch,
                EditCmd::RemoveBranch,
            ] {
                let (_, title, shortcut, _) = cmd.info();
                self.command(ui, in_branch, title, shortcut, CommandAction::Edit(cmd));
            }
            let (_, title, shortcut, _) = EditCmd::PasteBranch.info();
            self.command(
                ui,
                can_paste_branch && (in_branch || selected_parallel),
                title,
                shortcut,
                CommandAction::Edit(EditCmd::PasteBranch),
            );
        });
        let can_paste_rung = matches!(self.clipboard, Some(Clip::Rung(_)));
        ui.menu_button("Rede", |ui| {
            self.command(ui, true, "Nova rede", "Ctrl+Enter", CommandAction::AddRung);
            for cmd in [
                EditCmd::EditComment,
                EditCmd::RungUp,
                EditCmd::RungDown,
                EditCmd::CopyRung,
                EditCmd::CutRung,
                EditCmd::DuplicateRung,
                EditCmd::RemoveRung,
            ] {
                let (_, title, shortcut, _) = cmd.info();
                self.command(ui, true, title, shortcut, CommandAction::Edit(cmd));
            }
            let (_, title, shortcut, _) = EditCmd::PasteRung.info();
            self.command(
                ui,
                can_paste_rung,
                title,
                shortcut,
                CommandAction::Edit(EditCmd::PasteRung),
            );
        });
    }

    fn view_menu(&mut self, ui: &mut Ui) {
        self.command(
            ui,
            true,
            "Editor Ladder",
            "",
            CommandAction::Page(Page::Ladder),
        );
        self.command(
            ui,
            true,
            "Editor Texto (.ld)",
            "",
            CommandAction::Page(Page::Text),
        );
        self.command(
            ui,
            true,
            "Editor Texto Estruturado (ST)",
            "",
            CommandAction::Page(Page::St),
        );
        ui.separator();
        let mut map = self.show_minimap;
        if ui.checkbox(&mut map, "Minimapa").changed() {
            self.show_minimap = map;
        }
        ui.menu_button("Zoom do Ladder", |ui| {
            self.command(ui, true, "Ampliar", "", CommandAction::ZoomIn);
            self.command(ui, true, "Reduzir", "", CommandAction::ZoomOut);
            self.command(ui, true, "100%", "", CommandAction::ZoomReset);
        });
        self.command(ui, true, "Planta ampliada", "", CommandAction::PlantZoom);
        ui.separator();
        ui.menu_button("Painéis", |ui| self.panels_menu(ui));
        ui.separator();
        ui.menu_button("Modo da interface", |ui| {
            for mode in Experience::ALL {
                let selected = self.look.experience == mode;
                if ui
                    .selectable_label(selected, mode.name())
                    .on_hover_text(mode.summary())
                    .clicked()
                {
                    self.set_experience(mode);
                    ui.close();
                }
            }
        });
        ui.menu_button("Tema", |ui| {
            let mut selected = self.theme;
            for theme in AppTheme::ALL {
                ui.selectable_value(&mut selected, theme, theme.label());
            }
            if selected != self.theme {
                self.set_theme(&ui.ctx().clone(), selected);
                ui.close();
            }
        });
    }

    fn project_menu(&mut self, ui: &mut Ui) {
        ui.menu_button("Perfil do CLP", |ui| self.profile_menu(ui));
        ui.separator();
        self.command(ui, true, "Validar e compilar", "", CommandAction::Validate);
        self.command(ui, true, "Fiação da planta…", "", CommandAction::Wiring);
        self.command(ui, true, "Renomear tag…", "", CommandAction::RenameTag);
        ui.separator();
        let toggle = if self.online {
            "Ficar offline"
        } else {
            "Ficar online"
        };
        self.command(ui, true, toggle, "", CommandAction::ToggleOnline);
        self.command(
            ui,
            true,
            "Online/offline e comparação…",
            "",
            CommandAction::OpenOnline,
        );
        self.command(
            ui,
            true,
            "Hardware e rack…",
            "",
            CommandAction::OpenHardware,
        );
        self.command(
            ui,
            true,
            "Receitas de parâmetros…",
            "",
            CommandAction::OpenRecipes,
        );
        self.command(
            ui,
            true,
            "Gerenciar tags e UDTs",
            "Ctrl+3",
            CommandAction::Panel(Pane::Tags),
        );
    }

    /// Profiles of the built-in CLPs plus loading one from a TOML file.
    pub(super) fn profile_menu(&mut self, ui: &mut Ui) {
        let current = self.editor.project.profile.name.clone();
        for &(id, _) in BUILTINS {
            if let Ok(profile) = Profile::builtin(id) {
                let selected = profile.name == current;
                if ui.selectable_label(selected, &profile.name).clicked() {
                    if !selected {
                        self.change_profile(profile);
                    }
                    ui.close();
                }
            }
        }
        ui.separator();
        self.command(
            ui,
            true,
            "Carregar perfil TOML…",
            "",
            CommandAction::LoadProfile,
        );
    }

    fn simulation_menu(&mut self, ui: &mut Ui) {
        self.command(ui, true, "Modo RUN", "F5", CommandAction::Run);
        self.command(ui, true, "Modo STOP", "F6", CommandAction::Stop);
        self.command(ui, true, "Modo PROGRAM", "", CommandAction::Program);
        ui.separator();
        let running = self.sim.plc.mode() == Mode::Run;
        let title = if running && self.sim.plc.paused() {
            "Retomar"
        } else {
            "Pausar"
        };
        self.command(ui, running, title, "Espaço", CommandAction::PauseResume);
        ui.menu_button("Velocidade", |ui| {
            for speed in [Speed::Slow, Speed::Normal, Speed::Fast, Speed::Max] {
                let selected = self.speed == speed;
                if ui
                    .selectable_label(selected, toolbar::speed_name(speed))
                    .clicked()
                {
                    self.set_speed(speed);
                    ui.close();
                }
            }
        });
        ui.separator();
        self.command(ui, true, "Partida a quente", "", CommandAction::WarmRestart);
        self.command(ui, true, "Partida a frio", "", CommandAction::ColdRestart);
        ui.separator();
        if !self.is_free_project() {
            self.command(
                ui,
                true,
                "Reproduzir cenário",
                "",
                CommandAction::PlayScenario,
            );
        }
        self.command(
            ui,
            true,
            "Retirar todas as falhas",
            "",
            CommandAction::ClearFaults,
        );
    }

    fn debug_menu(&mut self, ui: &mut Ui) {
        self.command(
            ui,
            true,
            "Avançar um scan (Passo)",
            "F10",
            CommandAction::Step,
        );
        let can_step = self.sim.plc.can_debug_step();
        let hint = "Pause num ponto de parada ou numa fase para dar o passo";
        self.command_with_hint(
            ui,
            can_step,
            "Entrar na rotina",
            "F11",
            Some(hint),
            CommandAction::StepInto,
        );
        self.command_with_hint(
            ui,
            can_step,
            "Pular chamada",
            "Ctrl+F10",
            Some(hint),
            CommandAction::StepOver,
        );
        self.command_with_hint(
            ui,
            can_step,
            "Sair da rotina",
            "Shift+F11",
            Some(hint),
            CommandAction::StepOut,
        );
        ui.separator();
        self.command(
            ui,
            true,
            "Alternar ponto de parada",
            "F9",
            CommandAction::ToggleBreakpoint,
        );
        ui.separator();
        let mut slow = self.slow_scan;
        if ui
            .checkbox(&mut slow, "Scan em câmera lenta (Fases)")
            .changed()
        {
            self.toggle_slow_scan();
            ui.close();
        }
        self.command(
            ui,
            true,
            "Avançar fase",
            "Shift+F10",
            CommandAction::AdvancePhase,
        );
        self.command(ui, true, "Auto fases", "", CommandAction::AutoPhases);
        ui.separator();
        self.command(
            ui,
            self.has_force_entries(),
            "Liberar todas as forças",
            "",
            CommandAction::ReleaseForces,
        );
        self.command(
            ui,
            self.inspected_snapshot().is_some(),
            "Voltar ao presente",
            "Esc",
            CommandAction::BackToPresent,
        );
        ui.separator();
        self.command(
            ui,
            true,
            "Diagnósticos",
            "Ctrl+8",
            CommandAction::Diagnostics,
        );
        self.command(ui, true, "Alarmes", "", CommandAction::Panel(Pane::Alarms));
        self.command(
            ui,
            true,
            "Pilha de chamadas",
            "",
            CommandAction::Panel(Pane::CallStack),
        );
        self.command(
            ui,
            true,
            "Referência cruzada",
            "",
            CommandAction::Panel(Pane::Xref),
        );
    }

    fn learn_menu(&mut self, ui: &mut Ui) {
        self.command(
            ui,
            true,
            "Tela de aulas",
            "",
            CommandAction::OpenLessonScreen,
        );
        self.command(ui, true, "Trilha de aulas", "", CommandAction::OpenTrail);
        self.command(
            ui,
            true,
            "Tours guiados (30–60 s)",
            "",
            CommandAction::OpenLearn(tutorial::TrailTab::Tours),
        );
        self.command(
            ui,
            true,
            "Mini-aulas (15 plantas)",
            "",
            CommandAction::OpenLearn(tutorial::TrailTab::MiniLessons),
        );
        self.command(
            ui,
            true,
            "Mini-aula desta planta",
            "",
            CommandAction::StartCurrentMiniLesson,
        );
        ui.menu_button("Aulas", |ui| {
            for lesson in LESSONS {
                let name = clp_scenario::Scenario::parse(lesson.scenario)
                    .map_or_else(|_| lesson.id.to_string(), |s| s.name);
                let stars = self.progress.stars.get(lesson.id).copied().unwrap_or(0);
                let text = if stars > 0 {
                    format!("{name}  {}", trail::star_glyphs(stars))
                } else {
                    name
                };
                if ui.button(text).clicked() {
                    self.execute_command(&ui.ctx().clone(), CommandAction::Lesson(lesson.id));
                    ui.close();
                }
            }
        });
        ui.separator();
        if !self.is_free_project() {
            self.command(
                ui,
                true,
                "Modo exercício (programa em branco)",
                "",
                CommandAction::ToggleExercise,
            );
            self.command(
                ui,
                true,
                "Verificar solução",
                "",
                CommandAction::VerifyExercise,
            );
            ui.separator();
        }
        self.command(
            ui,
            true,
            "Cenário (eventos e verificações)",
            "",
            CommandAction::OpenScenarioEditor,
        );
        ui.separator();
        self.command(ui, true, "Desafios", "", CommandAction::Challenges);
        self.command(ui, true, "Caça-falhas", "", CommandAction::OpenFaultHunt);
        ui.separator();
        self.command(ui, true, "Coleção de cartas", "", CommandAction::OpenCards);
        self.command(ui, true, "Tutorial interativo", "", CommandAction::Tutorial);
    }

    fn help_menu(&mut self, ui: &mut Ui) {
        if menu_item(ui, true, "Paleta de comandos…", "Ctrl+K", None) {
            self.open_command_palette();
        }
        self.command(
            ui,
            true,
            "Atalhos e instruções",
            "F1",
            CommandAction::Shortcuts,
        );
    }

    /// Addresses currently forced by the student.
    pub(super) fn forced_count(&self) -> usize {
        self.sim.forced_count()
    }
}
