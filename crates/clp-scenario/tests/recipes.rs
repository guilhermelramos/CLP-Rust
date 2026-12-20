//! Plant parameter recipes: .clpsim v3 persistence, CRUD, application and runtime.
use clp_core::{Mode, ProcessImage, Value};
use clp_scenario::{
    CLPSIM_FORMAT_VERSION, CLPSIM_FORMAT_VERSION_V2, ContactForm, DiffKind, IoElement, IoKind,
    Project, ProjectSection, Recipe, RecipeChange, Simulation, compare_projects,
};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const BUTTON: IoKind = IoKind::Button {
    form: ContactForm::NormallyOpen,
    latching: false,
};

fn recipe_project() -> Result<Project> {
    let mut project = Project::free("Receitas", "siemens")?;
    project.tags.insert("SETPOINT".into(), "MW0".into());
    project.tags.insert("MIX_TIME".into(), "MT0".into());
    project.tags.insert("RUN_AUX".into(), "M10.0".into());
    Ok(project)
}

#[test]
fn recipes_roundtrip_in_clpsim_and_v2_upgrades_without_recipes() -> Result {
    let mut project = recipe_project()?;
    project.upsert_recipe(
        Recipe::new("Lote A", "free")
            .with_description("Receita padrão de mistura")
            .with_parameter("SETPOINT", "40")
            .with_parameter("MIX_TIME", "T#2s")
            .with_parameter("RUN_AUX", "TRUE"),
    )?;
    project.upsert_recipe(
        Recipe::new("Lote B", "free")
            .with_description("Mistura mais longa")
            .with_parameter("SETPOINT", "65")
            .with_parameter("MIX_TIME", "T#4s"),
    )?;

    let text = project.to_clpsim()?;
    assert!(text.contains(&format!("format_version: {CLPSIM_FORMAT_VERSION}")));
    assert!(text.contains("recipes:"));
    assert!(text.contains("Receita padrão de mistura"));
    assert!(text.contains("parameters:"));
    let reparsed = Project::parse_clpsim(&text)?;
    assert_eq!(reparsed, project);
    assert_eq!(reparsed.recipes.len(), 2);
    assert_eq!(reparsed.recipe("Lote A")?.parameters["MIX_TIME"], "T#2s");

    // A version 2 project with no recipes opens unchanged and rewrites with the current version.
    let mut v2 = project.clone();
    v2.recipes.clear();
    let v2_text = v2
        .to_clpsim()?
        .replacen(
            &format!("format_version: {CLPSIM_FORMAT_VERSION}"),
            &format!("format_version: {CLPSIM_FORMAT_VERSION_V2}"),
            1,
        )
        .replace("    recipes: [],\n", "");
    assert!(!v2_text.contains("recipes:"));
    let migrated = Project::parse_clpsim(&v2_text)?;
    assert_eq!(migrated, v2);
    assert!(migrated.recipes.is_empty());
    assert!(
        migrated
            .to_clpsim()?
            .contains(&format!("format_version: {CLPSIM_FORMAT_VERSION}"))
    );

    // Clean projects omit the optional recipes field in both serializations.
    let clean = recipe_project()?;
    assert!(!clean.to_clpsim()?.contains("recipes:"));
    assert!(!clean.to_ron()?.contains("recipes:"));
    Ok(())
}

#[test]
fn recipe_crud_apply_validates_and_preserves_comments() -> Result {
    let mut project = recipe_project()?;
    project.tag_meta.insert(
        "SETPOINT".into(),
        clp_scenario::TagMeta {
            initial: Some("10".into()),
            comment: "Consigna do lote".into(),
        },
    );
    let a = Recipe::new("Lote A", "free")
        .with_description("Padrão")
        .with_parameter("SETPOINT", "40")
        .with_parameter("MIX_TIME", "T#2s");
    let b = Recipe::new("Lote B", "free").with_parameter("SETPOINT", "65");
    project.upsert_recipe(a.clone())?;
    project.upsert_recipe(b.clone())?;
    project.upsert_recipe(Recipe::new("Reservado", "tank").with_parameter("SETPOINT", "5"))?;
    assert_eq!(project.recipes_for_plant("free"), vec![&a, &b]);
    assert_eq!(project.recipes_for_plant("tank").len(), 1);
    assert!(project.recipe("Inexistente").is_err());

    // Replacing a recipe keeps its position and does not duplicate names.
    let a2 = Recipe::new("Lote A", "free")
        .with_description("Padrão revisado")
        .with_parameter("SETPOINT", "45");
    project.upsert_recipe(a2.clone())?;
    assert_eq!(project.recipes.len(), 3);
    assert_eq!(project.recipe("Lote A")?, &a2);

    // Applying writes tag initial values and reports previous and new literals.
    let changes = project.apply_recipe("Lote A")?;
    assert_eq!(
        changes,
        vec![RecipeChange {
            tag: "SETPOINT".into(),
            previous: Some("10".into()),
            value: "45".into(),
        }]
    );
    let meta = project
        .tag_meta
        .get("SETPOINT")
        .ok_or("missing tag meta after recipe")?;
    assert_eq!(meta.initial.as_deref(), Some("45"));
    assert_eq!(meta.comment, "Consigna do lote");

    // The applied values and all recipes survive saving and reopening.
    let reopened = Project::parse_clpsim(&project.to_clpsim()?)?;
    assert_eq!(reopened, project);

    // A recipe from another plant cannot be applied to the active free scenario.
    let before = project.clone();
    let error = project
        .apply_recipe("Reservado")
        .err()
        .ok_or("wrong plant recipe must fail")?;
    assert!(error.to_string().contains("tank") && error.to_string().contains("free"));
    assert_eq!(project, before);

    // Removal returns the recipe and leaves the rest in order.
    assert_eq!(project.remove_recipe("Lote B")?, b);
    assert!(project.remove_recipe("Lote B").is_err());
    assert_eq!(project.recipes.len(), 2);

    // Invalid recipes leave the project untouched.
    let snapshot = project.clone();
    for bad in [
        Recipe::new(" ", "free"),
        Recipe::new("Sem params", "free").with_parameter("NAO_EXISTE", "1"),
        Recipe::new("Entrada", "free").with_parameter("START", "1"),
        Recipe::new("Literal", "free").with_parameter("SETPOINT", "nao_e_numero"),
        Recipe::new("Planta", "alien").with_parameter("SETPOINT", "1"),
    ] {
        assert!(project.upsert_recipe(bad).is_err());
        assert_eq!(project, snapshot);
    }
    Ok(())
}

#[test]
fn duplicate_or_invalid_saved_recipes_fail_clpsim_validation() -> Result {
    let mut project = recipe_project()?;
    let recipe = Recipe::new("Lote A", "free").with_parameter("SETPOINT", "40");
    project.recipes.push(recipe.clone());
    project.recipes.push(recipe);
    let duplicate = project.to_clpsim()?;
    let error = Project::parse_clpsim(&duplicate)
        .err()
        .ok_or("duplicate recipe names must fail")?;
    assert!(error.to_string().contains("mais de uma vez"), "{error}");
    Ok(())
}

#[test]
fn rename_and_device_removal_update_recipe_parameters() -> Result {
    let mut project = Project::free("Receitas livres", "siemens")?;
    project.add_io(IoElement::new("start", BUTTON))?;
    project.add_io(IoElement::new("lamp", IoKind::Lamp))?;
    project.tags.insert("SETPOINT".into(), "MW0".into());
    project.upsert_recipe(
        Recipe::new("Lote A", "free")
            .with_parameter("SETPOINT", "40")
            .with_parameter("LAMP", "FALSE"),
    )?;

    project.rename_tag("SETPOINT", "CONSIGNA")?;
    assert_eq!(
        project
            .recipe("Lote A")?
            .parameters
            .get("CONSIGNA")
            .map(String::as_str),
        Some("40")
    );
    assert!(
        !project
            .recipe("Lote A")?
            .parameters
            .contains_key("SETPOINT")
    );

    project.add_io(IoElement::new("buzzer", IoKind::Buzzer))?;
    project.tags.insert("EXTRA".into(), "MW2".into());
    let mut recipe = project.recipe("Lote A")?.clone();
    recipe.name = "Com extra".into();
    recipe.parameters.insert("EXTRA".into(), "7".into());
    project.upsert_recipe(recipe)?;

    // Removing a device drops parameters that point at tags on its freed addresses.
    project.remove_io("lamp")?;
    let recipe = project.recipe("Lote A")?;
    assert!(!recipe.parameters.contains_key("LAMP"));
    assert_eq!(
        recipe.parameters.get("CONSIGNA").map(String::as_str),
        Some("40")
    );
    // The project still validates and opens after removal.
    let reopened = Project::parse_clpsim(&project.to_clpsim()?)?;
    assert_eq!(reopened, project);
    Ok(())
}

#[test]
fn simulation_apply_recipe_writes_live_tags_and_survives_restarts() -> Result {
    let mut project = recipe_project()?;
    project.add_io(IoElement::new("lamp0", IoKind::Lamp))?;
    project.program = "EQ(SETPOINT, 40) COIL(LAMP0)".parse()?;
    project.upsert_recipe(
        Recipe::new("Lote A", "free")
            .with_parameter("SETPOINT", "40")
            .with_parameter("RUN_AUX", "TRUE"),
    )?;
    project.upsert_recipe(Recipe::new("Lote B", "free").with_parameter("SETPOINT", "60"))?;
    project.upsert_recipe(Recipe::new("Tanque", "tank").with_parameter("SETPOINT", "40"))?;
    let mut sim = Simulation::new(&project)?;
    let setpoint = sim.tags.get("SETPOINT").ok_or("missing SETPOINT")?;
    let setpoint = sim.profile.address(setpoint)?;
    let aux = sim
        .profile
        .address(sim.tags.get("RUN_AUX").ok_or("missing RUN_AUX")?)?;
    let lamp = sim
        .profile
        .address(sim.tags.get("LAMP0").ok_or("missing LAMP0")?)?;

    sim.mode(Mode::Run)?;
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.read(setpoint)?, Value::Int(0));
    assert_eq!(sim.plc.memory.read(lamp)?, Value::Bool(false));

    let changes = sim.apply_recipe("Lote A")?;
    assert_eq!(
        changes,
        vec![
            RecipeChange {
                tag: "RUN_AUX".into(),
                previous: None,
                value: "TRUE".into(),
            },
            RecipeChange {
                tag: "SETPOINT".into(),
                previous: None,
                value: "40".into(),
            },
        ]
    );
    assert_eq!(sim.plc.memory.read(setpoint)?, Value::Int(40));
    assert_eq!(sim.plc.memory.read(aux)?, Value::Bool(true));
    assert_eq!(
        sim.machine_project()
            .tag_meta
            .get("SETPOINT")
            .and_then(|meta| meta.initial.as_deref()),
        Some("40")
    );
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.read(lamp)?, Value::Bool(true));

    // A manual memory change is reset back to the applied recipe by warm and cold restarts.
    sim.plc.memory.write(setpoint, Value::Int(99))?;
    sim.restart(false)?;
    assert_eq!(sim.plc.memory.read(setpoint)?, Value::Int(40));
    sim.plc.memory.write(setpoint, Value::Int(99))?;
    sim.restart(true)?;
    assert_eq!(sim.plc.memory.read(setpoint)?, Value::Int(40));
    assert_eq!(sim.plc.memory.read(aux)?, Value::Bool(true));
    assert_eq!(
        sim.upload().tag_meta["SETPOINT"].initial.as_deref(),
        Some("40")
    );

    // Switching recipes live replaces the previous values and keeps the machine project in sync.
    sim.apply_recipe("Lote B")?;
    assert_eq!(sim.plc.memory.read(setpoint)?, Value::Int(60));
    let diff = sim.compare_with_machine(&project);
    assert!(
        diff.entries()
            .iter()
            .any(|entry| entry.section == ProjectSection::TagMeta),
        "applied recipe values must show in the online diff: {:?}",
        diff.entries()
    );
    assert!(
        !diff
            .entries()
            .iter()
            .any(|entry| entry.section == ProjectSection::Recipes),
        "recipe definitions are unchanged"
    );
    sim.mode(Mode::Run)?;
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.read(lamp)?, Value::Bool(false));

    let before = sim.upload();
    let error = sim
        .apply_recipe("Tanque")
        .err()
        .ok_or("wrong plant recipe must fail at runtime")?;
    assert!(error.to_string().contains("tank") && error.to_string().contains("free"));
    assert_eq!(sim.upload(), before);
    assert!(sim.apply_recipe("Inexistente").is_err());
    Ok(())
}

#[test]
fn example_mixer_recipe_project_opens_and_applies_saved_recipes() -> Result {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/projects/misturador_receitas.clpsim");
    let mut project = Project::load(&path)?;
    assert_eq!(project.scenario()?.plant, "mixer");
    assert_eq!(project.recipes_for_plant("mixer").len(), 2);
    assert!(clp_scenario::verify(&project)?.passed());

    project.apply_recipe("Lote longo")?;
    assert_eq!(
        project.tag_meta["MIX_TIME"].initial.as_deref(),
        Some("T#4s")
    );
    let saved = Project::parse_clpsim(&project.to_clpsim()?)?;
    assert_eq!(saved, project);
    let mut sim = Simulation::new(&saved)?;
    let time = sim
        .machine_project()
        .profile
        .address(saved.tags["MIX_TIME"].as_str())?;
    assert_eq!(sim.plc.memory.read(time)?, Value::Time(4000));
    sim.apply_recipe("Lote padrão")?;
    assert_eq!(sim.plc.memory.read(time)?, Value::Time(2000));
    Ok(())
}

#[test]
fn online_diff_reports_added_removed_and_changed_recipes() -> Result {
    let machine = recipe_project()?;
    let mut offline = machine.clone();
    offline
        .recipes
        .push(Recipe::new("Zeta", "free").with_parameter("SETPOINT", "1"));
    offline
        .recipes
        .push(Recipe::new("Alfa", "free").with_parameter("SETPOINT", "2"));
    let diff = compare_projects(&offline, &machine);
    let recipe_entries: Vec<_> = diff
        .entries()
        .iter()
        .filter(|entry| entry.section == ProjectSection::Recipes)
        .collect();
    assert_eq!(recipe_entries.len(), 2);
    assert_eq!(recipe_entries[0].kind, DiffKind::Added);
    assert_eq!(recipe_entries[0].item, "Alfa");
    assert_eq!(recipe_entries[1].item, "Zeta");
    assert_eq!(recipe_entries[0].description, "Receita 'Alfa' adicionada");

    let mut changed = offline.clone();
    changed.upsert_recipe(Recipe::new("Alfa", "free").with_parameter("SETPOINT", "9"))?;
    let diff = compare_projects(&changed, &offline);
    let entry = diff
        .entries()
        .iter()
        .find(|entry| entry.section == ProjectSection::Recipes)
        .ok_or("missing changed recipe")?;
    assert_eq!(entry.kind, DiffKind::Changed);
    assert_eq!(entry.description, "Receita 'Alfa' alterada");

    let diff = compare_projects(&machine, &offline);
    let removed: Vec<_> = diff
        .entries()
        .iter()
        .filter(|entry| entry.section == ProjectSection::Recipes && entry.kind == DiffKind::Removed)
        .collect();
    assert_eq!(removed.len(), 2);
    assert!(
        removed
            .iter()
            .all(|entry| entry.description.contains("removida"))
    );
    Ok(())
}
