use super::*;
use crate::plant_view::{self, LabelMode, Placement};

impl Workbench {
    pub(super) fn sidebar_panel(&mut self, ui: &mut Ui, pane: Pane) {
        let p = palette(ui);
        ScrollArea::vertical()
            .auto_shrink([false; 2])
            .id_salt(("process", pane))
            .show(ui, |ui| match pane {
                Pane::Plant => {
                    if let Ok((name, plant)) = self
                        .editor
                        .project
                        .scenario()
                        .map(|s| (s.name.to_string(), s.plant.to_string()))
                    {
                        // Buttons keep their full width plus the row spacing; the title may only
                        // use what is left, even for long plant names in wide windows. Below the
                        // minimum window width the header switches to compact buttons and a
                        // 14 px two-line title so the full name stays legible left of the buttons;
                        // only if even that does not fit do the buttons move to a row below.
                        let available = ui.available_width();
                        let gap = ui.spacing().item_spacing.x;
                        let normal_font = egui::TextStyle::Button.resolve(ui.style());
                        let normal_padding = ui.spacing().button_padding.x;
                        let buttons =
                            self.plant_header_buttons_width(ui, &normal_font, normal_padding, gap);
                        let natural_title = ui
                            .fonts_mut(|fonts| {
                                fonts.layout_no_wrap(name.clone(), bold(16.0), p.ink)
                            })
                            .size()
                            .x;
                        const COMPACT_TITLE_SIZE: f32 = 14.0;
                        const COMPACT_BUTTON_SIZE: f32 = 11.5;
                        const COMPACT_PADDING: f32 = 3.0;
                        const COMPACT_GAP: f32 = 4.0;
                        let compact_font = egui::FontId::proportional(COMPACT_BUTTON_SIZE);
                        let compact_buttons = self.plant_header_buttons_width(
                            ui,
                            &compact_font,
                            COMPACT_PADDING,
                            COMPACT_GAP,
                        );
                        let compact_title_width = available - gap - compact_buttons;
                        if natural_title + gap + buttons <= available {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(label(&name, 16.0, p.ink));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    self.plant_header_buttons(ui, p, false);
                                });
                            });
                        } else if compact_title_width >= 64.0 {
                            let mut job = egui::text::LayoutJob::simple(
                                name.clone(),
                                bold(COMPACT_TITLE_SIZE),
                                p.ink,
                                compact_title_width,
                            );
                            job.wrap.max_rows = 2;
                            let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                            let elided = galley.elided;
                            ui.horizontal(|ui| {
                                let title =
                                    ui.add(egui::Label::new(egui::WidgetText::Galley(galley)));
                                if elided {
                                    title.on_hover_text(&name);
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.spacing_mut().button_padding.x = COMPACT_PADDING;
                                    ui.spacing_mut().item_spacing.x = COMPACT_GAP;
                                    self.plant_header_buttons(ui, p, true);
                                });
                            });
                        } else {
                            let mut job = egui::text::LayoutJob::simple(
                                name.clone(),
                                bold(16.0),
                                p.ink,
                                available,
                            );
                            job.wrap.max_rows = 2;
                            let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                            let elided = galley.elided;
                            let title = ui.add(egui::Label::new(egui::WidgetText::Galley(galley)));
                            if elided {
                                title.on_hover_text(&name);
                            }
                            if available >= buttons {
                                ui.horizontal(|ui| {
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        self.plant_header_buttons(ui, p, false);
                                    });
                                });
                            } else {
                                ui.horizontal_wrapped(|ui| self.plant_header_buttons(ui, p, false));
                            }
                        }
                        // Keep the first Add button in view until there is a panel to draw.
                        if let Some(panel) = &self.editor.project.panel
                            && (panel.elements.is_empty()
                                || self
                                    .sim
                                    .panel
                                    .as_ref()
                                    .is_none_or(|p| p.elements.is_empty()))
                        {
                            self.explain(
                                ui,
                                "Adicione dispositivos abaixo e pressione F5 para testar o painel.",
                                12.5,
                                p.sub,
                            );
                        } else {
                            self.plant_canvas(ui, &plant, Placement::Width, LabelMode::Off);
                        }
                    }
                    self.controls(ui);
                    if self.editor.project.panel.is_some()
                        && let Some(project) =
                            plant_view::free_panel_editor(ui, &self.editor.project)
                    {
                        self.editor.change(|p, _| *p = project);
                    }
                    ui.add_space(4.0);
                    ui.separator();
                    ui.label(label("Sinais de campo", 13.0, p.sub));
                    self.io_rows(ui, false);
                }
                Pane::Io => {
                    ui.horizontal(|ui| {
                        ui.label(label(self.look.pane_title(Pane::Io), 16.0, p.ink));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .small_button("Bornes 24 V")
                                .on_hover_text(
                                    "Abre a régua de bornes 24 V com LEDs, contatos NA/NF e falhas por borne",
                                )
                                .clicked()
                            {
                                self.reveal(Pane::Terminals);
                            }
                        });
                    });
                    // The pulse buttons live in the Planta panel; here the held controls (switches and sliders) stay.
                    self.io_rows(ui, true);
                    ui.collapsing("Outras entradas", |ui| {
                        let p = &self.sim.profile;
                        let inputs: Vec<_> = p
                            .memory
                            .addresses()
                            .filter(|a| {
                                a.area.is_input() && !self.sim.links.values().any(|v| v == a)
                            })
                            .collect();
                        for a in inputs {
                            ui.horizontal(|ui| {
                                ui.monospace(self.sim.profile.format(a));
                                if let Ok(mut v) = self.sim.plc.memory.field(a) {
                                    let changed = match &mut v {
                                        Value::Bool(bit) => ui.checkbox(bit, "").changed(),
                                        Value::Real(val) => {
                                            ui.add(egui::Slider::new(val, 0.0..=100.0)).changed()
                                        }
                                        _ => false,
                                    };
                                    if changed {
                                        let result = self.sim.input(a, v);
                                        self.record_result(result);
                                    }
                                }
                            });
                        }
                    });
                }
                Pane::Faults => self.faults(ui),
                Pane::Tags => self.sidebar_tags(ui),
                Pane::Properties => self.sidebar_properties(ui),
                _ => {}
            });
    }

    /// Width needed by `plant_header_buttons` in the current style (including spacing and a small
    /// safety margin for the button frames), so the title is never laid out under the buttons.
    fn plant_header_buttons_width(
        &self,
        ui: &mut Ui,
        font: &egui::FontId,
        padding_x: f32,
        gap: f32,
    ) -> f32 {
        let padding = padding_x * 2.0 + 0.5;
        let mut width = gap;
        for text in ["Ampliar", "Visão elétrica"] {
            width +=
                ui.fonts_mut(|fonts| {
                    fonts.layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER)
                })
                .size()
                .x + padding;
        }
        if !self.sim.plant.powered() {
            // The warning is drawn with `label("Sem energia", 12.0, p.red)`, which uses the
            // bold heading family; measuring it with the proportional font underestimates it
            // and lets the title crowd or wrap the warning.
            let width_energy = ui
                .fonts_mut(|fonts| {
                    fonts.layout_no_wrap("Sem energia".to_owned(), bold(12.0), Color32::PLACEHOLDER)
                })
                .size()
                .x;
            width += gap + width_energy + 4.0;
        }
        width
    }

    fn plant_header_buttons(&mut self, ui: &mut Ui, p: Palette, compact: bool) {
        let size = if compact { 11.5 } else { 14.5 };
        let expand_resp = ui
            .add(egui::Button::new(RichText::new("Ampliar").size(size)))
            .on_hover_text("Abre a planta em janela maior, com zoom e rótulos");
        self.tutorial_anchors.expand_plant = Some(expand_resp.rect);
        if expand_resp.clicked() {
            self.plant_zoom_toggle();
        }
        if ui
            .add(egui::Button::new(
                RichText::new("Visão elétrica").size(size),
            ))
            .on_hover_text(
                "Mostra a mesma planta como esquema de painel: botoeiras, contatores e sinaleiros",
            )
            .clicked()
        {
            self.reveal(Pane::Electrical);
        }
        if !self.sim.plant.powered() {
            // Keep the warning on one line: a wrapping label inside the compact right-to-left
            // header breaks into two unaligned lines over the buttons when space gets tight.
            ui.add(egui::Label::new(label("Sem energia", 12.0, p.red)).extend());
        }
    }

    pub(super) fn control(&mut self, name: &str, v: Value) {
        // Closing one position of a selector opens the others; the simulation owns that rule, so
        // the panel, the scenario events and Modbus all agree. Here only the log is kept.
        let opened: Vec<String> = if v == Value::Bool(true) {
            let controls = self.sim.plant.controls();
            self.sim
                .selector_positions(name)
                .into_iter()
                .filter(|other| {
                    other != name && controls.get(other.as_str()) == Some(&Value::Bool(true))
                })
                .collect()
        } else {
            vec![]
        };
        let result = self.sim.set_control(name, v);
        if self.record_result(result).is_some() {
            for other in opened {
                self.log(
                    format!("{} = {}", caption(&other), display(Value::Bool(false))),
                    false,
                );
            }
            self.log(format!("{} = {}", caption(name), display(v)), false);
        }
    }

    /// Flip a held control from the plant's physical state, not from the PLC input image.
    pub(super) fn toggle_control(&mut self, name: &str) {
        let on = self.sim.plant.controls().get(name) == Some(&Value::Bool(true));
        self.control(name, Value::Bool(!on));
    }

    /// Momentary pushbutton: on now, released 180 ms of virtual time later.
    pub(super) fn press(&mut self, name: &str) {
        self.pulse(name, false);
    }

    /// Momentary contact: operate now and return to its rest value after 180 ms.
    pub(super) fn pulse(&mut self, name: &str, rest: bool) {
        self.release_at.remove(name);
        self.control(name, Value::Bool(!rest));
        self.release_at.insert(
            name.into(),
            (self.sim.next_scan_ms.saturating_add(180), Value::Bool(rest)),
        );
    }

    /// Close one position of a free-panel selector and open its other positions.
    pub(super) fn select_control(&mut self, port: &str) {
        let siblings = self.sim.selector_positions(port);
        for name in siblings {
            let desired = name == port;
            if self.sim.plant.controls().get(name.as_str()) != Some(&Value::Bool(desired)) {
                self.control(&name, Value::Bool(desired));
            }
        }
    }

    pub(super) fn controls(&mut self, ui: &mut Ui) {
        if self.editor.project.panel.is_some() {
            return; // the free panel operates its own devices, with their contact form and latching
        }
        let ports = self.sim.plant.ports().to_vec();
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for p in &ports {
                if p.direction != Direction::Control || p.kind() != DataType::Bool {
                    continue;
                }
                let name = p.name;
                let mut on = self.sim.plant.controls().get(name) == Some(&Value::Bool(true));
                if matches!(
                    name,
                    "permit" | "automatic" | "estop" | "sel_manual" | "sel_auto" | "car"
                ) {
                    if ui.checkbox(&mut on, caption(name)).changed() {
                        self.control(name, Value::Bool(on));
                    }
                } else {
                    let r = plant_view::command_button(
                        ui,
                        caption(name),
                        plant_view::Contact::of(name),
                        on,
                    );
                    let r = if self.look.long_tips() {
                        r.on_hover_text(
                            "Comando momentâneo de 180 ms. Use a aba E/S para manter acionado.",
                        )
                    } else {
                        r
                    };
                    if r.clicked() {
                        self.press(name);
                    }
                }
            }
        });
        for p in ports
            .iter()
            .filter(|p| p.direction == Direction::Control && p.kind() == DataType::Real)
        {
            if let Some(Value::Real(mut value)) = self.sim.plant.controls().get(p.name).copied()
                && ui
                    .add(egui::Slider::new(&mut value, p.low()..=p.high()).text(caption(p.name)))
                    .changed()
            {
                self.control(p.name, Value::Real(value));
            }
        }
    }

    fn io_rows(&mut self, ui: &mut Ui, details: bool) {
        let p = palette(ui);
        let ports = self.sim.plant.ports().to_vec();
        for port in ports {
            if !details && port.direction == Direction::Control {
                continue;
            }
            let name = port.name;
            let Some(&addr) = self.sim.links.get(name) else {
                continue;
            };
            let Ok(field) = self.sim.plant.signal(name) else {
                continue;
            };
            let forced = self.sim.plc.memory.forced(addr);
            let fault = if self.hunt.active.is_some() {
                None
            } else {
                self.sim.plant.faults().get(name).copied()
            };
            ui.push_id(name, |ui| {
                let linked = self
                    .hovered_address
                    .is_some_and(|h| grid::same_instance(addr, h));
                let row_frame = Frame::NONE
                    .fill(if linked {
                        p.rung_selected
                    } else {
                        Color32::TRANSPARENT
                    })
                    .corner_radius(3)
                    .inner_margin(Margin::symmetric(3, 1));
                let row = row_frame
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            led(
                                ui,
                                field.as_number() != 0.0,
                                if fault.is_some() { p.red } else { p.live },
                            );
                            let cap = ui
                                .add(
                                    egui::Label::new(RichText::new(caption(name)).size(14.5))
                                        .sense(egui::Sense::click()),
                                )
                                .on_hover_text("Clique para ir à rede no Ladder")
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if cap.hovered() {
                                self.next_hovered_address = Some(addr);
                            }
                            if cap.clicked() {
                                self.jump_to_address(addr);
                            }
                            ui.label(
                                RichText::new(self.sim.profile.format(addr))
                                    .monospace()
                                    .color(p.sub)
                                    .size(12.0),
                            );
                            if forced.is_some() {
                                ui.label(label("F", 12.0, p.amber));
                            }
                            if let Ok(img) = self.sim.plc.memory.read(addr)
                                && img != field
                            {
                                let tip = if addr.area.is_input() {
                                    "Valor na imagem do CLP difere do campo físico (aguardando 'Ler entradas' ou forçamento)"
                                } else {
                                    "Valor na imagem do CLP difere do campo físico (aguardando 'Escrever saídas' ou forçamento)"
                                };
                                ui.label(label(format!("Img {}", display(img)), 11.5, p.amber))
                                    .on_hover_text(tip);
                            }
                            if let Some(f) = fault {
                                ui.label(label(f.label_for(&port), 11.0, p.red));
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if port.direction == Direction::Control
                                    && let Value::Bool(mut bit) = field
                                {
                                    if ui.checkbox(&mut bit, "").changed() {
                                        self.release_at.remove(name);
                                        self.control(name, Value::Bool(bit));
                                    }
                                } else if port.direction == Direction::Control
                                    && let Value::Real(mut value) = field
                                {
                                    if ui
                                        .add(egui::Slider::new(
                                            &mut value,
                                            port.low()..=port.high(),
                                        ))
                                        .changed()
                                    {
                                        self.control(name, Value::Real(value));
                                    }
                                } else {
                                    let text = match field {
                                        Value::Bool(true) => "Ligado".into(),
                                        Value::Bool(false) => "Desligado".into(),
                                        _ => display(field),
                                    };
                                    ui.label(label(
                                        text,
                                        12.0,
                                        if field.as_number() != 0.0 {
                                            p.live
                                        } else {
                                            p.sub
                                        },
                                    ));
                                }
                            });
                        });
                    })
                    .response;
                if row.hovered() {
                    self.next_hovered_address = Some(addr);
                }
                if details && let Ok(v) = self.sim.plc.memory.read(addr) {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(format!("CLP {}", display(v))).color(p.sub));
                        if self.sim.plc.memory.forced(addr).is_some() {
                            ui.label(RichText::new("forçado").color(p.amber).strong());
                        }
                        if ui
                            .small_button("Forçar em Observação e força")
                            .on_hover_text("O forçamento fica concentrado na aba Observação e força")
                            .clicked()
                        {
                            self.reveal(Pane::Watch);
                        }
                    });
                    ui.separator();
                }
            });
        }
    }

    pub(super) fn clear_faults(&mut self) {
        for name in self.sim.plant.faults().keys().cloned().collect::<Vec<_>>() {
            self.fault(&name, None);
        }
    }

    /// Name of `fault` as it reads on `port`: bits say "Travado em 1", analog ports name the scale end.
    pub(super) fn fault_label(&self, port: &str, fault: Fault) -> String {
        self.sim
            .plant
            .port(port)
            .map_or_else(|_| fault.label().to_owned(), |p| fault.label_for(p))
    }

    fn fault(&mut self, name: &str, fault: Option<Fault>) {
        let result = self.sim.inject(name, fault);
        if self.record_result(result).is_some() {
            self.log(
                format!(
                    "{} · {}",
                    caption(name),
                    fault.map_or_else(
                        || "falha retirada".to_owned(),
                        |f| self.fault_label(name, f)
                    )
                ),
                fault.is_some(),
            );
            if fault.is_none() && self.sim.plant.faults().is_empty() {
                self.last_notice = None;
            }
        }
    }

    fn faults(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        if self.hunt.active.is_some() {
            ui.label(label("Modo caça-falhas ativo", 16.0, p.ink));
            ui.label(
                RichText::new(
                    "A falha injetada fica oculta durante o desafio. Observe a planta, o Ladder e os forçamentos e envie seu diagnóstico na aba Exercício → Caça-falhas.",
                )
                .color(p.sub),
            );
            return;
        }
        ui.label(label("Injeção de falhas", 16.0, p.ink));
        ui.label("Escolha o componente e observe a resposta do programa.");
        let mut pending: Vec<(&'static str, Option<Fault>)> = Vec::new();
        let mut power = !self.sim.plant.powered();
        if ui.checkbox(&mut power, "Queda de energia").changed() {
            pending.push(("power", power.then_some(Fault::PowerLoss)));
        }
        ui.separator();
        // Wide-and-short panels (for example Falhas split above the editor) put the fault
        // controls in columns so every combo stays visible without scrolling or clipping.
        let rows: Vec<(clp_plant::Port, Option<Fault>)> = self
            .sim
            .plant
            .ports()
            .iter()
            .map(|port| (*port, self.sim.plant.faults().get(port.name).copied()))
            .collect();
        let columns = ((ui.available_width() / 250.0).floor() as usize).clamp(1, 3);
        ui.spacing_mut().item_spacing.y = 4.0;
        let mut draw_port = |ui: &mut Ui, port: &clp_plant::Port, current: Option<Fault>| {
            let next = fault_port_row(ui, port, current, p);
            if next != current {
                pending.push((port.name, next));
            }
        };
        if columns == 1 {
            for (port, current) in &rows {
                draw_port(ui, port, *current);
            }
        } else {
            ui.columns(columns, |cols| {
                for (index, (port, current)) in rows.iter().enumerate() {
                    draw_port(&mut cols[index % columns], port, *current);
                }
            });
        }
        for (name, next) in pending {
            self.fault(name, next);
        }
        if ui.button("Retirar todas as falhas").clicked() {
            self.clear_faults();
        }
    }
}

/// One fault row: caption plus combo, either side by side when the measured caption and a
/// usable combo fit in the column, or stacked (caption above, combo filling up to 172 px) in
/// narrow panels and narrow responsive columns. Never paints past the available width.
fn fault_port_row(
    ui: &mut Ui,
    port: &clp_plant::Port,
    current: Option<Fault>,
    p: Palette,
) -> Option<Fault> {
    const COMBO_MIN: f32 = 104.0;
    const COMBO_MAX: f32 = 172.0;
    let name = port.name;
    let caption_text = caption(name);
    let column_width = ui.available_width().max(1.0);
    let spacing = ui.spacing().item_spacing.x;
    let body_font = egui::TextStyle::Body.resolve(ui.style());
    let label_width = ui
        .fonts_mut(|fonts| {
            fonts.layout_no_wrap(caption_text.to_owned(), body_font, Color32::PLACEHOLDER)
        })
        .size()
        .x;
    let inline = label_width + spacing + COMBO_MIN + 2.0 <= column_width;
    let mut next = current;
    let full_label = current.map_or_else(|| "Normal".to_owned(), |f| f.label_for(port));
    let draw_combo = |ui: &mut Ui, next: &mut Option<Fault>, width: f32| {
        let width = width.max(1.0);
        // `ComboBox::width` is a minimum, not a maximum: an active fault with a long label
        // ("Congelado no valor atual", "Travado no máximo (3º andar)") used to grow the button
        // past the column and the pane. Give the combo its own slot of exactly `width` and
        // truncate the selected text to that slot; the popup and the tooltip keep the full label.
        ui.allocate_ui_with_layout(
            vec2(width, ui.spacing().interact_size.y),
            Layout::left_to_right(Align::Center),
            |ui| {
                let response = ComboBox::from_id_salt(("fault", name))
                    .selected_text(
                        RichText::new(full_label.clone()).color(if current.is_some() {
                            p.red
                        } else {
                            p.sub
                        }),
                    )
                    .width(width)
                    .truncate()
                    .show_ui(ui, |ui| {
                        ui.selectable_value(next, None, "Normal");
                        for f in Fault::PORT_FAULTS {
                            if f.allowed(port) {
                                ui.selectable_value(next, Some(f), f.label_for(port));
                            }
                        }
                    });
                response.response.on_hover_text(full_label.clone());
            },
        );
    };
    if inline {
        ui.horizontal(|ui| {
            ui.label(caption_text);
            let width = (ui.available_width() - 1.0).clamp(1.0, COMBO_MAX);
            draw_combo(ui, &mut next, width);
        });
    } else {
        ui.vertical(|ui| {
            ui.label(caption_text);
            draw_combo(ui, &mut next, column_width.min(COMBO_MAX));
        });
    }
    next
}

pub(super) fn caption(key: &str) -> &str {
    match key {
        "start" => "Partida",
        "stop" => "Parada",
        "permit" => "Permissivo",
        "estop" => "Emergência solta (NF)",
        "sel_manual" => "Seletora em Manual",
        "sel_auto" => "Seletora em Auto",
        "lamp_run" => "Sinaleiro verde",
        "lamp_fault" => "Sinaleiro vermelho",
        "lamp_manual" => "Sinaleiro âmbar",
        "horn" => "Buzina",
        "remote" => "Controle remoto",
        "car" => "Carro no feixe",
        "closed" => "Fim de curso fechado",
        "opened" => "Fim de curso aberto",
        "opening" => "Motor abrindo",
        "closing" => "Motor fechando",
        "lamp" => "Sinaleira",
        "power" => "Energia",
        "running" => "Em movimento",
        "thermal" => "Relé térmico",
        "main" => "Contator principal",
        "star" => "Estrela",
        "delta" => "Triângulo",
        "entry" => "Entrada",
        "defective" => "Defeito",
        "exit" => "Saída",
        "belt" => "Correia",
        "reject" => "Rejeito",
        "request" => "Pedir travessia",
        "red_a" => "Vermelho A",
        "red_b" => "Vermelho B",
        "yellow_a" => "Amarelo A",
        "yellow_b" => "Amarelo B",
        "green_a" => "Verde A",
        "green_b" => "Verde B",
        "walk" => "Travessia",
        "low" => "Nível baixo",
        "high" => "Nível alto",
        "level" => "Nível (%)",
        "pump" => "Bomba",
        "valve" => "Válvula",
        "speed" => "Velocidade (%)",
        "a_in" => "A recuado",
        "b_in" => "B recuado",
        "a_out" => "A avançado",
        "b_out" => "B avançado",
        "extend_a" => "Avançar A",
        "extend_b" => "Avançar B",
        "call1" => "1º andar",
        "call2" => "2º andar",
        "call3" => "3º andar",
        "floor1" => "Posição 1",
        "floor2" => "Posição 2",
        "floor3" => "Posição 3",
        "position" => "Posição",
        "up" => "Subida",
        "down" => "Descida",
        "open" => "Porta",
        "empty" => "Vazio",
        "full" => "Cheio",
        "dose_done" => "Dose completa",
        "dose_a" => "Dosar A",
        "dose_b" => "Dosar B",
        "mix" => "Misturar",
        "drain" => "Descarga",
        "entry_wait" => "Carro esperando na entrada",
        "entry_loop" => "Carro na cancela de entrada",
        "exit_wait" => "Carro esperando na saída",
        "exit_loop" => "Carro na cancela de saída",
        "entry_arm" => "Cancela de entrada",
        "exit_arm" => "Cancela de saída",
        "full_sign" => "Placa LOTADO",
        "ack" => "Reconhecer falha",
        "run1" => "Vazão da bomba 1",
        "run2" => "Vazão da bomba 2",
        "pump1" => "Bomba 1",
        "pump2" => "Bomba 2",
        "alarm" => "Alarme de falha",
        "present" => "Garrafa sob o bico",
        "filled" => "Garrafa cheia",
        "batch" => "Lote completo",
        "temp" => "Temperatura (°C)",
        "door" => "Porta aberta",
        "ice" => "Gelo na serpentina",
        "compressor" => "Compressor",
        "heater" => "Resistência de degelo",
        "warning" => "Alarme de temperatura",
        "automatic" => "Automático",
        "manual" => "Potência manual",
        "setpoint" => "Referência (°C)",
        "temperature" => "Temperatura (°C)",
        "heat" => "Aquecimento (%)",
        _ => key,
    }
}
