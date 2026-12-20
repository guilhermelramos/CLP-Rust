//! Hardware window: configure the rack, modules and channel parameters.
use super::*;
use clp_core::Area;
use clp_scenario::{
    AnalogRange, ChannelConfig, HARDWARE_BACKPLANE_MA, HARDWARE_DEFAULT_FILTER_MS,
    HARDWARE_MAX_FILTER_MS, HARDWARE_SLOTS, HardwareConfig, HardwareMap, HardwareModule,
    HardwareSlot, MODULE_CATALOG, ModuleKind, ModuleSpec, module_spec,
};

#[derive(Default)]
pub(super) struct HardwareWindow {
    pub open: bool,
    rack: String,
    modules: Vec<HardwareModule>,
    error: Option<String>,
    confirm_discard: bool,
}

impl HardwareWindow {
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }

    fn load(&mut self, project: &Project) {
        if let Some(config) = &project.hardware {
            self.rack.clone_from(&config.rack);
            self.modules.clone_from(&config.modules);
        } else {
            self.rack.clear();
            self.modules.clear();
        }
        self.error = None;
        self.confirm_discard = false;
    }

    fn config(&self) -> HardwareConfig {
        HardwareConfig {
            rack: self.rack.clone(),
            modules: self.modules.clone(),
        }
    }

    fn is_dirty(&self, project: &Project) -> bool {
        match &project.hardware {
            Some(config) => config.rack != self.rack || config.modules != self.modules,
            None => !self.rack.trim().is_empty() || !self.modules.is_empty(),
        }
    }

    fn add_module(&mut self) {
        let Some(slot) = (1..=HARDWARE_SLOTS)
            .find(|slot| self.modules.iter().all(|module| module.slot != *slot))
        else {
            return;
        };
        self.modules.push(HardwareModule::new(slot, "di8"));
        self.error = None;
    }
}

fn model_label(model: &str) -> String {
    module_spec(model).map_or_else(
        || model.to_owned(),
        |spec| format!("{} · {} ({} mA)", spec.id, spec.name, spec.backplane_ma),
    )
}

fn sanitize_module(module: &mut HardwareModule) {
    let Some(spec) = module_spec(&module.model) else {
        module.channels.clear();
        return;
    };
    module.channels.retain_mut(|config| {
        if config.channel == 0 || config.channel > spec.points {
            return false;
        }
        if !spec.supports_filter() {
            config.filter_ms = None;
        }
        if !spec.supports_range() {
            config.range = None;
        }
        config.filter_ms.is_some() || config.range.is_some()
    });
}

fn update_channel_override(
    module: &mut HardwareModule,
    channel: u8,
    update: impl FnOnce(&mut ChannelConfig),
) {
    let position = module
        .channels
        .iter()
        .position(|config| config.channel == channel);
    let mut config = position.map_or_else(
        || ChannelConfig::new(channel),
        |index| module.channels[index].clone(),
    );
    update(&mut config);
    let empty = config.filter_ms.is_none() && config.range.is_none();
    match (position, empty) {
        (Some(index), true) => {
            module.channels.remove(index);
        }
        (Some(index), false) => module.channels[index] = config,
        (None, false) => module.channels.push(config),
        (None, true) => {}
    }
}

fn effective_filter(module: &HardwareModule, spec: &ModuleSpec, channel: u8) -> u16 {
    module
        .channels
        .iter()
        .find(|config| config.channel == channel)
        .and_then(|config| config.filter_ms)
        .or_else(|| spec.default_filter_ms())
        .unwrap_or(HARDWARE_DEFAULT_FILTER_MS)
}

fn set_filter_override(module: &mut HardwareModule, spec: &ModuleSpec, channel: u8, value: u16) {
    let default = spec
        .default_filter_ms()
        .unwrap_or(HARDWARE_DEFAULT_FILTER_MS);
    update_channel_override(module, channel, |config| {
        config.filter_ms = (value != default).then_some(value);
    });
}

fn effective_range(module: &HardwareModule, channel: u8) -> AnalogRange {
    module
        .channels
        .iter()
        .find(|config| config.channel == channel)
        .and_then(|config| config.range)
        .unwrap_or(AnalogRange::Voltage0To10)
}

fn set_range_override(module: &mut HardwareModule, channel: u8, value: AnalogRange) {
    update_channel_override(module, channel, |config| {
        config.range = (value != AnalogRange::Voltage0To10).then_some(value);
    });
}

fn slot_addresses(slot: &HardwareSlot) -> String {
    let Some(first) = slot.channels.first() else {
        return String::new();
    };
    let last = slot.channels.last().unwrap_or(first);
    if first.token == last.token {
        first.token.clone()
    } else {
        format!("{} a {}", first.token, last.token)
    }
}

fn summary_text(map: &HardwareMap) -> String {
    format!(
        "Consumo {} / {} mA · {} módulo(s) · {} DI · {} DO · {} AI · {} AO",
        map.total_ma,
        HARDWARE_BACKPLANE_MA,
        map.slots.len(),
        map.capacity(Area::Input),
        map.capacity(Area::Output),
        map.capacity(Area::AnalogInput),
        map.capacity(Area::AnalogOutput),
    )
}

impl Workbench {
    pub(super) fn open_hardware_window(&mut self) {
        if !self.commit_text() {
            return;
        }
        self.hardware_window.load(&self.editor.project);
        self.hardware_window.open = true;
    }

    fn apply_hardware_config(&mut self, win: &mut HardwareWindow) {
        let mut next = self.editor.project.clone();
        if let Err(error) = next.set_hardware(win.config()) {
            win.error = Some(error.to_string());
            return;
        }
        let map = match next.hardware_map() {
            Ok(map) => map,
            Err(error) => {
                win.error = Some(error.to_string());
                return;
            }
        };
        if let Err(error) = Simulation::new(&next) {
            win.error = Some(error.to_string());
            return;
        }
        self.editor.change(|project, _| *project = next);
        win.error = None;
        self.log(
            format!(
                "Configuração de hardware aplicada: {} módulo(s), {} mA",
                map.slots.len(),
                map.total_ma
            ),
            false,
        );
        if !self.online {
            self.log(
                "Modo offline: hardware aplicado só ao projeto local; baixe para o CLP",
                false,
            );
        }
    }

    fn remove_hardware_config(&mut self, win: &mut HardwareWindow) {
        if self.editor.project.hardware.is_none() {
            win.error = Some("O projeto não tem configuração de hardware para remover.".into());
            return;
        }
        let mut next = self.editor.project.clone();
        next.clear_hardware();
        if let Err(error) = Simulation::new(&next) {
            win.error = Some(error.to_string());
            return;
        }
        self.editor.change(|project, _| *project = next);
        win.rack.clear();
        win.modules.clear();
        win.error = None;
        self.log("Configuração de hardware removida do projeto", false);
        if !self.online {
            self.log(
                "Modo offline: remoção aplicada só ao projeto local; baixe para o CLP",
                false,
            );
        }
    }

    pub(super) fn hardware_window_ui(&mut self, ctx: &egui::Context) {
        if !self.hardware_window.open {
            return;
        }
        let escape = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut win = std::mem::take(&mut self.hardware_window);
        let profile = self.editor.project.profile.clone();
        let project_has_hardware = self.editor.project.hardware.is_some();
        let screen = ctx.content_rect();
        let width = (screen.width() - 32.0).clamp(320.0, 720.0);
        let body_height = (screen.height() - 340.0).clamp(110.0, 420.0);
        let mut open = true;
        let mut add_module = false;
        let mut remove_module: Option<usize> = None;
        let mut apply = false;
        let mut remove_hardware = false;
        let draft_before = (win.rack.clone(), win.modules.clone());

        egui::Window::new("Hardware e rack")
            .id(egui::Id::NULL.with("hardware-window"))
            .collapsible(false)
            .resizable(true)
            .vscroll(false)
            .default_width(width)
            .open(&mut open)
            .show(ctx, |ui| {
                let p = palette(ui);
                ui.label(label(
                    format!("Perfil do CLP: {}", profile.name),
                    12.5,
                    p.sub,
                ));
                ui.label(
                    RichText::new(
                        "Aplicar altera o hardware do projeto. Em RUN, no modo online, o CLP volta para PROGRAM e é preciso baixar o projeto para o novo rack valer no CLP; no modo offline, a alteração fica no projeto local até o download.",
                    )
                    .size(12.5)
                    .color(p.sub),
                );
                ui.add_space(4.0);
                ui.label(label("Nome do rack", 12.5, p.sub));
                let _ = super::edit::initial_field(
                    ui,
                    "hardware-rack-name",
                    TextEdit::singleline(&mut win.rack)
                        .desired_width(f32::INFINITY)
                        .hint_text("Ex.: Rack da bancada"),
                );

                let validation = win.config().validate(&profile);
                ui.add_space(4.0);
                match &validation {
                    Ok(map) => {
                        ui.label(label(summary_text(map), 13.0, p.ink));
                    }
                    Err(_) if win.modules.is_empty() => {
                        ui.label(
                            RichText::new(
                                "Nenhum módulo instalado. Adicione um módulo para montar o rack; sem configuração o projeto usa toda a memória do perfil.",
                            )
                            .size(12.5)
                            .color(p.sub),
                        );
                    }
                    Err(error) => {
                        ui.label(RichText::new(error.to_string()).size(12.5).color(p.red));
                    }
                }

                ui.separator();
                ScrollArea::vertical()
                    .id_salt("hardware-window-body")
                    .max_height(body_height)
                    .show(ui, |ui| {
                        ui.label(label("Módulos instalados", 13.0, p.ink).strong());
                        let all_slots: Vec<u8> =
                            win.modules.iter().map(|module| module.slot).collect();
                        let map = validation.as_ref().ok();
                        for (index, module) in win.modules.iter_mut().enumerate() {
                            let mut remove_clicked = false;
                            egui::Frame::group(ui.style()).show(ui, |ui| {
                                ui.push_id(("hardware-module", index), |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(label("Slot", 12.0, p.sub));
                                        ComboBox::from_id_salt("slot")
                                            .selected_text(format!("Slot {}", module.slot))
                                            .width(74.0)
                                            .show_ui(ui, |ui| {
                                                for slot in 1..=HARDWARE_SLOTS {
                                                    let taken = all_slots.iter().enumerate().any(
                                                        |(other, used)| {
                                                            other != index && *used == slot
                                                        },
                                                    );
                                                    if !taken {
                                                        ui.selectable_value(
                                                            &mut module.slot,
                                                            slot,
                                                            format!("Slot {slot}"),
                                                        );
                                                    }
                                                }
                                            });
                                        ui.label(label("Modelo", 12.0, p.sub));
                                        let mut chosen = module.model.clone();
                                        ComboBox::from_id_salt("model")
                                            .selected_text(model_label(&chosen))
                                            .width(230.0)
                                            .show_ui(ui, |ui| {
                                                for spec in MODULE_CATALOG {
                                                    ui.selectable_value(
                                                        &mut chosen,
                                                        spec.id.to_owned(),
                                                        model_label(spec.id),
                                                    );
                                                }
                                            });
                                        if chosen != module.model {
                                            module.model = chosen;
                                            sanitize_module(module);
                                        }
                                        if ui
                                            .button("Remover")
                                            .on_hover_text("Remove este módulo do rack")
                                            .clicked()
                                        {
                                            remove_clicked = true;
                                        }
                                    });
                                    if let Some(spec) = module_spec(&module.model) {
                                        let detail = map
                                            .and_then(|map| {
                                                map.slots.iter().find(|slot| {
                                                    slot.slot == module.slot
                                                        && slot.model == module.model
                                                })
                                            })
                                            .map(|slot| {
                                                format!(
                                                    "Endereços {} · {} mA",
                                                    slot_addresses(slot),
                                                    spec.backplane_ma
                                                )
                                            })
                                            .unwrap_or_else(|| {
                                                format!(
                                                    "{} canais · {} mA",
                                                    spec.points, spec.backplane_ma
                                                )
                                            });
                                        ui.label(label(detail, 12.0, p.sub));
                                        match spec.kind {
                                            ModuleKind::DigitalInput => {
                                                ui.label(label(
                                                    "Filtro dos canais (1 a 100 ms; padrão 3 ms)",
                                                    12.0,
                                                    p.sub,
                                                ));
                                                ui.horizontal_wrapped(|ui| {
                                                    for channel in 1..=spec.points {
                                                        ui.push_id(("filter", channel), |ui| {
                                                            let mut value = effective_filter(
                                                                module, spec, channel,
                                                            );
                                                            let response = ui
                                                                .add(
                                                                    egui::DragValue::new(&mut value)
                                                                        .range(1..=HARDWARE_MAX_FILTER_MS)
                                                                        .speed(1.0)
                                                                        .prefix(format!("C{channel} "))
                                                                        .suffix(" ms"),
                                                                )
                                                                .on_hover_text(format!(
                                                                    "Filtro digital do canal {channel} (1 a {HARDWARE_MAX_FILTER_MS} ms)"
                                                                ));
                                                            if response.changed() {
                                                                set_filter_override(
                                                                    module, spec, channel, value,
                                                                );
                                                            }
                                                        });
                                                    }
                                                });
                                            }
                                            ModuleKind::AnalogInput | ModuleKind::AnalogOutput => {
                                                ui.label(label("Faixa dos canais", 12.0, p.sub));
                                                ui.horizontal_wrapped(|ui| {
                                                    for channel in 1..=spec.points {
                                                        ui.push_id(("range", channel), |ui| {
                                                            let mut value =
                                                                effective_range(module, channel);
                                                            let before = value;
                                                            ComboBox::from_id_salt("range")
                                                                .selected_text(format!(
                                                                    "C{channel} · {}",
                                                                    value.label()
                                                                ))
                                                                .width(118.0)
                                                                .show_ui(ui, |ui| {
                                                                    for range in AnalogRange::ALL
                                                                    {
                                                                        ui.selectable_value(
                                                                            &mut value,
                                                                            range,
                                                                            range.label(),
                                                                        );
                                                                    }
                                                                });
                                                            if value != before {
                                                                set_range_override(
                                                                    module, channel, value,
                                                                );
                                                            }
                                                        });
                                                    }
                                                });
                                            }
                                            ModuleKind::DigitalOutput => {
                                                ui.label(label(
                                                    "Saídas digitais não têm parâmetros de canal.",
                                                    12.0,
                                                    p.sub,
                                                ));
                                            }
                                        }
                                    } else {
                                        ui.label(
                                            RichText::new(format!(
                                                "Modelo desconhecido: {}",
                                                module.model
                                            ))
                                            .size(12.0)
                                            .color(p.red),
                                        );
                                    }
                                });
                            });
                            if remove_clicked {
                                remove_module = Some(index);
                            }
                        }
                        if win.modules.is_empty() {
                            ui.label(
                                RichText::new(
                                    "Use Adicionar módulo para escolher o primeiro módulo do rack.",
                                )
                                .size(12.5)
                                .color(p.sub),
                            );
                        }
                        ui.add_space(4.0);
                        let full = win.modules.len() >= usize::from(HARDWARE_SLOTS);
                        if ui
                            .add_enabled(!full, button("Adicionar módulo", BLUE))
                            .on_hover_text("Acrescenta um módulo no primeiro slot livre")
                            .on_disabled_hover_text("Os 8 slots do rack já estão ocupados")
                            .clicked()
                        {
                            add_module = true;
                        }
                    });

                ui.separator();
                let dirty = win.is_dirty(&self.editor.project);
                if let Some(error) = &win.error {
                    ui.label(RichText::new(error).size(12.5).color(p.red));
                }
                let valid = validation.is_ok();
                let can_apply = valid && dirty;
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(can_apply, button("Aplicar configuração", BLUE))
                        .on_hover_text(
                            "Valida o rack e o uso atual de tags e fiação; grava a configuração no projeto",
                        )
                        .on_disabled_hover_text(if !valid {
                            "Corrija o rack antes de aplicar"
                        } else {
                            "A configuração atual do projeto já está aplicada"
                        })
                        .clicked()
                    {
                        apply = true;
                    }
                    if ui
                        .add_enabled(
                            project_has_hardware,
                            button("Remover configuração", BLUE),
                        )
                        .on_hover_text(
                            "Remove o rack do projeto e volta a usar toda a memória do perfil",
                        )
                        .on_disabled_hover_text(
                            "O projeto ainda não tem configuração de hardware para remover",
                        )
                        .clicked()
                    {
                        remove_hardware = true;
                    }
                });
                if !valid {
                    ui.label(
                        RichText::new(
                            "Não é possível aplicar enquanto o rack tiver erros ou nenhum módulo.",
                        )
                        .size(12.0)
                        .color(p.sub),
                    );
                } else if !dirty {
                    ui.label(
                        RichText::new(
                            "A configuração editada é igual à do projeto; ajuste o rack para aplicar.",
                        )
                        .size(12.0)
                        .color(p.sub),
                    );
                }
                if !project_has_hardware {
                    ui.label(
                        RichText::new(
                            "O projeto ainda não tem rack configurado; Remover configuração fica desabilitado.",
                        )
                        .size(12.0)
                        .color(p.sub),
                    );
                }
                if win.modules.len() >= usize::from(HARDWARE_SLOTS) {
                    ui.label(
                        RichText::new(
                            "Os 8 slots do rack estão ocupados; remova um módulo para adicionar outro.",
                        )
                        .size(12.0)
                        .color(p.sub),
                    );
                }
            });

        if win.rack != draft_before.0 || win.modules != draft_before.1 {
            win.error = None;
        }
        if add_module {
            win.add_module();
        }
        if let Some(index) = remove_module
            && index < win.modules.len()
        {
            win.modules.remove(index);
            win.error = None;
        }
        if apply {
            self.apply_hardware_config(&mut win);
        }
        if remove_hardware {
            self.remove_hardware_config(&mut win);
        }

        if win.confirm_discard {
            let p = palette_ctx(ctx);
            let modal =
                egui::Modal::new(egui::Id::unique("hardware-discard-confirm")).show(ctx, |ui| {
                    ui.heading("Descartar alterações do rack?");
                    ui.label("Há mudanças no rack que ainda não foram aplicadas ao projeto.");
                    ui.horizontal(|ui| {
                        if ui.button("Continuar editando").clicked() {
                            win.confirm_discard = false;
                        }
                        if ui.add(button("Descartar e fechar", p.red)).clicked() {
                            win.confirm_discard = false;
                            win.open = false;
                        }
                    });
                });
            if modal.should_close() {
                win.confirm_discard = false;
            }
        } else if !open || escape {
            if win.is_dirty(&self.editor.project) {
                win.confirm_discard = true;
                win.open = true;
                ctx.request_repaint();
            } else {
                win.open = false;
            }
        }
        self.hardware_window = win;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, RawInput, Rect, pos2};

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn viewport(width: usize, height: usize) -> RawInput {
        RawInput {
            screen_rect: Some(Rect::from_min_size(
                pos2(0.0, 0.0),
                vec2(width as f32, height as f32),
            )),
            ..Default::default()
        }
    }

    fn frame(
        app: &mut Workbench,
        ctx: &Context,
        events: Vec<egui::Event>,
        width: usize,
        height: usize,
    ) -> Vec<egui::epaint::ClippedShape> {
        let mut raw = viewport(width, height);
        raw.events = events;
        let mut output = ctx.run_ui(raw, |ui| app.show(ui));
        output.textures_delta.clear();
        output.shapes
    }

    fn has_text(shapes: &[egui::epaint::ClippedShape], needle: &str) -> bool {
        shapes.iter().any(|item| {
            matches!(&item.shape, egui::Shape::Text(text) if text.galley.text().contains(needle))
        })
    }

    fn all_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
        shapes
            .iter()
            .filter_map(|item| match &item.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect()
    }

    fn text_center(shapes: &[egui::epaint::ClippedShape], title: &str) -> Option<egui::Pos2> {
        shapes.iter().find_map(|item| match &item.shape {
            egui::Shape::Text(text) if text.galley.text() == title => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
    }

    fn click_at(app: &mut Workbench, ctx: &Context, pos: egui::Pos2, width: usize, height: usize) {
        for pressed in [true, false] {
            frame(
                app,
                ctx,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                width,
                height,
            );
        }
    }

    fn click(
        app: &mut Workbench,
        ctx: &Context,
        title: &str,
        width: usize,
        height: usize,
    ) -> TestResult {
        let shapes = frame(app, ctx, vec![], width, height);
        let pos = shapes
            .iter()
            .find_map(|item| match &item.shape {
                egui::Shape::Text(text) if text.galley.text() == title => {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            })
            .ok_or_else(|| format!("Missing widget {title}; texts={:?}", all_texts(&shapes)))?;
        click_at(app, ctx, pos, width, height);
        Ok(())
    }

    fn key_event(key: Key, pressed: bool) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn channel_overrides_keep_only_non_defaults_and_sanitize_on_model_change() -> TestResult {
        let mut module = HardwareModule::new(1, "di8");
        let di = module_spec("di8").ok_or("missing di8")?;
        set_filter_override(&mut module, di, 2, 10);
        assert_eq!(module.channels.len(), 1);
        assert_eq!(module.channels[0].channel, 2);
        assert_eq!(module.channels[0].filter_ms, Some(10));
        assert_eq!(effective_filter(&module, di, 2), 10);
        assert_eq!(effective_filter(&module, di, 3), 3);

        set_filter_override(&mut module, di, 2, 3);
        assert!(module.channels.is_empty());

        let mut analog = HardwareModule::new(2, "ai4");
        set_range_override(&mut analog, 1, AnalogRange::Current4To20);
        assert_eq!(analog.channels.len(), 1);
        assert_eq!(analog.channels[0].range, Some(AnalogRange::Current4To20));
        assert_eq!(effective_range(&analog, 1), AnalogRange::Current4To20);
        assert_eq!(effective_range(&analog, 2), AnalogRange::Voltage0To10);
        set_range_override(&mut analog, 1, AnalogRange::Voltage0To10);
        assert!(analog.channels.is_empty());

        set_filter_override(&mut module, di, 4, 20);
        module.model = "do4".into();
        sanitize_module(&mut module);
        assert!(module.channels.is_empty());

        let mut window = HardwareWindow::default();
        window.add_module();
        assert_eq!(window.modules.len(), 1);
        assert_eq!(window.modules[0].slot, 1);
        window.modules[0].slot = 3;
        window.add_module();
        assert_eq!(window.modules[1].slot, 1);
        Ok(())
    }

    #[test]
    fn hardware_window_edits_applies_and_removes_rack() -> TestResult {
        let mut app = Workbench::new(Project::free("Rack GUI", "siemens")?)?;
        let ctx = Context::default();
        Workbench::configure(&ctx);
        for _ in 0..3 {
            frame(&mut app, &ctx, vec![], 1100, 760);
        }
        app.execute_command(&ctx, palette::CommandAction::OpenHardware);
        assert!(app.hardware_window.open);
        for _ in 0..2 {
            frame(&mut app, &ctx, vec![], 1100, 760);
        }
        let shapes = frame(&mut app, &ctx, vec![], 1100, 760);
        let texts: Vec<String> = shapes
            .iter()
            .filter_map(|item| match &item.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        for needle in [
            "Hardware e rack",
            "Perfil do CLP",
            "Nenhum módulo instalado",
            "Adicionar módulo",
            "Aplicar configuração",
        ] {
            assert!(
                has_text(&shapes, needle),
                "missing {needle}; texts={texts:?}"
            );
        }
        assert!(has_text(
            &shapes,
            "O projeto ainda não tem rack configurado"
        ));
        assert!(has_text(&shapes, "Aplicar altera o hardware do projeto"));
        assert!(has_text(
            &shapes,
            "Em RUN, no modo online, o CLP volta para PROGRAM"
        ));

        // The rack name field receives focus when the window opens.
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::Text("Rack da bancada".into())],
            1100,
            760,
        );
        assert_eq!(app.hardware_window.rack, "Rack da bancada");

        click(&mut app, &ctx, "Adicionar módulo", 1100, 760)?;
        let shapes = frame(&mut app, &ctx, vec![], 1100, 760);
        assert!(has_text(&shapes, "di8 · 8 entradas digitais (60 mA)"));
        assert!(has_text(&shapes, "Endereços I0.0 a I0.7 · 60 mA"));
        assert!(has_text(&shapes, "Filtro dos canais"));
        assert!(has_text(&shapes, "Consumo 60 / 800 mA"));
        assert!(has_text(&shapes, "C1 "));

        click(&mut app, &ctx, "Aplicar configuração", 1100, 760)?;
        let config = app
            .editor
            .project
            .hardware
            .as_ref()
            .ok_or("hardware should be applied")?;
        assert_eq!(config.rack, "Rack da bancada");
        assert_eq!(config.modules.len(), 1);
        assert_eq!(config.modules[0].model, "di8");
        assert!(app.hardware_window.error.is_none());
        assert!(
            app.logs
                .iter()
                .any(|entry| entry.text.contains("Configuração de hardware aplicada"))
        );

        // A project with hardware can clear its rack; the draft and project stay in sync.
        click(&mut app, &ctx, "Remover configuração", 1100, 760)?;
        assert!(app.editor.project.hardware.is_none());
        let shapes = frame(&mut app, &ctx, vec![], 1100, 760);
        assert!(has_text(&shapes, "Nenhum módulo instalado"));
        assert!(app.hardware_window.modules.is_empty());
        assert!(app.hardware_window.rack.is_empty());

        // Closing without pending edits closes immediately.
        frame(
            &mut app,
            &ctx,
            vec![key_event(Key::Escape, true), key_event(Key::Escape, false)],
            1100,
            760,
        );
        assert!(!app.hardware_window.open);
        Ok(())
    }

    #[test]
    fn hardware_window_blocks_apply_on_invalid_rack_and_explains_conflicts() -> TestResult {
        let mut project = Project::free("Conflito de rack", "siemens")?;
        project.tags.insert("REMOTO".into(), "I1.0".into());
        let mut app = Workbench::new(project)?;
        let ctx = Context::default();
        Workbench::configure(&ctx);
        for _ in 0..3 {
            frame(&mut app, &ctx, vec![], 1100, 760);
        }
        app.execute_command(&ctx, palette::CommandAction::OpenHardware);
        frame(&mut app, &ctx, vec![], 1100, 760);
        click(&mut app, &ctx, "Adicionar módulo", 1100, 760)?;
        click(&mut app, &ctx, "Aplicar configuração", 1100, 760)?;
        let shapes = frame(&mut app, &ctx, vec![], 1100, 760);
        assert!(has_text(&shapes, "não cobre o endereço I1.0"));
        assert!(app.editor.project.hardware.is_none());
        assert!(app.hardware_window.error.is_some());

        // An over-budget rack disables apply and explains the error in plain text.
        app.hardware_window.modules = vec![
            HardwareModule::new(1, "ao4"),
            HardwareModule::new(2, "ao4"),
            HardwareModule::new(3, "ai4"),
            HardwareModule::new(4, "ai4"),
            HardwareModule::new(5, "do8"),
            HardwareModule::new(6, "do8"),
        ];
        for _ in 0..3 {
            frame(&mut app, &ctx, vec![], 1100, 760);
        }
        let shapes = frame(&mut app, &ctx, vec![], 1100, 760);
        assert!(
            has_text(&shapes, "excede o limite de 800 mA"),
            "texts={:?}",
            all_texts(&shapes)
        );
        assert!(
            has_text(
                &shapes,
                "Não é possível aplicar enquanto o rack tiver erros"
            ),
            "texts={:?}",
            all_texts(&shapes)
        );
        let before = app.editor.project.clone();
        let revision = app.editor.revision;
        let pos =
            text_center(&shapes, "Aplicar configuração").ok_or("missing disabled apply button")?;
        click_at(&mut app, &ctx, pos, 1100, 760);
        frame(&mut app, &ctx, vec![], 1100, 760);
        assert_eq!(app.editor.project, before);
        assert_eq!(app.editor.revision, revision);

        // Eight modules also explain why Adicionar módulo is disabled.
        app.hardware_window.modules = (1..=8)
            .map(|slot| HardwareModule::new(slot, "do4"))
            .collect();
        app.hardware_window.error = None;
        for _ in 0..3 {
            frame(&mut app, &ctx, vec![], 1100, 760);
        }
        let shapes = frame(&mut app, &ctx, vec![], 1100, 760);
        assert!(
            has_text(&shapes, "Os 8 slots do rack estão ocupados"),
            "texts={:?}",
            all_texts(&shapes)
        );
        Ok(())
    }

    #[test]
    fn hardware_window_confirms_discard_of_unsaved_edits_and_renders_narrow() -> TestResult {
        let mut project = Project::free("Rack estreito", "siemens")?;
        project.set_hardware(
            HardwareConfig::new()
                .with_rack("Bancada")
                .with_module(HardwareModule::new(1, "di8").with_filter(2, 10))
                .with_module(
                    HardwareModule::new(2, "ai4").with_range(1, AnalogRange::Current4To20),
                ),
        )?;
        let mut app = Workbench::new(project)?;
        let ctx = Context::default();
        Workbench::configure(&ctx);
        for _ in 0..3 {
            frame(&mut app, &ctx, vec![], 640, 480);
        }
        app.execute_command(&ctx, palette::CommandAction::OpenHardware);
        for _ in 0..3 {
            frame(&mut app, &ctx, vec![], 640, 480);
        }
        let shapes = frame(&mut app, &ctx, vec![], 640, 480);
        for needle in [
            "Hardware e rack",
            "Consumo 210 / 800 mA",
            "Filtro dos canais",
            "Aplicar configuração",
            "Remover configuração",
        ] {
            assert!(
                has_text(&shapes, needle),
                "missing {needle}; texts={:?}",
                all_texts(&shapes)
            );
        }

        // Edit the draft, then try to close: the discard confirmation appears first.
        app.hardware_window.rack = "Bancada nova".into();
        frame(
            &mut app,
            &ctx,
            vec![key_event(Key::Escape, true), key_event(Key::Escape, false)],
            640,
            480,
        );
        let shapes = frame(&mut app, &ctx, vec![], 640, 480);
        let shapes = if has_text(&shapes, "Descartar alterações do rack?") {
            shapes
        } else {
            frame(&mut app, &ctx, vec![], 640, 480)
        };
        assert!(app.hardware_window.open);
        assert!(app.hardware_window.confirm_discard);
        assert!(
            has_text(&shapes, "Descartar alterações do rack?"),
            "texts={:?}",
            all_texts(&shapes)
        );
        click(&mut app, &ctx, "Continuar editando", 640, 480)?;
        let shapes = frame(&mut app, &ctx, vec![], 640, 480);
        assert!(app.hardware_window.open);
        assert!(!app.hardware_window.confirm_discard);
        assert!(has_text(&shapes, "Bancada nova"));

        frame(
            &mut app,
            &ctx,
            vec![key_event(Key::Escape, true), key_event(Key::Escape, false)],
            640,
            480,
        );
        frame(&mut app, &ctx, vec![], 640, 480);
        click(&mut app, &ctx, "Descartar e fechar", 640, 480)?;
        assert!(!app.hardware_window.open);
        assert_eq!(
            app.editor
                .project
                .hardware
                .as_ref()
                .map(|config| config.rack.as_str()),
            Some("Bancada")
        );
        Ok(())
    }

    #[test]
    fn hardware_window_applies_channel_filter_and_range_overrides() -> TestResult {
        let mut app = Workbench::new(Project::free("Rack canais", "siemens")?)?;
        let ctx = Context::default();
        Workbench::configure(&ctx);
        for _ in 0..3 {
            frame(&mut app, &ctx, vec![], 1100, 760);
        }
        app.execute_command(&ctx, palette::CommandAction::OpenHardware);
        let mut win = std::mem::take(&mut app.hardware_window);
        win.modules = vec![HardwareModule::new(1, "di8"), HardwareModule::new(2, "ai4")];
        let di = *module_spec("di8").ok_or("missing di8")?;
        set_filter_override(&mut win.modules[0], &di, 2, 12);
        set_range_override(&mut win.modules[1], 1, AnalogRange::Current4To20);
        app.hardware_window = win;
        for _ in 0..3 {
            frame(&mut app, &ctx, vec![], 1100, 760);
        }
        click(&mut app, &ctx, "Aplicar configuração", 1100, 760)?;
        let map = app.editor.project.hardware_map()?;
        assert_eq!(map.total_ma, 210);
        assert_eq!(map.channel(1, 2).and_then(|ch| ch.filter_ms), Some(12));
        assert_eq!(map.channel(1, 3).and_then(|ch| ch.filter_ms), Some(3));
        assert_eq!(
            map.channel(2, 1).and_then(|ch| ch.range),
            Some(AnalogRange::Current4To20)
        );
        assert_eq!(
            map.channel(2, 2).and_then(|ch| ch.range),
            Some(AnalogRange::Voltage0To10)
        );
        let saved = app
            .editor
            .project
            .hardware
            .as_ref()
            .ok_or("missing hardware")?;
        assert_eq!(saved.modules[0].channels.len(), 1);
        assert_eq!(saved.modules[1].channels.len(), 1);
        Ok(())
    }

    #[test]
    fn hardware_window_discards_draft_on_download_and_upload() -> TestResult {
        let mut project = Project::free("Rack do CLP", "siemens")?;
        project.set_hardware(HardwareConfig {
            rack: "Rack do CLP".into(),
            modules: vec![HardwareModule::new(1, "di8")],
        })?;
        let mut app = Workbench::new(project)?;
        let ctx = Context::default();
        Workbench::configure(&ctx);
        for _ in 0..3 {
            frame(&mut app, &ctx, vec![], 1100, 760);
        }

        // Open a draft without applying it; downloading closes the window and keeps the project.
        app.execute_command(&ctx, palette::CommandAction::OpenHardware);
        assert!(app.hardware_window.open, "window did not open");
        app.hardware_window.rack = "Rascunho antigo".into();
        app.hardware_window.add_module();
        for _ in 0..2 {
            frame(&mut app, &ctx, vec![], 1100, 760);
        }
        let shapes = frame(&mut app, &ctx, vec![], 1100, 760);
        assert!(
            has_text(&shapes, "Rascunho antigo"),
            "texts={:?}",
            all_texts(&shapes)
        );
        assert_eq!(app.hardware_window.modules.len(), 2);
        app.execute_command(&ctx, palette::CommandAction::Stop);
        app.open_online_window();
        for _ in 0..2 {
            frame(&mut app, &ctx, vec![], 1100, 760);
        }
        let shapes = frame(&mut app, &ctx, vec![], 1100, 760);
        assert!(has_text(&shapes, "Online/offline e comparação"));
        click(&mut app, &ctx, "Baixar para o CLP", 1100, 760)?;
        let shapes = frame(&mut app, &ctx, vec![], 1100, 760);
        assert!(!app.hardware_window.open);
        assert!(app.hardware_window.rack.is_empty());
        assert!(app.hardware_window.modules.is_empty());
        assert!(!has_text(&shapes, "Hardware e rack"));
        assert!(!has_text(&shapes, "Rascunho antigo"));
        let downloaded = app
            .editor
            .project
            .hardware
            .as_ref()
            .ok_or("missing hardware")?;
        assert_eq!(downloaded.rack, "Rack do CLP");
        assert_eq!(downloaded.modules.len(), 1);

        // Make the local project differ from the PLC, open a stale draft and load from the PLC.
        app.editor.change(|project, _| {
            project.clear_hardware();
        });
        app.execute_command(&ctx, palette::CommandAction::OpenHardware);
        app.hardware_window.rack = "Outro rascunho".into();
        app.hardware_window.add_module();
        for _ in 0..2 {
            frame(&mut app, &ctx, vec![], 1100, 760);
        }
        let shapes = frame(&mut app, &ctx, vec![], 1100, 760);
        assert!(
            has_text(&shapes, "Outro rascunho"),
            "texts={:?}",
            all_texts(&shapes)
        );
        click(&mut app, &ctx, "Carregar do CLP", 1100, 760)?;
        let shapes = frame(&mut app, &ctx, vec![], 1100, 760);
        assert!(!app.hardware_window.open);
        assert!(app.hardware_window.rack.is_empty());
        assert!(app.hardware_window.modules.is_empty());
        assert!(!has_text(&shapes, "Hardware e rack"));
        assert!(!has_text(&shapes, "Outro rascunho"));
        let loaded = app
            .editor
            .project
            .hardware
            .as_ref()
            .ok_or("missing hardware")?;
        assert_eq!(loaded.rack, "Rack do CLP");
        assert_eq!(loaded.modules, vec![HardwareModule::new(1, "di8")]);

        // Reopening loads the uploaded project, not the old draft.
        app.online_window = false;
        app.execute_command(&ctx, palette::CommandAction::OpenHardware);
        for _ in 0..2 {
            frame(&mut app, &ctx, vec![], 1100, 760);
        }
        let shapes = frame(&mut app, &ctx, vec![], 1100, 760);
        assert!(has_text(&shapes, "Rack do CLP"));
        assert!(!has_text(&shapes, "Outro rascunho"));
        click(&mut app, &ctx, "Aplicar configuração", 1100, 760)?;
        let applied = app
            .editor
            .project
            .hardware
            .as_ref()
            .ok_or("missing hardware")?;
        assert_eq!(applied.rack, "Rack do CLP");
        assert_eq!(applied.modules, vec![HardwareModule::new(1, "di8")]);
        Ok(())
    }
}
