//! Visual editor for the active scenario: events and assertions without TOML/RON (D-36).
use super::*;
use clp_plant::Port;
use clp_scenario::{Action, Assertion, AssertionKind, Scalar, Scenario};

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScenarioRequest {
    None,
    Verify,
    Play,
}

fn action_label(action: Action) -> &'static str {
    match action {
        Action::Set => "Definir valor (set)",
        Action::Force => "Forçar E/S (force)",
        Action::Release => "Liberar força (release)",
        Action::Fault => "Aplicar falha (fault)",
        Action::Clear => "Limpar falha (clear)",
        Action::Ack => "Reconhecer alarme (ack)",
        Action::AckAll => "Reconhecer todos (ack_all)",
    }
}

fn assertion_label(kind: AssertionKind) -> &'static str {
    match kind {
        AssertionKind::At => "Num instante (at)",
        AssertionKind::Always => "Sempre (always)",
        AssertionKind::By => "Até o prazo (by)",
    }
}

fn target_label(target: &str) -> String {
    let caption = process::caption(target);
    if caption == target {
        target.to_owned()
    } else {
        format!("{caption} ({target})")
    }
}

fn default_value(kind: DataType) -> Scalar {
    match kind {
        DataType::Bool => Scalar::Boolean(false),
        DataType::Real => Scalar::Number(0.0),
        DataType::Int | DataType::DInt | DataType::Time => Scalar::Integer(0),
    }
}

fn fit_value(value: Option<Scalar>, kind: DataType) -> Scalar {
    match (kind, value) {
        (DataType::Bool, Some(Scalar::Boolean(bit))) => Scalar::Boolean(bit),
        (DataType::Real, Some(Scalar::Number(number))) if number.is_finite() => {
            Scalar::Number(number)
        }
        (DataType::Real, Some(Scalar::Integer(integer))) => Scalar::Number(integer as f64),
        (DataType::Int | DataType::DInt | DataType::Time, Some(Scalar::Integer(integer))) => {
            Scalar::Integer(integer)
        }
        (DataType::Int | DataType::DInt | DataType::Time, Some(Scalar::Number(number)))
            if number.is_finite() =>
        {
            Scalar::Integer(number as i64)
        }
        _ => default_value(kind),
    }
}

/// The type a target carries: a plant port wins over a tag or address with the same name.
fn target_kind(project: &Project, ports: &[Port], target: &str) -> Option<DataType> {
    if let Some(port) = ports.iter().find(|port| port.name == target) {
        return Some(port.kind());
    }
    clp_ladder::resolve_typed(&project.profile, &project.tags, &project.udts, target)
        .ok()
        .map(|address| address.area.kind())
}

fn port_faults(port: Option<&Port>) -> Vec<Fault> {
    let Some(port) = port else {
        return Vec::new();
    };
    Fault::PORT_FAULTS
        .into_iter()
        .filter(|fault| fault.allowed(port))
        .collect()
}

fn fault_options(target: &str, ports: &[Port]) -> Vec<(Fault, String)> {
    if target == "power" {
        return vec![(Fault::PowerLoss, Fault::PowerLoss.label().to_owned())];
    }
    let port = ports.iter().find(|port| port.name == target);
    port_faults(port)
        .into_iter()
        .map(|fault| {
            let label = port.map_or_else(|| fault.label().to_owned(), |p| fault.label_for(p));
            (fault, label)
        })
        .collect()
}

fn target_allowed(action: Action, project: &Project, ports: &[Port], target: &str) -> bool {
    if action == Action::AckAll {
        return target.is_empty();
    }
    if target.is_empty() {
        return false;
    }
    match action {
        Action::Fault | Action::Clear => {
            target == "power" || ports.iter().any(|port| port.name == target)
        }
        Action::Ack => project
            .alarms
            .iter()
            .any(|alarm| alarm.name.trim() == target.trim()),
        Action::AckAll => false,
        Action::Set | Action::Force | Action::Release => {
            if let Some(port) = ports.iter().find(|port| port.name == target) {
                return match action {
                    Action::Set => port.direction == Direction::Control,
                    _ => true,
                };
            }
            let Ok(address) =
                clp_ladder::resolve_typed(&project.profile, &project.tags, &project.udts, target)
            else {
                return false;
            };
            // `Simulation::event` resolves a port by its address too; SET routes wired inputs
            // through the plant command table, so sensors and actuators are not settable.
            for port in ports {
                let wired = project.wiring.get(port.name).and_then(|token| {
                    clp_ladder::resolve_typed(&project.profile, &project.tags, &project.udts, token)
                        .ok()
                });
                if wired == Some(address) {
                    return match action {
                        Action::Set => port.direction == Direction::Control,
                        _ => true,
                    };
                }
            }
            match action {
                Action::Set => {
                    address.area.is_input()
                        || (address.area.writable() && !address.area.is_output())
                }
                _ => address.area.is_input() || address.area.is_output(),
            }
        }
    }
}

fn event_targets(action: Action, project: &Project, ports: &[Port]) -> Vec<String> {
    let mut targets: Vec<String> = Vec::new();
    let mut push = |name: &str| {
        if !name.is_empty() && !targets.iter().any(|target| target == name) {
            targets.push(name.to_owned());
        }
    };
    match action {
        Action::Fault | Action::Clear => {
            for port in ports {
                push(port.name);
            }
            push("power");
        }
        Action::Ack => {
            for alarm in &project.alarms {
                push(alarm.name.trim());
            }
        }
        Action::AckAll => {}
        Action::Set | Action::Force | Action::Release => {
            for port in ports {
                if target_allowed(action, project, ports, port.name) {
                    push(port.name);
                }
            }
            for tag in project.tags.keys() {
                if target_allowed(action, project, ports, tag) {
                    push(tag);
                }
            }
        }
    }
    targets
}

fn new_event(scenario: &Scenario, ports: &[Port], project: &Project) -> Event {
    let at_ms = scenario
        .events
        .iter()
        .map(|event| event.at_ms)
        .max()
        .map_or(100.min(scenario.duration_ms), |last| {
            last.saturating_add(500).min(scenario.duration_ms)
        });
    if let Some(port) = ports
        .iter()
        .find(|port| port.direction == Direction::Control)
    {
        return Event {
            at_ms,
            action: Action::Set,
            target: port.name.to_owned(),
            value: Some(default_value(port.kind())),
            fault: None,
        };
    }
    if let Some(target) = event_targets(Action::Set, project, ports)
        .into_iter()
        .next()
    {
        let kind = target_kind(project, ports, &target).unwrap_or(DataType::Bool);
        return Event {
            at_ms,
            action: Action::Set,
            target,
            value: Some(default_value(kind)),
            fault: None,
        };
    }
    let target = event_targets(Action::Force, project, ports)
        .into_iter()
        .next()
        .unwrap_or_default();
    let kind = target_kind(project, ports, &target).unwrap_or(DataType::Bool);
    Event {
        at_ms,
        action: Action::Force,
        target,
        value: Some(default_value(kind)),
        fault: None,
    }
}

fn new_assertion(scenario: &Scenario) -> Assertion {
    Assertion {
        kind: AssertionKind::At,
        at_ms: Some(scenario.duration_ms),
        expr: String::new(),
        message: String::new(),
        hints: Vec::new(),
    }
}

#[derive(Clone)]
pub(super) struct ScenarioCheck {
    event_errors: Vec<Option<String>>,
    assertion_errors: Vec<Option<String>>,
    summary: Option<String>,
    structural_ok: bool,
}

impl ScenarioCheck {
    fn events_ok(&self) -> bool {
        self.event_errors.iter().all(Option::is_none)
    }
}

fn validation_simulation(project: &Project) -> clp_scenario::Result<Simulation> {
    let mut base = project.clone();
    let active = base.active;
    if let Some(scenario) = base.scenarios.get_mut(active) {
        scenario.events.clear();
        scenario.assertions.clear();
    }
    Simulation::new(&base)
}

fn check_scenario(project: &Project) -> ScenarioCheck {
    let scenario = match project.scenario() {
        Ok(scenario) => scenario,
        Err(error) => {
            return ScenarioCheck {
                event_errors: Vec::new(),
                assertion_errors: Vec::new(),
                summary: Some(error.to_string()),
                structural_ok: false,
            };
        }
    };
    let structural = scenario.validate();
    let structural_ok = structural.is_ok();
    let mut summary = structural.err().map(|error| error.to_string());
    let mut event_errors: Vec<Option<String>> = scenario
        .events
        .iter()
        .map(|event| {
            event
                .validate(scenario.duration_ms)
                .err()
                .map(|error| error.to_string())
        })
        .collect();
    let mut assertion_errors: Vec<Option<String>> = scenario
        .assertions
        .iter()
        .map(|assertion| {
            assertion
                .validate(scenario.duration_ms)
                .err()
                .map(|error| error.to_string())
        })
        .collect();
    match validation_simulation(project) {
        Ok(sim) => {
            for (index, event) in scenario.events.iter().enumerate() {
                if event_errors[index].is_none()
                    && let Err(error) = sim.validate_event(event)
                {
                    event_errors[index] = Some(error.to_string());
                }
            }
            for (index, assertion) in scenario.assertions.iter().enumerate() {
                if assertion_errors[index].is_none()
                    && let Err(error) = assertion.validate_expression(&sim)
                {
                    assertion_errors[index] = Some(error.to_string());
                }
            }
        }
        Err(error) => {
            if summary.is_none() {
                summary = Some(error.to_string());
            }
        }
    }
    if summary.is_none() {
        summary = event_errors
            .iter()
            .flatten()
            .next()
            .cloned()
            .or_else(|| assertion_errors.iter().flatten().next().cloned());
    }
    ScenarioCheck {
        event_errors,
        assertion_errors,
        summary,
        structural_ok,
    }
}

impl Workbench {
    fn scenario_check(&mut self) -> ScenarioCheck {
        let revision = self.editor.revision;
        if let Some((cached, check)) = &self.scenario_check
            && *cached == revision
        {
            return check.clone();
        }
        let check = check_scenario(&self.editor.project);
        self.scenario_check = Some((revision, check.clone()));
        check
    }

    pub(super) fn scenario_tab_ui(&mut self, ui: &mut Ui, p: Palette) {
        let check = self.scenario_check();
        let mut project = self.editor.project.clone();
        let active = project.active;
        if active >= project.scenarios.len() {
            ui.label("O projeto não tem um cenário ativo.");
            return;
        }
        let ports = self.sim.plant.ports().to_vec();
        let lookup = project.clone();
        let mut request = ScenarioRequest::None;

        ScrollArea::vertical()
            .id_salt("scenario-editor")
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                let scenario = &mut project.scenarios[active];
                ui.label(label("Cenário", 16.0, p.ink));
                self.explain(
                    ui,
                    "Monte os eventos (quando e o que acontece) e as verificações (o que precisa valer). Depois use Verificar ou Reproduzir cenário.",
                    12.0,
                    p.sub,
                );
                egui::CollapsingHeader::new(label(
                    "Ajustes do cenário: nome, enunciado, duração e seed",
                    12.5,
                    p.sub,
                ))
                .id_salt("scenario-details")
                .default_open(false)
                .show(ui, |ui| {
                    egui::Grid::new("scenario-details-grid")
                        .num_columns(2)
                        .spacing(vec2(8.0, 4.0))
                        .show(ui, |ui| {
                            ui.label(label("Nome", 12.5, p.sub));
                            ui.add(
                                TextEdit::singleline(&mut scenario.name)
                                    .desired_width(f32::INFINITY),
                            );
                            ui.end_row();
                            ui.label(label("Enunciado", 12.5, p.sub));
                            ui.add(
                                TextEdit::multiline(&mut scenario.description)
                                    .desired_width(f32::INFINITY)
                                    .desired_rows(2),
                            );
                            ui.end_row();
                            ui.label(label("Duração e seed", 12.5, p.sub));
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::DragValue::new(&mut scenario.duration_ms)
                                        .range(10..=600_000)
                                        .speed(100.0)
                                        .suffix(" ms"),
                                );
                                ui.label(label("Seed", 12.5, p.sub));
                                ui.add(
                                    egui::DragValue::new(&mut scenario.seed)
                                        .range(1..=999_999)
                                        .speed(1.0),
                                );
                            });
                            ui.end_row();
                        });
                });
                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    let can_verify =
                        !scenario.assertions.is_empty() && check.summary.is_none();
                    let verify = ui
                        .add_enabled(can_verify, button("Verificar", LIVE))
                        .on_hover_text(if can_verify {
                            "Roda o cenário e mostra o resultado das verificações"
                        } else if scenario.assertions.is_empty() {
                            "Adicione ao menos uma verificação para usar Verificar"
                        } else {
                            "Corrija os erros do cenário para verificar"
                        });
                    if verify.clicked() {
                        request = ScenarioRequest::Verify;
                    }
                    let can_play = !scenario.events.is_empty()
                        && check.structural_ok
                        && check.events_ok();
                    let play = ui
                        .add_enabled(can_play, button("Reproduzir cenário", p.blue))
                        .on_hover_text(if can_play {
                            "Reinicia a simulação e aplica os eventos nos tempos definidos"
                        } else if scenario.events.is_empty() {
                            "Adicione ao menos um evento para reproduzir o cenário"
                        } else {
                            "Corrija os erros do cenário para reproduzir"
                        });
                    if play.clicked() {
                        request = ScenarioRequest::Play;
                    }
                });
                if let Some(error) = &check.summary {
                    ui.colored_label(p.red, format!("Cenário incompleto: {error}"));
                }
                ui.separator();

                ui.horizontal_wrapped(|ui| {
                    ui.label(label("Eventos", 14.0, p.ink));
                    if ui.button("+ Adicionar evento").clicked() {
                        let event = new_event(scenario, &ports, &lookup);
                        scenario.events.push(event);
                    }
                });
                if scenario.events.is_empty() {
                    ui.label(
                        RichText::new(
                            "Nenhum evento ainda. Um evento define um comando, uma força ou uma falha num instante.",
                        )
                        .size(12.5)
                        .color(p.sub),
                    );
                }
                let duration = scenario.duration_ms;
                let mut remove_event = None;
                for (index, event) in scenario.events.iter_mut().enumerate() {
                    ui.push_id(("scenario-event", index), |ui| {
                        Frame::NONE
                            .fill(p.paper)
                            .stroke(Stroke::new(1.0, p.line))
                            .corner_radius(5)
                            .inner_margin(Margin::symmetric(8, 6))
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(label("Em", 12.0, p.sub));
                                    ui.add(
                                        egui::DragValue::new(&mut event.at_ms)
                                            .range(0..=duration)
                                            .speed(50.0)
                                            .suffix(" ms"),
                                    );
                                    let old_action = event.action;
                                    ComboBox::from_id_salt("event-action")
                                        .selected_text(action_label(event.action))
                                        .show_ui(ui, |ui| {
                                            for action in [
                                                Action::Set,
                                                Action::Force,
                                                Action::Release,
                                                Action::Fault,
                                                Action::Clear,
                                                Action::Ack,
                                                Action::AckAll,
                                            ] {
                                                ui.selectable_value(
                                                    &mut event.action,
                                                    action,
                                                    action_label(action),
                                                );
                                            }
                                        });
                                    if event.action != old_action {
                                        match event.action {
                                            Action::Set | Action::Force => {
                                                let kind = target_kind(
                                                    &lookup, &ports, &event.target,
                                                );
                                                event.value = Some(
                                                    kind.map_or(Scalar::Boolean(false), |k| {
                                                        fit_value(event.value, k)
                                                    }),
                                                );
                                                event.fault = None;
                                            }
                                            Action::Release => {
                                                event.value = None;
                                                event.fault = None;
                                            }
                                            Action::Fault => {
                                                event.value = None;
                                                let options =
                                                    fault_options(&event.target, &ports);
                                                event.fault = Some(
                                                    options
                                                        .first()
                                                        .map_or(Fault::PowerLoss, |(f, _)| *f),
                                                );
                                            }
                                            Action::Clear => {
                                                event.value = None;
                                                event.fault = None;
                                            }
                                            Action::Ack => {
                                                event.value = None;
                                                event.fault = None;
                                                if !lookup.alarms.iter().any(|alarm| {
                                                    alarm.name.trim() == event.target.trim()
                                                        && !event.target.is_empty()
                                                }) {
                                                    event.target = lookup
                                                        .alarms
                                                        .first()
                                                        .map(|alarm| alarm.name.trim().to_owned())
                                                        .unwrap_or_default();
                                                }
                                            }
                                            Action::AckAll => {
                                                event.value = None;
                                                event.fault = None;
                                                event.target.clear();
                                            }
                                        }
                                    }
                                    if event.action == Action::AckAll {
                                        ui.label(
                                            RichText::new("Reconhece todos os alarmes pendentes")
                                                .size(12.0)
                                                .color(p.sub),
                                        );
                                    } else {
                                        ui.label(label("Alvo", 12.0, p.sub));
                                        let mut targets =
                                            event_targets(event.action, &lookup, &ports);
                                        if !event.target.is_empty()
                                            && !targets.contains(&event.target)
                                        {
                                            targets.insert(0, event.target.clone());
                                        }
                                        let old_target = event.target.clone();
                                        ComboBox::from_id_salt("event-target")
                                            .width(150.0)
                                            .selected_text(target_label(&event.target))
                                            .show_ui(ui, |ui| {
                                                for target in &targets {
                                                    ui.selectable_value(
                                                        &mut event.target,
                                                        target.clone(),
                                                        target_label(target),
                                                    );
                                                }
                                            });
                                        let target_changed = event.target != old_target;
                                        if target_changed {
                                            match event.action {
                                                Action::Set | Action::Force => {
                                                    let kind = target_kind(
                                                        &lookup, &ports, &event.target,
                                                    );
                                                    event.value = Some(
                                                        kind.map_or(Scalar::Boolean(false), |k| {
                                                            fit_value(event.value, k)
                                                        }),
                                                    );
                                                }
                                                Action::Fault => {
                                                    let options =
                                                        fault_options(&event.target, &ports);
                                                    event.fault = Some(
                                                        options
                                                            .first()
                                                            .map_or(Fault::PowerLoss, |(f, _)| *f),
                                                    );
                                                }
                                                Action::Release
                                                | Action::Clear
                                                | Action::Ack
                                                | Action::AckAll => {}
                                            }
                                        }
                                    }
                                    if matches!(event.action, Action::Set | Action::Force) {
                                        let port =
                                            ports.iter().find(|port| port.name == event.target);
                                        let kind = target_kind(&lookup, &ports, &event.target);
                                        ui.label(label("Valor", 12.0, p.sub));
                                        match kind {
                                            Some(DataType::Bool) => {
                                                let mut bit = matches!(
                                                    event.value,
                                                    Some(Scalar::Boolean(true))
                                                );
                                                if ui.checkbox(&mut bit, "Ligado").changed() {
                                                    event.value = Some(Scalar::Boolean(bit));
                                                }
                                            }
                                            Some(DataType::Real) => {
                                                let mut number = match event.value {
                                                    Some(Scalar::Number(v)) => v,
                                                    Some(Scalar::Integer(v)) => v as f64,
                                                    _ => 0.0,
                                                };
                                                let suffix = port.map_or("", |port| port.unit);
                                                let response = ui.add(
                                                    egui::DragValue::new(&mut number)
                                                        .speed(0.1)
                                                        .suffix(suffix),
                                                );
                                                if response.changed() {
                                                    event.value = Some(Scalar::Number(number));
                                                }
                                            }
                                            Some(DataType::Int) => {
                                                let mut integer = match event.value {
                                                    Some(Scalar::Integer(v)) => v,
                                                    Some(Scalar::Number(v)) => v as i64,
                                                    _ => 0,
                                                };
                                                let response = ui.add(
                                                    egui::DragValue::new(&mut integer)
                                                        .range(i64::from(i16::MIN)..=i64::from(i16::MAX))
                                                        .speed(1.0),
                                                );
                                                if response.changed() {
                                                    event.value = Some(Scalar::Integer(integer));
                                                }
                                            }
                                            Some(DataType::DInt) => {
                                                let mut integer = match event.value {
                                                    Some(Scalar::Integer(v)) => v,
                                                    Some(Scalar::Number(v)) => v as i64,
                                                    _ => 0,
                                                };
                                                let response = ui.add(
                                                    egui::DragValue::new(&mut integer)
                                                        .range(i64::from(i32::MIN)..=i64::from(i32::MAX))
                                                        .speed(1.0),
                                                );
                                                if response.changed() {
                                                    event.value = Some(Scalar::Integer(integer));
                                                }
                                            }
                                            Some(DataType::Time) => {
                                                let mut integer = match event.value {
                                                    Some(Scalar::Integer(v)) => v,
                                                    Some(Scalar::Number(v)) => v as i64,
                                                    _ => 0,
                                                };
                                                let response = ui.add(
                                                    egui::DragValue::new(&mut integer)
                                                        .range(0..=i64::MAX)
                                                        .speed(1.0)
                                                        .suffix(" ms"),
                                                );
                                                if response.changed() {
                                                    event.value = Some(Scalar::Integer(integer));
                                                }
                                            }
                                            None => {
                                                ui.label(
                                                    RichText::new("Alvo desconhecido")
                                                        .size(12.0)
                                                        .color(p.red),
                                                );
                                            }
                                        }
                                    }
                                    if event.action == Action::Fault {
                                        let options = fault_options(&event.target, &ports);
                                        ui.label(label("Falha", 12.0, p.sub));
                                        let selected = event
                                            .fault
                                            .and_then(|fault| {
                                                options
                                                    .iter()
                                                    .find(|(option, _)| *option == fault)
                                                    .map(|(_, label)| label.clone())
                                            })
                                            .or_else(|| event.fault.map(|f| f.label().to_owned()))
                                            .unwrap_or_else(|| "Escolha a falha".into());
                                        ComboBox::from_id_salt("event-fault")
                                            .width(180.0)
                                            .selected_text(selected)
                                            .show_ui(ui, |ui| {
                                                for (fault, label) in &options {
                                                    ui.selectable_value(
                                                        &mut event.fault,
                                                        Some(*fault),
                                                        label,
                                                    );
                                                }
                                            });
                                        if let Some(current) = event.fault
                                            && !options.iter().any(|(f, _)| *f == current)
                                        {
                                            ui.colored_label(
                                                p.red,
                                                "Esta falha não é permitida neste alvo.",
                                            );
                                        }
                                    }
                                    if ui.small_button("Remover").clicked() {
                                        remove_event = Some(index);
                                    }
                                });
                                if let Some(error) =
                                    check.event_errors.get(index).and_then(Option::as_deref)
                                {
                                    ui.colored_label(p.red, error);
                                }
                            });
                    });
                }
                if let Some(index) = remove_event {
                    scenario.events.remove(index);
                }
                ui.add_space(6.0);
                ui.separator();

                ui.horizontal_wrapped(|ui| {
                    ui.label(label("Verificações", 14.0, p.ink));
                    if ui.button("+ Adicionar verificação").clicked() {
                        let assertion = new_assertion(scenario);
                        scenario.assertions.push(assertion);
                    }
                });
                if scenario.assertions.is_empty() {
                    ui.label(
                        RichText::new(
                            "Nenhuma verificação ainda. Use expressões como KM == true, TEMP >= 140.0 ou !(STOP && KM).",
                        )
                        .size(12.5)
                        .color(p.sub),
                    );
                }
                let mut remove_assertion = None;
                for (index, assertion) in scenario.assertions.iter_mut().enumerate() {
                    ui.push_id(("scenario-assertion", index), |ui| {
                        Frame::NONE
                            .fill(p.paper)
                            .stroke(Stroke::new(1.0, p.line))
                            .corner_radius(5)
                            .inner_margin(Margin::symmetric(8, 6))
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    let old_kind = assertion.kind;
                                    ComboBox::from_id_salt("assertion-kind")
                                        .selected_text(assertion_label(assertion.kind))
                                        .show_ui(ui, |ui| {
                                            for kind in [
                                                AssertionKind::At,
                                                AssertionKind::Always,
                                                AssertionKind::By,
                                            ] {
                                                ui.selectable_value(
                                                    &mut assertion.kind,
                                                    kind,
                                                    assertion_label(kind),
                                                );
                                            }
                                        });
                                    if assertion.kind != old_kind {
                                        if assertion.kind == AssertionKind::Always {
                                            assertion.at_ms = None;
                                        } else if assertion.at_ms.is_none() {
                                            assertion.at_ms = Some(duration);
                                        }
                                    }
                                    if assertion.kind != AssertionKind::Always {
                                        let mut at_ms = assertion.at_ms.unwrap_or(duration);
                                        ui.label(label(
                                            if assertion.kind == AssertionKind::By {
                                                "Até"
                                            } else {
                                                "Em"
                                            },
                                            12.0,
                                            p.sub,
                                        ));
                                        if ui
                                            .add(
                                                egui::DragValue::new(&mut at_ms)
                                                    .range(0..=duration)
                                                    .speed(50.0)
                                                    .suffix(" ms"),
                                            )
                                            .changed()
                                        {
                                            assertion.at_ms = Some(at_ms);
                                        }
                                    }
                                    if ui.small_button("Remover").clicked() {
                                        remove_assertion = Some(index);
                                    }
                                });
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(label("Expressão", 12.0, p.sub));
                                    ui.add(
                                        TextEdit::singleline(&mut assertion.expr)
                                            .desired_width(260.0)
                                            .font(egui::TextStyle::Monospace)
                                            .hint_text("Ex.: KM == true"),
                                    );
                                });
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(label("Mensagem se falhar", 12.0, p.sub));
                                    ui.add(
                                        TextEdit::singleline(&mut assertion.message)
                                            .desired_width(260.0)
                                            .hint_text("Ex.: O motor deveria permanecer ligado."),
                                    );
                                });
                                if let Some(error) = check
                                    .assertion_errors
                                    .get(index)
                                    .and_then(Option::as_deref)
                                {
                                    ui.colored_label(p.red, error);
                                }
                            });
                    });
                }
                if let Some(index) = remove_assertion {
                    scenario.assertions.remove(index);
                }
                ui.add_space(4.0);
                self.explain(
                    ui,
                    "A falha muda o que o CLP lê ou recebe; a física da planta continua. As datas e ações ficam gravadas no arquivo do projeto (.clpsim).",
                    12.0,
                    p.sub,
                );
            });

        if project != self.editor.project {
            self.editor.change(|current, _| *current = project);
        }
        match request {
            ScenarioRequest::Verify => self.verify_exercise(),
            ScenarioRequest::Play => self.play_lesson(),
            ScenarioRequest::None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clp_scenario::{Project, verify};
    use eframe::egui::epaint::ClippedShape;
    use eframe::egui::{Context, RawInput, Rect, pos2};
    use std::error::Error;

    type TestResult = Result<(), Box<dyn Error>>;

    fn frame_shapes(app: &mut Workbench, ctx: &Context, raw: RawInput) -> Vec<ClippedShape> {
        let mut output = ctx.run_ui(raw, |ui| app.show(ui));
        output.textures_delta.clear();
        output.shapes
    }

    fn frame(app: &mut Workbench, ctx: &Context, raw: RawInput) -> usize {
        frame_shapes(app, ctx, raw).len()
    }

    fn viewport_with_height(height: f32) -> RawInput {
        RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, height))),
            ..Default::default()
        }
    }

    fn viewport() -> RawInput {
        viewport_with_height(880.0)
    }

    fn tall_viewport() -> RawInput {
        viewport_with_height(2600.0)
    }

    fn click(app: &mut Workbench, ctx: &Context, title: &str) -> TestResult {
        let mut pos = None;
        for item in frame_shapes(app, ctx, tall_viewport()) {
            if let egui::Shape::Text(text) = &item.shape
                && text.galley.text() == title
            {
                pos = Some(text.visual_bounding_rect().center());
                break;
            }
        }
        let pos = match pos {
            Some(pos) => pos,
            None => {
                let texts: Vec<String> = frame_shapes(app, ctx, tall_viewport())
                    .iter()
                    .filter_map(|item| match &item.shape {
                        egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                        _ => None,
                    })
                    .collect();
                return Err(format!("Missing widget {title}; texts={texts:?}").into());
            }
        };
        for pressed in [true, false] {
            let mut raw = tall_viewport();
            raw.events = vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ];
            frame_shapes(app, ctx, raw);
        }
        Ok(())
    }

    #[test]
    fn scenario_tab_builds_verifies_and_saves_a_personal_scenario() -> TestResult {
        let mut project = new_project::template("siemens", "motor")?;
        project.scenarios[0].name = "Meu motor".into();
        project.scenarios[0].duration_ms = 500;
        let mut app = Workbench::new(project)?;
        app.reveal(Pane::Exercise);
        app.exercise_subtab = ExerciseTab::Scenario;
        let ctx = Context::default();
        Workbench::configure(&ctx);
        let raw = viewport();
        assert!(frame(&mut app, &ctx, raw.clone()) > 25);

        let ports = app.sim.plant.ports().to_vec();
        let mut scenario = app.editor.project.scenario()?.clone();
        let event = new_event(&scenario, &ports, &app.editor.project);
        assert_eq!(event.action, Action::Set);
        assert_eq!(event.target, "start");
        assert_eq!(event.value, Some(Scalar::Boolean(false)));
        scenario.events.push(Event {
            value: Some(Scalar::Boolean(true)),
            ..event
        });
        let mut assertion = new_assertion(&scenario);
        assertion.at_ms = Some(200);
        assertion.expr = "MAIN == false".into();
        assertion.message = "O motor deve seguir parado.".into();
        scenario.assertions.push(assertion);
        scenario.validate()?;
        let mut project = app.editor.project.clone();
        project.scenarios[0] = scenario.clone();
        Scenario::validate_expressions(&project)?;
        let report = verify(&project)?;
        assert_eq!(report.checks.len(), 1);
        assert!(report.passed());
        app.editor.change(|current, _| *current = project);
        assert!(!app.is_free_project());
        let saved = Project::parse_ron(&app.editor.project.to_ron()?)?;
        assert_eq!(saved.scenario()?.events, scenario.events);
        assert_eq!(saved.scenario()?.assertions, scenario.assertions);

        assert!(frame(&mut app, &ctx, raw) > 25);
        app.play_lesson();
        assert!(app.demonstration.is_some());
        assert!(!app.demonstration.as_ref().is_some_and(VecDeque::is_empty));
        app.verify_exercise();
        assert!(app.report.as_ref().is_some_and(Report::passed));
        Ok(())
    }

    #[test]
    fn scenario_tab_buttons_add_and_remove_events_and_assertions() -> TestResult {
        let mut project = new_project::template("siemens", "motor")?;
        project.scenarios[0].name = "Linha".into();
        let mut app = Workbench::new(project)?;
        app.reveal(Pane::Exercise);
        app.exercise_subtab = ExerciseTab::Scenario;
        let ctx = Context::default();
        Workbench::configure(&ctx);
        for _ in 0..3 {
            frame(&mut app, &ctx, tall_viewport());
        }
        let revision = app.editor.revision;
        click(&mut app, &ctx, "+ Adicionar evento")?;
        assert_eq!(app.editor.project.scenario()?.events.len(), 1);
        assert_eq!(app.editor.project.scenario()?.events[0].target, "start");
        assert_ne!(app.editor.revision, revision);
        click(&mut app, &ctx, "+ Adicionar verificação")?;
        assert_eq!(app.editor.project.scenario()?.assertions.len(), 1);
        assert_eq!(
            app.editor.project.scenario()?.assertions[0].at_ms,
            Some(60_000)
        );
        // The empty expression is flagged; filling it makes the scenario valid.
        let scenario = &mut app.editor.project.scenarios[0];
        assert!(
            scenario.assertions[0]
                .validate(scenario.duration_ms)
                .is_err()
        );
        scenario.assertions[0].expr = "MAIN == false".into();
        assert!(scenario.validate().is_ok());
        // Removing the first "Remover" button removes the event card.
        for _ in 0..2 {
            frame(&mut app, &ctx, tall_viewport());
        }
        click(&mut app, &ctx, "Remover")?;
        assert_eq!(app.editor.project.scenario()?.events.len(), 0);
        assert_eq!(app.editor.project.scenario()?.assertions.len(), 1);
        app.editor.history(true);
        assert_eq!(app.editor.project.scenario()?.events.len(), 1);
        Ok(())
    }

    #[test]
    fn ack_actions_use_project_alarm_names_and_accept_expressions() -> TestResult {
        use clp_scenario::{AlarmConfig, AlarmPriority};
        let app = Workbench::from_lesson("motor")?;
        let mut project = app.editor.project.clone();
        project.alarms.push(AlarmConfig {
            name: "Sobrecarga".into(),
            message: "Motor em sobrecarga".into(),
            priority: AlarmPriority::High,
            tag: "THERMAL".into(),
        });
        let ports = clp_scenario::Simulation::new(&project)?
            .plant
            .ports()
            .to_vec();
        assert!(target_allowed(Action::Ack, &project, &ports, "Sobrecarga"));
        assert!(!target_allowed(Action::Ack, &project, &ports, "Outra"));
        assert_eq!(
            event_targets(Action::Ack, &project, &ports),
            vec!["Sobrecarga"]
        );
        assert!(target_allowed(Action::AckAll, &project, &ports, ""));
        assert!(event_targets(Action::AckAll, &project, &ports).is_empty());
        let ack = Event {
            at_ms: 100,
            action: Action::Ack,
            target: "Sobrecarga".into(),
            value: None,
            fault: None,
        };
        project.scenarios[0].events.push(ack);
        project.scenarios[0].assertions.push(Assertion {
            kind: AssertionKind::At,
            at_ms: Some(200),
            expr: r#"alarm["Sobrecarga"].active == false && alarms.pending == 0"#.into(),
            message: String::new(),
            hints: Vec::new(),
        });
        Scenario::validate_expressions(&project)?;
        let check = check_scenario(&project);
        assert!(check.summary.is_none(), "{:?}", check.summary);
        assert!(check.events_ok());
        Ok(())
    }

    #[test]
    fn editor_target_and_fault_choices_follow_the_plant() -> TestResult {
        let app = Workbench::from_lesson("tank")?;
        let project = &app.editor.project;
        let ports = app.sim.plant.ports().to_vec();
        assert_eq!(target_kind(project, &ports, "level"), Some(DataType::Real));
        assert_eq!(target_kind(project, &ports, "start"), Some(DataType::Bool));
        assert_eq!(target_kind(project, &ports, "NAO_EXISTE"), None);
        let level = ports.iter().find(|port| port.name == "level");
        let labels: Vec<String> = fault_options("level", &ports)
            .into_iter()
            .map(|(_, label)| label)
            .collect();
        assert!(labels.contains(&"Travado no máximo (100 %)".into()));
        assert!(labels.contains(&"Travado no mínimo (0 %)".into()));
        assert!(labels.contains(&"Congelado no valor atual".into()));
        assert!(labels.contains(&"Fio rompido".into()));
        assert!(!labels.contains(&"Sem resposta".into()));
        assert!(level.is_some());
        assert_eq!(
            fault_options("power", &ports),
            vec![(Fault::PowerLoss, "Queda de energia".into())]
        );
        let targets = event_targets(Action::Fault, project, &ports);
        assert!(targets.contains(&"power".to_owned()));
        let set_targets = event_targets(Action::Set, project, &ports);
        assert!(set_targets.contains(&"start".to_owned()));
        assert!(set_targets.contains(&"AUTO".to_owned()));
        assert!(!set_targets.contains(&"PUMP".to_owned()));
        assert!(!set_targets.contains(&"VALVE".to_owned()));
        assert!(!set_targets.contains(&"LEVEL".to_owned()));
        let force_targets = event_targets(Action::Force, project, &ports);
        assert!(force_targets.contains(&"pump".to_owned()));
        assert!(force_targets.contains(&"PUMP".to_owned()));
        assert!(force_targets.contains(&"level".to_owned()));
        assert!(!force_targets.contains(&"AUTO".to_owned()));
        assert!(target_allowed(Action::Set, project, &ports, "start"));
        assert!(!target_allowed(Action::Set, project, &ports, "pump"));
        assert!(!target_allowed(Action::Set, project, &ports, "PUMP"));
        assert!(target_allowed(Action::Force, project, &ports, "pump"));
        Ok(())
    }

    fn texts(shapes: &[ClippedShape]) -> Vec<String> {
        shapes
            .iter()
            .filter_map(|item| match &item.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect()
    }

    fn has_text(shapes: &[ClippedShape], needle: &str) -> bool {
        texts(shapes).iter().any(|text| text.contains(needle))
    }

    #[test]
    fn invalid_expression_and_set_on_actuator_show_errors_inline() -> TestResult {
        let project = new_project::template("siemens", "motor")?;
        let mut app = Workbench::new(project)?;
        app.reveal(Pane::Exercise);
        app.exercise_subtab = ExerciseTab::Scenario;
        let ctx = Context::default();
        Workbench::configure(&ctx);
        let assertion = Assertion {
            kind: AssertionKind::At,
            at_ms: Some(100),
            expr: "MAIN &&".into(),
            message: String::new(),
            hints: vec![],
        };
        app.editor.change(|project, _| {
            project.scenarios[0].assertions.push(assertion);
            project.scenarios[0].events.push(Event {
                at_ms: 100,
                action: Action::Set,
                target: "main".into(),
                value: Some(Scalar::Boolean(true)),
                fault: None,
            });
        });
        let mut raw = tall_viewport();
        for _ in 0..2 {
            raw = tall_viewport();
            let shapes = frame_shapes(&mut app, &ctx, raw.clone());
            assert!(
                has_text(&shapes, "Cenário incompleto"),
                "{:?}",
                texts(&shapes)
            );
            assert!(
                has_text(&shapes, "Operando ausente"),
                "{:?}",
                texts(&shapes)
            );
            assert!(
                has_text(&shapes, "SET inválido em main"),
                "{:?}",
                texts(&shapes)
            );
        }
        app.editor.change(|project, _| {
            project.scenarios[0].assertions[0].expr = "NAO_EXISTE == true".into();
            project.scenarios[0].events[0].action = Action::Force;
        });
        let shapes = frame_shapes(&mut app, &ctx, raw.clone());
        assert!(has_text(&shapes, "NAO_EXISTE"), "{:?}", texts(&shapes));
        assert!(
            !has_text(&shapes, "SET inválido em main"),
            "{:?}",
            texts(&shapes)
        );
        assert!(
            has_text(&shapes, "Cenário incompleto"),
            "{:?}",
            texts(&shapes)
        );

        // Clicking Verificar through the workspace keeps the editor open on an invalid scenario.
        app.verify_exercise();
        assert_eq!(app.exercise_subtab, ExerciseTab::Scenario);
        assert!(app.report.is_none());
        app.editor.change(|project, _| {
            project.scenarios[0].assertions[0].expr = "MAIN == false".into();
        });
        let shapes = frame_shapes(&mut app, &ctx, raw);
        assert!(
            !has_text(&shapes, "Cenário incompleto"),
            "{:?}",
            texts(&shapes)
        );
        Ok(())
    }

    #[test]
    fn new_event_avoids_set_on_a_free_panel_actuator() -> TestResult {
        let mut project = Project::free("Lâmpada", "siemens")?;
        project.add_io(clp_plant::IoElement::new("lamp", clp_plant::IoKind::Lamp))?;
        let mut app = Workbench::new(project)?;
        let ports = app.sim.plant.ports().to_vec();
        let scenario = app.editor.project.scenario()?.clone();
        let event = new_event(&scenario, &ports, &app.editor.project);
        assert_eq!(event.action, Action::Force);
        assert_eq!(event.target, "lamp");
        assert_eq!(event.value, Some(Scalar::Boolean(false)));
        app.sim.validate_event(&event)?;
        event.validate(scenario.duration_ms)?;
        let targets = event_targets(Action::Set, &app.editor.project, &ports);
        assert!(!targets.contains(&"lamp".to_owned()));
        assert!(!targets.contains(&"LAMP".to_owned()));
        let force_targets = event_targets(Action::Force, &app.editor.project, &ports);
        assert!(force_targets.contains(&"lamp".to_owned()));
        app.editor.change(|project, _| {
            project.scenarios[0].events.push(event);
        });
        app.reveal(Pane::Exercise);
        app.exercise_subtab = ExerciseTab::Scenario;
        let ctx = Context::default();
        Workbench::configure(&ctx);
        let shapes = frame_shapes(&mut app, &ctx, tall_viewport());
        assert!(
            !has_text(&shapes, "Cenário incompleto"),
            "{:?}",
            texts(&shapes)
        );
        Ok(())
    }
}
