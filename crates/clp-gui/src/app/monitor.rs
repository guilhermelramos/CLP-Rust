use super::*;
use eframe::egui::{Align2, FontId, Rect, Sense, pos2};
use egui_plot::{Line, Plot, VLine};

impl Workbench {
    pub(super) fn prepare_monitor(&mut self) {
        self.structured.watch =
            clp_ladder::symbols(&self.sim.profile, &self.sim.tags, &self.sim.udts)
                .map(|s| structured::groups(&s))
                .unwrap_or_default();
        self.structured
            .collapsed
            .retain(|name| self.structured.watch.contains_key(name));
        let mut watch = self.sim.monitored();
        self.additional_watch
            .retain(|a| self.sim.profile.memory.contains(*a));
        watch.extend(&self.additional_watch);
        self.history = watch.iter().map(|a| (*a, VecDeque::new())).collect();
        self.plotted.retain(|a| watch.contains(a));
        if self.plotted.is_empty() {
            self.plotted.extend(
                watch
                    .iter()
                    .copied()
                    .filter(|a| {
                        matches!(
                            a.area,
                            Area::AnalogInput
                                | Area::AnalogOutput
                                | Area::CounterCv
                                | Area::TimerEt
                        )
                    })
                    .take(3),
            );
            if self.plotted.is_empty() {
                self.plotted
                    .extend(watch.iter().filter(|a| a.area == Area::Output).take(3));
            }
        }
        if self.history.keys().all(|a| a.area.kind() == DataType::Bool) {
            self.dock = Dock::Bits;
        }
    }

    pub(super) fn sample(&mut self) {
        let t = self.sim.now_ms as f64 / 1000.0;
        for (address, history) in &mut self.history {
            if let Ok(v) = self.sim.plc.memory.read(*address) {
                history.push_back([t, v.as_number()]);
                if history.len() > 1500 {
                    history.pop_front();
                }
            }
        }
    }

    pub(super) fn monitor(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        ui.horizontal_wrapped(|ui| {
            for (tab_id, title) in [
                (Dock::Trend, "Tendências"),
                (Dock::Bits, "Diagrama de bits"),
                (Dock::Watch, "Observação e força"),
                (Dock::Events, "Eventos"),
                (Dock::Exercise, "Exercício"),
            ] {
                let inner = ui.scope(|ui| tab(ui, self.dock == tab_id, title));
                if tab_id == Dock::Watch {
                    self.tutorial_anchors.force_tab = Some(inner.response.rect);
                } else if tab_id == Dock::Exercise {
                    self.tutorial_anchors.verify_tab = Some(inner.response.rect);
                }
                if inner.inner {
                    self.dock = tab_id;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.demonstration.is_some() {
                    if ui.button("Encerrar reprodução").clicked() {
                        self.demonstration = None;
                        self.pause();
                    }
                } else if !self.is_free_project() && ui.button("Reproduzir cenário").clicked() {
                    self.play_lesson();
                }
                if self.dock == Dock::Trend || self.dock == Dock::Bits {
                    ui.label(
                        RichText::new("Clique no gráfico para voltar no tempo (s)")
                            .size(12.5)
                            .color(p.sub),
                    );
                }
            });
        });
        ui.separator();
        match self.dock {
            Dock::Trend => self.trend(ui),
            Dock::Bits => self.bits(ui),
            Dock::Watch => self.watch(ui),
            Dock::Events => {
                ScrollArea::vertical().id_salt("events").show(ui, |ui| {
                    for entry in &self.logs {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("{:>8.3} s", entry.at as f64 / 1000.0))
                                    .monospace()
                                    .color(p.sub),
                            );
                            ui.label(RichText::new(&entry.text).color(if entry.warning {
                                p.red
                            } else {
                                p.ink
                            }));
                        });
                    }
                });
            }
            Dock::Exercise => self.exercise_and_hunt_ui(ui),
        }
    }

    fn trend(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        let h = ui.available_height().max(45.0);
        let w = (ui.available_width() - 260.0).max(100.0);
        let scrub_time = self.inspected_time_ms().map(|ms| ms as f64 / 1000.0);
        let mut clicked_time = None;
        ui.horizontal_top(|ui| {
            let plot_resp = Plot::new(("trend", self.editor.project.active, self.compiled))
                .width(w)
                .height(h)
                .include_y(0.0)
                .allow_scroll(false)
                .allow_zoom(false)
                .allow_drag(false)
                .y_grid_spacer(egui_plot::uniform_grid_spacer(|grid| {
                    let span = (grid.bounds.1 - grid.bounds.0).abs().max(0.001);
                    let unit = 10.0_f64.powf((span / 4.0).log10().floor());
                    let base = if span / unit > 20.0 {
                        5.0
                    } else if span / unit > 8.0 {
                        2.0
                    } else {
                        1.0
                    };
                    [unit * base, unit * base * 2.0, unit * base * 4.0]
                }))
                .grid_spacing(18.0..=110.0)
                .grid_color(p.line)
                .show_background(false)
                .show(ui, |plot| {
                    let any_linked = self
                        .hovered_address
                        .is_some_and(|h| self.plotted.iter().any(|&a| grid::same_instance(a, h)));
                    for (i, a) in self.plotted.iter().enumerate() {
                        if let Some(data) = self.history.get(a) {
                            let points: Vec<[f64; 2]> = data.iter().copied().collect();
                            let active = self
                                .hovered_address
                                .is_some_and(|h| grid::same_instance(*a, h));
                            let base = p.chart[i % p.chart.len()];
                            let color = if any_linked && !active {
                                base.gamma_multiply(0.42)
                            } else {
                                base
                            };
                            plot.line(
                                Line::new(self.sim.profile.format(*a), points)
                                    .width(if active { 4.0 } else { 2.3 })
                                    .color(color),
                            );
                        }
                    }
                    if let Some(t) = scrub_time {
                        plot.vline(VLine::new("Instante", t).color(p.amber).width(2.0));
                    }
                    if (plot.response().clicked() || plot.response().dragged())
                        && let Some(coord) = plot.pointer_coordinate()
                    {
                        clicked_time = Some(coord.x);
                    }
                });
            let _ = plot_resp;
            ui.separator();
            ui.vertical(|ui| {
                ui.set_min_width(210.0);
                ui.menu_button("Selecionar sinais", |ui| {
                    ScrollArea::vertical()
                        .id_salt("channels")
                        .max_height(240.0)
                        .show(ui, |ui| {
                            for &addr in self.history.keys() {
                                let mut checked = self.plotted.contains(&addr);
                                if ui
                                    .checkbox(&mut checked, self.address_label(addr))
                                    .changed()
                                {
                                    if checked {
                                        self.plotted.insert(addr);
                                    } else {
                                        self.plotted.remove(&addr);
                                    }
                                }
                            }
                        });
                });
                let mut jump = None;
                let plotted: Vec<Address> = self.plotted.iter().copied().collect();
                let snap = self.inspected_snapshot().cloned();
                ScrollArea::vertical()
                    .id_salt("legend")
                    .max_height((h - 35.0).max(20.0))
                    .show(ui, |ui| {
                        for (i, addr) in plotted.into_iter().enumerate() {
                            let linked = self
                                .hovered_address
                                .is_some_and(|h| grid::same_instance(addr, h));
                            let resp = Frame::NONE
                                .fill(if linked {
                                    p.rung_selected
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .corner_radius(3)
                                .inner_margin(Margin::symmetric(3, 1))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        led(ui, true, p.chart[i % p.chart.len()]);
                                        let lbl = ui
                                            .add(
                                                egui::Label::new(self.address_label(addr))
                                                    .sense(Sense::click()),
                                            )
                                            .on_hover_text("Clique para ir à rede no Ladder")
                                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                                        if lbl.hovered() {
                                            self.next_hovered_address = Some(addr);
                                        }
                                        if lbl.clicked() {
                                            jump = Some(addr);
                                        }
                                        let value = if let Some(s) = &snap {
                                            s.read(addr).ok()
                                        } else {
                                            self.sim.plc.memory.read(addr).ok()
                                        };
                                        if let Some(v) = value {
                                            ui.monospace(display(v));
                                        }
                                    });
                                })
                                .response;
                            if resp.hovered() {
                                self.next_hovered_address = Some(addr);
                            }
                        }
                    });
                if let Some(addr) = jump {
                    self.jump_to_address(addr);
                }
            });
        });
        if let Some(t) = clicked_time
            && !self.timeline.is_empty()
        {
            self.scrub_to_time(t);
        }
    }

    fn bits(&mut self, ui: &mut Ui) {
        let pal = palette(ui);
        let end = (self.sim.now_ms as f32 / 1000.0).max(5.0);
        let start = (end - 15.0).max(0.0);
        let mut jump = None;
        let mut hovered = None;
        let scrub_t = self.inspected_time_ms().map(|ms| ms as f32 / 1000.0);
        let mut clicked_t = None;
        ScrollArea::vertical().id_salt("bits").show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let mut first = true;
            for (&a, history) in &self.history {
                if a.area.kind() != DataType::Bool {
                    continue;
                }
                let (r, response) = ui.allocate_exact_size(
                    vec2(ui.available_width(), if first { 45.0 } else { 26.0 }),
                    Sense::click_and_drag(),
                );
                if response.hovered() {
                    hovered = Some(a);
                }
                let linked = self
                    .hovered_address
                    .is_some_and(|h| grid::same_instance(a, h))
                    || response.hovered();
                let l = r.left() + 190.0;
                let width = (r.right() - l - 16.0).max(1.0);
                let x = |t: f32| l + width * (t - start) / (end - start);
                if (response.clicked() || response.dragged())
                    && let Some(pos) = response.interact_pointer_pos()
                {
                    if pos.x >= l {
                        let frac = ((pos.x - l) / width).clamp(0.0, 1.0);
                        clicked_t = Some((start + frac * (end - start)) as f64);
                    } else if response.clicked() {
                        jump = Some(a);
                    }
                }
                let p = ui.painter();
                if linked {
                    let band = Rect::from_min_max(pos2(r.left(), r.bottom() - 24.0), r.max);
                    p.rect_filled(band, 3.0, pal.rung_selected);
                }
                for i in 0..=8 {
                    let t = start + (end - start) * i as f32 / 8.0;
                    p.vline(x(t), r.y_range(), Stroke::new(0.6, pal.line));
                    if first {
                        p.text(
                            pos2(x(t), r.top()),
                            Align2::CENTER_TOP,
                            format!("{t:.1}"),
                            FontId::monospace(11.5),
                            pal.sub,
                        );
                    }
                }
                first = false;
                p.text(
                    pos2(r.left() + 5.0, r.bottom() - 13.0),
                    Align2::LEFT_CENTER,
                    self.address_label(a),
                    FontId::monospace(12.0),
                    if linked { pal.blue } else { pal.ink },
                );
                let mut prev = None;
                let mut points = vec![];
                for &[t, v] in history {
                    let now = pos2(x(t as f32).max(l), r.bottom() - 4.0 - 16.0 * v as f32);
                    if let Some(y) = prev {
                        points.push(pos2(now.x, y));
                    }
                    prev = Some(now.y);
                    points.push(now);
                }
                if points.len() > 1 {
                    p.add(egui::Shape::line(
                        points,
                        Stroke::new(
                            if linked { 3.2 } else { 2.0 },
                            if a.area.is_output() {
                                pal.live
                            } else {
                                pal.blue
                            },
                        ),
                    ));
                }
                if let Some(st) = scrub_t
                    && st >= start
                    && st <= end
                {
                    p.vline(x(st), r.y_range(), Stroke::new(2.0, pal.amber));
                }
                response
                    .on_hover_text(
                        "Clique no nome para ir à rede no Ladder; clique na onda para voltar no tempo",
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
            }
        });
        if let Some(a) = hovered {
            self.next_hovered_address = Some(a);
        }
        if let Some(a) = jump {
            self.jump_to_address(a);
        }
        if let Some(t) = clicked_t
            && !self.timeline.is_empty()
        {
            self.scrub_to_time(t);
        }
    }

    pub(super) fn address_label(&self, addr: Address) -> String {
        let id = self.sim.profile.format(addr);
        if let Some((name, _)) = self.sim.tags.iter().find(|(_, v)| **v == id) {
            format!("{name}  {id}")
        } else {
            id
        }
    }

    pub(super) fn observe_tag(&mut self, token: &str) -> Result<(), String> {
        let group = structured::base(token);
        if !self.structured.watch.contains_key(token) {
            let a = clp_ladder::resolve_typed_with_index(
                &self.sim.profile,
                &self.sim.tags,
                &self.sim.udts,
                token,
                &|a| self.sim.plc.memory.read(a),
            )
            .map_err(|e| e.to_string())?;
            self.history.entry(a).or_default();
            self.additional_watch.insert(a);
        }
        self.structured.collapsed.remove(group);
        Ok(())
    }

    fn release_forces(&mut self) {
        let active: Vec<_> = self
            .sim
            .profile
            .memory
            .addresses()
            .filter(|&a| self.sim.plc.memory.forced(a).is_some())
            .collect();
        for address in active {
            self.force(address, None);
        }
    }

    fn watch(&mut self, ui: &mut Ui) {
        if self.sim.tags != self.editor.project.tags
            || self.sim.udts != self.editor.project.udts
            || self.sim.profile != self.editor.project.profile
        {
            ui.label("As tags mudaram. Compile o programa para atualizar a observação.");
            if ui.button("Liberar todas as forças").clicked() {
                self.release_forces();
            }
            if ui.button("Validar e compilar").clicked() {
                self.recompile();
            }
            return;
        }
        let p = palette(ui);
        let watch_assist = edit::assist_operands(
            "NO",
            &self.watch_input,
            &self.sim.profile,
            &self.sim.tags,
            &self.sim.udts,
        );
        ui.horizontal(|ui| {
            let mut input = TextEdit::singleline(&mut self.watch_input)
                .hint_text("Endereço ou símbolo")
                .desired_width(160.0);
            if watch_assist.invalid.is_some() {
                input = input.text_color(p.red);
            }
            let field = ui.add(input);
            if watch_assist.invalid.is_some() {
                ui.painter().rect_stroke(
                    field.rect,
                    4.0,
                    Stroke::new(1.5, p.red),
                    egui::StrokeKind::Outside,
                );
            }
            if field.has_focus()
                && !watch_assist.suggestions.is_empty()
                && !self.watch_input.trim().is_empty()
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Tab))
            {
                self.watch_input = watch_assist.suggestions[0].0.clone();
            }
            if ui.button("Observar").clicked()
                || (field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
            {
                let token = self.watch_input.trim().to_owned();
                let result = self.observe_tag(&token);
                if self.record_result(result).is_some() {
                    self.watch_input.clear();
                }
            }
            if ui.button("Liberar todas as forças").clicked() {
                self.release_forces();
            }
        });
        if !self.watch_input.trim().is_empty() {
            if let Some(bad) = &watch_assist.invalid {
                ui.label(
                    RichText::new(format!("Endereço inválido: {bad}"))
                        .size(12.0)
                        .color(p.red),
                );
            } else if !watch_assist.suggestions.is_empty()
                && self.sim.variable(self.watch_input.trim()).is_err()
            {
                ui.horizontal_wrapped(|ui| {
                    for (insert, caption) in watch_assist.suggestions.iter().take(6) {
                        if ui.small_button(caption).clicked() {
                            self.watch_input = insert.clone();
                        }
                    }
                });
            }
        }
        ScrollArea::both().id_salt("watch").show(ui, |ui| {
            egui::Grid::new("watch-grid")
                .num_columns(6)
                .min_col_width(90.0)
                .striped(true)
                .show(ui, |ui| {
                    let p = palette(ui);
                    for title in [
                        "Variável",
                        "Tipo",
                        "Imagem",
                        "Campo",
                        "Forçamento",
                        "Gráfico",
                    ] {
                        ui.label(label(title, 12.0, p.sub));
                    }
                    ui.end_row();
                    let mut list = Vec::new();
                    let mut grouped = BTreeSet::new();
                    let scalars: BTreeSet<_> = self
                        .sim
                        .tags
                        .values()
                        .filter_map(|v| self.sim.profile.address(v).ok())
                        .collect();
                    for (name, items) in &self.structured.watch {
                        grouped.extend(items.iter().map(|(_, a)| *a));
                        list.push((name.clone(), None));
                        if !self.structured.collapsed.contains(name) {
                            list.extend(items.iter().map(|(member, a)| {
                                (
                                    format!("  {member}  {}", self.sim.profile.format(*a)),
                                    Some(*a),
                                )
                            }));
                        }
                    }
                    list.extend(
                        self.history
                            .keys()
                            .filter(|a| !grouped.contains(a) || scalars.contains(a))
                            .map(|a| (self.address_label(*a), Some(*a))),
                    );
                    let mut jump = None;
                    for (name, address) in list {
                        let Some(a) = address else {
                            let collapsed = self.structured.collapsed.contains(&name);
                            let arrow = if collapsed { "+" } else { "−" };
                            if ui.small_button(format!("{arrow} {name}")).clicked() {
                                if collapsed {
                                    self.structured.collapsed.remove(&name);
                                } else {
                                    self.structured.collapsed.insert(name.clone());
                                }
                            }
                            ui.label(self.sim.tags.get(&name).map_or("", String::as_str));
                            for _ in 0..4 {
                                ui.label("");
                            }
                            ui.end_row();
                            continue;
                        };
                        let Ok(value) = self.sim.plc.memory.read(a) else {
                            continue;
                        };
                        let field = self.sim.plc.memory.field(a).ok();
                        let diverges = (a.area.is_input() || a.area.is_output())
                            && field.is_some_and(|f| f != value);
                        let linked = self
                            .hovered_address
                            .is_some_and(|h| grid::same_instance(a, h));
                        let mut text = RichText::new(name).monospace();
                        if linked {
                            text = text.color(p.blue).strong();
                        }
                        let resp = ui
                            .add(egui::Label::new(text).sense(Sense::click()))
                            .on_hover_text("Clique para ir à rede no Ladder")
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if resp.hovered() {
                            self.next_hovered_address = Some(a);
                        }
                        if resp.clicked() {
                            jump = Some(a);
                        }
                        ui.label(format!("{:?}", a.area.kind()).to_uppercase());
                        let mut img_text = RichText::new(display(value)).monospace();
                        let mut fld_text =
                            RichText::new(field.map_or_else(|| "—".into(), display)).monospace();
                        if diverges {
                            img_text = img_text.color(p.amber).strong();
                            fld_text = fld_text.color(p.amber).strong();
                        }
                        let tip = if a.area.is_input() {
                            "Imagem e campo divergem (aguardando 'Ler entradas' ou forçamento)"
                        } else {
                            "Imagem e campo divergem (aguardando 'Escrever saídas' ou forçamento)"
                        };
                        let img_resp = ui.label(img_text);
                        let fld_resp = ui.label(fld_text);
                        if diverges {
                            img_resp.on_hover_text(tip);
                            fld_resp.on_hover_text(tip);
                        }
                        ui.horizontal(|ui| self.force_buttons(ui, a, value));
                        let mut selected = self.plotted.contains(&a);
                        if ui.checkbox(&mut selected, "").changed() {
                            if selected {
                                self.plotted.insert(a);
                            } else {
                                self.plotted.remove(&a);
                            }
                        }
                        ui.end_row();
                    }
                    if let Some(a) = jump {
                        self.jump_to_address(a);
                    }
                });
        });
    }

    pub(super) fn force_buttons(&mut self, ui: &mut Ui, a: Address, value: Value) {
        let forced = self.sim.plc.memory.forced(a);
        if !a.area.is_output() && !a.area.is_input() {
            ui.label("—");
            return;
        }
        let p = palette(ui);
        ui.push_id(a, |ui| {
            if let Some(v) = forced {
                ui.label(label(format!("F {}", display(v)), 12.0, p.amber));
            }
            match value {
                Value::Bool(_) => {
                    for bit in [false, true] {
                        let resp = ui.small_button(if bit { "1" } else { "0" });
                        if self.tutorial_anchors.force_btn.is_none() {
                            self.tutorial_anchors.force_btn = Some(resp.rect);
                        }
                        if resp.clicked() {
                            self.force(a, Some(Value::Bool(bit)));
                        }
                    }
                }
                Value::Real(mut v) => {
                    let id = ui.scope_id().with("analog");
                    if let Some(current) = ui.data(|d| d.get_temp::<f32>(id)) {
                        v = current;
                    }
                    if ui.add(egui::DragValue::new(&mut v).speed(0.25)).changed() {
                        ui.data_mut(|d| d.insert_temp(id, v));
                    }
                    let resp = ui.small_button("Forçar");
                    if self.tutorial_anchors.force_btn.is_none() {
                        self.tutorial_anchors.force_btn = Some(resp.rect);
                    }
                    if resp.clicked() {
                        self.force(a, Some(Value::Real(v)));
                    }
                }
                _ => {}
            }
            if forced.is_some() && ui.small_button("Liberar").clicked() {
                self.force(a, None);
            }
        });
    }

    pub(super) fn force(&mut self, a: Address, value: Option<Value>) {
        let result = if let Some(hunt) = self.hunt.active.as_mut() {
            hunt.force(&mut self.sim, a, value)
                .map_err(|e| e.to_string())
        } else {
            self.sim
                .plc
                .memory
                .force(a, value)
                .map_err(|e| e.to_string())
        };
        if self.record_result(result).is_some() {
            if value.is_some() {
                self.advance_tutorial(TutorialStep::Force);
            }
            self.log(
                format!(
                    "{} · {}",
                    self.address_label(a),
                    value.map_or_else(
                        || "forçamento removido".into(),
                        |v| format!("forçado em {}", display(v))
                    )
                ),
                false,
            );
        }
    }

    pub(super) fn exercise_toggle(&mut self) {
        if let Some((original, path)) = self.exercise.take() {
            self.open_path = path;
            self.editor.change(|p, c| {
                *p = original;
                *c = Cursor::default();
            });
        } else {
            if !self.commit_text() {
                return;
            }
            self.exercise = Some((self.editor.project.clone(), self.open_path.take()));
            self.editor.change(|p, c| {
                p.program = Diagram::default();
                *c = Cursor::default();
            });
        }
        self.page = Page::Ladder;
        self.clear_verification();
        self.recompile();
        self.mode(Mode::Program);
        self.dock = Dock::Exercise;
    }
}
