//! Named parameter recipes (sets of tag values) tied to a plant.
//!
//! A recipe stores values for tags in the same literal syntax as
//! [`crate::TagMeta::initial`]. Applying a recipe writes those values as the
//! project's initial tag values; the running simulation can also load a recipe
//! directly into the PLC memory, keeping the new values on warm and cold
//! restarts.
use crate::{Error, Project, Result, parse_initial_value};
use clp_core::{Address, Area, Value};
use clp_ladder::resolve_typed;
use clp_plant::{FREE, PLANTS};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One named parameter recipe for a plant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub plant: String,
    /// Tag name to literal value (for example `"SETPOINT" -> "180"`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parameters: BTreeMap<String, String>,
}

impl Recipe {
    /// Creates a recipe with a name, description, plant and no parameters.
    pub fn new(name: impl Into<String>, plant: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            description: String::new(),
            plant: plant.into(),
            parameters: BTreeMap::new(),
        }
    }

    /// Adds or replaces one parameter value.
    pub fn with_parameter(mut self, tag: impl Into<String>, value: impl Into<String>) -> Self {
        self.parameters.insert(tag.into(), value.into());
        self
    }

    /// Adds a description.
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }
}

/// One tag changed by applying a recipe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecipeChange {
    pub tag: String,
    pub previous: Option<String>,
    pub value: String,
}

/// A resolved parameter ready to write into the PLC memory.
#[derive(Debug, Clone)]
pub(crate) struct ResolvedParameter {
    pub tag: String,
    pub raw: String,
    pub address: Address,
    pub value: Value,
}

fn known_plant(plant: &str) -> bool {
    plant == FREE || PLANTS.iter().any(|(id, _)| *id == plant)
}

impl Project {
    /// Validates one recipe against this project's profile, tags and UDTs.
    pub(crate) fn validate_recipe(&self, recipe: &Recipe) -> Result<()> {
        if recipe.name.trim().is_empty() || recipe.name.trim() != recipe.name {
            return Err(Error::Invalid(
                "Nome de receita inválido: use um nome não vazio sem espaços nas pontas".into(),
            ));
        }
        if recipe.plant.trim().is_empty() || recipe.plant.trim() != recipe.plant {
            return Err(Error::Invalid(format!(
                "Receita '{}': planta inválida",
                recipe.name
            )));
        }
        if !known_plant(&recipe.plant) {
            return Err(Error::Invalid(format!(
                "Receita '{}': planta desconhecida '{}'",
                recipe.name, recipe.plant
            )));
        }
        self.resolve_recipe(recipe)?;
        Ok(())
    }

    pub(crate) fn validate_recipes(&self) -> Result<()> {
        let mut names = std::collections::BTreeSet::new();
        for recipe in &self.recipes {
            self.validate_recipe(recipe)?;
            if !names.insert(recipe.name.as_str()) {
                return Err(Error::Invalid(format!(
                    "Receita '{}' aparece mais de uma vez",
                    recipe.name
                )));
            }
        }
        Ok(())
    }

    /// Resolves every parameter to a writable, typed tag value.
    pub(crate) fn resolve_recipe(&self, recipe: &Recipe) -> Result<Vec<ResolvedParameter>> {
        let mut resolved = Vec::with_capacity(recipe.parameters.len());
        for (tag, raw) in &recipe.parameters {
            let Some(token) = self.tags.get(tag) else {
                return Err(Error::Invalid(format!(
                    "Receita '{}': tag '{}' não existe no projeto",
                    recipe.name, tag
                )));
            };
            let address = resolve_typed(&self.profile, &self.tags, &self.udts, token)?;
            if address.area == Area::System {
                return Err(Error::Invalid(format!(
                    "Receita '{}': tag '{}' é um bit de sistema e não pode ser parametrizado",
                    recipe.name, tag
                )));
            }
            if address.area.is_input() {
                return Err(Error::Invalid(format!(
                    "Receita '{}': tag '{}' é uma entrada; use uma tag de memória ou saída",
                    recipe.name, tag
                )));
            }
            let value = parse_initial_value(raw, address.area.kind()).map_err(|error| {
                Error::Invalid(format!(
                    "Receita '{}': parâmetro '{}': {error}",
                    recipe.name, tag
                ))
            })?;
            resolved.push(ResolvedParameter {
                tag: tag.clone(),
                raw: raw.clone(),
                address,
                value,
            });
        }
        Ok(resolved)
    }

    /// Looks up one saved recipe by name.
    pub fn recipe(&self, name: &str) -> Result<&Recipe> {
        self.recipes
            .iter()
            .find(|recipe| recipe.name == name)
            .ok_or_else(|| Error::Invalid(format!("Receita '{name}' não existe")))
    }

    /// Recipes saved for `plant`, in project order.
    pub fn recipes_for_plant(&self, plant: &str) -> Vec<&Recipe> {
        self.recipes
            .iter()
            .filter(|recipe| recipe.plant == plant)
            .collect()
    }

    /// Adds a recipe or replaces the existing recipe with the same name.
    /// Nothing changes on error.
    pub fn upsert_recipe(&mut self, recipe: Recipe) -> Result<()> {
        self.validate_recipe(&recipe)?;
        if let Some(existing) = self
            .recipes
            .iter_mut()
            .find(|candidate| candidate.name == recipe.name)
        {
            *existing = recipe;
        } else {
            self.recipes.push(recipe);
        }
        Ok(())
    }

    /// Removes a saved recipe and returns it.
    pub fn remove_recipe(&mut self, name: &str) -> Result<Recipe> {
        let position = self
            .recipes
            .iter()
            .position(|recipe| recipe.name == name)
            .ok_or_else(|| Error::Invalid(format!("Receita '{name}' não existe")))?;
        Ok(self.recipes.remove(position))
    }

    /// Applies a recipe's parameters to the project's initial tag values,
    /// preserving tag comments and other metadata.
    pub fn apply_recipe(&mut self, name: &str) -> Result<Vec<RecipeChange>> {
        let plant = self.scenario()?.plant.clone();
        let recipe = self.recipe(name)?.clone();
        if recipe.plant != plant {
            return Err(Error::Invalid(format!(
                "Receita '{}' é da planta '{}', mas o cenário ativo usa '{}'",
                recipe.name, recipe.plant, plant
            )));
        }
        self.validate_recipe(&recipe)?;
        let resolved = self.resolve_recipe(&recipe)?;
        let mut changes = Vec::with_capacity(resolved.len());
        for parameter in resolved {
            let previous = self
                .tag_meta
                .get(&parameter.tag)
                .and_then(|meta| meta.initial.clone());
            let meta = self.tag_meta.entry(parameter.tag.clone()).or_default();
            meta.initial = Some(parameter.raw.clone());
            changes.push(RecipeChange {
                tag: parameter.tag,
                previous,
                value: parameter.raw,
            });
        }
        Ok(changes)
    }

    /// Drops references to removed tags so project validation stays consistent.
    pub fn forget_recipe_tags(&mut self, tags: &std::collections::BTreeSet<String>) {
        if tags.is_empty() {
            return;
        }
        for recipe in &mut self.recipes {
            recipe.parameters.retain(|tag, _| !tags.contains(tag));
        }
    }
}
