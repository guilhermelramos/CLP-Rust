use super::*;
use eframe::Storage;
use egui::{Context, RawInput, Rect, pos2};
use std::{collections::HashMap, error::Error};

type TestResult = Result<(), Box<dyn Error>>;

#[derive(Default)]
struct MemoryStorage(HashMap<String, String>);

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

fn app() -> Result<Workbench, Box<dyn Error>> {
    Ok(Workbench::from_lesson("tank")?)
}

fn frame(app: &mut Workbench, ctx: &Context, events: Vec<egui::Event>) -> usize {
    let mut raw = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 880.0))),
        ..Default::default()
    };
    raw.events = events;
    let mut output = ctx.run_ui(raw, |ui| app.show(ui));
    output.textures_delta.clear();
    output.shapes.len()
}

fn ctrl(key: Key) -> Vec<egui::Event> {
    [true, false]
        .into_iter()
        .map(|pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        })
        .collect()
}

fn panes_of(app: &Workbench) -> Vec<Pane> {
    let mut panes: Vec<Pane> = app
        .panels
        .tree
        .as_ref()
        .map(|tree| reachable_panes(tree).into_iter().map(|(_, p)| p).collect())
        .unwrap_or_default();
    panes.sort();
    panes
}

#[test]
fn default_layout_keeps_the_classic_arrangement() -> TestResult {
    let app = app()?;
    let mut all: Vec<Pane> = Pane::OPTIONAL.to_vec();
    all.push(Pane::Editor);
    all.sort();
    assert_eq!(panes_of(&app), all, "every panel exactly once");
    for pane in [
        Pane::Editor,
        Pane::Plant,
        Pane::Io,
        Pane::Faults,
        Pane::Tags,
        Pane::Properties,
        Pane::Trend,
        Pane::Bits,
        Pane::Watch,
        Pane::Events,
        Pane::Exercise,
    ] {
        assert!(app.is_pane_visible(pane), "{pane:?} starts visible");
    }
    assert!(
        !app.is_pane_visible(Pane::Xref),
        "cross reference starts hidden"
    );
    assert!(app.is_pane_active(Pane::Plant) && app.is_pane_active(Pane::Trend));
    assert!(!app.is_pane_active(Pane::Tags));
    Ok(())
}

#[test]
fn hide_minimize_and_reveal_never_lose_a_panel() -> TestResult {
    let mut app = app()?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    app.hide_panel(Pane::Events);
    app.minimize_panel(Pane::Bits);
    app.hide_panel(Pane::Editor);
    frame(&mut app, &ctx, vec![]);
    assert!(
        app.is_pane_visible(Pane::Editor),
        "the editor cannot be hidden"
    );
    assert!(!app.is_pane_visible(Pane::Events));
    assert!(!app.is_pane_visible(Pane::Bits));
    assert!(app.has_minimized_panels());
    assert_eq!(panes_of(&app).len(), Pane::OPTIONAL.len() + 1);

    app.reveal(Pane::Bits);
    app.reveal(Pane::Events);
    assert!(!app.has_minimized_panels());
    assert!(app.is_pane_active(Pane::Bits) || app.is_pane_active(Pane::Events));
    app.reveal(Pane::Events);
    assert!(app.is_pane_active(Pane::Events));
    frame(&mut app, &ctx, vec![]);
    assert!(app.is_pane_active(Pane::Events));
    Ok(())
}

#[test]
fn a_whole_group_can_be_hidden_and_comes_back() -> TestResult {
    let mut app = app()?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for pane in Pane::OPTIONAL {
        app.hide_panel(pane);
    }
    assert!(frame(&mut app, &ctx, vec![]) > 25);
    app.reveal(Pane::Tags);
    assert!(app.is_pane_active(Pane::Tags));
    frame(&mut app, &ctx, vec![]);
    assert!(app.is_pane_active(Pane::Tags));
    Ok(())
}

#[test]
fn focus_does_not_resurrect_a_hidden_panel() -> TestResult {
    let mut app = app()?;
    app.hide_panel(Pane::Bits);
    app.focus(Pane::Bits);
    assert!(!app.is_pane_visible(Pane::Bits));
    app.focus(Pane::Watch);
    assert!(app.is_pane_active(Pane::Watch));
    Ok(())
}

#[test]
fn restoring_the_default_layout_brings_everything_back() -> TestResult {
    let mut app = app()?;
    app.hide_panel(Pane::Trend);
    app.minimize_panel(Pane::Tags);
    app.reveal(Pane::Xref);
    app.restore_default_layout();
    assert!(app.is_pane_active(Pane::Trend));
    assert!(app.is_pane_visible(Pane::Tags));
    assert!(!app.is_pane_visible(Pane::Xref));
    assert!(!app.has_minimized_panels());
    Ok(())
}

#[test]
fn requests_made_while_drawing_wait_for_the_frame_end() -> TestResult {
    let mut app = app()?;
    app.panels.tree = None;
    app.reveal(Pane::Xref);
    assert_eq!(app.panels.pending.len(), 1);
    app.panels.tree = Some(default_tree());
    app.panels.drain();
    assert!(app.is_pane_active(Pane::Xref));
    Ok(())
}

#[test]
fn layout_round_trips_through_the_storage() -> TestResult {
    let mut app = app()?;
    app.hide_panel(Pane::Events);
    app.minimize_panel(Pane::Bits);
    app.reveal(Pane::Xref);
    app.reveal(Pane::Properties);
    let mut storage = MemoryStorage::default();
    app.save_layout(&mut storage);
    assert!(storage.0.contains_key(LAYOUT_KEY));

    let mut next = self::app()?;
    next.restore_layout(Some(&storage));
    assert_eq!(next.panels.tree, app.panels.tree);
    assert_eq!(next.panels.minimized, app.panels.minimized);
    assert!(next.is_pane_active(Pane::Properties));
    assert!(next.is_pane_visible(Pane::Xref));
    assert!(!next.is_pane_visible(Pane::Events));
    assert!(next.has_minimized_panels());
    Ok(())
}

#[test]
fn damaged_or_foreign_layouts_keep_the_default() -> TestResult {
    let mut app = app()?;
    let default = app.panels.tree.clone();
    for text in [
        "",
        "not ron at all",
        "(version: 99, tree: (), minimized: [])",
        "(version: 1, tree: (id: 1), minimized: [])",
    ] {
        let mut storage = MemoryStorage::default();
        storage.set_string(LAYOUT_KEY, text.to_owned());
        app.restore_layout(Some(&storage));
        assert_eq!(app.panels.tree, default, "{text:?}");
    }
    app.restore_layout(None);
    assert_eq!(app.panels.tree, default);
    Ok(())
}

#[test]
fn a_layout_with_a_duplicated_or_missing_editor_is_refused() -> TestResult {
    let mut duplicated =
        Tree::new_vertical(egui::Id::NULL.with("t"), vec![Pane::Editor, Pane::Editor]);
    assert!(!repair(&mut duplicated));
    let mut no_editor = Tree::new_tabs(egui::Id::NULL.with("t"), vec![Pane::Plant]);
    assert!(!repair(&mut no_editor));
    Ok(())
}

#[test]
fn a_layout_that_misses_a_panel_gets_it_back_hidden() -> TestResult {
    let mut tree = Tree::new_horizontal(egui::Id::NULL.with("t"), vec![Pane::Editor, Pane::Plant]);
    assert!(repair(&mut tree));
    let panes: Vec<Pane> = reachable_panes(&tree).into_iter().map(|(_, p)| p).collect();
    for pane in Pane::OPTIONAL {
        assert!(panes.contains(&pane), "{pane:?} was added");
    }
    let hidden = |pane| {
        tree.tiles
            .find_pane(&pane)
            .is_some_and(|id| !tree.is_visible(id))
    };
    assert!(hidden(Pane::Xref) && hidden(Pane::Events));
    assert!(!hidden(Pane::Plant));
    Ok(())
}

#[test]
fn control_digits_toggle_the_main_panels() -> TestResult {
    let mut app = app()?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    frame(&mut app, &ctx, vec![]);
    // Ctrl+3: Tags is behind the Plant tab, so the first press shows it and the second hides it.
    assert!(!app.is_pane_active(Pane::Tags));
    frame(&mut app, &ctx, ctrl(Key::Num3));
    assert!(app.is_pane_active(Pane::Tags));
    frame(&mut app, &ctx, ctrl(Key::Num3));
    assert!(!app.is_pane_visible(Pane::Tags));
    frame(&mut app, &ctx, ctrl(Key::Num3));
    assert!(app.is_pane_active(Pane::Tags));
    assert!(app.is_pane_active(Pane::Instructions));
    frame(&mut app, &ctx, ctrl(Key::Num2));
    assert!(!app.is_pane_visible(Pane::Instructions));
    frame(&mut app, &ctx, ctrl(Key::Num2));
    assert!(app.is_pane_active(Pane::Instructions));
    assert!(!app.diagnostics_open());
    frame(&mut app, &ctx, ctrl(Key::Num8));
    assert!(app.diagnostics_open());
    frame(&mut app, &ctx, ctrl(Key::Num8));
    assert!(!app.diagnostics_open());
    Ok(())
}

#[test]
fn opening_another_project_keeps_the_user_layout() -> TestResult {
    let mut app = app()?;
    app.hide_panel(Pane::Events);
    app.minimize_panel(Pane::Tags);
    assert!(app.load(LESSONS[1].project()?, None));
    assert!(!app.is_pane_visible(Pane::Events));
    assert!(!app.is_pane_visible(Pane::Tags));
    assert!(app.has_minimized_panels());
    Ok(())
}

#[test]
fn the_cross_reference_panel_draws_with_a_program() -> TestResult {
    let mut app = app()?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    app.reveal(Pane::Xref);
    for _ in 0..3 {
        assert!(frame(&mut app, &ctx, vec![]) > 25);
    }
    assert!(app.is_pane_active(Pane::Xref));
    Ok(())
}

#[test]
fn saved_layouts_are_written_with_the_current_version() -> TestResult {
    let app = app()?;
    let text = app.layout_text().ok_or("layout must serialize")?;
    assert!(
        text.contains("version:1") || text.contains("version: 1"),
        "{text}"
    );
    Ok(())
}

/// Puts Events beside the other monitor tabs instead of inside them.
fn split_events_beside_monitors(app: &mut Workbench) -> Option<()> {
    let tree = app.panels.tree.as_mut()?;
    let root = tree.root()?;
    let events = tree.tiles.find_pane(&Pane::Events)?;
    let tabs = tree.tiles.parent_of(events)?;
    let row = tree.tiles.insert_horizontal_tile(Vec::new());
    tree.move_tile_to_container(tabs, row, 0, false);
    tree.move_tile_to_container(events, row, 1, false);
    tree.move_tile_to_container(row, root, 1, false);
    Some(())
}

/// Puts Exercise beside the other monitor tabs with a chosen share of the bottom row.
fn split_exercise_beside_monitors(app: &mut Workbench, share: f32) -> Option<()> {
    let tree = app.panels.tree.as_mut()?;
    let root = tree.root()?;
    let exercise = tree.tiles.find_pane(&Pane::Exercise)?;
    let tabs = tree.tiles.parent_of(exercise)?;
    let row = tree.tiles.insert_horizontal_tile(Vec::new());
    tree.move_tile_to_container(tabs, row, 0, false);
    tree.move_tile_to_container(exercise, row, 1, false);
    tree.move_tile_to_container(row, root, 1, false);
    set_shares(
        &mut tree.tiles,
        row,
        &[(tabs, 1.0 - share), (exercise, share)],
    );
    Some(())
}

#[test]
fn narrow_saved_exercise_panel_wraps_inner_tabs_without_overlap() -> TestResult {
    for (label_ctx, width, share) in [
        ("310px", 920, 0.34),
        ("300px", 920, 0.30),
        ("220px", 920, 0.22),
        ("180px", 920, 0.18),
    ] {
        let mut source = Workbench::from_lesson("tank")?;
        source.reveal(Pane::Exercise);
        split_exercise_beside_monitors(&mut source, share).ok_or("split failed")?;
        let mut storage = MemoryStorage::default();
        source.save_layout(&mut storage);
        let mut restored = Workbench::from_lesson("tank")?;
        restored.restore_layout(Some(&storage));
        restored.reveal(Pane::Exercise);
        restored.exercise_subtab = ExerciseTab::Scenario;
        let ctx = Context::default();
        Workbench::configure(&ctx);
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(
                pos2(0.0, 0.0),
                vec2(width as f32, 620.0),
            )),
            ..Default::default()
        };
        let mut shapes = Vec::new();
        for _ in 0..3 {
            let mut output = ctx.run_ui(raw.clone(), |ui| restored.show(ui));
            output.textures_delta.clear();
            shapes = output.shapes;
        }
        let texts: Vec<(String, Rect)> = shapes
            .iter()
            .filter_map(|item| match &item.shape {
                egui::Shape::Text(text) => {
                    let value = text.galley.text().to_owned();
                    matches!(
                        value.as_str(),
                        "Verificar e dicas" | "Caça-falhas" | "Cenário" | "Mini-aula"
                    )
                    .then(|| (value, text.visual_bounding_rect()))
                }
                _ => None,
            })
            .collect();
        for needle in ["Verificar e dicas", "Caça-falhas", "Cenário", "Mini-aula"] {
            assert!(
                texts.iter().any(|(text, _)| text == needle),
                "{label_ctx}: missing {needle}: {texts:?}"
            );
        }
        for (i, (a, ra)) in texts.iter().enumerate() {
            assert!(
                ra.left() >= 0.0 && ra.right() <= width as f32 + 1.0,
                "{label_ctx}: '{a}' clips viewport: {ra:?}"
            );
            for (b, rb) in &texts[i + 1..] {
                assert!(
                    !ra.intersects(*rb),
                    "{label_ctx}: '{a}' {ra:?} overlaps '{b}' {rb:?}"
                );
            }
        }
    }

    // A wide Exercise panel keeps the Mini-aula button on the same row as the tabs.
    let mut wide = Workbench::from_lesson("tank")?;
    wide.reveal(Pane::Exercise);
    let ctx = Context::default();
    Workbench::configure(&ctx);
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 880.0))),
        ..Default::default()
    };
    let mut shapes = Vec::new();
    for _ in 0..3 {
        let mut output = ctx.run_ui(raw.clone(), |ui| wide.show(ui));
        output.textures_delta.clear();
        shapes = output.shapes;
    }
    let find = |needle: &str| -> Option<Rect> {
        shapes
            .iter()
            .filter_map(|item| match &item.shape {
                egui::Shape::Text(text) if text.galley.text() == needle => {
                    Some(text.visual_bounding_rect())
                }
                _ => None,
            })
            .min_by(|a, b| a.top().total_cmp(&b.top()))
    };
    let cenario = find("Cenário").ok_or("missing Cenário tab")?;
    let mini = find("Mini-aula").ok_or("missing Mini-aula")?;
    assert!(
        (cenario.center().y - mini.center().y).abs() < 4.0,
        "wide header should keep Mini-aula on the tabs row: tab={cenario:?}, mini={mini:?}"
    );
    assert!(
        mini.left() > cenario.right(),
        "Mini-aula should sit after the tabs: tab={cenario:?}, mini={mini:?}"
    );
    Ok(())
}

#[test]
fn panels_can_be_split_side_by_side() -> TestResult {
    let mut app = app()?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    split_events_beside_monitors(&mut app).ok_or("split failed")?;
    for _ in 0..2 {
        assert!(frame(&mut app, &ctx, vec![]) > 25);
    }
    assert_eq!(panes_of(&app).len(), Pane::OPTIONAL.len() + 1);
    let mut storage = MemoryStorage::default();
    app.save_layout(&mut storage);
    let mut next = self::app()?;
    next.restore_layout(Some(&storage));
    assert_eq!(next.panels.tree, app.panels.tree);
    Ok(())
}

#[test]
fn render_panel_screenshots() -> TestResult {
    let Some(folder) = std::env::var_os("CLPSIM_PANEL_SHOTS") else {
        return Ok(());
    };
    let folder = std::path::PathBuf::from(folder);
    std::fs::create_dir_all(&folder)?;
    for (name, dark, w, h) in [
        ("paineis-instrucoes-claro", false, 1400, 880),
        ("paineis-instrucoes-escuro", true, 1400, 880),
        ("paineis-instrucoes-industrial", true, 1400, 880),
        ("paineis-padrao-claro", false, 1400, 880),
        ("paineis-padrao-escuro", true, 1400, 880),
        ("paineis-personalizado-claro", false, 1400, 880),
        ("paineis-personalizado-escuro", true, 1400, 880),
        ("paineis-pequeno-claro", false, 920, 620),
    ] {
        let mut app = app()?;
        app.play_lesson();
        if name.contains("instrucoes") {
            if name.ends_with("industrial") {
                app.set_experience(experience::Experience::Industrial);
            }
            app.reveal(Pane::Diagnostics);
            app.minimize_panel(Pane::Events);
        }
        let custom = name.contains("personalizado");
        if custom {
            app.hide_panel(Pane::Exercise);
            app.minimize_panel(Pane::Bits);
            app.reveal(Pane::Tags);
            split_events_beside_monitors(&mut app).ok_or("split failed")?;
        }
        if dark {
            app.theme = egui::ThemePreference::Dark;
        }
        let mut renderer = crate::capture::Renderer::new(w, h, dark)?;
        while app.playing && app.sim.now_ms < 6_000 {
            app.scan(false);
        }
        let pixels = renderer.render(&mut app, 4)?;
        let mut encoder = png::Encoder::new(
            std::io::BufWriter::new(std::fs::File::create(folder.join(format!("{name}.png")))?),
            w as u32,
            h as u32,
        );
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(pixels)?;
    }
    Ok(())
}

#[test]
fn state_queries_work_while_the_tree_is_being_drawn() -> TestResult {
    let mut app = app()?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    frame(&mut app, &ctx, vec![]);
    // The Plant tab is on screen at the start, so the editor header offers to hide it.
    assert!(app.is_pane_active(Pane::Plant));
    app.panels.remember_frame_state();
    let tree = app.panels.tree.take();
    assert!(app.is_pane_active(Pane::Plant), "active while drawing");
    assert!(app.is_pane_visible(Pane::Tags));
    assert!(!app.is_pane_active(Pane::Tags));
    assert!(!app.is_pane_visible(Pane::Xref));
    app.toggle_panel(Pane::Plant);
    app.panels.tree = tree;
    app.panels.drain();
    assert!(!app.is_pane_visible(Pane::Plant), "the click hid the plant");
    Ok(())
}

#[test]
fn split_panels_get_their_own_tab_group() -> TestResult {
    let mut app = app()?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    split_events_beside_monitors(&mut app).ok_or("split failed")?;
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    let tree = app.panels.tree.as_ref().ok_or("tree")?;
    let events = tree.tiles.find_pane(&Pane::Events).ok_or("events")?;
    let parent = tree.tiles.parent_of(events).ok_or("parent")?;
    assert!(matches!(
        tree.tiles.get(parent),
        Some(egui_tiles::Tile::Container(egui_tiles::Container::Tabs(_)))
    ));
    Ok(())
}

#[test]
fn the_editor_group_stays_without_a_tab_strip_when_mates_are_hidden() -> TestResult {
    let mut app = app()?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    // Put the editor in a group with the Plant tab, then hide the Plant.
    {
        let tree = app.panels.tree.as_mut().ok_or("tree")?;
        let editor = tree.tiles.find_pane(&Pane::Editor).ok_or("editor")?;
        let plant = tree.tiles.find_pane(&Pane::Plant).ok_or("plant")?;
        let group = tree.tiles.insert_tab_tile(Vec::new());
        tree.move_tile_to_container(editor, group, 0, false);
        tree.move_tile_to_container(plant, group, 1, false);
        tree.move_tile_to_container(group, tree.root().ok_or("root")?, 0, false);
    }
    app.hide_panel(Pane::Plant);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    assert!(app.is_pane_visible(Pane::Editor));
    assert_eq!(panes_of(&app).len(), Pane::OPTIONAL.len() + 1);
    Ok(())
}

#[test]
fn instruction_and_diagnostic_tabs_survive_minimize_reload_and_reset() -> TestResult {
    let mut first = app()?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    frame(&mut first, &ctx, vec![]);
    first.minimize_panel(Pane::Instructions);
    first.reveal(Pane::Diagnostics);
    frame(&mut first, &ctx, vec![]);
    let mut storage = MemoryStorage::default();
    first.save_layout(&mut storage);
    let mut next = app()?;
    next.restore_layout(Some(&storage));
    assert!(next.panels.minimized.contains(&Pane::Instructions));
    assert!(next.diagnostics_open());
    frame(&mut next, &ctx, ctrl(Key::Num2));
    assert!(next.is_pane_active(Pane::Instructions));
    assert!(next.diagnostics_open());
    assert!(!next.has_minimized_panels());
    next.restore_default_layout();
    assert!(!next.is_pane_visible(Pane::Diagnostics));
    assert!(next.is_pane_active(Pane::Instructions));
    Ok(())
}

#[test]
fn older_tabbed_layout_keeps_its_active_panel_when_new_tools_are_added() -> TestResult {
    let mut tree = Tree::new_tabs(
        egui::Id::NULL.with("legacy"),
        vec![Pane::Editor, Pane::Tags],
    );
    let tags = tree.tiles.find_pane(&Pane::Tags).ok_or("tags")?;
    activate(&mut tree, tags);
    assert!(repair(&mut tree));
    assert!(PanelLayout::tree_is_active(&tree, Pane::Tags));
    for pane in [Pane::Instructions, Pane::Diagnostics] {
        let id = tree.tiles.find_pane(&pane).ok_or("missing panel")?;
        assert!(!tree.is_visible(id));
    }
    Ok(())
}
