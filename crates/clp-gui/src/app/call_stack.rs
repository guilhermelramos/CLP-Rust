use super::*;

impl Workbench {
    /// Dockable call stack of the paused scan: main frame down to the active routine.
    pub(super) fn call_stack_panel(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        ui.label(label(self.look.pane_title(Pane::CallStack), 16.0, p.ink));
        ui.separator();
        let frames = self.sim.plc.call_stack();
        let rung_count = self.editor.project.program.rungs.len();
        let show_hint = ui.available_height() >= 150.0;
        let mut jump = None;
        ScrollArea::vertical()
            .auto_shrink([false; 2])
            .max_height(ui.available_height())
            .id_salt("call_stack")
            .show(ui, |ui| {
                if show_hint {
                    self.explain(
                        ui,
                        "Chamadas ativas do scan pausado, da Main até a rotina atual. Clique num quadro para ir à rede no Ladder.",
                        12.0,
                        p.sub,
                    );
                }
                if frames.is_empty() {
                    ui.label(label(
                        "Sem chamada ativa. Pare num ponto de parada ou avance por fases para acompanhar as chamadas.",
                        13.0,
                        p.sub,
                    ));
                    return;
                }
                for (index, frame) in frames.iter().enumerate() {
                    let current = index + 1 == frames.len();
                    let name = if frame.entry.is_none() {
                        "Main".to_owned()
                    } else if let Some(name) = &frame.routine {
                        name.clone()
                    } else {
                        match frame
                            .entry
                            .and_then(|entry| self.sim.plc.program.networks.get(entry))
                        {
                            Some(network) => format!("Rotina (rede {})", network.source + 1),
                            None => "Rotina".to_owned(),
                        }
                    };
                    let mut parts = Vec::new();
                    if frame.entry.is_some() {
                        if let Some(call) = frame.call_source {
                            parts.push(format!("chamada rede {}", call + 1));
                        }
                        if let Some(ret) = frame.return_source {
                            parts.push(format!("retorno rede {}", ret + 1));
                        }
                    }
                    if let Some(source) = frame.source {
                        parts.push(format!(
                            "{} rede {}",
                            if current { "atual" } else { "parada" },
                            source + 1
                        ));
                    }
                    let detail = parts.join(" · ");
                    let row = Frame::NONE
                        .fill(if current {
                            p.rung_selected
                        } else {
                            Color32::TRANSPARENT
                        })
                        .stroke(if current {
                            Stroke::new(1.0, p.blue)
                        } else {
                            Stroke::NONE
                        })
                        .corner_radius(4)
                        .inner_margin(Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.label(RichText::new(&name).size(13.0).strong().color(p.ink));
                                if current {
                                    ui.label(label("atual", 11.0, p.blue));
                                }
                                if !detail.is_empty() {
                                    ui.label(label(detail.clone(), 11.5, p.sub));
                                }
                            });
                        });
                    let can_jump = frame.source.is_some_and(|source| source < rung_count);
                    let interaction = ui
                        .interact(
                            row.response.rect,
                            ui.scope_id().with(("call_frame", index)),
                            egui::Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(format!("{name} · {detail}"));
                    if can_jump && interaction.clicked() {
                        jump = frame.source;
                    }
                }
            });
        if let Some(rung) = jump {
            self.jump_to_ladder_rung(rung);
        }
    }
}
