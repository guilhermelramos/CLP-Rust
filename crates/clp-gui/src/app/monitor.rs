use super::*;
use clp_scenario::Variable;
use eframe::egui::{Align2, FontId, Rect, Sense, pos2};
use egui_plot::{Line, Plot, VLine};

/// Trigger edge of the oscilloscope trace.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum ScopeTrigger {
    Free,
    Rising,
    Falling,
}

impl ScopeTrigger {
    fn label(self) -> &'static str {
        match self {
            Self::Free => "Livre",
            Self::Rising => "Subida (0→1)",
            Self::Falling => "Descida (1→0)",
        }
    }

    fn crossing(self, previous: f64, current: f64, threshold: f64) -> bool {
        match self {
            Self::Free => false,
            Self::Rising => previous < threshold && current >= threshold,
            Self::Falling => previous >= threshold && current < threshold,
        }
    }
}

/// Time windows offered by the oscilloscope time base, in seconds.
const SCOPE_WINDOWS: [f64; 5] = [1.0, 2.0, 5.0, 10.0, 15.0];
const SCOPE_SAMPLES: usize = 1500;

impl Workbench {
    pub(super) fn prepare_monitor(&mut self) {
        self.refresh_monitor(false);
        self.focus_default_monitor();
    }

    /// Refreshes the observed signals after an online edit, keeping the samples already
    /// collected for signals that remain watched.
    pub(super) fn refresh_monitor_live(&mut self) {
        self.refresh_monitor(true);
    }

    fn refresh_monitor(&mut self, keep_history: bool) {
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
        let mut old = if keep_history {
            std::mem::take(&mut self.history)
        } else {
            BTreeMap::new()
        };
        self.history = watch
            .iter()
            .map(|a| (*a, old.remove(a).unwrap_or_default()))
            .collect();
        if let Some(source) = self.scope_source
            && !watch.contains(&source)
        {
            self.scope_source = None;
            self.scope_capture = None;
            self.scope_frozen.clear();
            self.scope_armed = false;
        }
        if !keep_history {
            self.scope_capture = None;
            self.scope_frozen.clear();
            self.scope_armed =
                self.scope_trigger != ScopeTrigger::Free && self.scope_source.is_some();
        } else {
            self.scope_frozen
                .retain(|address, _| watch.contains(address));
        }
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
    }

    /// A project with only digital signals opens on the bit diagram instead of the trend.
    pub(super) fn focus_default_monitor(&mut self) {
        if self.history.keys().all(|a| a.area.kind() == DataType::Bool) {
            self.focus(Pane::Bits);
        }
    }

    pub(super) fn sample(&mut self) {
        let t = self.sim.now_ms as f64 / 1000.0;
        let trigger = self.scope_trigger;
        let source = self.scope_source;
        let armed = self.scope_armed;
        let level = self.scope_level;
        let mut fired = false;
        for (address, history) in &mut self.history {
            if let Ok(v) = self.sim.plc.memory.read(*address) {
                let value = v.as_number();
                let previous = history.back().map(|point| point[1]);
                history.push_back([t, value]);
                if history.len() > SCOPE_SAMPLES {
                    history.pop_front();
                }
                if armed
                    && source == Some(*address)
                    && let Some(previous) = previous
                {
                    let threshold = if address.area.kind() == DataType::Bool {
                        0.5
                    } else if level.is_finite() {
                        level
                    } else {
                        0.5
                    };
                    fired |= trigger.crossing(previous, value, threshold);
                }
            }
        }
        if fired {
            self.scope_armed = false;
            self.scope_capture = Some(t);
            // Freeze a snapshot of the trace: live sampling keeps rolling the ring buffer,
            // but the captured window must stay intact until Rearmar/Limpar traço.
            self.scope_frozen = self.history.clone();
            self.log(
                format!("Disparo do osciloscópio capturado em {t:.3} s"),
                false,
            );
        }
    }

    /// Data source drawn for a channel: the frozen snapshot while a trigger is held, else
    /// the live history buffer.
    pub(super) fn scope_history(&self, address: Address) -> Option<&VecDeque<[f64; 2]>> {
        if self.scope_capture.is_some() {
            self.scope_frozen.get(&address)
        } else {
            self.history.get(&address)
        }
    }

    /// Visible time range of the oscilloscope in seconds: `(left, right, live_or_capture_end)`.
    pub(super) fn scope_bounds(&self) -> (f64, f64, f64) {
        let window = self.scope_window_s.clamp(0.1, 60.0);
        if let Some(t) = self.scope_capture {
            let left = (t - window * 0.6).max(0.0);
            return (left, left + window, t);
        }
        let end = self.sim.now_ms as f64 / 1000.0;
        let right = end.max(window);
        (right - window, right, end)
    }

    fn arm_scope(&mut self) {
        self.scope_capture = None;
        self.scope_frozen.clear();
        self.scope_armed = self.scope_trigger != ScopeTrigger::Free && self.scope_source.is_some();
    }

    fn clear_scope_trace(&mut self) {
        for points in self.history.values_mut() {
            points.clear();
        }
        self.arm_scope();
    }

    pub(super) fn events_panel(&mut self, ui: &mut Ui) {
        let p = palette(ui);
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

    pub(super) fn trend(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        let sources: Vec<Address> = self.history.keys().copied().collect();
        let selected_source = self
            .scope_source
            .map(|a| self.address_label(a))
            .unwrap_or_else(|| "—".to_owned());
        let source_is_bool = self
            .scope_source
            .is_some_and(|a| a.area.kind() == DataType::Bool);
        let default_source = self
            .plotted
            .iter()
            .copied()
            .find(|a| a.area.kind() == DataType::Bool)
            .or_else(|| self.plotted.iter().next().copied())
            .or_else(|| self.history.keys().next().copied());
        let mut clear_trace = false;
        let mut rearm = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Osciloscópio").strong().color(p.ink));
            ui.separator();
            ui.label(RichText::new("Janela").size(12.0).color(p.sub))
                .on_hover_text(
                    "O buffer guarda até 1.500 amostras por canal; em scans muito rápidos, a janela efetiva fica limitada a esse histórico.",
                );
            ComboBox::from_id_salt("scope-window")
                .selected_text(format!("{:.0} s", self.scope_window_s))
                .width(62.0)
                .show_ui(ui, |ui| {
                    for window in SCOPE_WINDOWS {
                        ui.selectable_value(
                            &mut self.scope_window_s,
                            window,
                            format!("{window:.0} s"),
                        );
                    }
                });
            ui.separator();
            ui.label(RichText::new("Disparo").size(12.0).color(p.sub));
            ComboBox::from_id_salt("scope-trigger")
                .selected_text(self.scope_trigger.label())
                .width(118.0)
                .show_ui(ui, |ui| {
                    for trigger in [
                        ScopeTrigger::Free,
                        ScopeTrigger::Rising,
                        ScopeTrigger::Falling,
                    ] {
                        if ui
                            .selectable_label(self.scope_trigger == trigger, trigger.label())
                            .clicked()
                            && self.scope_trigger != trigger
                        {
                            self.scope_trigger = trigger;
                            if trigger == ScopeTrigger::Free {
                                self.scope_capture = None;
                                self.scope_armed = false;
                            } else {
                                if self.scope_source.is_none() {
                                    self.scope_source = default_source;
                                    if let Some(source) = default_source {
                                        self.plotted.insert(source);
                                    }
                                }
                                self.arm_scope();
                            }
                        }
                    }
                });
            if self.scope_trigger != ScopeTrigger::Free {
                ui.label(RichText::new("Canal").size(12.0).color(p.sub));
                ComboBox::from_id_salt("scope-source")
                    .selected_text(selected_source)
                    .width(104.0)
                    .show_ui(ui, |ui| {
                        for &addr in &sources {
                            let label = self.address_label(addr);
                            if ui
                                .selectable_label(self.scope_source == Some(addr), label)
                                .clicked()
                            {
                                self.scope_source = Some(addr);
                                self.plotted.insert(addr);
                                self.arm_scope();
                            }
                        }
                    });
                if self.scope_source.is_some() && !source_is_bool {
                    ui.label(RichText::new("Nível").size(12.0).color(p.sub));
                    ui.add(
                        egui::DragValue::new(&mut self.scope_level)
                            .speed(0.1)
                            .max_decimals(2)
                            .range(-1.0e6..=1.0e6),
                    );
                    if !self.scope_level.is_finite() {
                        self.scope_level = 0.5;
                    }
                }
                match (self.scope_source, self.scope_capture) {
                    (None, _) => {
                        ui.label(RichText::new("Escolha o canal").size(12.0).color(p.amber));
                    }
                    (Some(_), Some(t)) => {
                        ui.label(
                            RichText::new(format!("Disparado em {t:.3} s"))
                                .size(12.0)
                                .color(p.live),
                        );
                        if ui.button("Rearmar").clicked() {
                            rearm = true;
                        }
                    }
                    (Some(_), None) if self.scope_armed => {
                        ui.label(
                            RichText::new("Aguardando disparo")
                                .size(12.0)
                                .color(p.amber),
                        );
                    }
                    _ => {}
                }
            }
            if ui.button("Limpar traço").clicked() {
                clear_trace = true;
            }
        });
        if clear_trace {
            self.clear_scope_trace();
        }
        if rearm {
            self.arm_scope();
        }
        let h = ui.available_height().max(45.0);
        let w = (ui.available_width() - 260.0).max(100.0);
        let (left, right, _) = self.scope_bounds();
        let capture = self.scope_capture;
        let has_bool = self.plotted.iter().any(|a| a.area.kind() == DataType::Bool);
        let scrub_time = self.inspected_time_ms().map(|ms| ms as f64 / 1000.0);
        let mut clicked_time = None;
        ui.horizontal_top(|ui| {
            let mut builder = Plot::new(("trend", self.editor.project.active, self.compiled))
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
                .show_background(false);
            if has_bool {
                builder = builder.include_y(1.0);
            }
            let plot_resp = builder.show(ui, |plot| {
                plot.set_plot_bounds_x(left..=right);
                let any_linked = self
                    .hovered_address
                    .is_some_and(|h| self.plotted.iter().any(|&a| grid::same_instance(a, h)));
                for (i, a) in self.plotted.iter().enumerate() {
                    if let Some(data) = self.scope_history(*a) {
                        let points =
                            scope_points(data, left, right, a.area.kind() == DataType::Bool);
                        if points.len() < 2 {
                            continue;
                        }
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
                            Line::new(self.sim.label(*a), points)
                                .width(if active { 4.0 } else { 2.3 })
                                .color(color),
                        );
                    }
                }
                if let Some(t) = capture {
                    plot.vline(VLine::new("Disparo", t).color(p.live).width(2.0));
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
                                        let value = if let Some(s) = &snap {
                                            s.read(addr).ok()
                                        } else {
                                            self.sim.plc.memory.read(addr).ok()
                                        };
                                        let on = value.is_some_and(|v| match v {
                                            Value::Bool(bit) => bit,
                                            _ => v.as_number() != 0.0,
                                        });
                                        led(ui, on, p.chart[i % p.chart.len()]);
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

    /// Points of one channel clipped to the visible window; digital signals become square steps.
    pub(super) fn bits(&mut self, ui: &mut Ui) {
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
                let response = if self.look.long_tips() {
                    response.on_hover_text(
                        "Clique no nome para ir à rede no Ladder; clique na onda para voltar no tempo",
                    )
                } else {
                    response
                };
                response.on_hover_cursor(egui::CursorIcon::PointingHand);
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
        if let Some(label) = self.sim.internal_instances.label(addr) {
            return label;
        }
        let id = self.sim.profile.format(addr);
        if let Some((name, _)) = self.sim.tags.iter().find(|(_, v)| **v == id) {
            format!("{name}  {id}")
        } else {
            id
        }
    }

    // A whole array or UDT expands its group instead of adding a single address.
    fn watch_target(&self, token: &str) -> Result<Option<Address>, String> {
        if self.structured.watch.contains_key(token) {
            return Ok(None);
        }
        match self.sim.variable(token).map_err(|e| e.to_string())? {
            Variable::Address(a) => Ok(Some(a)),
            _ => Err(format!(
                "'{token}' é da planta. Informe uma tag ou endereço do CLP."
            )),
        }
    }

    pub(super) fn observe_tag(&mut self, token: &str) -> Result<Option<Address>, String> {
        let target = self.watch_target(token)?;
        if let Some(a) = target {
            self.history.entry(a).or_default();
            self.additional_watch.insert(a);
        }
        self.structured.collapsed.remove(structured::base(token));
        Ok(target)
    }

    pub(super) fn has_force_entries(&self) -> bool {
        self.sim.force_table_len() > 0 || self.forced_count() > 0
    }

    fn force_time_text(ms: u64) -> String {
        if ms >= 1000 {
            format!("{:.2} s", ms as f64 / 1000.0)
        } else {
            format!("{ms} ms")
        }
    }

    pub(super) fn release_forces(&mut self) {
        let count = self.sim.force_table_len().max(self.sim.forced_count());
        if count == 0 {
            return;
        }
        let result = self.sim.clear_forces().map_err(|e| e.to_string());
        if self.record_result(result).is_some() {
            let noun = if count == 1 {
                "forçamento removido"
            } else {
                "forçamentos removidos"
            };
            self.log(format!("Limpar todos · {count} {noun}"), false);
        }
    }

    /// Symbol column for the watch table: tag or hidden instance name, else the address itself.
    pub(super) fn watch_symbol(&self, a: Address) -> String {
        if let Some(label) = self.sim.internal_instances.label(a) {
            return label;
        }
        if let Some((name, _)) = self
            .sim
            .tags
            .iter()
            .find(|(_, v)| self.sim.profile.address(v).ok() == Some(a))
        {
            return name.clone();
        }
        self.sim.profile.format(a)
    }

    /// Consolidated global force table: every row with its enabled state,
    /// forced value, virtual instant and editable reason.
    pub(super) fn forces_panel(&mut self, ui: &mut Ui) {
        let entries = self.sim.force_table();
        let rows: Vec<_> = entries
            .iter()
            .map(|entry| {
                (
                    entry.clone(),
                    self.watch_symbol(entry.address),
                    self.sim.profile.format(entry.address),
                )
            })
            .collect();
        let active = entries.iter().filter(|entry| entry.enabled).count();
        let disabled = entries.len() - active;
        let p = palette(ui);
        ui.horizontal_wrapped(|ui| {
            ui.label(label("Tabela global de forçamentos", 15.0, p.ink));
            ui.label(label(
                format!("{active} ativo(s) · {disabled} desativado(s)"),
                12.0,
                p.sub,
            ));
            ui.separator();
            ui.label(label("Motivo", 12.0, p.sub));
            ui.add(
                TextEdit::singleline(&mut self.force_reason)
                    .hint_text("Ex.: sensor travado")
                    .desired_width(160.0),
            )
            .on_hover_text("Motivo gravado nos próximos forçamentos manuais");
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(disabled > 0, egui::Button::new("Ativar todos"))
                .on_hover_text("Reaplica todos os forçamentos desativados")
                .clicked()
            {
                self.set_all_forces_enabled(true);
            }
            if ui
                .add_enabled(active > 0, egui::Button::new("Desativar todos"))
                .on_hover_text("Suspende todos os forçamentos sem remover da tabela")
                .clicked()
            {
                self.set_all_forces_enabled(false);
            }
            if ui
                .add_enabled(!entries.is_empty(), egui::Button::new("Limpar todos"))
                .on_hover_text("Remove todos os forçamentos da tabela")
                .clicked()
            {
                self.release_forces();
            }
        });
        if rows.is_empty() {
            ui.label(
                RichText::new(
                    "Nenhum forçamento na tabela. Force uma entrada ou saída na aba Observação e força.",
                )
                .color(p.sub),
            );
            return;
        }
        let mut toggles = Vec::new();
        let mut reasons = Vec::new();
        let mut releases = Vec::new();
        let mut jump = None;
        ScrollArea::both()
            .id_salt("forces-table")
            .show(ui, |ui| {
                egui::Grid::new("forces-grid")
                    .num_columns(8)
                    .min_col_width(64.0)
                    .striped(true)
                    .show(ui, |ui| {
                        for (title, tip) in [
                            (
                                "Ativo",
                                "Marque para aplicar o forçamento; desmarque para suspendê-lo sem remover a linha",
                            ),
                            (
                                "Símbolo",
                                "Sinal forçado. Clique para ir à rede no Ladder",
                            ),
                            ("Endereço", "Endereço no perfil atual"),
                            ("Tipo", "Tipo de dado do sinal"),
                            ("Valor", "Valor forçado"),
                            (
                                "Tempo",
                                "Instante virtual do último forçamento ou reativação",
                            ),
                            ("Motivo", "Por que este ponto foi forçado (editável)"),
                            ("", "Liberar remove a linha da tabela"),
                        ] {
                            ui.label(label(title, 12.0, p.sub))
                                .on_hover_text(tip);
                        }
                        ui.end_row();
                        for (entry, symbol, address) in &rows {
                            let mut checked = entry.enabled;
                            let state_label = if checked { "Sim" } else { "Não" };
                            if ui
                                .checkbox(&mut checked, state_label)
                                .on_hover_text("Habilitar ou desabilitar este forçamento")
                                .changed()
                            {
                                toggles.push((entry.address, checked));
                            }
                            let text = RichText::new(symbol).monospace().color(if entry.enabled {
                                p.ink
                            } else {
                                p.sub
                            });
                            let symbol_resp = ui
                                .add(egui::Label::new(text).sense(Sense::click()))
                                .on_hover_text("Clique para ir à rede no Ladder")
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if symbol_resp.hovered() {
                                self.next_hovered_address = Some(entry.address);
                            }
                            if symbol_resp.clicked() {
                                jump = Some(entry.address);
                            }
                            ui.label(RichText::new(address).monospace().color(if entry.enabled {
                                p.ink
                            } else {
                                p.sub
                            }));
                            ui.label(
                                RichText::new(format!("{:?}", entry.address.area.kind()).to_uppercase())
                                    .color(if entry.enabled { p.ink } else { p.sub }),
                            );
                            let value = RichText::new(display(entry.value)).monospace();
                            let value = if entry.enabled {
                                value.color(p.amber).strong()
                            } else {
                                value.color(p.sub)
                            };
                            ui.label(value).on_hover_text(if entry.enabled {
                                "Valor forçado ativo"
                            } else {
                                "Forçamento desativado (não aplicado)"
                            });
                            ui.label(
                                RichText::new(Self::force_time_text(entry.at_ms))
                                    .monospace()
                                    .color(if entry.enabled { p.ink } else { p.sub }),
                            );
                            let mut reason = entry.reason.clone();
                            if ui
                                .add(TextEdit::singleline(&mut reason).desired_width(140.0))
                                .changed()
                            {
                                reasons.push((entry.address, reason));
                            }
                            if ui.small_button("Liberar").clicked() {
                                releases.push(entry.address);
                            }
                            ui.end_row();
                        }
                    });
            });
        if let Some(address) = jump {
            self.jump_to_address(address);
        }
        for (address, enabled) in toggles {
            self.set_force_enabled(address, enabled);
        }
        for (address, reason) in reasons {
            self.set_force_reason(address, reason);
        }
        for address in releases {
            self.force(address, None);
        }
    }

    pub(super) fn set_force_enabled(&mut self, address: Address, enabled: bool) {
        let label = self.address_label(address);
        let result = self
            .sim
            .set_force_enabled(address, enabled)
            .map_err(|error| error.to_string());
        if self.record_result(result).is_some() {
            self.log(
                format!(
                    "{label} · forçamento {}",
                    if enabled { "ativado" } else { "desativado" }
                ),
                false,
            );
        }
    }

    pub(super) fn set_all_forces_enabled(&mut self, enabled: bool) {
        let count = self
            .sim
            .force_table()
            .into_iter()
            .filter(|entry| entry.enabled != enabled)
            .count();
        if count == 0 {
            return;
        }
        let result = self
            .sim
            .set_all_forces_enabled(enabled)
            .map_err(|error| error.to_string());
        if self.record_result(result).is_some() {
            let noun = if count == 1 {
                "forçamento"
            } else {
                "forçamentos"
            };
            self.log(
                format!(
                    "Forçamentos {} · {count} {noun}",
                    if enabled { "ativados" } else { "desativados" }
                ),
                false,
            );
        }
    }

    pub(super) fn set_force_reason(&mut self, address: Address, reason: String) {
        if self
            .sim
            .force_entry(address)
            .is_some_and(|entry| entry.reason == reason)
        {
            return;
        }
        let result = self
            .sim
            .set_force_reason(address, reason)
            .map_err(|error| error.to_string());
        self.record_result(result);
    }

    pub(super) fn watch(&mut self, ui: &mut Ui) {
        if self.sim.tags != self.editor.project.tags
            || self.sim.udts != self.editor.project.udts
            || self.sim.profile != self.editor.project.profile
        {
            ui.label("As tags mudaram. Compile o programa para atualizar a observação.");
            let clear = ui
                .add_enabled(self.has_force_entries(), egui::Button::new("Limpar todos"))
                .on_hover_text("Limpar todos os forçamentos da tabela")
                .on_disabled_hover_text("Nenhum forçamento ativo");
            if clear.clicked() {
                self.release_forces();
            }
            if ui.button("Validar e compilar").clicked() {
                self.apply_edits();
            }
            return;
        }
        let p = palette(ui);
        // A short panel would spend all its height on the search row and leave no room for the
        // table; rolling search and table together keeps the table reachable instead of gone.
        const COMPACT_HEIGHT: f32 = 80.0;
        if ui.available_height() < COMPACT_HEIGHT {
            ScrollArea::both().id_salt("watch").show(ui, |ui| {
                let observed = self.watch_search(ui, p);
                self.watch_grid(ui, observed);
            });
            return;
        }
        let observed = self.watch_search(ui, p);
        ScrollArea::both().id_salt("watch").show(ui, |ui| {
            self.watch_grid(ui, observed);
        });
    }

    /// Search row of the watch table; returns a newly observed address, if any.
    fn watch_search(&mut self, ui: &mut Ui, p: Palette) -> Option<Address> {
        let token = self.watch_input.trim();
        let watch_assist = if token.is_empty() || self.watch_target(token).is_ok() {
            edit::OperandAssist::default()
        } else {
            edit::assist_operands(
                "NO",
                token,
                &self.sim.profile,
                &self.sim.tags,
                &self.sim.udts,
            )
        };
        let mut observed = None;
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
                if let Some(address) = self.record_result(result) {
                    observed = address;
                    self.watch_input.clear();
                }
            }
            let clear = ui
                .add_enabled(self.has_force_entries(), egui::Button::new("Limpar todos"))
                .on_hover_text("Limpar todos os forçamentos da tabela")
                .on_disabled_hover_text("Nenhum forçamento ativo");
            if clear.clicked() {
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
            } else if !watch_assist.suggestions.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for (insert, caption) in watch_assist.suggestions.iter().take(6) {
                        if ui.small_button(caption).clicked() {
                            self.watch_input = insert.clone();
                        }
                    }
                });
            }
        }
        observed
    }

    /// Table of the watch panel: one row per observed signal (drawn inside the caller's scroll).
    fn watch_grid(&mut self, ui: &mut Ui, observed: Option<Address>) {
        egui::Grid::new("watch-grid")
            .num_columns(7)
            .min_col_width(90.0)
            .striped(true)
            .show(ui, |ui| {
                let p = palette(ui);
                for (title, tip) in [
                    (
                        "Símbolo",
                        "Sinal observado. Clique para ir à rede no Ladder",
                    ),
                    ("Endereço", "Endereço no perfil atual"),
                    ("Tipo", "Tipo de dado do sinal"),
                    ("Físico", "Valor físico no campo, sem força"),
                    (
                        "Efetivo",
                        "Valor efetivo visto pelo programa, com força aplicada",
                    ),
                    ("Force", "Valor forçado ativo, ou — quando não há força"),
                    ("Gráfico", "Marque para desenhar o sinal em Tendências"),
                ] {
                    ui.label(label(title, 12.0, p.sub)).on_hover_text(tip);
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
                        list.extend(
                            items
                                .iter()
                                .map(|(member, a)| (format!("  {member}"), Some(*a))),
                        );
                    }
                }
                list.extend(
                    self.history
                        .keys()
                        .filter(|a| !grouped.contains(a) || scalars.contains(a))
                        .map(|a| (self.watch_symbol(*a), Some(*a))),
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
                        for _ in 0..5 {
                            ui.label("");
                        }
                        ui.end_row();
                        continue;
                    };
                    let Ok(effective) = self.sim.plc.memory.effective(a) else {
                        continue;
                    };
                    let physical = self.sim.plc.memory.physical(a).unwrap_or(effective);
                    let diverges =
                        (a.area.is_input() || a.area.is_output()) && physical != effective;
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
                    if observed == Some(a) {
                        resp.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
                    }
                    if resp.hovered() {
                        self.next_hovered_address = Some(a);
                    }
                    if resp.clicked() {
                        jump = Some(a);
                    }
                    ui.label(RichText::new(self.sim.profile.format(a)).monospace());
                    ui.label(format!("{:?}", a.area.kind()).to_uppercase());
                    let mut physical_text = RichText::new(display(physical)).monospace();
                    let mut effective_text = RichText::new(display(effective)).monospace();
                    if diverges {
                        physical_text = physical_text.color(p.amber).strong();
                        effective_text = effective_text.color(p.amber).strong();
                    }
                    let tip = if a.area.is_input() {
                        "Físico e Efetivo divergem (aguardando 'Ler entradas' ou força)"
                    } else {
                        "Físico e Efetivo divergem (aguardando 'Escrever saídas' ou força)"
                    };
                    let physical_resp = ui.label(physical_text);
                    let effective_resp = ui.label(effective_text);
                    if diverges {
                        physical_resp.on_hover_text(tip);
                        effective_resp.on_hover_text(tip);
                    }
                    ui.horizontal(|ui| self.force_buttons(ui, a, effective));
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
    }

    pub(super) fn force_buttons(&mut self, ui: &mut Ui, a: Address, value: Value) {
        let p = palette(ui);
        if !a.area.is_output() && !a.area.is_input() {
            if self.sim.internal_instances.base_label(a).is_some() {
                ui.label(RichText::new("Só leitura").size(12.0).color(p.sub))
                    .on_hover_text("Só é possível forçar entradas e saídas.");
            } else {
                ui.label(RichText::new("—").monospace().color(p.sub));
            }
            return;
        }
        let forced = self.sim.plc.memory.forced(a);
        ui.push_id(a, |ui| {
            let force_label =
                RichText::new(forced.map_or_else(|| "—".into(), display)).monospace();
            let force_label = if forced.is_some() {
                force_label.color(p.amber).strong()
            } else {
                force_label.color(p.sub)
            };
            let force_resp = ui.label(force_label);
            if forced.is_some() {
                force_resp.on_hover_text(
                    "Valor forçado ativo: o Efetivo segue este valor até você clicar em Liberar ou Limpar todos",
                );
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
            let reason = self.force_reason.trim().to_owned();
            let reason = if reason.is_empty() {
                "Manual".to_owned()
            } else {
                reason
            };
            self.sim
                .force_with_reason(a, value, &reason)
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
        self.reveal(Pane::Exercise);
    }
}

pub(super) fn scope_points(
    data: &VecDeque<[f64; 2]>,
    left: f64,
    right: f64,
    digital: bool,
) -> Vec<[f64; 2]> {
    let Some(first) = data.iter().position(|p| p[0] >= left) else {
        return Vec::new();
    };
    let start = first.saturating_sub(1);
    let mut end = data.len();
    for (i, point) in data.iter().enumerate().skip(start) {
        if point[0] > right {
            end = (i + 1).min(data.len());
            break;
        }
    }
    let raw: Vec<[f64; 2]> = data.range(start..end).copied().collect();
    if !digital {
        return raw;
    }
    let mut steps = Vec::with_capacity(raw.len() * 2);
    if let Some(&first) = raw.first() {
        steps.push(first);
    }
    for pair in raw.windows(2) {
        let a = pair[0];
        let b = pair[1];
        if (a[1] >= 0.5) != (b[1] >= 0.5) {
            steps.push([b[0], a[1]]);
        }
        steps.push(b);
    }
    steps
}
