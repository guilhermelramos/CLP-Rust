//! A new project owns its I/O. No lesson program, assertions or events are copied.
use super::*;
use clp_plant::{FREE, PLANTS};
use clp_scenario::{Error, Result};

const FREE_LABEL: &str = "Painel de E/S livre";

pub(super) fn template(profile: &str, plant: &str) -> Result<Project> {
    let mut project = Project::free("", profile)?;
    if plant == FREE {
        return Ok(project);
    }
    project.panel = None;
    project.scenarios[0].plant = plant.into();
    let engine = project.engine()?;
    let mut next = BTreeMap::new();
    for port in engine.ports() {
        let (area, label) = match (port.direction, port.kind()) {
            (Direction::Actuator, DataType::Real) => (Area::AnalogOutput, "saídas analógicas"),
            (Direction::Actuator, _) => (Area::Output, "saídas digitais"),
            (_, DataType::Real) => (Area::AnalogInput, "entradas analógicas"),
            _ => (Area::Input, "entradas digitais"),
        };
        let index = next.entry(area).or_insert(0);
        let address = Address::new(area, *index);
        if !project.profile.memory.contains(address) {
            return Err(Error::Invalid(format!(
                "Faltam {label} neste perfil. Escolha outro perfil ou outra planta."
            )));
        }
        *index += 1;
        let token = project.profile.format(address);
        project.wiring.insert(port.name.into(), token.clone());
        let mut tag = port.name.to_ascii_uppercase();
        if project.profile.address(&tag).is_ok() || clp_ladder::literal(&tag).is_some() {
            tag.insert_str(0, "IO_");
        }
        project.tags.insert(tag, token);
    }
    project.scenarios[0].tags.clone_from(&project.tags);
    project.scenarios[0].wiring.clone_from(&project.wiring);
    Ok(project)
}

pub(super) struct Wizard {
    name: String,
    profiles: Vec<(&'static str, String)>,
    profile: usize,
    plant: &'static str,
    draft: Result<Project>,
    focus: bool,
}

impl Wizard {
    fn new(current: &Profile) -> Result<Self> {
        let mut profiles = Vec::new();
        let mut profile = 0;
        for &(id, _) in BUILTINS {
            let model = Profile::builtin(id)?;
            if model.syntax == current.syntax {
                profile = profiles.len();
            }
            profiles.push((id, model.name));
        }
        Ok(Self {
            name: String::new(),
            draft: template(profiles[profile].0, FREE),
            profiles,
            profile,
            plant: FREE,
            focus: true,
        })
    }

    fn fields(&mut self, ui: &mut Ui) -> bool {
        let p = palette(ui);
        ui.heading("Novo projeto");
        ui.label("Comece com um programa Ladder vazio.");
        ui.add_space(6.0);
        ui.label("Nome do projeto");
        let field = ui.add(
            TextEdit::singleline(&mut self.name)
                .desired_width(f32::INFINITY)
                .hint_text("Ex. Linha de envase"),
        );
        if std::mem::take(&mut self.focus) {
            field.request_focus();
        }
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let old = (self.profile, self.plant);
        ui.label("Perfil do CLP");
        ComboBox::from_id_salt("project-profile")
            .width(ui.available_width())
            .truncate()
            .show_index(ui, &mut self.profile, self.profiles.len(), |i| {
                &self.profiles[i].1
            });
        ui.label("Planta ou painel");
        let plants = || std::iter::once((FREE, FREE_LABEL)).chain(PLANTS);
        let title = plants()
            .find(|(id, _)| *id == self.plant)
            .map_or(FREE_LABEL, |(_, name)| name);
        ComboBox::from_id_salt("project-plant")
            .width(ui.available_width())
            .truncate()
            .selected_text(title)
            .show_ui(ui, |ui| {
                for (id, name) in plants() {
                    ui.selectable_value(&mut self.plant, id, name);
                }
            });
        if old != (self.profile, self.plant) {
            self.draft = template(self.profiles[self.profile].0, self.plant);
        }
        match &self.draft {
            Err(error) => {
                ui.colored_label(p.red, error.to_string());
            }
            Ok(project) if project.panel.is_some() => {
                ui.label("Depois, adicione dispositivos e escolha os endereços.");
            }
            Ok(project) => {
                ui.label(format!(
                    "{} sinais ligados automaticamente. Confira os endereços em Tags.",
                    project.wiring.len()
                ));
            }
        }
        ui.add_space(6.0);
        let valid = !self.name.trim().is_empty() && self.draft.is_ok();
        ui.horizontal(|ui| {
            let create = ui
                .add_enabled(valid, button("Criar projeto", p.blue))
                .clicked();
            if ui.button("Cancelar").clicked() {
                ui.close();
            }
            valid && (create || enter)
        })
        .inner
    }
}

impl Workbench {
    pub(super) fn is_free_project(&self) -> bool {
        self.editor
            .project
            .scenario()
            .is_ok_and(|s| s.assertions.is_empty() && s.events.is_empty())
    }

    pub(super) fn new_project(&mut self) {
        self.wizard = self
            .record_result(Wizard::new(&self.editor.project.profile))
            .map(Box::new);
    }

    pub(super) fn new_project_ui(&mut self, ctx: &egui::Context) {
        let Some(mut wizard) = self.wizard.take() else {
            return;
        };
        if self.pending.is_some() {
            return;
        }
        let id = egui::Id::unique("new-project");
        let modal = egui::Modal::new(id)
            .area(egui::Modal::default_area(id).fade_in(false))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 42.0).clamp(180.0, 390.0));
                wizard.fields(ui)
            });
        if modal.should_close() {
            return;
        }
        if modal.inner
            && let Ok(mut project) = wizard.draft
        {
            project.scenarios[0].name = wizard.name.trim().into();
            self.request_open_then(project, None, AfterOpen::NewProject);
        } else {
            self.wizard = Some(wizard);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_templates_start_empty_and_round_trip() -> Result<()> {
        for &(profile, _) in BUILTINS {
            for (plant, _) in std::iter::once((FREE, FREE_LABEL)).chain(PLANTS) {
                let mut project = match template(profile, plant) {
                    Ok(project) => project,
                    Err(error) if profile == "clic" && plant != FREE && plant != "motor" => {
                        assert!(error.to_string().contains("Faltam"));
                        continue;
                    }
                    Err(error) => return Err(error),
                };
                project.scenarios[0].name = "Partida direta".into();
                let project = Project::parse_ron(&project.to_ron()?)?;
                assert_eq!(project.scenario()?.profile, profile);
                assert_eq!(project.scenario()?.plant, plant);
                assert!(project.scenario()?.assertions.is_empty());
                assert!(project.scenario()?.events.is_empty());
                assert!(project.program.rungs.is_empty());
                assert_eq!(project.panel.is_some(), plant == FREE);
                assert_eq!(project.wiring.len(), project.tags.len());
                let sim = Simulation::new(&project)?;
                assert_eq!(sim.plant.ports().len(), project.wiring.len());
                assert!(Workbench::new(project)?.active_lesson_id().is_none());
            }
        }
        assert!(template("clic", "tank").is_err());
        assert!(template("iec", "unknown").is_err());
        for lesson in LESSONS {
            assert_eq!(
                Workbench::from_lesson(lesson.id)?.active_lesson_id(),
                Some(lesson.id)
            );
        }
        Ok(())
    }

    #[test]
    fn project_profile_conversion_preserves_signals() -> Result<()> {
        let original = template("iec", "motor")?;
        for &(profile, _) in BUILTINS {
            let converted = original.converted(Profile::builtin(profile)?)?;
            assert_eq!(
                Simulation::new(&original)?.links,
                Simulation::new(&converted)?.links
            );
        }
        Ok(())
    }
}
