//! Structured tag editing and expansion share the compiler's address allocation.
use super::*;
use clp_ladder::{Symbols, UdtDef, UdtDefs, compile_with_udts, resolve_typed};
use clp_scenario::parse_initial_value;

pub(super) type Groups = BTreeMap<String, Vec<(String, Address)>>;

pub(super) fn groups(symbols: &Symbols) -> Groups {
    let mut groups = Groups::new();
    for (name, array) in &symbols.arrays {
        groups.insert(
            name.clone(),
            array
                .indices()
                .zip(array.addresses())
                .map(|(index, address)| (format!("{name}[{index}]"), address))
                .collect(),
        );
    }
    for (name, udt) in &symbols.udts {
        groups.insert(
            name.clone(),
            udt.fields
                .iter()
                .map(|(field, address)| (format!("{name}.{field}"), *address))
                .collect(),
        );
    }
    groups
}

pub(super) fn base(token: &str) -> &str {
    token.split_once(['[', '.']).map_or(token, |(name, _)| name)
}

pub(super) fn declaration(project: &Project, token: &str) -> bool {
    project.udts.contains_key(token.trim()) || token.to_ascii_uppercase().contains("ARRAY")
}

// Never silently detach initial values when narrowing an array or changing a field type.
pub(super) fn validate_members(
    project: &Project,
    tags: &clp_ladder::Tags,
    defs: &UdtDefs,
) -> Result<(), String> {
    compile_with_udts(&Diagram::default(), &project.profile, tags, defs)
        .map_err(|e| e.to_string())?;
    for (name, meta) in &project.tag_meta {
        if name == base(name) || !tags.contains_key(base(name)) {
            continue;
        }
        let addr = resolve_typed(&project.profile, tags, defs, name).map_err(|_| {
            format!("Limpe os metadados de {name} antes de remover o campo ou índice.")
        })?;
        if let Some(value) = &meta.initial {
            parse_initial_value(value, addr.area.kind()).map_err(|e| format!("{name} · {e}"))?;
        }
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct Form {
    type_name: String,
    fields: Vec<(String, DataType)>,
    error: Option<String>,
    pub watch: Groups,
    pub collapsed: BTreeSet<String>,
}

impl Form {
    fn definition(&self) -> Result<UdtDef, String> {
        let mut def = UdtDef::default();
        for (field, kind) in &self.fields {
            let field = field.trim();
            if field.is_empty() {
                return Err("Informe o nome de cada campo.".into());
            }
            if def.fields.insert(field.into(), *kind).is_some() {
                return Err(format!("Campo repetido · {field}"));
            }
        }
        Ok(def)
    }
}

fn kind_picker(ui: &mut Ui, kind: &mut DataType) {
    ComboBox::from_id_salt("kind")
        .width(78.0)
        .selected_text(format!("{kind:?}").to_uppercase())
        .show_ui(ui, |ui| {
            for value in [
                DataType::Bool,
                DataType::Int,
                DataType::DInt,
                DataType::Real,
                DataType::Time,
            ] {
                ui.selectable_value(kind, value, format!("{value:?}").to_uppercase());
            }
        });
}

impl Workbench {
    pub(super) fn save_definition(&mut self) -> Result<(), String> {
        let name = self.structured.type_name.trim();
        if name.is_empty() {
            return Err("Informe o nome do tipo.".into());
        }
        let mut defs = self.editor.project.udts.clone();
        defs.insert(name.to_owned(), self.structured.definition()?);
        validate_members(&self.editor.project, &self.editor.project.tags, &defs)?;
        self.editor.change(|project, _| project.udts = defs);
        self.references = build_references(&self.editor.project);
        self.log(format!("Tipo {name} salvo"), false);
        Ok(())
    }

    pub(super) fn udt_editor(&mut self, ui: &mut Ui) {
        ui.collapsing("Tipos personalizados (UDT)", |ui| {
            let form = &mut self.structured;
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("+ Novo tipo").clicked() {
                    form.type_name.clear();
                    form.fields.clear();
                    form.error = None;
                }
                for (name, def) in &self.editor.project.udts {
                    if ui.selectable_label(form.type_name == *name, name).clicked() {
                        form.type_name.clone_from(name);
                        form.fields = def.fields.iter().map(|(n, k)| (n.clone(), *k)).collect();
                        form.error = None;
                    }
                }
            });
            ui.add(TextEdit::singleline(&mut form.type_name).hint_text("Nome do tipo, ex. Motor"));
            if form.fields.is_empty() {
                form.fields.push((String::new(), DataType::Bool));
            }
            let mut remove = None;
            for (i, (field, kind)) in form.fields.iter_mut().enumerate() {
                ui.push_id(i, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(
                            TextEdit::singleline(field)
                                .desired_width(115.0)
                                .hint_text("Nome do campo"),
                        );
                        kind_picker(ui, kind);
                        if ui
                            .small_button("×")
                            .on_hover_text("Remover campo")
                            .clicked()
                        {
                            remove = Some(i);
                        }
                    })
                });
            }
            if let Some(i) = remove {
                form.fields.remove(i);
            }
            if ui.small_button("+ Campo").clicked() {
                form.fields.push((String::new(), DataType::Bool));
            }
            let existing = self.editor.project.udts.contains_key(form.type_name.trim());
            if existing {
                ui.label("A atualização vale para todas as tags deste tipo.");
            }
            if ui
                .button(if existing {
                    "Atualizar tipo"
                } else {
                    "Criar tipo"
                })
                .clicked()
            {
                self.structured.error = self.save_definition().err();
            }
            if let Some(err) = &self.structured.error {
                ui.colored_label(palette(ui).red, err);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn structured_definitions_and_metadata_are_transactional() -> TestResult {
        let mut app = Workbench::new(Project::free("Bancada", "siemens")?)?;
        app.structured.type_name = "Motor".into();
        app.structured.fields = vec![
            ("Run".into(), DataType::Bool),
            ("Run".into(), DataType::Int),
        ];
        assert!(app.save_definition().is_err());
        assert!(!app.editor.can_undo());
        app.structured.fields[1].0 = "Speed".into();
        app.save_definition()?;
        app.upsert_tag("Motor1", "Motor", "", "Bomba")?;
        app.upsert_tag("Vel", "ARRAY[-1..2] OF INT", "", "")?;
        assert!(app.upsert_tag("Bad", "ARRAY[4..1] OF INT", "", "").is_err());
        assert!(
            app.upsert_tag("Vel", "ARRAY[-1..2] OF INT", "5", "")
                .is_err()
        );
        for (member, value) in [("Motor1.Speed", "12"), ("Vel[-1]", "7")] {
            let p = &app.editor.project;
            let addr = resolve_typed(&p.profile, &p.tags, &p.udts, member)?;
            let token = p.profile.format(addr);
            app.upsert_tag(member, &token, value, "Inicial")?;
            assert!(!app.editor.project.tags.contains_key(member));
        }
        let saved = app.editor.project.clone();
        app.structured.fields.pop();
        assert!(app.save_definition().is_err());
        assert!(app.upsert_tag("Vel", "ARRAY[0..2] OF INT", "", "").is_err());
        assert_eq!(app.editor.project, saved);
        app.remove_tag("Vel");
        assert!(!app.editor.project.tag_meta.contains_key("Vel[-1]"));
        app.editor.history(true);
        assert_eq!(app.editor.project, saved);
        let restored = Project::parse_ron(&saved.to_ron()?)?;
        let sim = Simulation::new(&restored)?;
        assert_eq!(sim.observe(&sim.variable("Vel[-1]")?)?, Value::Int(7));
        assert_eq!(sim.observe(&sim.variable("Motor1.Speed")?)?, Value::Int(12));
        Ok(())
    }

    #[test]
    fn structured_watch_uses_compiled_addresses_and_only_forces_io() -> TestResult {
        let mut app = Workbench::new(Project::free("Teste", "siemens")?)?;
        app.structured.type_name = "Motor".into();
        app.structured.fields = vec![
            ("Run".into(), DataType::Bool),
            ("Index".into(), DataType::Int),
        ];
        app.save_definition()?;
        app.upsert_tag("Pump", "Motor", "", "")?;
        app.upsert_tag("Inputs", "ARRAY[1..3] OF BOOL AT I0.0", "", "")?;
        app.editor.project.program =
            "MOVE(2, Pump.Index)\nNO(Inputs[Pump.Index]) COIL(Pump.Run)".parse()?;
        assert!(app.recompile());
        assert_eq!(app.structured.watch["Pump"].len(), 2);
        let inputs = app.structured.watch["Inputs"].clone();
        assert_eq!(
            inputs[1],
            ("Inputs[2]".into(), Address::new(Area::Input, 1))
        );
        app.structured.collapsed.insert("Inputs".into());
        app.observe_tag("Inputs")?;
        assert!(!app.structured.collapsed.contains("Inputs"));
        assert!(app.observe_tag("Inputs[4]").is_err());
        app.observe_tag("Pump.Run")?;
        app.force(inputs[1].1, Some(Value::Bool(true)));
        app.mode(Mode::Run);
        app.scan(false);
        assert_eq!(
            app.sim.observe(&app.sim.variable("Pump.Run")?)?,
            Value::Bool(true)
        );
        app.observe_tag("Inputs[Pump.Index]")?;
        assert!(app.additional_watch.contains(&inputs[1].1));
        assert_eq!(app.sim.plc.memory.forced(inputs[0].1), None);
        assert_eq!(app.sim.plc.memory.forced(inputs[2].1), None);
        let run = app.structured.watch["Pump"][1].1;
        assert!(
            app.sim
                .plc
                .memory
                .force(run, Some(Value::Bool(false)))
                .is_err()
        );
        app.force(inputs[1].1, None);
        app.scan(false);
        assert_eq!(app.sim.plc.memory.read(run)?, Value::Bool(false));
        let p = &app.editor.project;
        assert!(
            edit::assist_operands(
                "MOVE",
                "Inputs[Pump.Index], Pump.Run",
                &p.profile,
                &p.tags,
                &p.udts
            )
            .invalid
            .is_none()
        );
        assert!(
            edit::assist_operands("NO", "Pump.Missing", &p.profile, &p.tags, &p.udts)
                .invalid
                .is_some()
        );
        Ok(())
    }
}
