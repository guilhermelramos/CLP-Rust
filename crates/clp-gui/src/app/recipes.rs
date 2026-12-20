//! Recipe window: list, edit and apply parameter recipes for the active plant.
use super::*;
use clp_scenario::{Recipe, RecipeChange};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct RecipeWindow {
    pub open: bool,
    selected: Option<String>,
    new_recipe: bool,
    name: String,
    description: String,
    parameters: String,
    error: Option<String>,
    notice: Option<String>,
}

impl RecipeWindow {
    fn load_recipe(&mut self, recipe: &Recipe) {
        self.selected = Some(recipe.name.clone());
        self.new_recipe = false;
        self.name = recipe.name.clone();
        self.description = recipe.description.clone();
        self.parameters = recipe
            .parameters
            .iter()
            .map(|(tag, value)| format!("{tag} = {value}"))
            .collect::<Vec<_>>()
            .join("\n");
    }

    fn show_recipe(&mut self, recipe: &Recipe) {
        self.load_recipe(recipe);
        self.error = None;
        self.notice = None;
    }

    fn clear_for_new(&mut self) {
        self.selected = None;
        self.new_recipe = true;
        self.name.clear();
        self.description.clear();
        self.parameters.clear();
        self.error = None;
        self.notice = None;
    }

    fn clear(&mut self) {
        self.selected = None;
        self.new_recipe = false;
        self.name.clear();
        self.description.clear();
        self.parameters.clear();
        self.error = None;
        self.notice = None;
    }
}

fn parse_parameters(source: &str) -> std::result::Result<BTreeMap<String, String>, String> {
    let mut parameters = BTreeMap::new();
    for (index, line) in source.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Some((tag, value)) = line.split_once('=') else {
            return Err(format!(
                "Linha {}: use TAG = valor, por exemplo SETPOINT = 150",
                index + 1
            ));
        };
        let tag = tag.trim();
        let value = value.trim();
        if tag.is_empty() || value.is_empty() {
            return Err(format!("Linha {}: informe a tag e o valor", index + 1));
        }
        if parameters
            .insert(tag.to_owned(), value.to_owned())
            .is_some()
        {
            return Err(format!("Tag '{tag}' repetida nos parâmetros da receita"));
        }
    }
    Ok(parameters)
}

fn recipe_from_form(win: &RecipeWindow, plant: &str) -> std::result::Result<Recipe, String> {
    let name = win.name.trim();
    if name.is_empty() {
        return Err("Informe o nome da receita".into());
    }
    let parameters = parse_parameters(&win.parameters)?;
    Ok(Recipe {
        name: name.to_owned(),
        description: win.description.trim().to_owned(),
        plant: plant.to_owned(),
        parameters,
    })
}

fn plant_label(plant: &str) -> String {
    if plant == clp_plant::FREE {
        return "Painel de E/S livre".into();
    }
    clp_plant::PLANTS
        .iter()
        .find(|(id, _)| *id == plant)
        .map_or_else(|| plant.to_owned(), |(_, label)| (*label).to_owned())
}

fn change_summary(changes: &[RecipeChange]) -> String {
    if changes.is_empty() {
        return "nenhum parâmetro alterado".into();
    }
    changes
        .iter()
        .map(|change| match &change.previous {
            Some(previous) => format!("{}: {} → {}", change.tag, previous, change.value),
            None => format!("{}: — → {}", change.tag, change.value),
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

impl Workbench {
    pub(super) fn open_recipes_window(&mut self) {
        if !self.commit_text() {
            return;
        }
        self.recipe_window.open = true;
        self.recipe_window.error = None;
        self.recipe_window.notice = None;
    }

    pub(super) fn recipes_window_ui(&mut self, ctx: &egui::Context) {
        if !self.recipe_window.open {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.recipe_window.open = false;
            return;
        }
        let mut win = std::mem::take(&mut self.recipe_window);
        let plant = self
            .editor
            .project
            .scenario()
            .ok()
            .map(|scenario| scenario.plant.clone());
        let recipes: Vec<Recipe> = plant.as_deref().map_or_else(Vec::new, |plant| {
            self.editor
                .project
                .recipes_for_plant(plant)
                .into_iter()
                .cloned()
                .collect()
        });
        if !win.new_recipe && win.selected.is_none() {
            if let Some(first) = recipes.first() {
                win.load_recipe(first);
            } else {
                win.clear();
            }
        } else if let Some(selected) = win.selected.as_deref()
            && !recipes.iter().any(|recipe| recipe.name == selected)
        {
            win.clear();
        }

        let mut open = true;
        let mut select: Option<String> = None;
        let mut new_clicked = false;
        let mut save_clicked = false;
        let mut remove_clicked = false;
        let mut apply_clicked = false;
        let screen = ctx.content_rect();
        let width = (screen.width() - 32.0).clamp(320.0, 640.0);
        let body_height = (screen.height() - 190.0).clamp(140.0, 520.0);
        egui::Window::new("Receitas de parâmetros")
            .id(egui::Id::NULL.with("recipes-window"))
            .collapsible(false)
            .resizable(false)
            .vscroll(false)
            .default_width(width)
            .open(&mut open)
            .show(ctx, |ui| {
                let p = palette(ui);
                self.explain(
                    ui,
                    "Receitas guardam valores de tags por planta no .clpsim. Aplicar atualiza os valores iniciais e, online, grava nas tags do CLP.",
                    12.5,
                    p.sub,
                );
                ui.add_space(4.0);
                if let Some(plant) = &plant {
                    ui.label(label(
                        format!("Planta ativa: {} ({plant})", plant_label(plant)),
                        14.0,
                        p.ink,
                    ));
                } else {
                    ui.label(
                        RichText::new(
                            "Nenhum cenário ativo: abra um projeto com planta para usar receitas.",
                        )
                        .size(12.5)
                        .color(p.amber),
                    );
                }
                ui.add_space(4.0);
                ScrollArea::vertical()
                    .id_salt("recipes-body")
                    .max_height(body_height)
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(label("Receitas salvas", 12.5, p.ink));
                            if ui
                                .add_enabled(plant.is_some(), button("Nova receita", BLUE))
                                .on_hover_text("Limpa o formulário para cadastrar uma nova receita")
                                .on_disabled_hover_text(
                                    "Abra um projeto com cenário para criar receitas",
                                )
                                .clicked()
                            {
                                new_clicked = true;
                            }
                        });
                        if recipes.is_empty() {
                            ui.label(
                                RichText::new(
                                    "Nenhuma receita salva para esta planta. Use Nova receita para criar.",
                                )
                                .size(12.5)
                                .color(p.sub),
                            );
                        } else {
                            ScrollArea::vertical()
                                .id_salt("recipes-list")
                                .max_height(96.0)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    for recipe in &recipes {
                                        let is_selected = !win.new_recipe
                                            && win.selected.as_deref() == Some(recipe.name.as_str());
                                        let text = if recipe.description.is_empty() {
                                            format!(
                                                "{} ({} parâmetro(s))",
                                                recipe.name,
                                                recipe.parameters.len()
                                            )
                                        } else {
                                            format!(
                                                "{} · {} ({} parâmetro(s))",
                                                recipe.name,
                                                recipe.description,
                                                recipe.parameters.len()
                                            )
                                        };
                                        if ui.selectable_label(is_selected, text).clicked() {
                                            select = Some(recipe.name.clone());
                                        }
                                    }
                                });
                        }
                        ui.separator();
                        ui.label(label("Nome", 12.5, p.sub));
                        ui.add(
                            TextEdit::singleline(&mut win.name)
                                .desired_width(f32::INFINITY)
                                .hint_text("Ex.: Lote A"),
                        );
                        ui.label(label("Descrição", 12.5, p.sub));
                        ui.add(
                            TextEdit::singleline(&mut win.description)
                                .desired_width(f32::INFINITY)
                                .hint_text("Opcional"),
                        );
                        ui.label(label(
                            "Parâmetros (uma tag por linha: TAG = valor)",
                            12.5,
                            p.sub,
                        ));
                        ui.add(
                            TextEdit::multiline(&mut win.parameters)
                                .desired_width(f32::INFINITY)
                                .desired_rows(4)
                                .hint_text("SETPOINT = 150\nMIX_TIME = T#2s"),
                        );
                        if let Some(error) = &win.error {
                            ui.add_space(2.0);
                            ui.label(RichText::new(error).size(12.5).color(p.red));
                        }
                        if let Some(notice) = &win.notice {
                            ui.add_space(2.0);
                            ui.label(RichText::new(notice).size(12.5).color(p.live));
                        }
                    });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(plant.is_some(), button("Salvar receita", BLUE))
                        .on_hover_text(
                            "Grava a receita no projeto; o arquivo .clpsim guarda as receitas",
                        )
                        .on_disabled_hover_text("Abra um projeto com cenário para salvar receitas")
                        .clicked()
                    {
                        save_clicked = true;
                    }
                    let can_remove = win.selected.is_some() && !win.new_recipe;
                    if ui
                        .add_enabled(can_remove, button("Remover", BLUE))
                        .clicked()
                    {
                        remove_clicked = true;
                    }
                    let can_apply = win.selected.is_some() && !win.new_recipe;
                    let response = ui
                        .add_enabled(can_apply, button("Aplicar receita", BLUE))
                        .on_hover_text(
                            "Atualiza os valores iniciais das tags e, no modo online, grava no CLP",
                        );
                    if response.clicked() {
                        apply_clicked = true;
                    }
                });
            });
        win.open = open;
        if let Some(name) = select
            && let Some(recipe) = recipes.iter().find(|recipe| recipe.name == name)
        {
            win.show_recipe(recipe);
        }
        if new_clicked {
            win.clear_for_new();
        }
        if save_clicked {
            self.save_recipe_form(&mut win, plant.as_deref());
        }
        if remove_clicked {
            self.remove_selected_recipe(&mut win);
        }
        if apply_clicked {
            self.apply_selected_recipe(&mut win);
        }
        self.recipe_window = win;
    }

    fn save_recipe_form(&mut self, win: &mut RecipeWindow, plant: Option<&str>) {
        let Some(plant) = plant else {
            win.error = Some(
                "Nenhum cenário ativo: abra um projeto com planta para salvar receitas.".into(),
            );
            win.notice = None;
            return;
        };
        let recipe = match recipe_from_form(win, plant) {
            Ok(recipe) => recipe,
            Err(error) => {
                win.error = Some(error);
                win.notice = None;
                return;
            }
        };
        let mut next = self.editor.project.clone();
        if let Err(error) = next.upsert_recipe(recipe.clone()) {
            win.error = Some(error.to_string());
            win.notice = None;
            return;
        }
        self.editor.change(|project, _| *project = next);
        win.show_recipe(&recipe);
        win.notice = Some(format!("Receita '{}' salva no projeto.", recipe.name));
        self.log(format!("Receita '{}' salva no projeto", recipe.name), false);
    }

    fn remove_selected_recipe(&mut self, win: &mut RecipeWindow) {
        let Some(name) = win.selected.clone() else {
            return;
        };
        let mut next = self.editor.project.clone();
        if let Err(error) = next.remove_recipe(&name) {
            win.error = Some(error.to_string());
            win.notice = None;
            return;
        }
        self.editor.change(|project, _| *project = next);
        win.clear();
        win.notice = Some(format!("Receita '{name}' removida do projeto."));
        self.log(format!("Receita '{name}' removida do projeto"), false);
    }

    fn apply_selected_recipe(&mut self, win: &mut RecipeWindow) {
        let Some(name) = win.selected.clone() else {
            return;
        };
        let mut next = self.editor.project.clone();
        let changes: Vec<RecipeChange> = match next.apply_recipe(&name) {
            Ok(changes) => changes,
            Err(error) => {
                win.error = Some(error.to_string());
                win.notice = None;
                return;
            }
        };
        let summary = change_summary(&changes);
        self.editor.change(|project, _| *project = next);
        win.error = None;
        win.notice = Some(format!("Receita '{name}' aplicada ao projeto: {summary}"));
        self.log(
            format!("Receita '{name}' aplicada ao projeto: {summary}"),
            false,
        );
        if !self.online {
            win.notice = Some(format!(
                "Receita '{name}' aplicada ao projeto local: {summary}"
            ));
            self.log(
                "Modo offline: receita aplicada só ao projeto local; baixe para o CLP",
                false,
            );
            return;
        }
        if !self.apply_edits() {
            win.error = Some("Não foi possível preparar o CLP para aplicar a receita".into());
            win.notice = None;
            return;
        }
        match self.sim.apply_recipe(&name) {
            Ok(_) => {
                self.refresh_monitor_live();
                win.notice = Some(format!(
                    "Receita '{name}' gravada nas tags do CLP: {summary}"
                ));
                self.log(format!("Receita '{name}' gravada nas tags do CLP"), false);
            }
            Err(error) => {
                win.error = Some(error.to_string());
                win.notice = None;
                self.log(error.to_string(), true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window() -> RecipeWindow {
        RecipeWindow {
            name: "Lote X".into(),
            description: " Receita de teste ".into(),
            parameters: "SETPOINT = 150\n\n MIX_TIME = T#2s ".into(),
            ..RecipeWindow::default()
        }
    }

    #[test]
    fn form_parses_parameters_and_validates_missing_name_or_equals()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let recipe = recipe_from_form(&window(), "motor").map_err(|e| e.to_string())?;
        assert_eq!(recipe.name, "Lote X");
        assert_eq!(recipe.description, "Receita de teste");
        assert_eq!(recipe.plant, "motor");
        assert_eq!(recipe.parameters["SETPOINT"], "150");
        assert_eq!(recipe.parameters["MIX_TIME"], "T#2s");

        let mut missing_name = window();
        missing_name.name = "  ".into();
        assert!(recipe_from_form(&missing_name, "motor").is_err());

        let mut bad_line = window();
        bad_line.parameters = "SETPOINT 150".into();
        let error = recipe_from_form(&bad_line, "motor")
            .err()
            .ok_or("missing equals must fail")?;
        assert!(error.contains("TAG = valor"), "{error}");

        let mut duplicate = window();
        duplicate.parameters = "SETPOINT = 1\nSETPOINT = 2".into();
        let error = recipe_from_form(&duplicate, "motor")
            .err()
            .ok_or("duplicate tag must fail")?;
        assert!(error.contains("repetida"), "{error}");

        let mut empty_value = window();
        empty_value.parameters = "SETPOINT =".into();
        assert!(recipe_from_form(&empty_value, "motor").is_err());
        Ok(())
    }

    #[test]
    fn change_summary_shows_previous_and_new_values() {
        let changes = [
            RecipeChange {
                tag: "SETPOINT".into(),
                previous: Some("40".into()),
                value: "60".into(),
            },
            RecipeChange {
                tag: "MIX_TIME".into(),
                previous: None,
                value: "T#2s".into(),
            },
        ];
        assert_eq!(
            change_summary(&changes),
            "SETPOINT: 40 → 60 · MIX_TIME: — → T#2s"
        );
        assert_eq!(change_summary(&[]), "nenhum parâmetro alterado");
    }
}
