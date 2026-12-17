//! Round 15 overlay regressions: overlays stay inside the visible screen on the web/native small
//! windows, the Ladder context menu fits at 800×600, and the status bar / plant header never
//! overlap at 800×600.
use clp_gui::Workbench;
use eframe::egui;
use std::collections::HashMap;
use std::error::Error;

type TestResult = Result<(), Box<dyn Error>>;

fn frame(
    app: &mut Workbench,
    ctx: &egui::Context,
    width: f32,
    height: f32,
    insets: Option<[f32; 4]>,
    events: Vec<egui::Event>,
) -> Vec<egui::epaint::ClippedShape> {
    let mut raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(width, height),
        )),
        events,
        ..Default::default()
    };
    if let Some([left, right, top, bottom]) = insets {
        raw.safe_area_insets = Some(egui::SafeAreaInsets(egui::epaint::MarginF32 {
            left,
            right,
            top,
            bottom,
        }));
    }
    let mut out = ctx.run_ui(raw, |ui| app.show(ui));
    out.textures_delta.clear();
    out.shapes
}

fn texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
    shapes
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect()
}

fn text_rect(shapes: &[egui::epaint::ClippedShape], title: &str) -> Option<egui::Rect> {
    shapes.iter().find_map(|item| match &item.shape {
        egui::Shape::Text(text) if text.galley.text() == title => Some(text.visual_bounding_rect()),
        _ => None,
    })
}

fn panel_text_rect(shapes: &[egui::epaint::ClippedShape], title: &str) -> Option<egui::Rect> {
    shapes.iter().find_map(|item| match &item.shape {
        egui::Shape::Text(text) if text.galley.text() == title => {
            let rect = text.visual_bounding_rect();
            (rect.top() > 90.0).then_some(rect)
        }
        _ => None,
    })
}

fn key(key: egui::Key, modifiers: egui::Modifiers, pressed: bool) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    }
}

fn palette_command(
    app: &mut Workbench,
    ctx: &egui::Context,
    width: f32,
    height: f32,
    insets: Option<[f32; 4]>,
    query: &str,
) {
    frame(
        app,
        ctx,
        width,
        height,
        insets,
        vec![key(egui::Key::K, egui::Modifiers::COMMAND, true)],
    );
    frame(
        app,
        ctx,
        width,
        height,
        insets,
        vec![key(egui::Key::K, egui::Modifiers::COMMAND, false)],
    );
    frame(app, ctx, width, height, insets, vec![]);
    frame(
        app,
        ctx,
        width,
        height,
        insets,
        vec![egui::Event::Text(query.into())],
    );
    frame(app, ctx, width, height, insets, vec![]);
    for pressed in [true, false] {
        frame(
            app,
            ctx,
            width,
            height,
            insets,
            vec![key(egui::Key::Enter, egui::Modifiers::NONE, pressed)],
        );
    }
    for _ in 0..3 {
        frame(app, ctx, width, height, insets, vec![]);
    }
}

#[test]
fn status_bar_controls_do_not_overlap_at_narrow_widths() -> TestResult {
    let mut failures = Vec::new();
    for width in [800.0_f32, 840.0, 880.0, 900.0, 920.0, 1400.0] {
        let mut app = Workbench::from_lesson("tank")?;
        let ctx = egui::Context::default();
        Workbench::configure(&ctx);
        for _ in 0..4 {
            frame(&mut app, &ctx, width, 600.0, None, vec![]);
        }
        palette_command(&mut app, &ctx, width, 600.0, None, "Reproduzir cenário");
        assert!(
            texts(&frame(&mut app, &ctx, width, 600.0, None, vec![]))
                .contains(&"Encerrar".to_owned())
        );
        let shapes = frame(&mut app, &ctx, width, 600.0, None, vec![]);
        let scan = text_rect(&shapes, "Scan 0   /   20 ms")
            .or_else(|| {
                shapes.iter().find_map(|item| match &item.shape {
                    egui::Shape::Text(t) if t.galley.text().starts_with("Scan ") => {
                        Some(t.visual_bounding_rect())
                    }
                    _ => None,
                })
            })
            .ok_or("missing scan readout")?;
        let items: Vec<(String, egui::Rect)> = shapes
            .iter()
            .filter_map(|item| match &item.shape {
                egui::Shape::Text(text) => {
                    let rect = text.visual_bounding_rect();
                    (rect.top() >= scan.top() - 3.0 && rect.bottom() <= 602.0)
                        .then(|| (text.galley.text().to_owned(), rect))
                }
                _ => None,
            })
            .collect();
        assert!(
            items.iter().any(|(text, _)| text == "Encerrar"),
            "{width}: missing Encerrar in status bar: {items:?}"
        );
        for i in 0..items.len() {
            for j in i + 1..items.len() {
                let (a, ar) = &items[i];
                let (b, br) = &items[j];
                let overlap_x = (ar.right().min(br.right()) - ar.left().max(br.left())).max(0.0);
                let overlap_y = (ar.bottom().min(br.bottom()) - ar.top().max(br.top())).max(0.0);
                if overlap_x > 0.5 && overlap_y > 0.5 {
                    failures.push(format!(
                        "{width}px: '{a}' {ar:?} overlaps '{b}' {br:?} by {overlap_x:.0}px"
                    ));
                }
            }
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!("T-51: {}", failures.join("; ")).into())
    }
}

#[test]
fn plant_header_stays_clear_of_buttons_at_narrow_widths() -> TestResult {
    let ctx = egui::Context::default();
    Workbench::configure(&ctx);
    let mut failures = Vec::new();
    for width in [800.0_f32, 840.0, 880.0, 900.0, 920.0, 1366.0] {
        let mut app = Workbench::from_lesson("tank")?;
        for _ in 0..4 {
            frame(&mut app, &ctx, width, 600.0, None, vec![]);
        }
        let shapes = frame(&mut app, &ctx, width, 600.0, None, vec![]);
        let title = panel_text_rect(&shapes, "Tanque liga-desliga");
        let button = panel_text_rect(&shapes, "Visão elétrica");
        let (Some(title), Some(button)) = (title, button) else {
            failures.push(format!(
                "{width:.0}px: título presente={}, botão Visão elétrica presente={}",
                title.is_some(),
                button.is_some()
            ));
            continue;
        };
        let overlap = title.right() - button.left();
        if overlap > 0.5 {
            failures.push(format!(
                "{width:.0}px: plant title [{:.0}..{:.0}] overlaps 'Visão elétrica' [{:.0}..{:.0}] by {overlap:.0}px",
                title.left(),
                title.right(),
                button.left(),
                button.right()
            ));
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!("T-52: {}", failures.join("; ")).into())
    }
}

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

fn content_rect(width: f32, height: f32, insets: [f32; 4]) -> egui::Rect {
    let [left, right, top, bottom] = insets;
    egui::Rect::from_min_max(
        egui::pos2(left, top),
        egui::pos2(width - right, height - bottom),
    )
}

fn assert_inside(
    label: &str,
    rect: Option<egui::Rect>,
    content: egui::Rect,
    failures: &mut Vec<String>,
) {
    let Some(rect) = rect else {
        failures.push(format!("{label}: missing rect"));
        return;
    };
    let eps = 1.5;
    if rect.left() < content.left() - eps
        || rect.top() < content.top() - eps
        || rect.right() > content.right() + eps
        || rect.bottom() > content.bottom() + eps
    {
        failures.push(format!(
            "{label}: {rect:?} outside visible area {content:?}"
        ));
    }
}

fn assert_window_inside(
    label: &str,
    rect: Option<egui::Rect>,
    content: egui::Rect,
    failures: &mut Vec<String>,
) {
    let Some(rect) = rect else {
        failures.push(format!("{label}: missing area rect"));
        return;
    };
    let eps = 2.0;
    if rect.left() < content.left() - eps
        || rect.top() < content.top() - eps
        || rect.right() > content.right() + eps
        || rect.bottom() > content.bottom() + eps
    {
        failures.push(format!(
            "{label}: window {rect:?} outside visible area {content:?}"
        ));
    }
}

fn area_rect(ctx: &egui::Context, id: egui::Id) -> Option<egui::Rect> {
    ctx.memory(|memory| memory.area_rect(id))
}

fn window_id(title: &str) -> egui::Id {
    egui::Id::unique(Some(std::borrow::Cow::Borrowed(title)))
}

fn blank_app() -> Result<Workbench, Box<dyn Error>> {
    let mut app = Workbench::from_lesson("tank")?;
    app.restore_layout(None);
    Ok(app)
}

#[test]
fn floating_windows_fit_the_visible_web_viewport() -> TestResult {
    let cases = [
        (
            "zoom150-topo",
            920.0_f32,
            620.0_f32,
            [0.0_f32, 48.0, 0.0, 242.0],
        ),
        ("zoom125-topo", 1046.0, 620.0, [0.0, 0.0, 0.0, 154.0]),
        ("zoom150-rolado", 920.0, 620.0, [0.0, 48.0, 180.0, 0.0]),
    ];
    let commands = [
        ("Desafios", "Abrir desafios", window_id("Desafios")),
        (
            "Trilha de aulas",
            "Abrir trilha de aulas",
            window_id("Trilha de aulas"),
        ),
        (
            "Biblioteca de cartas",
            "Abrir biblioteca de cartas",
            egui::Id::unique("cards-collection"),
        ),
        (
            "Fiação da planta",
            "Fiação da planta",
            egui::Id::NULL.with("wiring-window"),
        ),
        (
            "Renomear tag",
            "Renomear tag",
            egui::Id::NULL.with("rename-tag-window"),
        ),
        (
            "Novo projeto",
            "Novo projeto",
            egui::Id::unique("new-project"),
        ),
    ];
    let mut failures = Vec::new();
    for (case, width, height, insets) in cases {
        let content = content_rect(width, height, insets);
        let ctx = egui::Context::default();
        Workbench::configure(&ctx);

        // Atalhos da bancada (F1)
        let mut app = blank_app()?;
        for pressed in [true, false] {
            frame(
                &mut app,
                &ctx,
                width,
                height,
                Some(insets),
                vec![key(egui::Key::F1, egui::Modifiers::NONE, pressed)],
            );
        }
        for _ in 0..3 {
            frame(&mut app, &ctx, width, height, Some(insets), vec![]);
        }
        assert_window_inside(
            &format!("{case} Atalhos da bancada"),
            area_rect(&ctx, window_id("Atalhos da bancada")),
            content,
            &mut failures,
        );
        let shapes = frame(&mut app, &ctx, width, height, Some(insets), vec![]);
        for text in ["Atalhos da bancada", "Iniciar tutorial interativo"] {
            let rect = text_rect(&shapes, text);
            assert_inside(
                &format!("{case} texto {text}"),
                rect,
                content,
                &mut failures,
            );
        }
        ctx.memory_mut(|memory| memory.reset_areas());

        for (name, query, id) in commands {
            let mut app = blank_app()?;
            palette_command(&mut app, &ctx, width, height, Some(insets), query);
            for _ in 0..2 {
                frame(&mut app, &ctx, width, height, Some(insets), vec![]);
            }
            assert_window_inside(
                &format!("{case} {name}"),
                area_rect(&ctx, id),
                content,
                &mut failures,
            );
            let shapes = frame(&mut app, &ctx, width, height, Some(insets), vec![]);
            match name {
                "Desafios" => {
                    for text in ["Desafios", "Abrir desafio"] {
                        assert_inside(
                            &format!("{case} texto {text}"),
                            text_rect(&shapes, text),
                            content,
                            &mut failures,
                        );
                    }
                }
                "Novo projeto" => {
                    for text in ["Novo projeto", "Criar projeto"] {
                        assert_inside(
                            &format!("{case} texto {text}"),
                            text_rect(&shapes, text),
                            content,
                            &mut failures,
                        );
                    }
                }
                "Fiação da planta" => {
                    assert_inside(
                        &format!("{case} texto Aplicar fiação"),
                        text_rect(&shapes, "Aplicar fiação"),
                        content,
                        &mut failures,
                    );
                }
                _ => {}
            }
            ctx.memory_mut(|memory| memory.reset_areas());
        }

        // Paleta de comandos (modal)
        let mut app = blank_app()?;
        for pressed in [true, false] {
            frame(
                &mut app,
                &ctx,
                width,
                height,
                Some(insets),
                vec![key(egui::Key::K, egui::Modifiers::COMMAND, pressed)],
            );
        }
        for _ in 0..2 {
            frame(&mut app, &ctx, width, height, Some(insets), vec![]);
        }
        assert_window_inside(
            &format!("{case} Paleta"),
            area_rect(&ctx, egui::Id::unique("command-palette")),
            content,
            &mut failures,
        );
        let shapes = frame(&mut app, &ctx, width, height, Some(insets), vec![]);
        assert_inside(
            &format!("{case} texto Paleta de comandos"),
            text_rect(&shapes, "Paleta de comandos"),
            content,
            &mut failures,
        );
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!("D-41: {}", failures.join("; ")).into())
    }
}

#[test]
fn first_run_prompt_fits_the_visible_web_viewport() -> TestResult {
    let cases = [
        (
            "zoom150-topo",
            920.0_f32,
            620.0_f32,
            [0.0_f32, 48.0, 0.0, 242.0],
        ),
        ("zoom125-topo", 1046.0, 620.0, [0.0, 0.0, 0.0, 154.0]),
        ("zoom150-rolado", 920.0, 620.0, [0.0, 48.0, 180.0, 0.0]),
    ];
    let mut failures = Vec::new();
    for (case, width, height, insets) in cases {
        let content = content_rect(width, height, insets);
        let ctx = egui::Context::default();
        Workbench::configure(&ctx);
        let storage = MemoryStorage::default();
        let mut app = Workbench::from_lesson("tank")?;
        app.restore_layout(Some(&storage));
        for _ in 0..3 {
            frame(&mut app, &ctx, width, height, Some(insets), vec![]);
        }
        assert_window_inside(
            &format!("{case} prompt"),
            area_rect(&ctx, egui::Id::NULL.with("experience-prompt")),
            content,
            &mut failures,
        );
        let shapes = frame(&mut app, &ctx, width, height, Some(insets), vec![]);
        for text in [
            "Como você quer começar?",
            "Dá para trocar a qualquer hora em Exibir → Modo da interface.",
        ] {
            assert_inside(
                &format!("{case} prompt {text}"),
                text_rect(&shapes, text),
                content,
                &mut failures,
            );
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!("D-41 prompt: {}", failures.join("; ")).into())
    }
}

#[test]
fn ladder_context_menu_fits_small_viewport() -> TestResult {
    let ctx = egui::Context::default();
    Workbench::configure(&ctx);
    let mut app = blank_app()?;
    let width = 920.0;
    let height = 620.0;
    // 800×600 browser window with the 82 px "screen too small" note above the canvas.
    let insets = [0.0, 120.0, 0.0, 102.0];
    let content = content_rect(width, height, insets);
    for _ in 0..4 {
        frame(&mut app, &ctx, width, height, Some(insets), vec![]);
    }
    // The bottom panel's minimum height can leave the second title under its splitter.
    // Scroll 48 points so the menu would fit below the click on the full canvas,
    // but has to move to stay inside the visible 800×518 slice.
    wheel_at(
        &mut app,
        &ctx,
        (width, height, Some(insets)),
        content.center(),
        -6.0,
        8,
    );
    let shapes = frame(&mut app, &ctx, width, height, Some(insets), vec![]);
    let target = shapes
        .iter()
        .find_map(|item| match &item.shape {
            egui::Shape::Text(text) if text.galley.text().starts_with("Enche até") => {
                let rect = text.visual_bounding_rect();
                item.clip_rect
                    .intersect(content)
                    .contains_rect(rect)
                    .then(|| rect.center())
            }
            _ => None,
        })
        .ok_or("second rung comment missing or clipped")?;
    assert!(
        target.y > content.center().y,
        "test precondition: click near the bottom of the visible area, got {target:?}"
    );
    for pressed in [true, false] {
        frame(
            &mut app,
            &ctx,
            width,
            height,
            Some(insets),
            vec![
                egui::Event::PointerMoved(target),
                egui::Event::PointerButton {
                    pos: target,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    let shapes = frame(&mut app, &ctx, width, height, Some(insets), vec![]);
    let mut failures = Vec::new();
    for label in [
        "Editar comentário",
        "Copiar rede",
        "Recortar rede",
        "Colar rede",
        "Duplicar rede",
        "Remover rede",
    ] {
        let rect = shapes.iter().find_map(|item| match &item.shape {
            egui::Shape::Text(text) if text.galley.text() == label => {
                Some(text.visual_bounding_rect())
            }
            _ => None,
        });
        assert_inside(
            &format!("D-42 menu item {label}"),
            rect,
            content,
            &mut failures,
        );
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!("D-42: {}", failures.join("; ")).into())
    }
}

fn click_at(
    app: &mut Workbench,
    ctx: &egui::Context,
    width: f32,
    height: f32,
    insets: Option<[f32; 4]>,
    pos: egui::Pos2,
) {
    for pressed in [true, false] {
        frame(
            app,
            ctx,
            width,
            height,
            insets,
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
    for _ in 0..2 {
        frame(app, ctx, width, height, insets, vec![]);
    }
}

fn wheel_at(
    app: &mut Workbench,
    ctx: &egui::Context,
    screen: (f32, f32, Option<[f32; 4]>),
    pos: egui::Pos2,
    delta_y: f32,
    steps: usize,
) {
    let (width, height, insets) = screen;
    for _ in 0..steps {
        frame(
            app,
            ctx,
            width,
            height,
            insets,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, delta_y),
                    modifiers: egui::Modifiers::NONE,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                },
            ],
        );
    }
    frame(app, ctx, width, height, insets, vec![]);
}

#[test]
fn overlays_scroll_inside_and_detail_windows_fit_small_visible_screen() -> TestResult {
    let width = 920.0;
    let height = 620.0;
    let insets = [0.0, 48.0, 0.0, 242.0];
    let content = content_rect(width, height, insets);
    let ctx = egui::Context::default();
    Workbench::configure(&ctx);
    let mut failures = Vec::new();

    // Atalhos: the window fits and the scroll area reveals the last rows inside the screen.
    let mut app = blank_app()?;
    for pressed in [true, false] {
        frame(
            &mut app,
            &ctx,
            width,
            height,
            Some(insets),
            vec![key(egui::Key::F1, egui::Modifiers::NONE, pressed)],
        );
    }
    for _ in 0..2 {
        frame(&mut app, &ctx, width, height, Some(insets), vec![]);
    }
    let shortcuts = area_rect(&ctx, window_id("Atalhos da bancada"));
    assert_window_inside("Atalhos scroll", shortcuts, content, &mut failures);
    let center = shortcuts.map_or(content.center(), |rect| rect.center());
    let before = texts(&frame(&mut app, &ctx, width, height, Some(insets), vec![]));
    wheel_at(
        &mut app,
        &ctx,
        (width, height, Some(insets)),
        center,
        -260.0,
        6,
    );
    let after_shapes = frame(&mut app, &ctx, width, height, Some(insets), vec![]);
    let after = texts(&after_shapes);
    if before == after {
        failures.push("Atalhos: wheel over the window did not scroll its content".into());
    }
    // "Eventos" appears both in the panel list and elsewhere; "Mostrar ou ocultar painéis"
    // is a section heading near the bottom of the shortcut list.
    if let Some(heading) = text_rect(&after_shapes, "Mostrar ou ocultar painéis") {
        assert_inside(
            "Atalhos bottom after scroll",
            Some(heading),
            content,
            &mut failures,
        );
    } else if before.iter().any(|t| t == "Mostrar ou ocultar painéis") {
        failures.push("Atalhos: heading vanished instead of staying visible after scroll".into());
    }
    ctx.memory_mut(|memory| memory.reset_areas());

    // Desafios: last requirement reachable by scrolling the detail area inside the visible area.
    let mut app = blank_app()?;
    palette_command(
        &mut app,
        &ctx,
        width,
        height,
        Some(insets),
        "Abrir desafios",
    );
    for _ in 0..2 {
        frame(&mut app, &ctx, width, height, Some(insets), vec![]);
    }
    let challenge = area_rect(&ctx, window_id("Desafios"));
    assert_window_inside("Desafios scroll", challenge, content, &mut failures);
    let detail_pos = challenge.map_or(content.center(), |rect| {
        egui::pos2(rect.center().x, rect.bottom() - 70.0)
    });
    let shapes = frame(&mut app, &ctx, width, height, Some(insets), vec![]);
    assert_inside(
        "Desafios Abrir desafio visible",
        text_rect(&shapes, "Abrir desafio"),
        content,
        &mut failures,
    );
    wheel_at(
        &mut app,
        &ctx,
        (width, height, Some(insets)),
        detail_pos,
        -260.0,
        14,
    );
    let shapes = frame(&mut app, &ctx, width, height, Some(insets), vec![]);
    let last_requirement =
        "A sobrecarga (THERMAL) desliga o motor e ele não religa sozinho quando a falha some.";
    let reached = shapes.iter().any(|item| match &item.shape {
        egui::Shape::Text(text) if text.galley.text() == last_requirement => {
            content.contains_rect(text.visual_bounding_rect())
        }
        _ => false,
    });
    if !reached {
        let texts_after = texts(&shapes);
        failures.push(format!(
            "Desafios: last requirement not reachable by scrolling the detail area (last texts: {:?})",
            texts_after.iter().rev().take(6).collect::<Vec<_>>()
        ));
    }
    ctx.memory_mut(|memory| memory.reset_areas());

    // Trilha: the bottom action stays inside the visible window at 150% zoom.
    let mut app = blank_app()?;
    palette_command(
        &mut app,
        &ctx,
        width,
        height,
        Some(insets),
        "Abrir trilha de aulas",
    );
    for _ in 0..2 {
        frame(&mut app, &ctx, width, height, Some(insets), vec![]);
    }
    assert_window_inside(
        "Trilha",
        area_rect(&ctx, window_id("Trilha de aulas")),
        content,
        &mut failures,
    );
    let shapes = frame(&mut app, &ctx, width, height, Some(insets), vec![]);
    assert_inside(
        "Trilha Iniciar Caça-falhas",
        text_rect(&shapes, "Iniciar Caça-falhas (motor)"),
        content,
        &mut failures,
    );
    ctx.memory_mut(|memory| memory.reset_areas());

    // Planta ampliada.
    let mut app = blank_app()?;
    for _ in 0..3 {
        frame(&mut app, &ctx, width, height, Some(insets), vec![]);
    }
    let shapes = frame(&mut app, &ctx, width, height, Some(insets), vec![]);
    let expand = text_rect(&shapes, "Ampliar")
        .ok_or("missing Ampliar button")?
        .center();
    click_at(&mut app, &ctx, width, height, Some(insets), expand);
    for _ in 0..2 {
        frame(&mut app, &ctx, width, height, Some(insets), vec![]);
    }
    assert_window_inside(
        "Planta ampliada",
        area_rect(&ctx, egui::Id::unique("plant_zoom_window")),
        content,
        &mut failures,
    );
    let shapes = frame(&mut app, &ctx, width, height, Some(insets), vec![]);
    assert_inside(
        "Planta ampliada Tela cheia",
        text_rect(&shapes, "Tela cheia"),
        content,
        &mut failures,
    );
    ctx.memory_mut(|memory| memory.reset_areas());

    // Biblioteca de cartas -> detalhe da carta.
    let mut app = blank_app()?;
    palette_command(
        &mut app,
        &ctx,
        width,
        height,
        Some(insets),
        "Abrir biblioteca de cartas",
    );
    for _ in 0..2 {
        frame(&mut app, &ctx, width, height, Some(insets), vec![]);
    }
    let shapes = frame(&mut app, &ctx, width, height, Some(insets), vec![]);
    let card = text_rect(&shapes, "Contato NA (normalmente aberto)")
        .ok_or("missing card in the collection")?
        .center();
    click_at(&mut app, &ctx, width, height, Some(insets), card);
    for _ in 0..3 {
        frame(&mut app, &ctx, width, height, Some(insets), vec![]);
    }
    assert_window_inside(
        "Detalhe da carta",
        area_rect(&ctx, egui::Id::unique("cards-detail")),
        content,
        &mut failures,
    );
    let shapes = frame(&mut app, &ctx, width, height, Some(insets), vec![]);
    assert_inside(
        "Detalhe da carta voltar",
        text_rect(&shapes, "← Coleção"),
        content,
        &mut failures,
    );

    ctx.memory_mut(|memory| memory.reset_areas());

    // Diálogo de inserir elemento.
    let mut app = blank_app()?;
    palette_command(
        &mut app,
        &ctx,
        width,
        height,
        Some(insets),
        "Inserir elemento",
    );
    for _ in 0..2 {
        frame(&mut app, &ctx, width, height, Some(insets), vec![]);
    }
    assert_window_inside(
        "Inserir elemento",
        area_rect(&ctx, window_id("Inserir elemento")),
        content,
        &mut failures,
    );
    let shapes = frame(&mut app, &ctx, width, height, Some(insets), vec![]);
    for label in ["Inserir elemento", "Aplicar", "Cancelar"] {
        assert_inside(
            &format!("Inserir elemento {label}"),
            text_rect(&shapes, label),
            content,
            &mut failures,
        );
    }
    ctx.memory_mut(|memory| memory.reset_areas());

    // Diálogo de comentário da rede.
    let mut app = blank_app()?;
    palette_command(
        &mut app,
        &ctx,
        width,
        height,
        Some(insets),
        "Editar comentário da rede",
    );
    for _ in 0..2 {
        frame(&mut app, &ctx, width, height, Some(insets), vec![]);
    }
    assert_window_inside(
        "Comentário da rede",
        area_rect(&ctx, window_id("Comentário da rede")),
        content,
        &mut failures,
    );
    let shapes = frame(&mut app, &ctx, width, height, Some(insets), vec![]);
    for label in ["Comentário da rede", "Aplicar", "Cancelar"] {
        assert_inside(
            &format!("Comentário da rede {label}"),
            text_rect(&shapes, label),
            content,
            &mut failures,
        );
    }

    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!("D-41 extra: {}", failures.join("; ")).into())
    }
}

#[test]
fn open_window_follows_the_page_scroll_and_stays_visible() -> TestResult {
    let ctx = egui::Context::default();
    Workbench::configure(&ctx);
    let width = 920.0;
    let height = 620.0;
    let top = [0.0, 48.0, 0.0, 242.0];
    let scrolled = [0.0, 48.0, 180.0, 0.0];
    let mut app = blank_app()?;
    for pressed in [true, false] {
        frame(
            &mut app,
            &ctx,
            width,
            height,
            Some(top),
            vec![key(egui::Key::F1, egui::Modifiers::NONE, pressed)],
        );
    }
    for _ in 0..2 {
        frame(&mut app, &ctx, width, height, Some(top), vec![]);
    }
    let content_scrolled = content_rect(width, height, scrolled);
    for _ in 0..3 {
        frame(&mut app, &ctx, width, height, Some(scrolled), vec![]);
    }
    let mut failures = Vec::new();
    assert_window_inside(
        "Atalhos after page scroll",
        area_rect(&ctx, window_id("Atalhos da bancada")),
        content_scrolled,
        &mut failures,
    );
    let shapes = frame(&mut app, &ctx, width, height, Some(scrolled), vec![]);
    for text in ["Atalhos da bancada", "Iniciar tutorial interativo"] {
        assert_inside(
            &format!("Atalhos after page scroll {text}"),
            text_rect(&shapes, text),
            content_scrolled,
            &mut failures,
        );
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!("D-41 scroll: {}", failures.join("; ")).into())
    }
}

fn click_visible_text(
    app: &mut Workbench,
    ctx: &egui::Context,
    width: f32,
    height: f32,
    label: &str,
) -> bool {
    let shapes = frame(app, ctx, width, height, None, vec![]);
    let Some(pos) = shapes.iter().find_map(|item| match &item.shape {
        egui::Shape::Text(t) if t.galley.text() == label => {
            let rect = t.visual_bounding_rect();
            item.clip_rect
                .contains(rect.center())
                .then(|| rect.center())
        }
        _ => None,
    }) else {
        return false;
    };
    for pressed in [true, false] {
        frame(
            app,
            ctx,
            width,
            height,
            None,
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
    frame(app, ctx, width, height, None, vec![]);
    true
}

/// D-43: the fault-hunt answer controls must stay visible (not clipped by the short Exercise
/// panel) from 800×600 up, without the student having to discover a hidden scroll.
#[test]
fn fault_hunt_answer_controls_stay_visible_in_short_panels() -> TestResult {
    let ctx = egui::Context::default();
    Workbench::configure(&ctx);
    let mut failures = Vec::new();
    for (width, height) in [
        (800.0_f32, 600.0_f32),
        (920.0, 600.0),
        (920.0, 620.0),
        (1366.0, 768.0),
    ] {
        let mut app = Workbench::from_lesson("tank")?;
        palette_command(&mut app, &ctx, width, height, None, "caca falhas");
        if !click_visible_text(&mut app, &ctx, width, height, "Iniciar caça-falhas") {
            failures.push(format!("{width}x{height}: missing Iniciar caça-falhas"));
            continue;
        }
        let shapes = frame(&mut app, &ctx, width, height, None, vec![]);
        // The Plant pane also draws "Partida", sometimes outside its scroll area.
        // Check the controls in the same scroll area as the unique answer button.
        let Some(clip) = shapes.iter().find_map(|item| match &item.shape {
            egui::Shape::Text(t) if t.galley.text() == "Enviar diagnóstico" => {
                Some(item.clip_rect)
            }
            _ => None,
        }) else {
            failures.push(format!("{width}x{height}: missing Enviar diagnóstico"));
            continue;
        };
        for label in [
            "Partida",
            "Travado em 0",
            "Enviar diagnóstico",
            "Revelar gabarito",
        ] {
            let found = shapes.iter().find_map(|item| match &item.shape {
                egui::Shape::Text(t) if item.clip_rect == clip && t.galley.text() == label => {
                    Some(t.visual_bounding_rect())
                }
                _ => None,
            });
            let Some(rect) = found else {
                failures.push(format!("{width}x{height}: missing {label:?}"));
                continue;
            };
            if !clip.expand(0.5).contains_rect(rect) {
                failures.push(format!(
                    "{width}x{height}: {label:?} {rect:?} is clipped by {clip:?}"
                ));
            }
            if rect.bottom() > height - 24.0 {
                failures.push(format!(
                    "{width}x{height}: {label:?} {rect:?} falls under the status bar at {:.0}",
                    height - 24.0
                ));
            }
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!("D-43: {}", failures.join("; ")).into())
    }
}
