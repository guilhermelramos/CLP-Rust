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

fn frame_shapes(
    app: &mut Workbench,
    ctx: &Context,
    events: Vec<egui::Event>,
) -> Vec<egui::epaint::ClippedShape> {
    let mut raw = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 880.0))),
        ..Default::default()
    };
    raw.events = events;
    let mut output = ctx.run_ui(raw, |ui| app.show(ui));
    output.textures_delta.clear();
    output.shapes
}

fn frame(app: &mut Workbench, ctx: &Context, events: Vec<egui::Event>) -> usize {
    frame_shapes(app, ctx, events).len()
}

fn pointer(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

/// Starts a tab drag from `from` and leaves the pointer (still pressed) at `at`.
fn drag_tab_to(
    app: &mut Workbench,
    ctx: &Context,
    from: egui::Pos2,
    at: egui::Pos2,
) -> Vec<egui::epaint::ClippedShape> {
    frame_shapes(
        app,
        ctx,
        vec![egui::Event::PointerMoved(from), pointer(from, true)],
    );
    let first = from + vec2(12.0, 0.0);
    frame_shapes(app, ctx, vec![egui::Event::PointerMoved(first)]);
    // Move in a couple of steps like a real pointer so the preview follows every frame.
    let mid = first.lerp(at, 0.5);
    frame_shapes(app, ctx, vec![egui::Event::PointerMoved(mid)]);
    frame_shapes(app, ctx, vec![egui::Event::PointerMoved(at)])
}

fn release_at(app: &mut Workbench, ctx: &Context, at: egui::Pos2) {
    frame_shapes(app, ctx, vec![pointer(at, false)]);
    frame_shapes(app, ctx, vec![]);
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
            app.theme = crate::style::AppTheme::Dark;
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

fn prepared() -> Result<(Workbench, Context), Box<dyn Error>> {
    let mut app = app()?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    Ok((app, ctx))
}

fn pane_tab_center(app: &Workbench, pane: Pane) -> Option<egui::Pos2> {
    let tree = app.panels.tree.as_ref()?;
    let tile = tree.tiles.find_pane(&pane)?;
    app.panels.tab_rects.get(&tile).map(|rect| rect.center())
}

fn pane_group_rect(app: &Workbench, pane: Pane) -> Option<Rect> {
    let tree = app.panels.tree.as_ref()?;
    let tile = tree.tiles.find_pane(&pane)?;
    let parent = tree.tiles.parent_of(tile)?;
    tree.tiles.rect(parent)
}

fn move_events_to_editor(app: &mut Workbench, ctx: &Context) -> TestResult {
    let editor = pane_group_rect(app, Pane::Editor).ok_or("editor")?;
    let tab = pane_tab_center(app, Pane::Events).ok_or("events")?;
    let left = pos2(editor.left() + editor.width() * 0.12, editor.center().y);
    drag_tab_to(app, ctx, tab, left);
    assert_eq!(
        app.panels.drag_preview.map(|p| p.kind),
        Some(drag::DropKind::Left)
    );
    release_at(app, ctx, left);
    Ok(())
}

#[test]
fn layout_history_interleaves_with_ladder_in_both_directions() -> TestResult {
    let (mut app, ctx) = prepared()?;
    let original = app.panels.tree.clone();
    let rungs = app.editor.project.program.rungs.len();
    frame(&mut app, &ctx, ctrl(Key::Enter));
    let revision = app.editor.revision;
    let selection = app.editor.selected.clone();
    move_events_to_editor(&mut app, &ctx)?;
    let moved = app.panels.tree.clone();
    assert_ne!(moved, original);
    frame(&mut app, &ctx, ctrl(Key::Enter));
    assert_eq!(app.editor.project.program.rungs.len(), rungs + 2);
    frame(&mut app, &ctx, ctrl(Key::Z));
    assert_eq!(app.editor.revision, revision);
    assert_eq!(app.panels.tree, moved);
    frame(&mut app, &ctx, ctrl(Key::Z));
    assert_eq!(app.panels.tree, original);
    assert_eq!(app.editor.revision, revision);
    assert_eq!(app.editor.selected, selection);
    assert!(app.editor.can_redo());
    frame(&mut app, &ctx, ctrl(Key::Z));
    assert_eq!(app.editor.project.program.rungs.len(), rungs);
    assert!(!app.dirty());
    frame(&mut app, &ctx, ctrl(Key::Y));
    assert_eq!(app.editor.revision, revision);
    assert_eq!(app.panels.tree, original);
    let mut shift_z = ctrl(Key::Z);
    for event in &mut shift_z {
        if let egui::Event::Key { modifiers, .. } = event {
            modifiers.shift = true;
        }
    }
    frame(&mut app, &ctx, shift_z);
    assert_eq!(app.panels.tree, moved);
    assert_eq!(app.editor.revision, revision);
    frame(&mut app, &ctx, ctrl(Key::Y));
    assert_eq!(app.editor.project.program.rungs.len(), rungs + 2);
    Ok(())
}

#[test]
fn layout_history_keeps_the_project_clean_running_and_saves_only_the_current_layout() -> TestResult
{
    let (mut app, ctx) = prepared()?;
    let original = app.panels.tree.clone();
    let program = app.editor.project.clone();
    assert!(app.playing);
    move_events_to_editor(&mut app, &ctx)?;
    let moved = app.panels.tree.clone();
    assert_ne!(moved, original);
    app.execute_command(&ctx, palette::CommandAction::Undo);
    assert_eq!(app.panels.tree, original);
    let mut storage = MemoryStorage::default();
    app.save_layout(&mut storage);
    let mut restored = self::app()?;
    restored.restore_layout(Some(&storage));
    restored.execute_command(&ctx, palette::CommandAction::Redo);
    assert_eq!(restored.panels.tree, original);
    app.execute_command(&ctx, palette::CommandAction::Redo);
    assert_eq!(app.panels.tree, moved);
    assert_eq!(app.editor.project, program);
    assert_eq!(app.editor.revision, 0);
    assert!(!app.editor.can_undo() && !app.editor.can_redo());
    assert!(!app.dirty() && app.playing);
    assert_eq!(app.sim.plc.mode(), Mode::Run);
    Ok(())
}

#[test]
fn layout_history_coalesces_a_live_splitter_drag() -> TestResult {
    let (mut app, ctx) = prepared()?;
    let original = app.panels.tree.clone();
    let editor = pane_group_rect(&app, Pane::Editor).ok_or("editor")?;
    let side = pane_group_rect(&app, Pane::Plant).ok_or("side")?;
    let from = pos2((editor.right() + side.left()) * 0.5, editor.center().y);
    drag_splitter(&mut app, &ctx, from, from + vec2(47.0, 0.0));
    let resized = app.panels.tree.clone();
    assert_ne!(original, resized);
    frame(&mut app, &ctx, ctrl(Key::Z));
    assert_eq!(app.panels.tree, original);
    frame(&mut app, &ctx, ctrl(Key::Y));
    assert_eq!(app.panels.tree, resized);
    Ok(())
}

#[test]
fn layout_history_ignores_navigation_and_tracks_minimize_reopen_and_reset() -> TestResult {
    let (mut app, ctx) = prepared()?;
    app.restore_default_layout();
    frame(&mut app, &ctx, vec![]);
    app.focus(Pane::Io);
    app.show_panel(Pane::Plant);
    assert_eq!(app.history_availability(), (false, false));
    app.minimize_panel(Pane::Tags);
    app.show_panel(Pane::Tags);
    assert!(app.is_pane_active(Pane::Tags));
    frame(&mut app, &ctx, ctrl(Key::Z));
    assert!(app.has_minimized_panels());
    assert!(!app.is_pane_visible(Pane::Tags));
    move_events_to_editor(&mut app, &ctx)?;
    let custom = app.panels.tree.clone();
    assert_eq!(app.history_availability(), (true, false));
    app.restore_default_layout();
    frame(&mut app, &ctx, vec![]);
    assert!(!app.has_minimized_panels());
    assert!(app.is_pane_visible(Pane::Tags));
    frame(&mut app, &ctx, ctrl(Key::Z));
    assert_eq!(app.panels.tree, custom);
    assert!(app.has_minimized_panels());
    frame(&mut app, &ctx, ctrl(Key::Y));
    assert!(!app.has_minimized_panels());
    assert_eq!(app.history_availability(), (true, false));
    Ok(())
}

#[test]
fn layout_history_keeps_program_redo_but_forgets_stale_layout_redo() -> TestResult {
    let (mut app, ctx) = prepared()?;
    frame(&mut app, &ctx, ctrl(Key::Enter));
    let first_edit = app.editor.revision;
    frame(&mut app, &ctx, ctrl(Key::Z));
    move_events_to_editor(&mut app, &ctx)?;
    frame(&mut app, &ctx, ctrl(Key::Y));
    assert_eq!(app.editor.revision, first_edit);
    frame(&mut app, &ctx, ctrl(Key::Z));
    frame(&mut app, &ctx, ctrl(Key::Z));
    let original = app.panels.tree.clone();
    frame(&mut app, &ctx, ctrl(Key::Enter));
    let next_edit = app.editor.revision;
    assert_ne!(first_edit, next_edit);
    frame(&mut app, &ctx, ctrl(Key::Z));
    frame(&mut app, &ctx, ctrl(Key::Y));
    assert_eq!(app.editor.revision, next_edit);
    assert_eq!(app.panels.tree, original);
    assert_eq!(app.history_availability(), (true, false));
    Ok(())
}

#[test]
fn layout_history_preserves_a_text_draft_and_stops_at_project_boundaries() -> TestResult {
    let (mut app, ctx) = prepared()?;
    app.execute_command(&ctx, palette::CommandAction::Page(Page::Text));
    frame(&mut app, &ctx, vec![]);
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::Text("rascunho ainda inválido".into())],
    );
    let draft = app.source.clone();
    assert!(draft.contains("rascunho ainda inválido"));
    let original = app.panels.tree.clone();
    move_events_to_editor(&mut app, &ctx)?;
    let moved = app.panels.tree.clone();
    assert_eq!(app.history_availability(), (true, false));
    frame(&mut app, &ctx, ctrl(Key::Z));
    assert_eq!(app.panels.tree, original);
    assert_eq!(app.history_availability(), (false, true));
    frame(&mut app, &ctx, ctrl(Key::Y));
    assert_eq!(app.panels.tree, moved);
    assert!(app.page == Page::Text);
    assert_eq!(app.source, draft);
    assert_eq!(app.editor.revision, 0);
    let location = pane_group_rect(&app, Pane::Events).ok_or("events")?;
    assert!(app.load(app.editor.project.clone(), None));
    frame(&mut app, &ctx, vec![]);
    assert_eq!(app.history_availability(), (false, false));
    assert_eq!(pane_group_rect(&app, Pane::Events), Some(location));
    Ok(())
}

#[test]
fn layout_history_leaves_a_focused_source_edit_ahead_of_the_last_move() -> TestResult {
    let (mut app, ctx) = prepared()?;
    move_events_to_editor(&mut app, &ctx)?;
    let moved = app.panels.tree.clone();
    app.execute_command(&ctx, palette::CommandAction::Page(Page::Text));
    frame(&mut app, &ctx, vec![]);
    let field = app.source_id.ok_or("text editor")?;
    ctx.memory_mut(|memory| memory.request_focus(field));
    let program = app.editor.project.program.clone();
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::Text("\nNO(START) COIL(RUNNING)\n".into())],
    );
    assert!(app.source.contains("RUNNING"));
    frame(&mut app, &ctx, ctrl(Key::Z));
    assert!(app.page == Page::Ladder);
    assert_eq!(app.editor.project.program, program);
    assert!(app.editor.can_redo());
    assert_eq!(app.panels.tree, moved);
    frame(&mut app, &ctx, ctrl(Key::Z));
    assert_ne!(app.panels.tree, moved);
    Ok(())
}

#[test]
fn layout_history_ignores_a_drop_in_the_same_slot() -> TestResult {
    let (mut app, ctx) = prepared()?;
    frame(&mut app, &ctx, ctrl(Key::Enter));
    let tree = app.panels.tree.clone().ok_or("tree")?;
    let events = tree.tiles.find_pane(&Pane::Events).ok_or("events")?;
    let tab = app.panels.tab_rects.get(&events).ok_or("events tab")?;
    let from = tab.center();
    let at = pos2(tab.left() + 3.0, from.y);
    drag_tab_to(&mut app, &ctx, from, at);
    assert!(app.panels.drag_preview.is_some_and(|p| p.tab_slot));
    release_at(&mut app, &ctx, at);
    assert_eq!(app.panels.tree, Some(tree));
    frame(&mut app, &ctx, ctrl(Key::Z));
    assert_eq!(app.editor.revision, 0);
    Ok(())
}

#[test]
fn layout_history_ignores_uncommitted_drags_and_escape_rolls_back_live_resize() -> TestResult {
    let (mut app, ctx) = prepared()?;
    frame(&mut app, &ctx, ctrl(Key::Enter));
    let revision = app.editor.revision;
    let original = app.panels.tree.clone();
    let editor = pane_group_rect(&app, Pane::Editor).ok_or("editor")?;
    let side = pane_group_rect(&app, Pane::Plant).ok_or("side")?;
    let from = pos2((editor.right() + side.left()) * 0.5, editor.center().y);
    let to = from + vec2(47.0, 0.0);
    drag_tab_to(&mut app, &ctx, from, to);
    assert_ne!(app.panels.tree, original);
    frame(&mut app, &ctx, ctrl(Key::Z));
    assert_eq!(app.editor.revision, revision);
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
    release_at(&mut app, &ctx, to);
    assert_eq!(app.panels.tree, original);
    let tab = pane_tab_center(&app, Pane::Events).ok_or("events")?;
    let outside = pos2(900.0, 10.0);
    drag_tab_to(&mut app, &ctx, tab, outside);
    assert!(app.panels.drag_preview.is_none());
    frame(&mut app, &ctx, ctrl(Key::Z));
    assert_eq!(app.editor.revision, revision);
    release_at(&mut app, &ctx, outside);
    assert_eq!(app.panels.tree, original);
    frame(&mut app, &ctx, ctrl(Key::Z));
    assert_eq!(app.editor.revision, 0);
    assert_eq!(app.history_availability(), (false, true));
    Ok(())
}

#[test]
fn drag_ghost_follows_pointer_and_split_preview_matches_drop() -> TestResult {
    let (mut app, ctx) = prepared()?;
    let tree = app.panels.tree.as_ref().ok_or("tree")?;
    let editor_tile = tree.tiles.find_pane(&Pane::Editor).ok_or("editor")?;
    let editor_group = tree.tiles.parent_of(editor_tile).ok_or("editor group")?;
    let editor_rect = tree.tiles.rect(editor_group).ok_or("editor rect")?;
    let events_tab = pane_tab_center(&app, Pane::Events).ok_or("events tab")?;

    let drop_point = pos2(
        editor_rect.left() + editor_rect.width() * 0.12,
        editor_rect.center().y,
    );
    drag_tab_to(&mut app, &ctx, events_tab, drop_point);
    assert_eq!(
        app.panels.drag_source,
        app.panels
            .tree
            .as_ref()
            .and_then(|t| t.tiles.find_pane(&Pane::Events))
    );
    let preview = app.panels.drag_preview.ok_or("missing split preview")?;
    assert_eq!(preview.kind, drag::DropKind::Left, "{preview:?}");
    assert_eq!(preview.target, editor_group);
    assert!(
        preview.zone.width() > 40.0 && preview.zone.height() > 40.0,
        "comfortable zone: {:?}",
        preview.zone
    );

    // Ghost follows the pointer without lag: the ghost label moves by the pointer delta.
    let moved = drop_point + vec2(37.0, -19.0);
    let center_a = frame_shapes(&mut app, &ctx, vec![egui::Event::PointerMoved(drop_point)]);
    let center_b = frame_shapes(&mut app, &ctx, vec![egui::Event::PointerMoved(moved)]);
    let text_a = center_a
        .iter()
        .find_map(|item| match &item.shape {
            egui::Shape::Text(text) if text.galley.text() == "Eventos" => {
                Some(text.visual_bounding_rect())
            }
            _ => None,
        })
        .ok_or("ghost title missing at first point")?;
    let text_b = center_b
        .iter()
        .find_map(|item| match &item.shape {
            egui::Shape::Text(text) if text.galley.text() == "Eventos" => {
                Some(text.visual_bounding_rect())
            }
            _ => None,
        })
        .ok_or("ghost title missing after moving")?;
    assert!((text_b.left() - text_a.left() - (moved.x - drop_point.x)).abs() < 0.6);
    assert!((text_b.top() - text_a.top() - (moved.y - drop_point.y)).abs() < 0.6);

    // Back to the left zone, then release: the panel must land exactly on the highlighted area.
    let preview_shapes = frame_shapes(&mut app, &ctx, vec![egui::Event::PointerMoved(drop_point)]);
    let preview = app
        .panels
        .drag_preview
        .ok_or("missing preview before drop")?;
    let preview_box = preview_shapes.iter().find_map(|item| match &item.shape {
        egui::Shape::Rect(rect)
            if (rect.rect.min.x - preview.rect.min.x).abs() < 0.5
                && (rect.rect.min.y - preview.rect.min.y).abs() < 0.5
                && (rect.rect.max.x - preview.rect.max.x).abs() < 0.5
                && (rect.rect.max.y - preview.rect.max.y).abs() < 0.5 =>
        {
            Some(rect.rect)
        }
        _ => None,
    });
    assert!(preview_box.is_some(), "preview rectangle not painted");
    release_at(&mut app, &ctx, drop_point);

    let tree = app.panels.tree.as_ref().ok_or("tree")?;
    assert_eq!(panes_of(&app).len(), Pane::OPTIONAL.len() + 1);
    let events = tree.tiles.find_pane(&Pane::Events).ok_or("events")?;
    let wrapper = tree.tiles.parent_of(events).ok_or("events wrapper")?;
    let dropped_rect = tree.tiles.rect(wrapper).ok_or("dropped rect")?;
    assert!(
        (dropped_rect.min.x - preview.rect.min.x).abs() < 0.6,
        "{dropped_rect:?} vs {:?}",
        preview.rect
    );
    assert!(
        (dropped_rect.min.y - preview.rect.min.y).abs() < 0.6,
        "{dropped_rect:?} vs {:?}",
        preview.rect
    );
    assert!(
        (dropped_rect.max.x - preview.rect.max.x).abs() < 0.6,
        "{dropped_rect:?} vs {:?}",
        preview.rect
    );
    assert!(
        (dropped_rect.max.y - preview.rect.max.y).abs() < 0.6,
        "{dropped_rect:?} vs {:?}",
        preview.rect
    );
    assert_eq!(app.panels.drag_source, None);
    assert!(app.panels.drag_preview.is_none());
    Ok(())
}

#[test]
fn drop_as_tab_and_tab_reorder_follow_preview() -> TestResult {
    // Centre drop: Events joins the side tab group and its new content rect equals the preview.
    let (mut app, ctx) = prepared()?;
    let side_group = {
        let tree = app.panels.tree.as_ref().ok_or("tree")?;
        let plant = tree.tiles.find_pane(&Pane::Plant).ok_or("plant")?;
        tree.tiles.parent_of(plant).ok_or("side group")?
    };
    let side_rect = pane_group_rect(&app, Pane::Plant).ok_or("side rect")?;
    let content = Rect::from_min_max(
        pos2(side_rect.left(), side_rect.top() + drag::TAB_BAR_HEIGHT),
        side_rect.max,
    );
    let point = content.center();
    let events_tab = pane_tab_center(&app, Pane::Events).ok_or("events tab")?;
    drag_tab_to(&mut app, &ctx, events_tab, point);
    let preview = app.panels.drag_preview.ok_or("missing tab preview")?;
    assert_eq!(preview.kind, drag::DropKind::Tab, "{preview:?}");
    assert_eq!(preview.target, side_group);
    assert!(!preview.tab_slot);
    assert_eq!(
        preview.rect, content,
        "centre tab preview is the group content area"
    );
    release_at(&mut app, &ctx, point);
    frame(&mut app, &ctx, vec![]);
    let tree = app.panels.tree.as_ref().ok_or("tree")?;
    let events = tree.tiles.find_pane(&Pane::Events).ok_or("events")?;
    assert_eq!(tree.tiles.parent_of(events), Some(side_group));
    assert!(app.is_pane_active(Pane::Events));
    let dropped = tree.tiles.rect(events).ok_or("events rect")?;
    assert!(
        (dropped.min.x - preview.rect.min.x).abs() < 0.6,
        "{dropped:?} {:?}",
        preview.rect
    );
    assert!(
        (dropped.min.y - preview.rect.min.y).abs() < 0.6,
        "{dropped:?} {:?}",
        preview.rect
    );
    assert!(
        (dropped.max.x - preview.rect.max.x).abs() < 0.6,
        "{dropped:?} {:?}",
        preview.rect
    );
    assert!(
        (dropped.max.y - preview.rect.max.y).abs() < 0.6,
        "{dropped:?} {:?}",
        preview.rect
    );

    // Tab-bar drop: Events moves before Bits inside the bottom tab group.
    let (mut app, ctx) = prepared()?;
    let original = app.panels.tree.clone();
    let tree = app.panels.tree.as_ref().ok_or("tree")?;
    let events = tree.tiles.find_pane(&Pane::Events).ok_or("events")?;
    let bits = tree.tiles.find_pane(&Pane::Bits).ok_or("bits")?;
    let bottom_group = tree.tiles.parent_of(events).ok_or("bottom group")?;
    let bits_tab = *app.panels.tab_rects.get(&bits).ok_or("bits tab")?;
    let events_tab = pane_tab_center(&app, Pane::Events).ok_or("events tab")?;
    let point = pos2(bits_tab.left() + 2.0, bits_tab.center().y);
    drag_tab_to(&mut app, &ctx, events_tab, point);
    let preview = app.panels.drag_preview.ok_or("missing tab slot preview")?;
    assert_eq!(preview.kind, drag::DropKind::Tab, "{preview:?}");
    assert!(preview.tab_slot);
    assert_eq!(preview.target, bottom_group);
    assert_eq!(preview.index, 2, "insert before Bits (child index 2)");
    release_at(&mut app, &ctx, point);
    frame(&mut app, &ctx, vec![]);
    let tree = app.panels.tree.as_ref().ok_or("tree")?;
    assert_eq!(tree.tiles.parent_of(events), Some(bottom_group));
    let Some(egui_tiles::Tile::Container(egui_tiles::Container::Tabs(tabs))) =
        tree.tiles.get(bottom_group)
    else {
        return Err("bottom group is not tabs".into());
    };
    let events_index = tabs
        .children
        .iter()
        .position(|&id| id == events)
        .ok_or("events")?;
    let bits_index = tabs
        .children
        .iter()
        .position(|&id| id == bits)
        .ok_or("bits")?;
    assert!(events_index < bits_index, "{:?}", tabs.children);
    assert_eq!(tabs.active, Some(events));
    let reordered = app.panels.tree.clone();
    frame(&mut app, &ctx, ctrl(Key::Z));
    assert_eq!(app.panels.tree, original);
    frame(&mut app, &ctx, ctrl(Key::Y));
    assert_eq!(app.panels.tree, reordered);
    Ok(())
}

#[test]
fn drop_zones_are_sticky_and_escape_cancels_without_changes() -> TestResult {
    let (mut app, ctx) = prepared()?;
    let original_tree = app.panels.tree.clone().ok_or("tree")?;
    let tree = app.panels.tree.as_ref().ok_or("tree")?;
    let editor_tile = tree.tiles.find_pane(&Pane::Editor).ok_or("editor")?;
    let editor_group = tree.tiles.parent_of(editor_tile).ok_or("editor group")?;
    let editor_rect = tree.tiles.rect(editor_group).ok_or("editor rect")?;
    let events_tab = pane_tab_center(&app, Pane::Events).ok_or("events tab")?;
    let content = editor_rect;
    let left_cut = content.left() + content.width() * drag::EDGE_FRACTION;
    let y = content.center().y;
    let left_point = pos2(content.left() + content.width() * 0.12, y);
    drag_tab_to(&mut app, &ctx, events_tab, left_point);
    let preview = app.panels.drag_preview.ok_or("missing left preview")?;
    assert_eq!(preview.kind, drag::DropKind::Left, "{preview:?}");
    assert!(preview.zone.width() > 40.0 && preview.zone.height() > 40.0);

    // A 3 px jitter across the zone boundary keeps the same preview (hysteresis).
    let jitter = pos2(left_cut + 3.0, y);
    frame_shapes(&mut app, &ctx, vec![egui::Event::PointerMoved(jitter)]);
    let sticky = app.panels.drag_preview.ok_or("missing sticky preview")?;
    assert_eq!(sticky.kind, drag::DropKind::Left, "{sticky:?}");
    assert_eq!(sticky.target, editor_group);

    // Moving clearly into the centre switches to the tab zone with a visible zone.
    frame_shapes(
        &mut app,
        &ctx,
        vec![egui::Event::PointerMoved(content.center())],
    );
    let center = app.panels.drag_preview.ok_or("missing centre preview")?;
    assert_eq!(center.kind, drag::DropKind::Tab, "{center:?}");
    // Dropping a tab here reveals the editor's tab strip, so the destination starts below it.
    let expected_center = Rect::from_min_max(
        pos2(content.left(), content.top() + drag::TAB_BAR_HEIGHT),
        content.max,
    );
    assert_eq!(center.rect, expected_center);

    // Escape cancels the drag and leaves the tree untouched, including after releasing.
    frame_shapes(&mut app, &ctx, vec![egui::Event::PointerMoved(left_point)]);
    frame_shapes(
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
    assert_eq!(app.panels.drag_source, None);
    assert!(app.panels.drag_preview.is_none());
    frame_shapes(&mut app, &ctx, vec![pointer(left_point, false)]);
    frame(&mut app, &ctx, vec![]);
    assert_eq!(app.panels.tree, Some(original_tree));
    assert_eq!(app.history_availability(), (false, false));
    Ok(())
}

fn drag_splitter(app: &mut Workbench, ctx: &Context, from: egui::Pos2, to: egui::Pos2) {
    frame_shapes(
        app,
        ctx,
        vec![egui::Event::PointerMoved(from), pointer(from, true)],
    );
    let mid = from.lerp(to, 0.2);
    frame_shapes(app, ctx, vec![egui::Event::PointerMoved(mid)]);
    let near = from.lerp(to, 0.7);
    frame_shapes(app, ctx, vec![egui::Event::PointerMoved(near)]);
    frame_shapes(app, ctx, vec![egui::Event::PointerMoved(to)]);
    frame_shapes(app, ctx, vec![pointer(to, false)]);
    frame(app, ctx, vec![]);
}

#[test]
fn splitters_resize_precisely_and_respect_panel_minimums() -> TestResult {
    let (mut app, ctx) = prepared()?;
    let editor_before = pane_group_rect(&app, Pane::Editor).ok_or("editor rect")?;
    let side_before = pane_group_rect(&app, Pane::Plant).ok_or("side rect")?;
    let boundary_x = (editor_before.right() + side_before.left()) * 0.5;
    let y = editor_before.center().y;
    let from = pos2(boundary_x, y);
    drag_splitter(&mut app, &ctx, from, from + vec2(40.0, 0.0));
    let editor_after = pane_group_rect(&app, Pane::Editor).ok_or("editor rect")?;
    let moved = editor_after.right() - editor_before.right();
    assert!(
        (moved - 40.0).abs() < 1.5,
        "splitter should follow the pointer by 40 px; moved {moved}"
    );

    // Drag far to the left: the editor/instructions column keeps its 300 px minimum width.
    let now_editor = pane_group_rect(&app, Pane::Editor).ok_or("editor rect")?;
    let now_side = pane_group_rect(&app, Pane::Plant).ok_or("side rect")?;
    let from = pos2((now_editor.right() + now_side.left()) * 0.5, y);
    drag_splitter(&mut app, &ctx, from, pos2(4.0, y));
    let editor_min = pane_group_rect(&app, Pane::Editor).ok_or("editor rect")?;
    let side_max = pane_group_rect(&app, Pane::Plant).ok_or("side rect")?;
    assert!(
        editor_min.width() >= 298.0,
        "editor column collapsed to {:.1}",
        editor_min.width()
    );
    assert!(side_max.width() > 0.0);
    assert!(editor_min.width() + side_max.width() > 600.0);

    // Drag far to the right: the side tab group keeps Falhas's 230 px minimum width.
    let from = pos2((editor_min.right() + side_max.left()) * 0.5, y);
    drag_splitter(&mut app, &ctx, from, pos2(1396.0, y));
    let editor_min = pane_group_rect(&app, Pane::Editor).ok_or("editor rect")?;
    let side_min = pane_group_rect(&app, Pane::Plant).ok_or("side rect")?;
    assert!(
        side_min.width() >= 228.0,
        "side group collapsed to {:.1}",
        side_min.width()
    );
    assert!(editor_min.width() > 300.0);

    // Vertical splitter between the top area and the bottom monitor has its own minimums.
    let top = pane_group_rect(&app, Pane::Editor).ok_or("editor rect")?;
    let bottom = pane_group_rect(&app, Pane::Events).ok_or("events rect")?;
    let boundary_y = (top.bottom() + bottom.top()) * 0.5;
    let x = top.center().x;
    let from = pos2(x, boundary_y);
    drag_splitter(&mut app, &ctx, from, pos2(x, 878.0));
    let top_after = pane_group_rect(&app, Pane::Editor).ok_or("editor rect")?;
    let bottom_after = pane_group_rect(&app, Pane::Events).ok_or("events rect")?;
    assert!(
        bottom_after.height() >= 168.0,
        "bottom monitor collapsed to {:.1}",
        bottom_after.height()
    );
    assert!(top_after.height() > 262.0);
    let from = pos2(x, (top_after.bottom() + bottom_after.top()) * 0.5);
    drag_splitter(&mut app, &ctx, from, pos2(x, 2.0));
    let editor_after = pane_group_rect(&app, Pane::Editor).ok_or("editor rect")?;
    let palette_after = pane_group_rect(&app, Pane::Instructions).ok_or("palette rect")?;
    let bottom_after = pane_group_rect(&app, Pane::Events).ok_or("events rect")?;
    assert!(
        editor_after.height() >= 178.0,
        "editor collapsed to {:.1}",
        editor_after.height()
    );
    assert!(
        palette_after.height() >= 78.0,
        "palette collapsed to {:.1}",
        palette_after.height()
    );
    assert!(bottom_after.height() > 170.0);
    Ok(())
}

#[test]
fn dragging_faults_above_editor_keeps_content_visible() -> TestResult {
    let (mut app, ctx) = prepared()?;
    let tree = app.panels.tree.as_ref().ok_or("tree")?;
    let editor_tile = tree.tiles.find_pane(&Pane::Editor).ok_or("editor")?;
    let editor_group = tree.tiles.parent_of(editor_tile).ok_or("editor group")?;
    let editor_rect = tree.tiles.rect(editor_group).ok_or("editor rect")?;
    let falhas_tab = pane_tab_center(&app, Pane::Faults).ok_or("falhas tab")?;
    let target = pos2(
        editor_rect.center().x,
        editor_rect.top() + editor_rect.height() * 0.15,
    );
    drag_tab_to(&mut app, &ctx, falhas_tab, target);
    let preview = app.panels.drag_preview.ok_or("missing up preview")?;
    assert_eq!(preview.kind, drag::DropKind::Up, "{preview:?}");
    assert_eq!(preview.target, editor_group);
    assert!(
        preview.rect.height() >= drag::pane_min_tile_size(Pane::Faults).y - 0.5,
        "preview smaller than Falhas minimum: {:.1}",
        preview.rect.height()
    );
    release_at(&mut app, &ctx, target);
    frame(&mut app, &ctx, vec![]);
    let wrapper = {
        let tree = app.panels.tree.as_ref().ok_or("tree")?;
        let falhas = tree.tiles.find_pane(&Pane::Faults).ok_or("falhas")?;
        let wrapper = tree.tiles.parent_of(falhas).ok_or("wrapper")?;
        let rect = tree.tiles.rect(wrapper).ok_or("wrapper rect")?;
        assert!(
            (rect.min.y - preview.rect.min.y).abs() < 0.6
                && (rect.max.y - preview.rect.max.y).abs() < 0.6,
            "{rect:?} vs {:?}",
            preview.rect
        );
        rect
    };
    let shapes = frame_shapes(&mut app, &ctx, vec![]);
    for wanted in [
        "Injeção de falhas",
        "Queda de energia",
        "Partida",
        "Parada",
        "Nível baixo",
        "Nível alto",
        "Nível (%)",
        "Bomba",
        "Válvula",
        "Velocidade (%)",
        "Retirar todas as falhas",
    ] {
        let found = shapes.iter().find_map(|item| match &item.shape {
            egui::Shape::Text(text) if text.galley.text() == wanted => {
                Some((text.visual_bounding_rect(), item.clip_rect))
            }
            _ => None,
        });
        let Some((rect, clip)) = found else {
            return Err(format!("Falhas control {wanted:?} missing after split").into());
        };
        assert!(
            clip.contains_rect(rect) && rect.bottom() <= wrapper.bottom() + 0.5,
            "{wanted:?} clipped: {rect:?} vs clip {clip:?} in {wrapper:?}"
        );
    }
    Ok(())
}

#[test]
fn all_split_directions_land_on_the_preview_rect() -> TestResult {
    for (kind, x_fraction, y_fraction) in [
        (drag::DropKind::Left, 0.12, 0.5),
        (drag::DropKind::Right, 0.88, 0.5),
        (drag::DropKind::Up, 0.5, 0.12),
        (drag::DropKind::Down, 0.5, 0.88),
    ] {
        let (mut app, ctx) = prepared()?;
        let tree = app.panels.tree.as_ref().ok_or("tree")?;
        let editor_tile = tree.tiles.find_pane(&Pane::Editor).ok_or("editor")?;
        let editor_group = tree.tiles.parent_of(editor_tile).ok_or("editor group")?;
        let editor_rect = tree.tiles.rect(editor_group).ok_or("editor rect")?;
        let events_tab = pane_tab_center(&app, Pane::Events).ok_or("events tab")?;
        let point = pos2(
            editor_rect.left() + editor_rect.width() * x_fraction,
            editor_rect.top() + editor_rect.height() * y_fraction,
        );
        drag_tab_to(&mut app, &ctx, events_tab, point);
        let preview = app.panels.drag_preview.ok_or("missing split preview")?;
        assert_eq!(preview.kind, kind, "{preview:?}");
        assert_eq!(preview.target, editor_group);
        assert!(preview.rect.width() > 100.0 && preview.rect.height() > 100.0);
        release_at(&mut app, &ctx, point);
        frame(&mut app, &ctx, vec![]);
        let tree = app.panels.tree.as_ref().ok_or("tree")?;
        let events = tree.tiles.find_pane(&Pane::Events).ok_or("events")?;
        let wrapper = tree.tiles.parent_of(events).ok_or("wrapper")?;
        let landed = tree.tiles.rect(wrapper).ok_or("landed rect")?;
        for (got, want) in [
            (landed.min.x, preview.rect.min.x),
            (landed.min.y, preview.rect.min.y),
            (landed.max.x, preview.rect.max.x),
            (landed.max.y, preview.rect.max.y),
        ] {
            assert!(
                (got - want).abs() < 0.6,
                "{kind:?}: {landed:?} vs {:?}",
                preview.rect
            );
        }
        assert_eq!(panes_of(&app).len(), Pane::OPTIONAL.len() + 1);
    }
    Ok(())
}

#[test]
fn a_release_frame_never_drops_somewhere_other_than_the_painted_preview() -> TestResult {
    let (mut app, ctx) = prepared()?;
    let tree = app.panels.tree.as_ref().ok_or("tree")?;
    let editor_tile = tree.tiles.find_pane(&Pane::Editor).ok_or("editor")?;
    let editor_group = tree.tiles.parent_of(editor_tile).ok_or("editor group")?;
    let editor_rect = tree.tiles.rect(editor_group).ok_or("editor rect")?;
    let events_tab = pane_tab_center(&app, Pane::Events).ok_or("events tab")?;
    let left = pos2(
        editor_rect.left() + editor_rect.width() * 0.12,
        editor_rect.center().y,
    );
    drag_tab_to(&mut app, &ctx, events_tab, left);
    let painted = app.panels.drag_preview.ok_or("missing left preview")?;
    assert_eq!(painted.kind, drag::DropKind::Left);
    // Move far into the centre and release in the same frame: the new centre target was never
    // painted, so the drop must still honour the last painted left preview.
    frame_shapes(
        &mut app,
        &ctx,
        vec![
            egui::Event::PointerMoved(editor_rect.center()),
            pointer(editor_rect.center(), false),
        ],
    );
    frame(&mut app, &ctx, vec![]);
    let tree = app.panels.tree.as_ref().ok_or("tree")?;
    let events = tree.tiles.find_pane(&Pane::Events).ok_or("events")?;
    let wrapper = tree.tiles.parent_of(events).ok_or("wrapper")?;
    let landed = tree.tiles.rect(wrapper).ok_or("landed")?;
    assert!(
        (landed.min.x - painted.rect.min.x).abs() < 0.6,
        "{landed:?} vs {:?}",
        painted.rect
    );
    assert!(
        (landed.max.y - painted.rect.max.y).abs() < 0.6,
        "{landed:?} vs {:?}",
        painted.rect
    );
    Ok(())
}

#[test]
fn custom_drag_layout_saves_restores_and_resets() -> TestResult {
    let (mut app, ctx) = prepared()?;
    let tree = app.panels.tree.as_ref().ok_or("tree")?;
    let editor_tile = tree.tiles.find_pane(&Pane::Editor).ok_or("editor")?;
    let editor_group = tree.tiles.parent_of(editor_tile).ok_or("editor group")?;
    let editor_rect = tree.tiles.rect(editor_group).ok_or("editor rect")?;
    let events_tab = pane_tab_center(&app, Pane::Events).ok_or("events tab")?;
    let point = pos2(
        editor_rect.left() + editor_rect.width() * 0.12,
        editor_rect.center().y,
    );
    drag_tab_to(&mut app, &ctx, events_tab, point);
    release_at(&mut app, &ctx, point);
    frame(&mut app, &ctx, vec![]);

    let mut storage = MemoryStorage::default();
    app.save_layout(&mut storage);
    let mut next = self::app()?;
    next.restore_layout(Some(&storage));
    assert_eq!(next.panels.tree, app.panels.tree);
    assert_eq!(next.panels.minimized, app.panels.minimized);
    next.restore_default_layout();
    for _ in 0..3 {
        frame(&mut next, &ctx, vec![]);
    }
    let (mut fresh, fresh_ctx) = prepared()?;
    for _ in 0..3 {
        frame(&mut fresh, &fresh_ctx, vec![]);
    }
    assert_eq!(next.panels.tree, fresh.panels.tree);
    Ok(())
}

#[test]
fn drop_outside_the_tree_cancels_without_losing_the_panel() -> TestResult {
    let (mut app, ctx) = prepared()?;
    let original = app.panels.tree.clone().ok_or("tree")?;
    let events_tab = pane_tab_center(&app, Pane::Events).ok_or("events tab")?;
    let outside = pos2(400.0, 12.0);
    drag_tab_to(&mut app, &ctx, events_tab, outside);
    assert!(app.panels.drag_preview.is_none());
    assert_eq!(
        app.panels.drag_source,
        app.panels
            .tree
            .as_ref()
            .and_then(|t| t.tiles.find_pane(&Pane::Events))
    );
    release_at(&mut app, &ctx, outside);
    frame(&mut app, &ctx, vec![]);
    assert_eq!(app.panels.tree, Some(original));
    assert_eq!(panes_of(&app).len(), Pane::OPTIONAL.len() + 1);
    Ok(())
}

#[test]
fn clicking_the_tab_close_button_still_hides_the_panel() -> TestResult {
    let (mut app, ctx) = prepared()?;
    let tile = app
        .panels
        .tree
        .as_ref()
        .and_then(|tree| tree.tiles.find_pane(&Pane::Tags))
        .ok_or("tags")?;
    let tab = *app.panels.tab_rects.get(&tile).ok_or("tags tab")?;
    // Close button sits at the right edge of the tab, inside the title spacing margin.
    let close = pos2(tab.right() - 10.0, tab.center().y);
    frame_shapes(&mut app, &ctx, vec![egui::Event::PointerMoved(close)]);
    for pressed in [true, false] {
        frame_shapes(&mut app, &ctx, vec![pointer(close, pressed)]);
    }
    frame(&mut app, &ctx, vec![]);
    assert!(!app.is_pane_visible(Pane::Tags));
    assert_eq!(panes_of(&app).len(), Pane::OPTIONAL.len() + 1);
    frame(&mut app, &ctx, ctrl(Key::Z));
    assert!(app.is_pane_visible(Pane::Tags));
    frame(&mut app, &ctx, ctrl(Key::Y));
    assert!(!app.is_pane_visible(Pane::Tags));
    Ok(())
}

#[test]
fn render_panel_drag_screenshots() -> TestResult {
    let Some(folder) = std::env::var_os("CLPSIM_DRAG_SHOTS") else {
        return Ok(());
    };
    let folder = std::path::PathBuf::from(folder);
    std::fs::create_dir_all(&folder)?;
    for (name, dark) in [
        ("paineis-arraste-previa-claro", false),
        ("paineis-arraste-previa-escuro", true),
    ] {
        let mut app = app()?;
        app.play_lesson();
        if dark {
            app.theme = crate::style::AppTheme::Dark;
        }
        let mut renderer = crate::capture::Renderer::new(1400, 880, dark)?;
        for _ in 0..2 {
            renderer.render(&mut app, 2)?;
        }
        let tree = app.panels.tree.as_ref().ok_or("tree")?;
        let editor_tile = tree.tiles.find_pane(&Pane::Editor).ok_or("editor")?;
        let editor_group = tree.tiles.parent_of(editor_tile).ok_or("editor group")?;
        let editor_rect = tree.tiles.rect(editor_group).ok_or("editor rect")?;
        let source = tree.tiles.find_pane(&Pane::Faults).ok_or("faults")?;
        let target = pos2(
            editor_rect.center().x,
            editor_rect.top() + editor_rect.height() * 0.15,
        );
        app.panels.drag_source = Some(source);
        app.panels.drag_released = false;
        app.panels.drag_preview = None;
        renderer.hover(target);
        let pixels = renderer.render(&mut app, 4)?;
        let mut encoder = png::Encoder::new(
            std::io::BufWriter::new(std::fs::File::create(folder.join(format!("{name}.png")))?),
            1400,
            880,
        );
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(pixels)?;
    }

    let (mut app, ctx) = prepared()?;
    let tree = app.panels.tree.as_ref().ok_or("tree")?;
    let editor_tile = tree.tiles.find_pane(&Pane::Editor).ok_or("editor")?;
    let editor_group = tree.tiles.parent_of(editor_tile).ok_or("editor group")?;
    let editor_rect = tree.tiles.rect(editor_group).ok_or("editor rect")?;
    let falhas_tab = pane_tab_center(&app, Pane::Faults).ok_or("falhas tab")?;
    let target = pos2(
        editor_rect.center().x,
        editor_rect.top() + editor_rect.height() * 0.15,
    );
    drag_tab_to(&mut app, &ctx, falhas_tab, target);
    release_at(&mut app, &ctx, target);
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    let mut renderer = crate::capture::Renderer::new(1400, 880, false)?;
    let pixels = renderer.render(&mut app, 4)?;
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(std::fs::File::create(
            folder.join("paineis-falhas-solto-editor.png"),
        )?),
        1400,
        880,
    );
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(pixels)?;
    Ok(())
}

#[test]
fn center_tab_drop_on_editor_preview_matches_the_landed_pane() -> TestResult {
    let (mut app, ctx) = prepared()?;
    let tree = app.panels.tree.as_ref().ok_or("tree")?;
    let editor_tile = tree.tiles.find_pane(&Pane::Editor).ok_or("editor")?;
    let editor_group = tree.tiles.parent_of(editor_tile).ok_or("editor group")?;
    let editor_rect = tree.tiles.rect(editor_group).ok_or("editor rect")?;
    let events_tab = pane_tab_center(&app, Pane::Events).ok_or("events tab")?;
    let point = editor_rect.center();
    drag_tab_to(&mut app, &ctx, events_tab, point);
    let preview = app.panels.drag_preview.ok_or("missing tab preview")?;
    assert_eq!(preview.kind, drag::DropKind::Tab, "{preview:?}");
    assert_eq!(preview.target, editor_group);
    assert!(!preview.tab_slot);
    let expected = Rect::from_min_max(
        pos2(editor_rect.left(), editor_rect.top() + drag::TAB_BAR_HEIGHT),
        editor_rect.max,
    );
    assert_eq!(
        preview.rect, expected,
        "the editor's tab strip appears on drop, so the preview must skip it"
    );
    release_at(&mut app, &ctx, point);
    frame(&mut app, &ctx, vec![]);
    let tree = app.panels.tree.as_ref().ok_or("tree")?;
    let events = tree.tiles.find_pane(&Pane::Events).ok_or("events")?;
    assert_eq!(tree.tiles.parent_of(events), Some(editor_group));
    let landed = tree.tiles.rect(events).ok_or("landed pane rect")?;
    for (got, want) in [
        (landed.min.x, preview.rect.min.x),
        (landed.min.y, preview.rect.min.y),
        (landed.max.x, preview.rect.max.x),
        (landed.max.y, preview.rect.max.y),
    ] {
        assert!(
            (got - want).abs() < 0.6,
            "editor centre tab drop: {landed:?} vs preview {:?}",
            preview.rect
        );
    }
    Ok(())
}

fn faults_layout_tree(tile_width: f32) -> (Tree<Pane>, TileId) {
    let mut tiles = Tiles::default();
    let faults = tiles.insert_pane(Pane::Faults);
    let editor = tiles.insert_pane(Pane::Editor);
    let root = tiles.insert_horizontal_tile(vec![faults, editor]);
    let share = (tile_width / (1400.0 - drag::SPLIT_GAP)).clamp(0.05, 0.95);
    set_shares(&mut tiles, root, &[(faults, share), (editor, 1.0 - share)]);
    (
        Tree::new(egui::Id::NULL.with("faults-layout-test"), root, tiles),
        faults,
    )
}

#[test]
fn faults_panel_fits_minimum_width_and_responsive_columns_with_long_captions() -> TestResult {
    faults_panel_layout_cases(false)
}

#[test]
fn faults_panel_fits_minimum_width_and_responsive_columns_with_active_long_faults() -> TestResult {
    faults_panel_layout_cases(true)
}

fn faults_panel_layout_cases(active_faults: bool) -> TestResult {
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for (lesson, tile_width) in [
        ("pumps", 230.0_f32),
        ("star_delta", 230.0),
        ("motor", 230.0),
        ("parking", 230.0),
        ("parking", 534.0),
        ("pumps", 534.0),
        ("panel", 534.0),
        ("gate", 534.0),
        ("elevator", 230.0),
        ("elevator", 534.0),
        ("elevator", 550.0),
        ("elevator", 780.0),
        ("parking", 780.0),
        ("pumps", 780.0),
        ("panel", 780.0),
        ("gate", 780.0),
    ] {
        let mut app = Workbench::from_lesson(lesson)?;
        let (tree, faults_tile) = faults_layout_tree(tile_width);
        app.panels.tree = Some(tree);
        if active_faults {
            // Give every port the longest label allowed for it: the selected text used to
            // grow the combo button beyond the pane and column boundaries.
            let mut injected = 0;
            for port in app.sim.plant.ports().to_vec() {
                let longest = clp_plant::Fault::PORT_FAULTS
                    .iter()
                    .copied()
                    .filter(|f| f.allowed(&port))
                    .max_by_key(|f| f.label_for(&port).chars().count());
                if let Some(fault) = longest {
                    app.sim.inject(port.name, Some(fault))?;
                    injected += 1;
                }
            }
            assert!(injected > 0, "{lesson}: no allowed fault to inject");
        }
        let mut shapes = Vec::new();
        for _ in 0..3 {
            shapes = frame_shapes(&mut app, &ctx, vec![]);
        }
        let ports: Vec<String> = app
            .sim
            .plant
            .ports()
            .iter()
            .map(|port| crate::app::process::caption(port.name).to_owned())
            .collect();
        let tree = app.panels.tree.as_ref().ok_or("tree")?;
        let pane_rect = tree.tiles.rect(faults_tile).ok_or("faults pane rect")?;
        let group = tree.tiles.parent_of(faults_tile).ok_or("faults group")?;
        let group_rect = tree.tiles.rect(group).ok_or("faults group rect")?;
        assert!(
            (pane_rect.width() - tile_width).abs() < 2.0,
            "{lesson} at {tile_width}: pane width {:.1}",
            pane_rect.width()
        );
        let in_pane: Vec<&egui::epaint::ClippedShape> = shapes
            .iter()
            .filter(|item| {
                item.clip_rect.left() >= pane_rect.left() - 1.0
                    && item.clip_rect.top() >= pane_rect.top() - 1.0
                    && item.clip_rect.bottom() <= pane_rect.bottom() + 1.0
                    && item.clip_rect.right() <= pane_rect.right() + 1.0
            })
            .collect();
        assert!(
            !in_pane.is_empty(),
            "{lesson} at {tile_width}: no Faults shapes"
        );
        for item in &in_pane {
            let rect = item.shape.visual_bounding_rect();
            assert!(
                rect.left() >= group_rect.left() - 0.5 && rect.right() <= group_rect.right() + 0.5,
                "{lesson} at {tile_width}: shape {:?} outside pane {group_rect:?}",
                item.shape
            );
        }
        // Responsive columns are equal shares of the usable width (pane minus 14 px margins),
        // with the same 7 px spacing used by `ui.columns`.
        let content_width = pane_rect.width() - 28.0;
        let columns = ((content_width / 250.0).floor() as usize).clamp(1, 3);
        let column_width =
            (content_width - 7.0 * columns.saturating_sub(1) as f32) / columns as f32;
        let column_x =
            |column: usize| pane_rect.left() + 14.0 + column as f32 * (column_width + 7.0);
        // Combo boxes and captions of every port row stay inside the row's own column.
        let text_rects: Vec<(String, Rect)> = in_pane
            .iter()
            .filter_map(|item| match &item.shape {
                egui::Shape::Text(text) => {
                    Some((text.galley.text().to_owned(), text.visual_bounding_rect()))
                }
                _ => None,
            })
            .collect();
        let first_port_top = text_rects
            .iter()
            .filter(|(text, _)| ports.iter().any(|caption| caption == text))
            .map(|(_, rect)| rect.top())
            .reduce(f32::min)
            .ok_or_else(|| format!("{lesson} at {tile_width}: missing fault captions"))?;
        for item in &in_pane {
            let rect = item.shape.visual_bounding_rect();
            if rect.top() < first_port_top - 1.0 {
                continue;
            }
            let inside_column = (0..columns).any(|column| {
                let left = column_x(column);
                rect.left() >= left - 0.8 && rect.right() <= left + column_width + 0.8
            });
            assert!(
                inside_column,
                "{lesson} at {tile_width} ({columns} col): {:?} {rect:?} crosses its column \
                 (columns start at {}..{:.1})",
                item.shape,
                column_x(0),
                column_x(columns - 1) + column_width
            );
        }
        // Long captions in neighbouring columns must not overlap each other or any combo text.
        for i in 0..text_rects.len() {
            for j in i + 1..text_rects.len() {
                let (a, ar) = &text_rects[i];
                let (b, br) = &text_rects[j];
                let overlap_x = (ar.right().min(br.right()) - ar.left().max(br.left())).max(0.0);
                let overlap_y = (ar.bottom().min(br.bottom()) - ar.top().max(br.top())).max(0.0);
                assert!(
                    overlap_x <= 0.5 || overlap_y <= 0.5,
                    "{lesson} at {tile_width}: text {a:?} {ar:?} overlaps {b:?} {br:?}"
                );
            }
        }
        if lesson == "parking" {
            let columns_with_captions = (0..columns)
                .filter(|&column| {
                    text_rects.iter().any(|(text, rect)| {
                        ports.iter().any(|caption| caption == text)
                            && (rect.left() - column_x(column)).abs() < 1.0
                    })
                })
                .count();
            assert_eq!(
                columns_with_captions, columns,
                "parking at {tile_width}: expected {columns} populated columns"
            );
        }
    }
    Ok(())
}

#[test]
fn palette_tab_drop_on_editor_preview_matches_the_landed_pane() -> TestResult {
    let (mut app, ctx) = prepared()?;
    let tree = app.panels.tree.as_ref().ok_or("tree")?;
    let editor_tile = tree.tiles.find_pane(&Pane::Editor).ok_or("editor")?;
    let editor_group = tree.tiles.parent_of(editor_tile).ok_or("editor group")?;
    let editor_rect = tree.tiles.rect(editor_group).ok_or("editor rect")?;
    let workspace = tree.tiles.parent_of(editor_group).ok_or("workspace")?;
    let workspace_rect = tree.tiles.rect(workspace).ok_or("workspace rect")?;
    assert!(
        workspace_rect.top() < editor_rect.top(),
        "the Palette tab block must sit above the editor group: {workspace_rect:?} {editor_rect:?}"
    );
    let palette_tab = pane_tab_center(&app, Pane::Instructions).ok_or("palette tab")?;
    let point = editor_rect.center();
    drag_tab_to(&mut app, &ctx, palette_tab, point);
    let preview = app.panels.drag_preview.ok_or("missing tab preview")?;
    assert_eq!(preview.kind, drag::DropKind::Tab, "{preview:?}");
    assert_eq!(preview.target, editor_group);
    assert!(!preview.tab_slot);
    let expected = Rect::from_min_max(
        pos2(
            workspace_rect.left(),
            workspace_rect.top() + drag::TAB_BAR_HEIGHT,
        ),
        workspace_rect.max,
    );
    assert_eq!(
        preview.rect, expected,
        "the Palette is the only tab above the editor: dropping it into the editor collapses the \
         vertical block, so the preview must already cover the editor's final (taller) area"
    );
    release_at(&mut app, &ctx, point);
    frame(&mut app, &ctx, vec![]);
    let tree = app.panels.tree.as_ref().ok_or("tree")?;
    let palette = tree.tiles.find_pane(&Pane::Instructions).ok_or("palette")?;
    assert_eq!(tree.tiles.parent_of(palette), Some(editor_group));
    let landed = tree.tiles.rect(palette).ok_or("landed pane rect")?;
    for (got, want) in [
        (landed.min.x, preview.rect.min.x),
        (landed.min.y, preview.rect.min.y),
        (landed.max.x, preview.rect.max.x),
        (landed.max.y, preview.rect.max.y),
    ] {
        assert!(
            (got - want).abs() < 0.6,
            "palette centre tab drop: {landed:?} vs preview {:?}",
            preview.rect
        );
    }
    Ok(())
}

#[test]
fn undo_advertised_with_newer_draft_is_a_noop() -> TestResult {
    // Um rascunho de texto ainda inválido (não commitado) é editado de propósito.
    let (mut app, ctx) = prepared()?;
    app.execute_command(&ctx, palette::CommandAction::Page(Page::Text));
    frame(&mut app, &ctx, vec![]);
    let field = app.source_id.ok_or("editor de texto")?;
    ctx.memory_mut(|memory| memory.request_focus(field));
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::Text("rascunho invalido A".into())],
    );

    // Depois do rascunho, muda o layout de propósito: esconde o painel Eventos.
    let before = app.panels.tree.clone();
    app.hide_panel(Pane::Events);
    frame(&mut app, &ctx, vec![]);
    let moved = app.panels.tree.clone();
    assert_ne!(moved, before);

    // Edita o rascunho de novo: agora o texto é mais recente que o passo de layout.
    let field = app.source_id.ok_or("editor de texto")?;
    ctx.memory_mut(|memory| memory.request_focus(field));
    frame(&mut app, &ctx, vec![egui::Event::Text(" mais".into())]);
    let draft = app.source.clone();
    let revision = app.editor.revision;
    let (can_undo, _) = app.history_availability();

    frame(&mut app, &ctx, ctrl(Key::Z));
    let noop = app.panels.tree == moved && app.source == draft && app.editor.revision == revision;
    assert!(
        !(can_undo && noop),
        "T-55: Desfazer aparece habilitado (can_undo={can_undo}), mas Ctrl+Z não alterou layout, rascunho nem programa"
    );
    Ok(())
}

#[test]
fn undo_disabled_reason_clears_after_reverting_the_invalid_draft() -> TestResult {
    let (mut app, ctx) = prepared()?;
    app.execute_command(&ctx, palette::CommandAction::Page(Page::Text));
    frame(&mut app, &ctx, vec![]);
    let field = app.source_id.ok_or("editor de texto")?;
    ctx.memory_mut(|memory| memory.request_focus(field));
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::Text("rascunho invalido A".into())],
    );
    let before = app.panels.tree.clone();
    app.hide_panel(Pane::Events);
    frame(&mut app, &ctx, vec![]);
    let moved = app.panels.tree.clone();
    assert_ne!(moved, before);
    let field = app.source_id.ok_or("editor de texto")?;
    ctx.memory_mut(|memory| memory.request_focus(field));
    frame(&mut app, &ctx, vec![egui::Event::Text(" mais".into())]);

    assert_eq!(app.history_availability(), (false, false));
    let reason = app.history_block_reason(true).unwrap_or("");
    assert!(reason.contains("rascunho inválido"), "{reason}");
    assert!(reason.contains("aba Texto"), "{reason}");
    assert_eq!(app.history_block_reason(false), None);

    app.source = formatted_program(&app.editor.project);
    assert_eq!(app.history_availability(), (true, false));
    assert_eq!(app.history_block_reason(true), None);
    frame(&mut app, &ctx, ctrl(Key::Z));
    assert_eq!(app.panels.tree, before);
    Ok(())
}

fn pou_tree_project() -> Result<clp_scenario::Project, Box<dyn Error>> {
    use clp_scenario::{Pou, PouBody, PouInterface, PouType, PouVar};
    let mut project = clp_scenario::Project::free("POUs", "siemens")?;
    project.program = "USE(U1, Counter, I0.0, Q0.0)\nFC(Bump, MW0, MW1)".parse()?;
    project.st = Some("Q0.1 := I0.1;".into());
    let fb_interface = PouInterface {
        inputs: vec![PouVar::new("IN", PouType::Bool)],
        outputs: vec![PouVar::new("OUT", PouType::Bool)],
        inouts: vec![],
        locals: vec![PouVar::new("Count", PouType::Int).with_initial("5")],
        temps: vec![PouVar::new("Tmp", PouType::Bool)],
    };
    let diagram = "NO(IN) ADD(Count, 1, Count)\nNO(IN) EQ(Count, 8) COIL(OUT)".parse()?;
    let fc_interface = PouInterface {
        inputs: vec![PouVar::new("X", PouType::Int)],
        outputs: vec![PouVar::new("Y", PouType::Int)],
        inouts: vec![],
        locals: vec![PouVar::new("Tmp", PouType::Int)],
        temps: vec![],
    };
    let fc_body = "MOVE(X, Tmp)\nADD(Tmp, 1, Tmp)\nMOVE(Tmp, Y)".parse()?;
    project.pous = vec![
        Pou::function_block("Counter", fb_interface, PouBody::Ladder(diagram))
            .with_comment("Conta pulsos."),
        Pou::function("Bump", fc_interface, PouBody::Ladder(fc_body)),
    ];
    Ok(project)
}

fn frame_shapes_sized(
    app: &mut Workbench,
    ctx: &Context,
    events: Vec<egui::Event>,
    size: egui::Vec2,
) -> Vec<egui::epaint::ClippedShape> {
    let mut raw = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), size)),
        ..Default::default()
    };
    raw.events = events;
    let mut output = ctx.run_ui(raw, |ui| app.show(ui));
    output.textures_delta.clear();
    output.shapes
}

fn click_at_sized(
    app: &mut Workbench,
    ctx: &Context,
    pos: egui::Pos2,
    size: egui::Vec2,
) -> Vec<egui::epaint::ClippedShape> {
    frame_shapes_sized(app, ctx, vec![egui::Event::PointerMoved(pos)], size);
    frame_shapes_sized(app, ctx, vec![pointer(pos, true)], size);
    frame_shapes_sized(app, ctx, vec![pointer(pos, false)], size);
    let mut shapes = Vec::new();
    for _ in 0..10 {
        shapes = frame_shapes_sized(app, ctx, vec![], size);
    }
    shapes
}

fn shapes_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
    shapes
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect()
}

fn text_rects(shapes: &[egui::epaint::ClippedShape], wanted: &str) -> Vec<Rect> {
    shapes
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Text(text) if text.galley.text() == wanted => {
                Some(text.visual_bounding_rect())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn pou_tree_lists_programs_blocks_functions_and_interfaces() -> TestResult {
    let mut app = Workbench::new(pou_tree_project()?)?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    app.reveal(Pane::Pous);
    let mut shapes = Vec::new();
    for _ in 0..4 {
        shapes = frame_shapes_sized(&mut app, &ctx, vec![], vec2(1400.0, 1600.0));
    }
    let texts = shapes_texts(&shapes);
    for needle in [
        "Árvore de POUs",
        "PROGRAM",
        "Main",
        "Main_ST",
        "FB",
        "Counter",
        "IN : BOOL",
        "OUT : BOOL",
        "Count : INT := 5",
        "Tmp : BOOL",
        "USE U1 : Counter",
        "FC Bump",
        "U1 · DB1",
        "Conta pulsos.",
        "Abrir no editor",
    ] {
        assert!(
            texts.iter().any(|text| text.contains(needle)),
            "missing {needle:?} in {texts:?}"
        );
    }
    assert_eq!(text_rects(&shapes, "Abrir no editor").len(), 2);

    // Clicar no nome recolhe o bloco e libera espaço para a função abaixo.
    let counter = text_rects(&shapes, "Counter")
        .into_iter()
        .next()
        .ok_or("missing Counter header")?;
    shapes = click_at_sized(&mut app, &ctx, counter.center(), vec2(1400.0, 1600.0));
    let collapsed = shapes_texts(&shapes);
    assert!(
        !collapsed.iter().any(|text| text == "Count : INT := 5"),
        "collapsed POU still shows its interface"
    );
    for needle in ["Bump", "X : INT", "Y : INT", "Tmp : INT"] {
        assert!(
            collapsed.iter().any(|text| text == needle),
            "missing {needle:?} after collapsing Counter: {collapsed:?}"
        );
    }
    shapes = click_at_sized(&mut app, &ctx, counter.center(), vec2(1400.0, 1600.0));
    assert!(
        shapes_texts(&shapes)
            .iter()
            .any(|text| text == "Count : INT := 5"),
        "expanded POU should show its interface again"
    );

    // O botão do Main_ST leva a página Texto Estruturado.
    let mut buttons = text_rects(&shapes, "Abrir no editor");
    buttons.sort_by(|a, b| a.top().total_cmp(&b.top()));
    let second = *buttons.last().ok_or("missing editor button")?;
    click_at_sized(&mut app, &ctx, second.center(), vec2(1400.0, 1600.0));
    assert!(matches!(app.page, Page::St));
    Ok(())
}

#[test]
fn pou_tree_opens_st_pou_body_and_returns_to_main_st() -> TestResult {
    use super::super::st::StTarget;
    use clp_scenario::{Pou, PouBody, PouInterface, PouType, PouVar};
    let mut project = clp_scenario::Project::free("POUs ST", "siemens")?;
    project.program = "NO(I0.0) COIL(Q0.0)".parse()?;
    project.st = Some("Q0.1 := I0.1;".into());
    let interface = PouInterface {
        inputs: vec![PouVar::new("In", PouType::Bool)],
        outputs: vec![PouVar::new("Out", PouType::Bool)],
        ..PouInterface::default()
    };
    project.pous = vec![Pou::function_block(
        "Latch",
        interface,
        PouBody::St("Out := In;".into()),
    )];
    let mut app = Workbench::new(project)?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    app.reveal(Pane::Pous);
    let size = vec2(1400.0, 1600.0);
    let mut shapes = Vec::new();
    for _ in 0..4 {
        shapes = frame_shapes_sized(&mut app, &ctx, vec![], size);
    }
    assert_eq!(text_rects(&shapes, "Abrir no editor").len(), 3);
    let mut buttons = text_rects(&shapes, "Abrir no editor");
    buttons.sort_by(|a, b| a.top().total_cmp(&b.top()));
    // Main Ladder, Main_ST, then the Latch ST POU.
    let latch = *buttons.last().ok_or("missing POU editor button")?;
    shapes = click_at_sized(&mut app, &ctx, latch.center(), size);
    assert!(matches!(app.page, Page::St));
    assert_eq!(app.st_target, StTarget::Pou("Latch".into()));
    assert_eq!(app.st_source, "Out := In;");
    let texts = shapes_texts(&shapes);
    assert!(
        texts
            .iter()
            .any(|text| text.contains("POU Latch · corpo em Texto Estruturado")),
        "{texts:?}"
    );
    assert!(texts.iter().any(|text| text == "Voltar ao Main ST"));

    // Main_ST resets the target to Main even while a POU body is open.
    let mut buttons = text_rects(&shapes, "Abrir no editor");
    buttons.sort_by(|a, b| a.top().total_cmp(&b.top()));
    let main_st = *buttons.get(1).ok_or("missing Main_ST editor button")?;
    shapes = click_at_sized(&mut app, &ctx, main_st.center(), size);
    assert!(matches!(app.page, Page::St));
    assert_eq!(app.st_target, StTarget::Main);
    assert_eq!(app.st_source, "Q0.1 := I0.1;");
    let texts = shapes_texts(&shapes);
    assert!(
        texts.iter().any(|text| text.contains("sem erros")),
        "Main ST should open clean: {texts:?}"
    );
    assert!(!texts.iter().any(|text| text.contains("POU Latch · corpo")));
    Ok(())
}
