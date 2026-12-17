//! Keyboard reference. Use the same commands as Ctrl+K and the same digits as the panel menu.
use super::*;
use palette::{CommandAction as Action, CommandItem, EditCmd};
use std::sync::LazyLock;

// Filter aliases already shown under the more general action or the panel toggle.
static COMMANDS: LazyLock<Vec<CommandItem>> = LazyLock::new(|| {
    palette::fixed_commands()
        .into_iter()
        .filter(|item| {
            !item.shortcut.is_empty()
                && !matches!(
                    item.action,
                    Action::Pause
                        | Action::Panel(_)
                        | Action::Diagnostics
                        | Action::Edit(EditCmd::Properties)
                )
        })
        .collect()
});

fn commands(categories: &[&str]) -> impl Iterator<Item = (&'static str, &'static str)> {
    COMMANDS
        .iter()
        .filter(move |cmd| categories.contains(&cmd.category))
        .map(|cmd| {
            let title = match cmd.action {
                Action::Shortcuts => "Atalhos ou ficha do botão ou da aba",
                Action::BackToPresent => "Fechar diálogo ou sair da inspeção",
                Action::ToggleBreakpoint => "Alternar ponto de parada da rede",
                Action::Edit(edit) => edit.info().1,
                _ => &cmd.title,
            };
            (cmd.shortcut, title)
        })
}

fn group<'a>(
    ui: &mut Ui,
    title: &str,
    rows: impl IntoIterator<Item = (impl Into<RichText>, &'a str)>,
) {
    ui.add_space(5.0);
    ui.label(label(title, 14.0, palette(ui).blue));
    egui::Grid::new(title)
        .striped(true)
        .min_col_width(108.0)
        .min_row_height(18.0)
        .spacing(vec2(10.0, 2.0))
        .max_col_width((ui.available_width() - 122.0).max(120.0))
        .show(ui, |ui| {
            for (keys, label) in rows {
                ui.monospace(keys);
                ui.label(label);
                ui.end_row();
            }
        });
}

fn overview(ui: &mut Ui, look: Look) {
    group(
        ui,
        "Arquivo e navegação",
        commands(&["Arquivo", "Visão"]).chain([
            ("Ctrl+K", "Abrir a paleta de comandos"),
            (
                "Na paleta",
                "Digite “Nova tag” e tecle Enter para ir ao campo Nome",
            ),
            ("↑ ↓ e Enter", "Escolher e executar na paleta"),
            ("Enter", "Próximo resultado da busca"),
            ("Shift+Enter", "Resultado anterior da busca"),
        ]),
    );
    group(
        ui,
        "Simulação e depuração",
        commands(&["Simulação", "Depurar"]),
    );
    let mut panels: Vec<_> = Pane::OPTIONAL
        .into_iter()
        .filter_map(|pane| Some((format!("Ctrl+{}", pane.digit()?), look.pane_title(pane))))
        .collect();
    panels.sort_unstable();
    group(ui, "Mostrar ou ocultar painéis", panels);
}

fn editing(ui: &mut Ui) {
    group(
        ui,
        "Edição do Ladder e dos painéis",
        [
            ("← ↑ ↓ →", "Mover a seleção"),
            ("Tab", "Completar o operando sugerido"),
        ]
        .into_iter()
        .chain(commands(&["Edição"]))
        .chain([
            ("Ctrl+Shift+Z", "Refazer alteração"),
            (
                "Após arrastar",
                "Ctrl+Z desfaz e Ctrl+Y refaz o movimento do painel",
            ),
        ]),
    );
    group(
        ui,
        "Planta ampliada",
        [
            ("Ctrl+roda", "Aumentar ou diminuir o zoom"),
            ("Arrastar", "Mover pelo fundo da planta"),
            ("Duplo clique", "Ajustar a planta à janela"),
            ("Esc", "Sair da tela cheia"),
        ],
    );
}

impl Workbench {
    pub(super) fn shortcuts_window(&mut self, ctx: &egui::Context) {
        if !self.show_shortcuts {
            return;
        }
        let screen = ctx.content_rect();
        let size = vec2(
            (screen.width() - 50.0).clamp(240.0, 840.0),
            (screen.height() - 28.0).clamp(150.0, 780.0),
        );
        let mut tutorial = false;
        egui::Window::new("Atalhos da bancada")
            .open(&mut self.show_shortcuts)
            .vscroll(true)
            .default_rect(Rect::from_center_size(screen.center(), size))
            .show(ctx, |ui| {
                ScrollArea::vertical()
                    .max_height((screen.height() - 120.0).max(90.0))
                    .show(ui, |ui| {
                        let count = if ui.available_width() >= 720.0 { 2 } else { 1 };
                        ui.columns(count, |cols| {
                            overview(&mut cols[0], self.look);
                            editing(&mut cols[count - 1]);
                        });
                        ui.separator();
                        ui.label("Clique para selecionar, arraste para mover ou use o botão direito para editar. Clique na junção vertical para selecionar os ramos.");
                        ui.monospace("{ NO(START) | NO(KM) } NC(STOP) COIL(KM)");
                    });
                tutorial = ui.button("Iniciar tutorial interativo").clicked();
            });
        if tutorial {
            self.show_shortcuts = false;
            self.start_tutorial_persisted();
        }
    }
}
