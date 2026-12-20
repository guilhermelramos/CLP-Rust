//! Alarm panel, acknowledgment controls and alarm-list editor.
use super::*;
use clp_scenario::{AlarmConfig, AlarmEventKind, AlarmPriority, AlarmRow};

fn priority_color(p: Palette, priority: AlarmPriority) -> Color32 {
    match priority {
        AlarmPriority::Critical => p.red,
        AlarmPriority::High => p.amber,
        AlarmPriority::Medium => p.blue,
        AlarmPriority::Low => p.sub,
    }
}

fn alarm_time(ms: u64) -> String {
    format!(
        "{:02}:{:02}.{:03}",
        ms / 60_000,
        (ms / 1_000) % 60,
        ms % 1_000
    )
}

/// Virtual-clock instants of the last activation and acknowledgment. Every
/// alarm keeps the same summary in the panel, so the times stay readable
/// without hovering (touch screens have no hover).
fn occurrence_time(row: &AlarmRow) -> String {
    match (row.activated_at_ms, row.acknowledged_at_ms) {
        (Some(at), Some(ack)) => format!(
            "Ativado em {} · reconhecido em {}",
            alarm_time(at),
            alarm_time(ack)
        ),
        (Some(at), None) => format!("Ativado em {}", alarm_time(at)),
        (None, Some(ack)) => format!("Reconhecido em {}", alarm_time(ack)),
        (None, None) => "Sem ocorrência".to_owned(),
    }
}

fn event_color(p: Palette, kind: AlarmEventKind) -> Color32 {
    match kind {
        AlarmEventKind::Activated => p.red,
        AlarmEventKind::Acknowledged => p.blue,
        AlarmEventKind::Cleared => p.live,
    }
}

impl Workbench {
    pub(super) fn alarms_panel(&mut self, ui: &mut Ui) {
        let snapshot = self.sim.alarm_snapshot();
        let p = palette(ui);
        let mut ack_one: Option<String> = None;
        let mut ack_all = false;
        let mut clear_history = false;
        let mut open_editor = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(label("Alarmes", 15.0, p.ink));
            ui.label(label(
                format!(
                    "{} ativo(s) · {} não reconhecido(s)",
                    snapshot.active_count(),
                    snapshot.unacknowledged_count()
                ),
                12.0,
                if snapshot.unacknowledged_count() > 0 {
                    p.amber
                } else {
                    p.sub
                },
            ));
            if let Some(priority) = snapshot.highest_pending() {
                ui.label(label(
                    format!("Prioridade máxima: {}", priority.label()),
                    12.0,
                    priority_color(p, priority),
                ));
            }
            ui.separator();
            if ui
                .add_enabled(
                    snapshot.unacknowledged_count() > 0,
                    egui::Button::new("Reconhecer todos"),
                )
                .on_hover_text("Reconhece todos os alarmes pendentes de uma vez")
                .clicked()
            {
                ack_all = true;
            }
            if ui
                .button("Configurar alarmes…")
                .on_hover_text(
                    "Edita a lista de alarmes do projeto: nome, mensagem, prioridade e tag booleana",
                )
                .clicked()
            {
                open_editor = true;
            }
        });
        ui.separator();
        ScrollArea::vertical()
            .id_salt("alarms-body")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if snapshot.rows.is_empty() {
                    ui.label(
                        RichText::new(
                            "Nenhum alarme configurado. Use Configurar alarmes… para cadastrar a lista de alarmes do projeto.",
                        )
                        .size(12.5)
                        .color(p.sub),
                    );
                } else {
                    for row in &snapshot.rows {
                        ui.push_id(row.name.as_str(), |ui| {
                            let state_color = match (row.active, row.unacknowledged) {
                                (true, true) => p.red,
                                (false, true) => p.amber,
                                (true, false) => p.blue,
                                (false, false) => p.sub,
                            };
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.label(label(
                                    row.priority.label(),
                                    12.0,
                                    priority_color(p, row.priority),
                                ))
                                .on_hover_text("Prioridade do alarme");
                                ui.label(label(
                                    format!("{} — {}", row.name, row.message),
                                    12.5,
                                    p.ink,
                                ))
                                .on_hover_text(format!(
                                    "Nome: {}\nMensagem: {}",
                                    row.name, row.message
                                ));
                                ui.label(label(row.state_label(), 12.0, state_color))
                                    .on_hover_text("Estado do alarme");
                                ui.label(label(
                                    format!("Tag {} · {}", row.tag, occurrence_time(row)),
                                    11.5,
                                    p.sub,
                                ))
                                .on_hover_text(
                                    "Tag booleana e tempos de ativação/reconhecimento no relógio virtual",
                                );
                                if row.unacknowledged
                                    && ui
                                        .button("Reconhecer")
                                        .on_hover_text(format!(
                                            "Reconhece o alarme '{}'; enquanto a condição existir ele fica ativo",
                                            row.name
                                        ))
                                        .clicked()
                                {
                                    ack_one = Some(row.name.clone());
                                }
                            });
                            ui.add_space(2.0);
                        });
                    }
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.label(label("Histórico", 13.0, p.ink));
                    ui.label(label(
                        format!(
                            "{} evento(s) · limite {}",
                            snapshot.history.len(),
                            snapshot.history_capacity
                        ),
                        12.0,
                        p.sub,
                    ));
                    if ui
                        .add_enabled(
                            !snapshot.history.is_empty(),
                            egui::Button::new("Limpar histórico"),
                        )
                        .on_hover_text(
                            "Apaga o histórico de eventos; os estados dos alarmes não mudam",
                        )
                        .on_disabled_hover_text("Nenhum evento de alarme para limpar")
                        .clicked()
                    {
                        clear_history = true;
                    }
                    if snapshot.history.is_empty() {
                        ui.label(
                            RichText::new("Sem eventos de alarme nesta sessão.")
                                .size(12.0)
                                .color(p.sub),
                        );
                    }
                });
                for event in snapshot.history.iter().rev() {
                    let text = format!(
                        "[{}] {} · {} — {}: {}",
                        alarm_time(event.clock.now_ms),
                        event.kind.label(),
                        event.priority.label(),
                        event.alarm,
                        event.message
                    );
                    ui.label(label(text, 12.0, event_color(p, event.kind)))
                        .on_hover_text(format!(
                            "{} · scan {}",
                            event.description(),
                            event.clock.scans
                        ));
                }
            });
        if open_editor {
            self.open_alarms_editor();
        }
        if ack_all {
            let count = self.sim.ack_all_alarms();
            if count > 0 {
                self.log(format!("{count} alarme(s) reconhecido(s)"), false);
            }
        }
        if let Some(name) = ack_one {
            match self.sim.ack_alarm(&name) {
                Ok(true) => self.log(format!("Alarme '{name}' reconhecido"), false),
                Ok(false) => {}
                Err(error) => self.log(error.to_string(), true),
            }
        }
        if clear_history {
            self.sim.clear_alarm_history();
            self.log("Histórico de alarmes limpo", false);
        }
    }

    pub(super) fn open_alarms_editor(&mut self) {
        if !self.commit_text() {
            return;
        }
        self.alarms_edit = self.editor.project.alarms.clone();
        self.alarms_edit_error = None;
        self.alarms_edit_open = true;
    }

    pub(super) fn apply_alarms_edit(&mut self) {
        let mut next = self.editor.project.clone();
        next.alarms = self.alarms_edit.clone();
        match Simulation::new(&next) {
            Ok(_) => {
                self.alarms_edit_error = None;
                self.editor.change(|p, _| *p = next);
                self.alarms_edit_open = false;
                self.log("Lista de alarmes atualizada", false);
            }
            Err(error) => {
                let message = error.to_string();
                self.alarms_edit_error = Some(message.clone());
                self.log(message, true);
            }
        }
    }

    pub(super) fn alarms_window_ui(&mut self, ctx: &egui::Context) {
        if !self.alarms_edit_open {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.alarms_edit_open = false;
            self.alarms_edit_error = None;
            return;
        }
        let mut open = true;
        let screen = ctx.content_rect();
        let width = (screen.width() - 32.0).clamp(380.0, 680.0);
        let rows_height = (screen.height() - 220.0).clamp(120.0, 420.0);
        let edit_error = self.alarms_edit_error.clone();
        let mut remove: Option<usize> = None;
        let mut apply = false;
        egui::Window::new("Lista de alarmes")
            .id(egui::Id::NULL.with("alarms-editor-window"))
            .collapsible(false)
            .resizable(true)
            .default_width(width)
            .open(&mut open)
            .show(ctx, |ui| {
                let p = palette(ui);
                ui.label(
                    RichText::new(
                        "Cada alarme liga por uma tag booleana. Reconhecer não apaga o alarme enquanto a condição existir. Alterar a lista exige STOP/offline para valer no CLP.",
                    )
                    .size(12.5)
                    .color(p.sub),
                );
                ui.add_space(4.0);
                let edit = &mut self.alarms_edit;
                ScrollArea::both()
                    .id_salt("alarms-edit-scroll")
                    .max_height(rows_height)
                    .show(ui, |ui| {
                        egui::Grid::new("alarms-edit-grid")
                            .num_columns(5)
                            .striped(true)
                            .min_col_width(80.0)
                            .show(ui, |ui| {
                                for title in ["Nome", "Mensagem", "Tag", "Prioridade", ""] {
                                    if title.is_empty() {
                                        ui.label("");
                                    } else {
                                        ui.label(label(title, 12.0, p.sub));
                                    }
                                }
                                ui.end_row();
                                for (index, alarm) in edit.iter_mut().enumerate() {
                                    ui.add(
                                        TextEdit::singleline(&mut alarm.name)
                                            .hint_text("Ex.: Sobrecarga")
                                            .desired_width(120.0),
                                    );
                                    ui.add(
                                        TextEdit::singleline(&mut alarm.message)
                                            .hint_text("Texto exibido ao operador")
                                            .desired_width(190.0),
                                    );
                                    ui.add(
                                        TextEdit::singleline(&mut alarm.tag)
                                            .hint_text("Ex.: FALHA ou I0.2")
                                            .desired_width(100.0),
                                    );
                                    ComboBox::from_id_salt(("alarm-priority", index))
                                        .selected_text(alarm.priority.label())
                                        .width(78.0)
                                        .show_ui(ui, |ui| {
                                            for priority in AlarmPriority::ALL {
                                                ui.selectable_value(
                                                    &mut alarm.priority,
                                                    priority,
                                                    priority.label(),
                                                );
                                            }
                                        });
                                    if ui
                                        .button("Remover")
                                        .on_hover_text("Remove este alarme da lista")
                                        .clicked()
                                    {
                                        remove = Some(index);
                                    }
                                    ui.end_row();
                                }
                            });
                    });
                if let Some(index) = remove {
                    edit.remove(index);
                }
                ui.add_space(4.0);
                if let Some(error) = &edit_error {
                    ui.label(RichText::new(error).size(12.5).color(p.red));
                    ui.add_space(4.0);
                }
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button("Adicionar alarme")
                        .on_hover_text("Inclui uma linha para cadastrar um novo alarme")
                        .clicked()
                    {
                        let next = edit.len() + 1;
                        edit.push(AlarmConfig {
                            name: format!("Alarme {next}"),
                            message: "Descrição do alarme".into(),
                            priority: AlarmPriority::Medium,
                            tag: String::new(),
                        });
                    }
                    if ui
                        .button("Aplicar lista")
                        .on_hover_text("Valida e aplica a lista de alarmes no projeto")
                        .clicked()
                    {
                        apply = true;
                    }
                });
            });
        if apply {
            self.apply_alarms_edit();
        }
        if !open {
            self.alarms_edit_open = false;
            self.alarms_edit_error = None;
        }
    }
}
