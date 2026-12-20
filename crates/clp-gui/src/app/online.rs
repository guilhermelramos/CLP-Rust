//! Online/offline project session, comparison window and download/upload.
//!
//! Online mode preserves the existing behavior: valid edits enter the PLC
//! between scans or through recompilation, depending on the controller mode.
//! Offline mode keeps edits in the local project until an explicit download,
//! while the PLC keeps running the project last loaded into it.
use super::*;
use clp_scenario::compare_projects;

impl Workbench {
    pub(super) fn set_online(&mut self, online: bool) {
        if self.online == online {
            return;
        }
        self.online = online;
        self.edit_rejected = None;
        if online {
            self.log(
                "Modo online: edições compatíveis voltam a entrar no CLP",
                false,
            );
        } else {
            self.log(
                "Modo offline: edições ficam no projeto local até o download",
                false,
            );
        }
    }

    pub(super) fn toggle_online(&mut self) {
        self.set_online(!self.online);
    }

    pub(super) fn open_online_window(&mut self) {
        self.commit_text();
        self.online_window = true;
    }

    pub(super) fn online_badge(&mut self, ui: &mut Ui, p: Palette) {
        let (text, color) = if self.online {
            ("Online", p.live)
        } else {
            ("Offline", p.amber)
        };
        let response = ui
            .add(egui::Button::new(label(text, 11.5, color)).frame(false))
            .on_hover_text(
                "Modo online/offline. Clique para comparar o projeto com o CLP, baixar ou carregar",
            );
        if response.clicked() {
            self.open_online_window();
        }
    }

    pub(super) fn download_to_plc(&mut self) {
        if !self.commit_text() {
            return;
        }
        if let Err(error) = self.sim.download(&self.editor.project) {
            self.log(error.to_string(), true);
            return;
        }
        self.compiled = Some(self.editor.revision);
        self.edit_rejected = None;
        self.playing = false;
        self.slow_scan = false;
        self.slow_auto = false;
        self.slow_elapsed = 0.0;
        self.exit_time_travel();
        self.demonstration = None;
        self.hunt.active = None;
        self.hunt.last_verdict = None;
        self.hunt.revealed = None;
        self.scenario_check = None;
        self.references = build_references(&self.editor.project);
        self.wiring_edit.clone_from(&self.editor.project.wiring);
        self.reset_monitor();
        self.prepare_monitor();
        self.hardware_window.reset();
        self.alarms_edit_open = false;
        self.alarms_edit_error = None;
        self.log("Projeto baixado para o CLP", false);
        for warning in self.sim.warnings.clone() {
            self.log(warning, true);
        }
    }

    pub(super) fn upload_from_plc(&mut self) {
        let project = self.sim.upload();
        self.editor = Editor::new(project);
        self.hardware_window.reset();
        self.alarms_edit_open = false;
        self.alarms_edit_error = None;
        self.clipboard = None;
        self.block = None;
        self.comment = None;
        self.page = Page::Ladder;
        self.source = formatted_program(&self.editor.project);
        self.sync_st_from_project();
        self.wiring_edit.clone_from(&self.editor.project.wiring);
        self.references = build_references(&self.editor.project);
        self.compiled = Some(self.editor.revision);
        self.edit_rejected = None;
        self.exercise = None;
        self.scenario_check = None;
        self.clear_verification();
        self.saved = u64::MAX;
        self.sync_brand();
        self.sync_properties();
        self.refresh_diagnostics_now();
        self.log("Projeto do CLP carregado no editor (offline)", false);
    }

    pub(super) fn validate_offline(&mut self) {
        if !self.commit_text() {
            return;
        }
        match Simulation::new(&self.editor.project) {
            Ok(sim) => {
                self.log("Projeto válido (validação offline)", false);
                for warning in sim.warnings {
                    self.log(warning, true);
                }
            }
            Err(error) => self.log(error.to_string(), true),
        }
    }

    pub(super) fn online_window_ui(&mut self, ctx: &egui::Context) {
        if !self.online_window {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.online_window = false;
            return;
        }
        let mut open = true;
        let screen = ctx.content_rect();
        let width = (screen.width() - 32.0).clamp(320.0, 500.0);
        let list_height = (screen.height() - 280.0).clamp(110.0, 300.0);
        let mut toggle: Option<bool> = None;
        let mut download = false;
        let mut upload = false;
        egui::Window::new("Online/offline e comparação")
            .id(egui::Id::NULL.with("online-offline-window"))
            .collapsible(false)
            .resizable(false)
            .vscroll(false)
            .default_width(width)
            .open(&mut open)
            .show(ctx, |ui| {
                let p = palette(ui);
                self.explain(
                    ui,
                    "Online aplica edições compatíveis direto no CLP; offline guarda o projeto local até o download.",
                    12.5,
                    p.sub,
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    let (state, color) = if self.online {
                        ("Estado: Online", p.live)
                    } else {
                        ("Estado: Offline", p.amber)
                    };
                    ui.label(label(state, 14.0, color));
                    let next = if self.online { "Ficar offline" } else { "Ficar online" };
                    if ui.button(next).clicked() {
                        toggle = Some(!self.online);
                    }
                });
                let machine = self.sim.machine_project();
                let name = machine
                    .scenario()
                    .map_or("Projeto", |scenario| scenario.name.as_str())
                    .to_owned();
                let rungs = machine.program.rungs.len();
                ui.label(label(
                    format!(
                        "Projeto no CLP: {name} · {rungs} rede(s) · modo {}",
                        mode_name(self.sim.plc.mode())
                    ),
                    12.5,
                    p.ink,
                ));
                let diff = compare_projects(&self.editor.project, self.sim.machine_project());
                ui.add_space(4.0);
                ui.label(label(
                    diff.summary(),
                    13.0,
                    if diff.is_empty() { p.live } else { p.amber },
                ));
                if !diff.is_empty() {
                    ScrollArea::vertical()
                        .id_salt("online-diff")
                        .max_height(list_height)
                        .show(ui, |ui| {
                            for entry in diff.entries() {
                                ui.label(label(format!("• {}", entry.description), 12.0, p.ink));
                            }
                        });
                }
                ui.add_space(4.0);
                let running = self.sim.plc.mode() == Mode::Run;
                ui.horizontal_wrapped(|ui| {
                    let response = ui
                        .add_enabled(!running, button("Baixar para o CLP", BLUE))
                        .on_hover_text(
                            "Transfere o projeto offline para o CLP, recomeçando com relógio e forças zerados",
                        )
                        .on_disabled_hover_text(
                            "Coloque o CLP em STOP ou PROGRAM antes do download",
                        );
                    if response.clicked() {
                        download = true;
                    }
                    if ui
                        .add(button("Carregar do CLP", BLUE))
                        .on_hover_text(
                            "Substitui o projeto offline pelo projeto que está no CLP",
                        )
                        .clicked()
                    {
                        upload = true;
                    }
                });
            });
        if let Some(online) = toggle {
            self.set_online(online);
        }
        if download {
            self.download_to_plc();
        }
        if upload {
            self.upload_from_plc();
        }
        if !open {
            self.online_window = false;
        }
    }
}
