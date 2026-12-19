//! Bornes 24 V: a régua entre a planta e o CLP, com o contato físico, o LED de cada borne,
//! o seletor NA/NF das entradas e a injeção de falhas por borne.
use super::process::caption;
use super::*;
use clp_plant::{ContactForm, FieldDevice, TerminalFault, TerminalStripState, TerminalView};

/// Mudanças pedidas pelos cartões durante o desenho, aplicadas depois do laço.
#[derive(Default)]
struct PendingTerminal {
    contact: Option<(String, FieldDevice, ContactForm)>,
    fault: Option<(String, TerminalFault)>,
}

/// Texto curto da tensão: 0 V, 24 V ou tensão analógica com uma casa.
fn voltage_text(voltage: f32) -> String {
    if voltage.abs() < 0.05 {
        "0 V".to_owned()
    } else if (voltage - 24.0).abs() < 0.05 {
        "24 V".to_owned()
    } else {
        format!("{voltage:.1} V").replace('.', ",")
    }
}

fn contact_label(contact: ContactForm) -> &'static str {
    match contact {
        ContactForm::NormallyOpen => "NA",
        ContactForm::NormallyClosed => "NF",
    }
}

/// Rótulo da falha ativa: as falhas de borne aparecem pelo nome curto do painel; as demais
/// mantêm o nome que o painel Falhas usa naquela porta.
fn fault_text(sim: &Simulation, t: &TerminalView) -> Option<String> {
    let fault = t.fault?;
    let short = TerminalFault::from_fault(Some(fault));
    if short != TerminalFault::Normal {
        Some(short.label().to_owned())
    } else {
        Some(
            sim.plant
                .port(&t.port)
                .map_or_else(|_| fault.label().to_owned(), |port| fault.label_for(port)),
        )
    }
}

/// Faixa horizontal do barramento de +24 V ou do retorno de 0 V.
fn rail(ui: &mut Ui, p: Palette, state: &TerminalStripState, top: bool) {
    let (text, color, fill) = if top {
        if state.source_plus_voltage > 1.0 {
            (
                format!(
                    "Barramento +24 V  ·  fonte {}",
                    voltage_text(state.source_plus_voltage)
                ),
                p.amber,
                p.amber.gamma_multiply(0.16),
            )
        } else {
            (
                "Barramento +24 V  ·  0 V (fonte sem energia)".to_owned(),
                p.sub,
                p.line.gamma_multiply(0.25),
            )
        }
    } else {
        (
            format!(
                "Retorno 0 V  ·  fonte {}",
                voltage_text(state.source_zero_voltage)
            ),
            p.blue,
            p.blue.gamma_multiply(0.10),
        )
    };
    Frame::NONE
        .fill(fill)
        .stroke(Stroke::new(1.0, color))
        .corner_radius(4)
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(text).color(color).strong().size(12.0));
        });
}

impl Workbench {
    pub(super) fn terminals_panel(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        ScrollArea::vertical()
            .auto_shrink([false; 2])
            .id_salt("bornes")
            .show(ui, |ui| {
                ui.label(label("Bornes 24 V", 16.0, p.ink));
                if self.look.explanations() {
                    ui.label(
                        RichText::new(
                            "A régua entre a planta e o CLP: o LED acende quando o fio está energizado, o contato NA/NF é o físico do campo e cada borne aceita falha de fio rompido, curto a 24 V ou sensor travado.",
                        )
                        .size(12.0)
                        .color(p.sub),
                    );
                }
                if self.hunt.active.is_some() {
                    ui.add_space(6.0);
                    ui.label(label("Modo caça-falhas ativo", 15.0, p.ink));
                    ui.label(
                        RichText::new(
                            "A falha injetada fica oculta durante o desafio. Investigue pelo Ladder, pela planta e pelo painel E/S e envie o diagnóstico na aba Exercício → Caça-falhas.",
                        )
                        .color(p.sub),
                    );
                    return;
                }

                let state = self.sim.plant.terminal_state();
                let entries: Vec<&TerminalView> = state
                    .terminals
                    .iter()
                    .filter(|t| t.direction != Direction::Actuator)
                    .collect();
                let outputs: Vec<&TerminalView> = state
                    .terminals
                    .iter()
                    .filter(|t| t.direction == Direction::Actuator)
                    .collect();
                let card_w = (ui.available_width() * 0.5 - 20.0).clamp(126.0, 178.0);
                let mut pending = PendingTerminal::default();

                ui.add_space(6.0);
                rail(ui, p, &state, true);
                ui.add_space(4.0);
                section_title(ui, p, "Entradas", entries.len());
                if entries.is_empty() {
                    ui.label(RichText::new("Nenhuma entrada ligada à planta.").size(12.0).color(p.sub));
                } else {
                    ui.horizontal_wrapped(|ui| {
                        for t in &entries {
                            terminal_card(ui, &self.sim, t, p, card_w, &mut pending);
                        }
                    });
                }

                ui.add_space(6.0);
                section_title(ui, p, "Saídas", outputs.len());
                if outputs.is_empty() {
                    ui.label(RichText::new("Nenhuma saída ligada à planta.").size(12.0).color(p.sub));
                } else {
                    ui.horizontal_wrapped(|ui| {
                        for t in &outputs {
                            terminal_card(ui, &self.sim, t, p, card_w, &mut pending);
                        }
                    });
                }
                ui.add_space(4.0);
                rail(ui, p, &state, false);

                if let Some((port, device, contact)) = pending.contact {
                    let result = self
                        .sim
                        .plant
                        .configure_terminal(&port, device, contact)
                        .map_err(|e| e.to_string());
                    if self.record_result(result).is_some() {
                        self.log(
                            format!("{} · contato {}", caption(&port), contact_label(contact)),
                            false,
                        );
                    }
                }
                if let Some((port, fault)) = pending.fault {
                    self.inject_terminal_fault(&port, fault);
                }
            });
    }

    pub(super) fn inject_terminal_fault(&mut self, port: &str, fault: TerminalFault) {
        let result = self
            .sim
            .inject_terminal(port, fault)
            .map_err(|e| e.to_string());
        if self.record_result(result).is_some() {
            let detail = if fault == TerminalFault::Normal {
                "falha retirada".to_owned()
            } else {
                fault.label().to_owned()
            };
            self.log(
                format!("{} · {detail}", caption(port)),
                fault != TerminalFault::Normal,
            );
            if fault == TerminalFault::Normal && self.sim.plant.faults().is_empty() {
                self.last_notice = None;
            }
        }
    }
}

fn section_title(ui: &mut Ui, p: Palette, title: &str, count: usize) {
    ui.label(
        RichText::new(format!("{title} ({count})"))
            .size(12.5)
            .color(p.sub)
            .strong(),
    );
}

fn terminal_card(
    ui: &mut Ui,
    sim: &Simulation,
    t: &TerminalView,
    p: Palette,
    card_w: f32,
    pending: &mut PendingTerminal,
) {
    let port = sim.plant.port(&t.port).ok();
    let fault = fault_text(sim, t);
    let border = if t.fault.is_some() {
        p.red
    } else if t.interlock_blocked {
        p.amber
    } else {
        p.line
    };
    let address = sim
        .links
        .get(&t.port)
        .map(|a| sim.profile.format(*a))
        .unwrap_or_else(|| "—".to_owned());
    Frame::NONE
        .fill(p.pale)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(6)
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(card_w);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    led(ui, t.energized, p.live);
                    ui.label(label(caption(&t.port), 12.5, p.ink));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(address)
                                .monospace()
                                .size(11.5)
                                .color(p.sub),
                        );
                    });
                });
                ui.label(RichText::new(t.device.label()).size(11.0).color(p.sub));
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} · {}",
                            contact_label(t.contact),
                            if t.contact_closed { "fechado" } else { "aberto" }
                        ))
                        .size(11.0)
                        .color(p.sub),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(voltage_text(t.voltage))
                                .monospace()
                                .size(11.5)
                                .color(if t.energized { p.live } else { p.sub }),
                        );
                    });
                });
                if let Some(text) = fault {
                    ui.label(RichText::new(text).size(11.5).color(p.red).strong())
                        .on_hover_text("Falha ativa neste borne");
                }
                if t.interlock_blocked {
                    ui.label(
                        RichText::new("Intertravamento aberto")
                            .size(11.5)
                            .color(p.amber)
                            .strong(),
                    )
                    .on_hover_text(
                        "O contato NF físico em série mantém a bobina desligada mesmo com o CLP comandando",
                    );
                }
                if t.direction != Direction::Actuator {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Contato").size(10.5).color(p.sub));
                        for (form, name, tip) in [
                            (
                                ContactForm::NormallyOpen,
                                "NA",
                                "Contato físico normalmente aberto",
                            ),
                            (
                                ContactForm::NormallyClosed,
                                "NF",
                                "Contato físico normalmente fechado (repousa em 24 V)",
                            ),
                        ] {
                            let selected = t.contact == form;
                            if ui
                                .selectable_label(selected, RichText::new(name).size(11.5))
                                .on_hover_text(tip)
                                .clicked()
                                && !selected
                            {
                                pending.contact = Some((t.port.clone(), t.device, form));
                            }
                        }
                    });
                }
                let allowed: Vec<TerminalFault> = TerminalFault::ALL
                    .into_iter()
                    .filter(|f| match f.to_fault() {
                        None => true,
                        Some(fault) => port.is_some_and(|port| fault.allowed(port)),
                    })
                    .collect();
                let mut current = TerminalFault::from_fault(t.fault);
                if !allowed.contains(&current) {
                    current = TerminalFault::Normal;
                }
                let width = (card_w - 4.0).max(96.0);
                ui.push_id(("borne-fault", &t.port), |ui| {
                    ui.label(RichText::new("Falha do borne").size(10.5).color(p.sub));
                    let response = ComboBox::from_id_salt("fault")
                        .selected_text(
                            RichText::new(current.label()).color(if t.fault.is_some() {
                                p.red
                            } else {
                                p.sub
                            }),
                        )
                        .width(width)
                        .truncate()
                        .show_ui(ui, |ui| {
                            for f in &allowed {
                                if ui.selectable_label(*f == current, f.label()).clicked() {
                                    pending.fault = Some((t.port.clone(), *f));
                                    ui.close();
                                }
                            }
                        });
                    response
                        .response
                        .on_hover_text("Falha injetada no borne físico deste terminal");
                });
            });
        });
}
