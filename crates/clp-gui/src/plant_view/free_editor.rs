//! Editor of the free I/O panel: add and remove devices and choose the address of each signal.
use crate::style::{label, palette};
use clp_plant::{ContactForm, IoElement, IoKind};
use clp_scenario::Project;
use eframe::egui::{ComboBox, DragValue, Id, TextEdit, Ui, text_edit::TextEditState};

/// Draft of the device being added, kept between frames in egui memory.
#[derive(Clone)]
struct Draft {
    name: String,
    kind: IoKind,
    error: Option<String>,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: IoKind::CATALOG[0],
            error: None,
        }
    }
}

fn family(kind: IoKind) -> usize {
    IoKind::CATALOG
        .iter()
        .position(|k| std::mem::discriminant(k) == std::mem::discriminant(&kind))
        .unwrap_or(0)
}

/// Short stem for suggested names; none of them reads as an address on any built-in profile.
fn stem(kind: IoKind) -> &'static str {
    match kind {
        IoKind::Button { .. } => "botao",
        IoKind::Switch => "chave",
        IoKind::Selector { .. } => "sel",
        IoKind::Potentiometer => "pot",
        IoKind::Lamp => "lamp",
        IoKind::Buzzer => "buzina",
        IoKind::Display => "disp",
        IoKind::Motor => "motor",
        IoKind::Cylinder { .. } => "cil",
    }
}

fn suggestion(project: &Project, kind: IoKind) -> String {
    let taken = |name: &str| {
        project.panel.as_ref().is_some_and(|panel| {
            panel
                .elements
                .iter()
                .any(|e| e.name.eq_ignore_ascii_case(name))
                || panel
                    .ports()
                    .iter()
                    .any(|p| p.name.eq_ignore_ascii_case(name))
        })
    };
    (1..)
        .map(|n| format!("{}{n}", stem(kind)))
        .find(|name| !taken(name))
        .unwrap_or_default()
}

fn wire_id(port: &str) -> Id {
    Id::unique(("free_panel_editor", "wire", port))
}

/// Draw the editor and return the changed project, if the student changed anything.
pub fn free_panel_editor(ui: &mut Ui, project: &Project) -> Option<Project> {
    let p = palette(ui);
    let id = Id::unique(("free_panel_editor", "draft"));
    let mut draft: Draft = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let mut edited = project.clone();
    let mut changed = false;
    ui.label(label("Dispositivos do painel", 15.0, p.ink));
    let elements = project
        .panel
        .as_ref()
        .map(|panel| panel.elements.clone())
        .unwrap_or_default();
    for element in &elements {
        ui.add_space(2.0);
        let remove = ui
            .horizontal(|ui| {
                ui.label(label(&element.name, 12.5, p.ink));
                ui.label(label(element.kind.label(), 10.5, p.sub));
                ui.small_button("Remover")
                    .on_hover_text("Tira o dispositivo e libera os endereços")
                    .clicked()
            })
            .inner;
        if remove && edited.remove_io(&element.name).is_ok() {
            for port in element.ports() {
                let field = wire_id(&port.name);
                ui.memory_mut(|memory| {
                    memory.surrender_focus(field);
                    memory.data.remove::<String>(field);
                    memory.data.remove::<TextEditState>(field);
                });
            }
            draft.error = None;
            changed = true;
            // Losing focus must not submit an address for a port just removed.
            continue;
        }
        ui.horizontal_wrapped(|ui| {
            for port in element.ports() {
                let current = project.wiring.get(&port.name).cloned().unwrap_or_default();
                let field = wire_id(&port.name);
                let mut text: String = ui.data(|d| d.get_temp(field)).unwrap_or(current.clone());
                ui.label(label(&port.name, 10.5, p.sub));
                let response = ui.add(
                    TextEdit::singleline(&mut text)
                        .id(field)
                        .desired_width(58.0),
                );
                if response.has_focus() {
                    ui.data_mut(|d| d.insert_temp(field, text.clone()));
                } else {
                    ui.data_mut(|d| d.remove::<String>(field));
                }
                if response.lost_focus() && text != current {
                    match edited.rewire(&port.name, text.trim()) {
                        Ok(()) => {
                            draft.error = None;
                            changed = true;
                        }
                        Err(e) => draft.error = Some(e.to_string()),
                    }
                }
            }
        });
    }
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        ComboBox::from_id_salt("free-panel-kind")
            .selected_text(draft.kind.label())
            .show_ui(ui, |ui| {
                for (i, kind) in IoKind::CATALOG.into_iter().enumerate() {
                    if ui
                        .selectable_label(family(draft.kind) == i, kind.label())
                        .clicked()
                    {
                        draft.kind = kind;
                    }
                }
            });
        let hint = suggestion(&edited, draft.kind);
        ui.add(
            TextEdit::singleline(&mut draft.name)
                .hint_text(hint.clone())
                .desired_width(90.0),
        );
        match &mut draft.kind {
            IoKind::Button { form, latching } => {
                ui.selectable_value(form, ContactForm::NormallyOpen, "NA");
                ui.selectable_value(form, ContactForm::NormallyClosed, "NF");
                ui.checkbox(latching, "Retenção");
            }
            IoKind::Selector { positions } => {
                ui.add(DragValue::new(positions).range(2..=6).suffix(" posições"));
            }
            IoKind::Cylinder { limit_switches } => {
                ui.checkbox(limit_switches, "Fins de curso");
            }
            _ => {}
        }
        if ui.button("Adicionar").clicked() {
            let name = if draft.name.trim().is_empty() {
                hint
            } else {
                draft.name.trim().to_owned()
            };
            match edited.add_io(IoElement::new(name, draft.kind)) {
                Ok(_) => {
                    draft.name.clear();
                    draft.error = None;
                    changed = true;
                }
                Err(e) => draft.error = Some(e.to_string()),
            }
        }
    });
    if let Some(error) = &draft.error {
        ui.label(label(error, 11.5, p.red));
    }
    ui.data_mut(|d| d.insert_temp(id, draft));
    changed.then_some(edited)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clp_profiles::BUILTINS;
    use eframe::egui::{Context, RawInput};

    #[test]
    fn suggested_names_are_accepted_by_every_profile() -> Result<(), Box<dyn std::error::Error>> {
        for (id, _) in BUILTINS {
            let mut project = Project::free("Nomes", id)?;
            for kind in IoKind::CATALOG {
                if kind == IoKind::Display && *id == "clic" {
                    continue;
                }
                let name = suggestion(&project, kind);
                project.add_io(IoElement::new(name.clone(), kind))?;
                assert_ne!(suggestion(&project, kind), name, "{id}: next name differs");
            }
        }
        Ok(())
    }

    #[test]
    fn an_untouched_editor_changes_nothing() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::free("Editor", "iec")?;
        project.add_io(IoElement::new("lamp1", IoKind::Lamp))?;
        let ctx = Context::default();
        let mut result = None;
        let mut out = ctx.run_ui(RawInput::default(), |ui| {
            result = free_panel_editor(ui, &project);
        });
        out.textures_delta.clear();
        assert!(result.is_none());
        Ok(())
    }
}
