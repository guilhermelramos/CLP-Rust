use super::*;

#[derive(Clone, PartialEq, Eq)]
pub(super) enum CommandAction {
    Run,
    Pause,
    Step,
    StepInto,
    StepOver,
    StepOut,
    Stop,
    WarmRestart,
    ColdRestart,
    PlayScenario,
    ToggleExercise,
    VerifyExercise,
    OpenTrail,
    OpenLessonScreen,
    OpenLearn(tutorial::TrailTab),
    StartTour(String),
    StartCurrentMiniLesson,
    OpenFaultHunt,
    OpenScenarioEditor,
    ToggleOnline,
    OpenOnline,
    OpenRecipes,
    OpenHardware,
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
    OpenCards,
    Lesson(&'static str),
    Profile(&'static str),
    Program,
    PauseResume,
    SetSpeed(Speed),
    ToggleBreakpoint,
    TogglePhases,
    AdvancePhase,
    AutoPhases,
    BackToPresent,
    ReleaseForces,
    ClearFaults,
    Diagnostics,
    PlantZoom,
    Challenges,
    Search,
    ToggleMinimap,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    SetTheme(AppTheme),
    SetExperience(Experience),
    Validate,
    Wiring,
    NewTag,
    RenameTag,
    Tutorial,
    ImportLadder,
    ExportLadder,
    ExportXml,
    LoadProfile,
    ExportTrace,
    #[cfg(not(target_arch = "wasm32"))]
    ShareGif,
    Edit(EditCmd),
}

/// Editing commands that act on the selected element, branch or network.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum EditCmd {
    Insert,
    EditElement,
    Properties,
    CopyElement,
    PasteElement,
    RemoveElement,
    MoveLeft,
    MoveRight,
    SelectJunction,
    BranchUp,
    BranchDown,
    RemoveBranch,
    CopyBranch,
    PasteBranch,
    EditComment,
    RungUp,
    RungDown,
    RemoveRung,
    CopyRung,
    CutRung,
    PasteRung,
    DuplicateRung,
}

pub(super) const EDIT_COMMANDS: [EditCmd; 22] = [
    EditCmd::Insert,
    EditCmd::EditElement,
    EditCmd::Properties,
    EditCmd::CopyElement,
    EditCmd::PasteElement,
    EditCmd::RemoveElement,
    EditCmd::MoveLeft,
    EditCmd::MoveRight,
    EditCmd::SelectJunction,
    EditCmd::BranchUp,
    EditCmd::BranchDown,
    EditCmd::RemoveBranch,
    EditCmd::CopyBranch,
    EditCmd::PasteBranch,
    EditCmd::EditComment,
    EditCmd::RungUp,
    EditCmd::RungDown,
    EditCmd::RemoveRung,
    EditCmd::CopyRung,
    EditCmd::CutRung,
    EditCmd::PasteRung,
    EditCmd::DuplicateRung,
];

impl EditCmd {
    /// Menu group, title, shortcut and search words of each editing command.
    pub(super) fn info(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            Self::Insert => (
                "Elemento",
                "Inserir elemento…",
                "",
                "inserir elemento bloco instrução",
            ),
            Self::EditElement => (
                "Elemento",
                "Editar elemento",
                "Enter",
                "editar elemento operando",
            ),
            Self::Properties => (
                "Elemento",
                "Propriedades do elemento",
                "Ctrl+4",
                "propriedades elemento inspetor",
            ),
            Self::CopyElement => (
                "Elemento",
                "Copiar elemento",
                "",
                "copiar elemento contato bobina bloco area transferencia",
            ),
            Self::PasteElement => (
                "Elemento",
                "Colar elemento",
                "",
                "colar elemento contato bobina bloco area transferencia",
            ),
            Self::RemoveElement => (
                "Elemento",
                "Remover elemento",
                "Del",
                "remover apagar excluir elemento",
            ),
            Self::MoveLeft => (
                "Elemento",
                "Mover à esquerda",
                "Alt+←",
                "mover esquerda elemento",
            ),
            Self::MoveRight => (
                "Elemento",
                "Mover à direita",
                "Alt+→",
                "mover direita elemento",
            ),
            Self::SelectJunction => (
                "Ramo",
                "Selecionar junção",
                "",
                "selecionar juncao ramo pai",
            ),
            Self::BranchUp => ("Ramo", "Subir ramo", "Alt+Shift+↑", "subir ramo mover"),
            Self::BranchDown => ("Ramo", "Descer ramo", "Alt+Shift+↓", "descer ramo mover"),
            Self::RemoveBranch => (
                "Ramo",
                "Remover ramo",
                "Shift+Del",
                "remover apagar ramo paralelo",
            ),
            Self::CopyBranch => (
                "Ramo",
                "Copiar ramo",
                "",
                "copiar ramo paralelo selo area transferencia",
            ),
            Self::PasteBranch => (
                "Ramo",
                "Colar ramo",
                "",
                "colar ramo paralelo selo area transferencia",
            ),
            Self::EditComment => (
                "Rede",
                "Editar comentário da rede",
                "F2",
                "comentario rede anotacao",
            ),
            Self::RungUp => ("Rede", "Subir rede", "Alt+↑", "subir rede mover"),
            Self::RungDown => ("Rede", "Descer rede", "Alt+↓", "descer rede mover"),
            Self::RemoveRung => (
                "Rede",
                "Remover rede",
                "Ctrl+Del",
                "remover apagar rede linha",
            ),
            Self::CopyRung => (
                "Rede",
                "Copiar rede",
                "Ctrl+C",
                "copiar rede ladder area transferencia",
            ),
            Self::CutRung => (
                "Rede",
                "Recortar rede",
                "Ctrl+X",
                "recortar cortar mover rede ladder area transferencia",
            ),
            Self::PasteRung => (
                "Rede",
                "Colar rede",
                "Ctrl+V",
                "colar rede inserir abaixo comentario ladder area transferencia",
            ),
            Self::DuplicateRung => (
                "Rede",
                "Duplicar rede",
                "Ctrl+D",
                "duplicar copiar rede repetir",
            ),
        }
    }
}

pub(super) struct CommandItem {
    pub category: &'static str,
    pub title: String,
    pub shortcut: &'static str,
    pub keywords: String,
    pub action: CommandAction,
}

/// Commands shared by the palette and F1, without parsing lessons, profiles or tours.
pub(super) fn fixed_commands() -> Vec<CommandItem> {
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
            "Tela de aulas: Validar Solução e trilha",
            "",
            "aula tela trilha validar solucao cenarios teste f5 declarativa",
            CommandAction::OpenLessonScreen,
        ),
        item(
            "Aulas",
            "Abrir modo caça-falhas",
            "",
            "caca falhas diagnostico desafio",
            CommandAction::OpenFaultHunt,
        ),
        item(
            "Simulação",
            "Cenário: eventos e verificações",
            "",
            "cenario editor eventos assercoes verificacoes roteiro",
            CommandAction::OpenScenarioEditor,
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
            "Abrir aba Texto Estruturado (ST)",
            "",
            "st texto estruturado iec",
            CommandAction::Page(Page::St),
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
            "Paleta de instruções",
            "Ctrl+2",
            "paleta contatos bobinas bloco ramo",
            CommandAction::Panel(Pane::Instructions),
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
            "Monitor: Tabela de forçamentos",
            "",
            "forcamentos tabela global force forca ativo desativar habilitar motivo tempo liberar",
            CommandAction::Panel(Pane::Forces),
        ),
        item(
            "Visão",
            "Monitor: Alarmes",
            "",
            "alarmes alarme lista prioridade reconhecer ack historico eventos normalizado",
            CommandAction::Panel(Pane::Alarms),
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
            "Painel: Visão elétrica",
            "",
            "visao eletrica esquema painel comando forca botoeira contator sinaleiro diagrama rele",
            CommandAction::Panel(Pane::Electrical),
        ),
        item(
            "Visão",
            "Painel: Bornes 24 V",
            "",
            "bornes 24 v regua terminal borne fio rompido curto sensor travado contato nafn entrada saida",
            CommandAction::Panel(Pane::Terminals),
        ),
        item(
            "Visão",
            "Painel: Árvore de POUs",
            "",
            "pou arvore programa bloco funcao fb fc interface main chamadas instancias",
            CommandAction::Panel(Pane::Pous),
        ),
        item(
            "Visão",
            "Painel: Diagnóstico da CPU",
            "",
            "diagnostico cpu buffer eventos info aviso falha watchdog modo relogio virtual origem rede linha",
            CommandAction::Panel(Pane::CpuDiagnostics),
        ),
        item(
            "Visão",
            "Painel: Pilha de chamadas",
            "",
            "pilha chamada chamadas call stack quadros rotinas sub-rotina retorno breakpoint fases main fb pou",
            CommandAction::Panel(Pane::CallStack),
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
            "Alternar tema (claro / escuro / alto contraste)",
            "",
            "tema escuro claro dark light alto contraste aparencia",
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
            "Ajuda",
            "Abrir biblioteca de cartas",
            "",
            "cartas biblioteca instrucoes equipamentos simbolos diagrama tempo marcas",
            CommandAction::OpenCards,
        ),
        item(
            "Aprender",
            "Tours guiados (30–60 s)",
            "",
            "tour tutorial aprender guia inicio comecar",
            CommandAction::OpenLearn(tutorial::TrailTab::Tours),
        ),
        item(
            "Aprender",
            "Mini-aulas por planta (15 máquinas)",
            "",
            "mini aula planta sensores atuadores desafio aprender",
            CommandAction::OpenLearn(tutorial::TrailTab::MiniLessons),
        ),
        item(
            "Aprender",
            "Mini-aula desta planta",
            "",
            "mini aula atual explicar maquina sensores",
            CommandAction::StartCurrentMiniLesson,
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
            "abrir arquivo clpsim ron toml",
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
        item(
            "Simulação",
            "Modo PROGRAM (editar)",
            "",
            "program prog editar parar programa",
            CommandAction::Program,
        ),
        item(
            "Simulação",
            "Pausar ou retomar a simulação",
            "Espaço",
            "pause retomar continuar resume",
            CommandAction::PauseResume,
        ),
        item(
            "Simulação",
            "Velocidade 0,1×",
            "",
            "velocidade lenta devagar 0,1",
            CommandAction::SetSpeed(Speed::Slow),
        ),
        item(
            "Simulação",
            "Velocidade 1×",
            "",
            "velocidade normal tempo real 1x",
            CommandAction::SetSpeed(Speed::Normal),
        ),
        item(
            "Simulação",
            "Velocidade 10×",
            "",
            "velocidade rapida 10x",
            CommandAction::SetSpeed(Speed::Fast),
        ),
        item(
            "Simulação",
            "Velocidade máxima",
            "",
            "velocidade maxima max turbo",
            CommandAction::SetSpeed(Speed::Max),
        ),
        item(
            "Simulação",
            "Retirar todas as falhas",
            "",
            "falhas limpar remover defeitos planta",
            CommandAction::ClearFaults,
        ),
        item(
            "Depurar",
            "Entrar na rotina",
            "F11",
            "entrar step into rotina chamada subrotina pou pilha passo",
            CommandAction::StepInto,
        ),
        item(
            "Depurar",
            "Pular chamada",
            "Ctrl+F10",
            "pular step over chamada rotina subrotina pou passo",
            CommandAction::StepOver,
        ),
        item(
            "Depurar",
            "Sair da rotina",
            "Shift+F11",
            "sair step out rotina retorno chamador pilha passo",
            CommandAction::StepOut,
        ),
        item(
            "Depurar",
            "Alternar ponto de parada na rede selecionada",
            "F9",
            "breakpoint ponto parada depurar rede",
            CommandAction::ToggleBreakpoint,
        ),
        item(
            "Depurar",
            "Scan em câmera lenta (Fases)",
            "",
            "fases camera lenta scan ciclo leitura escrita",
            CommandAction::TogglePhases,
        ),
        item(
            "Depurar",
            "Avançar uma fase do scan",
            "Shift+F10",
            "fase avancar proxima scan",
            CommandAction::AdvancePhase,
        ),
        item(
            "Depurar",
            "Avançar fases automaticamente",
            "",
            "auto fases automatico camera lenta",
            CommandAction::AutoPhases,
        ),
        item(
            "Depurar",
            "Liberar todas as forças",
            "",
            "forcar forca liberar soltar force release",
            CommandAction::ReleaseForces,
        ),
        item(
            "Depurar",
            "Voltar ao presente (sair da inspeção)",
            "Esc",
            "presente inspecao viagem tempo voltar",
            CommandAction::BackToPresent,
        ),
        item(
            "Depurar",
            "Abrir diagnósticos (erros e avisos)",
            "Ctrl+8",
            "diagnosticos erros avisos problemas",
            CommandAction::Diagnostics,
        ),
        item(
            "Visão",
            "Ampliar a planta (janela maior)",
            "",
            "planta ampliar zoom janela rotulos",
            CommandAction::PlantZoom,
        ),
        item(
            "Visão",
            "Buscar tag ou endereço no Ladder",
            "Ctrl+F",
            "buscar procurar pesquisar tag endereco",
            CommandAction::Search,
        ),
        item(
            "Visão",
            "Mostrar ou ocultar o minimapa",
            "",
            "minimapa mapa ladder",
            CommandAction::ToggleMinimap,
        ),
        item(
            "Visão",
            "Ampliar o Ladder",
            "",
            "zoom ampliar ladder mais",
            CommandAction::ZoomIn,
        ),
        item(
            "Visão",
            "Reduzir o Ladder",
            "",
            "zoom reduzir ladder menos",
            CommandAction::ZoomOut,
        ),
        item(
            "Visão",
            "Zoom do Ladder em 100%",
            "",
            "zoom cem por cento restaurar ladder",
            CommandAction::ZoomReset,
        ),
        item(
            "Visão",
            "Modo Educativo",
            "",
            "modo educativo iniciante didatico interface ajuda",
            CommandAction::SetExperience(Experience::Educational),
        ),
        item(
            "Visão",
            "Modo Industrial",
            "",
            "modo industrial profissional interface compacto",
            CommandAction::SetExperience(Experience::Industrial),
        ),
        item(
            "Visão",
            "Tema claro",
            "",
            "tema claro light aparencia",
            CommandAction::SetTheme(AppTheme::Light),
        ),
        item(
            "Visão",
            "Tema escuro",
            "",
            "tema escuro dark aparencia",
            CommandAction::SetTheme(AppTheme::Dark),
        ),
        item(
            "Visão",
            "Tema alto contraste",
            "",
            "tema alto contraste acessibilidade contraste",
            CommandAction::SetTheme(AppTheme::HighContrast),
        ),
        item(
            "Visão",
            "Tema do sistema",
            "",
            "tema sistema automatico aparencia",
            CommandAction::SetTheme(AppTheme::System),
        ),
        item(
            "Projeto",
            "Validar e compilar",
            "",
            "validar compilar verificar programa",
            CommandAction::Validate,
        ),
        item(
            "Projeto",
            "Fiação da planta…",
            "",
            "fiacao planta ligar sensores atuadores enderecos",
            CommandAction::Wiring,
        ),
        item(
            "Projeto",
            "Nova tag",
            "",
            "criar adicionar nome simbolo variavel endereco",
            CommandAction::NewTag,
        ),
        item(
            "Projeto",
            "Renomear tag…",
            "",
            "renomear tag nome trocar simbolo variavel programa",
            CommandAction::RenameTag,
        ),
        item(
            "Projeto",
            "Alternar modo online/offline",
            "",
            "online offline conectar desconectar projeto clp download comparar",
            CommandAction::ToggleOnline,
        ),
        item(
            "Projeto",
            "Online/offline e comparação…",
            "",
            "online offline comparar comparacao diff clp baixar download carregar upload",
            CommandAction::OpenOnline,
        ),
        item(
            "Projeto",
            "Hardware e rack…",
            "",
            "hardware rack modulo modulo io entradas saidas analogicas filtro faixa backplane slots",
            CommandAction::OpenHardware,
        ),
        item(
            "Projeto",
            "Receitas de parâmetros…",
            "",
            "receita receitas parametros lote planta tags valores iniciais",
            CommandAction::OpenRecipes,
        ),
        item(
            "Projeto",
            "Carregar perfil TOML…",
            "",
            "perfil toml carregar importar clp",
            CommandAction::LoadProfile,
        ),
        item(
            "Aulas",
            "Abrir desafios",
            "",
            "desafios missoes tarefas",
            CommandAction::Challenges,
        ),
        item(
            "Aulas",
            "Iniciar tutorial interativo",
            "",
            "tutorial guia primeiros passos",
            CommandAction::Tutorial,
        ),
        item(
            "Arquivo",
            "Importar programa .ld…",
            "",
            "importar ld texto ladder",
            CommandAction::ImportLadder,
        ),
        item(
            "Arquivo",
            "Exportar programa .ld…",
            "",
            "exportar ld texto ladder",
            CommandAction::ExportLadder,
        ),
        item(
            "Arquivo",
            "Exportar PLCopen XML…",
            "",
            "exportar plcopen xml iec",
            CommandAction::ExportXml,
        ),
        item(
            "Arquivo",
            "Exportar trace CSV…",
            "",
            "exportar trace csv planilha",
            CommandAction::ExportTrace,
        ),
    ];

    #[cfg(not(target_arch = "wasm32"))]
    items.push(item(
        "Arquivo",
        "Compartilhar experimento (GIF, até 6 s)…",
        "",
        "gif compartilhar experimento animacao",
        CommandAction::ShareGif,
    ));
    for cmd in EDIT_COMMANDS {
        let (group, title, shortcut, keywords) = cmd.info();
        items.push(CommandItem {
            category: "Edição",
            title: format!("{group}: {title}"),
            shortcut,
            keywords: keywords.to_owned(),
            action: CommandAction::Edit(cmd),
        });
    }

    items
}

pub(super) fn all_commands() -> Vec<CommandItem> {
    let mut items = fixed_commands();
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

    for tour in Workbench::bundled_tours() {
        items.push(CommandItem {
            category: "Aprender",
            title: format!("Tour: {} ({})", tour.title, tour.duration),
            shortcut: "",
            keywords: format!(
                "tour aprender tutorial {} {}",
                tour.id,
                tour.summary.to_lowercase()
            ),
            action: CommandAction::StartTour(tour.id.clone()),
        });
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
        if self.look.industrial() {
            let brand = self.look.brand();
            let profile = &self.editor.project.profile;
            for item in &mut items {
                if let CommandAction::InsertOp(op) = item.action {
                    let canonical = clp_ladder::canonical_op(profile, op);
                    if let Some(folder) = brand.folder_for(&canonical) {
                        item.category = folder;
                    }
                }
            }
        }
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
        let screen = ctx.content_rect();
        let palette_width = (screen.width() - 32.0).clamp(240.0, 470.0);
        let list_height = (screen.height() - 150.0).clamp(90.0, 310.0);
        let modal = egui::Modal::new(egui::Id::unique("command-palette")).show(ctx, |ui| {
            let p = palette(ui);
            ui.set_width(palette_width);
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
                    .max_height(list_height)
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
            CommandAction::StepInto => self.step_debug(StepKind::Into),
            CommandAction::StepOver => self.step_debug(StepKind::Over),
            CommandAction::StepOut => self.step_debug(StepKind::Out),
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
                self.open_learn_tab(tutorial::TrailTab::Lessons);
            }
            CommandAction::OpenLessonScreen => self.open_lesson_screen(),
            CommandAction::OpenLearn(tab) => {
                self.open_learn_tab(tab);
            }
            CommandAction::StartTour(id) => {
                self.start_tour(&id);
            }
            CommandAction::StartCurrentMiniLesson => {
                self.start_current_plant_mini_lesson();
            }
            CommandAction::OpenFaultHunt => {
                self.reveal(Pane::Exercise);
                self.exercise_subtab = ExerciseTab::Hunt;
            }
            CommandAction::OpenScenarioEditor => {
                self.reveal(Pane::Exercise);
                self.exercise_subtab = ExerciseTab::Scenario;
            }
            CommandAction::ToggleOnline => self.toggle_online(),
            CommandAction::OpenOnline => self.open_online_window(),
            CommandAction::OpenRecipes => self.open_recipes_window(),
            CommandAction::OpenHardware => self.open_hardware_window(),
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
            CommandAction::Undo | CommandAction::Redo => {
                let undo = action == CommandAction::Undo;
                if self.step_layout_history(undo) {
                    ctx.request_repaint();
                    return;
                }
                if !self.commit_text() {
                    return;
                }
                let stay_st = self.page == Page::St;
                if !stay_st {
                    self.page = Page::Ladder;
                }
                self.edit_history(undo);
                if !stay_st {
                    self.source = formatted_program(&self.editor.project);
                }
            }
            CommandAction::Page(page) => {
                self.switch_page(page);
            }
            CommandAction::Panel(pane) => self.show_panel(pane),
            CommandAction::TogglePlant => self.toggle_panel(Pane::Plant),
            CommandAction::RestoreLayout => self.restore_default_layout(),
            CommandAction::ToggleTheme => {
                let next = match self.theme {
                    AppTheme::Light => AppTheme::Dark,
                    AppTheme::Dark => AppTheme::HighContrast,
                    AppTheme::HighContrast => AppTheme::Light,
                    AppTheme::System => {
                        if ctx.theme() == egui::Theme::Dark {
                            AppTheme::Light
                        } else {
                            AppTheme::Dark
                        }
                    }
                };
                self.set_theme(ctx, next);
            }
            CommandAction::NewProject => self.new_project(),
            CommandAction::Open => {
                self.selection = Some(platform::select(platform::Kind::Project, ctx));
            }
            CommandAction::Save(choose_path) => {
                self.save(choose_path);
            }
            CommandAction::Shortcuts => self.show_shortcuts = true,
            CommandAction::OpenCards => self.open_cards_library(),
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
            CommandAction::Program => self.mode(Mode::Program),
            CommandAction::PauseResume => {
                if self.sim.plc.mode() == Mode::Run && !self.sim.plc.paused() {
                    self.pause();
                } else {
                    self.mode(Mode::Run);
                }
            }
            CommandAction::SetSpeed(speed) => self.set_speed(speed),
            CommandAction::ToggleBreakpoint => {
                self.toggle_breakpoint(self.editor.selected.rung);
            }
            CommandAction::TogglePhases => self.toggle_slow_scan(),
            CommandAction::AdvancePhase => {
                self.slow_scan = true;
                self.slow_auto = false;
                self.step_phase();
            }
            CommandAction::AutoPhases => {
                self.slow_scan = true;
                self.slow_auto = !self.slow_auto;
                self.slow_elapsed = 0.0;
                if self.slow_auto {
                    self.step_phase();
                }
            }
            CommandAction::BackToPresent => self.exit_time_travel(),
            CommandAction::ReleaseForces => self.release_forces(),
            CommandAction::ClearFaults => self.clear_faults(),
            CommandAction::Diagnostics => {
                if !self.diagnostics_open() {
                    self.toggle_diagnostics();
                }
            }
            CommandAction::PlantZoom => self.plant_zoom_toggle(),
            CommandAction::Challenges => self.challenge.open = true,
            CommandAction::Search => self.open_search(),
            CommandAction::ToggleMinimap => self.show_minimap = !self.show_minimap,
            CommandAction::ZoomIn => self.zoom = (self.zoom + 0.1).min(1.8),
            CommandAction::ZoomOut => self.zoom = (self.zoom - 0.1).max(0.6),
            CommandAction::ZoomReset => self.zoom = 1.0,
            CommandAction::SetTheme(pref) => self.set_theme(ctx, pref),
            CommandAction::SetExperience(mode) => self.set_experience(mode),
            CommandAction::Validate => {
                if self.online {
                    self.apply_edits();
                } else {
                    self.validate_offline();
                }
            }
            CommandAction::Wiring => {
                self.wiring_edit = self.editor.project.wiring.clone();
                self.wiring_open = true;
            }
            CommandAction::NewTag => {
                self.reveal(Pane::Tags);
                self.start_new_tag();
            }
            CommandAction::RenameTag => self.open_rename_tag_dialog(),
            CommandAction::Tutorial => self.start_tutorial_persisted(),
            CommandAction::ImportLadder => {
                self.selection = Some(platform::select(platform::Kind::Ladder, ctx));
            }
            CommandAction::LoadProfile => {
                self.selection = Some(platform::select(platform::Kind::Profile, ctx));
            }
            CommandAction::ExportLadder => {
                if self.commit_text() {
                    let text = formatted_program(&self.editor.project);
                    self.record_result(platform::export("ld", &text));
                }
            }
            CommandAction::ExportXml => {
                if self.commit_text() {
                    let p = &self.editor.project;
                    let result = clp_ladder::export_xml(&p.program, &p.profile, &p.tags);
                    if let Some(xml) = self.record_result(result)
                        && let Some(Some(path)) = self.record_result(platform::export("xml", &xml))
                    {
                        self.log(format!("PLCopen XML salvo em {}", path.display()), false);
                    }
                }
            }
            CommandAction::ExportTrace => {
                if self.commit_text()
                    && let Some(Some(report)) =
                        self.record_result(platform::trace(&self.editor.project))
                {
                    self.log(
                        format!("Trace exportado com {} amostras", report.samples),
                        false,
                    );
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            CommandAction::ShareGif => {
                if self.commit_text() {
                    let dark = ctx.theme() == egui::Theme::Dark;
                    if let Some(path) = platform::save("gif") {
                        self.start_share(path, dark);
                    }
                }
            }
            CommandAction::Edit(cmd) => self.edit_command(ctx, cmd),
        }
    }

    /// Applies one theme preference and remembers it.
    pub(super) fn set_theme(&mut self, ctx: &egui::Context, theme: AppTheme) {
        self.theme = theme;
        crate::style::apply_theme(ctx, theme);
        if self.uses_native_settings() {
            platform::save_theme(theme);
        }
    }

    pub(super) fn open_search(&mut self) {
        if self.page != Page::Ladder {
            if !self.commit_text() {
                return;
            }
            self.page = Page::Ladder;
            self.source = formatted_program(&self.editor.project);
        }
        self.search_open = true;
        self.search_focus = true;
    }

    /// Picks the speed of virtual time; a running program restarts its pacing.
    pub(super) fn set_speed(&mut self, speed: Speed) {
        if speed == self.speed {
            return;
        }
        self.speed = speed;
        if speed == Speed::Paused {
            self.pause();
        } else if self.sim.plc.mode() == Mode::Run && !self.sim.plc.paused() {
            self.mode(Mode::Run);
        }
    }

    fn edit_command(&mut self, ctx: &egui::Context, cmd: EditCmd) {
        if cmd == EditCmd::Properties {
            // Only reveals a panel: it must not leave the Texto tab nor depend on parsing it.
            self.reveal(Pane::Properties);
            return;
        }
        if !self.commit_text() {
            return;
        }
        self.page = Page::Ladder;
        match cmd {
            EditCmd::Insert => self.new_block("NO"),
            EditCmd::EditElement => self.edit_selected(),
            EditCmd::Properties => {}
            EditCmd::CopyElement => {
                self.copy_element(ctx);
            }
            EditCmd::PasteElement => {
                self.paste_element();
            }
            EditCmd::RemoveElement => self.editor.remove(),
            EditCmd::MoveLeft => self.editor.shift(-1),
            EditCmd::MoveRight => self.editor.shift(1),
            EditCmd::SelectJunction => {
                if let Some(parent) = self.editor.selected.parent() {
                    self.editor.selected = parent;
                }
            }
            EditCmd::BranchUp => self.editor.shift_branch(-1),
            EditCmd::BranchDown => self.editor.shift_branch(1),
            EditCmd::RemoveBranch => self.editor.remove_branch(),
            EditCmd::CopyBranch => {
                self.copy_branch(ctx);
            }
            EditCmd::PasteBranch => {
                self.paste_branch();
            }
            EditCmd::EditComment => self.comment_dialog(self.editor.selected.rung),
            EditCmd::RungUp => self.editor.shift_rung(-1),
            EditCmd::RungDown => self.editor.shift_rung(1),
            EditCmd::RemoveRung => self.editor.delete_rung(),
            EditCmd::CopyRung => {
                self.copy_rung(ctx);
            }
            EditCmd::CutRung => {
                self.cut_rung(ctx);
            }
            EditCmd::PasteRung => {
                self.paste_rung();
            }
            EditCmd::DuplicateRung => {
                self.duplicate_rung();
            }
        }
        self.source = formatted_program(&self.editor.project);
    }
}
