//! Findings from CLP-Tester round 8, kept ignored until the owners fix them.
//! Run with `cargo test -p clp-gui --test tester_round8_findings -- --ignored`.
use clp_gui::Workbench;
use eframe::egui;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn frame_with(
    app: &mut Workbench,
    ctx: &egui::Context,
    time: Option<f64>,
    events: Vec<egui::Event>,
) -> Vec<egui::epaint::ClippedShape> {
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1400.0, 900.0),
        )),
        time,
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(raw, |ui| app.show(ui));
    out.textures_delta.clear();
    out.shapes
}

fn frame(
    app: &mut Workbench,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) -> Vec<egui::epaint::ClippedShape> {
    frame_with(app, ctx, None, events)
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

fn text_center(
    shapes: &[egui::epaint::ClippedShape],
    predicate: impl Fn(&str) -> bool,
) -> Option<egui::Pos2> {
    shapes.iter().find_map(|item| match &item.shape {
        egui::Shape::Text(text) if predicate(text.galley.text()) => {
            Some(text.visual_bounding_rect().center())
        }
        _ => None,
    })
}

fn click_at(app: &mut Workbench, ctx: &egui::Context, pos: egui::Pos2) {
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
    for _ in 0..2 {
        frame(app, ctx, vec![]);
    }
}

fn click_where(
    app: &mut Workbench,
    ctx: &egui::Context,
    predicate: impl Fn(&str) -> bool,
    what: &str,
) -> Result<()> {
    let shapes = frame(app, ctx, vec![]);
    let pos = text_center(&shapes, predicate).ok_or_else(|| format!("não achei {what}"))?;
    click_at(app, ctx, pos);
    Ok(())
}

fn key(k: egui::Key, modifiers: egui::Modifiers, pressed: bool) -> egui::Event {
    egui::Event::Key {
        key: k,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    }
}

fn tap(app: &mut Workbench, ctx: &egui::Context, k: egui::Key, modifiers: egui::Modifiers) {
    frame(app, ctx, vec![key(k, modifiers, true)]);
    frame(app, ctx, vec![key(k, modifiers, false)]);
    for _ in 0..2 {
        frame(app, ctx, vec![]);
    }
}

fn palette_command(app: &mut Workbench, ctx: &egui::Context, query: &str) {
    frame(
        app,
        ctx,
        vec![key(egui::Key::K, egui::Modifiers::COMMAND, true)],
    );
    frame(
        app,
        ctx,
        vec![key(egui::Key::K, egui::Modifiers::COMMAND, false)],
    );
    frame(app, ctx, vec![]);
    frame(
        app,
        ctx,
        vec![
            egui::Event::Text(query.into()),
            key(egui::Key::Enter, egui::Modifiers::NONE, true),
            key(egui::Key::Enter, egui::Modifiers::NONE, false),
        ],
    );
    for _ in 0..3 {
        frame(app, ctx, vec![]);
    }
}

fn current_texts(app: &mut Workbench, ctx: &egui::Context) -> Vec<String> {
    for _ in 0..2 {
        frame(app, ctx, vec![]);
    }
    texts(&frame(app, ctx, vec![]))
}

fn lesson(id: &str) -> Result<(Workbench, egui::Context)> {
    let mut app = Workbench::from_lesson(id)?;
    let ctx = egui::Context::default();
    Workbench::configure(&ctx);
    for _ in 0..4 {
        frame(&mut app, &ctx, vec![]);
    }
    Ok((app, ctx))
}

/// T-29: The "Desfazer", "Refazer" and "Nova rede" cards say the bench applies the Text tab text
/// before running the command, and list Ctrl+Z, Ctrl+Y and Ctrl+Enter as shortcuts. In the Text
/// tab those keyboard shortcuts never reach the commands: they are ignored by the shortcut handler
/// because the page is not Ladder (and a focused text field consumes them as field editing).
#[test]
#[ignore = "T-29: Ctrl+Z/Ctrl+Y/Ctrl+Enter na aba Texto não aplicam o texto nem executam Desfazer/Refazer/Nova rede"]
fn text_tab_applies_text_for_undo_redo_and_new_rung_shortcuts() -> Result<()> {
    let mut failures = Vec::new();

    // Ctrl+Z in Text must undo the rung added in Ladder.
    {
        let (mut app, ctx) = lesson("motor")?;
        tap(&mut app, &ctx, egui::Key::Enter, egui::Modifiers::COMMAND);
        let added = current_texts(&mut app, &ctx);
        if !added.iter().any(|text| text == "+ Inserir") {
            failures.push("Ctrl+Enter no Ladder não criou a rede vazia (+ Inserir)".to_owned());
        }
        palette_command(&mut app, &ctx, "Abrir aba Texto");
        let text_page = current_texts(&mut app, &ctx);
        if !text_page.iter().any(|text| text == "Aplicar texto") {
            failures.push("não abriu a aba Texto".to_owned());
        }
        tap(&mut app, &ctx, egui::Key::Z, egui::Modifiers::COMMAND);
        palette_command(&mut app, &ctx, "Abrir aba Ladder");
        let after = current_texts(&mut app, &ctx);
        if after.iter().any(|text| text == "+ Inserir") {
            failures.push(
                "Ctrl+Z na aba Texto não desfez a rede criada (a rede vazia continua no Ladder)"
                    .to_owned(),
            );
        }
    }

    // Ctrl+Y in Text must redo the undone rung.
    {
        let (mut app, ctx) = lesson("motor")?;
        tap(&mut app, &ctx, egui::Key::Enter, egui::Modifiers::COMMAND);
        palette_command(&mut app, &ctx, "Desfazer");
        palette_command(&mut app, &ctx, "Abrir aba Texto");
        tap(&mut app, &ctx, egui::Key::Y, egui::Modifiers::COMMAND);
        palette_command(&mut app, &ctx, "Abrir aba Ladder");
        let after = current_texts(&mut app, &ctx);
        if !after.iter().any(|text| text == "+ Inserir") {
            failures.push(
                "Ctrl+Y na aba Texto não refez a rede desfeita (o Ladder ficou sem a rede vazia)"
                    .to_owned(),
            );
        }
    }

    // Ctrl+Enter in Text must apply the text and add a new rung, leaving the editor in Ladder.
    {
        let (mut app, ctx) = lesson("motor")?;
        palette_command(&mut app, &ctx, "Abrir aba Texto");
        tap(&mut app, &ctx, egui::Key::Enter, egui::Modifiers::COMMAND);
        let after = current_texts(&mut app, &ctx);
        let still_text = after.iter().any(|text| text == "Aplicar texto");
        let has_empty = after.iter().any(|text| text == "+ Inserir");
        if still_text || !has_empty {
            failures.push(
                "Ctrl+Enter na aba Texto não aplicou o texto nem criou a rede vazia".to_owned(),
            );
        }
    }

    assert!(
        failures.is_empty(),
        "T-29: atalhos documentados para aplicar o texto da aba Texto antes do comando não funcionam pelo teclado: {}",
        failures.join("; ")
    );
    Ok(())
}

/// T-30: Applying a wiring change in the "Fiação da planta" window keeps the window open, but
/// Undo/Redo only updates the project. The window's edit buffer stays on the undone text, so the
/// window shows the old (undone) address and clicking "Aplicar fiação" again re-applies it.
#[test]
#[ignore = "T-30: janela Fiação da planta mantém no campo o endereço desfeito após Desfazer e reaplica ao clicar de novo"]
fn wiring_window_buffer_follows_undo_and_redo() -> Result<()> {
    let (mut app, ctx) = lesson("motor")?;
    palette_command(&mut app, &ctx, "Fiação da planta");
    let opened = current_texts(&mut app, &ctx);
    if !opened.iter().any(|text| text == "Aplicar fiação") {
        return Err("a janela Fiação da planta não abriu pela paleta".into());
    }
    let shapes = frame(&mut app, &ctx, vec![]);
    let apply_pos = text_center(&shapes, |text| text == "Aplicar fiação")
        .ok_or("não achei o botão Aplicar fiação")?;
    // The field showing I0.0 inside the floating window is the one nearest to its Apply button.
    let field_pos = shapes
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Text(text) if text.galley.text() == "I0.0" => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .min_by(|a, b| {
            let da = a.distance(apply_pos);
            let db = b.distance(apply_pos);
            da.total_cmp(&db)
        })
        .ok_or("não achei o campo I0.0 da fiação")?;
    click_at(&mut app, &ctx, field_pos);
    tap(&mut app, &ctx, egui::Key::A, egui::Modifiers::COMMAND);
    frame(&mut app, &ctx, vec![egui::Event::Text("I0.5".into())]);
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    let typed = current_texts(&mut app, &ctx);
    if !typed.iter().any(|text| text == "I0.5") {
        return Err("não consegui digitar I0.5 no campo de fiação".into());
    }
    click_where(
        &mut app,
        &ctx,
        |text| text == "Aplicar fiação",
        "Aplicar fiação",
    )?;
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    palette_command(&mut app, &ctx, "Desfazer");
    let undone = current_texts(&mut app, &ctx);
    let still_showing = undone.iter().any(|text| text == "I0.5");
    if still_showing {
        return Err(
            "T-30: após Desfazer, a janela Fiação da planta ainda mostra o endereço desfeito I0.5; Aplicar fiação de novo reaplicaria a alteração desfeita"
                .into(),
        );
    }
    Ok(())
}
