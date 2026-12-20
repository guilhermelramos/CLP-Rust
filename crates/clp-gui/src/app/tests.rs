use super::*;
use clp_plant::{ContactForm, IoElement, IoKind};
use clp_scenario::{AlarmPriority, DeviceSymbol, HardwareConfig, HardwareModule};
use egui::{Context, RawInput, Rect, pos2};
use std::fs;
use std::{error::Error, io::BufWriter, path::Path};

type TestResult = Result<(), Box<dyn Error>>;

fn viewport(width: usize, height: usize) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(
            pos2(0.0, 0.0),
            vec2(width as f32, height as f32),
        )),
        ..Default::default()
    }
}

#[test]
fn all_views_render_without_a_display() -> TestResult {
    for lesson in LESSONS {
        let mut app = Workbench::new(lesson.project()?)?;
        let ctx = Context::default();
        Workbench::configure(&ctx);
        app.play_lesson();
        for _ in 0..55 {
            app.scan(false);
        }
        for (page, side, dock) in [
            (Page::Ladder, Pane::Plant, Pane::Trend),
            (Page::Ladder, Pane::Io, Pane::Watch),
            (Page::Text, Pane::Faults, Pane::Events),
            (Page::Ladder, Pane::Tags, Pane::Bits),
            (Page::Ladder, Pane::Properties, Pane::Exercise),
        ] {
            app.page = page;
            app.reveal(side);
            app.reveal(dock);
            let mut frame = ctx.run_ui(viewport(920, 620), |ui| app.show(ui));
            frame.textures_delta.clear();
            assert!(frame.shapes.len() > 25);
            assert!(
                !ctx.tessellate(frame.shapes, frame.pixels_per_point)
                    .is_empty()
            );
        }
    }
    Ok(())
}

#[test]
fn structural_edits_restore_nested_branches_and_history() -> TestResult {
    let mut motor = LESSONS[0].project()?;
    // The lesson also has a pilot-lamp rung; the edits below start from the seal-in rung alone.
    motor.program.rungs.truncate(1);
    let mut e = Editor::new(motor);
    let initial = e.project.program.clone();
    e.selected = Cursor::root(0, 1);
    e.branch();
    e.insert(Element::block("NO", ["START"]), false);
    e.shift_branch(-1);
    e.shift_branch(1);
    let nested = e.project.program.clone();
    e.remove_branch();
    assert_eq!(e.project.program, initial);
    e.history(true);
    assert_eq!(e.project.program, nested);
    e.history(false);
    assert_eq!(e.project.program, initial);
    e.add_rung();
    e.drag(Cursor::root(0, 1), Cursor::root(1, 0));
    assert_eq!(e.project.program.rungs[1].elements.len(), 1);
    let before = e.project.clone();
    e.drag(Cursor::root(0, 0), Cursor::root(0, 0).child(0));
    assert_eq!(e.project, before);
    e.shift_rung(-1);
    e.delete_rung();
    assert_eq!(e.project.program.rungs.len(), 1);
    Ok(())
}

#[test]
fn editor_keeps_one_thousand_changes_in_history() -> TestResult {
    let mut e = Editor::new(Project::free("Histórico", "iec")?);
    for i in 0..1000 {
        e.change(|project, _| {
            project.tags.insert("COUNT".into(), i.to_string());
        });
    }
    assert_eq!(e.project.tags.get("COUNT").map(String::as_str), Some("999"));
    for _ in 0..1000 {
        assert!(e.can_undo());
        e.history(true);
    }
    assert!(!e.can_undo());
    assert_eq!(e.project.tags.get("COUNT"), None);
    for _ in 0..1000 {
        assert!(e.can_redo());
        e.history(false);
    }
    assert_eq!(e.project.tags.get("COUNT").map(String::as_str), Some("999"));

    e.change(|project, _| {
        project.tags.insert("COUNT".into(), "1000".into());
    });
    for _ in 0..1000 {
        assert!(e.can_undo());
        e.history(true);
    }
    assert!(!e.can_undo());
    assert_eq!(e.project.tags.get("COUNT").map(String::as_str), Some("0"));
    Ok(())
}

#[test]
fn breakpoints_recompile_and_exercise_mode() -> TestResult {
    let mut app = Workbench::from_lesson("motor")?;
    app.toggle_breakpoint(0);
    app.scan(false);
    assert_eq!(app.sim.plc.breakpoint(), Some(0));
    app.step();
    assert_eq!(app.sim.plc.clock.scans, 1);
    app.exercise_toggle();
    assert!(app.editor.project.program.rungs.is_empty());
    assert!(!clp_scenario::verify(&app.editor.project)?.passed());
    app.exercise_toggle();
    assert!(clp_scenario::verify(&app.editor.project)?.passed());
    app.page = Page::Text;
    app.source = "NO(BAD) COIL(KM)".to_owned();
    app.mode(Mode::Run);
    assert_eq!(app.sim.plc.mode(), Mode::Program);
    assert!(app.last_notice.is_some());
    Ok(())
}

#[derive(Default)]
struct MemoryStorage(std::collections::BTreeMap<String, String>);

impl eframe::Storage for MemoryStorage {
    fn get_string(&self, key: &str) -> Option<String> {
        self.0.get(key).cloned()
    }
    fn set_string(&mut self, key: &str, value: String) {
        self.0.insert(key.to_owned(), value);
    }
    fn remove_string(&mut self, key: &str) {
        self.0.remove(key);
    }
    fn flush(&mut self) {}
}

#[test]
fn industrial_mode_drops_the_teaching_aids_and_educational_brings_them_back() -> TestResult {
    let mut app = Workbench::from_lesson("tank")?;
    let ctx = Context::default();
    frame(&mut app, &ctx, vec![]);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(text_center(&shapes, "Novo").is_some(), "labelled toolbar");
    assert!(
        text_center(&shapes, "?").is_some(),
        "? badge on instructions"
    );

    app.execute_command(
        &ctx,
        palette::CommandAction::SetExperience(experience::Experience::Industrial),
    );
    frame(&mut app, &ctx, vec![]);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(text_center(&shapes, "Novo").is_none(), "icons only");
    assert!(text_center(&shapes, "?").is_none(), "no ? badge");

    app.execute_command(
        &ctx,
        palette::CommandAction::SetExperience(experience::Experience::Educational),
    );
    frame(&mut app, &ctx, vec![]);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(text_center(&shapes, "Novo").is_some());
    assert!(text_center(&shapes, "?").is_some());
    Ok(())
}

#[test]
fn both_modes_reach_every_panel_and_the_help_cards() -> TestResult {
    for mode in experience::Experience::ALL {
        let ctx = Context::default();
        let mut app = Workbench::from_lesson("tank")?;
        app.execute_command(&ctx, palette::CommandAction::SetExperience(mode));
        let commands = palette::all_commands();
        let panels: Vec<Pane> = commands
            .iter()
            .filter_map(|c| match c.action {
                palette::CommandAction::Panel(pane) => Some(pane),
                _ => None,
            })
            .collect();
        assert!(panels.len() >= 10, "{mode:?}: panels in Ctrl+K");
        for pane in panels {
            app.execute_command(&ctx, palette::CommandAction::Panel(pane));
            frame(&mut app, &ctx, vec![]);
            assert!(app.is_pane_active(pane), "{mode:?}: {pane:?} unreachable");
        }
        // F1 and the context menu still open the card of a button, with or without "?".
        app.open_tool_card(menubar::Tool::Run);
        assert!(app.cards.detail.is_some(), "{mode:?}: help card");
        // The view menu offers the switch in both modes.
        click(&mut app, &ctx, "Exibir")?;
        let shapes = frame(&mut app, &ctx, vec![]);
        assert!(has_text(&shapes, "Modo da interface"), "{mode:?}: menu");
        assert!(
            commands
                .iter()
                .any(|c| matches!(c.action, palette::CommandAction::SetExperience(m) if m == mode))
        );
    }
    Ok(())
}

#[test]
fn theme_survives_without_a_saved_layout() -> TestResult {
    use crate::style::AppTheme::{Dark, HighContrast, Light, System};
    let mut storage = MemoryStorage::default();
    let mut app = Workbench::from_lesson("tank")?;
    for theme in [Dark, HighContrast, System, Light] {
        app.theme = theme;
        eframe::App::save(&mut app, &mut storage);
        storage.0.retain(|key, _| key == THEME_KEY);
        app.theme = if theme == Light { Dark } else { Light };
        app.restore_layout(Some(&storage));
        assert_eq!(app.theme, theme);
    }
    assert_eq!(storage.0.get(THEME_KEY).map(String::as_str), Some("light"));
    eframe::Storage::set_string(&mut storage, THEME_KEY, "unknown".into());
    app.restore_layout(Some(&storage));
    assert_eq!(app.theme, Light);
    Ok(())
}

#[test]
fn high_contrast_theme_renders_and_survives_storage_like_the_site() -> TestResult {
    use crate::style::{HIGH_CONTRAST, LIGHT, palette_from_visuals};
    let ctx = Context::default();
    Workbench::configure(&ctx);
    let mut app = Workbench::from_lesson("tank")?;
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    app.execute_command(
        &ctx,
        palette::CommandAction::SetTheme(crate::style::AppTheme::HighContrast),
    );
    assert_eq!(app.theme, crate::style::AppTheme::HighContrast);
    assert_eq!(ctx.theme(), egui::Theme::Dark);
    assert_eq!(
        palette_from_visuals(&ctx.global_style().visuals),
        HIGH_CONTRAST
    );
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(shapes.len() > 25);
    assert!(has_text(&shapes, "Tema"));

    // The browser build persists the theme in eframe storage under THEME_KEY.
    let mut storage = MemoryStorage::default();
    eframe::App::save(&mut app, &mut storage);
    assert_eq!(
        storage.0.get(THEME_KEY).map(String::as_str),
        Some("high-contrast")
    );

    // A fresh session restores the tag and applies the palette on its first frame.
    let ctx = Context::default();
    Workbench::configure(&ctx);
    assert_eq!(palette_from_visuals(&ctx.global_style().visuals), LIGHT);
    let mut restored = Workbench::from_lesson("tank")?;
    restored.restore_layout(Some(&storage));
    assert_eq!(restored.theme, crate::style::AppTheme::HighContrast);
    frame(&mut restored, &ctx, vec![]);
    assert_eq!(
        palette_from_visuals(&ctx.global_style().visuals),
        HIGH_CONTRAST
    );
    assert_eq!(ctx.global_style().visuals.panel_fill, HIGH_CONTRAST.paper);

    // Returning to dark clears the reinforced strokes instead of leaving them behind.
    restored.execute_command(
        &ctx,
        palette::CommandAction::SetTheme(crate::style::AppTheme::Dark),
    );
    assert_eq!(
        palette_from_visuals(&ctx.global_style().visuals),
        crate::style::DARK
    );
    assert_eq!(
        ctx.global_style().visuals.widgets.inactive.bg_stroke.width,
        1.0
    );
    Ok(())
}

#[test]
fn first_run_asks_for_the_mode_and_the_choice_is_remembered() -> TestResult {
    let ctx = Context::default();
    // Without storage (tests, embedded use) nothing is asked.
    let mut app = Workbench::from_lesson("tank")?;
    app.restore_layout(None);
    assert!(!app.experience_prompt);

    // An empty storage is the first run: the chooser opens and nothing is saved yet.
    let mut storage = MemoryStorage::default();
    let mut app = Workbench::from_lesson("tank")?;
    app.restore_layout(Some(&storage));
    assert!(app.experience_prompt);
    eframe::App::save(&mut app, &mut storage);
    assert!(!storage.0.contains_key("clpsim.experience.v1"));
    frame(&mut app, &ctx, vec![]);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Como você quer começar?"));
    click(&mut app, &ctx, "Industrial")?;
    assert!(!app.experience_prompt);
    assert!(
        app.tutorial.is_none(),
        "industrial skips the first tutorial"
    );
    eframe::App::save(&mut app, &mut storage);

    // The next session reads the choice and does not ask again.
    let mut again = Workbench::from_lesson("tank")?;
    again.restore_layout(Some(&storage));
    assert!(!again.experience_prompt);
    assert_eq!(again.look.experience, experience::Experience::Industrial);

    // A damaged value falls back to asking, never to a broken state.
    eframe::Storage::set_string(&mut storage, "clpsim.experience.v1", "???".into());
    let mut broken = Workbench::from_lesson("tank")?;
    broken.restore_layout(Some(&storage));
    assert!(broken.experience_prompt);
    assert_eq!(broken.look.experience, experience::Experience::Educational);
    Ok(())
}

#[test]
fn industrial_brand_switches_terms_panels_headers_and_accent() -> TestResult {
    let generic = experience::Look::default();
    assert_eq!(generic.term("Rede"), "Rede");
    assert_eq!(generic.pane_title(Pane::Tags), "Tags");
    assert_eq!(generic.network_label(0), "01");
    assert!(generic.accent(false).is_none());

    for (id, rede, tags, net, light, dark) in [
        (
            "iec",
            "Network",
            "Variable table",
            "Network 1",
            (86, 106, 122),
            (159, 180, 196),
        ),
        (
            "siemens",
            "Network",
            "Tag table",
            "Network 1",
            (14, 124, 134),
            (98, 196, 196),
        ),
        (
            "slc",
            "Rung",
            "Data table",
            "Rung 0000",
            (170, 70, 58),
            (224, 141, 127),
        ),
        (
            "mitsubishi",
            "Ladder block",
            "Device table",
            "Ladder block 1",
            (176, 90, 42),
            (230, 160, 107),
        ),
        (
            "clic",
            "Rede",
            "Tabela de variáveis",
            "Rede 01",
            (47, 95, 163),
            (127, 167, 224),
        ),
    ] {
        let mut app = Workbench::from_lesson("motor")?;
        app.change_profile(Profile::builtin(id)?);
        app.set_experience(experience::Experience::Industrial);
        assert_eq!(
            app.look.brand(),
            brand::Brand::from_syntax(app.editor.project.profile.syntax)
        );
        assert_eq!(app.look.term("Rede"), rede, "{id}: network term");
        assert_eq!(app.look.pane_title(Pane::Tags), tags, "{id}: tags panel");
        assert_eq!(app.look.network_label(0), net, "{id}: network header");
        assert_eq!(
            app.look.accent(false),
            Some(Color32::from_rgb(light.0, light.1, light.2)),
            "{id}: light accent"
        );
        assert_eq!(
            app.look.accent(true),
            Some(Color32::from_rgb(dark.0, dark.1, dark.2)),
            "{id}: dark accent"
        );
        // Educational keeps the generic vocabulary and blue highlights.
        app.set_experience(experience::Experience::Educational);
        assert_eq!(app.look.term("Rede"), "Rede");
        assert_eq!(app.look.pane_title(Pane::Tags), "Tags");
        assert!(app.look.accent(false).is_none());
    }

    // Opening another lesson keeps the Industrial choice and follows the new profile syntax.
    let mut app = Workbench::from_lesson("motor")?;
    app.set_experience(experience::Experience::Industrial);
    app.change_profile(Profile::builtin("slc")?);
    assert_eq!(app.look.brand(), brand::Brand::Slc);
    let lesson = LESSONS[0].project()?;
    assert!(app.load(lesson, None));
    assert_eq!(app.look.experience, experience::Experience::Industrial);
    assert_eq!(app.look.brand(), brand::Brand::Siemens);
    Ok(())
}

#[test]
fn profile_conversion_updates_status_and_ladder_before_run() -> TestResult {
    use palette::CommandAction;
    let mut app = Workbench::from_lesson("tank")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    app.toggle_breakpoint(0);
    for (action, profile, addresses, old) in [
        (
            CommandAction::Profile("slc"),
            "slc",
            ["I:0/0", "O:0/0", "B3:0/0"],
            "siemens",
        ),
        (
            CommandAction::Undo,
            "siemens",
            ["I0.0", "Q0.0", "M0.0"],
            "slc",
        ),
        (
            CommandAction::Redo,
            "slc",
            ["I:0/0", "O:0/0", "B3:0/0"],
            "siemens",
        ),
    ] {
        app.execute_command(&ctx, action);
        let visible = all_rendered_texts(&frame(&mut app, &ctx, vec![]));
        let expected = Profile::builtin(profile)?;
        assert!(
            visible.contains(&expected.name),
            "status should show {}",
            expected.name
        );
        assert!(!visible.contains(&Profile::builtin(old)?.name));
        for address in addresses {
            assert!(
                visible.iter().any(|s| s.contains(address)),
                "missing {address}"
            );
        }
        assert!(!visible.iter().any(|s| s.contains("Alterações pendentes")));
        assert_eq!(app.sim.profile, expected);
        assert_eq!(app.sim.tags, app.editor.project.tags);
        assert_eq!(app.wiring_edit, app.editor.project.wiring);
        assert_eq!(app.look.brand(), brand::Brand::from_syntax(expected.syntax));
        assert_eq!(app.source, formatted_program(&app.editor.project));
        assert_eq!(app.sim.plc.mode(), Mode::Program);
        assert_eq!(app.sim.plc.clock.scans, 0);
        assert!(app.sim.plc.breakpoints.contains(&0));
        assert!(!app.playing);
        assert_eq!(app.dirty(), profile == "slc");
    }

    // CLIC has no space for the tank's analog output. A refusal leaves the current view usable.
    let revision = app.editor.revision;
    app.change_profile(Profile::builtin("clic")?);
    assert_eq!(app.editor.revision, revision);
    assert_eq!(app.sim.profile, Profile::builtin("slc")?);
    assert_eq!(app.compiled, Some(revision));
    assert!(app.last_notice.is_some());
    app.mode(Mode::Run);
    assert!(app.playing);
    Ok(())
}

#[test]
fn slc_brand_uses_rslogix_500_label_and_terms() -> TestResult {
    assert_eq!(
        brand::Brand::Slc.name(),
        "Allen-Bradley SLC 500 (RSLogix 500)"
    );
    let look = experience::Look {
        experience: experience::Experience::Industrial,
        brand: brand::Brand::Slc,
    };
    for (generic, expected) in [
        ("Programa", "Program file"),
        ("Texto", "Ladder text"),
        ("Tags", "Data table"),
        ("Tabela de tags", "Data table"),
        ("Nova tag", "New symbol"),
        ("Adicionar tag", "Add symbol"),
        ("Editar tag", "Edit symbol"),
        ("Atualizar tag", "Update symbol"),
        ("Tag", "Symbol"),
        ("Rede", "Rung"),
    ] {
        assert_eq!(look.term(generic), expected, "{generic}");
    }
    for generic in [
        "Programa",
        "Texto",
        "Tags",
        "Tabela de tags",
        "Nova tag",
        "Adicionar tag",
        "Editar tag",
        "Atualizar tag",
        "Tag",
        "Rede",
        "Planta",
        "E/S",
        "Falhas",
        "Propriedades",
        "Referência cruzada",
        "Tendências",
        "Diagrama de bits",
        "Observação e força",
        "Eventos",
    ] {
        let text = look.term(generic);
        for forbidden in ["Studio 5000", "Logix", "Controller Tags", "Routine"] {
            assert!(
                !text.contains(forbidden),
                "{generic}: SLC term {text:?} uses Logix wording {forbidden:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn industrial_electrical_view_stays_neutral_across_brands() -> TestResult {
    // The electrical view keeps its generic Portuguese electrical terms in every brand: the
    // brand vocabulary lives in the Ladder, panels and instruction box, never mixed into the
    // wiring diagram or its title.
    for (id, _) in BUILTINS {
        let ctx = Context::default();
        let mut app = Workbench::from_lesson("motor")?;
        app.change_profile(Profile::builtin(id)?);
        app.set_experience(experience::Experience::Industrial);
        assert_eq!(
            app.look.pane_title(Pane::Electrical),
            "Visão elétrica",
            "{id}: electrical pane title"
        );
        app.reveal(Pane::Electrical);
        app.electrical.view = electrical::View::Command;
        frame(&mut app, &ctx, vec![]);
        let shapes = frame(&mut app, &ctx, vec![]);
        for needle in ["Painel de comando", "Diagrama de comando", "Rede 1"] {
            assert!(
                has_text(&shapes, needle),
                "{id}: neutral electrical text {needle:?} missing"
            );
        }
    }
    Ok(())
}

#[test]
fn every_profile_instruction_has_a_brand_folder() -> TestResult {
    for (id, _) in BUILTINS {
        let profile = Profile::builtin(id)?;
        let family = brand::Brand::from_syntax(profile.syntax);
        for op in &profile.instructions {
            assert!(
                family.folder_for(op).is_some(),
                "{id}: instruction {op} has no folder in the brand palette"
            );
        }
    }
    assert_eq!(
        brand::Brand::Siemens.folder_for("TON"),
        Some("Timer operations")
    );
    assert_eq!(brand::Brand::Slc.folder_for("NO"), Some("Bit"));
    assert_eq!(
        brand::Brand::Mitsubishi.folder_for("COIL"),
        Some("Contatos e bobinas")
    );
    assert_eq!(brand::Brand::Clic.folder_for("MOVE"), Some("Movimento"));
    assert_eq!(brand::Brand::Iec.folder_for("CTU"), Some("Counters"));
    assert!(brand::all_known_instructions().contains("PID"));
    Ok(())
}

#[test]
fn industrial_skin_renders_brand_panels_network_and_instruction_folders() -> TestResult {
    for (id, tags_title, network, mnemonic, folders, address) in [
        (
            "siemens",
            "Tag table",
            "Network 1",
            "NO",
            &[
                "Bit logic",
                "Timer operations",
                "Counter operations",
                "Program control",
            ][..],
            "I0.0",
        ),
        (
            "slc",
            "Data table",
            "Rung 0000",
            "XIC",
            &["Bit", "Timer/Counter", "Compare", "Compute/Math"][..],
            "I:0/0",
        ),
        (
            "mitsubishi",
            "Device table",
            "Ladder block 1",
            "LD",
            &["Contatos e bobinas", "Temporizadores", "Contadores"][..],
            "X0",
        ),
        (
            "clic",
            "Tabela de variáveis",
            "Rede 01",
            "NO",
            &["Contatos e saídas", "Temporizadores", "Contadores"][..],
            "I1",
        ),
        (
            "iec",
            "Variable table",
            "Network 1",
            "NO",
            &["Bit logic", "Timers", "Counters"][..],
            "%IX0.0",
        ),
    ] {
        let ctx = Context::default();
        Workbench::configure(&ctx);
        let mut app = Workbench::from_lesson("motor")?;
        app.change_profile(Profile::builtin(id)?);
        app.set_experience(experience::Experience::Industrial);
        for _ in 0..3 {
            frame(&mut app, &ctx, vec![]);
        }
        let shapes = frame(&mut app, &ctx, vec![]);
        let texts = all_rendered_texts(&shapes);
        assert!(
            texts.iter().any(|text| text.contains(tags_title)),
            "{id}: panel title {tags_title:?} missing"
        );
        assert!(
            texts.iter().any(|text| text.contains(network)),
            "{id}: network header {network:?} missing"
        );

        app.new_block("NO");
        frame(&mut app, &ctx, vec![]);
        let shapes = frame(&mut app, &ctx, vec![]);
        let texts = all_rendered_texts(&shapes);
        for folder in folders {
            assert!(
                texts.iter().any(|text| text == folder),
                "{id}: instruction folder {folder:?} missing"
            );
        }
        assert!(
            texts.iter().any(|text| text == mnemonic),
            "{id}: mnemonic {mnemonic:?} missing from the instruction box"
        );
        assert!(
            texts.iter().any(|text| text.contains(address)),
            "{id}: address format hint {address:?} missing"
        );
        app.block = None;
    }
    Ok(())
}

#[test]
fn industrial_panel_titles_and_short_labels_follow_brand_vocabulary() -> TestResult {
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for (id, diagnostics, instructions, exercise, counts, empty, block, branch, rename, status) in [
        (
            "siemens",
            "Diagnostics",
            "Instructions",
            "Exercise",
            "0 errors · 0 warnings",
            "No errors or warnings found.",
            "+ Block",
            "+ Branch",
            "Rename tag…",
            "Errors 0 · Warnings 0",
        ),
        (
            "slc",
            "Diagnostics",
            "Instructions",
            "Exercise",
            "0 errors · 0 warnings",
            "No errors or warnings found.",
            "+ Block",
            "+ Branch",
            "Rename symbol…",
            "Errors 0 · Warnings 0",
        ),
        (
            "mitsubishi",
            "Diagnostics",
            "Instructions",
            "Exercise",
            "0 errors · 0 warnings",
            "No errors or warnings found.",
            "+ Block",
            "+ Branch",
            "Rename device…",
            "Errors 0 · Warnings 0",
        ),
        (
            "clic",
            "Diagnósticos",
            "Paleta de instruções",
            "Exercício",
            "0 erros · 0 avisos",
            "Nenhum erro ou aviso encontrado.",
            "+ Bloco",
            "+ Ramo",
            "Renomear tag…",
            "Erros 0 · Avisos 0",
        ),
        (
            "iec",
            "Diagnostics",
            "Instructions",
            "Exercise",
            "0 errors · 0 warnings",
            "No errors or warnings found.",
            "+ Block",
            "+ Branch",
            "Rename variable…",
            "Errors 0 · Warnings 0",
        ),
    ] {
        let mut app = Workbench::new(Project::free("Rótulos", id)?)?;
        app.set_experience(experience::Experience::Industrial);
        assert_eq!(
            app.look.pane_title(Pane::Diagnostics),
            diagnostics,
            "{id}: diagnostics pane"
        );
        assert_eq!(
            app.look.pane_title(Pane::Instructions),
            instructions,
            "{id}: instructions pane"
        );
        assert_eq!(
            app.look.pane_title(Pane::Exercise),
            exercise,
            "{id}: exercise pane"
        );
        assert_eq!(
            app.look.pane_title(Pane::Electrical),
            "Visão elétrica",
            "{id}: electrical pane stays neutral"
        );
        assert_eq!(app.look.term("Renomear tag…"), rename, "{id}: rename label");

        app.reveal(Pane::Diagnostics);
        for _ in 0..3 {
            frame(&mut app, &ctx, vec![]);
        }
        let shapes = frame(&mut app, &ctx, vec![]);
        let texts = all_rendered_texts(&shapes);
        assert!(
            texts.iter().any(|text| text == diagnostics),
            "{id}: diagnostics tab title missing from {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text == counts),
            "{id}: diagnostics counts missing from {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text == empty),
            "{id}: diagnostics empty message missing from {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text == status),
            "{id}: status bar counts missing from {texts:?}"
        );

        app.reveal(Pane::Instructions);
        for _ in 0..3 {
            frame(&mut app, &ctx, vec![]);
        }
        let shapes = frame(&mut app, &ctx, vec![]);
        let texts = all_rendered_texts(&shapes);
        assert!(
            texts.iter().any(|text| text == instructions),
            "{id}: instructions tab title missing from {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text == block),
            "{id}: block label {block:?} missing from {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text == branch),
            "{id}: branch label {branch:?} missing from {texts:?}"
        );
    }
    Ok(())
}

#[test]
fn render_brand_screenshots() -> TestResult {
    let Some(folder) = std::env::var_os("CLPSIM_BRAND_SHOTS") else {
        return Ok(());
    };
    let folder = std::path::PathBuf::from(folder);
    fs::create_dir_all(&folder)?;
    for (id, slug) in [
        ("siemens", "siemens"),
        ("slc", "slc"),
        ("mitsubishi", "mitsubishi"),
        ("clic", "clic"),
        ("iec", "iec"),
    ] {
        for dark in [false, true] {
            let mut app = Workbench::from_lesson("conveyor")?;
            app.change_profile(Profile::builtin(id)?);
            app.set_experience(experience::Experience::Industrial);
            app.play_lesson();
            while app.playing && app.sim.now_ms < 4_000 {
                app.scan(false);
            }
            if dark {
                app.theme = crate::style::AppTheme::Dark;
            }
            let mut renderer = crate::capture::Renderer::new(1400, 880, dark)?;
            let pixels = renderer.render(&mut app, 4)?;
            let name = format!(
                "marcas-{slug}-{}.png",
                if dark { "escuro" } else { "claro" }
            );
            let mut encoder = png::Encoder::new(
                BufWriter::new(fs::File::create(folder.join(name))?),
                1400,
                880,
            );
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.write_header()?.write_image_data(pixels)?;
        }
    }
    Ok(())
}

#[test]
fn render_experience_screenshots() -> TestResult {
    let Some(folder) = std::env::var_os("CLPSIM_MODE_SHOTS") else {
        return Ok(());
    };
    fs::create_dir_all(&folder)?;
    for (mode, name) in [
        (experience::Experience::Educational, "educativo"),
        (experience::Experience::Industrial, "industrial"),
    ] {
        for dark in [false, true] {
            let mut app = Workbench::from_lesson("tank")?;
            app.play_lesson();
            while app.playing && app.sim.now_ms < 6000 {
                app.scan(false);
            }
            app.set_experience(mode);
            if dark {
                app.theme = crate::style::AppTheme::Dark;
            }
            let tone = if dark { "escuro" } else { "claro" };
            let path = Path::new(&folder).join(format!("modo-{name}-{tone}.png"));
            snapshot_themed(&mut app, 1400, 880, dark, &path)?;
        }
    }
    Ok(())
}

#[test]
fn render_electrical_screenshots() -> TestResult {
    let Some(folder) = std::env::var_os("CLPSIM_ELECTRICAL_SHOTS") else {
        return Ok(());
    };
    fs::create_dir_all(&folder)?;
    for (lesson, view, name) in [
        ("motor", electrical::View::Control, "controle"),
        ("motor", electrical::View::Command, "comando"),
        ("star_delta", electrical::View::Power, "forca"),
    ] {
        for dark in [false, true] {
            let mut app = Workbench::from_lesson(lesson)?;
            app.play_lesson();
            // The power circuit is shown with the motor already in delta, current on every wire.
            let on = |app: &Workbench, port: &str| {
                app.sim
                    .links
                    .get(port)
                    .and_then(|a| app.sim.plc.memory.read(*a).ok())
                    == Some(clp_core::Value::Bool(true))
            };
            while app.playing && app.sim.now_ms < 6000 {
                app.scan(false);
                if view == electrical::View::Power && on(&app, "delta") && on(&app, "main") {
                    break;
                }
            }
            if dark {
                app.theme = crate::style::AppTheme::Dark;
            }
            app.reveal(Pane::Electrical);
            app.electrical.view = view;
            let tone = if dark { "escuro" } else { "claro" };
            let path = Path::new(&folder).join(format!("eletrica-{name}-{tone}.png"));
            let (width, height) = if view == electrical::View::Power {
                (1800, 1100)
            } else {
                (1400, 880)
            };
            snapshot_themed(&mut app, width, height, dark, &path)?;
        }
    }
    Ok(())
}

#[test]
fn electrical_view_opens_from_the_plant_and_follows_the_wiring() -> TestResult {
    let mut app = Workbench::from_lesson("motor")?;
    let ctx = Context::default();
    frame(&mut app, &ctx, vec![]);
    assert!(!app.is_pane_active(Pane::Electrical));
    click(&mut app, &ctx, "Visão elétrica")?;
    frame(&mut app, &ctx, vec![]);
    assert!(app.is_pane_active(Pane::Electrical));
    let shapes = frame(&mut app, &ctx, vec![]);
    for needle in ["Painel de comando", "Diagrama de comando", "+24 V", "I0.0"] {
        assert!(has_text(&shapes, needle), "missing {needle}");
    }
    // The motor lesson has a motor, so the power circuit is offered too.
    assert!(has_text(&shapes, "Força"));

    // Pointing at a device links it with the Ladder through its address.
    let caption = text_center(&shapes, "S1 · START").ok_or("missing the START caption")?;
    let device = caption - egui::vec2(0.0, 22.0);
    frame(&mut app, &ctx, vec![egui::Event::PointerMoved(device)]);
    frame(&mut app, &ctx, vec![egui::Event::PointerMoved(device)]);
    assert!(app.hovered_address.is_some());

    // A click on a pushbutton presses it for a moment, like the plant buttons.
    click_at(&mut app, &ctx, device);
    assert!(app.release_at.contains_key("start"));
    Ok(())
}

#[test]
fn electrical_view_tabs_show_the_relay_diagram_and_the_power_circuit() -> TestResult {
    let mut app = Workbench::from_lesson("star_delta")?;
    let ctx = Context::default();
    app.reveal(Pane::Electrical);
    app.electrical.view = electrical::View::Command;
    frame(&mut app, &ctx, vec![]);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Comando geral"), "rung titles are listed");
    app.electrical.view = electrical::View::Power;
    frame(&mut app, &ctx, vec![]);
    let shapes = frame(&mut app, &ctx, vec![]);
    for needle in ["Q1", "K1", "K2", "K3", "F1"] {
        assert!(has_text(&shapes, needle), "missing {needle}");
    }
    Ok(())
}

/// The line segment that starts near `from`, with its far end and its width.
fn segment_from(
    shapes: &[egui::epaint::ClippedShape],
    from: egui::Pos2,
) -> Option<(egui::Pos2, f32)> {
    shapes.iter().find_map(|item| match &item.shape {
        egui::Shape::LineSegment { points, stroke }
            if points[0].distance(from) < 2.5 && points[1].distance(points[0]) > 1.0 =>
        {
            Some((points[1], stroke.width))
        }
        _ => None,
    })
}

const LIT: f32 = 2.6;

/// Screenshot of the plant panel with the NA/NF legend, gated by `CLPSIM_LEGEND_SHOTS=<dir>`.
#[test]
fn render_contact_legend_screenshot() -> TestResult {
    let Some(folder) = std::env::var_os("CLPSIM_LEGEND_SHOTS") else {
        return Ok(());
    };
    fs::create_dir_all(&folder)?;
    let mut app = Workbench::from_lesson("tank")?;
    app.play_lesson();
    while app.playing && app.sim.now_ms < 3000 {
        app.scan(false);
    }
    snapshot_themed(
        &mut app,
        1400,
        880,
        false,
        &Path::new(&folder).join("painel-legenda-na-nf.png"),
    )
}

#[test]
fn the_plant_panel_legend_and_the_electrical_view_agree_on_na_and_nf() -> TestResult {
    let mut pushbuttons = 0;
    for lesson in LESSONS {
        let model = clp_scenario::electrical(&lesson.project()?)?;
        for device in &model.inputs {
            if !matches!(device.symbol, DeviceSymbol::Push | DeviceSymbol::PushNc) {
                continue;
            }
            pushbuttons += 1;
            let contact = crate::plant_view::Contact::of(device.port);
            let expected = if device.normally_closed { "NF" } else { "NA" };
            assert_eq!(
                contact.tag(),
                expected,
                "{}: {} legend differs from the electrical view",
                lesson.id,
                device.port
            );
        }
    }
    assert!(pushbuttons >= 15, "pushbuttons checked: {pushbuttons}");
    // The legend the student sees on the stop button and on the emergency stop.
    assert_eq!(crate::plant_view::Contact::of("stop").tag(), "NA");
    assert_eq!(crate::plant_view::Contact::of("estop").tag(), "NF");
    Ok(())
}

#[test]
fn every_lesson_draws_each_device_by_its_wiring_and_signal() -> TestResult {
    for lesson in LESSONS {
        let mut app = Workbench::from_lesson(lesson.id)?;
        app.play_lesson();
        app.reveal(Pane::Electrical);
        app.electrical.view = electrical::View::Control;
        let ctx = Context::default();
        let model = clp_scenario::electrical(&app.editor.project)?;
        let mut checked = 0;
        for target in [0, 1200, 2600, 4500] {
            while app.playing && app.sim.now_ms < target {
                app.scan(false);
            }
            frame(&mut app, &ctx, vec![]);
            let shapes = frame(&mut app, &ctx, vec![]);
            let powered = app.sim.plant.powered();
            for device in model.inputs.iter().chain(&model.outputs) {
                let name = format!("{}: {} {}", lesson.id, device.name, device.port);
                let value = app
                    .sim
                    .links
                    .get(device.port)
                    .and_then(|a| app.sim.plc.memory.read(*a).ok())
                    .ok_or_else(|| format!("{name}: sem valor"))?;
                let on = match value {
                    Value::Bool(b) => b,
                    Value::Real(r) => r > 0.0,
                    _ => false,
                };
                let caption = text_center(&shapes, &format!("{} · {}", device.name, device.label))
                    .ok_or_else(|| format!("{name}: sem legenda"))?;
                let c = caption - egui::vec2(0.0, 22.0);
                // The wire after the device is lit exactly while the signal is 1.
                let (_, width) = segment_from(&shapes, c + egui::vec2(24.0, 0.0))
                    .ok_or_else(|| format!("{name}: sem fio de saída"))?;
                assert_eq!(
                    width == LIT,
                    on && powered,
                    "{name}: fio com valor {value:?}"
                );
                let is_contact = matches!(
                    device.symbol,
                    DeviceSymbol::Push
                        | DeviceSymbol::PushNc
                        | DeviceSymbol::Selector
                        | DeviceSymbol::Thermal
                );
                if !is_contact {
                    continue;
                }
                // The contact is closed exactly while the signal is 1, so a normally closed
                // button (it rests at 1) opens when it is actuated.
                let (tip, _) = segment_from(&shapes, c + egui::vec2(-9.0, 0.0))
                    .ok_or_else(|| format!("{name}: sem lâmina"))?;
                let closed = tip.distance(c + egui::vec2(9.0, 0.0)) < 2.5;
                assert_eq!(closed, on, "{name}: contato com valor {value:?}");
                checked += 1;
                let bar = segment_from(&shapes, c + egui::vec2(3.0, -7.0)).is_some();
                assert_eq!(bar, device.normally_closed, "{name}: marca de contato NF");
                let hint = app.sim.plant.ports().iter().find(|p| p.name == device.port);
                if device.normally_closed {
                    assert_eq!(hint.map(|p| p.initial), Some(Value::Bool(true)), "{name}");
                }
            }
        }
        let contacts = model.inputs.iter().filter(|d| {
            matches!(
                d.symbol,
                DeviceSymbol::Push
                    | DeviceSymbol::PushNc
                    | DeviceSymbol::Selector
                    | DeviceSymbol::Thermal
            )
        });
        assert_eq!(
            checked,
            contacts.count() * 4,
            "{}: contatos conferidos",
            lesson.id
        );
    }
    Ok(())
}

#[test]
fn a_normally_closed_button_opens_when_it_is_actuated() -> TestResult {
    let mut app = Workbench::from_lesson("panel")?;
    app.play_lesson();
    app.reveal(Pane::Electrical);
    app.electrical.view = electrical::View::Control;
    let ctx = Context::default();
    let model = clp_scenario::electrical(&app.editor.project)?;
    let estop = model
        .inputs
        .iter()
        .find(|d| d.port == "estop")
        .ok_or("a aula do painel tem parada de emergência")?;
    let title = format!("{} · {}", estop.name, estop.label);
    let draw = |app: &mut Workbench| -> Result<(bool, f32), Box<dyn Error>> {
        app.scan(false);
        frame(app, &ctx, vec![]);
        let shapes = frame(app, &ctx, vec![]);
        let caption = text_center(&shapes, &title).ok_or("sem legenda do botão de emergência")?;
        let c = caption - egui::vec2(0.0, 22.0);
        let (tip, _) = segment_from(&shapes, c + egui::vec2(-9.0, 0.0)).ok_or("sem lâmina")?;
        let (_, wire) =
            segment_from(&shapes, c + egui::vec2(24.0, 0.0)).ok_or("sem fio de saída")?;
        Ok((tip.distance(c + egui::vec2(9.0, 0.0)) < 2.5, wire))
    };
    let (closed, wire) = draw(&mut app)?;
    assert!(closed && wire == LIT, "rests closed with the signal at 1");
    app.control("estop", Value::Bool(true));
    let (closed, wire) = draw(&mut app)?;
    assert!(!closed && wire != LIT, "actuated: contact open, wire dark");
    Ok(())
}

#[test]
fn held_controls_toggle_from_physical_state_and_selector_is_exclusive() -> TestResult {
    let mut app = Workbench::from_lesson("panel")?;
    let on = |app: &Workbench, name: &str| {
        app.sim.plant.controls().get(name) == Some(&Value::Bool(true))
    };
    // The emergency stop control is its physical position (pressed), while the NC contact
    // rests closed and energizes the input at 1.
    assert!(!on(&app, "estop"));
    assert_eq!(app.sim.plant.signal("estop")?, Value::Bool(true));
    app.toggle_control("estop");
    assert!(on(&app, "estop"));
    assert_eq!(app.sim.plant.signal("estop")?, Value::Bool(false));
    app.toggle_control("estop");
    assert!(!on(&app, "estop"));
    assert_eq!(app.sim.plant.signal("estop")?, Value::Bool(true));

    app.toggle_control("sel_auto");
    assert!(on(&app, "sel_auto"));
    app.toggle_control("sel_manual");
    assert!(on(&app, "sel_manual"));
    assert!(
        !on(&app, "sel_auto"),
        "Manual and Auto cannot stay on together"
    );
    app.toggle_control("sel_manual");
    assert!(!on(&app, "sel_manual"));

    for (lesson, name) in [("motor", "permit"), ("gate", "car"), ("oven", "automatic")] {
        let mut other = Workbench::from_lesson(lesson)?;
        let before = on(&other, name);
        other.toggle_control(name);
        assert_eq!(on(&other, name), !before, "{lesson}: {name}");
    }
    Ok(())
}

#[test]
fn electrical_view_operates_free_panel_devices() -> TestResult {
    let mut project = Project::free("Painel livre", "iec")?;
    project.add_io(IoElement::new(
        "botao",
        IoKind::Button {
            form: ContactForm::NormallyOpen,
            latching: false,
        },
    ))?;
    project.add_io(IoElement::new("lamp", IoKind::Lamp))?;
    project.program = "NO(BOTAO) COIL(LAMP)".parse()?;
    let mut app = Workbench::new(project)?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    app.reveal(Pane::Electrical);
    app.electrical.view = electrical::View::Control;
    for _ in 0..4 {
        frame(&mut app, &ctx, vec![]);
    }
    let shapes = frame(&mut app, &ctx, vec![]);
    let caption = shapes
        .iter()
        .find_map(|item| match &item.shape {
            egui::Shape::Text(text) if text.galley.text().ends_with("· BOTAO") => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .ok_or("missing free-panel BOTAO caption")?;
    let release_at = app.sim.next_scan_ms.saturating_add(180);
    click_at(&mut app, &ctx, caption - egui::vec2(0.0, 22.0));
    assert_eq!(
        app.sim.plant.controls().get("botao"),
        Some(&Value::Bool(true)),
        "clicking the free-panel button operates its contact"
    );
    assert_eq!(
        app.release_at.get("botao"),
        Some(&(release_at, Value::Bool(false))),
        "the momentary button returns to rest after the pulse"
    );
    Ok(())
}

#[test]
fn the_star_delta_power_circuit_is_complete_and_fits_the_panel() -> TestResult {
    for (width, height) in [(1400, 880), (1800, 1100)] {
        let mut app = Workbench::from_lesson("star_delta")?;
        app.reveal(Pane::Electrical);
        app.electrical.view = electrical::View::Power;
        let ctx = Context::default();
        let mut raw = viewport(width, height);
        let mut shapes = Vec::new();
        for _ in 0..3 {
            raw.events.clear();
            let mut output = ctx.run_ui(raw.clone(), |ui| app.show(ui));
            output.textures_delta.clear();
            shapes = output.shapes;
        }
        for needle in [
            "Q1", "K1", "F1", "K2", "K3", "U1", "V1", "W1", "U2", "V2", "W2",
        ] {
            assert!(
                has_text(&shapes, needle),
                "{width}x{height}: falta {needle}"
            );
        }
        let (avail, drawn) = app
            .electrical
            .power_fit
            .ok_or("o circuito não foi desenhado")?;
        assert!(avail.is_finite(), "{width}x{height}: espaço infinito");
        assert!(
            drawn.x <= avail.x + 0.5 && drawn.y <= avail.y,
            "{width}x{height}: circuito {drawn:?} maior que o espaço {avail:?}"
        );
    }
    Ok(())
}

#[test]
fn electrical_view_without_a_motor_has_no_power_tab_and_empty_program_is_explained() -> TestResult {
    let mut app = Workbench::from_lesson("tank")?;
    let ctx = Context::default();
    app.reveal(Pane::Electrical);
    frame(&mut app, &ctx, vec![]);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(!has_text(&shapes, "Força"));
    app.electrical.view = electrical::View::Command;
    app.editor.project.program.rungs.clear();
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "O programa está vazio"));
    Ok(())
}

#[test]
fn render_header_screenshots() -> TestResult {
    let Some(folder) = std::env::var_os("CLPSIM_HEADER_SHOTS") else {
        return Ok(());
    };
    fs::create_dir_all(&folder)?;
    for (dark, w, h) in [
        (false, 1400, 880),
        (true, 1400, 880),
        (false, 920, 620),
        (true, 920, 620),
    ] {
        let mut app = Workbench::from_lesson("tank")?;
        app.play_lesson();
        while app.playing && app.sim.now_ms < 6000 {
            app.scan(false);
        }
        if dark {
            app.theme = crate::style::AppTheme::Dark;
        }
        let name = format!("barra-{}-{w}.png", if dark { "escuro" } else { "claro" });
        snapshot_themed(&mut app, w, h, dark, &Path::new(&folder).join(name))?;
    }
    // Open tool tip over "Passo" and the forces warning of the status bar.
    for dark in [false, true] {
        let tone = if dark { "escuro" } else { "claro" };
        let mut app = Workbench::from_lesson("tank")?;
        app.play_lesson();
        while app.playing && app.sim.now_ms < 6000 {
            app.scan(false);
        }
        if dark {
            app.theme = crate::style::AppTheme::Dark;
        }
        let tip = Path::new(&folder).join(format!("barra-dica-{tone}.png"));
        snapshot_hover(
            &mut app,
            1400,
            880,
            dark,
            Some(egui::pos2(950.0, 60.0)),
            &tip,
        )?;
        let start = *app.sim.links.get("start").ok_or("missing start link")?;
        app.force(start, Some(Value::Bool(true)));
        let forced = Path::new(&folder).join(format!("barra-forcamentos-{tone}.png"));
        snapshot_themed(&mut app, 1400, 880, dark, &forced)?;
    }
    Ok(())
}

#[test]
fn render_documentation() -> TestResult {
    let Some(folder) = std::env::var_os("CLPSIM_SCREENSHOTS") else {
        return Ok(());
    };
    fs::create_dir_all(&folder)?;
    for (id, at, dock, w, h) in [
        ("tank", 10_500, Pane::Trend, 1400, 880),
        ("star_delta", 3300, Pane::Bits, 1400, 880),
        ("oven", 24_000, Pane::Trend, 1400, 880),
        ("conveyor", 4700, Pane::Watch, 920, 620),
    ] {
        let mut app = Workbench::from_lesson(id)?;
        app.play_lesson();
        while app.playing && app.sim.now_ms < at {
            app.scan(false);
        }
        app.reveal(dock);
        snapshot(
            &mut app,
            w,
            h,
            &Path::new(&folder).join(format!("{id}.png")),
        )?;
    }
    Ok(())
}

// Reuses the CPU renderer shared with the GIF export; works in CI without a display.
fn snapshot(app: &mut Workbench, w: usize, h: usize, path: &Path) -> TestResult {
    snapshot_themed(app, w, h, false, path)
}

fn snapshot_themed(app: &mut Workbench, w: usize, h: usize, dark: bool, path: &Path) -> TestResult {
    snapshot_hover(app, w, h, dark, None, path)
}

fn snapshot_hover(
    app: &mut Workbench,
    w: usize,
    h: usize,
    dark: bool,
    hover: Option<egui::Pos2>,
    path: &Path,
) -> TestResult {
    let mut renderer = crate::capture::Renderer::new(w, h, dark)?;
    let passes = if let Some(pos) = hover {
        renderer.hover(pos);
        8
    } else {
        4
    };
    let pixels = renderer.render(app, passes)?;
    let mut encoder =
        png::Encoder::new(BufWriter::new(fs::File::create(path)?), w as u32, h as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(pixels)?;
    Ok(())
}

fn frame(
    app: &mut Workbench,
    ctx: &Context,
    events: Vec<egui::Event>,
) -> Vec<egui::epaint::ClippedShape> {
    let mut raw = viewport(1400, 880);
    raw.events = events;
    let mut output = ctx.run_ui(raw, |ui| app.show(ui));
    output.textures_delta.clear();
    output.shapes
}

fn click(app: &mut Workbench, ctx: &Context, title: &str) -> TestResult {
    let pos = frame(app, ctx, vec![])
        .iter()
        .find_map(|item| {
            if let egui::Shape::Text(text) = &item.shape
                && text.galley.text() == title
            {
                Some(text.visual_bounding_rect().center())
            } else {
                None
            }
        })
        .ok_or_else(|| format!("Missing widget {title}"))?;
    click_at(app, ctx, pos);
    Ok(())
}

fn click_at(app: &mut Workbench, ctx: &Context, pos: egui::Pos2) {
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
        );
    }
}

#[test]
fn pointer_and_keyboard_interact_with_real_widgets() -> TestResult {
    let mut app = Workbench::from_lesson("tank")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    click(&mut app, &ctx, "Partida")?;
    app.scan(false);
    assert_eq!(app.sim.plant.signal("pump")?, Value::Bool(true));
    click(&mut app, &ctx, "Pausar")?;
    assert!(app.sim.plc.paused());
    click(&mut app, &ctx, "Passo")?;
    assert_eq!(app.sim.plc.clock.scans, 2);
    click(&mut app, &ctx, "RUN")?;
    assert!(app.playing);
    click(&mut app, &ctx, "+ Ramo")?;
    // Online edit: an unfinished parallel branch keeps the PLC in RUN on the last valid program.
    assert_eq!(app.sim.plc.mode(), Mode::Run);
    assert!(app.playing);
    assert_ne!(app.compiled, Some(app.editor.revision));
    assert!(app.editor.can_undo());
    click(&mut app, &ctx, "Desfazer")?;
    assert!(app.editor.can_redo());
    let key = |pressed| egui::Event::Key {
        key: Key::F5,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    frame(&mut app, &ctx, vec![key(true), key(false)]);
    assert!(app.playing);
    click(&mut app, &ctx, "Exercício")?;
    click(&mut app, &ctx, "Começar com programa em branco")?;
    click(&mut app, &ctx, "Verificar")?;
    assert!(app.report.as_ref().is_some_and(|r| !r.passed()));
    Ok(())
}

#[test]
fn reopening_incomplete_work_disables_run_until_repaired() -> TestResult {
    let mut project = LESSONS[0].project()?;
    let good = project.program.clone();
    project.program = "NO(UNDEFINED) COIL(KM)".parse()?;
    let mut app = Workbench::new(Project::parse_ron(&project.to_ron()?)?)?;
    assert!(!app.playing);
    assert_eq!(app.sim.plc.mode(), Mode::Program);
    assert_eq!(app.editor.project.program, project.program);
    app.mode(Mode::Run);
    assert!(!app.playing);
    app.editor.change(|p, _| p.program = good);
    app.mode(Mode::Run);
    assert!(app.playing);
    assert_eq!(app.sim.plc.mode(), Mode::Run);
    Ok(())
}

#[test]
fn online_edit_in_run_keeps_clock_forces_and_retained_state() -> TestResult {
    let mut app = Workbench::from_lesson("motor")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    assert_eq!(app.sim.plc.mode(), Mode::Run);
    let start = *app.sim.links.get("start").ok_or("missing start link")?;
    let km = Address::new(Area::Output, 0);
    let lamp = Address::new(Area::Output, 1);
    app.force(start, Some(Value::Bool(true)));
    for _ in 0..3 {
        app.scan(false);
    }
    assert_eq!(app.sim.plc.memory.effective(km)?, Value::Bool(true));
    let retained = Address::new(Area::Marker, 0);
    app.sim.plc.memory.retain(retained, true)?;
    app.sim.plc.memory.write(retained, Value::Bool(true))?;
    let observed = *app.history.keys().next().ok_or("missing watched signal")?;
    let samples = app.history[&observed].len();
    assert!(
        samples > 0,
        "monitor history must have samples before the swap"
    );
    let scans = app.sim.plc.clock.scans;
    let now = app.sim.now_ms;
    assert!(scans > 0 && now > 0);

    // Online edit: the new program enters between scans and keeps clock, force and seal-in.
    let program: Diagram = "NO(START) COIL(KM)\nNO(KM) COIL(RUN_LAMP)".parse()?;
    app.editor.change(|p, _| p.program = program.clone());
    frame(&mut app, &ctx, vec![]);
    assert_eq!(app.compiled, Some(app.editor.revision));
    assert_eq!(app.sim.plc.mode(), Mode::Run);
    assert!(app.playing, "online edit does not stop the run");
    assert_eq!(app.sim.plc.clock.scans, scans, "scan count kept");
    assert_eq!(app.sim.now_ms, now, "virtual time kept");
    assert_eq!(
        app.sim.active_forces(),
        vec![(start, Value::Bool(true))],
        "active force kept"
    );
    assert_eq!(
        app.sim.plc.memory.effective(retained)?,
        Value::Bool(true),
        "retained value kept"
    );
    assert_eq!(
        app.history.get(&observed).map(VecDeque::len),
        Some(samples),
        "monitor history preserved across the online edit"
    );
    assert_eq!(app.sim.plc.program.networks.len(), 2);
    app.scan(false);
    assert_eq!(app.sim.plc.clock.scans, scans + 1);
    assert_eq!(
        app.sim.plc.memory.effective(lamp)?,
        Value::Bool(true),
        "the swapped program is already running"
    );

    // An invalid draft never stops the running PLC; it stays on the last valid program.
    let good_revision = app.editor.revision;
    let invalid: Diagram = "NO(UNDEFINED) COIL(KM)".parse()?;
    app.editor.change(|p, _| p.program = invalid.clone());
    frame(&mut app, &ctx, vec![]);
    assert_eq!(app.sim.plc.mode(), Mode::Run);
    assert!(app.playing);
    assert_eq!(app.compiled, Some(good_revision));
    assert_eq!(app.sim.plc.program.networks.len(), 2);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Alterações pendentes"));
    let scans = app.sim.plc.clock.scans;
    app.scan(false);
    assert_eq!(app.sim.plc.clock.scans, scans + 1);
    assert_eq!(
        app.sim.active_forces(),
        vec![(start, Value::Bool(true))],
        "force still kept while the draft is invalid"
    );

    // Fixing the draft applies it online again, still without resetting the clock.
    app.editor.change(|p, _| p.program = program.clone());
    frame(&mut app, &ctx, vec![]);
    assert_eq!(app.compiled, Some(app.editor.revision));
    assert_eq!(app.sim.plc.mode(), Mode::Run);
    assert_eq!(app.sim.plc.clock.scans, scans + 1);
    assert_eq!(app.sim.now_ms, now + 2 * app.sim.plc.timing.period_ms);
    Ok(())
}

#[test]
fn online_edit_pause_structural_fallback_and_apply_commands() -> TestResult {
    let ctx = Context::default();
    Workbench::configure(&ctx);

    // Paused RUN does not hot-swap: editing falls back to PROGRAM as before.
    let mut app = Workbench::from_lesson("motor")?;
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let start = *app.sim.links.get("start").ok_or("missing start link")?;
    app.force(start, Some(Value::Bool(true)));
    app.scan(false);
    app.execute_command(&ctx, palette::CommandAction::Pause);
    assert!(app.sim.plc.paused());
    let paused_program: Diagram = "NO(START) COIL(KM)".parse()?;
    app.editor.change(|p, _| p.program = paused_program.clone());
    frame(&mut app, &ctx, vec![]);
    assert_eq!(app.sim.plc.mode(), Mode::Program);
    assert!(!app.playing);
    assert!(!app.sim.plc.paused());
    assert_ne!(app.compiled, Some(app.editor.revision));

    // Explicit Validate and Run commands pass through apply_edits: in RUN they swap online.
    let mut app = Workbench::from_lesson("motor")?;
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let start = *app.sim.links.get("start").ok_or("missing start link")?;
    app.force(start, Some(Value::Bool(true)));
    app.scan(false);
    let scans = app.sim.plc.clock.scans;
    let now = app.sim.now_ms;
    let validated: Diagram = "NO(START) COIL(KM)".parse()?;
    app.editor.change(|p, _| p.program = validated.clone());
    app.execute_command(&ctx, palette::CommandAction::Validate);
    assert_eq!(app.compiled, Some(app.editor.revision));
    assert_eq!(app.sim.plc.mode(), Mode::Run);
    assert_eq!(app.sim.plc.clock.scans, scans);
    assert_eq!(app.sim.now_ms, now);

    let executed: Diagram = "NO(START) COIL(KM)\nNO(KM) COIL(RUN_LAMP)".parse()?;
    app.editor.change(|p, _| p.program = executed.clone());
    app.execute_command(&ctx, palette::CommandAction::Run);
    assert_eq!(app.compiled, Some(app.editor.revision));
    assert_eq!(app.sim.plc.mode(), Mode::Run);
    assert_eq!(app.sim.plc.clock.scans, scans);

    // Structural change (wiring) is refused by hot-swap and falls back to a full recompile.
    let mut app = Workbench::from_lesson("motor")?;
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let start = *app.sim.links.get("start").ok_or("missing start link")?;
    app.force(start, Some(Value::Bool(true)));
    app.scan(false);
    let original = app
        .editor
        .project
        .wiring
        .get("start")
        .cloned()
        .ok_or("missing start wiring")?;
    let used: BTreeSet<String> = app.editor.project.wiring.values().cloned().collect();
    let moved = (0..64)
        .map(|index| app.sim.profile.format(Address::new(Area::Input, index)))
        .find(|token| *token != original && !used.contains(token))
        .ok_or("no free input address to rewire start")?;
    app.editor.change(|p, _| {
        p.wiring.insert("start".into(), moved.clone());
    });
    frame(&mut app, &ctx, vec![]);
    assert_eq!(app.sim.plc.mode(), Mode::Program);
    assert!(!app.playing);
    assert_ne!(app.compiled, Some(app.editor.revision));
    assert!(
        app.logs
            .iter()
            .any(|entry| entry.text.contains("Online edit recusado")),
        "structural refusal must be logged"
    );
    // Returning to RUN rebuilds the simulation with the new wiring.
    app.mode(Mode::Run);
    assert_eq!(
        app.compiled,
        Some(app.editor.revision),
        "logs: {:?}",
        app.logs.iter().map(|e| &e.text).collect::<Vec<_>>()
    );
    assert_eq!(app.sim.plc.mode(), Mode::Run);
    Ok(())
}

#[test]
fn dirty_state_tracks_undo_and_exercise_has_its_own_file() -> TestResult {
    let mut app = Workbench::from_lesson("motor")?;
    app.open_path = Some(PathBuf::from("base.ron"));
    app.editor.add_rung();
    assert!(app.dirty());
    let first = app.editor.revision;
    app.editor.history(true);
    assert!(!app.dirty());
    app.editor.add_rung();
    assert_ne!(first, app.editor.revision);
    app.exercise_toggle();
    assert_eq!(app.open_path, None);
    app.exercise_toggle();
    assert_eq!(app.open_path, Some(PathBuf::from("base.ron")));
    Ok(())
}

#[test]
fn sustained_math_faults_do_not_flood_the_log() -> TestResult {
    let mut project = LESSONS[0].project()?;
    project.program = "DIV(1,0,MW0)\nADD(32767,1,MW1)".parse()?;
    let mut app = Workbench::new(project)?;
    for _ in 0..20 {
        app.scan(false);
    }
    assert!(app.playing);
    assert_eq!(app.logs.iter().filter(|log| log.warning).count(), 2);
    Ok(())
}

#[test]
fn dark_theme_toggles_visuals_and_persists_across_lessons() -> TestResult {
    let mut app = Workbench::from_lesson("tank")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    assert_eq!(ctx.theme(), egui::Theme::Light);

    click(&mut app, &ctx, "Tema")?;
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    assert_eq!(ctx.theme(), egui::Theme::Dark);
    assert_eq!(app.theme, crate::style::AppTheme::Dark);

    // Loading another lesson preserves the chosen theme.
    app.load(LESSONS[0].project()?, None);
    for (page, side, dock) in [
        (Page::Ladder, Pane::Plant, Pane::Trend),
        (Page::Ladder, Pane::Io, Pane::Watch),
        (Page::Text, Pane::Faults, Pane::Events),
        (Page::Ladder, Pane::Plant, Pane::Bits),
        (Page::Ladder, Pane::Plant, Pane::Exercise),
    ] {
        app.page = page;
        app.reveal(side);
        app.reveal(dock);
        let shapes = frame(&mut app, &ctx, vec![]);
        assert!(shapes.len() > 25);
    }
    assert_eq!(ctx.theme(), egui::Theme::Dark);
    assert_eq!(
        crate::style::palette_from_visuals(&ctx.global_style().visuals),
        crate::style::DARK
    );

    // Second click cycles to high contrast, rendered with dark preference and own palette.
    click(&mut app, &ctx, "Tema")?;
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    assert_eq!(app.theme, crate::style::AppTheme::HighContrast);
    assert_eq!(ctx.theme(), egui::Theme::Dark);
    assert_eq!(
        crate::style::palette_from_visuals(&ctx.global_style().visuals),
        crate::style::HIGH_CONTRAST
    );

    // Third click brings back the light theme.
    click(&mut app, &ctx, "Tema")?;
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    assert_eq!(ctx.theme(), egui::Theme::Light);
    assert_eq!(
        crate::style::palette_from_visuals(&ctx.global_style().visuals),
        crate::style::LIGHT
    );
    Ok(())
}

#[test]
fn palette_renders_drawn_ladder_icons_and_opens_block_dialog() -> TestResult {
    let mut app = Workbench::from_lesson("motor")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    let mut shapes = vec![];
    for _ in 0..3 {
        shapes = frame(&mut app, &ctx, vec![]);
    }
    // Locate the toolbar row from the "+ Bloco" label.
    let block_pos = shapes
        .iter()
        .find_map(|item| {
            if let egui::Shape::Text(text) = &item.shape
                && text.galley.text() == "+ Bloco"
            {
                Some(text.visual_bounding_rect().center())
            } else {
                None
            }
        })
        .ok_or("Missing + Bloco button")?;
    let band_top = block_pos.y - 20.0;
    let band_bottom = block_pos.y + 20.0;
    // The 7 palette buttons draw contact bars and coil arcs (Path) on the toolbar row.
    let toolbar_paths = shapes
        .iter()
        .filter(|s| {
            matches!(
                &s.shape,
                egui::Shape::Path(p)
                    if p.points.iter().all(|pt| pt.y >= band_top && pt.y <= band_bottom)
            )
        })
        .count();
    assert!(
        toolbar_paths >= 6,
        "expected coil arc paths for COIL/SET/RESET in palette, got {toolbar_paths}"
    );
    // Find the leftmost palette button rect (42x27) on the same row and click it.
    let first_icon = shapes
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Rect(r)
                if (r.rect.width() - 42.0).abs() < 1.0
                    && (r.rect.height() - 27.0).abs() < 1.0
                    && (r.rect.center().y - block_pos.y).abs() < 6.0 =>
            {
                Some(r.rect.center())
            }
            _ => None,
        })
        .min_by(|a, b| a.x.total_cmp(&b.x))
        .ok_or("Missing palette icon button")?;
    for pressed in [true, false] {
        frame(
            &mut app,
            &ctx,
            vec![
                egui::Event::PointerMoved(first_icon),
                egui::Event::PointerButton {
                    pos: first_icon,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    assert_eq!(app.block.as_ref().map(|b| b.op.as_str()), Some("NO"));

    // Verify icons switch stroke color cleanly in dark theme.
    app.block = None;
    app.theme = crate::style::AppTheme::Dark;
    let mut dark_shapes = vec![];
    for _ in 0..3 {
        dark_shapes = frame(&mut app, &ctx, vec![]);
    }
    assert!(
        dark_shapes.iter().any(|s| {
            matches!(
                &s.shape,
                egui::Shape::Path(p)
                    if p.stroke.color == egui::epaint::ColorMode::Solid(DARK.ink)
                        && p.points.iter().all(|pt| pt.y >= band_top && pt.y <= band_bottom)
            )
        }),
        "expected dark theme ink color on palette icons"
    );
    Ok(())
}

#[test]
fn operand_autocomplete_suggests_tags_addresses_and_flags_invalid() -> TestResult {
    let project = LESSONS
        .iter()
        .find(|l| l.id == "motor")
        .ok_or("missing motor lesson")?
        .project()?;

    // Symbol prefix suggests matching tags without flagging invalid.
    let st = edit::assist_operands("NO", "st", &project.profile, &project.tags, &project.udts);
    assert_eq!(st.invalid, None);
    assert!(st.suggestions.iter().any(|(v, _)| v == "START"));
    assert!(st.suggestions.iter().any(|(v, _)| v == "STOP"));

    // Address prefix suggests profile addresses without flagging invalid.
    let addr = edit::assist_operands("NO", "I0.", &project.profile, &project.tags, &project.udts);
    assert_eq!(addr.invalid, None);
    assert!(addr.suggestions.iter().any(|(v, _)| v == "I0.0"));

    // Incomplete TIME literal prefix is accepted while typing.
    let timer = edit::assist_operands(
        "TON",
        "T0, T#2",
        &project.profile,
        &project.tags,
        &project.udts,
    );
    assert_eq!(timer.invalid, None);

    // Invalid address or unknown tag is flagged red.
    let bad = edit::assist_operands(
        "NO",
        "Q99.9",
        &project.profile,
        &project.tags,
        &project.udts,
    );
    assert_eq!(bad.invalid.as_deref(), Some("Q99.9"));

    // Replacing the last operand preserves earlier comma-separated operands.
    assert_eq!(edit::replace_last_operand("T0, I0", "I0.1"), "T0, I0.1");
    assert_eq!(edit::replace_last_operand("st", "START"), "START");

    // Rendering the block dialog with an invalid operand displays the red error note.
    let mut app = Workbench::new(project)?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    app.block = Some(BlockDialog {
        placement: None,
        op: "NO".into(),
        args: "Q99.9".into(),
        replace: false,
    });
    let mut shapes = vec![];
    for _ in 0..3 {
        shapes = frame(&mut app, &ctx, vec![]);
    }
    assert!(
        shapes.iter().any(|item| matches!(
            &item.shape,
            egui::Shape::Text(t) if t.galley.text().contains("Operando inválido: Q99.9")
        )),
        "expected invalid operand warning in block dialog"
    );
    Ok(())
}

#[test]
fn ctrl_f_search_and_minimap_navigate_rungs() -> TestResult {
    let mut app = Workbench::from_lesson("star_delta")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }

    let key = |k, modifiers, pressed| egui::Event::Key {
        key: k,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    };

    // Ctrl+F from Text tab with unparseable edits keeps Text tab open without losing text.
    app.page = Page::Text;
    app.source = "BROKEN((((".into();
    frame(
        &mut app,
        &ctx,
        vec![
            key(Key::F, egui::Modifiers::COMMAND, true),
            key(Key::F, egui::Modifiers::COMMAND, false),
        ],
    );
    assert!(app.page == Page::Text);
    assert_eq!(app.source, "BROKEN((((");

    // Restoring valid text and pressing Ctrl+F commits and switches to Ladder with search open.
    app.source = app.editor.project.program.to_string();
    frame(
        &mut app,
        &ctx,
        vec![
            key(Key::F, egui::Modifiers::COMMAND, true),
            key(Key::F, egui::Modifiers::COMMAND, false),
        ],
    );
    assert!(app.page == Page::Ladder);
    assert!(app.search_open);

    // Typing into the focused search field and pressing Enter navigates to the next match.
    frame(&mut app, &ctx, vec![egui::Event::Text("TON".into())]);
    assert_eq!(app.search_query, "TON");
    let first_rung = app.editor.selected.rung;
    assert!(first_rung > 0, "expected initial match on a timer rung");
    frame(
        &mut app,
        &ctx,
        vec![
            key(Key::Enter, egui::Modifiers::NONE, true),
            key(Key::Enter, egui::Modifiers::NONE, false),
        ],
    );
    assert_ne!(
        app.editor.selected.rung, first_rung,
        "expected Enter inside search field to advance to the next timer rung"
    );

    // Esc closes the search bar.
    frame(
        &mut app,
        &ctx,
        vec![
            key(Key::Escape, egui::Modifiers::NONE, true),
            key(Key::Escape, egui::Modifiers::NONE, false),
        ],
    );
    assert!(!app.search_open);

    // Minimap renders and clicking rung 03 jumps selection to rung index 2.
    app.editor.selected = Cursor::root(0, 0);
    let shapes = frame(&mut app, &ctx, vec![]);
    // The toolbar of the editor has a "Mapa" toggle too; the minimap header is the last one drawn.
    let map_header = shapes
        .iter()
        .rev()
        .find_map(|item| match &item.shape {
            egui::Shape::Text(t) if t.galley.text() == "Mapa" => {
                Some(t.visual_bounding_rect().left())
            }
            _ => None,
        })
        .ok_or("Missing minimap header")?;
    let rung3 = shapes
        .iter()
        .find_map(|item| match &item.shape {
            egui::Shape::Text(t)
                if t.galley.text() == "03"
                    && t.visual_bounding_rect().left() >= map_header - 4.0 =>
            {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .ok_or("Missing rung 03 in minimap")?;
    for pressed in [true, false] {
        frame(
            &mut app,
            &ctx,
            vec![
                egui::Event::PointerMoved(rung3),
                egui::Event::PointerButton {
                    pos: rung3,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    assert_eq!(app.editor.selected.rung, 2);
    Ok(())
}

#[test]
fn tab_skips_the_minimap_rungs() -> TestResult {
    let app = Workbench::from_lesson("tank")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for first in [true, false] {
        let mut input = viewport(920, 620);
        if !first {
            input.events.push(key_event(Key::Tab, true));
        }
        ctx.run_ui(input, |ui| {
            let before = ui.button("Antes");
            if first {
                before.request_focus();
            }
            ui.allocate_ui(vec2(120.0, 180.0), |ui| {
                grid::minimap(ui, &app.editor, &app.sim, true, &[]);
            });
            let after = ui.button("Depois");
            if !first {
                assert!(after.has_focus());
            }
        })
        .textures_delta
        .clear();
    }
    Ok(())
}

#[test]
fn new_tag_palette_command_focuses_the_visible_name_and_accepts_keyboard_input() -> TestResult {
    let mut project = Project::free("Teclado", "siemens")?;
    for i in 0..24 {
        project
            .tags
            .insert(format!("AUX_{i}"), format!("M{}.{}", i / 8, i % 8));
    }
    let mut app = Workbench::new(project)?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    let draw = |app: &mut Workbench, events| {
        let mut input = viewport(920, 620);
        input.events = events;
        ctx.run_ui(input, |ui| app.show(ui)).textures_delta.clear();
    };
    let tap = |app: &mut Workbench, key| {
        draw(app, vec![key_event(key, true)]);
        draw(app, vec![key_event(key, false)]);
    };
    for _ in 0..3 {
        draw(&mut app, vec![]);
    }
    app.inspector_set_tag_form_for_test(Some("AUX_0"), "AUX_0", "M0.0", "TRUE", "anterior");
    app.minimize_panel(Pane::Tags);
    for (name, address) in [
        ("PARTIDA", Some("I0.3")),
        ("LAMPADA", Some("Q0.0")),
        ("AUXILIAR", None),
    ] {
        draw(
            &mut app,
            vec![egui::Event::Key {
                key: Key::K,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            }],
        );
        draw(&mut app, vec![key_event(Key::K, false)]);
        draw(&mut app, vec![egui::Event::Text("Nova tag".into())]);
        tap(&mut app, Key::Enter);
        // Let the newly revealed grid measure its rows and apply the scroll target.
        for _ in 0..3 {
            draw(&mut app, vec![]);
        }
        assert!(app.is_pane_active(Pane::Tags));
        let id = ctx.memory(|m| m.focused()).ok_or("no focus")?;
        let field = ctx.read_response(id).ok_or("missing name field")?;
        let panel = app
            .tutorial_anchors
            .tags_panel
            .ok_or("missing Tags panel")?;
        assert!(
            panel.contains_rect(field.rect),
            "field {:?} outside panel {panel:?}",
            field.rect
        );
        draw(&mut app, vec![egui::Event::Text(name.into())]);
        if let Some(token) = address {
            tap(&mut app, Key::Tab);
            draw(&mut app, vec![egui::Event::Text(token.into())]);
        }
        tap(&mut app, Key::Enter);
        let token = app.editor.project.tags.get(name).ok_or("missing new tag")?;
        if let Some(expected) = address {
            assert_eq!(token, expected);
        } else {
            assert!(app.editor.project.profile.address(token).is_ok());
        }
        assert!(!app.editor.project.tag_meta.contains_key(name));
    }
    assert_eq!(app.editor.project.tags["AUX_0"], "M0.0");
    Ok(())
}

#[test]
fn ctrl_k_command_palette_filters_and_executes_actions() -> TestResult {
    let mut app = Workbench::from_lesson("tank")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }

    // Ctrl+K opens the command palette modal.
    let key = |k, modifiers, pressed| egui::Event::Key {
        key: k,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    };
    frame(
        &mut app,
        &ctx,
        vec![
            key(Key::K, egui::Modifiers::COMMAND, true),
            key(Key::K, egui::Modifiers::COMMAND, false),
        ],
    );
    assert!(app.command_palette);

    // First frame focuses the search input; typing and pressing Enter executes dark theme in one pass.
    frame(&mut app, &ctx, vec![]);
    frame(
        &mut app,
        &ctx,
        vec![
            egui::Event::Text("tema escuro".into()),
            key(Key::Enter, egui::Modifiers::NONE, true),
            key(Key::Enter, egui::Modifiers::NONE, false),
        ],
    );
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    assert!(!app.command_palette);
    assert_eq!(ctx.theme(), egui::Theme::Dark);

    // Edit commands from the Text tab commit or abort cleanly without discarding unparsed edits.
    app.page = Page::Text;
    app.source = "BROKEN((((".into();
    app.execute_command(&ctx, palette::CommandAction::AddRung);
    assert!(app.page == Page::Text);
    assert_eq!(app.source, "BROKEN((((");

    // Verify filtering matches lessons and profiles.
    let all = palette::all_commands();
    let oven = palette::filter_commands(&all, "forno");
    assert!(
        oven.iter()
            .any(|c| matches!(c.action, palette::CommandAction::Lesson("oven")))
    );
    let siemens = palette::filter_commands(&all, "siemens");
    assert!(
        siemens
            .iter()
            .any(|c| matches!(c.action, palette::CommandAction::Profile("siemens")))
    );
    Ok(())
}

#[test]
fn cross_highlight_links_ladder_plant_and_jumps_on_click() -> TestResult {
    let mut app = Workbench::from_lesson("tank")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    let mut shapes = vec![];
    for _ in 0..3 {
        shapes = frame(&mut app, &ctx, vec![]);
    }

    let valve_addr = *app.sim.links.get("valve").ok_or("missing valve link")?;
    let valve_writer = app
        .references
        .writers(valve_addr)
        .into_iter()
        .next()
        .ok_or("missing valve writer rung")?;
    assert_ne!(
        valve_writer, 0,
        "expected valve to be written on a later rung"
    );

    // Hovering the VALVE coil in the Ladder grid highlights it across panels.
    let valve_pos = shapes
        .iter()
        .find_map(|item| match &item.shape {
            egui::Shape::Text(t) if t.galley.text() == "VALVE" => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .ok_or("missing VALVE label in Ladder")?;
    frame(&mut app, &ctx, vec![egui::Event::PointerMoved(valve_pos)]);
    assert_eq!(app.hovered_address, Some(valve_addr));
    let highlighted = frame(&mut app, &ctx, vec![egui::Event::PointerMoved(valve_pos)]);
    assert!(
        highlighted.iter().any(|item| matches!(
            &item.shape,
            egui::Shape::Rect(r) if r.stroke.color == LIGHT.blue
        )),
        "expected blue cross-highlight stroke when hovering VALVE"
    );

    // Clicking "Válvula" in the plant sidebar jumps from rung 0 (and even from Text tab) to the writer rung.
    app.editor.selected = Cursor::root(0, 0);
    app.page = Page::Text;
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    click(&mut app, &ctx, "Válvula")?;
    assert!(app.page == Page::Ladder);
    assert_eq!(app.editor.selected.rung, valve_writer);

    // Direct plant inspection click on the pump drawing reports inspected="pump" without firing control touches.
    let plant_ctx = Context::default();
    let sim = Simulation::new(&app.editor.project)?;
    let at = egui::pos2(66.0, 155.0);
    let mut report = crate::plant_view::DrawReport {
        touches: vec![],
        hovered: None,
        inspected: None,
    };
    for (time, events) in [
        (0.0, vec![egui::Event::PointerMoved(at)]),
        (
            0.05,
            vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
        ),
        (
            0.10,
            vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        ),
    ] {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(400.0, 246.0),
            )),
            time: Some(time),
            events,
            ..Default::default()
        };
        input.viewports.entry(egui::ViewportId::ROOT).or_default();
        let mut out = plant_ctx.run_ui(input, |ui| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    report = crate::plant_view::draw_linked(ui, "tank", &sim, None);
                });
        });
        out.textures_delta.clear();
    }
    assert!(report.touches.is_empty());
    assert_eq!(report.hovered, Some("pump"));
    assert_eq!(report.inspected, Some("pump"));

    // Panel lesson also exposes inspectable equipment zones (e.g. horn and motor).
    let panel_lesson = LESSONS
        .iter()
        .find(|l| l.id == "panel")
        .ok_or("missing panel lesson")?;
    let panel_sim = Simulation::new(&panel_lesson.project()?)?;
    let panel_ctx = Context::default();
    let horn_at = egui::pos2(360.0, 152.0);
    let mut panel_report = crate::plant_view::DrawReport {
        touches: vec![],
        hovered: None,
        inspected: None,
    };
    for (time, events) in [
        (0.0, vec![egui::Event::PointerMoved(horn_at)]),
        (
            0.05,
            vec![egui::Event::PointerButton {
                pos: horn_at,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
        ),
        (
            0.10,
            vec![egui::Event::PointerButton {
                pos: horn_at,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        ),
    ] {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(400.0, 246.0),
            )),
            time: Some(time),
            events,
            ..Default::default()
        };
        input.viewports.entry(egui::ViewportId::ROOT).or_default();
        let mut out = panel_ctx.run_ui(input, |ui| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    panel_report = crate::plant_view::draw_linked(ui, "panel", &panel_sim, None);
                });
        });
        out.textures_delta.clear();
    }
    assert!(panel_report.touches.is_empty());
    assert_eq!(panel_report.hovered, Some("horn"));
    assert_eq!(panel_report.inspected, Some("horn"));
    Ok(())
}

#[test]
fn lesson_trail_stars_tiered_hints_and_fault_hunt_work() -> TestResult {
    // 1. Star evaluation rewards compact coil-clean programs and penalizes duplicate coils / bloat.
    let mut motor_ref = LESSONS
        .iter()
        .find(|l| l.id == "motor")
        .ok_or("missing motor lesson")?
        .project()?;
    // Compare against the seal-in rung alone, without the pilot-lamp rung.
    motor_ref.program.rungs.truncate(1);
    let ref_count =
        clp_ladder::program_metrics(&motor_ref.program, &motor_ref.profile, &motor_ref.tags)?
            .instructions;
    assert_eq!(
        trail::evaluate_stars(&motor_ref, Some(ref_count))
            .ok_or("star eval failed")?
            .stars,
        3
    );

    let mut dup = motor_ref.clone();
    dup.program = "NO(START) COIL(KM)\nNO(START) COIL(KM)".parse()?;
    assert_eq!(
        trail::evaluate_stars(&dup, Some(ref_count))
            .ok_or("dup star eval failed")?
            .stars,
        1
    );

    let mut bloated = motor_ref.clone();
    bloated.program =
        "{ NO(START) | NO(KM) } NC(STOP) NC(THERMAL) NO(THERMAL) NC(THERMAL) NC(START) NO(START) COIL(KM)"
            .parse()?;
    assert_eq!(
        trail::evaluate_stars(&bloated, Some(ref_count))
            .ok_or("bloated star eval failed")?
            .stars,
        2
    );

    // 2. Tiered hints reveal progressively on failed exercise verification, and passing earns stars.
    let mut app = Workbench::from_lesson("motor")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    app.reveal(Pane::Exercise);
    app.exercise_toggle();
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    click(&mut app, &ctx, "Verificar")?;
    assert!(app.report.as_ref().is_some_and(|r| !r.passed()));
    assert_eq!(app.hint_level, 0);

    frame(&mut app, &ctx, vec![]);
    click(&mut app, &ctx, "Pedir dica (1/3)")?;
    assert_eq!(app.hint_level, 1);
    let shapes = frame(&mut app, &ctx, vec![]);
    let texts: Vec<&str> = shapes
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Text(t) => Some(t.galley.text()),
            _ => None,
        })
        .collect();
    assert!(
        texts.iter().any(|t| t.contains("Dica (nível 1):")),
        "missing level 1 hint in {texts:?}"
    );
    click(&mut app, &ctx, "Pedir dica (2/3)")?;
    assert_eq!(app.hint_level, 2);

    // Restoring the reference solution and verifying earns 3 stars and displays them in the Trail window.
    click(&mut app, &ctx, "Restaurar programa original")?;
    click(&mut app, &ctx, "Verificar")?;
    assert!(app.report.as_ref().is_some_and(Report::passed));
    assert_eq!(app.progress.stars.get("motor"), Some(&3));
    app.execute_command(&ctx, palette::CommandAction::OpenTrail);
    assert!(app.show_trail);
    // New windows need one extra frame before their text is laid out.
    frame(&mut app, &ctx, vec![]);
    let trail_shapes = frame(&mut app, &ctx, vec![]);
    assert!(trail_shapes.iter().any(|item| matches!(
        &item.shape,
        egui::Shape::Text(t) if t.galley.text().contains("Trilha de aulas")
    )));
    app.show_trail = false;

    // 3. Fault-hunt hides the fault in Pane::Faults and plant drawing, counts forcings, and scores the diagnosis.
    app.start_fault_hunt(7);
    assert!(app.hunt.active.is_some());
    // Plant drawing hides fault overlays while the hunt is active.
    let mut hidden_shapes = 0usize;
    let mut visible_shapes = 0usize;
    for (show_faults, out_count) in [(false, &mut hidden_shapes), (true, &mut visible_shapes)] {
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = crate::plant_view::draw_linked_with_faults(
                    ui,
                    "motor",
                    &app.sim,
                    None,
                    show_faults,
                );
            });
        });
        out.textures_delta.clear();
        *out_count = out.shapes.len();
    }
    assert!(
        visible_shapes > hidden_shapes,
        "expected fault overlay to be hidden during hunt (hidden={hidden_shapes}, visible={visible_shapes})"
    );
    app.reveal(Pane::Faults);
    let hunt_shapes = frame(&mut app, &ctx, vec![]);
    assert!(hunt_shapes.iter().any(|item| matches!(
        &item.shape,
        egui::Shape::Text(t) if t.galley.text().contains("Modo caça-falhas ativo")
    )));
    let start_addr = *app.sim.links.get("start").ok_or("missing start link")?;
    app.force(start_addr, Some(Value::Bool(true)));
    assert_eq!(app.hunt.active.as_ref().map(|h| h.forcings()), Some(1));
    let (secret_port, secret_fault) = app
        .hunt
        .active
        .as_ref()
        .ok_or("missing active hunt")?
        .reveal();
    app.hunt.guess_port = secret_port.to_owned();
    app.hunt.guess_fault = secret_fault;
    app.submit_hunt_answer();
    assert!(app.hunt.active.is_none());
    let verdict = app.hunt.last_verdict.as_ref().ok_or("missing verdict")?;
    assert!(verdict.correct());
    assert!(verdict.score > 0);
    assert_eq!(app.progress.hunt_best, verdict.score);

    // 4. Edited incorrect solution in Text tab keeps report & hints across frames without recompiling,
    //    and a later edit invalidates report, hints, and star_award together.
    let mut edited_app = Workbench::from_lesson("motor")?;
    edited_app.reveal(Pane::Exercise);
    edited_app.page = Page::Text;
    edited_app.source = format!("NO(START) COIL(KM)\n{}", edited_app.source);
    edited_app.verify_exercise();
    for _ in 0..2 {
        frame(&mut edited_app, &ctx, vec![]);
    }
    let edited_report = edited_app
        .report
        .as_ref()
        .ok_or("report vanished after frame on uncompiled edit")?;
    assert!(!edited_report.passed());
    assert_eq!(edited_report.checks.len(), 6);
    click(&mut edited_app, &ctx, "Pedir dica (1/3)")?;
    assert_eq!(edited_app.hint_level, 1);

    // Fix program -> verify earns stars -> edit again -> report, hints, and star_award clear together.
    edited_app.source = motor_ref.program.to_string();
    edited_app.verify_exercise();
    frame(&mut edited_app, &ctx, vec![]);
    assert!(edited_app.star_award.is_some());
    edited_app.source = format!("NO(START) COIL(KM)\n{}", edited_app.source);
    frame(&mut edited_app, &ctx, vec![]);
    assert!(edited_app.report.is_none());
    assert_eq!(edited_app.hint_level, 0);
    assert!(edited_app.star_award.is_none());

    // 5. Empty assertions or a custom scenario with the same name and a single trivial assertion
    //    must NOT earn stars on the official lesson trail.
    let mut empty_checks = motor_ref.clone();
    empty_checks.program = Diagram::default();
    empty_checks.scenarios[0].assertions.clear();
    let mut empty_app = Workbench::new(empty_checks)?;
    empty_app.verify_exercise();
    assert!(empty_app.star_award.is_none());
    assert!(empty_app.progress.stars.is_empty());

    let mut trivial_checks = motor_ref.clone();
    trivial_checks.program = Diagram::default();
    trivial_checks.scenarios[0].assertions = vec![clp_scenario::Assertion {
        kind: clp_scenario::AssertionKind::At,
        at_ms: Some(0),
        expr: "!KM".into(),
        message: String::new(),
        hints: Vec::new(),
    }];
    let mut trivial_app = Workbench::new(trivial_checks)?;
    trivial_app.verify_exercise();
    assert!(trivial_app.report.as_ref().is_some_and(Report::passed));
    assert!(
        trivial_app.star_award.is_none(),
        "trivial custom scenario with official lesson name must not award stars"
    );
    assert!(trivial_app.progress.stars.is_empty());

    // 6. Pending unsaved confirmation preserves Praticar / Caça-falhas after Descartar and cancels on Voltar.
    let mut dirty_app = Workbench::from_lesson("tank")?;
    dirty_app.editor.add_rung();
    assert!(dirty_app.dirty());
    let motor_proj = LESSONS
        .iter()
        .find(|l| l.id == "motor")
        .ok_or("missing motor lesson")?
        .project()?;
    dirty_app.request_open_then(motor_proj.clone(), None, AfterOpen::Practice);
    assert!(dirty_app.pending.is_some());
    frame(&mut dirty_app, &ctx, vec![]);
    click(&mut dirty_app, &ctx, "Voltar")?;
    assert!(dirty_app.pending.is_none());
    assert_eq!(dirty_app.active_lesson_id(), Some("tank"));
    assert!(dirty_app.exercise.is_none());

    dirty_app.request_open_then(motor_proj.clone(), None, AfterOpen::Practice);
    frame(&mut dirty_app, &ctx, vec![]);
    click(&mut dirty_app, &ctx, "Descartar")?;
    assert_eq!(dirty_app.active_lesson_id(), Some("motor"));
    assert!(
        dirty_app.exercise.is_some(),
        "Praticar must enter exercise blank mode after Descartar"
    );
    assert!(dirty_app.editor.project.program.rungs.is_empty());

    dirty_app.editor.add_rung();
    assert!(dirty_app.dirty());
    dirty_app.request_open_then(motor_proj, None, AfterOpen::StartHunt(5));
    frame(&mut dirty_app, &ctx, vec![]);
    click(&mut dirty_app, &ctx, "Descartar")?;
    assert_eq!(dirty_app.active_lesson_id(), Some("motor"));
    assert!(
        dirty_app.hunt.active.is_some(),
        "Caça-falhas must start after Descartar"
    );
    Ok(())
}

#[test]
fn hunt_profile_change_asks_confirmation_and_cancel_keeps_the_round() -> TestResult {
    let ctx = Context::default();
    Workbench::configure(&ctx);
    let mut app = Workbench::from_lesson("motor")?;
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    app.start_fault_hunt(9);
    assert!(app.hunt.active.is_some());
    assert!(!app.sim.plant.faults().is_empty());
    let iec = Profile::builtin("iec")?;
    let original = app.editor.project.profile.clone();
    app.change_profile(iec.clone());
    assert_eq!(
        app.editor.project.profile, original,
        "profile must wait for confirmation"
    );
    assert!(app.hunt.active.is_some());
    assert!(app.profile_confirm.is_some());
    frame(&mut app, &ctx, vec![]);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(
        shapes.iter().any(|item| matches!(
            &item.shape,
            egui::Shape::Text(text)
                if text.galley.text() == "Trocar o perfil encerra o Caça-falhas em andamento. Continuar?"
        )),
        "confirmation question missing"
    );
    click(&mut app, &ctx, "Cancelar")?;
    assert!(app.profile_confirm.is_none());
    assert_eq!(app.editor.project.profile, original);
    assert!(app.hunt.active.is_some());
    assert!(!app.sim.plant.faults().is_empty());

    app.change_profile(iec.clone());
    frame(&mut app, &ctx, vec![]);
    click(&mut app, &ctx, "Continuar")?;
    assert_eq!(app.editor.project.profile, iec);
    assert!(app.hunt.active.is_none());
    assert!(app.profile_confirm.is_none());
    assert!(app.sim.plant.faults().is_empty());
    let notice = app.last_notice.clone().unwrap_or_default();
    assert!(notice.contains("Caça-falhas encerrado"), "{notice}");
    assert!(notice.contains("perfil"), "{notice}");
    assert!(
        app.logs
            .iter()
            .any(|entry| entry.warning && entry.text == notice)
    );
    Ok(())
}

#[test]
fn hunt_profile_confirmation_blocks_command_palette_shortcut() -> TestResult {
    let ctx = Context::default();
    Workbench::configure(&ctx);
    let mut app = Workbench::from_lesson("motor")?;
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    app.start_fault_hunt(9);
    let original = app.editor.project.profile.clone();
    let iec = Profile::builtin("iec")?;
    app.change_profile(iec);
    assert!(app.profile_confirm.is_some());
    frame(&mut app, &ctx, vec![]);

    tap_shortcut(&mut app, &ctx, Key::K, egui::Modifiers::COMMAND);
    assert!(
        !app.command_palette,
        "Ctrl+K must not open the command palette over the profile confirmation"
    );
    assert!(app.profile_confirm.is_some());
    assert!(app.hunt.active.is_some());

    // Typing a command and pressing Enter cannot run anything while the confirmation is open.
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::Text("tema escuro".into())],
    );
    frame(
        &mut app,
        &ctx,
        vec![
            shortcut_event(Key::Enter, egui::Modifiers::NONE, true),
            shortcut_event(Key::Enter, egui::Modifiers::NONE, false),
        ],
    );
    assert!(!app.command_palette);
    assert!(app.profile_confirm.is_some());
    assert!(app.hunt.active.is_some());
    assert_eq!(app.theme, crate::style::AppTheme::Light);

    // Esc still dismisses the modal without ending the round or changing the profile.
    tap_shortcut(&mut app, &ctx, Key::Escape, egui::Modifiers::NONE);
    assert!(app.profile_confirm.is_none());
    assert!(app.hunt.active.is_some());
    assert_eq!(app.editor.project.profile, original);

    // After the modal closes, Ctrl+K opens the palette again.
    tap_shortcut(&mut app, &ctx, Key::K, egui::Modifiers::COMMAND);
    assert!(app.command_palette);
    Ok(())
}

#[test]
fn hunt_recompile_by_edit_ends_the_round_with_a_visible_notice() -> TestResult {
    let ctx = Context::default();
    Workbench::configure(&ctx);
    let mut app = Workbench::from_lesson("motor")?;
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    app.start_fault_hunt(7);
    assert!(app.hunt.active.is_some());
    assert!(!app.sim.plant.faults().is_empty());
    app.last_notice = None;
    app.editor.add_rung();
    app.mode(Mode::Run);
    assert!(app.hunt.active.is_none());
    assert!(app.sim.plant.faults().is_empty());
    let notice = app.last_notice.clone().ok_or("missing hunt notice")?;
    assert!(notice.contains("Caça-falhas encerrado"), "{notice}");
    assert!(notice.contains("recompilado"), "{notice}");
    assert!(
        app.logs
            .iter()
            .any(|entry| entry.warning && entry.text == notice)
    );
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(
        shapes.iter().any(|item| matches!(
            &item.shape,
            egui::Shape::Text(text) if text.galley.text().contains("Caça-falhas encerrado")
        )),
        "hunt cancellation notice is not visible"
    );

    // A new round starts cleanly, without the previous cancellation notice.
    app.start_fault_hunt(8);
    assert!(app.hunt.active.is_some());
    assert!(app.hunt.last_verdict.is_none());
    assert!(app.last_notice.is_none());
    Ok(())
}

#[test]
fn autosave_reports_write_failure_and_updates_reverted_text() -> TestResult {
    let dir = tempfile::tempdir()?;
    let unavailable = dir.path().join("not-a-directory");
    fs::write(&unavailable, "")?;
    let mut app = Workbench::from_lesson("tank")?;
    app.storage = Storage::Dir(unavailable);
    app.editor.add_rung();
    app.page = Page::Text;
    app.source = "incompleto((((".into();
    let ctx = Context::default();
    let tick = |app: &mut Workbench, t| {
        let input = egui::RawInput {
            time: Some(t),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| app.tick_autosave(ui.ctx()));
        output.textures_delta.clear();
    };
    tick(&mut app, 0.0);
    tick(&mut app, 5.1);
    assert_eq!(app.last_notice.as_deref(), Some(AUTOSAVE_ERROR));
    assert!(!app.autosaved_notice);
    assert!(app.autosaved_revision.is_none());

    app.storage = Storage::Dir(dir.path().to_owned());
    tick(&mut app, 5.2);
    tick(&mut app, 10.3);
    assert!(app.last_notice.is_none());
    assert!(app.autosaved_notice);
    assert_eq!(
        app.read_autosave()
            .ok_or("missing draft")?
            .pending_text
            .as_deref(),
        Some("incompleto((((")
    );

    // Reverting the Text tab does not change the project's revision.
    app.source = formatted_program(&app.editor.project);
    tick(&mut app, 10.4);
    assert!(!app.autosaved_notice);
    tick(&mut app, 15.5);
    assert!(app.autosaved_notice);
    assert!(
        app.read_autosave()
            .ok_or("missing project")?
            .pending_text
            .is_none()
    );
    assert!(app.finish_save(Ok(None), true));
    assert!(app.read_autosave().is_none());
    Ok(())
}

#[test]
fn session_recovery_banner_and_recent_files_work() -> TestResult {
    let dir = std::env::temp_dir().join(format!("clpsim-gui-session-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir)?;

    // 1. Unapplied broken text in Text tab autosaves at exactly 5.0 s even while paused in PROGRAM.
    let mut writer = Workbench::from_lesson("tank")?;
    writer.storage = Storage::Dir(dir.clone());
    writer.open_path = Some(PathBuf::from("meu-projeto.ron"));
    writer.mode(Mode::Program);
    writer.page = Page::Text;
    writer.source = "BROKEN((((".into();
    let ctx = Context::default();
    Workbench::configure(&ctx);
    let run_at = |app: &mut Workbench, t: f64, close: bool| {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1400.0, 880.0),
            )),
            time: Some(t),
            ..Default::default()
        };
        let vp = input.viewports.entry(egui::ViewportId::ROOT).or_default();
        if close {
            vp.events.push(egui::ViewportEvent::Close);
        }
        let mut out = ctx.run_ui(input, |ui| {
            app.advance(ui.ctx());
            app.show(ui);
        });
        out.textures_delta.clear();
    };
    run_at(&mut writer, 10.0, false);
    assert!(
        platform::load_autosave_in(&dir).is_none(),
        "must not write autosave before 5 s"
    );
    run_at(&mut writer, 15.05, false);
    let disk = platform::load_autosave_in(&dir).ok_or("expected autosave after 5 s")?;
    assert_eq!(disk.pending_text.as_deref(), Some("BROKEN(((("));
    assert!(writer.autosaved_notice);

    // 2. Reopening loads the pending draft; closing or switching lessons before deciding preserves it.
    let mut app = Workbench::from_lesson("motor")?;
    app.storage = Storage::Dir(dir.clone());
    app.progress.record_stars("tank", 3);
    app.progress_persist = true;
    app.load_pending_recovery();
    assert!(app.recovery.is_some());
    run_at(&mut app, 20.0, true);
    assert!(
        platform::load_autosave_in(&dir).is_some(),
        "closing without deciding must keep pending draft on disk"
    );
    app.load(LESSONS[0].project()?, None);
    assert!(app.recovery.is_some());
    assert!(
        platform::load_autosave_in(&dir).is_some(),
        "switching lesson before deciding must keep pending draft on disk"
    );

    // 3. Restoring recovers the unapplied text directly in the Text tab and marks dirty.
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    click(&mut app, &ctx, "Recuperar sessão")?;
    assert!(app.recovery.is_none());
    assert!(app.dirty());
    assert_eq!(app.open_path, Some(PathBuf::from("meu-projeto.ron")));
    assert!(app.page == Page::Text);
    assert_eq!(app.source, "BROKEN((((");
    assert_eq!(app.progress.stars.get("tank"), Some(&3));
    assert!(app.progress_persist);
    run_at(&mut app, 21.0, false);
    assert!(app.autosaved_notice);
    assert!(app.autosave_dirty_since.is_none());

    // 4. Discarding removes the pending draft from disk cleanly.
    app.load_pending_recovery();
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    click(&mut app, &ctx, "Descartar")?;
    assert!(app.recovery.is_none());
    assert!(platform::load_autosave_in(&dir).is_none());

    // 5. Corrupt primary RON with a valid .bak recovers the backup without deleting it.
    let motor_ron = LESSONS[0].project()?.to_ron()?;
    let motor_origin = dir.join("motor.ron");
    platform::save_autosave_in(&dir, &motor_ron, Some(&motor_origin), Some("NO(START"))?;
    fs::rename(dir.join("autosave.draft"), dir.join("autosave.draft.bak"))?;
    let mut corrupt_tank_ron = LESSONS[1].project()?.to_ron()?;
    corrupt_tank_ron.replace_range(..1, "!");
    let corrupt_primary = format!(
        "clpsim-autosave-v1\nron:{}\n{corrupt_tank_ron}\norigin:-\npending_text:-\n",
        corrupt_tank_ron.len()
    );
    fs::write(dir.join("autosave.draft"), corrupt_primary)?;
    app.load_pending_recovery();
    let recovered = app
        .recovery
        .as_ref()
        .ok_or("expected recovery from valid .bak when primary RON is corrupt")?;
    assert_eq!(recovered.origin.as_ref(), Some(&motor_origin));
    assert_eq!(recovered.pending_text.as_deref(), Some("NO(START"));
    assert!(dir.join("autosave.draft.bak").is_file());
    app.recovery = None;
    platform::clear_autosave_in(&dir);

    // 6. Corrupt autosave with no valid .bak is logged and cleared cleanly.
    platform::save_autosave_in(&dir, "NOT VALID RON", None, None)?;
    app.load_pending_recovery();
    assert!(app.recovery.is_none());
    assert!(platform::load_autosave_in(&dir).is_none());

    // 7. Recent files track opened paths.
    let saved = dir.join("salvo.ron");
    LESSONS[0].project()?.save(&saved)?;
    app.record_recent(&saved);
    assert_eq!(app.recent_files.first(), Some(&saved));

    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn watch_uses_simulation_addresses_for_fb_timers_and_counters() -> TestResult {
    let mut project = Project::free("FB", "siemens")?;
    project.program = "USE(U1, Delay, I0.0, Q0.0)
USE(U2, Count, I0.1, Q0.1)
FB(Delay, IN, OUT)
NO(IN) TON(T1, T#100ms) COIL(OUT)
END()
FB(Count, IN, OUT)
NO(IN) CTU(C0, 2) COIL(OUT)
END()"
        .parse()?;
    let mut app = Workbench::new(project)?;
    for token in [
        "U1.T1", "U1.T1.Q", "U1.T1.ET", "U1.T1.PT", "U1.T1.IN", "U2.C0", "U2.C0.CV", "U2.C0.QD",
        "U2.C0.QU",
    ] {
        let clp_scenario::Variable::Address(address) = app.sim.variable(token)? else {
            return Err(format!("expected a PLC address for {token}").into());
        };
        // Force manual observation to add the row, even if it was listed automatically.
        app.history.remove(&address);
        app.additional_watch.remove(&address);
        app.observe_tag(token)?;
        assert!(app.additional_watch.contains(&address), "{token}");
        assert!(app.history.contains_key(&address), "{token}");
    }
    assert!(app.observe_tag("U1.T1.CV").is_err());
    assert!(app.observe_tag("U2.T1").is_err());
    assert!(app.observe_tag("powered").is_err());
    let timer = app
        .sim
        .internal_instances
        .resolve("U1.T1")
        .ok_or("missing timer")?;
    app.force(timer, Some(Value::Bool(true)));
    assert!(
        app.last_notice
            .as_deref()
            .is_some_and(|s| s.contains("Somente E/S"))
    );
    assert_eq!(app.sim.plc.memory.forced(timer), None);
    Ok(())
}

#[test]
fn io_pane_points_to_watch_instead_of_duplicating_force_buttons() -> TestResult {
    let mut app = Workbench::from_lesson("tank")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    app.reveal(Pane::Io);
    app.hide_panel(Pane::Watch);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    // The force buttons live only in "Observação e força": the I/O pane has no "Forçar"/"Liberar" button.
    assert!(app.is_pane_active(Pane::Io));
    assert!(!app.is_pane_active(Pane::Watch));
    assert!(app.tutorial_anchors.force_btn.is_none());
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(!has_text(&shapes, "Liberar"));
    assert!(!shapes.iter().any(|item| matches!(
        &item.shape,
        egui::Shape::Text(t) if t.galley.text() == "Forçar"
    )));

    // The pointer button reveals the Watch pane, where forcing is done.
    click(&mut app, &ctx, "Forçar em Observação e força")?;
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    assert!(app.is_pane_active(Pane::Watch));
    assert!(app.tutorial_anchors.force_btn.is_some());
    Ok(())
}

#[test]
fn interactive_tutorial_guides_run_force_and_verify() -> TestResult {
    let mut app = Workbench::from_lesson("tank")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    app.start_tutorial();

    let mut shapes = vec![];
    for _ in 0..3 {
        shapes = frame(&mut app, &ctx, vec![]);
    }
    assert_eq!(app.tutorial, Some(TutorialStep::Run));
    assert!(app.tutorial_anchors.run.is_some());
    assert!(shapes.iter().any(|item| matches!(
        &item.shape,
        egui::Shape::Text(t) if t.galley.text().contains("1. Executar o programa")
    )));

    // Clicking RUN advances automatically to step 2 (Forçar) and opens Observação e força.
    click(&mut app, &ctx, "RUN")?;
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    assert_eq!(app.tutorial, Some(TutorialStep::Force));
    assert!(app.is_pane_active(Pane::Watch));
    assert!(app.tutorial_anchors.force_btn.is_some());

    // Clicking Próximo advances to step 3 (Verificar) and opens Exercício.
    click(&mut app, &ctx, "Próximo")?;
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    assert_eq!(app.tutorial, Some(TutorialStep::Verify));
    assert!(app.is_pane_active(Pane::Exercise));
    assert!(app.tutorial_anchors.verify_btn.is_some());

    // Clicking Verificar completes the tutorial automatically.
    click(&mut app, &ctx, "Verificar")?;
    assert_eq!(app.tutorial, None);

    // Esc closes dialogs without dismissing the active tutorial.
    app.start_tutorial();
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    frame(
        &mut app,
        &ctx,
        vec![
            egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    assert_eq!(app.tutorial, Some(TutorialStep::Run));

    // Clicking "Pular tutorial" dismisses immediately.
    click(&mut app, &ctx, "Pular tutorial")?;
    assert_eq!(app.tutorial, None);
    Ok(())
}

#[test]
fn slow_scan_steps_phases_highlights_rung_and_shows_image_field_divergence() -> TestResult {
    let mut app = Workbench::from_lesson("motor")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }

    // Activate slow-scan mode and hold START so rung 0 energizes KM in the output image.
    click(&mut app, &ctx, "Fases")?;
    assert!(app.slow_scan);
    app.control("start", Value::Bool(true));

    // Phase 1: ReadInputs.
    click(&mut app, &ctx, "Próx. fase")?;
    assert_eq!(app.sim.plc.phase(), Some(ScanPhase::ReadInputs));

    // Phase 2: ExecuteRung(0) updates KM in image while field remains false.
    click(&mut app, &ctx, "Próx. fase")?;
    assert_eq!(app.sim.plc.phase(), Some(ScanPhase::ExecuteRung(0)));
    let km = *app.sim.links.get("main").ok_or("missing main link")?;
    assert_eq!(app.sim.plc.memory.read(km)?, Value::Bool(true));
    assert_eq!(app.sim.plc.memory.field(km)?, Value::Bool(false));
    assert!(
        app.image_field_divergences()
            .iter()
            .any(|(a, _, _)| *a == km)
    );

    let mut shapes = vec![];
    for _ in 0..2 {
        shapes = frame(&mut app, &ctx, vec![]);
    }
    let has_text = |needle: &str| {
        shapes.iter().any(|item| {
            matches!(
                &item.shape,
                egui::Shape::Text(t) if t.galley.text().contains(needle)
            )
        })
    };
    assert!(has_text("FASE · EXECUTANDO"), "expected active rung badge");
    assert!(
        has_text("Imagem ≠ Campo"),
        "expected divergence pill in bar"
    );
    assert!(
        has_text("Img 1 ≠ Cmp 0"),
        "expected divergence label on coil"
    );

    // Step remaining rungs until WriteOutputs publishes KM to the physical field.
    let mut guard = 0;
    while app.sim.plc.phase() != Some(ScanPhase::WriteOutputs) {
        click(&mut app, &ctx, "Próx. fase")?;
        guard += 1;
        assert!(guard < 10, "scan should reach WriteOutputs");
    }
    assert_eq!(app.sim.plc.memory.field(km)?, Value::Bool(true));
    assert_eq!(app.sim.plant.signal("main")?, Value::Bool(true));
    assert!(app.image_field_divergences().is_empty());

    // Clicking "Sair" mid-scan completes the pending scan and hides the slow-scan bar.
    click(&mut app, &ctx, "Próx. fase")?;
    click(&mut app, &ctx, "Próx. fase")?;
    assert!(app.sim.plc.phase_active());
    click(&mut app, &ctx, "Sair")?;
    assert!(!app.slow_scan);
    assert!(!app.sim.plc.phase_active());
    let after_exit = frame(&mut app, &ctx, vec![]);
    assert!(
        !after_exit.iter().any(|item| matches!(
            &item.shape,
            egui::Shape::Text(t) if t.galley.text().contains("Ciclo de scan:")
        )),
        "slow-scan bar must disappear after exiting mid-scan"
    );

    // Equivalence: stepping scan-by-scan via step_phase matches normal scan(false).
    for lesson in ["motor", "tank"] {
        let mut normal = Workbench::from_lesson(lesson)?;
        let mut phased = Workbench::from_lesson(lesson)?;
        normal.control("start", Value::Bool(true));
        phased.control("start", Value::Bool(true));
        for scan_idx in 0..8 {
            if scan_idx == 3 {
                normal.control("start", Value::Bool(false));
                phased.control("start", Value::Bool(false));
            }
            normal.scan(false);
            loop {
                phased.step_phase();
                if phased.sim.plc.phase() == Some(ScanPhase::WriteOutputs) {
                    break;
                }
            }
        }
        assert_eq!(normal.sim.now_ms, phased.sim.now_ms);
        assert_eq!(normal.sim.next_scan_ms, phased.sim.next_scan_ms);
        assert_eq!(normal.sim.plc.clock, phased.sim.plc.clock);
        assert_eq!(normal.sim.state, phased.sim.state);
    }
    Ok(())
}

#[test]
fn time_travel_scrub_renders_historical_ladder_without_mutating_live_plc() -> TestResult {
    let mut app = Workbench::from_lesson("motor")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    let km = *app.sim.links.get("main").ok_or("missing main link")?;
    let km_token = app.sim.profile.format(km);

    // Run 5 scans with motor OFF, then press start and run 5 scans with motor ON.
    for _ in 0..5 {
        app.scan(false);
    }
    let last_off_time = app.sim.now_ms as f64 / 1000.0;
    assert_eq!(app.sim.plc.memory.read(km)?, Value::Bool(false));

    app.control("start", Value::Bool(true));
    app.scan(false);
    let first_on_time = app.sim.now_ms as f64 / 1000.0;
    assert_eq!(app.sim.plc.memory.read(km)?, Value::Bool(true));
    // Verify the exact transition point in the chart matches the historical snapshot.
    let chart_first_on = app
        .history
        .get(&km)
        .and_then(|pts| pts.iter().find(|p| p[1] > 0.5).map(|p| p[0]))
        .ok_or("missing KM=1 point in chart history")?;
    assert!((chart_first_on - first_on_time).abs() < 1e-6);

    for _ in 0..4 {
        app.scan(false);
    }
    assert!(app.timeline.len() >= 10);

    // Clicking the exact KM 0->1 transition point must show KM=1 (not the previous scan's KM=0).
    app.scrub_to_time(chart_first_on);
    let on_snap = app.inspected_snapshot().ok_or("missing on snapshot")?;
    assert_eq!(on_snap.read(km)?, Value::Bool(true));

    // Clicking the last OFF point must show KM=0 while live PLC stays true, and status shows "Inspeção".
    app.scrub_to_time(last_off_time);
    assert!(app.inspected_snapshot().is_some());
    assert!(!app.playing);
    let mut shapes = vec![];
    for _ in 0..3 {
        shapes = frame(&mut app, &ctx, vec![]);
    }
    let has_text = |needle: &str, list: &[egui::epaint::ClippedShape]| {
        list.iter().any(|item| {
            matches!(
                &item.shape,
                egui::Shape::Text(t) if t.galley.text().contains(needle)
            )
        })
    };
    assert!(has_text("Voltar no tempo", &shapes));
    assert!(has_text("Inspeção", &shapes));
    assert!(
        has_text(&format!("{km_token} = 0"), &shapes),
        "expected Ladder to render historical KM = 0"
    );
    assert_eq!(
        app.sim.plc.memory.read(km)?,
        Value::Bool(true),
        "live PLC memory must remain untouched after rendering historical snapshot"
    );

    // Returning to present restores live KM = 1 in the Ladder.
    click(&mut app, &ctx, "Voltar ao presente")?;
    assert!(app.scrub_id.is_none());
    let live_shapes = frame(&mut app, &ctx, vec![]);
    assert!(
        has_text(&format!("{km_token} = 1"), &live_shapes),
        "expected Ladder to show live KM = 1 after returning to present"
    );

    // Cold/warm restart must capture the post-restart state and keep chart & snapshots aligned.
    app.control("start", Value::Bool(false));
    app.restart_plc(true, "Partida a frio");
    assert_eq!(app.timeline.len(), 1);
    assert_eq!(
        app.timeline
            .back()
            .ok_or("missing post-restart snapshot")?
            .snapshot
            .read(km)?,
        Value::Bool(false),
        "initial post-restart snapshot must not retain pre-restart KM = 1"
    );
    app.mode(Mode::Run);
    for _ in 0..2 {
        app.scan(false);
    }
    let post_restart_off_time = app.sim.now_ms as f64 / 1000.0;
    app.control("start", Value::Bool(true));
    app.scan(false);
    let post_restart_on_time = app.sim.now_ms as f64 / 1000.0;
    for _ in 0..2 {
        app.scan(false);
    }
    // Scrubbing to post-restart chart timestamps lands on the exact matching snapshots.
    app.scrub_to_time(post_restart_off_time);
    assert_eq!(
        app.inspected_snapshot()
            .ok_or("missing post-restart off snapshot")?
            .read(km)?,
        Value::Bool(false)
    );
    app.scrub_to_time(post_restart_on_time);
    assert_eq!(
        app.inspected_snapshot()
            .ok_or("missing post-restart on snapshot")?
            .read(km)?,
        Value::Bool(true)
    );
    // The clock restarts at zero with the PLC, so 0 s is the oldest snapshot, not before it.
    // (Clamping is checked below, once the timeline wraps.)
    app.scrub_to_time(0.0);
    assert!(!app.scrub_clamped);
    app.exit_time_travel();

    // Manual PowerLoss with START held: 5 unpowered ticks + recovery scan must keep last unpowered
    // point at KM=0 (never showing future KM=1) and first powered scan at KM=1.
    app.control("start", Value::Bool(true));
    app.mode(Mode::Run);
    for _ in 0..612 {
        app.scan(false);
    }
    assert_eq!(app.sim.plc.memory.read(km)?, Value::Bool(true));
    // The timeline holds 600 entries, so after 612 scans 0 s is older than the oldest one.
    app.scrub_to_time(0.0);
    assert!(app.scrub_clamped);
    app.exit_time_travel();
    app.sim.inject("power", Some(Fault::PowerLoss))?;
    for _ in 0..5 {
        app.scan(false);
    }
    let last_unpowered_ms = app.sim.now_ms;
    assert_eq!(app.sim.plc.memory.read(km)?, Value::Bool(false));
    app.sim.inject("power", None)?;
    app.scan(false);
    let first_powered_ms = app.sim.now_ms;
    assert_eq!(app.sim.plc.memory.read(km)?, Value::Bool(true));

    app.scrub_to_time(last_unpowered_ms as f64 / 1000.0);
    let unpowered_entry = app.inspected_entry().ok_or("missing unpowered entry")?;
    assert_eq!(unpowered_entry.time_ms, last_unpowered_ms);
    assert!(!unpowered_entry.powered);
    assert_eq!(unpowered_entry.snapshot.read(km)?, Value::Bool(false));
    assert!(!app.scrub_clamped);

    // Mid-interval timestamp between last unpowered and first powered must never jump into the future.
    app.scrub_to_time((last_unpowered_ms as f64 + 6.0) / 1000.0);
    let mid_entry = app.inspected_entry().ok_or("missing mid entry")?;
    assert_eq!(mid_entry.time_ms, last_unpowered_ms);
    assert_eq!(mid_entry.snapshot.read(km)?, Value::Bool(false));

    app.scrub_to_time(first_powered_ms as f64 / 1000.0);
    let recovered_entry = app.inspected_entry().ok_or("missing recovered entry")?;
    assert_eq!(recovered_entry.time_ms, first_powered_ms);
    assert!(recovered_entry.powered);
    assert_eq!(recovered_entry.snapshot.read(km)?, Value::Bool(true));

    // Scheduled PowerLoss + Clear via demonstration follows the exact same timeline invariant.
    let mut sched_proj = LESSONS
        .iter()
        .find(|l| l.id == "motor")
        .ok_or("missing motor lesson")?
        .project()?;
    sched_proj.scenarios[0].events = vec![
        clp_scenario::Event {
            at_ms: 10,
            action: clp_scenario::Action::Set,
            target: "start".into(),
            value: Some(clp_scenario::Scalar::Boolean(true)),
            fault: None,
        },
        clp_scenario::Event {
            at_ms: 40,
            action: clp_scenario::Action::Fault,
            target: "power".into(),
            value: None,
            fault: Some(Fault::PowerLoss),
        },
        clp_scenario::Event {
            at_ms: 90,
            action: clp_scenario::Action::Clear,
            target: "power".into(),
            value: None,
            fault: None,
        },
    ];
    let mut sched_app = Workbench::new(sched_proj)?;
    sched_app.play_lesson();
    for _ in 0..12 {
        sched_app.scan(false);
    }
    sched_app.scrub_to_time(0.080);
    let sched_off = sched_app.inspected_entry().ok_or("missing sched off")?;
    assert_eq!(sched_off.time_ms, 80);
    assert!(!sched_off.powered);
    assert_eq!(sched_off.snapshot.read(km)?, Value::Bool(false));

    sched_app.scrub_to_time(0.090);
    let sched_on = sched_app.inspected_entry().ok_or("missing sched on")?;
    assert_eq!(sched_on.time_ms, 90);
    assert!(sched_on.powered);
    assert_eq!(sched_on.snapshot.read(km)?, Value::Bool(true));
    Ok(())
}

#[test]
fn header_layout_does_not_overlap_on_narrow_or_wide_viewports() -> TestResult {
    // Returns the header texts (menu row plus toolbar row) and the RUN segment of the switch.
    let inspect_header =
        |app: &mut Workbench, w: usize, h: usize| -> Result<(Vec<(String, Rect)>, Rect), String> {
            let ctx = Context::default();
            Workbench::configure(&ctx);
            let mut shapes = Vec::new();
            for _ in 0..3 {
                let mut output = ctx.run_ui(viewport(w, h), |ui| app.show(ui));
                output.textures_delta.clear();
                shapes = output.shapes;
            }
            let run_rect = app
                .tutorial_anchors
                .run
                .ok_or_else(|| "missing RUN switch rect".to_owned())?;
            let header_bottom = run_rect.bottom() + 12.0;
            let mut texts = Vec::new();
            for item in &shapes {
                if let egui::Shape::Text(text) = &item.shape {
                    let rect = text.visual_bounding_rect();
                    if rect.bottom() <= header_bottom {
                        let value = text.galley.text().to_owned();
                        if !value.trim().is_empty() {
                            texts.push((value, rect));
                        }
                    }
                }
            }
            Ok((texts, run_rect))
        };

    let assert_no_overlaps = |label_ctx: &str,
                              w: usize,
                              texts: &[(String, Rect)],
                              run_rect: Rect| {
        assert!(
            run_rect.left() >= 0.0 && run_rect.right() <= w as f32,
            "{label_ctx}: RUN switch out of viewport: {run_rect:?}"
        );
        for (i, (name_a, rect_a)) in texts.iter().enumerate() {
            assert!(
                rect_a.left() >= 0.0 && rect_a.right() <= w as f32 + 1.0,
                "{label_ctx}: header label '{name_a}' clips viewport ({w}): {rect_a:?}"
            );
            if name_a != "RUN" {
                assert!(
                    !run_rect.intersects(*rect_a),
                    "{label_ctx}: RUN switch {run_rect:?} overlaps '{name_a}' {rect_a:?}"
                );
            }
            for (name_b, rect_b) in &texts[i + 1..] {
                assert!(
                    !rect_a.intersects(*rect_b),
                    "{label_ctx}: header labels '{name_a}' {rect_a:?} and '{name_b}' {rect_b:?} overlap"
                );
            }
        }
    };

    let find = |texts: &[(String, Rect)], needle: &str| -> Result<Rect, String> {
        texts
            .iter()
            .find(|(text, _)| text == needle)
            .map(|(_, rect)| *rect)
            .ok_or_else(|| format!("missing header label '{needle}' in {texts:?}"))
    };
    let assert_order = |label_ctx: &str, texts: &[(String, Rect)], names: &[&str]| -> TestResult {
        for pair in names.windows(2) {
            let left = find(texts, pair[0])?;
            let right = find(texts, pair[1])?;
            assert!(
                left.right() < right.left(),
                "{label_ctx}: order broken between '{}' {left:?} and '{}' {right:?}",
                pair[0],
                pair[1]
            );
        }
        Ok(())
    };
    let menus = [
        "Arquivo",
        "Editar",
        "Exibir",
        "Projeto",
        "Simulação",
        "Depurar",
        "Aprender",
        "Ajuda",
    ];

    // 1. Wide viewport (1400 x 880): menus on the first row, labelled toolbar on the second.
    let mut wide = Workbench::from_lesson("conveyor")?;
    let (wide_texts, wide_run) = inspect_header(&mut wide, 1400, 880)?;
    assert_no_overlaps("conveyor 1400x880", 1400, &wide_texts, wide_run);
    let mut order = vec!["clpsim"];
    order.extend(menus);
    assert_order("1400x880 menus", &wide_texts, &order)?;
    assert_order(
        "1400x880 toolbar",
        &wide_texts,
        &[
            "Novo",
            "Abrir",
            "Salvar",
            "Desfazer",
            "Refazer",
            "RUN",
            "Pausar",
            "Passo",
            "Breakpoint",
            "Fases",
            "Tema",
            "Planta",
        ],
    )?;
    let menu_row = find(&wide_texts, "Arquivo")?;
    let tool_row = find(&wide_texts, "Novo")?;
    assert!(
        tool_row.top() > menu_row.bottom(),
        "toolbar must sit below the menu row: menu={menu_row:?}, tool={tool_row:?}"
    );
    assert!(
        (tool_row.center().y - wide_run.center().y).abs() < 8.0,
        "RUN switch must share the toolbar row: tool={tool_row:?}, run={wide_run:?}"
    );

    // 2. Stress case: stars, slow scan, widest speed label, across narrow and wide viewports.
    let mut stressed = Workbench::from_lesson("conveyor")?;
    for lesson in LESSONS.iter().take(12) {
        stressed.progress.record_stars(lesson.id, 3);
    }
    stressed.slow_scan = true;
    stressed.speed = Speed::Normal;
    for (w, h) in [
        (640, 480),
        (920, 620),
        (1024, 768),
        (1279, 800),
        (1280, 800),
        (1400, 880),
    ] {
        let (texts, run_rect) = inspect_header(&mut stressed, w, h)?;
        assert_no_overlaps(&format!("stressed {w}x{h}"), w, &texts, run_rect);
        for menu in menus {
            find(&texts, menu).map_err(|e| format!("stressed {w}x{h}: {e}"))?;
        }
        // Labels vanish in compact mode but every icon button stays reachable.
        let labelled = find(&texts, "Desfazer").is_ok();
        assert_eq!(labelled, w >= 1330, "stressed {w}x{h}: label visibility");
    }

    Ok(())
}

#[test]
fn asynchronous_open_preserves_unsaved_edits_and_handles_cancel() -> TestResult {
    let mut app = Workbench::from_lesson("motor")?;
    app.editor.add_rung();
    let before = app.editor.project.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    app.selection = Some(rx);
    app.receive_file();
    assert!(app.selection.is_some());
    drop(tx);
    app.receive_file();
    assert!(app.selection.is_none());
    let (tx, rx) = std::sync::mpsc::channel();
    app.selection = Some(rx);
    tx.send(Ok(platform::Import::Project(
        Box::new(LESSONS[0].project()?),
        None,
    )))?;
    app.receive_file();
    assert!(matches!(
        app.pending,
        Some(Pending::Open(_, None, AfterOpen::None))
    ));
    assert_eq!(app.editor.project, before);
    assert!(app.dirty());
    Ok(())
}

#[test]
fn tags_and_properties_sidebar_edits_elements_and_creates_tags_inline() -> TestResult {
    let mut app = Workbench::from_lesson("star_delta")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);

    // 1. Pane::Tags shows the 6 columns (Nome, Tipo, Endereço, Inicial, Ao vivo, Comentário)
    // and supports creating tags with initial value + comment (and Undo).
    app.reveal(Pane::Tags);
    let shapes = frame(&mut app, &ctx, vec![]);
    let has_text = |shapes: &[egui::epaint::ClippedShape], needle: &str| {
        shapes
            .iter()
            .any(|item| matches!(&item.shape, egui::Shape::Text(t) if t.galley.text() == needle))
    };
    for col in [
        "Nome",
        "Tipo",
        "Endereço",
        "Inicial",
        "Ao vivo",
        "Comentário",
    ] {
        assert!(has_text(&shapes, col), "missing Tags column '{col}'");
    }

    app.upsert_tag("AUX_L7", "%MX0.6", "TRUE", "Selo auxiliar L7")
        .map_err(|e| format!("upsert_tag failed: {e}"))?;
    assert_eq!(
        app.editor.project.tags.get("AUX_L7").map(String::as_str),
        Some("%MX0.6")
    );
    assert_eq!(
        app.editor
            .project
            .tag_meta
            .get("AUX_L7")
            .and_then(|m| m.initial.as_deref()),
        Some("TRUE")
    );
    assert!(app.recompile());
    let aux_addr = resolve(
        &app.editor.project.profile,
        &app.editor.project.tags,
        "AUX_L7",
    )?;
    assert_eq!(app.sim.plc.memory.read(aux_addr)?, Value::Bool(true));

    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "AUX_L7"));
    assert!(has_text(&shapes, "BOOL"));
    assert!(has_text(&shapes, "%MX0.6"));
    assert!(has_text(&shapes, "TRUE"));
    assert!(has_text(&shapes, "Selo auxiliar L7"));

    // Undo reverts tag creation cleanly.
    app.editor.history(true);
    assert!(!app.editor.project.tags.contains_key("AUX_L7"));
    assert!(!app.editor.project.tag_meta.contains_key("AUX_L7"));

    // 2. Pane::Properties edits a timer's Preset (PT) and rung comment with Undo support.
    let timer_cursor = app
        .editor
        .project
        .program
        .rungs
        .iter()
        .enumerate()
        .find_map(|(rung_idx, rung)| {
            rung.elements.iter().enumerate().find_map(|(el_idx, el)| {
                matches!(el, Element::Block { op, .. } if op == "TON")
                    .then(|| Cursor::root(rung_idx, el_idx))
            })
        })
        .ok_or("star_delta should have a TON timer")?;
    app.editor.selected = timer_cursor.clone();
    app.reveal(Pane::Properties);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Preset (PT)"));

    let orig_element = app
        .editor
        .selected
        .element(&app.editor.project.program)
        .cloned()
        .ok_or("missing selected TON")?;
    let orig_comment = app.editor.project.program.rungs[timer_cursor.rung]
        .comment
        .clone();

    app.inspector_set_preset_and_comment_for_test("T#5s", "Temporização estrela ajustada");
    click(&mut app, &ctx, "Aplicar elemento")?;
    click(&mut app, &ctx, "Salvar comentário")?;
    match app.editor.selected.element(&app.editor.project.program) {
        Some(Element::Block { op, args }) => {
            assert_eq!(op, "TON");
            assert_eq!(args.get(1).map(String::as_str), Some("T#5s"));
        }
        other => return Err(format!("unexpected element after preset edit: {other:?}").into()),
    }
    assert_eq!(
        app.editor.project.program.rungs[timer_cursor.rung].comment,
        "Temporização estrela ajustada"
    );
    app.editor.history(true);
    assert_eq!(
        app.editor.project.program.rungs[timer_cursor.rung].comment,
        orig_comment
    );
    app.editor.history(true);
    assert_eq!(
        app.editor
            .selected
            .element(&app.editor.project.program)
            .cloned(),
        Some(orig_element)
    );

    // 3. Inline tag creation directly from Pane::Properties (contact inside seal-in branch).
    app.editor.selected = Cursor::root(0, 0).child(0);
    frame(&mut app, &ctx, vec![]);
    app.inspector_set_primary_for_test("BOTAO_EXTRA");
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(
        has_text(&shapes, "+ Criar tag \"BOTAO_EXTRA\""),
        "expected inline tag creator button in Properties panel"
    );
    click(&mut app, &ctx, "+ Criar tag \"BOTAO_EXTRA\"")?;
    frame(&mut app, &ctx, vec![]);
    click(&mut app, &ctx, "Criar tag")?;
    frame(&mut app, &ctx, vec![]);
    assert!(app.editor.project.tags.contains_key("BOTAO_EXTRA"));
    assert_eq!(
        app.editor.selected.element(&app.editor.project.program),
        Some(&Element::block("NO", ["BOTAO_EXTRA"]))
    );

    // 4. Inline tag creation directly inside BlockDialog ("Inserir elemento").
    app.new_block("COIL");
    if let Some(dialog) = app.block.as_mut() {
        dialog.args = "LAMPADA_NOVA".into();
    }
    frame(&mut app, &ctx, vec![]);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(
        has_text(&shapes, "+ Criar tag \"LAMPADA_NOVA\""),
        "expected inline tag creator button in BlockDialog"
    );
    click(&mut app, &ctx, "+ Criar tag \"LAMPADA_NOVA\"")?;
    frame(&mut app, &ctx, vec![]);
    click(&mut app, &ctx, "Criar tag")?;
    frame(&mut app, &ctx, vec![]);
    assert!(app.editor.project.tags.contains_key("LAMPADA_NOVA"));
    let lamp_addr = app.editor.project.profile.address(
        app.editor
            .project
            .tags
            .get("LAMPADA_NOVA")
            .ok_or("missing LAMPADA_NOVA")?,
    )?;
    assert_eq!(
        lamp_addr.area,
        Area::Output,
        "inline tag for COIL must suggest an Output address, got {lamp_addr:?}"
    );
    click(&mut app, &ctx, "Aplicar")?;
    assert!(app.block.is_none());
    assert_eq!(
        app.editor.selected.element(&app.editor.project.program),
        Some(&Element::block("COIL", ["LAMPADA_NOVA"]))
    );
    assert!(app.recompile());

    // 5. Tag metadata in Properties stays synchronized after Undo and Tags-tab edits,
    //    while preserving unsaved edits when an unrelated project change occurs.
    let mut meta_app = Workbench::from_lesson("motor")?;
    meta_app.reveal(Pane::Properties);
    meta_app.editor.selected = Cursor::root(0, 0).child(0); // NO(START)
    frame(&mut meta_app, &ctx, vec![]);
    assert_eq!(meta_app.inspector_selected_tag_meta_for_test(), ("", ""));

    // Save comment in Properties, then Undo immediately -> fields must revert and NOT re-apply.
    meta_app.inspector_set_selected_tag_meta_for_test("TRUE", "Partida motor");
    click(&mut meta_app, &ctx, "Salvar metadados da tag")?;
    assert_eq!(
        meta_app
            .editor
            .project
            .tag_meta
            .get("START")
            .map(|m| (m.initial.as_deref(), m.comment.as_str())),
        Some((Some("TRUE"), "Partida motor"))
    );
    meta_app.editor.history(true);
    assert!(!meta_app.editor.project.tag_meta.contains_key("START"));
    frame(&mut meta_app, &ctx, vec![]);
    assert_eq!(
        meta_app.inspector_selected_tag_meta_for_test(),
        ("", ""),
        "Undo must revert Properties tag metadata fields"
    );
    click(&mut meta_app, &ctx, "Salvar metadados da tag")?;
    assert!(
        !meta_app.editor.project.tag_meta.contains_key("START"),
        "re-saving after Undo must not resurrect undone metadata"
    );

    // Editing the same tag via Tags tab (upsert_tag) refreshes Properties.
    let start_addr = meta_app
        .editor
        .project
        .tags
        .get("START")
        .cloned()
        .ok_or("missing START tag")?;
    meta_app
        .upsert_tag("START", &start_addr, "FALSE", "Editada na aba Tags")
        .map_err(|e| format!("upsert_tag failed: {e}"))?;
    frame(&mut meta_app, &ctx, vec![]);
    assert_eq!(
        meta_app.inspector_selected_tag_meta_for_test(),
        ("FALSE", "Editada na aba Tags")
    );

    // Unsaved edit in Properties survives an unrelated project revision bump (e.g. another tag).
    meta_app.inspector_set_selected_tag_meta_for_test("FALSE", "Rascunho não salvo");
    meta_app
        .upsert_tag("OUTRA_TAG", "M0.7", "", "Outra tag")
        .map_err(|e| format!("upsert_tag failed: {e}"))?;
    frame(&mut meta_app, &ctx, vec![]);
    assert_eq!(
        meta_app.inspector_selected_tag_meta_for_test(),
        ("FALSE", "Rascunho não salvo")
    );

    // 6. Next-free-address suggestion chooses compatible areas across all 5 vendor profiles
    //    and compiles with the target instruction (plus L1 numeric/bit/REAL instructions).
    for id in ["iec", "siemens", "slc", "mitsubishi", "clic"] {
        let prof = Profile::builtin(id)?;
        let empty = BTreeMap::new();
        let none_used = BTreeSet::new();

        for op in ["COIL", "NOT_COIL", "SET", "RESET"] {
            let suggested = inspector::suggest_next_free_address(op, &prof, &empty, &none_used);
            let addr = prof.address(&suggested)?;
            assert_eq!(
                addr.area,
                Area::Output,
                "profile '{id}' op '{op}' must suggest Output, got '{suggested}'"
            );
            let diag: Diagram = format!("{op}({suggested})").parse()?;
            clp_ladder::compile(&diag, &prof, &empty)
                .map_err(|e| format!("profile '{id}' {op}({suggested}) failed to compile: {e}"))?;
        }

        // When all outputs are occupied, coils fall back to Marker (still writable BOOL).
        let all_outputs: BTreeSet<Address> = (0..prof.memory.count(Area::Output))
            .map(|i| Address::new(Area::Output, i))
            .collect();
        let fallback = inspector::suggest_next_free_address("COIL", &prof, &empty, &all_outputs);
        assert_eq!(prof.address(&fallback)?.area, Area::Marker);
        let diag: Diagram = format!("COIL({fallback})").parse()?;
        clp_ladder::compile(&diag, &prof, &empty)?;

        // Contacts, timers, counters, arithmetic, comparisons, and scaling compile with suggestion.
        let compile_cases = [
            ("NO", "NO({a}) COIL({a})"),
            ("NC", "NC({a}) COIL({a})"),
            ("P", "P({a}) COIL({a})"),
            ("N", "N({a}) COIL({a})"),
            ("SR", "SR({a}, FALSE)"),
            ("RS", "RS({a}, FALSE)"),
            ("TON", "TON({a}, T#1s)"),
            ("TOF", "TOF({a}, T#1s)"),
            ("TP", "TP({a}, T#1s)"),
            ("CTU", "CTU({a}, 5)"),
            ("CTD", "CTD({a}, 5)"),
            ("ADD", "ADD(1, 2, {a})"),
            ("SUB", "SUB(5, 2, {a})"),
            ("MOVE", "MOVE(10, {a})"),
            ("EQ", "EQ({a}, 0)"),
            ("GT", "GT({a}, 0)"),
        ];
        for (op, template) in compile_cases {
            if !prof.instructions.iter().any(|i| i == op) {
                continue;
            }
            let suggested = inspector::suggest_next_free_address(op, &prof, &empty, &none_used);
            let code = template.replace("{a}", &suggested);
            let diag: Diagram = code.parse()?;
            clp_ladder::compile(&diag, &prof, &empty)
                .map_err(|e| format!("profile '{id}' {code} failed to compile: {e}"))?;
        }
        if prof.instructions.iter().any(|i| i == "NORM_X") {
            let suggested =
                inspector::suggest_next_free_address("NORM_X", &prof, &empty, &none_used);
            assert_eq!(prof.address(&suggested)?.area, Area::Real);
            let diag: Diagram = format!("NORM_X(0.0, 50.0, 100.0, {suggested})").parse()?;
            clp_ladder::compile(&diag, &prof, &empty)?;
        }
        if prof.instructions.iter().any(|i| i == "SCALE_X") {
            let suggested =
                inspector::suggest_next_free_address("SCALE_X", &prof, &empty, &none_used);
            assert_eq!(prof.address(&suggested)?.area, Area::Real);
            let diag: Diagram = format!("SCALE_X(0.0, 0.5, 100.0, {suggested})").parse()?;
            clp_ladder::compile(&diag, &prof, &empty)?;
        }
        if prof.instructions.iter().any(|i| i == "PID") {
            let out = inspector::suggest_next_free_address_for(
                "PID",
                "50.0, 40.0, 1.0, 0.1, 0.0, TRUE, 0.0, SAIDA",
                Some(7),
                &prof,
                &empty,
                &none_used,
            );
            assert_eq!(prof.address(&out)?.area, Area::Real);
            let auto = inspector::suggest_next_free_address_for(
                "PID",
                "50.0, 40.0, 1.0, 0.1, 0.0, AUTO, 0.0, 0.0",
                Some(5),
                &prof,
                &empty,
                &none_used,
            );
            assert_eq!(prof.address(&auto)?.area.kind(), DataType::Bool);
            let diag: Diagram =
                format!("PID(50.0, 40.0, 1.0, 0.1, 0.0, {auto}, 0.0, {out})").parse()?;
            clp_ladder::compile(&diag, &prof, &empty)?;
        }

        // L1 instructions: verify expected DataType/Area AND actual compilation across profiles.
        let l1_compile_cases = [
            ("SQRT", "SQRT(9.0, {a})", Area::Real),
            ("EXPT", "EXPT(2.0, 3.0, {a})", Area::Real),
            ("ROUND", "ROUND(1.5, {a})", Area::Real),
            ("TRUNC", "TRUNC(1.5, {a})", Area::Real),
            ("CONV", "CONV(10, {a})", Area::Word),
            ("LIMIT", "LIMIT(0, 5, 10, {a})", Area::Word),
            ("MIN", "MIN(1, 2, {a})", Area::Word),
            ("MAX", "MAX(1, 2, {a})", Area::Word),
            ("TEST_BIT", "TEST_BIT({a}, 0)", Area::Word),
            ("SET_BIT", "SET_BIT({a}, 0)", Area::Word),
            ("RESET_BIT", "RESET_BIT({a}, 0)", Area::Word),
            ("OUT_BIT", "OUT_BIT({a}, 0)", Area::Word),
        ];
        for (op, template, expected_area) in l1_compile_cases {
            if !prof.instructions.iter().any(|i| i == op) {
                continue;
            }
            let suggested = inspector::suggest_next_free_address(op, &prof, &empty, &none_used);
            assert_eq!(
                prof.address(&suggested)?.area,
                expected_area,
                "profile '{id}' op '{op}' must suggest {expected_area:?}, got '{suggested}'"
            );
            let code = template.replace("{a}", &suggested);
            let diag: Diagram = code.parse()?;
            clp_ladder::compile(&diag, &prof, &empty)
                .map_err(|e| format!("profile '{id}' {code} failed to compile: {e}"))?;
        }
        if prof.instructions.iter().any(|i| i == "ROUND") {
            let round_dest = inspector::suggest_next_free_address_for(
                "ROUND",
                "1.5, DEST",
                Some(1),
                &prof,
                &empty,
                &none_used,
            );
            assert_eq!(prof.address(&round_dest)?.area, Area::Word);
            let diag: Diagram = format!("ROUND(1.5, {round_dest})").parse()?;
            clp_ladder::compile(&diag, &prof, &empty)?;
        }
        if prof.instructions.iter().any(|i| i == "SEL") {
            let sel_gate = inspector::suggest_next_free_address_for(
                "SEL",
                "CHAVE, 10, 20, DEST",
                Some(0),
                &prof,
                &empty,
                &none_used,
            );
            assert_eq!(prof.address(&sel_gate)?.area.kind(), DataType::Bool);
            let sel_dest = inspector::suggest_next_free_address_for(
                "SEL",
                "TRUE, 10, 20, DEST",
                Some(3),
                &prof,
                &empty,
                &none_used,
            );
            assert_eq!(prof.address(&sel_dest)?.area, Area::Word);
            let diag: Diagram = format!("SEL({sel_gate}, 10, 20, {sel_dest})").parse()?;
            clp_ladder::compile(&diag, &prof, &empty)?;
            if prof.memory.count(Area::Real) > 0 {
                let sel_real = inspector::suggest_next_free_address_for(
                    "SEL",
                    "TRUE, 1.5, 2.5, DEST",
                    Some(3),
                    &prof,
                    &empty,
                    &none_used,
                );
                assert_eq!(prof.address(&sel_real)?.area, Area::Real);
                let diag: Diagram = format!("SEL({sel_gate}, 1.5, 2.5, {sel_real})").parse()?;
                clp_ladder::compile(&diag, &prof, &empty)?;
            }
        }
        if prof.memory.count(Area::Real) > 0 {
            let add_real = inspector::suggest_next_free_address_for(
                "ADD",
                "1.5, 2.5, DEST",
                Some(2),
                &prof,
                &empty,
                &none_used,
            );
            assert_eq!(prof.address(&add_real)?.area, Area::Real);
            let diag: Diagram = format!("ADD(1.5, 2.5, {add_real})").parse()?;
            clp_ladder::compile(&diag, &prof, &empty)?;
        }
    }

    // 7. Profile mnemonics (L3: SLC XIC/OTE/MOV/EQU/LBL and Mitsubishi LD/OUT/RST/MOV)
    //    work in address suggestion, unknown-tag detection, BlockDialog, and Text commit.
    let slc = Profile::builtin("slc")?;
    let fx = Profile::builtin("mitsubishi")?;
    let empty = BTreeMap::new();
    let none_used = BTreeSet::new();
    for (prof, op, expected_area) in [
        (&slc, "XIC", Area::Marker),
        (&slc, "XIO", Area::Marker),
        (&slc, "OTE", Area::Output),
        (&slc, "OTL", Area::Output),
        (&slc, "OTU", Area::Output),
        (&slc, "MOV", Area::Word),
        (&slc, "EQU", Area::Word),
        (&fx, "LD", Area::Marker),
        (&fx, "LDI", Area::Marker),
        (&fx, "OUT", Area::Output),
        (&fx, "RST", Area::Output),
        (&fx, "MOV", Area::Word),
    ] {
        let suggested = inspector::suggest_next_free_address(op, prof, &empty, &none_used);
        assert_eq!(
            prof.address(&suggested)?.area,
            expected_area,
            "profile '{}' mnemonic '{op}' must suggest {expected_area:?}, got '{suggested}'",
            prof.name
        );
    }
    assert!(inspector::unknown_tag_candidate("LBL", "FIM", &slc, &empty).is_none());
    assert!(inspector::unknown_tag_candidate("JSR", "SUB1", &slc, &empty).is_none());

    // Inline tag creation + BlockDialog apply with SLC OTE and Mitsubishi LD mnemonics.
    let mut slc_app = Workbench::from_lesson("motor")?;
    slc_app.change_profile(slc.clone());
    slc_app.new_block("OTE");
    if let Some(dialog) = slc_app.block.as_mut() {
        dialog.args = "LAMP_SLC".into();
    }
    frame(&mut slc_app, &ctx, vec![]);
    click(&mut slc_app, &ctx, "+ Criar tag \"LAMP_SLC\"")?;
    frame(&mut slc_app, &ctx, vec![]);
    click(&mut slc_app, &ctx, "Criar tag")?;
    frame(&mut slc_app, &ctx, vec![]);
    let slc_lamp_addr = slc.address(
        slc_app
            .editor
            .project
            .tags
            .get("LAMP_SLC")
            .ok_or("missing LAMP_SLC")?,
    )?;
    assert_eq!(slc_lamp_addr.area, Area::Output);
    click(&mut slc_app, &ctx, "Aplicar")?;
    assert_eq!(
        slc_app
            .editor
            .selected
            .element(&slc_app.editor.project.program),
        Some(&Element::block("COIL", ["LAMP_SLC"]))
    );
    slc_app.page = Page::Text;
    slc_app.source = "XIC(START) OTE(LAMP_SLC)\n".into();
    assert!(slc_app.commit_text());
    assert!(slc_app.recompile());

    let mut fx_app = Workbench::from_lesson("motor")?;
    fx_app.change_profile(fx.clone());
    fx_app.new_block("LD");
    if let Some(dialog) = fx_app.block.as_mut() {
        dialog.args = "AUX_FX".into();
    }
    frame(&mut fx_app, &ctx, vec![]);
    click(&mut fx_app, &ctx, "+ Criar tag \"AUX_FX\"")?;
    frame(&mut fx_app, &ctx, vec![]);
    click(&mut fx_app, &ctx, "Criar tag")?;
    frame(&mut fx_app, &ctx, vec![]);
    let fx_aux_addr = fx.address(
        fx_app
            .editor
            .project
            .tags
            .get("AUX_FX")
            .ok_or("missing AUX_FX")?,
    )?;
    assert_eq!(fx_aux_addr.area, Area::Marker);
    click(&mut fx_app, &ctx, "Aplicar")?;
    assert_eq!(
        fx_app
            .editor
            .selected
            .element(&fx_app.editor.project.program),
        Some(&Element::block("NO", ["AUX_FX"]))
    );
    fx_app.page = Page::Text;
    fx_app.source = "LD(AUX_FX) OUT(KM)\n".into();
    assert!(fx_app.commit_text());
    assert!(fx_app.recompile());

    Ok(())
}

#[test]
fn rename_tag_command_renames_program_metadata_and_undoes_in_one_step() -> TestResult {
    let mut app = Workbench::from_lesson("motor")?;
    app.editor.project.tag_meta.insert(
        "START".into(),
        clp_scenario::TagMeta {
            initial: Some("TRUE".into()),
            comment: "Partida".into(),
        },
    );
    let before = app.editor.project.clone();
    let revision = app.editor.revision;
    app.inspector_set_tag_form_for_test(Some("START"), "START", "I0.0", "TRUE", "Partida");
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    app.execute_command(&ctx, palette::CommandAction::RenameTag);
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Renomear tag"));
    assert!(has_text(&shapes, "Novo nome"));
    click(&mut app, &ctx, "Ex.: PARTIDA")?;
    frame(&mut app, &ctx, vec![egui::Event::Text("PARTIDA".into())]);
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    click(&mut app, &ctx, "Renomear")?;
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    assert_eq!(app.editor.revision, revision + 1);
    assert!(!app.editor.project.tags.contains_key("START"));
    assert_eq!(
        app.editor.project.tags.get("PARTIDA").map(String::as_str),
        Some("I0.0")
    );
    assert!(!app.editor.project.tag_meta.contains_key("START"));
    let meta = app
        .editor
        .project
        .tag_meta
        .get("PARTIDA")
        .ok_or("missing renamed tag_meta")?;
    assert_eq!(meta.initial.as_deref(), Some("TRUE"));
    assert_eq!(meta.comment, "Partida");
    assert!(formatted_program(&app.editor.project).contains("NO(PARTIDA)"));
    app.editor.history(true);
    assert_eq!(app.editor.project, before);
    app.editor.history(false);
    assert_eq!(
        app.editor.project.tags.get("PARTIDA").map(String::as_str),
        Some("I0.0")
    );
    Ok(())
}

#[test]
fn rename_tag_carries_udt_member_metadata_and_operands() -> TestResult {
    let mut project = Project::free("Renomear", "iec")?;
    project.udts.insert(
        "Motor".into(),
        clp_ladder::UdtDef {
            fields: [("Run".into(), DataType::Bool)].into(),
        },
    );
    project.tags.insert("Motor1".into(), "Motor".into());
    project.tag_meta.insert(
        "Motor1.Run".into(),
        clp_scenario::TagMeta {
            initial: Some("TRUE".into()),
            comment: "Selo".into(),
        },
    );
    project.program = "NO(Motor1.Run) COIL(Q0.0)".parse()?;
    let mut app = Workbench::new(project)?;
    app.rename_tag("Motor1", "Bomba")?;
    assert!(!app.editor.project.tags.contains_key("Motor1"));
    assert_eq!(
        app.editor.project.tags.get("Bomba").map(String::as_str),
        Some("Motor")
    );
    assert!(!app.editor.project.tag_meta.contains_key("Motor1.Run"));
    assert_eq!(
        app.editor
            .project
            .tag_meta
            .get("Bomba.Run")
            .map(|meta| meta.comment.as_str()),
        Some("Selo")
    );
    assert!(formatted_program(&app.editor.project).contains("NO(Bomba.Run)"));
    Ok(())
}

#[test]
fn rename_tag_errors_leave_project_untouched() -> TestResult {
    let mut app = Workbench::from_lesson("motor")?;
    let before = app.editor.project.clone();
    let revision = app.editor.revision;
    for (old, new, needle) in [
        ("START", "STOP", "Já existe uma tag"),
        ("START", "1BAD", "inválido"),
        ("GHOST", "PARTIDA", "não existe"),
        ("START", "START", "diferente"),
    ] {
        let err = app
            .rename_tag(old, new)
            .err()
            .ok_or_else(|| format!("{old}->{new} deveria falhar"))?;
        assert!(err.contains(needle), "{old}->{new}: {err}");
        assert_eq!(app.editor.project, before);
        assert_eq!(app.editor.revision, revision);
    }
    Ok(())
}

fn tag_rename_panel(page: Page) -> Result<(Workbench, Context), Box<dyn Error>> {
    let mut project = Project::free("Renomear", "siemens")?;
    project.tags.insert("START".into(), "I0.0".into());
    project.program = "NO(START) COIL(Q0.0)".parse()?;
    let mut app = Workbench::new(project)?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    app.page = page;
    app.reveal(Pane::Tags);
    app.inspector_set_tag_form_for_test(Some("START"), "PARTIDA", "I0.0", "", "");
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    Ok((app, ctx))
}

#[test]
fn rename_tag_header_fits_a_narrow_panel() -> TestResult {
    let (mut app, ctx) = tag_rename_panel(Page::Ladder)?;
    for zoom in [1.0, 1.5] {
        ctx.set_zoom_factor(zoom);
        for _ in 0..3 {
            ctx.run_ui(viewport(920, 620), |ui| app.show(ui))
                .textures_delta
                .clear();
        }
        let shapes = ctx.run_ui(viewport(920, 620), |ui| app.show(ui)).shapes;
        let bounds = |title: &str| {
            shapes
                .iter()
                .find_map(|item| match &item.shape {
                    egui::Shape::Text(t) if t.galley.text() == title => {
                        Some(t.visual_bounding_rect())
                    }
                    _ => None,
                })
                .ok_or_else(|| format!("Missing label {title} at zoom {zoom}"))
        };
        let title = bounds("Tabela de tags")?;
        let create = bounds("+ Nova tag")?;
        let rename = bounds("Renomear tag…")?;
        assert!(!title.intersects(create) && !title.intersects(rename));
        assert!(!create.intersects(rename));
    }
    Ok(())
}

#[test]
fn rename_tag_form_applies_pending_text_before_renaming() -> TestResult {
    let (mut app, ctx) = tag_rename_panel(Page::Text)?;
    app.source = "NC(START) COIL(Q0.1)".into();
    click(&mut app, &ctx, "Renomear tag")?;
    assert_eq!(app.source, formatted_program(&app.editor.project));
    assert_eq!(app.source.trim(), "NC(PARTIDA) COIL(Q0.1)");

    // Undo only the rename, keeping the edit made in the text tab.
    app.execute_command(&ctx, palette::CommandAction::Undo);
    assert!(app.editor.project.tags.contains_key("START"));
    assert_eq!(app.source.trim(), "NC(START) COIL(Q0.1)");
    Ok(())
}

#[test]
fn rename_tag_panel_preserves_invalid_text_and_history() -> TestResult {
    let (mut app, ctx) = tag_rename_panel(Page::Text)?;
    let before = app.editor.project.clone();
    app.source = "NO(START".into();
    click(&mut app, &ctx, "Renomear tag…")?;
    assert!(!app.rename_dialog_open());
    assert!(app.last_notice.is_some());
    click(&mut app, &ctx, "Renomear tag")?;
    assert!(has_text(
        &frame(&mut app, &ctx, vec![]),
        "Corrija o erro na aba Texto"
    ));
    assert!(app.page == Page::Text);
    assert_eq!(app.source, "NO(START");
    assert_eq!(app.editor.project, before);
    assert!(!app.editor.can_undo());
    Ok(())
}

#[test]
fn rename_tag_dialog_rechecks_text_edited_while_open() -> TestResult {
    let (mut app, ctx) = tag_rename_panel(Page::Text)?;
    app.source = "NC(START) COIL(Q0.1)".into();
    click(&mut app, &ctx, "Renomear tag…")?;
    assert!(app.rename_dialog_open());
    assert_eq!(
        formatted_program(&app.editor.project).trim(),
        "NC(START) COIL(Q0.1)"
    );
    let before = app.editor.project.clone();
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    click(&mut app, &ctx, "Ex.: PARTIDA")?;
    frame(&mut app, &ctx, vec![egui::Event::Text("LIGAR".into())]);
    app.source = "NC(START".into();
    click(&mut app, &ctx, "Renomear")?;
    assert!(app.rename_dialog_open());
    assert_eq!(app.source, "NC(START");
    assert_eq!(app.editor.project, before);
    assert!(has_text(
        &frame(&mut app, &ctx, vec![]),
        "Corrija o erro na aba Texto"
    ));

    app.source = "NC(START) COIL(Q0.2)".into();
    click(&mut app, &ctx, "Renomear")?;
    assert!(!app.rename_dialog_open());
    assert_eq!(app.source.trim(), "NC(LIGAR) COIL(Q0.2)");
    assert_eq!(app.source, formatted_program(&app.editor.project));
    Ok(())
}

#[test]
fn rename_tag_updates_open_wiring_without_discarding_other_edits() -> TestResult {
    let mut app = Workbench::from_lesson("motor")?;
    app.editor
        .project
        .wiring
        .insert("start".into(), "START".into());
    app.execute_command(&Context::default(), palette::CommandAction::Wiring);
    app.wiring_edit.insert("stop".into(), "I0.5".into());
    app.rename_tag("START", "PARTIDA")?;
    assert_eq!(app.editor.project.wiring["start"], "PARTIDA");
    assert_eq!(app.wiring_edit["start"], "PARTIDA");
    assert_eq!(app.editor.project.wiring["stop"], "I0.1");
    assert_eq!(app.wiring_edit["stop"], "I0.5");
    Simulation::new(&app.editor.project)?;
    app.edit_history(true);
    assert_eq!(app.wiring_edit["start"], "START");
    app.edit_history(false);
    assert_eq!(app.wiring_edit["start"], "PARTIDA");
    Ok(())
}

#[test]
fn tags_form_makes_rename_and_new_tag_choices_clear() -> TestResult {
    let (mut app, ctx) = tag_rename_panel(Page::Ladder)?;
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Editar nome da tag"));
    assert!(has_text(&shapes, "Renomear tag"));
    assert!(has_text(&shapes, "Criar nova tag"));
    assert!(has_text(&shapes, "Nome alterado de START para PARTIDA"));
    click(&mut app, &ctx, "Renomear tag")?;
    frame(&mut app, &ctx, vec![]);
    assert!(!app.editor.project.tags.contains_key("START"));
    assert_eq!(
        app.editor.project.tags.get("PARTIDA").map(String::as_str),
        Some("I0.0")
    );

    app.editor.history(true);
    app.inspector_set_tag_form_for_test(Some("START"), "PARTIDA", "I0.5", "", "");
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    click(&mut app, &ctx, "Criar nova tag")?;
    frame(&mut app, &ctx, vec![]);
    assert_eq!(
        app.editor.project.tags.get("START").map(String::as_str),
        Some("I0.0")
    );
    assert_eq!(
        app.editor.project.tags.get("PARTIDA").map(String::as_str),
        Some("I0.5")
    );
    Ok(())
}

#[test]
fn gui_shows_profile_mnemonics_in_editor_palette_and_properties() -> TestResult {
    let slc = Profile::builtin("slc")?;
    let mut project = Project::free("SLC", "slc")?;
    project.tags.insert("Start".into(), "I:0/0".into());
    project.tags.insert("Lamp".into(), "O:0/0".into());
    project.program = Diagram::parse_for_profile(
        "XIC(Start) OTE(Lamp)\nMOV(5, N7:0)\nEQU(N7:0, 5) OTE(Lamp)",
        &slc,
    )?;
    let mut app = Workbench::new(project)?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    assert!(
        app.source.contains("XIC(Start) OTE(Lamp)"),
        "{}",
        app.source
    );
    assert!(app.source.contains("MOV(5, N7:0)"), "{}", app.source);
    assert!(
        app.source.contains("EQU(N7:0, 5) OTE(Lamp)"),
        "{}",
        app.source
    );
    assert!(!app.source.contains("NO("), "{}", app.source);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let shapes = frame(&mut app, &ctx, vec![]);
    let texts: Vec<String> = shapes
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect();
    assert!(texts.iter().any(|t| t == "MOV"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "EQU"), "{texts:?}");
    assert!(!texts.iter().any(|t| t == "MOVE" || t == "EQ"), "{texts:?}");

    // Block dialog shows the profile mnemonic instead of the canonical name.
    app.new_block("COIL");
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    let dialog_texts: Vec<String> = frame(&mut app, &ctx, vec![])
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect();
    assert!(dialog_texts.iter().any(|t| t == "OTE"), "{dialog_texts:?}");
    click(&mut app, &ctx, "Cancelar")?;

    // Properties heading and instruction combo use the profile mnemonic too.
    app.editor.selected = Cursor::root(0, 1);
    app.reveal(Pane::Properties);
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    let properties_texts: Vec<String> = frame(&mut app, &ctx, vec![])
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect();
    assert!(
        properties_texts.iter().any(|t| t == "Rede 01 · OTE"),
        "{properties_texts:?}"
    );

    // Switching to the Text tab keeps the dialect of the profile.
    click(&mut app, &ctx, "Texto")?;
    assert!(matches!(app.page, Page::Text));
    assert!(
        app.source.starts_with("XIC(Start) OTE(Lamp)"),
        "{}",
        app.source
    );

    // Command palette finds instruction commands by profile mnemonic.
    let mut items = palette::all_commands();
    palette::apply_profile_mnemonics(&mut items, &slc);
    let matches = palette::filter_commands(&items, "xic");
    assert!(
        matches
            .iter()
            .any(|item| matches!(item.action, palette::CommandAction::InsertOp("NO"))),
        "XIC should find the NO command"
    );

    // Profile conversion rewrites the text source to the new dialect.
    let mut motor = Workbench::from_lesson("motor")?;
    motor.change_profile(slc.clone());
    assert!(motor.source.contains("XIC("), "{}", motor.source);
    assert!(motor.source.contains("OTE("), "{}", motor.source);
    Ok(())
}

fn drag_preview(app: &mut Workbench, ctx: &Context, from: egui::Pos2, to: egui::Pos2, label: &str) {
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(
        app,
        ctx,
        vec![egui::Event::PointerMoved(from), button(from, true)],
    );
    frame(
        app,
        ctx,
        vec![egui::Event::PointerMoved(from + vec2(10.0, 0.0))],
    );
    let shapes = frame(app, ctx, vec![egui::Event::PointerMoved(to)]);
    assert!(
        shapes
            .iter()
            .any(|item| matches!(&item.shape,egui::Shape::Text(t) if t.galley.text()==label)),
        "missing {label} at {to:?}"
    );
    frame(app, ctx, vec![button(to, false)]);
}

#[test]
fn drag_palette_and_rung_with_history() -> TestResult {
    let mut app = Workbench::from_lesson("motor")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    app.zoom = 1.0;
    let rungs = &mut app.editor.project.program.rungs;
    rungs.clear();
    for name in ["Primeira", "Segunda", "Terceira"] {
        rungs.push(clp_ladder::Rung {
            comment: name.into(),
            ..Default::default()
        });
    }
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let shapes = frame(&mut app, &ctx, vec![]);
    let center = |label: &str| {
        shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .ok_or_else(|| format!("missing {label}"))
    };
    let block = center("+ Bloco")?;
    let icon = shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Rect(r)
                if (r.rect.width() - 42.0).abs() < 1.0
                    && (r.rect.center().y - block.y).abs() < 6.0 =>
            {
                Some(r.rect.center())
            }
            _ => None,
        })
        .min_by(|a, b| a.x.total_cmp(&b.x))
        .ok_or("missing icon")?;
    let cell = center("+ Inserir")?;
    let before = app.editor.project.clone();
    drag_preview(&mut app, &ctx, block, cell, "Inserir");
    assert_eq!(app.block.as_ref().map(|b| b.op.as_str()), Some("TON"));
    frame(&mut app, &ctx, vec![]);
    click(&mut app, &ctx, "Cancelar")?;
    frame(&mut app, &ctx, vec![]);
    assert!(!app.editor.can_undo());
    assert_eq!(before, app.editor.project);
    let apply = |app: &mut Workbench| -> TestResult {
        let dialog = app.block.as_mut().ok_or("missing dialog")?;
        assert_eq!(dialog.op, "NO");
        dialog.args = "I0.0".into();
        for _ in 0..2 {
            frame(app, &ctx, vec![]);
        }
        click(app, &ctx, "Aplicar")?;
        frame(app, &ctx, vec![]);
        Ok(())
    };
    drag_preview(&mut app, &ctx, icon, cell, "Inserir");
    apply(&mut app)?;
    let single = app.editor.project.clone();
    assert_eq!(single.program.rungs[0].elements.len(), 1);
    drag_preview(&mut app, &ctx, icon, cell + vec2(0.0, 25.0), "Novo ramo");
    apply(&mut app)?;
    let fork = app.editor.project.clone();
    assert_eq!(app.editor.selected, Cursor::root(0, 0).child(1));
    app.editor.history(true);
    assert_eq!(app.editor.project, single);
    app.editor.history(false);
    assert_eq!(app.editor.project, fork);
    frame(&mut app, &ctx, vec![]);
    drag_preview(&mut app, &ctx, icon, cell + vec2(40.0, 75.0), "Depois");
    apply(&mut app)?;
    assert_eq!(app.editor.selected.index, 1);
    assert_eq!(app.editor.selected.path, vec![(0, 1)]);
    app.editor.history(true);
    assert_eq!(app.editor.project, fork);
    app.editor.history(true);
    app.editor.history(true);
    assert_eq!(app.editor.project, before);
    frame(&mut app, &ctx, vec![]);
    drag_preview(
        &mut app,
        &ctx,
        center("Primeira")?,
        center("Terceira")? + vec2(0.0, 65.0),
        "Rede 1 → 3",
    );
    assert_eq!(
        app.editor
            .project
            .program
            .rungs
            .iter()
            .map(|r| r.comment.as_str())
            .collect::<Vec<_>>(),
        ["Segunda", "Terceira", "Primeira"]
    );
    app.editor.history(true);
    assert_eq!(app.editor.project, before);
    frame(&mut app, &ctx, vec![]);
    drag_preview(&mut app, &ctx, icon, cell, "Inserir");
    app.editor.delete_rung();
    let changed = app.editor.project.clone();
    apply(&mut app)?;
    assert_eq!(app.editor.project, changed);
    Ok(())
}

#[test]
fn new_free_panel_can_add_the_first_device_without_scrolling() -> TestResult {
    for (w, h) in [(1324, 660), (920, 620)] {
        let mut app = Workbench::new(Project::free("Bancada", "siemens")?)?;
        app.apply_after_open(AfterOpen::NewProject);
        let ctx = Context::default();
        Workbench::configure(&ctx);
        let mut draw = |events| {
            let mut raw = viewport(w, h);
            raw.events = events;
            let mut output = ctx.run_ui(raw, |ui| app.show(ui));
            output.textures_delta.clear();
            output.shapes
        };
        for _ in 0..3 {
            draw(vec![]);
        }
        let shapes = draw(vec![]);
        let mut add = None;
        for label in ["Botão", "botao1", "NA", "NF", "Retenção", "Adicionar"] {
            let (bounds, clip) = shapes
                .iter()
                .find_map(|item| match &item.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some((t.visual_bounding_rect(), item.clip_rect))
                    }
                    _ => None,
                })
                .ok_or_else(|| format!("Missing {label} at {w} x {h}"))?;
            assert!(
                clip.contains_rect(bounds),
                "{label} clipped at {w} x {h}: {bounds:?} vs {clip:?}"
            );
            if label == "Adicionar" {
                add = Some(bounds.center());
            }
        }
        let pos = add.ok_or("missing Add button")?;
        for pressed in [true, false] {
            draw(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        draw(vec![key_event(Key::F5, true), key_event(Key::F5, false)]);
        assert!(!has_text(&draw(vec![]), "para testar o painel"));
        assert_eq!(app.editor.project.wiring["botao1"], "I0.0");
        assert!(
            app.sim
                .panel
                .as_ref()
                .and_then(|panel| panel.element("botao1"))
                .is_some()
        );
    }
    Ok(())
}

#[test]
fn removing_a_free_panel_device_clears_its_wiring_error() -> TestResult {
    let mut project = Project::free("Bancada", "siemens")?;
    project.add_io(IoElement::new("sel1", IoKind::Selector { positions: 3 }))?;
    let mut app = Workbench::new(project)?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    click(&mut app, &ctx, "I0.0")?;
    frame(&mut app, &ctx, vec![egui::Event::Text("Z9".into())]);
    frame(
        &mut app,
        &ctx,
        vec![key_event(Key::Enter, true), key_event(Key::Enter, false)],
    );
    assert!(has_text(&frame(&mut app, &ctx, vec![]), "inválido"));
    click(&mut app, &ctx, "Remover")?;
    assert!(app.editor.project.wiring.is_empty());
    assert!(!has_text(&frame(&mut app, &ctx, vec![]), "inválido"));
    app.edit_history(true);
    let restored = frame(&mut app, &ctx, vec![]);
    for address in ["I0.0", "I0.1", "I0.2"] {
        assert!(has_text(&restored, address));
    }
    assert!(!has_text(&restored, "Z9"));
    Ok(())
}

#[test]
fn new_project_shortcut_respects_cancel_and_unsaved_edits() -> TestResult {
    let mut app = Workbench::from_lesson("motor")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    let key = |key, modifiers| {
        [true, false]
            .map(|pressed| egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            })
            .to_vec()
    };
    let open = |app: &mut Workbench| {
        frame(app, &ctx, key(Key::N, egui::Modifiers::COMMAND));
        frame(app, &ctx, vec![]);
        assert!(app.wizard.is_some() && app.block.is_none());
    };
    frame(&mut app, &ctx, vec![]);
    open(&mut app);
    frame(&mut app, &ctx, vec![egui::Event::Text("   ".into())]);
    click(&mut app, &ctx, "Criar projeto")?;
    assert!(app.wizard.is_some());
    frame(&mut app, &ctx, key(Key::Escape, egui::Modifiers::NONE));
    assert!(app.wizard.is_none());
    app.editor.add_rung();
    let old = app.editor.project.clone();
    for choice in ["Voltar", "Descartar"] {
        frame(&mut app, &ctx, vec![]);
        open(&mut app);
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::Text("  Bancada  ".into())],
        );
        click(&mut app, &ctx, "Criar projeto")?;
        assert!(matches!(
            app.pending,
            Some(Pending::Open(_, None, AfterOpen::NewProject))
        ));
        assert_eq!(old, app.editor.project);
        for _ in 0..2 {
            frame(&mut app, &ctx, vec![]);
        }
        click(&mut app, &ctx, choice)?;
        if choice == "Voltar" {
            assert_eq!(old, app.editor.project);
        }
    }
    assert_eq!(app.editor.project.scenario()?.name, "Bancada");
    assert!(app.editor.project.panel.is_some());
    assert!(app.editor.project.program.rungs.is_empty());
    assert!(app.open_path.is_none() && app.dirty());
    assert_eq!(app.sim.plc.mode(), Mode::Program);
    assert!(!app.playing);
    Ok(())
}

#[test]
fn new_project_selects_plant_and_profile_without_lesson() -> TestResult {
    let mut app = Workbench::from_lesson("motor")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    app.new_project();
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::Text("Minha linha".into())],
    );
    for title in [
        "Siemens S7-1200 (didático)",
        "Allen-Bradley SLC 500 (didático)",
        "Painel de E/S livre",
        "Estrela-triângulo",
        "Criar projeto",
    ] {
        for _ in 0..2 {
            frame(&mut app, &ctx, vec![]);
        }
        // The status bar also displays the current profile. Target the topmost label.
        let pos = frame(&mut app, &ctx, vec![])
            .iter()
            .rev()
            .find_map(|item| match &item.shape {
                egui::Shape::Text(t) if t.galley.text() == title => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .ok_or_else(|| format!("Missing {title}"))?;
        click_at(&mut app, &ctx, pos);
    }
    assert!(app.is_free_project());
    assert_eq!(app.editor.project.scenario()?.profile, "slc");
    assert_eq!(app.editor.project.scenario()?.plant, "star_delta");
    assert!(app.editor.project.program.rungs.is_empty());
    assert!(app.editor.project.panel.is_none());
    assert!(!app.editor.project.wiring.is_empty());
    assert!(app.active_lesson_id().is_none());
    Ok(())
}

#[test]
fn structured_tags_expand_and_link_to_properties() -> TestResult {
    let mut project = Project::free("Esteira", "siemens")?;
    project.udts.insert(
        "Motor".into(),
        clp_ladder::UdtDef {
            fields: [
                ("Ativo".into(), DataType::Bool),
                ("Vel".into(), DataType::Int),
            ]
            .into(),
        },
    );
    project.tags.insert("Bomba".into(), "Motor".into());
    project
        .tags
        .insert("Sensores".into(), "ARRAY[1..2] OF BOOL AT I0.0".into());
    project.program = "NO(Bomba.Ativo) COIL(Q0.0)".parse()?;
    let mut app = Workbench::new(project)?;
    app.reveal(Pane::Watch);
    app.reveal(Pane::Tags);
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let has = |app: &mut Workbench, needle: &str| {
        frame(app, &ctx, vec![])
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains(needle)))
    };
    assert!(has(&mut app, "  Bomba.Ativo"));
    click(&mut app, &ctx, "− Bomba")?;
    assert!(!has(&mut app, "  Bomba.Ativo"));
    click(&mut app, &ctx, "+ Bomba")?;
    assert!(has(&mut app, "  Bomba.Ativo"));
    click(&mut app, &ctx, "Sensores")?;
    assert!(has(&mut app, "Selecione um membro"));
    click(&mut app, &ctx, "Sensores[2]")?;
    assert!(has(&mut app, "Editar tag"));
    app.reveal(Pane::Properties);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    assert!(has(&mut app, "Tag Bomba.Ativo"));
    assert!(!has(&mut app, "Operando inválido"));
    app.inspector_set_selected_tag_meta_for_test("TRUE", "Selo");
    click(&mut app, &ctx, "Salvar metadados da tag")?;
    assert_eq!(app.editor.project.tag_meta["Bomba.Ativo"].comment, "Selo");
    assert!(!app.editor.project.tags.contains_key("Bomba.Ativo"));
    Ok(())
}

#[test]
fn structured_editor_creates_type_and_array_from_sidebar() -> TestResult {
    let mut app = Workbench::new(Project::free("Tipos", "iec")?)?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    app.reveal(Pane::Tags);
    let select = |app: &mut Workbench, title: &str| -> TestResult {
        for _ in 0..3 {
            frame(app, &ctx, vec![]);
        }
        click(app, &ctx, title)
    };
    select(&mut app, "Tipos personalizados (UDT)")?;
    for _ in 0..12 {
        frame(&mut app, &ctx, vec![]);
    }
    for (hint, value) in [
        ("Nome do tipo, ex. Motor", "Motor"),
        ("Nome do campo", "Ativo"),
    ] {
        select(&mut app, hint)?;
        frame(&mut app, &ctx, vec![egui::Event::Text(value.into())]);
    }
    select(&mut app, "Criar tipo")?;
    assert_eq!(
        app.editor.project.udts["Motor"].fields["Ativo"],
        DataType::Bool
    );
    select(&mut app, "Tipos personalizados (UDT)")?;
    for _ in 0..12 {
        frame(&mut app, &ctx, vec![]);
    }
    for (name, choice, decl) in [
        ("Bomba", "UDT · Motor", "Motor"),
        ("Pecas", "ARRAY de INT", "ARRAY[0..3] OF INT"),
    ] {
        select(&mut app, "Ex.: BOMBA_AUX")?;
        frame(&mut app, &ctx, vec![egui::Event::Text(name.into())]);
        select(&mut app, "Escolher tipo")?;
        select(&mut app, choice)?;
        let button = frame(&mut app, &ctx, vec![])
            .iter()
            .rev()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "Adicionar tag" => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .ok_or("missing button")?;
        click_at(&mut app, &ctx, button);
        assert_eq!(
            app.editor.project.tags.get(name).map(String::as_str),
            Some(decl)
        );
    }
    Ok(())
}

fn text_center(shapes: &[egui::epaint::ClippedShape], title: &str) -> Option<egui::Pos2> {
    shapes.iter().find_map(|item| match &item.shape {
        egui::Shape::Text(t) if t.galley.text() == title => Some(t.visual_bounding_rect().center()),
        _ => None,
    })
}

fn has_text(shapes: &[egui::epaint::ClippedShape], needle: &str) -> bool {
    shapes
        .iter()
        .any(|item| matches!(&item.shape, egui::Shape::Text(t) if t.galley.text().contains(needle)))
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
fn run_stop_switch_changes_mode_and_exposes_tutorial_anchor() -> TestResult {
    let mut app = Workbench::from_lesson("tank")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    assert_eq!(app.sim.plc.mode(), Mode::Run);
    assert!(app.tutorial_anchors.run.is_some());
    click(&mut app, &ctx, "STOP")?;
    assert_eq!(app.sim.plc.mode(), Mode::Stop);
    click(&mut app, &ctx, "RUN")?;
    assert_eq!(app.sim.plc.mode(), Mode::Run);
    click(&mut app, &ctx, "PROG")?;
    assert_eq!(app.sim.plc.mode(), Mode::Program);
    Ok(())
}

#[test]
fn pause_resume_button_and_speed_list_follow_the_simulation() -> TestResult {
    let mut app = Workbench::from_lesson("tank")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    click(&mut app, &ctx, "Pausar")?;
    assert!(app.sim.plc.paused());
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(text_center(&shapes, "Retomar").is_some());
    assert!(text_center(&shapes, "Pausar").is_none());
    click(&mut app, &ctx, "Retomar")?;
    assert!(!app.sim.plc.paused());
    // Pause is a button, not an entry of the speed list.
    app.execute_command(&ctx, palette::CommandAction::SetSpeed(Speed::Fast));
    assert_eq!(app.speed, Speed::Fast);
    assert_eq!(super::toolbar::speed_name(Speed::Fast), "10×");
    Ok(())
}

#[test]
fn toolbar_labels_vanish_when_compact_but_icons_stay_clickable() -> TestResult {
    let mut app = Workbench::from_lesson("tank")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    let mut raw = viewport(900, 700);
    raw.events = vec![];
    let mut shapes = vec![];
    for _ in 0..3 {
        let mut output = ctx.run_ui(raw.clone(), |ui| app.show(ui));
        output.textures_delta.clear();
        shapes = output.shapes;
    }
    assert!(
        text_center(&shapes, "Passo").is_none(),
        "label must be hidden"
    );
    assert!(text_center(&shapes, "Arquivo").is_some(), "menus stay");
    // The icon button still works: Pausar sits right after the RUN segment of the switch.
    let run = app.tutorial_anchors.run.ok_or("missing RUN anchor")?;
    let pause = egui::pos2(run.right() + 25.0, run.center().y);
    for pressed in [true, false] {
        let mut raw = viewport(900, 700);
        raw.events = vec![
            egui::Event::PointerMoved(pause),
            egui::Event::PointerButton {
                pos: pause,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        let mut output = ctx.run_ui(raw, |ui| app.show(ui));
        output.textures_delta.clear();
    }
    assert!(app.sim.plc.paused());
    Ok(())
}

#[test]
fn f1_over_a_toolbar_button_opens_its_help_card_and_elsewhere_the_shortcuts() -> TestResult {
    let mut app = Workbench::from_lesson("tank")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    let mut shapes = vec![];
    for _ in 0..3 {
        shapes = frame(&mut app, &ctx, vec![]);
    }
    // Hovering "Passo" and pressing F1 opens the card of the "scan" topic.
    let step = text_center(&shapes, "Passo").ok_or("missing Passo")?;
    frame(&mut app, &ctx, vec![egui::Event::PointerMoved(step)]);
    frame(
        &mut app,
        &ctx,
        vec![
            egui::Event::PointerMoved(step),
            key_event(Key::F1, true),
            key_event(Key::F1, false),
        ],
    );
    assert_eq!(
        app.cards.detail.as_ref().map(|detail| detail.card.clone()),
        Some(cards_view::CardRef::Feature("passo_scan".into()))
    );
    assert!(!app.show_shortcuts);
    let shapes = frame(&mut app, &ctx, vec![egui::Event::PointerMoved(step)]);
    assert!(has_text(&shapes, "Executa um único scan"));
    // Esc closes the real feature card.
    frame(
        &mut app,
        &ctx,
        vec![key_event(Key::Escape, true), key_event(Key::Escape, false)],
    );
    assert!(app.cards.detail.is_none());
    // Away from the toolbar, F1 keeps opening the shortcut list.
    let away = egui::pos2(300.0, 400.0);
    frame(&mut app, &ctx, vec![egui::Event::PointerMoved(away)]);
    frame(
        &mut app,
        &ctx,
        vec![
            egui::Event::PointerMoved(away),
            key_event(Key::F1, true),
            key_event(Key::F1, false),
        ],
    );
    assert!(app.show_shortcuts);
    assert!(app.cards.detail.is_none());
    Ok(())
}

#[test]
fn every_toolbar_tool_states_name_sentence_and_shortcut() {
    let mut names = std::collections::BTreeSet::new();
    for tool in menubar::ALL_TOOLS {
        let help = tool.help();
        assert!(!help.label.is_empty() && !help.name.is_empty());
        assert!(
            help.what.ends_with('.') && help.what.len() > 20,
            "{:?}: one full sentence expected",
            tool
        );
        assert!(!help.topic.is_empty());
        // Shortcut line is always present, with the key or an explicit "none".
        let line = help.shortcut_line();
        assert!(line.starts_with("Atalho: ") && line.len() > "Atalho: ".len());
        assert!(names.insert(help.name), "duplicate tool name {}", help.name);
        // Every button resolves to a card (its own or the one of its topic).
        assert!(menubar::Tool::from_topic(help.topic).is_some());
    }
    assert_eq!(
        menubar::Tool::Theme.help().shortcut_line(),
        "Atalho: sem atalho direto"
    );
    assert_eq!(menubar::Tool::Save.help().shortcut_line(), "Atalho: Ctrl+S");
}

#[test]
fn f1_opens_the_card_of_the_exact_button_even_when_topics_are_shared() -> TestResult {
    let mut app = Workbench::from_lesson("tank")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    let mut shapes = vec![];
    for _ in 0..3 {
        shapes = frame(&mut app, &ctx, vec![]);
    }
    // Buttons that share a topic with an earlier button must still show their own card.
    for (label, tool, card_id) in [
        ("Salvar", menubar::Tool::Save, "salvar_projeto"),
        ("Abrir", menubar::Tool::Open, "abrir_projeto"),
        ("Refazer", menubar::Tool::Redo, "refazer"),
    ] {
        let pos = text_center(&shapes, label).ok_or_else(|| format!("missing {label}"))?;
        frame(&mut app, &ctx, vec![egui::Event::PointerMoved(pos)]);
        frame(
            &mut app,
            &ctx,
            vec![
                egui::Event::PointerMoved(pos),
                key_event(Key::F1, true),
                key_event(Key::F1, false),
            ],
        );
        assert_eq!(
            app.cards.detail.as_ref().map(|detail| detail.card.clone()),
            Some(cards_view::CardRef::Feature(card_id.into())),
            "F1 over {label}"
        );
        frame(&mut app, &ctx, vec![egui::Event::PointerMoved(pos)]);
        let shapes = frame(&mut app, &ctx, vec![egui::Event::PointerMoved(pos)]);
        assert!(
            has_text(&shapes, tool.help().what),
            "the card of {label} must show its own sentence"
        );
        frame(
            &mut app,
            &ctx,
            vec![key_event(Key::Escape, true), key_event(Key::Escape, false)],
        );
        assert!(app.cards.detail.is_none());
    }
    // The generic hook resolves a bare topic to the real feature card as well.
    app.open_help_card("run-stop");
    assert_eq!(
        app.cards.detail.as_ref().map(|detail| detail.card.clone()),
        Some(cards_view::CardRef::Feature("executar".into()))
    );
    Ok(())
}

#[test]
fn every_toolbar_and_menu_command_has_a_feature_card() -> TestResult {
    let features = clp_scenario::features::all()?;
    assert!(
        features.len() >= menubar::ALL_TOOLS.len(),
        "expected one feature card per toolbar button at least"
    );
    for tool in menubar::ALL_TOOLS {
        let id = cards_view::feature_for_tool(tool);
        assert!(
            clp_scenario::features::find(id)?.is_some(),
            "toolbar tool {tool:?} points to missing feature card {id}"
        );
        let topic = tool.help().topic;
        assert!(
            cards_view::feature_for_topic(topic)
                .and_then(|id| clp_scenario::features::find(id).ok().flatten())
                .is_some(),
            "help topic {topic} must resolve to a real feature card"
        );
    }
    for item in palette::all_commands() {
        if matches!(item.action, palette::CommandAction::InsertOp(_)) {
            continue;
        }
        let id = cards_view::feature_for_command(&item.action)
            .ok_or_else(|| format!("menu command '{}' has no feature card mapping", item.title))?;
        assert!(
            clp_scenario::features::find(id)?.is_some(),
            "menu command '{}' points to missing feature card {id}",
            item.title
        );
    }
    for id in ["abrir_recente", "limpar_recentes"] {
        assert!(
            clp_scenario::features::find(id)?.is_some(),
            "inline menu command card {id} is missing"
        );
    }
    Ok(())
}

#[test]
fn feature_card_shows_real_command_art_titles_and_mostrar_na_tela() -> TestResult {
    let mut app = Workbench::from_lesson("tank")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    app.open_feature_card("passo_scan", 0.0);
    frame(&mut app, &ctx, vec![]);
    let shapes = frame(&mut app, &ctx, vec![]);
    let texts = all_rendered_texts(&shapes);
    for expected in [
        "Como usar",
        "O que acontece",
        "Atalho e onde fica",
        "Mostrar na tela",
    ] {
        assert!(
            texts.iter().any(|text| text == expected),
            "feature card missing section/button {expected:?}"
        );
    }
    assert!(!texts.iter().any(|text| text == "Experimentar"));
    assert!(matches!(
        cards_view::feature_visual("passo_scan"),
        Some(cards_view::FeatureVisual::Tool { label: "Passo", .. })
    ));
    assert!(matches!(
        cards_view::feature_visual("salvar_como"),
        Some(cards_view::FeatureVisual::Menu {
            menu: "Arquivo",
            ..
        })
    ));
    for card in clp_scenario::features::all()? {
        assert!(
            cards_view::feature_visual(&card.id).is_some(),
            "feature card '{}' has no visual for its art/spotlight",
            card.id
        );
    }
    assert!(matches!(
        cards_view::feature_visual("paleta_comandos"),
        Some(cards_view::FeatureVisual::Menu {
            menu: "Ajuda",
            shortcut: "Ctrl+K",
            ..
        })
    ));
    click(&mut app, &ctx, "Mostrar na tela")?;
    assert!(app.cards.detail.is_none());
    assert!(!app.cards.collection_open);
    assert_eq!(
        app.cards.spotlight.as_ref().map(|spot| spot.id.as_str()),
        Some("passo_scan")
    );
    frame(&mut app, &ctx, vec![]);
    assert!(app.feature_rects.contains_key("passo_scan"));
    if let Some(spot) = app.cards.spotlight.as_mut() {
        spot.started_at = -10.0;
    }
    frame(&mut app, &ctx, vec![]);
    assert!(app.cards.spotlight.is_none());

    // A menu-only card highlights the top-level menu button and uses the menu command art.
    app.open_feature_card("salvar_como", 0.0);
    frame(&mut app, &ctx, vec![]);
    let shapes = frame(&mut app, &ctx, vec![]);
    let texts = all_rendered_texts(&shapes);
    assert!(texts.iter().any(|text| text == "O que acontece"));
    click(&mut app, &ctx, "Mostrar na tela")?;
    assert_eq!(
        app.cards.spotlight.as_ref().map(|spot| spot.id.as_str()),
        Some("salvar_como")
    );
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(app.feature_rects.contains_key("Arquivo"));
    assert!(has_text(&shapes, "Salvar projeto como"));

    // The inline help command (not in the palette command list) also has art and a spotlight.
    app.cards.spotlight = None;
    app.open_feature_card("paleta_comandos", 0.0);
    frame(&mut app, &ctx, vec![]);
    click(&mut app, &ctx, "Mostrar na tela")?;
    assert_eq!(
        app.cards.spotlight.as_ref().map(|spot| spot.id.as_str()),
        Some("paleta_comandos")
    );
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(app.feature_rects.contains_key("Ajuda"));
    assert!(has_text(
        &shapes,
        "Menu Ajuda · Paleta de comandos… · Ctrl+K"
    ));
    Ok(())
}

#[test]
fn properties_command_keeps_the_text_tab() -> TestResult {
    let mut app = Workbench::from_lesson("tank")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    app.page = Page::Text;
    app.source = "BROKEN((((".into();
    app.execute_command(
        &ctx,
        palette::CommandAction::Edit(palette::EditCmd::Properties),
    );
    assert!(app.page == Page::Text);
    assert_eq!(app.source, "BROKEN((((");
    assert!(app.is_pane_active(Pane::Properties));

    Ok(())
}

#[test]
fn status_bar_warns_about_active_forces() -> TestResult {
    let mut app = Workbench::from_lesson("tank")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    assert_eq!(app.forced_count(), 0);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(!has_text(&shapes, "Force ativo"));
    let start = *app.sim.links.get("start").ok_or("missing start link")?;
    app.force(start, Some(Value::Bool(true)));
    assert_eq!(app.forced_count(), 1);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Force ativo (1)"));
    // A click on the warning opens the global force table.
    let pos = text_center(&shapes, "Force ativo (1)").ok_or("missing warning")?;
    app.hide_panel(Pane::Forces);
    click_at(&mut app, &ctx, pos);
    assert!(app.is_pane_active(Pane::Forces));
    Ok(())
}

#[test]
fn watch_table_shows_physical_effective_force_and_clears_all() -> TestResult {
    let mut app = Workbench::from_lesson("motor")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    app.reveal(Pane::Watch);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let collect = |shapes: &[egui::epaint::ClippedShape]| -> Vec<(String, egui::Rect)> {
        fn walk(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::Shape::Text(text) => {
                    out.push((text.galley.text().to_owned(), text.visual_bounding_rect()))
                }
                egui::Shape::Vec(list) => {
                    for inner in list {
                        walk(inner, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for clipped in shapes {
            walk(&clipped.shape, &mut out);
        }
        out
    };
    let shapes = frame(&mut app, &ctx, vec![]);
    for header in [
        "Símbolo",
        "Endereço",
        "Tipo",
        "Físico",
        "Efetivo",
        "Force",
        "Gráfico",
    ] {
        assert!(has_text(&shapes, header), "missing header {header}");
    }
    assert!(has_text(&shapes, "Limpar todos"));

    // Pick the lowest input address so its row is visible at the top of the table without scrolling.
    let (tag_name, address) = app
        .sim
        .tags
        .iter()
        .filter_map(|(name, raw)| {
            let parsed = app.sim.profile.address(raw).ok()?;
            (parsed.area == Area::Input
                && parsed.area.kind() == DataType::Bool
                && app.sim.plc.memory.field(parsed).ok() == Some(Value::Bool(false)))
            .then(|| (name.clone(), parsed))
        })
        .min_by_key(|(_, address)| *address)
        .ok_or("missing digital input tag")?;
    app.observe_tag(&tag_name)?;
    let symbol = app.watch_symbol(address);
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    assert_eq!(app.sim.plc.memory.physical(address)?, Value::Bool(false));
    assert_eq!(app.sim.plc.memory.effective(address)?, Value::Bool(false));
    assert!(app.sim.active_forces().is_empty());
    assert_eq!(app.forced_count(), 0);

    // Row text helper: every text shape on the same visual line as the watch-table symbol.
    let address_text = app.sim.profile.format(address);
    let row = |shapes: &[egui::epaint::ClippedShape]| -> Option<Vec<String>> {
        let all = collect(shapes);
        for (text, rect) in &all {
            if text != &symbol || rect.left() > 100.0 {
                continue;
            }
            let band: Vec<String> = all
                .iter()
                .filter(|(_, other)| {
                    other.left() < 900.0 && (other.center().y - rect.center().y).abs() < 14.0
                })
                .map(|(text, _)| text.clone())
                .collect();
            if band.iter().any(|item| item == &address_text)
                && band.iter().any(|item| item == "BOOL")
            {
                return Some(band);
            }
        }
        None
    };
    let shapes = frame(&mut app, &ctx, vec![]);
    let before = row(&shapes).ok_or("missing watch row")?;
    let count = |items: &[String], needle: &str| {
        items.iter().filter(|item| item.as_str() == needle).count()
    };
    assert_eq!(
        count(&before, "0"),
        3,
        "physical, effective and 0 button: {before:?}"
    );
    assert_eq!(
        count(&before, "1"),
        1,
        "only the 1 button before forcing: {before:?}"
    );
    assert_eq!(count(&before, "—"), 1, "no active force yet: {before:?}");

    app.force(address, Some(Value::Bool(true)));
    assert_eq!(app.forced_count(), 1);
    assert_eq!(app.sim.plc.memory.physical(address)?, Value::Bool(false));
    assert_eq!(app.sim.plc.memory.effective(address)?, Value::Bool(true));
    assert_eq!(app.sim.plc.memory.forced(address), Some(Value::Bool(true)));
    assert_eq!(app.sim.active_forces(), vec![(address, Value::Bool(true))]);
    let shapes = frame(&mut app, &ctx, vec![]);
    let forced_row = row(&shapes).ok_or("missing forced watch row")?;
    assert_eq!(
        count(&forced_row, "1"),
        3,
        "effective, Force and 1 button: {forced_row:?}"
    );
    assert_eq!(
        count(&forced_row, "0"),
        2,
        "physical and 0 button: {forced_row:?}"
    );
    assert_eq!(
        count(&forced_row, "—"),
        0,
        "force column shows the forced value: {forced_row:?}"
    );
    assert!(forced_row.iter().any(|text| text == "Liberar"));

    // A second forced I/O address proves "Limpar todos" releases every active force.
    let second = app
        .sim
        .profile
        .memory
        .addresses()
        .find(|&a| {
            a != address
                && (a.area == Area::Input || a.area == Area::Output)
                && a.area.kind() == DataType::Bool
        })
        .ok_or("missing second digital I/O address")?;
    app.force(second, Some(Value::Bool(true)));
    assert_eq!(app.forced_count(), 2);
    let shapes = frame(&mut app, &ctx, vec![]);
    let pos = text_center(&shapes, "Limpar todos").ok_or("missing Limpar todos button")?;
    click_at(&mut app, &ctx, pos);
    assert_eq!(app.forced_count(), 0);
    assert_eq!(app.sim.plc.memory.forced(address), None);
    assert_eq!(app.sim.plc.memory.forced(second), None);
    assert!(app.sim.active_forces().is_empty());
    assert_eq!(app.sim.plc.memory.physical(address)?, Value::Bool(false));
    assert_eq!(app.sim.plc.memory.effective(address)?, Value::Bool(false));
    Ok(())
}

#[test]
fn global_force_table_lists_enables_disables_reason_time_and_clears() -> TestResult {
    let mut app = Workbench::from_lesson("motor")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    app.reveal(Pane::Forces);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let shapes = frame(&mut app, &ctx, vec![]);
    for needle in [
        "Tabela global de forçamentos",
        "Nenhum forçamento na tabela",
        "0 ativo(s) · 0 desativado(s)",
    ] {
        assert!(has_text(&shapes, needle), "missing {needle}");
    }
    let input = Address::new(Area::Input, 0);
    let output = Address::new(Area::Output, 0);
    app.force_reason = "Sensor travado".into();
    app.force(input, Some(Value::Bool(true)));
    app.force_reason.clear();
    app.force(output, Some(Value::Bool(false)));
    assert_eq!(app.forced_count(), 2);
    assert_eq!(app.sim.force_table_len(), 2);
    let shapes = frame(&mut app, &ctx, vec![]);
    for needle in [
        "Ativo",
        "Símbolo",
        "Endereço",
        "Tipo",
        "Valor",
        "Tempo",
        "Motivo",
        "2 ativo(s) · 0 desativado(s)",
        "Sensor travado",
        "Manual",
        "Sim",
        "Liberar",
    ] {
        assert!(has_text(&shapes, needle), "missing {needle}");
    }

    // Per-row enable checkbox: clicking the first "Sim" suspends just that row.
    let pos = text_center(&shapes, "Sim").ok_or("missing enabled row")?;
    click_at(&mut app, &ctx, pos);
    assert_eq!(app.forced_count(), 1);
    assert_eq!(app.sim.force_table_len(), 2);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "1 ativo(s) · 1 desativado(s)"));
    assert!(has_text(&shapes, "Não"));
    // Re-enable the disabled row through its checkbox.
    let pos = text_center(&shapes, "Não").ok_or("missing disabled row")?;
    click_at(&mut app, &ctx, pos);
    assert_eq!(app.forced_count(), 2);

    // Disable all and enable all keep the rows in the table.
    let shapes = frame(&mut app, &ctx, vec![]);
    let pos = text_center(&shapes, "Desativar todos").ok_or("missing disable all")?;
    click_at(&mut app, &ctx, pos);
    assert_eq!(app.forced_count(), 0);
    assert_eq!(app.sim.force_table_len(), 2);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "0 ativo(s) · 2 desativado(s)"));
    let pos = text_center(&shapes, "Ativar todos").ok_or("missing enable all")?;
    click_at(&mut app, &ctx, pos);
    assert_eq!(app.forced_count(), 2);

    // Editing the reason updates the consolidated view.
    app.set_force_reason(input, "Cabo solto".into());
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Cabo solto"));

    // Releasing a row removes only that point; Limpar todos clears the rest.
    app.force(output, None);
    assert_eq!(app.sim.force_table_len(), 1);
    let shapes = frame(&mut app, &ctx, vec![]);
    let pos = text_center(&shapes, "Limpar todos").ok_or("missing clear all")?;
    click_at(&mut app, &ctx, pos);
    assert_eq!(app.sim.force_table_len(), 0);
    assert_eq!(app.forced_count(), 0);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Nenhum forçamento na tabela"));
    Ok(())
}

#[test]
fn recipe_window_creates_applies_and_removes_recipes() -> TestResult {
    let mut project = LESSONS
        .iter()
        .find(|lesson| lesson.id == "motor")
        .ok_or("missing motor lesson")?
        .project()?;
    project.tags.insert("SETPOINT".into(), "MW0".into());
    project.upsert_recipe(
        clp_scenario::Recipe::new("Lote A", "motor")
            .with_description("Padrão")
            .with_parameter("SETPOINT", "40"),
    )?;
    let mut app = Workbench::new(project)?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    app.execute_command(&ctx, palette::CommandAction::OpenRecipes);
    assert!(app.recipe_window.open);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let shapes = frame(&mut app, &ctx, vec![]);
    for needle in [
        "Receitas de parâmetros",
        "Planta ativa: Partida direta (motor)",
        "Lote A · Padrão (1 parâmetro(s))",
        "Salvar receita",
        "Aplicar receita",
    ] {
        assert!(has_text(&shapes, needle), "missing {needle}");
    }

    click(&mut app, &ctx, "Nova receita")?;
    frame(&mut app, &ctx, vec![]);
    click(&mut app, &ctx, "Salvar receita")?;
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Informe o nome da receita"));
    let field = |shapes: &[egui::epaint::ClippedShape], hint: &str| {
        shapes.iter().find_map(|item| match &item.shape {
            egui::Shape::Text(text) if text.galley.text().contains(hint) => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
    };
    let name = field(&shapes, "Ex.: Lote A").ok_or("missing recipe name hint")?;
    click_at(&mut app, &ctx, name);
    frame(&mut app, &ctx, vec![egui::Event::Text("Lote B".into())]);
    let parameters = frame(&mut app, &ctx, vec![]);
    let position = field(&parameters, "SETPOINT = 150").ok_or("missing parameters hint")?;
    click_at(&mut app, &ctx, position);
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::Text("SETPOINT = 60".into())],
    );
    click(&mut app, &ctx, "Salvar receita")?;
    assert_eq!(
        app.editor.project.recipe("Lote B")?.parameters["SETPOINT"],
        "60"
    );
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Receita 'Lote B' salva no projeto."));
    assert!(!has_text(&shapes, "Informe o nome da receita"));

    let previous_setpoint = app
        .editor
        .project
        .tag_meta
        .get("SETPOINT")
        .and_then(|tag| tag.initial.clone());
    click(&mut app, &ctx, "Aplicar receita")?;
    let setpoint = app.editor.project.profile.address("MW0")?;
    assert_eq!(app.sim.plc.memory.read(setpoint)?, Value::Int(60));
    assert_eq!(
        app.editor.project.tag_meta["SETPOINT"].initial.as_deref(),
        Some("60")
    );
    assert!(app.logs.iter().any(|entry| {
        entry
            .text
            .contains("Receita 'Lote B' gravada nas tags do CLP")
    }));
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(
        &shapes,
        "Receita 'Lote B' gravada nas tags do CLP"
    ));
    assert!(has_text(
        &shapes,
        &format!(
            "SETPOINT: {} → 60",
            previous_setpoint.as_deref().unwrap_or("—")
        )
    ));

    // In offline mode the recipe changes only the local project initial values.
    app.execute_command(&ctx, palette::CommandAction::ToggleOnline);
    assert!(!app.online);
    let shapes = frame(&mut app, &ctx, vec![]);
    let pos =
        text_center(&shapes, "Lote A · Padrão (1 parâmetro(s))").ok_or("missing Lote A entry")?;
    click_at(&mut app, &ctx, pos);
    frame(&mut app, &ctx, vec![]);
    click(&mut app, &ctx, "Aplicar receita")?;
    assert_eq!(
        app.editor.project.tag_meta["SETPOINT"].initial.as_deref(),
        Some("40")
    );
    assert_eq!(app.sim.plc.memory.read(setpoint)?, Value::Int(60));
    assert!(app.logs.iter().any(|entry| {
        entry
            .text
            .contains("Modo offline: receita aplicada só ao projeto")
    }));
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(
        &shapes,
        "Receita 'Lote A' aplicada ao projeto local"
    ));
    assert!(has_text(&shapes, "SETPOINT: 60 → 40"));

    click(&mut app, &ctx, "Remover")?;
    assert!(app.editor.project.recipe("Lote A").is_err());
    assert!(app.editor.project.recipe("Lote B").is_ok());
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Lote B (1 parâmetro(s))"));
    assert!(has_text(&shapes, "Receita 'Lote A' removida do projeto."));
    frame(
        &mut app,
        &ctx,
        vec![key_event(Key::Escape, true), key_event(Key::Escape, false)],
    );
    assert!(!app.recipe_window.open);
    Ok(())
}

#[test]
fn recipe_window_scrolls_many_recipes_and_keeps_form_visible() -> TestResult {
    let mut project = LESSONS
        .iter()
        .find(|lesson| lesson.id == "motor")
        .ok_or("missing motor lesson")?
        .project()?;
    project.tags.insert("SETPOINT".into(), "MW0".into());
    for index in 0..20 {
        project.upsert_recipe(
            clp_scenario::Recipe::new(format!("Receita {index:02}"), "motor")
                .with_description("Lote de produção")
                .with_parameter("SETPOINT", "40"),
        )?;
    }
    let mut app = Workbench::new(project)?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    app.execute_command(&ctx, palette::CommandAction::OpenRecipes);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let shapes = frame(&mut app, &ctx, vec![]);
    for needle in [
        "Receitas de parâmetros",
        "Receitas salvas",
        "Receita 00 · Lote de produção (1 parâmetro(s))",
        "Parâmetros (uma tag por linha: TAG = valor)",
        "Salvar receita",
        "Aplicar receita",
    ] {
        assert!(has_text(&shapes, needle), "missing {needle}");
    }
    assert!(app.recipe_window.open);
    Ok(())
}

#[test]
fn recipe_window_explains_missing_active_scenario() -> TestResult {
    let mut app = Workbench::from_lesson("motor")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    app.editor.project.scenarios.clear();
    app.execute_command(&ctx, palette::CommandAction::OpenRecipes);
    assert!(app.recipe_window.open);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let shapes = frame(&mut app, &ctx, vec![]);
    for needle in [
        "Receitas de parâmetros",
        "Nenhum cenário ativo: abra um projeto com planta para usar receitas.",
        "Nenhuma receita salva para esta planta. Use Nova receita para criar.",
        "Salvar receita",
    ] {
        assert!(has_text(&shapes, needle), "missing {needle}");
    }
    Ok(())
}

#[test]
fn online_offline_window_compares_downloads_and_uploads_project() -> TestResult {
    let mut app = Workbench::from_lesson("motor")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    assert!(app.online);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Online"));

    // The status badge opens the comparison window.
    let pos = text_center(&shapes, "Online").ok_or("missing online badge")?;
    click_at(&mut app, &ctx, pos);
    assert!(app.online_window);
    let shapes = frame(&mut app, &ctx, vec![]);
    for needle in [
        "Online/offline e comparação",
        "Estado: Online",
        "Projeto idêntico ao do CLP",
        "Baixar para o CLP",
        "Carregar do CLP",
    ] {
        assert!(has_text(&shapes, needle), "missing {needle}");
    }

    // Switch offline from the window: edits stay in the editor and the machine keeps running.
    let pos = text_center(&shapes, "Ficar offline").ok_or("missing offline button")?;
    click_at(&mut app, &ctx, pos);
    assert!(!app.online);
    let machine_program = app.sim.machine_project().program.clone();
    let before_rev = app.editor.revision;
    app.editor.change(|p, _| {
        p.program.rungs.clear();
    });
    assert_eq!(app.editor.revision, before_rev + 1);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert_eq!(app.sim.machine_project().program, machine_program);
    assert_eq!(app.sim.plc.mode(), Mode::Run);
    assert!(app.dirty());
    for needle in [
        "Estado: Offline",
        "2 alterações em relação ao CLP",
        "Rede 1 removida",
        "Rede 2 removida",
    ] {
        assert!(has_text(&shapes, needle), "missing {needle}");
    }

    // Download is disabled while the PLC is in RUN.
    let pos = text_center(&shapes, "Baixar para o CLP").ok_or("missing download button")?;
    click_at(&mut app, &ctx, pos);
    assert_eq!(app.sim.machine_project().program, machine_program);
    assert_eq!(app.sim.plc.mode(), Mode::Run);
    assert_ne!(app.compiled, Some(app.editor.revision));

    // In STOP the download replaces the machine project and resets the run.
    app.execute_command(&ctx, palette::CommandAction::Stop);
    assert_eq!(app.sim.plc.mode(), Mode::Stop);
    let shapes = frame(&mut app, &ctx, vec![]);
    let pos = text_center(&shapes, "Baixar para o CLP").ok_or("missing download button")?;
    click_at(&mut app, &ctx, pos);
    assert_eq!(app.compiled, Some(app.editor.revision));
    assert!(app.sim.machine_project().program.rungs.is_empty());
    assert_eq!(app.sim.plc.clock.scans, 0);
    assert!(
        app.logs
            .iter()
            .any(|entry| entry.text.contains("Projeto baixado para o CLP"))
    );
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Projeto idêntico ao do CLP"));

    // Offline edits differ again; upload replaces only the editor, without touching the PLC.
    app.editor.add_rung();
    assert_ne!(app.compiled, Some(app.editor.revision));
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Rede 1 adicionada"));
    let scans_before = app.sim.plc.clock.scans;
    let mode_before = app.sim.plc.mode();
    let pos = text_center(&shapes, "Carregar do CLP").ok_or("missing upload button")?;
    click_at(&mut app, &ctx, pos);
    assert!(app.editor.project.program.rungs.is_empty());
    assert!(app.dirty());
    assert_eq!(app.compiled, Some(app.editor.revision));
    assert_eq!(app.sim.plc.clock.scans, scans_before);
    assert_eq!(app.sim.plc.mode(), mode_before);
    assert!(
        app.logs
            .iter()
            .any(|entry| entry.text.contains("Projeto do CLP carregado no editor"))
    );
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Projeto idêntico ao do CLP"));
    assert!(has_text(&shapes, "Estado: Offline"));

    // Back online and close the window with Escape.
    app.execute_command(&ctx, palette::CommandAction::ToggleOnline);
    assert!(app.online);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Estado: Online"));
    frame(
        &mut app,
        &ctx,
        vec![key_event(Key::Escape, true), key_event(Key::Escape, false)],
    );
    assert!(!app.online_window);
    Ok(())
}

#[test]
fn scenario_ack_event_logs_alarm_name_once() -> TestResult {
    let project = LESSONS
        .iter()
        .find(|lesson| lesson.id == "alarmes")
        .ok_or("missing alarmes lesson")?
        .project()?;
    let mut app = Workbench::new(project)?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    app.play_lesson();
    for _ in 0..200 {
        app.scan(false);
    }
    let texts: Vec<_> = app.logs.iter().map(|entry| entry.text.as_str()).collect();
    assert_eq!(
        app.logs
            .iter()
            .filter(|entry| entry.text == "alarme 'Sobrecarga' reconhecido")
            .count(),
        1,
        "{texts:?}"
    );
    assert!(
        !texts
            .iter()
            .any(|text| text.contains("Sobrecarga · alarme 'Sobrecarga'")),
        "{texts:?}"
    );
    assert!(
        texts.contains(&"todos os alarmes reconhecidos"),
        "{texts:?}"
    );
    Ok(())
}

#[test]
fn alarms_panel_acknowledges_and_edits_alarm_list() -> TestResult {
    let mut project = Project::free("Alarmes", "siemens")?;
    project.tags.insert("FALHA".into(), "M20.0".into());
    project.alarms.push(AlarmConfig {
        name: "Sobrecarga".into(),
        message: "Motor em sobrecarga".into(),
        priority: AlarmPriority::High,
        tag: "FALHA".into(),
    });
    let mut app = Workbench::new(project)?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    app.reveal(Pane::Alarms);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let shapes = frame(&mut app, &ctx, vec![]);
    for needle in [
        "Alarmes",
        "Sobrecarga",
        "Motor em sobrecarga",
        "Normal",
        "Configurar alarmes…",
        "Sem eventos de alarme nesta sessão.",
    ] {
        assert!(has_text(&shapes, needle), "missing {needle}");
    }

    // A true condition activates the alarm on the next scan; the panel exposes acknowledgment.
    let addr = app.sim.profile.address("M20.0")?;
    app.sim.mode(Mode::Run)?;
    app.sim.plc.memory.write(addr, Value::Bool(true))?;
    app.sim.tick(false)?;
    let shapes = frame(&mut app, &ctx, vec![]);
    for needle in [
        "1 ativo(s) · 1 não reconhecido(s)",
        "Prioridade máxima: Alta",
        "Ativo",
        "Reconhecer",
        "Ativado em ",
        "Tag FALHA",
        "Ativado · Alta — Sobrecarga: Motor em sobrecarga",
    ] {
        assert!(has_text(&shapes, needle), "missing {needle}");
    }
    let pos = text_center(&shapes, "Reconhecer").ok_or("missing acknowledge button")?;
    click_at(&mut app, &ctx, pos);
    let shapes = frame(&mut app, &ctx, vec![]);
    for needle in [
        "1 ativo(s) · 0 não reconhecido(s)",
        "Ativo · reconhecido",
        "reconhecido em ",
        "Reconhecido · Alta — Sobrecarga: Motor em sobrecarga",
    ] {
        assert!(has_text(&shapes, needle), "missing {needle}");
    }
    assert!(
        app.logs
            .iter()
            .any(|entry| entry.text.contains("Alarme 'Sobrecarga' reconhecido"))
    );

    // When the condition clears the acknowledged alarm returns to normal and logs it.
    app.sim.plc.memory.write(addr, Value::Bool(false))?;
    app.sim.tick(false)?;
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Normal"));
    assert!(has_text(
        &shapes,
        "Normalizado · Alta — Sobrecarga: Motor em sobrecarga"
    ));

    // The list editor adds a row and applies a valid new alarm to the project.
    let pos = text_center(&shapes, "Configurar alarmes…").ok_or("missing configure button")?;
    click_at(&mut app, &ctx, pos);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Lista de alarmes"));
    assert!(has_text(&shapes, "Aplicar lista"));
    let pos = text_center(&shapes, "Adicionar alarme").ok_or("missing add button")?;
    click_at(&mut app, &ctx, pos);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert_eq!(app.alarms_edit.len(), 2);
    assert!(has_text(&shapes, "Alarme 2"));
    app.alarms_edit[1] = AlarmConfig {
        name: "Porta".into(),
        message: "Porta aberta".into(),
        priority: AlarmPriority::Critical,
        tag: "FALHA".into(),
    };

    // A rejected list keeps the editor open and shows the validation error in the window.
    app.alarms_edit[1].tag = "NAO_EXISTE".into();
    let shapes = frame(&mut app, &ctx, vec![]);
    let pos = text_center(&shapes, "Aplicar lista").ok_or("missing apply button")?;
    click_at(&mut app, &ctx, pos);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(app.alarms_edit_open);
    assert_eq!(app.editor.project.alarms.len(), 1);
    assert!(app.alarms_edit_error.is_some());
    assert!(
        has_text(&shapes, "inválida"),
        "missing inline validation error"
    );
    assert!(
        app.logs
            .iter()
            .any(|entry| entry.warning && entry.text.contains("inválida")),
        "validation error should be logged"
    );

    app.alarms_edit[1].tag = "FALHA".into();
    let shapes = frame(&mut app, &ctx, vec![]);
    let pos = text_center(&shapes, "Aplicar lista").ok_or("missing apply button")?;
    click_at(&mut app, &ctx, pos);
    assert_eq!(app.editor.project.alarms.len(), 2);
    assert_eq!(app.editor.project.alarms[1].name, "Porta");
    assert!(!app.alarms_edit_open);
    assert!(app.alarms_edit_error.is_none());
    assert!(
        app.logs
            .iter()
            .any(|entry| entry.text.contains("Lista de alarmes atualizada"))
    );

    // Applying in online STOP mode rebuilds the PLC simulation with the new alarm list.
    app.execute_command(&ctx, palette::CommandAction::Validate);
    app.reveal(Pane::Alarms);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Porta"));
    assert_eq!(app.sim.alarms().len(), 2);
    Ok(())
}

#[test]
fn alarms_panel_acknowledges_all_clears_history_and_closes_editor_on_download() -> TestResult {
    let mut project = Project::free("Alarmes em lote", "siemens")?;
    project.tags.insert("FALHA".into(), "M20.0".into());
    project.tags.insert("PORTA".into(), "M20.1".into());
    for (name, message, priority, tag) in [
        (
            "Sobrecarga",
            "Motor em sobrecarga",
            AlarmPriority::High,
            "FALHA",
        ),
        (
            "Porta aberta",
            "Proteção da porta",
            AlarmPriority::Critical,
            "PORTA",
        ),
    ] {
        project.alarms.push(AlarmConfig {
            name: name.into(),
            message: message.into(),
            priority,
            tag: tag.into(),
        });
    }
    let mut app = Workbench::new(project)?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    app.reveal(Pane::Alarms);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Configurar alarmes…"));
    assert!(has_text(&shapes, "Sem eventos de alarme nesta sessão."));

    let first = app.sim.profile.address("M20.0")?;
    let second = app.sim.profile.address("M20.1")?;
    app.sim.mode(Mode::Run)?;
    app.sim.plc.memory.write(first, Value::Bool(true))?;
    app.sim.plc.memory.write(second, Value::Bool(true))?;
    app.sim.tick(false)?;
    let shapes = frame(&mut app, &ctx, vec![]);
    for needle in [
        "2 ativo(s) · 2 não reconhecido(s)",
        "Prioridade máxima: Crítica",
        "Ativado em ",
    ] {
        assert!(has_text(&shapes, needle), "missing {needle}");
    }
    let pos = text_center(&shapes, "Reconhecer todos").ok_or("missing acknowledge all button")?;
    click_at(&mut app, &ctx, pos);
    let shapes = frame(&mut app, &ctx, vec![]);
    for needle in [
        "2 ativo(s) · 0 não reconhecido(s)",
        "Ativo · reconhecido",
        "reconhecido em ",
    ] {
        assert!(has_text(&shapes, needle), "missing {needle}");
    }
    assert!(
        app.logs
            .iter()
            .any(|entry| entry.text.contains("2 alarme(s) reconhecido(s)"))
    );
    assert_eq!(app.sim.alarm_snapshot().rows.len(), 2);
    assert_eq!(app.sim.alarm_snapshot().history.len(), 4);

    // Clearing the history keeps the alarm states and empties only the event list.
    let pos = text_center(&shapes, "Limpar histórico").ok_or("missing clear history button")?;
    click_at(&mut app, &ctx, pos);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert_eq!(app.sim.alarm_snapshot().history.len(), 0);
    assert_eq!(app.sim.alarm_snapshot().active_count(), 2);
    assert!(has_text(&shapes, "0 evento(s)"));
    assert!(has_text(&shapes, "Sem eventos de alarme nesta sessão."));
    assert!(
        app.logs
            .iter()
            .any(|entry| entry.text.contains("Histórico de alarmes limpo"))
    );

    // Downloading the project closes the alarm-list editor and discards unsaved edits.
    let pos = text_center(&shapes, "Configurar alarmes…").ok_or("missing configure button")?;
    click_at(&mut app, &ctx, pos);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Lista de alarmes"));
    app.alarms_edit.clear();
    app.sim.mode(Mode::Stop)?;
    app.download_to_plc();
    assert!(!app.alarms_edit_open);
    assert!(app.alarms_edit_error.is_none());
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(!has_text(&shapes, "Lista de alarmes"));
    Ok(())
}

#[test]
fn status_bar_shows_real_scan_metrics() -> TestResult {
    let mut app = Workbench::from_lesson("tank")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    // A controllable wall clock keeps the displayed metrics deterministic.
    let step = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(120));
    let current = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let step_for_clock = step.clone();
    app.sim.plc.set_wall_clock(Some(Box::new(move || {
        current.fetch_add(
            step_for_clock.load(std::sync::atomic::Ordering::SeqCst),
            std::sync::atomic::Ordering::SeqCst,
        )
    })));
    app.sim.plc.reset_metrics();
    app.scan(false);
    assert_eq!(
        app.sim.metrics(),
        clp_core::ScanMetrics {
            last_scan_us: 120,
            max_scan_us: 120,
            jitter_us: 0,
            overrun_count: 0,
        }
    );
    let period_ms = app.sim.plc.timing.period_ms;
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Atual: 120 µs"));
    assert!(has_text(&shapes, "Máx: 120 µs"));
    assert!(has_text(&shapes, "Jitter: 0 µs"));
    assert!(
        has_text(&shapes, &format!("Ciclo: {period_ms} ms")),
        "missing cycle: {:?}",
        app.sim.plc.timing.period_ms
    );
    assert!(has_text(&shapes, "Estouros: 0"));

    // A scan longer than the configured cycle counts as an overrun and updates current, max and jitter.
    let long = period_ms * 1_000 + 5_000;
    step.store(long, std::sync::atomic::Ordering::SeqCst);
    app.scan(false);
    assert_eq!(
        app.sim.metrics(),
        clp_core::ScanMetrics {
            last_scan_us: long,
            max_scan_us: long,
            jitter_us: long - 120,
            overrun_count: 1,
        }
    );
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, &format!("Atual: {long} µs")));
    assert!(has_text(&shapes, &format!("Máx: {long} µs")));
    assert!(has_text(&shapes, &format!("Jitter: {} µs", long - 120)));
    assert!(has_text(&shapes, "Estouros: 1"));

    // Without a wall clock the bar says so instead of pretending the scan took zero microseconds.
    app.sim.plc.set_wall_clock(None);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Atual: —"));
    assert!(has_text(&shapes, "Estouros: —"));
    Ok(())
}

#[test]
fn terminals_panel_shows_bornes_contacts_and_faults() -> TestResult {
    let mut app = Workbench::from_lesson("bornes_emergencia")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    assert!(!app.is_pane_visible(Pane::Terminals));
    app.reveal(Pane::Terminals);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let shapes = frame(&mut app, &ctx, vec![]);
    for text in [
        "Bornes 24 V",
        "Barramento +24 V",
        "Retorno 0 V",
        "Entradas (",
        "Saídas (",
        "Falha do borne",
        "Emergência",
        "Botoeira pulsante",
    ] {
        assert!(has_text(&shapes, text), "missing {text}");
    }
    let state = app.sim.plant.terminal_state();
    let estop = state.terminal("estop").ok_or("missing estop terminal")?;
    assert_eq!(estop.contact, ContactForm::NormallyClosed);
    assert_eq!(estop.voltage, 24.0);
    assert!(estop.energized);
    let start_addr = *app.sim.links.get("start").ok_or("missing start link")?;
    let start_addr_text = app.sim.profile.format(start_addr);
    assert!(
        has_text(&shapes, &start_addr_text),
        "missing address {start_addr_text}"
    );

    // The first entry is `start` (NA); clicking its NF button changes the physical contact.
    let start_contact = |app: &Workbench| {
        app.sim
            .plant
            .terminal_state()
            .terminal("start")
            .map(|t| t.contact)
    };
    assert_eq!(start_contact(&app), Some(ContactForm::NormallyOpen));
    click(&mut app, &ctx, "NF")?;
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    assert_eq!(start_contact(&app), Some(ContactForm::NormallyClosed));
    // The NF contact now rests closed and energizes the terminal at 24 V; pressing it opens.
    let state = app.sim.plant.terminal_state();
    let start = state.terminal("start").ok_or("missing start terminal")?;
    assert_eq!(start.voltage, 24.0);
    assert!(start.energized && start.contact_closed);
    app.control("start", Value::Bool(true));
    let state = app.sim.plant.terminal_state();
    let start = state.terminal("start").ok_or("missing start terminal")?;
    assert_eq!(start.voltage, 0.0);
    assert!(!start.energized && !start.contact_closed);
    app.control("start", Value::Bool(false));

    // The first fault combo belongs to the same card; picking Fio rompido injects the terminal fault.
    click(&mut app, &ctx, "Normal")?;
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    click(&mut app, &ctx, "Fio rompido")?;
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    let start = app
        .sim
        .plant
        .terminal_state()
        .terminal("start")
        .cloned()
        .ok_or("missing start terminal")?;
    assert_eq!(start.fault, Some(Fault::BrokenWire));
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Fio rompido"));

    app.inject_terminal_fault("start", clp_plant::TerminalFault::Normal);
    assert_eq!(
        app.sim
            .plant
            .terminal_state()
            .terminal("start")
            .and_then(|t| t.fault),
        None
    );

    // During a fault hunt the panel must not reveal the hidden fault.
    app.start_fault_hunt(7);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Modo caça-falhas ativo"));
    assert!(!has_text(&shapes, "Falha do borne"));
    Ok(())
}

#[test]
fn palette_runs_the_new_menu_commands() -> TestResult {
    let mut app = Workbench::from_lesson("tank")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    let all = palette::all_commands();
    // Every command of the menus is also reachable from Ctrl+K.
    for needle in [
        "Tema",
        "Passo",
        "Breakpoint",
        "Fases",
        "Fiação",
        "Validar",
        "Nova rede",
    ] {
        assert!(
            !palette::filter_commands(&all, needle).is_empty(),
            "palette lost '{needle}'"
        );
    }
    assert!(
        palette::filter_commands(&all, "aba Símbolos").is_empty(),
        "the Símbolos tab no longer exists"
    );
    app.execute_command(&ctx, palette::CommandAction::Wiring);
    assert!(app.wiring_open);
    app.execute_command(&ctx, palette::CommandAction::TogglePhases);
    assert!(app.slow_scan);
    app.execute_command(&ctx, palette::CommandAction::TogglePhases);
    assert!(!app.slow_scan);
    app.execute_command(
        &ctx,
        palette::CommandAction::SetTheme(crate::style::AppTheme::Dark),
    );
    assert_eq!(app.theme, crate::style::AppTheme::Dark);
    Ok(())
}

#[test]
fn wiring_window_opens_and_closes_with_escape() -> TestResult {
    let mut app = Workbench::from_lesson("tank")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    app.execute_command(&ctx, palette::CommandAction::Wiring);
    frame(&mut app, &ctx, vec![]);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Fiação da planta"));
    frame(
        &mut app,
        &ctx,
        vec![key_event(Key::Escape, true), key_event(Key::Escape, false)],
    );
    assert!(!app.wiring_open);
    Ok(())
}

#[test]
fn lesson_wiring_apply_moves_signal_tag_and_undoes_both_in_one_step() -> TestResult {
    let mut app = Workbench::from_lesson("motor")?;
    let before = app.editor.revision;
    app.wiring_edit.insert("start".into(), "I0.5".into());
    app.apply_wiring_edit();
    assert_eq!(
        app.editor.project.wiring.get("start").map(String::as_str),
        Some("I0.5")
    );
    assert_eq!(
        app.editor.project.tags.get("START").map(String::as_str),
        Some("I0.5")
    );
    assert_eq!(
        app.wiring_edit.get("start").map(String::as_str),
        Some("I0.5")
    );
    assert_eq!(app.editor.revision, before + 1);
    let sim = Simulation::new(&app.editor.project)?;
    assert_eq!(
        sim.links.get("start"),
        Some(&app.editor.project.profile.address("I0.5")?)
    );

    app.edit_history(true);
    assert_eq!(
        app.editor.project.wiring.get("start").map(String::as_str),
        Some("I0.0")
    );
    assert_eq!(
        app.editor.project.tags.get("START").map(String::as_str),
        Some("I0.0")
    );
    assert_eq!(
        app.wiring_edit.get("start").map(String::as_str),
        Some("I0.0")
    );
    assert_eq!(app.editor.revision, before);

    app.edit_history(false);
    assert_eq!(
        app.editor.project.wiring.get("start").map(String::as_str),
        Some("I0.5")
    );
    assert_eq!(
        app.editor.project.tags.get("START").map(String::as_str),
        Some("I0.5")
    );
    assert_eq!(
        app.wiring_edit.get("start").map(String::as_str),
        Some("I0.5")
    );
    Ok(())
}

#[test]
fn gui_tag_forms_and_suggestions_respect_installed_hardware() -> TestResult {
    let mut project = Project::free("Rack nas tags", "siemens")?;
    project.set_hardware(
        HardwareConfig::new()
            .with_module(HardwareModule::new(1, "di8"))
            .with_module(HardwareModule::new(2, "do4")),
    )?;
    let mut app = Workbench::new(project)?;
    let before = app.editor.project.clone();
    let revision = app.editor.revision;

    // Tag creation and editing refuse I/O addresses beyond the installed channels.
    for (name, token) in [("AUX_IN", "I1.0"), ("AUX_OUT", "Q0.4")] {
        let error = app
            .upsert_tag(name, token, "", "")
            .err()
            .ok_or_else(|| format!("{name} em {token} deveria ser recusada"))?;
        assert!(
            error.contains("configuração de hardware"),
            "{name} em {token}: {error}"
        );
        assert_eq!(app.editor.project, before);
        assert_eq!(app.editor.revision, revision);
    }

    // Editing an existing tag to an out-of-rack address is refused without changes.
    app.upsert_tag("FALHA", "I0.0", "", "")?;
    let before_edit = app.editor.project.clone();
    let revision_edit = app.editor.revision;
    let error = app
        .upsert_tag("FALHA", "I2.0", "", "")
        .err()
        .ok_or("editar tag para fora do rack deveria falhar")?;
    assert!(error.contains("configuração de hardware"), "{error}");
    assert_eq!(app.editor.project, before_edit);
    assert_eq!(app.editor.revision, revision_edit);

    // Suggestions stay inside the installed capacities.
    let empty = BTreeSet::new();
    let rack = Project::free("Sugestões", "siemens")?;
    let co_only = {
        let mut p = rack.clone();
        p.set_hardware(HardwareConfig::new().with_module(HardwareModule::new(1, "do4")))?;
        p
    };
    assert_eq!(
        inspector::suggest_next_free_address_project(&co_only, "COIL", &empty),
        "Q0.0"
    );
    let full_outputs: BTreeSet<Address> = (0..4)
        .map(|index| Address::new(Area::Output, index))
        .collect();
    assert_eq!(
        inspector::suggest_next_free_address_project(&co_only, "COIL", &full_outputs),
        "M0.0"
    );
    let inputs_only = {
        let mut p = rack;
        p.set_hardware(HardwareConfig::new().with_module(HardwareModule::new(1, "di8")))?;
        p
    };
    assert_eq!(
        inspector::suggest_next_free_address_project(&inputs_only, "COIL", &empty),
        "M0.0"
    );
    Ok(())
}

#[test]
fn lesson_wiring_apply_rejects_addresses_outside_installed_hardware() -> TestResult {
    let lesson = LESSONS
        .iter()
        .find(|lesson| lesson.id == "motor")
        .ok_or("missing motor lesson")?;
    let mut project = lesson.project()?;
    project.set_hardware(
        HardwareConfig::new()
            .with_module(HardwareModule::new(1, "di8"))
            .with_module(HardwareModule::new(2, "do4")),
    )?;
    let mut app = Workbench::new(project)?;
    let before = app.editor.project.clone();
    let revision = app.editor.revision;
    app.wiring_edit.insert("start".into(), "I1.0".into());
    app.apply_wiring_edit();
    assert_eq!(app.editor.project, before);
    assert_eq!(app.editor.revision, revision);
    assert_eq!(
        app.wiring_edit.get("start").map(String::as_str),
        Some("I1.0")
    );
    assert!(
        app.logs.iter().any(|entry| entry.warning
            && entry.text.contains("configuração de hardware")
            && entry.text.contains("I1.0")),
        "missing hardware warning in the log"
    );
    Ok(())
}

#[test]
fn lesson_wiring_apply_logs_conflict_without_changing_project() -> TestResult {
    let mut app = Workbench::from_lesson("motor")?;
    app.editor.change(|project, _| {
        project.tags.insert("SPARE".into(), "I0.5".into());
    });
    let before = app.editor.project.clone();
    let revision = app.editor.revision;
    app.wiring_edit.insert("start".into(), "I0.5".into());
    app.apply_wiring_edit();
    assert_eq!(app.editor.project, before);
    assert_eq!(app.editor.revision, revision);
    assert_eq!(
        app.wiring_edit.get("start").map(String::as_str),
        Some("I0.5")
    );
    assert!(app.logs.iter().any(|entry| entry.warning
        && entry.text.contains("Conflito na fiação")
        && entry.text.contains("SPARE")));
    assert!(
        app.last_notice
            .as_deref()
            .is_some_and(|text| text.contains("SPARE"))
    );
    Ok(())
}

fn all_rendered_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
    shapes
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect()
}

fn click_lowest(app: &mut Workbench, ctx: &Context, title: &str) -> TestResult {
    let pos = frame(app, ctx, vec![])
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Text(text) if text.galley.text() == title => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .max_by(|a, b| a.y.total_cmp(&b.y))
        .ok_or_else(|| format!("Missing widget {title}"))?;
    click_at(app, ctx, pos);
    Ok(())
}

fn click_containing(app: &mut Workbench, ctx: &Context, needle: &str) -> TestResult {
    let pos = frame(app, ctx, vec![])
        .iter()
        .find_map(|item| match &item.shape {
            egui::Shape::Text(text) if text.galley.text().contains(needle) => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .ok_or_else(|| format!("Missing widget containing {needle}"))?;
    click_at(app, ctx, pos);
    Ok(())
}

#[test]
fn cards_library_opens_from_ctrl_k_filters_and_opens_sheet() -> TestResult {
    let mut app = Workbench::from_lesson("motor")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let key = |k, modifiers, pressed| egui::Event::Key {
        key: k,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    };
    frame(
        &mut app,
        &ctx,
        vec![
            key(Key::K, egui::Modifiers::COMMAND, true),
            key(Key::K, egui::Modifiers::COMMAND, false),
        ],
    );
    assert!(app.command_palette);
    frame(&mut app, &ctx, vec![]);
    frame(
        &mut app,
        &ctx,
        vec![
            egui::Event::Text("biblioteca de cartas".into()),
            key(Key::Enter, egui::Modifiers::NONE, true),
            key(Key::Enter, egui::Modifiers::NONE, false),
        ],
    );
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    assert!(app.cards.collection_open);
    assert!(app.cards.detail.is_none());

    let shapes = frame(&mut app, &ctx, vec![]);
    let texts = all_rendered_texts(&shapes);
    assert!(texts.iter().any(|t| t == "Biblioteca de cartas"));
    assert!(
        texts
            .iter()
            .any(|t| t.contains("66 instruções") && t.contains("18 equipamentos"))
    );

    app.cards.query = "temporizador".into();
    let shapes = frame(&mut app, &ctx, vec![]);
    let texts = all_rendered_texts(&shapes);
    assert!(
        texts
            .iter()
            .any(|t| t.contains("Temporizador na energização (TON)"))
    );
    assert!(
        !texts
            .iter()
            .any(|t| t.contains("Contato NA (normalmente aberto)"))
    );
    let total_cards = 66 + 18 + cards_view::feature_cards().len();
    assert!(
        texts
            .iter()
            .any(|t| t.contains(&format!("de {total_cards} cartas")))
    );
    click_containing(&mut app, &ctx, "Temporizador na energização")?;
    assert_eq!(
        app.cards.detail.as_ref().map(|detail| detail.card.clone()),
        Some(cards_view::CardRef::Instruction("TON".into()))
    );
    assert!(
        app.cards.collection_open,
        "collection stays behind the sheet to return to"
    );
    frame(&mut app, &ctx, vec![]);
    frame(
        &mut app,
        &ctx,
        vec![
            key(Key::Escape, egui::Modifiers::NONE, true),
            key(Key::Escape, egui::Modifiers::NONE, false),
        ],
    );
    assert!(app.cards.detail.is_none());
    assert!(app.cards.collection_open);

    app.cards.query.clear();
    app.cards.filter =
        cards_view::CardFilter::Equipment(clp_scenario::equipment::EquipmentCategory::Sensor);
    let shapes = frame(&mut app, &ctx, vec![]);
    let texts = all_rendered_texts(&shapes);
    assert!(
        texts
            .iter()
            .any(|t| t.contains(&format!("6 de {total_cards} cartas")))
    );
    assert!(
        texts
            .iter()
            .any(|t| t.contains("Sensor indutivo (de proximidade)"))
    );
    assert!(
        !texts
            .iter()
            .any(|t| t.contains("Temporizador na energização"))
    );

    app.cards.filter = cards_view::CardFilter::Features;
    let shapes = frame(&mut app, &ctx, vec![]);
    let texts = all_rendered_texts(&shapes);
    assert!(texts.iter().any(|t| t.contains("Novo projeto")));
    assert!(texts.iter().any(|t| t.contains("Salvar projeto")));
    assert!(
        !texts.iter().any(|t| t.contains("em preparação")),
        "feature cards are real content now"
    );

    frame(
        &mut app,
        &ctx,
        vec![
            key(Key::Escape, egui::Modifiers::NONE, true),
            key(Key::Escape, egui::Modifiers::NONE, false),
        ],
    );
    assert!(!app.cards.collection_open);

    // The Aprender menu also opens the collection directly (no placeholder button).
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(
        !all_rendered_texts(&shapes)
            .iter()
            .any(|t| t.contains("em breve"))
    );
    click(&mut app, &ctx, "Aprender")?;
    frame(&mut app, &ctx, vec![]);
    click(&mut app, &ctx, "Coleção de cartas")?;
    assert!(app.cards.collection_open);
    Ok(())
}

#[test]
fn instruction_card_shows_timing_brands_and_experiment_opens_new_project() -> TestResult {
    let mut app = Workbench::from_lesson("motor")?;
    assert_eq!(app.editor.project.scenario()?.profile, "siemens");
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    app.open_instruction_card("TON", 0.0);
    assert_eq!(
        app.cards.detail.as_ref().map(|detail| detail.card.clone()),
        Some(cards_view::CardRef::Instruction("TON".into()))
    );
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    let shapes = frame(&mut app, &ctx, vec![]);
    let texts = all_rendered_texts(&shapes);
    for expected in [
        "Temporizador na energização (TON)",
        "A carta",
        "Em cada marca",
        "Entradas",
        "Saídas",
        "Parâmetros",
        "Experimentar",
    ] {
        assert!(
            texts.iter().any(|text| text == expected),
            "missing card text {expected:?}"
        );
    }

    click(&mut app, &ctx, "Em cada marca")?;
    frame(&mut app, &ctx, vec![]);
    assert_eq!(
        app.cards.detail.as_ref().map(|detail| detail.tab),
        Some(cards_view::DetailTab::Brands)
    );
    let shapes = frame(&mut app, &ctx, vec![]);
    let texts = all_rendered_texts(&shapes);
    assert!(texts.iter().any(|text| text == "Perfil ativo"));
    assert!(
        texts
            .iter()
            .any(|text| text.contains("Siemens S7-1200 (didático)"))
    );
    assert!(
        texts
            .iter()
            .any(|text| text.contains("Genérico IEC 61131-3"))
    );
    assert!(texts.iter().any(|text| text.contains("TON(T0, T#5s)")));
    assert!(
        texts
            .iter()
            .any(|text| text.contains("XIC(I:0/0) TON(T4:0, T#5s)"))
    );

    click(&mut app, &ctx, "Experimentar")?;
    assert!(app.cards.detail.is_none());
    assert!(!app.cards.collection_open);
    assert_eq!(app.editor.project.scenario()?.profile, "siemens");
    assert!(app.active_lesson_id().is_none());
    assert_eq!(
        app.editor.project.scenario()?.name,
        "Temporizador na energização (TON)"
    );
    assert!(app.editor.project.tags.contains_key("Start"));
    assert!(app.editor.project.tags.contains_key("Lamp"));
    assert!(!app.editor.project.program.rungs.is_empty());
    Ok(())
}

#[test]
fn question_mark_on_palette_and_block_dialog_opens_instruction_card() -> TestResult {
    let mut app = Workbench::from_lesson("motor")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    let mut shapes = vec![];
    for _ in 0..3 {
        shapes = frame(&mut app, &ctx, vec![]);
    }
    let block_pos = shapes
        .iter()
        .find_map(|item| match &item.shape {
            egui::Shape::Text(text) if text.galley.text() == "+ Bloco" => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .ok_or("Missing + Bloco button")?;
    let icon = shapes
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Rect(rect)
                if (rect.rect.width() - 42.0).abs() < 1.0
                    && (rect.rect.height() - 27.0).abs() < 1.0
                    && (rect.rect.center().y - block_pos.y).abs() < 6.0 =>
            {
                Some(rect.rect)
            }
            _ => None,
        })
        .min_by(|a, b| a.left().total_cmp(&b.left()))
        .ok_or("Missing palette icon button")?;
    // The small "?" lives in the top-right corner of the palette button.
    click_at(&mut app, &ctx, pos2(icon.right() - 4.0, icon.top() + 4.0));
    assert_eq!(
        app.cards.detail.as_ref().map(|detail| detail.card.clone()),
        Some(cards_view::CardRef::Instruction("NO".into()))
    );
    assert!(app.block.is_none());
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert!(app.cards.detail.is_none());

    app.block = Some(BlockDialog {
        placement: None,
        op: "TON".into(),
        args: String::new(),
        replace: false,
    });
    for _ in 0..3 {
        shapes = frame(&mut app, &ctx, vec![]);
    }
    let help = shapes
        .iter()
        .rev()
        .find_map(|item| match &item.shape {
            egui::Shape::Text(text) if text.galley.text() == "?" => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .ok_or("Missing ? button in block dialog")?;
    click_at(&mut app, &ctx, help);
    assert_eq!(
        app.cards.detail.as_ref().map(|detail| detail.card.clone()),
        Some(cards_view::CardRef::Instruction("TON".into()))
    );
    assert!(app.block.is_none());

    // The Properties panel also has a "?" beside the instruction selector.
    app.cards.detail = None;
    let block_cursor = app
        .editor
        .project
        .program
        .rungs
        .iter()
        .enumerate()
        .find_map(|(rung_index, rung)| {
            rung.elements.iter().enumerate().find_map(|(el_index, el)| {
                matches!(el, Element::Block { .. }).then_some(Cursor::root(rung_index, el_index))
            })
        })
        .ok_or("missing block to inspect")?;
    app.editor.selected = block_cursor;
    app.reveal(Pane::Properties);
    for _ in 0..3 {
        shapes = frame(&mut app, &ctx, vec![]);
    }
    let label_pos = shapes
        .iter()
        .find_map(|item| match &item.shape {
            egui::Shape::Text(text) if text.galley.text() == "Instrução" => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .ok_or("Missing Instrução label in Properties")?;
    let property_help = shapes
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Text(text) if text.galley.text() == "?" => {
                let center = text.visual_bounding_rect().center();
                ((center.y - label_pos.y).abs() < 14.0 && center.x > label_pos.x).then_some(center)
            }
            _ => None,
        })
        .min_by(|a, b| a.x.total_cmp(&b.x))
        .ok_or("Missing ? in Properties instruction row")?;
    click_at(&mut app, &ctx, property_help);
    assert!(matches!(
        app.cards.detail.as_ref().map(|detail| &detail.card),
        Some(cards_view::CardRef::Instruction(_))
    ));
    Ok(())
}

#[test]
fn plant_equipment_click_opens_card_and_experiment_loads_example() -> TestResult {
    let mut app = Workbench::from_lesson("tank")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let valve_addr = *app.sim.links.get("valve").ok_or("missing valve link")?;
    let valve_writer = app
        .references
        .writers(valve_addr)
        .into_iter()
        .next()
        .ok_or("missing valve writer rung")?;
    app.editor.selected = Cursor::root(0, 0);
    click(&mut app, &ctx, "Válvula")?;
    assert_eq!(
        app.cards.detail.as_ref().map(|detail| detail.card.clone()),
        Some(cards_view::CardRef::Equipment("valvula_solenoide".into()))
    );
    assert!(app.page == Page::Ladder);
    assert_eq!(app.editor.selected.rung, valve_writer);

    let shapes = frame(&mut app, &ctx, vec![]);
    let texts = all_rendered_texts(&shapes);
    for expected in [
        "Válvula solenoide",
        "Como liga no CLP",
        "Na indústria",
        "Diagrama de tempo",
        "Experimentar",
    ] {
        assert!(
            texts.iter().any(|text| text.contains(expected)),
            "missing equipment card text {expected:?}"
        );
    }
    click(&mut app, &ctx, "Experimentar")?;
    assert!(app.cards.detail.is_none());
    assert!(app.active_lesson_id().is_none());
    assert_eq!(app.editor.project.scenario()?.profile, "siemens");
    assert!(app.editor.project.tags.contains_key("Fill"));
    assert!(app.editor.project.tags.contains_key("Valve"));
    assert!(!app.editor.project.program.rungs.is_empty());
    Ok(())
}

#[test]
fn card_sheet_renders_timing_errors_and_related_links() -> TestResult {
    let mut app = Workbench::from_lesson("motor")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    app.open_instruction_card("NO", 0.0);
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    let shapes = frame(&mut app, &ctx, vec![]);
    let texts = all_rendered_texts(&shapes);
    for expected in [
        "Contato NA (normalmente aberto)",
        "Diagrama de tempo",
        "Pausar",
        "Reiniciar",
        "Erros comuns",
        "Experimentar",
    ] {
        assert!(
            texts.iter().any(|text| text.contains(expected)),
            "missing compact card text {expected:?}"
        );
    }
    assert!(
        texts.iter().any(|text| text.contains("passo")),
        "timing counter missing in {texts:#?}"
    );
    click_lowest(&mut app, &ctx, "Pausar")?;
    frame(&mut app, &ctx, vec![]);
    assert_eq!(
        app.cards.detail.as_ref().map(|detail| detail.is_paused()),
        Some(true)
    );
    let shapes = frame(&mut app, &ctx, vec![]);
    let texts = all_rendered_texts(&shapes);
    assert!(texts.iter().any(|text| text == "Retomar"));
    click_lowest(&mut app, &ctx, "Retomar")?;
    frame(&mut app, &ctx, vec![]);
    assert_eq!(
        app.cards.detail.as_ref().map(|detail| detail.is_paused()),
        Some(false)
    );
    Ok(())
}

#[test]
fn render_card_screenshots() -> TestResult {
    let Some(folder) = std::env::var_os("CLPSIM_CARD_SHOTS") else {
        return Ok(());
    };
    let folder = std::path::PathBuf::from(folder);
    fs::create_dir_all(&folder)?;
    for (name, dark) in [
        ("cartas-biblioteca-claro", false),
        ("cartas-biblioteca-escuro", true),
    ] {
        let mut app = Workbench::from_lesson("motor")?;
        app.open_cards_library();
        if dark {
            app.theme = crate::style::AppTheme::Dark;
        }
        let mut renderer = crate::capture::Renderer::new(1400, 880, dark)?;
        let pixels = renderer.render(&mut app, 4)?;
        let mut encoder = png::Encoder::new(
            BufWriter::new(fs::File::create(folder.join(format!("{name}.png")))?),
            1400,
            880,
        );
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(pixels)?;
    }
    for (name, dark, tab, instruction, start) in [
        (
            "cartas-detalhe-claro",
            false,
            cards_view::DetailTab::Sheet,
            "NO",
            -0.16,
        ),
        (
            "cartas-detalhe-escuro",
            true,
            cards_view::DetailTab::Sheet,
            "NO",
            -0.16,
        ),
        (
            "cartas-marcas-claro",
            false,
            cards_view::DetailTab::Brands,
            "TON",
            -0.45,
        ),
        (
            "cartas-marcas-escuro",
            true,
            cards_view::DetailTab::Brands,
            "TON",
            -0.45,
        ),
    ] {
        let mut app = Workbench::from_lesson("motor")?;
        // Start the timing animation ahead so the playhead and active output show.
        app.open_instruction_card(instruction, start);
        if let Some(detail) = app.cards.detail.as_mut() {
            detail.tab = tab;
        }
        if dark {
            app.theme = crate::style::AppTheme::Dark;
        }
        let mut renderer = crate::capture::Renderer::new(1400, 880, dark)?;
        let pixels = renderer.render(&mut app, 4)?;
        let mut encoder = png::Encoder::new(
            BufWriter::new(fs::File::create(folder.join(format!("{name}.png")))?),
            1400,
            880,
        );
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(pixels)?;
    }
    for (name, dark) in [
        ("cartas-equipamento-claro", false),
        ("cartas-equipamento-escuro", true),
    ] {
        let mut app = Workbench::from_lesson("tank")?;
        app.open_equipment_card("valvula_solenoide", 0.0);
        if dark {
            app.theme = crate::style::AppTheme::Dark;
        }
        let mut renderer = crate::capture::Renderer::new(1400, 880, dark)?;
        let pixels = renderer.render(&mut app, 4)?;
        let mut encoder = png::Encoder::new(
            BufWriter::new(fs::File::create(folder.join(format!("{name}.png")))?),
            1400,
            880,
        );
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(pixels)?;
    }
    for (name, dark, card) in [
        ("cartas-recurso-claro", false, "passo_scan"),
        ("cartas-recurso-escuro", true, "passo_scan"),
        ("cartas-recurso-menu-claro", false, "salvar_como"),
        ("cartas-recurso-menu-escuro", true, "salvar_como"),
    ] {
        let mut app = Workbench::from_lesson("tank")?;
        app.open_feature_card(card, 0.0);
        if dark {
            app.theme = crate::style::AppTheme::Dark;
        }
        let mut renderer = crate::capture::Renderer::new(1400, 880, dark)?;
        let pixels = renderer.render(&mut app, 4)?;
        let mut encoder = png::Encoder::new(
            BufWriter::new(fs::File::create(folder.join(format!("{name}.png")))?),
            1400,
            880,
        );
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(pixels)?;
    }
    Ok(())
}

#[test]
fn f1_on_docked_tabs_opens_the_corresponding_card() -> TestResult {
    for mode in experience::Experience::ALL {
        for (pane, id) in [
            (Pane::Diagnostics, "diagnosticos"),
            (Pane::Instructions, "painel_instrucoes"),
        ] {
            let ctx = Context::default();
            Workbench::configure(&ctx);
            let mut app = Workbench::from_lesson("tank")?;
            app.set_experience(mode);
            app.reveal(pane);
            let mut shapes = vec![];
            for _ in 0..3 {
                shapes = frame(&mut app, &ctx, vec![]);
            }
            let title = app.look.pane_title(pane);
            let tab = text_center(&shapes, title).ok_or(title)?;
            frame(&mut app, &ctx, vec![egui::Event::PointerMoved(tab)]);
            frame(
                &mut app,
                &ctx,
                vec![key_event(Key::F1, true), key_event(Key::F1, false)],
            );
            assert_eq!(
                app.cards.detail.as_ref().map(|detail| detail.card.clone()),
                Some(cards_view::CardRef::Feature(id.into())),
                "{mode:?} {pane:?}"
            );
            assert!(!app.show_shortcuts);
        }
    }
    Ok(())
}

#[test]
fn save_without_a_path_distinguishes_download_from_cancel() -> TestResult {
    let mut app = Workbench::from_lesson("tank")?;
    app.editor.add_rung();
    assert!(!app.finish_save(Ok(None), false));
    assert!(app.dirty());
    assert!(!app.finish_save(Err(clp_scenario::Error::Invalid("download".into())), true));
    assert!(app.dirty());
    assert!(app.finish_save(Ok(None), true));
    assert!(!app.dirty());
    assert!(app.open_path.is_none());
    app.editor.add_rung();
    assert!(app.dirty());
    Ok(())
}

#[test]
fn unsaved_dialog_continues_only_after_successful_save() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("projeto.ron");
    let ctx = Context::default();
    Workbench::configure(&ctx);
    let mut app = Workbench::from_lesson("tank")?;
    app.editor.add_rung();
    let expected = app.editor.project.to_ron()?;
    app.open_path = Some(dir.path().join("missing").join("project.ron"));
    app.request_open(Workbench::from_lesson("motor")?.editor.project, None);
    frame(&mut app, &ctx, vec![]);
    click_lowest(&mut app, &ctx, "Salvar")?;
    assert!(app.last_notice.is_some());
    assert!(app.pending.is_some());
    assert!(app.dirty());
    app.open_path = Some(path.clone());
    click_lowest(&mut app, &ctx, "Salvar")?;
    assert_eq!(Project::load(&path)?.to_ron()?, expected);
    assert!(app.pending.is_none());
    assert!(!app.dirty());
    assert_eq!(app.active_lesson_id(), Some("motor"));
    Ok(())
}

#[test]
fn f1_includes_every_shortcut_from_the_command_palette() -> TestResult {
    let mut app = Workbench::from_lesson("motor")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    app.show_shortcuts = true;
    for _ in 0..4 {
        frame(&mut app, &ctx, vec![]);
    }
    let labels = all_rendered_texts(&frame(&mut app, &ctx, vec![]));
    assert!(
        labels
            .iter()
            .any(|text| text.contains("Nova tag") && text.contains("Nome"))
    );
    for cmd in palette::all_commands()
        .into_iter()
        .filter(|cmd| !cmd.shortcut.is_empty())
    {
        assert!(
            labels.iter().any(|text| text == cmd.shortcut),
            "F1 missing {} ({})",
            cmd.shortcut,
            cmd.title
        );
    }
    Ok(())
}

#[test]
fn tab_completes_an_operand_once_then_resumes_navigation() -> TestResult {
    let mut app = Workbench::from_lesson("motor")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    frame(&mut app, &ctx, vec![key_event(Key::I, true)]);
    frame(&mut app, &ctx, vec![key_event(Key::I, false)]);
    frame(&mut app, &ctx, vec![egui::Event::Text("STAR".into())]);
    frame(&mut app, &ctx, vec![]);
    let field = ctx.memory(|m| m.focused()).ok_or("no operand focus")?;
    let tab = |app: &mut Workbench| {
        frame(app, &ctx, vec![key_event(Key::Tab, true)]);
        frame(app, &ctx, vec![key_event(Key::Tab, false)]);
    };
    tab(&mut app);
    assert_eq!(app.block.as_ref().map(|b| b.args.as_str()), Some("START"));
    assert_eq!(ctx.memory(|m| m.focused()), Some(field));
    tab(&mut app);
    assert_ne!(ctx.memory(|m| m.focused()), Some(field));
    Ok(())
}

/// T-45: two workbenches share the same storage, just like two browser tabs.
#[test]
fn second_tab_discard_does_not_lose_open_tab_draft() -> TestResult {
    let storage = tempfile::tempdir()?;
    let dir = storage.path().to_owned();

    let ctx = Context::default();
    Workbench::configure(&ctx);
    let run_at = |app: &mut Workbench, t: f64| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1400.0, 880.0),
            )),
            time: Some(t),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            app.advance(ui.ctx());
            app.show(ui);
        });
        out.textures_delta.clear();
    };

    // Tab A: edit the project and let the automatic draft save at 5 s.
    let mut tab_a = Workbench::from_lesson("tank")?;
    tab_a.storage = Storage::Dir(dir.clone());
    tab_a.mode(Mode::Stop);
    tab_a.editor.add_rung();
    assert!(tab_a.dirty());
    run_at(&mut tab_a, 10.0);
    run_at(&mut tab_a, 15.05);
    assert!(tab_a.autosaved_notice);
    let original = tab_a.read_autosave().ok_or("missing first draft")?;

    // Tab B loads in the same browser profile and decides to discard the draft it was offered.
    let mut tab_b = Workbench::from_lesson("motor")?;
    tab_b.storage = Storage::Dir(dir.clone());
    tab_b.load_pending_recovery();
    assert!(
        tab_b.recovery.is_some(),
        "tab B should see the shared draft"
    );
    tab_b.discard_recovery();
    assert!(platform::load_autosave_in(&dir).is_none());

    // The next check must repair the draft even with a stopped PLC and no further edits.
    run_at(&mut tab_a, 20.0);
    run_at(&mut tab_a, 20.05);
    assert_eq!(tab_a.read_autosave(), Some(original));
    assert!(tab_a.autosaved_notice);
    let mut tab_c = Workbench::from_lesson("motor")?;
    tab_c.storage = Storage::Dir(dir);
    tab_c.load_pending_recovery();
    let recovered = tab_c.recovery.ok_or("missing draft after reload")?;
    assert_eq!(recovered.project, tab_a.editor.project);
    Ok(())
}

#[test]
fn refocusing_restores_missing_text_but_respects_a_different_draft() -> TestResult {
    let dir = tempfile::tempdir()?;
    let mut app = Workbench::from_lesson("tank")?;
    app.storage = Storage::Dir(dir.path().to_owned());
    app.page = Page::Text;
    app.source = "NO(BOMBA".into();
    let ctx = Context::default();
    let tick = |app: &mut Workbench, time, events| {
        let raw = RawInput {
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| app.tick_autosave(ui.ctx()));
        output.textures_delta.clear();
    };
    tick(&mut app, 0.0, vec![]);
    tick(&mut app, 5.0, vec![]);
    let original = app.read_autosave().ok_or("missing draft")?;
    assert_eq!(original.pending_text.as_deref(), Some("NO(BOMBA"));
    app.remove_autosave();
    tick(&mut app, 5.1, vec![egui::Event::WindowFocused(true)]);
    assert_eq!(app.read_autosave(), Some(original));
    assert!(app.autosaved_notice);

    let other = Project::free("Outra aba", "siemens")?.to_ron()?;
    platform::save_autosave_in(dir.path(), &other, None, None)?;
    tick(&mut app, 5.2, vec![egui::Event::WindowFocused(true)]);
    assert!(!app.autosaved_notice);
    tick(&mut app, 12.0, vec![]);
    assert!(!app.autosaved_notice);
    assert_eq!(app.read_autosave().ok_or("other draft lost")?.ron, other);

    let blocked = dir.path().join("unavailable");
    fs::write(&blocked, "")?;
    app.storage = Storage::Dir(blocked);
    tick(&mut app, 17.0, vec![]);
    assert!(!app.autosaved_notice);
    assert_eq!(app.last_notice.as_deref(), Some(AUTOSAVE_ERROR));
    Ok(())
}

fn shortcut_event(key: Key, modifiers: egui::Modifiers, pressed: bool) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    }
}

fn tap_shortcut(app: &mut Workbench, ctx: &Context, key: Key, modifiers: egui::Modifiers) {
    frame(
        app,
        ctx,
        vec![
            egui::Event::ModifiersChanged(modifiers),
            shortcut_event(key, modifiers, true),
        ],
    );
    frame(
        app,
        ctx,
        vec![
            shortcut_event(key, modifiers, false),
            egui::Event::ModifiersChanged(egui::Modifiers::NONE),
        ],
    );
    frame(app, ctx, vec![]);
}

fn secondary_click_at(
    app: &mut Workbench,
    ctx: &Context,
    pos: egui::Pos2,
) -> Vec<egui::epaint::ClippedShape> {
    for pressed in [true, false] {
        frame(
            app,
            ctx,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    frame(app, ctx, vec![])
}

fn clipboard_project(name: &str, program: &str) -> Result<Project, Box<dyn Error>> {
    let mut project = Project::free(name, "siemens")?;
    for (tag, address) in [
        ("A", "I0.0"),
        ("B", "I0.1"),
        ("C", "I0.2"),
        ("LAMP", "Q0.0"),
        ("LAMP2", "Q0.1"),
        ("LAMP3", "Q0.2"),
    ] {
        project.tags.insert(tag.into(), address.into());
    }
    project.program = program.parse()?;
    Ok(project)
}

#[test]
fn ladder_clipboard_rung_shortcuts_keep_comments_and_undo_as_one_step() -> TestResult {
    let project = clipboard_project(
        "Cópia",
        "NO(A) COIL(LAMP) // Selo principal\nNO(B) COIL(LAMP2) // Segunda rede\nNO(C) COIL(LAMP3)",
    )?;
    let mut app = Workbench::new(project)?;
    app.mode(Mode::Program);
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    app.editor.selected = Cursor::root(0, 0);
    let original = app.editor.project.program.clone();

    // Copy event (what desktop and browser send for Ctrl+C): internal clipboard and Ladder text.
    let mut raw = viewport(1400, 880);
    raw.events = vec![egui::Event::Copy];
    let mut output = ctx.run_ui(raw, |ui| app.show(ui));
    output.textures_delta.clear();
    let system_text = output
        .platform_output
        .commands
        .iter()
        .find_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text.as_str()),
            _ => None,
        });
    let expected = Diagram {
        rungs: vec![original.rungs[0].clone()],
    }
    .format_for_profile(&app.editor.project.profile);
    assert_eq!(system_text, Some(expected.trim_end_matches('\n')));
    assert_eq!(app.clipboard, Some(Clip::Rung(original.rungs[0].clone())));
    assert_eq!(app.editor.project.program, original);
    assert!(!app.editor.can_undo());

    // Paste event carrying that same Ladder text uses the internal typed copy.
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::Paste(
            expected.trim_end_matches('\n').to_owned(),
        )],
    );
    assert_eq!(app.editor.project.program.rungs.len(), 4);
    assert_eq!(app.editor.project.program.rungs[1], original.rungs[0]);
    assert_eq!(
        app.editor.project.program.rungs[1].comment,
        "Selo principal"
    );
    assert_eq!(app.editor.selected, Cursor::root(1, 0));
    assert_eq!(app.source.lines().count(), 4);

    tap_shortcut(&mut app, &ctx, Key::Z, egui::Modifiers::COMMAND);
    assert_eq!(app.editor.project.program, original);
    assert!(app.editor.can_redo());
    tap_shortcut(&mut app, &ctx, Key::Y, egui::Modifiers::COMMAND);
    assert_eq!(app.editor.project.program.rungs.len(), 4);

    // Ctrl+D duplicates the selected rung and undo reverts only that step.
    tap_shortcut(&mut app, &ctx, Key::D, egui::Modifiers::COMMAND);
    assert_eq!(app.editor.project.program.rungs.len(), 5);
    assert_eq!(app.editor.project.program.rungs[2], original.rungs[0]);
    assert_eq!(app.editor.selected, Cursor::root(2, 0));
    tap_shortcut(&mut app, &ctx, Key::Z, egui::Modifiers::COMMAND);
    assert_eq!(app.editor.project.program.rungs.len(), 4);

    // Ctrl+X cuts the second original rung and undo restores it in place.
    app.editor.selected = Cursor::root(2, 0);
    tap_shortcut(&mut app, &ctx, Key::X, egui::Modifiers::COMMAND);
    assert_eq!(app.editor.project.program.rungs.len(), 3);
    assert_eq!(app.clipboard, Some(Clip::Rung(original.rungs[1].clone())));
    assert_eq!(
        app.editor.project.program.rungs[2].comment,
        original.rungs[2].comment
    );
    tap_shortcut(&mut app, &ctx, Key::Z, egui::Modifiers::COMMAND);
    assert_eq!(app.editor.project.program.rungs.len(), 4);
    assert_eq!(app.editor.project.program.rungs[2], original.rungs[1]);
    tap_shortcut(&mut app, &ctx, Key::Y, egui::Modifiers::COMMAND);
    assert_eq!(app.editor.project.program.rungs.len(), 3);

    // Ctrl+V pastes the cut rung below the current selection.
    tap_shortcut(&mut app, &ctx, Key::V, egui::Modifiers::COMMAND);
    assert_eq!(app.editor.project.program.rungs.len(), 4);
    assert_eq!(app.editor.project.program.rungs[3], original.rungs[1]);
    assert_eq!(app.editor.selected, Cursor::root(3, 0));
    assert_eq!(app.editor.project.program.rungs[3].comment, "Segunda rede");

    // Key fallback (headless synthetic Ctrl+C) also copies the selected rung.
    app.editor.selected = Cursor::root(0, 0);
    tap_shortcut(&mut app, &ctx, Key::C, egui::Modifiers::COMMAND);
    assert_eq!(app.clipboard, Some(Clip::Rung(original.rungs[0].clone())));
    Ok(())
}

#[test]
fn ladder_clipboard_external_text_is_validated_and_pasted() -> TestResult {
    let project = clipboard_project(
        "Texto externo",
        "NO(A) COIL(LAMP) // Original\nNO(B) COIL(LAMP2)",
    )?;
    let mut app = Workbench::new(project)?;
    app.mode(Mode::Program);
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    app.editor.selected = Cursor::root(0, 0);
    let original = app.editor.project.program.clone();

    // Invalid external text: clear Portuguese error, project untouched, no history entry.
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::Paste("isto nao e ladder".into())],
    );
    assert_eq!(app.editor.project.program, original);
    assert!(!app.editor.can_undo());
    let notice = app.last_notice.clone().unwrap_or_default();
    assert!(
        notice.contains("O texto colado não é Ladder válido para o perfil"),
        "{notice}"
    );
    assert!(notice.contains("Siemens"), "{notice}");

    // Text from another dialect (SLC mnemonic under Siemens) is rejected the same way.
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::Paste("XIC(A) OTE(LAMP)".into())],
    );
    assert_eq!(app.editor.project.program, original);
    assert!(!app.editor.can_undo());
    let notice = app.last_notice.clone().unwrap_or_default();
    assert!(
        notice.contains("O texto colado não é Ladder válido para o perfil"),
        "{notice}"
    );
    assert!(notice.contains("XIC"), "{notice}");
    assert!(notice.contains("Siemens"), "{notice}");

    // Valid Ladder text of the active profile pastes below the selected rung as one step.
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::Paste("NO(C) COIL(LAMP3) // Externo".into())],
    );
    assert_eq!(app.editor.project.program.rungs.len(), 3);
    assert_eq!(app.editor.project.program.rungs[1].comment, "Externo");
    assert_eq!(app.editor.project.program.rungs[1].elements.len(), 2);
    app.execute_command(&ctx, palette::CommandAction::Undo);
    assert_eq!(app.editor.project.program, original);
    assert!(!app.editor.can_undo());

    // With an old internal copy, different external text must not paste the old copy.
    app.execute_command(
        &ctx,
        palette::CommandAction::Edit(palette::EditCmd::CopyRung),
    );
    assert_eq!(app.clipboard, Some(Clip::Rung(original.rungs[0].clone())));
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::Paste("isto nao e ladder".into())],
    );
    assert_eq!(app.editor.project.program, original);
    assert!(!app.editor.can_undo());
    assert_eq!(app.clipboard, Some(Clip::Rung(original.rungs[0].clone())));
    frame(&mut app, &ctx, vec![egui::Event::Paste("   ".into())]);
    assert_eq!(app.editor.project.program, original);
    assert!(!app.editor.can_undo());
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::Paste("NO(C) COIL(LAMP3) // Externo".into())],
    );
    assert_eq!(app.editor.project.program.rungs.len(), 3);
    assert_eq!(app.editor.project.program.rungs[1].comment, "Externo");
    app.execute_command(&ctx, palette::CommandAction::Undo);
    assert_eq!(app.editor.project.program, original);
    Ok(())
}

#[test]
fn ladder_clipboard_external_text_reports_semantic_errors() -> TestResult {
    let project = clipboard_project(
        "Texto com erros semânticos",
        "NO(A) COIL(LAMP) // Original\nNO(B) COIL(LAMP2)",
    )?;
    let mut app = Workbench::new(project)?;
    app.mode(Mode::Program);
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    app.editor.selected = Cursor::root(0, 0);
    let original = app.editor.project.program.clone();

    // Text of the active profile that parses but has operand, arity or tag errors is
    // pasted like in an industrial editor, marked by diagnostics and reported in Portuguese.
    for (bad, expected) in [
        ("COIL()", "COIL"),
        ("NO(A,B) COIL(LAMP)", "NO"),
        ("NO(Z999) COIL(LAMP)", "Z999"),
        ("TON(X)", "inválido"),
    ] {
        app.last_notice = None;
        frame(&mut app, &ctx, vec![egui::Event::Paste(bad.into())]);
        assert_eq!(app.editor.project.program.rungs.len(), 3, "{bad}");
        assert_ne!(
            app.editor.project.program.rungs[1], original.rungs[0],
            "{bad}"
        );
        assert!(app.editor.can_undo(), "{bad}");
        let notice = app.last_notice.clone().unwrap_or_default();
        assert!(
            notice.starts_with("Rede colada com 1 erro(s): "),
            "{bad}: {notice}"
        );
        assert!(notice.contains(expected), "{bad}: {notice}");
        assert_eq!(app.diagnostic_counts().0, 1, "{bad}");
        let errors = app.diagnostic_errors();
        assert_eq!(errors.len(), 1, "{bad}: {errors:?}");
        assert_eq!(errors[0].0, Some(1), "{bad}: {errors:?}");
        assert!(errors[0].1.contains(expected), "{bad}: {errors:?}");
        app.execute_command(&ctx, palette::CommandAction::Undo);
        assert_eq!(app.editor.project.program, original, "{bad}");
        assert!(!app.editor.can_undo(), "{bad}");
        app.refresh_diagnostics_now();
        assert_eq!(app.diagnostic_counts().0, 0, "{bad}");
    }

    // Multi-rung paste with one valid and one invalid rung enters atomically in a single
    // history step; the notice counts the new error and points to the pasted rung.
    app.last_notice = None;
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::Paste(
            "NO(C) COIL(LAMP3) // Terceira\nCOIL() // Quarta".into(),
        )],
    );
    assert_eq!(app.editor.project.program.rungs.len(), 4);
    assert_eq!(app.editor.project.program.rungs[1].comment, "Terceira");
    assert_eq!(app.editor.project.program.rungs[2].comment, "Quarta");
    assert_eq!(app.editor.project.program.rungs[2].elements.len(), 1);
    let notice = app.last_notice.clone().unwrap_or_default();
    assert!(
        notice.starts_with("Rede colada com 1 erro(s): "),
        "{notice}"
    );
    assert!(notice.contains("COIL"), "{notice}");
    let errors = app.diagnostic_errors();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].0, Some(2), "{errors:?}");
    assert_eq!(app.diagnostic_counts().0, 1);
    app.execute_command(&ctx, palette::CommandAction::Undo);
    assert_eq!(app.editor.project.program, original);
    assert!(!app.editor.can_undo());
    Ok(())
}

#[test]
fn ladder_clipboard_external_text_ignores_pre_existing_errors_in_notice() -> TestResult {
    let project = clipboard_project(
        "Erro pré-existente",
        "NO(Z999) COIL(LAMP) // Já inválida\nNO(B) COIL(LAMP2)",
    )?;
    let mut app = Workbench::new(project)?;
    app.mode(Mode::Program);
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    app.editor.selected = Cursor::root(0, 0);
    let original = app.editor.project.program.clone();
    assert_eq!(app.diagnostic_counts().0, 1);

    // A valid external rung pastes without a paste-error notice; the old error remains.
    app.last_notice = None;
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::Paste("NO(C) COIL(LAMP3) // Externo".into())],
    );
    assert_eq!(app.editor.project.program.rungs.len(), 3);
    assert!(app.last_notice.is_none(), "{:?}", app.last_notice);
    assert_eq!(app.diagnostic_counts().0, 1);
    app.execute_command(&ctx, palette::CommandAction::Undo);
    assert_eq!(app.editor.project.program, original);

    // An invalid external rung reports only its own new error, not the pre-existing one.
    app.refresh_diagnostics_now();
    app.last_notice = None;
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::Paste("NO(Z999) COIL(LAMP)".into())],
    );
    assert_eq!(app.editor.project.program.rungs.len(), 3);
    let notice = app.last_notice.clone().unwrap_or_default();
    assert!(
        notice.starts_with("Rede colada com 1 erro(s): "),
        "{notice}"
    );
    assert!(notice.contains("Z999"), "{notice}");
    assert_eq!(app.diagnostic_counts().0, 2);
    let errors = app.diagnostic_errors();
    assert!(
        errors
            .iter()
            .any(|(rung, message)| *rung == Some(0) && message.contains("Z999")),
        "{errors:?}"
    );
    assert!(
        errors
            .iter()
            .any(|(rung, message)| *rung == Some(1) && message.contains("Z999")),
        "{errors:?}"
    );
    app.execute_command(&ctx, palette::CommandAction::Undo);
    assert_eq!(app.editor.project.program, original);
    Ok(())
}

#[test]
fn ladder_clipboard_branch_pastes_at_selected_nested_junction() -> TestResult {
    let project = clipboard_project(
        "Ramo aninhado",
        "NO(A) { NO(B) { NO(C) | NO(D) } | NO(E) } COIL(LAMP)",
    )?;
    let mut app = Workbench::new(project)?;
    app.mode(Mode::Program);
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let original = app.editor.project.program.clone();
    let Element::Parallel(original_outer) = &original.rungs[0].elements[1] else {
        return Err("missing outer parallel".into());
    };
    let Element::Parallel(original_inner) = &original_outer[0][1] else {
        return Err("missing inner parallel".into());
    };
    let copied_branch = original_inner[0].clone();
    let outer_second_branch = original_outer[1].clone();

    // Copy the NO(C) branch inside the nested parallel junction.
    app.editor.selected = Cursor {
        rung: 0,
        path: vec![(1, 0), (1, 0)],
        index: 0,
    };
    app.execute_command(
        &ctx,
        palette::CommandAction::Edit(palette::EditCmd::CopyBranch),
    );
    assert_eq!(app.clipboard, Some(Clip::Branch(copied_branch.clone())));

    // Select the nested junction itself and paste: the sibling goes into the inner junction.
    app.editor.selected = Cursor {
        rung: 0,
        path: vec![(1, 0)],
        index: 1,
    };
    app.execute_command(
        &ctx,
        palette::CommandAction::Edit(palette::EditCmd::PasteBranch),
    );
    let Element::Parallel(outer) = &app.editor.project.program.rungs[0].elements[1] else {
        return Err("missing outer parallel".into());
    };
    assert_eq!(outer.len(), 2);
    assert_eq!(outer[1], outer_second_branch);
    let Element::Parallel(inner) = &outer[0][1] else {
        return Err("missing inner parallel".into());
    };
    assert_eq!(inner.len(), 3);
    assert_eq!(inner[2], copied_branch);
    assert_eq!(
        app.editor.selected,
        Cursor {
            rung: 0,
            path: vec![(1, 0), (1, 2)],
            index: 0,
        }
    );
    app.execute_command(&ctx, palette::CommandAction::Undo);
    assert_eq!(app.editor.project.program, original);
    Ok(())
}

#[test]
fn ladder_clipboard_branch_pastes_at_three_level_nested_junction() -> TestResult {
    let project = clipboard_project(
        "Ramo aninhado em três níveis",
        "NO(A) { NO(B) { NO(C) { NO(D) | NO(E) } | NO(F) } | NO(G) } COIL(LAMP)",
    )?;
    let mut app = Workbench::new(project)?;
    app.mode(Mode::Program);
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let original = app.editor.project.program.clone();
    let Element::Parallel(level1) = &original.rungs[0].elements[1] else {
        return Err("missing level 1 parallel".into());
    };
    let Element::Parallel(level2) = &level1[0][1] else {
        return Err("missing level 2 parallel".into());
    };
    let Element::Parallel(level3) = &level2[0][1] else {
        return Err("missing level 3 parallel".into());
    };
    let copied_branch = level3[0].clone();
    let level1_second = level1[1].clone();
    let level2_second = level2[1].clone();

    // Copy the NO(D) branch from the third nested parallel level.
    app.editor.selected = Cursor {
        rung: 0,
        path: vec![(1, 0), (1, 0), (1, 0)],
        index: 0,
    };
    app.execute_command(
        &ctx,
        palette::CommandAction::Edit(palette::EditCmd::CopyBranch),
    );
    assert_eq!(app.clipboard, Some(Clip::Branch(copied_branch.clone())));

    // Select the third-level junction and paste: only it gains the sibling branch.
    app.editor.selected = Cursor {
        rung: 0,
        path: vec![(1, 0), (1, 0)],
        index: 1,
    };
    app.execute_command(
        &ctx,
        palette::CommandAction::Edit(palette::EditCmd::PasteBranch),
    );
    let Element::Parallel(l1) = &app.editor.project.program.rungs[0].elements[1] else {
        return Err("missing level 1 parallel".into());
    };
    assert_eq!(l1.len(), 2);
    assert_eq!(l1[1], level1_second);
    let Element::Parallel(l2) = &l1[0][1] else {
        return Err("missing level 2 parallel".into());
    };
    assert_eq!(l2.len(), 2);
    assert_eq!(l2[1], level2_second);
    let Element::Parallel(l3) = &l2[0][1] else {
        return Err("missing level 3 parallel".into());
    };
    assert_eq!(l3.len(), 3);
    assert_eq!(l3[2], copied_branch);
    assert_eq!(
        app.editor.selected,
        Cursor {
            rung: 0,
            path: vec![(1, 0), (1, 0), (1, 2)],
            index: 0,
        }
    );
    app.execute_command(&ctx, palette::CommandAction::Undo);
    assert_eq!(app.editor.project.program, original);
    Ok(())
}

#[test]
fn ladder_clipboard_element_and_branch_commands_paste_and_undo() -> TestResult {
    let project = clipboard_project("Elementos", "NO(A) { NO(B) | NO(C) } COIL(LAMP)")?;
    let mut app = Workbench::new(project)?;
    app.mode(Mode::Program);
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    let original = app.editor.project.program.clone();

    // Copy the NO(A) element and paste it after NO(B) inside the first branch.
    app.editor.selected = Cursor::root(0, 0);
    app.execute_command(
        &ctx,
        palette::CommandAction::Edit(palette::EditCmd::CopyElement),
    );
    assert_eq!(
        app.clipboard,
        Some(Clip::Element(original.rungs[0].elements[0].clone()))
    );
    app.editor.selected = Cursor::root(0, 1).child(0);
    app.execute_command(
        &ctx,
        palette::CommandAction::Edit(palette::EditCmd::PasteElement),
    );
    let Element::Parallel(paths) = &app.editor.project.program.rungs[0].elements[1] else {
        return Err("missing parallel branch".into());
    };
    assert_eq!(paths[0].len(), 2);
    assert_eq!(paths[0][1], original.rungs[0].elements[0]);
    assert_eq!(paths[1].len(), 1);
    app.execute_command(&ctx, palette::CommandAction::Undo);
    assert_eq!(app.editor.project.program, original);
    app.execute_command(&ctx, palette::CommandAction::Redo);
    assert_ne!(app.editor.project.program, original);

    // Copy the edited branch and paste it as a new branch at the junction.
    app.editor.selected = Cursor::root(0, 1).child(0);
    app.execute_command(
        &ctx,
        palette::CommandAction::Edit(palette::EditCmd::CopyBranch),
    );
    let Element::Parallel(paths) = &app.editor.project.program.rungs[0].elements[1] else {
        return Err("missing parallel branch".into());
    };
    let copied_branch = paths[0].clone();
    assert_eq!(app.clipboard, Some(Clip::Branch(copied_branch.clone())));
    app.editor.selected = Cursor::root(0, 1);
    app.execute_command(
        &ctx,
        palette::CommandAction::Edit(palette::EditCmd::PasteBranch),
    );
    let Element::Parallel(paths) = &app.editor.project.program.rungs[0].elements[1] else {
        return Err("missing parallel branch".into());
    };
    assert_eq!(paths.len(), 3);
    assert_eq!(paths[2], copied_branch);
    assert_eq!(
        app.editor.selected,
        Cursor {
            rung: 0,
            path: vec![(1, 2)],
            index: 0,
        }
    );
    app.execute_command(&ctx, palette::CommandAction::Undo);
    let Element::Parallel(paths) = &app.editor.project.program.rungs[0].elements[1] else {
        return Err("missing parallel branch".into());
    };
    assert_eq!(paths.len(), 2);
    assert_eq!(paths[0], copied_branch);
    app.execute_command(&ctx, palette::CommandAction::Undo);
    assert_eq!(app.editor.project.program, original);
    Ok(())
}

#[test]
fn ladder_clipboard_palette_and_context_menu_commands_work() -> TestResult {
    let commands = palette::all_commands();
    for query in [
        "copiar rede",
        "recortar rede",
        "colar rede",
        "duplicar rede",
        "copiar elemento",
        "colar elemento",
        "copiar ramo",
        "colar ramo",
    ] {
        assert!(
            !palette::filter_commands(&commands, query).is_empty(),
            "palette missing {query}"
        );
    }
    for shortcut in ["Ctrl+C", "Ctrl+X", "Ctrl+V", "Ctrl+D"] {
        assert!(
            commands.iter().any(|item| item.shortcut == shortcut),
            "palette missing shortcut {shortcut}"
        );
    }

    let project = clipboard_project(
        "Paleta e menu",
        "NO(A) COIL(LAMP) // Linha um\nNO(B) COIL(LAMP2) // Linha dois",
    )?;
    let mut app = Workbench::new(project)?;
    app.mode(Mode::Program);
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    app.editor.selected = Cursor::root(0, 0);
    let original = app.editor.project.program.clone();

    // Ctrl+K palette executes Duplicar rede.
    frame(
        &mut app,
        &ctx,
        vec![shortcut_event(Key::K, egui::Modifiers::COMMAND, true)],
    );
    frame(
        &mut app,
        &ctx,
        vec![shortcut_event(Key::K, egui::Modifiers::COMMAND, false)],
    );
    assert!(app.command_palette);
    frame(&mut app, &ctx, vec![]);
    frame(
        &mut app,
        &ctx,
        vec![
            egui::Event::Text("duplicar rede".into()),
            shortcut_event(Key::Enter, egui::Modifiers::NONE, true),
            shortcut_event(Key::Enter, egui::Modifiers::NONE, false),
        ],
    );
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    assert!(!app.command_palette);
    assert_eq!(app.editor.project.program.rungs.len(), 3);
    assert_eq!(app.editor.project.program.rungs[1].comment, "Linha um");

    // Context menu on a rung title lists clipboard commands and copies that rung.
    let shapes = frame(&mut app, &ctx, vec![]);
    let pos = text_center(&shapes, "Linha dois").ok_or("missing rung title")?;
    let open = secondary_click_at(&mut app, &ctx, pos);
    for label in [
        "Copiar rede",
        "Recortar rede",
        "Colar rede",
        "Duplicar rede",
    ] {
        assert!(has_text(&open, label), "context menu missing {label}");
    }
    let copy = text_center(&open, "Copiar rede").ok_or("missing Copiar rede")?;
    click_at(&mut app, &ctx, copy);
    assert_eq!(app.clipboard, Some(Clip::Rung(original.rungs[1].clone())));

    // Context menu on the same rung duplicates it.
    let shapes = frame(&mut app, &ctx, vec![]);
    let pos = text_center(&shapes, "Linha dois").ok_or("missing rung title")?;
    let open = secondary_click_at(&mut app, &ctx, pos);
    let duplicate = text_center(&open, "Duplicar rede").ok_or("missing Duplicar rede")?;
    click_at(&mut app, &ctx, duplicate);
    assert_eq!(app.editor.project.program.rungs.len(), 4);
    assert_eq!(app.editor.project.program.rungs[3], original.rungs[1]);
    app.execute_command(&ctx, palette::CommandAction::Undo);
    assert_eq!(app.editor.project.program.rungs.len(), 3);
    Ok(())
}

#[test]
fn ladder_clipboard_element_context_menu_copies_and_pastes() -> TestResult {
    let mut project = Project::free("Menu elemento", "siemens")?;
    project.tags.insert("BOTAO_UNICO".into(), "I0.0".into());
    project.tags.insert("LAMP".into(), "Q0.0".into());
    project.program = "NO(BOTAO_UNICO) COIL(LAMP)".parse()?;
    let mut app = Workbench::new(project)?;
    app.mode(Mode::Program);
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let original = app.editor.project.program.clone();
    let shapes = frame(&mut app, &ctx, vec![]);
    let pos = text_center(&shapes, "BOTAO_UNICO").ok_or("missing element operand")?;
    let open = secondary_click_at(&mut app, &ctx, pos);
    for label in ["Copiar elemento", "Colar elemento", "Colar ramo"] {
        assert!(has_text(&open, label), "context menu missing {label}");
    }
    let copy = text_center(&open, "Copiar elemento").ok_or("missing Copiar elemento")?;
    click_at(&mut app, &ctx, copy);
    assert_eq!(
        app.clipboard,
        Some(Clip::Element(original.rungs[0].elements[0].clone()))
    );
    let shapes = frame(&mut app, &ctx, vec![]);
    let pos = text_center(&shapes, "BOTAO_UNICO").ok_or("missing element operand")?;
    let open = secondary_click_at(&mut app, &ctx, pos);
    let paste = text_center(&open, "Colar elemento").ok_or("missing Colar elemento")?;
    click_at(&mut app, &ctx, paste);
    assert_eq!(app.editor.project.program.rungs[0].elements.len(), 3);
    assert_eq!(
        app.editor.project.program.rungs[0].elements[1],
        original.rungs[0].elements[0]
    );
    app.execute_command(&ctx, palette::CommandAction::Undo);
    assert_eq!(app.editor.project.program, original);
    Ok(())
}

#[test]
fn render_round15_overlay_screenshots() -> TestResult {
    let Some(folder) = std::env::var_os("CLPSIM_OVERLAY_SHOTS") else {
        return Ok(());
    };
    let folder = std::path::PathBuf::from(folder);
    fs::create_dir_all(&folder)?;
    let mut app = Workbench::from_lesson("tank")?;
    app.play_lesson();
    for _ in 0..30 {
        app.scan(false);
    }
    snapshot(
        &mut app,
        800,
        600,
        &folder.join("overlays-800x600-status.png"),
    )?;
    let mut app = Workbench::from_lesson("tank")?;
    snapshot(
        &mut app,
        800,
        600,
        &folder.join("overlays-800x600-planta.png"),
    )?;
    Ok(())
}

fn frame_at(
    app: &mut Workbench,
    ctx: &Context,
    width: usize,
    height: usize,
) -> Vec<egui::epaint::ClippedShape> {
    let raw = viewport(width, height);
    let mut output = ctx.run_ui(raw, |ui| app.show(ui));
    output.textures_delta.clear();
    output.shapes
}

/// Text shapes that belong to the status bar (their clip rect sits inside the bar rect).
fn status_texts(
    app: &mut Workbench,
    ctx: &Context,
    width: usize,
    height: usize,
) -> (Rect, Vec<(String, Rect)>) {
    let shapes = frame_at(app, ctx, width, height);
    let bar = app
        .tutorial_anchors
        .status_bar
        .unwrap_or_else(|| Rect::from_min_max(pos2(0.0, 0.0), pos2(width as f32, height as f32)));
    let texts = shapes
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Text(text)
                if item.clip_rect.top() >= bar.top() - 1.0
                    && item.clip_rect.bottom() <= bar.bottom() + 1.0 =>
            {
                Some((text.galley.text().to_owned(), text.visual_bounding_rect()))
            }
            _ => None,
        })
        .collect();
    (bar, texts)
}

fn texts_overlap(a: Rect, b: Rect) -> f32 {
    let width = (a.right().min(b.right()) - a.left().max(b.left())).max(0.0);
    let height = (a.bottom().min(b.bottom()) - a.top().max(b.top())).max(0.0);
    width.min(height)
}

fn status_bar_errors(
    width: usize,
    height: usize,
    bar: Rect,
    texts: &[(String, Rect)],
    must: &[&str],
) -> Vec<String> {
    let mut errors = Vec::new();
    if bar.left() < -0.5
        || bar.right() > width as f32 + 0.5
        || bar.top() < -0.5
        || bar.bottom() > height as f32 + 0.5
    {
        errors.push(format!("bar {bar:?} outside {width}x{height}"));
    }
    for needle in must {
        if !texts.iter().any(|(text, _)| text.contains(needle)) {
            errors.push(format!(
                "missing {needle:?} in {:?}",
                texts
                    .iter()
                    .map(|(text, _)| text.as_str())
                    .collect::<Vec<_>>()
            ));
        }
    }
    for (text, rect) in texts {
        if rect.left() < bar.left() - 0.5
            || rect.right() > bar.right() + 0.5
            || rect.top() < bar.top() - 0.5
            || rect.bottom() > height as f32 + 0.5
        {
            errors.push(format!("\"{text}\" {rect:?} outside status bar {bar:?}"));
        }
    }
    for i in 0..texts.len() {
        for j in i + 1..texts.len() {
            let (a, ar) = &texts[i];
            let (b, br) = &texts[j];
            let overlap = texts_overlap(*ar, *br);
            if overlap > 0.5 {
                errors.push(format!(
                    "'{a}' {ar:?} overlaps '{b}' {br:?} by {overlap:.1}px"
                ));
            }
        }
    }
    errors
}

#[test]
fn status_bar_never_overlaps_with_forces_scenario_or_notice() -> TestResult {
    let mut failures = Vec::new();
    for (width, height) in [
        (800usize, 600usize),
        (840, 600),
        (860, 600),
        (870, 600),
        (880, 600),
        (884, 600),
        (886, 600),
        (900, 600),
        (920, 600),
        (920, 620),
        (1024, 620),
        (1366, 768),
        (1400, 880),
    ] {
        for scenario in 0..8 {
            let mut app = Workbench::from_lesson("tank")?;
            let ctx = Context::default();
            Workbench::configure(&ctx);
            for _ in 0..4 {
                frame_at(&mut app, &ctx, width, height);
            }
            let mut must: Vec<&str> = vec!["Atual:", "Ciclo:"];
            match scenario {
                0 => {}
                1 => {
                    let start = *app.sim.links.get("start").ok_or("missing start link")?;
                    app.force(start, Some(Value::Bool(true)));
                    must.push("Force ativo (1)");
                }
                2 => {
                    app.play_lesson();
                    must.push("Cenário");
                    must.push("Encerrar");
                }
                3 => {
                    app.play_lesson();
                    let start = *app.sim.links.get("start").ok_or("missing start link")?;
                    app.force(start, Some(Value::Bool(true)));
                    must.push("Force ativo (1)");
                    must.push("Cenário");
                    must.push("Encerrar");
                }
                4 => {
                    app.play_lesson();
                    let start = *app.sim.links.get("start").ok_or("missing start link")?;
                    app.force(start, Some(Value::Bool(true)));
                    app.last_notice = Some(
                        "Aviso longo de teste: falha ao salvar o projeto porque o armazenamento do navegador está cheio e precisa de espaço livre."
                            .to_owned(),
                    );
                    must.push("Force ativo (1)");
                    must.push("Encerrar");
                    must.push("×");
                    must.push("Aviso longo de teste");
                }
                5 => {
                    app.compiled = None;
                    app.edit_rejected = Some(app.editor.revision);
                    must.push("Alterações pendentes");
                }
                6 => {
                    app.last_notice = Some(
                        "Aviso longo de teste: falha ao salvar o projeto porque o armazenamento do navegador está cheio e precisa de espaço livre."
                            .to_owned(),
                    );
                    must.push("×");
                    must.push("Aviso longo de teste");
                }
                _ => {
                    app.last_notice = Some("Aviso curto".to_owned());
                    must.push("×");
                    must.push("Aviso curto");
                }
            }
            // Bottom panels take one frame to settle into their new height when the contents
            // grow to a second row. A notice or pending-changes text alone stays on one row and
            // must already be visible in the very first frame.
            let settle = if scenario >= 5 { 1 } else { 3 };
            for _ in 0..settle {
                frame_at(&mut app, &ctx, width, height);
            }
            let (bar, texts) = status_texts(&mut app, &ctx, width, height);
            for error in status_bar_errors(width, height, bar, &texts, &must) {
                failures.push(format!("{width}x{height} scenario {scenario}: {error}"));
            }
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!("T-51: {}", failures.join(" | ")).into())
    }
}

#[test]
fn plant_header_without_power_keeps_title_buttons_and_warning_clear() -> TestResult {
    let mut failures = Vec::new();
    for lesson in ["tank", "motor", "elevator", "parking"] {
        for (width, height) in [
            (800usize, 600usize),
            (840, 600),
            (880, 600),
            (900, 600),
            (920, 620),
            (1024, 620),
            (1366, 768),
        ] {
            let mut app = Workbench::from_lesson(lesson)?;
            let ctx = Context::default();
            Workbench::configure(&ctx);
            for _ in 0..4 {
                frame_at(&mut app, &ctx, width, height);
            }
            app.sim.inject("power", Some(Fault::PowerLoss))?;
            if app.sim.plant.powered() {
                failures.push(format!("{lesson}: power loss did not apply"));
                continue;
            }
            for _ in 0..3 {
                frame_at(&mut app, &ctx, width, height);
            }
            let shapes = frame_at(&mut app, &ctx, width, height);
            let Some(pane) = app.tutorial_anchors.plant else {
                failures.push(format!("{lesson} {width}x{height}: missing plant pane"));
                continue;
            };
            let name = app.editor.project.scenario()?.name.to_string();
            let header: Vec<(String, Rect, usize)> = shapes
                .iter()
                .filter_map(|item| match &item.shape {
                    egui::Shape::Text(text)
                        if item.clip_rect.top() >= pane.top() - 1.0
                            && item.clip_rect.bottom() <= pane.bottom() + 1.0
                            && item.clip_rect.left() >= pane.left() - 1.0
                            && item.clip_rect.right() <= pane.right() + 1.0 =>
                    {
                        let rect = text.visual_bounding_rect();
                        (rect.top() < pane.top() + 110.0)
                            .then(|| (text.galley.text().to_owned(), rect, text.galley.rows.len()))
                    }
                    _ => None,
                })
                .collect();
            let mut wanted: Vec<(&str, Rect)> = Vec::new();
            for label in ["Ampliar", "Visão elétrica", "Sem energia"] {
                let Some((_, rect, rows)) = header.iter().find(|(text, _, _)| text == label) else {
                    failures.push(format!(
                        "{lesson} {width}x{height}: missing {label:?} in plant header {header:?}"
                    ));
                    continue;
                };
                if *rows != 1 {
                    failures.push(format!(
                        "{lesson} {width}x{height}: {label:?} wrapped into {rows} rows at {rect:?}"
                    ));
                }
                if rect.left() < pane.left() - 0.5 || rect.right() > pane.right() + 0.5 {
                    failures.push(format!(
                        "{lesson} {width}x{height}: {label:?} {rect:?} outside plant pane {pane:?}"
                    ));
                }
                wanted.push((label, *rect));
            }
            match header.iter().find(|(text, _, _)| text == &name) {
                Some((_, rect, rows)) => {
                    if *rows > 2 {
                        failures.push(format!(
                            "{lesson} {width}x{height}: title {name:?} wrapped into {rows} rows"
                        ));
                    }
                    if rect.left() < pane.left() - 0.5 || rect.right() > pane.right() + 0.5 {
                        failures.push(format!(
                            "{lesson} {width}x{height}: title {name:?} {rect:?} outside pane {pane:?}"
                        ));
                    }
                    wanted.push(("title", *rect));
                }
                None => failures.push(format!(
                    "{lesson} {width}x{height}: missing title {name:?} in plant header {header:?}"
                )),
            }
            for i in 0..wanted.len() {
                for j in i + 1..wanted.len() {
                    let (a, ar) = wanted[i];
                    let (b, br) = wanted[j];
                    let overlap = texts_overlap(ar, br);
                    if overlap > 0.5 {
                        failures.push(format!(
                            "{lesson} {width}x{height}: {a} {ar:?} overlaps {b} {br:?} by {overlap:.1}px"
                        ));
                    }
                }
            }
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!("T-52: {}", failures.join(" | ")).into())
    }
}

fn rendered_text_rect(shapes: &[egui::epaint::ClippedShape], needle: &str) -> Option<Rect> {
    fn walk(shape: &egui::Shape, needle: &str, found: &mut Option<Rect>) {
        if found.is_some() {
            return;
        }
        match shape {
            egui::Shape::Text(t) if t.galley.text() == needle => {
                *found = Some(t.visual_bounding_rect());
            }
            egui::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, needle, found);
                }
            }
            _ => {}
        }
    }
    let mut found = None;
    for clipped in shapes {
        walk(&clipped.shape, needle, &mut found);
    }
    found
}

#[test]
fn watch_table_degrades_with_scroll_below_600x400() -> TestResult {
    for (w, h) in [
        (600usize, 400usize),
        (590, 390),
        (560, 360),
        (480, 320),
        (420, 300),
    ] {
        let mut app = Workbench::from_lesson("tank")?;
        let ctx = Context::default();
        Workbench::configure(&ctx);
        app.reveal(Pane::Watch);
        for _ in 0..4 {
            frame_at(&mut app, &ctx, w, h);
        }
        let shapes = frame_at(&mut app, &ctx, w, h);
        assert!(
            has_text(&shapes, "Endereço ou símbolo"),
            "{w}x{h}: watch search row missing"
        );
        assert!(
            has_text(&shapes, "Limpar todos"),
            "{w}x{h}: watch clear button missing"
        );
        if w <= 480 {
            let rect = app
                .tutorial_anchors
                .watch_panel
                .ok_or_else(|| format!("{w}x{h}: missing watch panel rect"))?;
            assert!(
                rect.height() >= 100.0,
                "{w}x{h}: watch panel must keep a usable height, got {rect:?}"
            );
            assert!(
                rect.top() >= 0.0 && rect.bottom() <= h as f32,
                "{w}x{h}: expanded watch panel outside viewport: {rect:?}"
            );
        }
        // In a very short panel the table sits below the search row inside the same scroll:
        // rolling the panel brings the columns into view instead of hiding them for good.
        let mut found = None;
        for _ in 0..4 {
            let mut raw = viewport(w, h);
            raw.events = vec![
                egui::Event::PointerMoved(pos2(w as f32 / 2.0, h as f32 * 0.77)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, -80.0),
                    modifiers: egui::Modifiers::NONE,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                },
            ];
            let mut output = ctx.run_ui(raw, |ui| app.show(ui));
            output.textures_delta.clear();
            if let Some(rect) = rendered_text_rect(&output.shapes, "Símbolo") {
                found = Some(rect);
                break;
            }
        }
        let rect = found.ok_or(format!("{w}x{h}: watch table unreachable after scrolling"))?;
        assert!(
            rect.top() >= 0.0 && rect.bottom() <= h as f32,
            "{w}x{h}: watch header outside viewport: {rect:?}"
        );
    }
    Ok(())
}

#[test]
fn oscilloscope_has_time_base_trigger_capture_and_clear_trace() -> TestResult {
    use super::monitor::ScopeTrigger;
    let mut app = Workbench::from_lesson("motor")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    app.reveal(Pane::Trend);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let shapes = frame_at(&mut app, &ctx, 920, 620);
    for needle in ["Osciloscópio", "Janela", "Disparo", "Limpar traço", "Livre"] {
        assert!(
            has_text(&shapes, needle),
            "missing {needle:?} in oscilloscope toolbar"
        );
    }

    // Toolbar controls work through real clicks: time base and trigger mode.
    click(&mut app, &ctx, "5 s")?;
    click(&mut app, &ctx, "2 s")?;
    assert_eq!(app.scope_window_s, 2.0);
    click(&mut app, &ctx, "Livre")?;
    click(&mut app, &ctx, "Subida (0→1)")?;
    assert_eq!(app.scope_trigger, ScopeTrigger::Rising);
    assert!(app.scope_source.is_some());
    let shapes = frame_at(&mut app, &ctx, 920, 620);
    assert!(has_text(&shapes, "Canal"));
    assert!(has_text(&shapes, "Aguardando disparo"));

    // Time base: a fixed window follows virtual time.
    for _ in 0..10 {
        app.scan(false);
    }
    let (left, right, end) = app.scope_bounds();
    assert!((right - left - 2.0).abs() < 1e-6);
    assert!(left <= end + 1e-9 && end <= right + 1e-9);

    // Rising-edge trigger on START captures the first 0 -> 1.
    let start = *app.sim.links.get("start").ok_or("missing start link")?;
    app.scope_trigger = ScopeTrigger::Rising;
    app.scope_source = Some(start);
    app.scope_armed = true;
    app.control("start", Value::Bool(false));
    app.scan(false);
    assert!(app.scope_armed && app.scope_capture.is_none());
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Aguardando disparo"));
    app.control("start", Value::Bool(true));
    app.scan(false);
    let captured = app.scope_capture.ok_or("rising edge did not trigger")?;
    assert!(!app.scope_armed);

    // The trace freezes at the capture while the PLC keeps scanning.
    let scans = app.sim.plc.clock.scans;
    app.scan(false);
    assert_eq!(app.sim.plc.clock.scans, scans + 1);
    assert_eq!(app.scope_capture, Some(captured));
    let (left, right, _) = app.scope_bounds();
    assert!(left <= captured && captured <= right);
    assert!((right - left - 2.0).abs() < 1e-6);
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Disparado em"));

    // Re-arming and switching to a falling edge captures the next 1 -> 0.
    app.scope_trigger = ScopeTrigger::Falling;
    app.scope_capture = None;
    app.scope_armed = true;
    app.control("start", Value::Bool(false));
    app.scan(false);
    assert!(app.scope_capture.is_some());
    assert!(!app.scope_armed);

    // Clearing the trace drops the samples without touching the running PLC.
    app.scope_trigger = ScopeTrigger::Rising;
    click(&mut app, &ctx, "Limpar traço")?;
    assert!(app.history.values().all(|points| points.is_empty()));
    assert!(app.scope_capture.is_none());
    assert!(app.scope_armed);
    assert_eq!(app.sim.plc.mode(), Mode::Run);
    // Digital channels are drawn as square steps; analog channels keep linear samples.
    let data = VecDeque::from([[0.0, 0.0], [1.0, 0.0], [2.0, 1.0], [3.0, 1.0], [4.0, 0.0]]);
    let steps = super::monitor::scope_points(&data, 1.0, 3.0, true);
    assert_eq!(
        steps,
        vec![
            [0.0, 0.0],
            [1.0, 0.0],
            [2.0, 0.0],
            [2.0, 1.0],
            [3.0, 1.0],
            [4.0, 1.0],
            [4.0, 0.0]
        ]
    );
    let linear = super::monitor::scope_points(&data, 1.0, 3.0, false);
    assert_eq!(
        linear,
        vec![[0.0, 0.0], [1.0, 0.0], [2.0, 1.0], [3.0, 1.0], [4.0, 0.0]]
    );
    Ok(())
}

#[test]
fn frozen_oscilloscope_trace_survives_ring_buffer_rollover() -> TestResult {
    use super::monitor::{ScopeTrigger, scope_points};
    let mut app = Workbench::from_lesson("tank")?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    app.reveal(Pane::Trend);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let start = *app.sim.links.get("start").ok_or("missing start link")?;
    let analog = *app
        .history
        .keys()
        .find(|a| a.area.kind() != DataType::Bool)
        .ok_or("tank has no analog watched channel")?;
    app.plotted.clear();
    app.plotted.insert(start);
    app.plotted.insert(analog);
    app.scope_window_s = 5.0;

    // Run enough scans to have a visible trace on both channels, then capture a rising edge.
    for _ in 0..40 {
        app.scan(false);
    }
    app.scope_trigger = ScopeTrigger::Rising;
    app.scope_source = Some(start);
    app.scope_armed = true;
    app.control("start", Value::Bool(false));
    app.scan(false);
    app.control("start", Value::Bool(true));
    app.scan(false);
    let captured = app.scope_capture.ok_or("rising edge did not trigger")?;
    assert!(
        !app.scope_frozen.is_empty(),
        "trigger must freeze a snapshot"
    );

    // Let the live ring buffer roll far past the capture, losing every point at/before it.
    for _ in 0..1600 {
        app.scan(false);
    }
    let live_start = app
        .history
        .get(&start)
        .ok_or("missing live start history")?;
    assert_eq!(live_start.len(), 1500);
    assert!(
        live_start.front().is_some_and(|point| point[0] > captured),
        "live ring buffer should have rolled past the capture: front={:?} captured={captured} len={}",
        live_start.front(),
        live_start.len()
    );

    // The frozen trace still has >= 2 points in the captured window for digital and analog.
    let (left, right, _) = app.scope_bounds();
    assert!(left <= captured && captured <= right);
    for (address, digital) in [(start, true), (analog, false)] {
        let frozen = app
            .scope_history(address)
            .ok_or("frozen channel snapshot missing after rollover")?;
        assert!(
            !frozen.is_empty(),
            "frozen history was cleared by live rollover"
        );
        let points = scope_points(frozen, left, right, digital);
        assert!(
            points.len() >= 2,
            "frozen trace needs at least 2 visible points for {address:?}, got {}",
            points.len()
        );
        assert!(
            points.iter().all(|point| point[0] <= captured + 1e-9),
            "frozen snapshot must not include post-trigger samples"
        );
        assert!(
            points
                .iter()
                .any(|point| (point[0] - captured).abs() < 1e-9),
            "frozen snapshot should include the trigger instant"
        );
    }
    let shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&shapes, "Disparado em"));

    // Rearmar clears the snapshot and goes back to live data.
    click(&mut app, &ctx, "Rearmar")?;
    assert!(app.scope_capture.is_none());
    assert!(app.scope_frozen.is_empty());
    assert!(app.scope_armed);
    assert!(
        app.scope_history(start)
            .and_then(|history| history.back())
            .is_some_and(|point| point[0] > captured)
    );
    Ok(())
}

#[test]
fn lesson_screen_validates_blank_then_reference_solution_and_shows_hints() -> TestResult {
    let entry = clp_scenario::lesson::find("partida_direta").ok_or("missing partida_direta")?;
    let spec = entry.spec()?;
    let scenario_count = spec.cenarios_teste.len();
    let mut app = Workbench::new(spec.starter()?)?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    app.open_lesson_screen();
    for _ in 0..4 {
        frame(&mut app, &ctx, vec![]);
    }
    assert_eq!(
        app.lesson_screen.selected.as_deref(),
        Some("partida_direta")
    );
    let texts: Vec<String> = frame(&mut app, &ctx, vec![])
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect();
    for expected in [
        "Tela de aulas",
        "Validar Solução",
        "Praticar do zero",
        "Abrir solução",
        "Cenários de teste",
    ] {
        assert!(
            texts.iter().any(|text| text.contains(expected)),
            "missing {expected:?} in {texts:?}"
        );
    }

    click(&mut app, &ctx, "Validar Solução")?;
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let (outcomes, all_passed) = {
        let result = app
            .lesson_screen
            .result
            .as_ref()
            .ok_or("missing validation result")?;
        (result.outcomes.len(), result.all_passed)
    };
    assert_eq!(outcomes, scenario_count);
    assert!(!all_passed, "blank starter must fail the challenge");
    assert!(
        app.lesson_screen
            .result
            .as_ref()
            .is_some_and(|result| result.outcomes.iter().all(|outcome| !outcome.passed))
    );
    assert!(!app.progress.stars.contains_key("partida_direta"));
    let failed_texts: Vec<String> = frame(&mut app, &ctx, vec![])
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect();
    assert!(
        failed_texts.iter().any(|text| text == "FALHOU"),
        "{failed_texts:?}"
    );
    assert!(
        failed_texts.iter().any(|text| text.contains("Pedir dica")),
        "failed scenario should offer hints: {failed_texts:?}"
    );
    assert!(
        failed_texts.iter().any(|text| text.contains("esperado:")),
        "failed scenario should show structured expected conditions: {failed_texts:?}"
    );
    assert!(
        failed_texts.iter().any(|text| text.contains("observado:")),
        "failed scenario should show structured observed values: {failed_texts:?}"
    );

    click(&mut app, &ctx, "Pedir dica")?;
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    let hint_texts: Vec<String> = frame(&mut app, &ctx, vec![])
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect();
    assert!(
        hint_texts.iter().any(|text| text.starts_with("Dica 1: ")),
        "{hint_texts:?}"
    );

    click(&mut app, &ctx, "Abrir solução")?;
    for _ in 0..4 {
        frame(&mut app, &ctx, vec![]);
    }
    assert!(
        app.lesson_screen.result.is_none(),
        "opening the solution clears the old validation"
    );
    click(&mut app, &ctx, "Validar Solução")?;
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let result = app
        .lesson_screen
        .result
        .as_ref()
        .ok_or("missing solution validation result")?;
    assert!(
        result.all_passed,
        "reference solution must pass: {result:?}"
    );
    assert!(result.outcomes.iter().all(|outcome| outcome.passed));
    assert!(result.stars >= 1);
    assert!(
        app.progress
            .stars
            .get("partida_direta")
            .copied()
            .unwrap_or(0)
            >= 1
    );
    let passed_texts: Vec<String> = frame(&mut app, &ctx, vec![])
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect();
    assert!(
        passed_texts.iter().any(|text| text == "PASSOU"),
        "{passed_texts:?}"
    );
    assert!(
        passed_texts
            .iter()
            .any(|text| text.contains("cenários passaram")),
        "{passed_texts:?}"
    );

    app.lesson_screen.hint_level = 1;
    app.validate_lesson_solution();
    assert_eq!(
        app.lesson_screen.result.as_ref().map(|result| result.stars),
        Some(2),
        "one opened hint must cost one star through the official engine"
    );
    app.lesson_screen.hint_level = 2;
    app.validate_lesson_solution();
    assert_eq!(
        app.lesson_screen.result.as_ref().map(|result| result.stars),
        Some(1),
        "two or more hints cap the award at one star"
    );
    assert_eq!(
        app.progress.stars.get("partida_direta").copied(),
        Some(3),
        "progress keeps the best stars seen"
    );

    click(&mut app, &ctx, "Praticar do zero")?;
    for _ in 0..4 {
        frame(&mut app, &ctx, vec![]);
    }
    assert!(
        app.exercise.is_some(),
        "Praticar do zero enters exercise mode"
    );
    assert!(app.editor.project.program.rungs.is_empty());
    assert_eq!(
        lesson_screen::identify_lesson(&app.editor.project),
        Some("partida_direta")
    );
    Ok(())
}

#[test]
fn lesson_screen_practice_from_zero_clears_starter_program_and_keeps_setup() -> TestResult {
    let entry = clp_scenario::lesson::find("01_partida_direta_selo")
        .ok_or("missing track lesson 01_partida_direta_selo")?;
    let spec = entry.spec()?;
    let starter = spec.starter()?;
    assert!(
        !starter.program.rungs.is_empty(),
        "the track lesson ships starter code, so the old button would not blank it"
    );
    let expected = spec.practice_starter_in(starter.profile.clone())?;
    assert!(expected.program.rungs.is_empty());
    assert_eq!(expected.tags, starter.tags);
    assert_eq!(expected.wiring, starter.wiring);

    let mut app = Workbench::new(starter)?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    app.open_lesson_screen();
    for _ in 0..4 {
        frame(&mut app, &ctx, vec![]);
    }
    click(&mut app, &ctx, "Praticar do zero")?;
    for _ in 0..4 {
        frame(&mut app, &ctx, vec![]);
    }
    assert!(
        app.exercise.is_some(),
        "Praticar do zero enters exercise mode"
    );
    assert!(
        app.editor.project.program.rungs.is_empty(),
        "Praticar do zero must clear the lesson starter program"
    );
    assert!(
        app.editor
            .project
            .st
            .as_deref()
            .unwrap_or_default()
            .trim()
            .is_empty(),
        "Praticar do zero must also leave no Structured Text starter"
    );
    assert_eq!(
        app.editor.project, expected,
        "practice keeps plant, panel, wiring, tags and profile while blanking the program"
    );
    assert_eq!(
        lesson_screen::identify_lesson(&app.editor.project),
        Some("01_partida_direta_selo")
    );
    Ok(())
}

#[test]
fn lesson_screen_defaults_to_track_and_validates_track_lesson() -> TestResult {
    let entry =
        clp_scenario::lesson::find("01_partida_direta_selo").ok_or("missing track lesson")?;
    let spec = entry.spec()?;
    let mut app = Workbench::new(spec.starter()?)?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    app.open_lesson_screen();
    for _ in 0..4 {
        frame(&mut app, &ctx, vec![]);
    }
    assert_eq!(
        app.lesson_screen.selected.as_deref(),
        Some("01_partida_direta_selo")
    );
    let texts: Vec<String> = frame(&mut app, &ctx, vec![])
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect();
    assert!(
        texts.iter().any(|text| text == "Partida direta com selo"),
        "{texts:?}"
    );
    assert!(
        texts.iter().any(|text| text == "Ver todas as aulas"),
        "track view should offer the full catalog: {texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text == "Partida direta"),
        "track view should hide converted lessons by default: {texts:?}"
    );

    click(&mut app, &ctx, "Validar Solução")?;
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    assert!(
        app.lesson_screen
            .result
            .as_ref()
            .is_some_and(|result| !result.all_passed),
        "incomplete track starter must fail its scenarios"
    );
    click(&mut app, &ctx, "Abrir solução")?;
    for _ in 0..4 {
        frame(&mut app, &ctx, vec![]);
    }
    click(&mut app, &ctx, "Validar Solução")?;
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let result = app
        .lesson_screen
        .result
        .as_ref()
        .ok_or("missing track validation result")?;
    assert!(
        result.all_passed,
        "track reference solution must pass: {result:?}"
    );
    assert_eq!(result.stars, 3);
    assert_eq!(
        app.progress.stars.get("01_partida_direta_selo").copied(),
        Some(3)
    );

    click(&mut app, &ctx, "Ver todas as aulas")?;
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    click(&mut app, &ctx, "Partida direta")?;
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    assert_eq!(app.lesson_screen.selected.as_deref(), Some("motor"));
    Ok(())
}

#[test]
fn lesson_screen_lists_catalog_and_switches_lessons() -> TestResult {
    let spec = clp_scenario::lesson::find("partida_direta")
        .ok_or("missing partida_direta")?
        .spec()?;
    let mut app = Workbench::new(spec.starter()?)?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    app.open_lesson_screen();
    for _ in 0..4 {
        frame(&mut app, &ctx, vec![]);
    }
    click(&mut app, &ctx, "Partida direta")?;
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    assert_eq!(app.lesson_screen.selected.as_deref(), Some("motor"));
    assert!(app.lesson_screen.result.is_none());
    let texts: Vec<String> = frame(&mut app, &ctx, vec![])
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect();
    assert!(
        texts.iter().any(|text| text.contains("Cenários de teste")),
        "{texts:?}"
    );
    Ok(())
}

#[test]
fn call_stack_panel_lists_frames_and_jumps_to_caller_rung() -> TestResult {
    let mut project = Project::free("Pilha de chamadas", "siemens")?;
    project.program = "\
NO($ON) CALL(outer)
SUBROUTINE(outer)
NO($ON) CALL(inner)
END()
SUBROUTINE(inner)
ADD(MW0, 1, MW0)
END()"
        .parse::<Diagram>()?;
    let mut app = Workbench::new(project)?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    let all_commands = palette::all_commands();
    let commands = palette::filter_commands(&all_commands, "pilha de chamadas");
    assert!(
        commands.iter().any(|command| matches!(
            command.action,
            palette::CommandAction::Panel(Pane::CallStack)
        )),
        "call stack missing from Ctrl+K"
    );
    assert!(
        clp_scenario::features::find("painel_pilha_chamadas")?.is_some(),
        "call stack feature card missing"
    );
    assert!(!app.is_pane_visible(Pane::CallStack));
    app.execute_command(&ctx, palette::CommandAction::Panel(Pane::CallStack));
    assert!(app.is_pane_active(Pane::CallStack));
    let texts = all_rendered_texts(&frame(&mut app, &ctx, vec![]));
    assert!(texts.iter().any(|text| text == "Pilha de chamadas"));
    assert!(
        texts.iter().any(|text| text.contains("Sem chamada ativa")),
        "{texts:?}"
    );

    app.sim.plc.breakpoints.insert(5);
    app.editor.selected = Cursor::root(5, 0);
    app.scan(false);
    assert_eq!(app.sim.plc.breakpoint(), Some(5));
    let shapes = frame(&mut app, &ctx, vec![]);
    let texts = all_rendered_texts(&shapes);
    for expected in ["Pilha de chamadas", "Main", "outer", "inner"] {
        assert!(
            texts.iter().any(|text| text == expected),
            "missing {expected}: {texts:?}"
        );
    }
    assert!(
        texts.iter().any(|text| text.contains("chamada rede 3")),
        "{texts:?}"
    );
    assert!(
        texts.iter().any(|text| text.contains("retorno rede 4")),
        "{texts:?}"
    );
    assert!(
        texts.iter().any(|text| text.contains("atual rede 6")),
        "{texts:?}"
    );
    assert_eq!(app.editor.selected.rung, 5);
    let narrow = frame_at(&mut app, &ctx, 420, 600);
    let narrow_texts = all_rendered_texts(&narrow);
    assert!(
        narrow_texts.iter().any(|text| text == "Pilha de chamadas"),
        "{narrow_texts:?}"
    );
    assert!(
        narrow_texts.iter().any(|text| text == "Main"),
        "{narrow_texts:?}"
    );
    click_lowest(&mut app, &ctx, "outer")?;
    assert_eq!(app.editor.selected.rung, 2);
    assert!(app.page == Page::Ladder);
    Ok(())
}

#[test]
fn debug_step_commands_menu_palette_shortcuts_and_feature_cards() -> TestResult {
    let mut project = Project::free("Passo depurado", "siemens")?;
    project.program = "\
NO($ON) CALL(outer)
SUBROUTINE(outer)
NO($ON) CALL(inner)
ADD(MW0, 1, MW0)
END()
SUBROUTINE(inner)
ADD(MW0, 1, MW0)
END()"
        .parse::<Diagram>()?;
    let mut app = Workbench::new(project)?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }

    let all_commands = palette::all_commands();
    for (query, shortcut, card, action) in [
        (
            "entrar na rotina",
            "F11",
            "passo_entrar",
            palette::CommandAction::StepInto,
        ),
        (
            "pular chamada",
            "Ctrl+F10",
            "passo_pular",
            palette::CommandAction::StepOver,
        ),
        (
            "sair da rotina",
            "Shift+F11",
            "passo_sair",
            palette::CommandAction::StepOut,
        ),
    ] {
        let commands = palette::filter_commands(&all_commands, query);
        assert!(
            commands
                .iter()
                .any(|command| command.shortcut == shortcut && command.action == action),
            "palette missing {query} with {shortcut}: {:?}",
            commands
                .iter()
                .map(|c| (&c.title, c.shortcut))
                .collect::<Vec<_>>()
        );
        assert!(
            clp_scenario::features::find(card)?.is_some(),
            "feature card {card} missing"
        );
    }
    assert_eq!(
        cards_view::feature_for_command(&palette::CommandAction::StepInto),
        Some("passo_entrar")
    );
    assert_eq!(
        cards_view::feature_for_command(&palette::CommandAction::StepOver),
        Some("passo_pular")
    );
    assert_eq!(
        cards_view::feature_for_command(&palette::CommandAction::StepOut),
        Some("passo_sair")
    );

    // Outside a paused scan the command is idle and logs an explanation.
    app.execute_command(&ctx, palette::CommandAction::StepInto);
    assert!(
        app.logs
            .front()
            .is_some_and(|entry| entry.text.contains("Pause num ponto de parada")),
        "{:?}",
        app.logs.front().map(|entry| entry.text.clone())
    );
    assert!(!app.sim.plc.can_debug_step());

    let outer = app
        .sim
        .plc
        .program
        .routines
        .iter()
        .find(|routine| !routine.transparent && routine.name == "outer")
        .ok_or("missing outer routine")?
        .entry;
    let outer_source = app
        .sim
        .plc
        .program
        .networks
        .get(outer)
        .ok_or("missing outer entry")?
        .source;
    let inner = app
        .sim
        .plc
        .program
        .routines
        .iter()
        .find(|routine| !routine.transparent && routine.name == "inner")
        .ok_or("missing inner routine")?
        .entry;
    let inner_source = app
        .sim
        .plc
        .program
        .networks
        .get(inner)
        .ok_or("missing inner entry")?
        .source;
    let main_source = app
        .sim
        .plc
        .program
        .networks
        .first()
        .ok_or("missing main network")?
        .source;
    app.sim.plc.breakpoints.insert(main_source);
    app.scan(false);
    assert_eq!(app.sim.plc.breakpoint(), Some(main_source));
    assert!(app.sim.plc.can_debug_step());

    let depressed = |key: Key, modifiers: egui::Modifiers, pressed: bool| egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    };
    let send = |app: &mut Workbench, key: Key, modifiers: egui::Modifiers| {
        frame(
            app,
            &ctx,
            vec![
                depressed(key, modifiers, true),
                depressed(key, modifiers, false),
            ],
        );
    };

    // F11 = Entrar: stops before the called routine entry and shows it in the stack panel.
    send(&mut app, Key::F11, egui::Modifiers::NONE);
    assert!(app.sim.plc.step_paused());
    assert_eq!(app.editor.selected.rung, outer_source);
    let frames = app.sim.plc.call_stack();
    assert_eq!(
        frames
            .iter()
            .map(|f| f.routine.as_deref())
            .collect::<Vec<_>>(),
        vec![None, Some("outer")]
    );
    assert_eq!(frames[1].source, Some(outer_source));

    // F11 again enters the inner routine.
    send(&mut app, Key::F11, egui::Modifiers::NONE);
    let frames = app.sim.plc.call_stack();
    assert_eq!(
        frames
            .iter()
            .map(|f| f.routine.as_deref())
            .collect::<Vec<_>>(),
        vec![None, Some("outer"), Some("inner")]
    );
    assert_eq!(app.editor.selected.rung, inner_source);

    // Shift+F11 = Sair: runs the rest of inner and stops back in outer.
    send(&mut app, Key::F11, egui::Modifiers::SHIFT);
    let frames = app.sim.plc.call_stack();
    assert_eq!(
        frames
            .iter()
            .map(|f| f.routine.as_deref())
            .collect::<Vec<_>>(),
        vec![None, Some("outer")]
    );
    let mw0 = app.sim.profile.address("MW0")?;
    assert_eq!(app.sim.plc.memory.image(mw0)?, Value::Int(1));

    // Ctrl+F10 = Pular: advances outer's ADD and stays in outer before its RET.
    send(&mut app, Key::F10, egui::Modifiers::COMMAND);
    assert_eq!(app.sim.plc.memory.image(mw0)?, Value::Int(2));
    assert!(!app.sim.plc.call_stack().is_empty());

    // Shift+F11 on outer returns to Main and completes the scan.
    send(&mut app, Key::F11, egui::Modifiers::SHIFT);
    assert!(app.sim.plc.call_stack().is_empty());
    assert_eq!(app.sim.plc.clock.scans, 1);
    assert_eq!(app.sim.plc.mode(), Mode::Run);

    // The Depurar menu exposes the three commands with their shortcuts.
    click(&mut app, &ctx, "Depurar")?;
    let texts = all_rendered_texts(&frame(&mut app, &ctx, vec![]));
    for expected in [
        "Entrar na rotina",
        "Pular chamada",
        "Sair da rotina",
        "F11",
        "Ctrl+F10",
        "Shift+F11",
    ] {
        assert!(
            texts.iter().any(|text| text == expected),
            "missing {expected} in Depurar menu: {texts:?}"
        );
    }
    Ok(())
}
