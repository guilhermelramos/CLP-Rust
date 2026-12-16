//! Keyboard regressions from CLP-Tester round 6.
use clp_gui::Workbench;
use eframe::egui;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn frame(
    app: &mut Workbench,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) -> Vec<egui::epaint::ClippedShape> {
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1400.0, 900.0),
        )),
        events,
        ..Default::default()
    };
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

fn key(key: egui::Key, modifiers: egui::Modifiers, pressed: bool) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    }
}

fn tap(
    app: &mut Workbench,
    ctx: &egui::Context,
    k: egui::Key,
    modifiers: egui::Modifiers,
) -> Vec<String> {
    frame(app, ctx, vec![key(k, modifiers, true)]);
    texts(&frame(app, ctx, vec![key(k, modifiers, false)]))
}

fn run_command(app: &mut Workbench, ctx: &egui::Context, query: &str) -> Vec<String> {
    frame(
        app,
        ctx,
        vec![
            key(egui::Key::K, egui::Modifiers::COMMAND, true),
            key(egui::Key::K, egui::Modifiers::COMMAND, false),
        ],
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
    for _ in 0..2 {
        frame(app, ctx, vec![]);
    }
    texts(&frame(app, ctx, vec![]))
}

/// Opens a lesson and settles the first frames, returning the app and its egui context.
fn lesson(id: &str) -> Result<(Workbench, egui::Context)> {
    let mut app = Workbench::from_lesson(id)?;
    let ctx = egui::Context::default();
    Workbench::configure(&ctx);
    for _ in 0..4 {
        frame(&mut app, &ctx, vec![]);
    }
    Ok((app, ctx))
}

#[test]
fn keyboard_dialogs_and_card_search_focus_their_fields_when_opened() -> Result<()> {
    let mut failures = Vec::new();

    // 1. "Inserir elemento" (atalho I): digitar o operando e confirmar com Enter deve inserir o bloco.
    {
        let (mut app, ctx) = lesson("motor")?;
        let opened = tap(&mut app, &ctx, egui::Key::I, egui::Modifiers::NONE);
        if !opened.iter().any(|text| text == "Inserir elemento") {
            failures.push("o diálogo 'Inserir elemento' não abriu com a tecla I".to_owned());
        } else {
            frame(&mut app, &ctx, vec![]);
            frame(&mut app, &ctx, vec![egui::Event::Text("START".into())]);
            tap(&mut app, &ctx, egui::Key::Enter, egui::Modifiers::NONE);
            let after = texts(&frame(&mut app, &ctx, vec![]));
            if after.iter().any(|text| text == "Inserir elemento") {
                failures.push(
                    "Inserir elemento: o campo de operandos não recebeu foco; digitar START e Enter deixou o diálogo aberto"
                        .to_owned(),
                );
            }
        }
    }

    // 2. "Comentário da rede" (F2): digitar o comentário e confirmar com Enter deve fechar o diálogo.
    {
        let (mut app, ctx) = lesson("motor")?;
        let opened = tap(&mut app, &ctx, egui::Key::F2, egui::Modifiers::NONE);
        if !opened.iter().any(|text| text == "Comentário da rede") {
            failures.push("o diálogo 'Comentário da rede' não abriu com F2".to_owned());
        } else {
            frame(&mut app, &ctx, vec![]);
            frame(
                &mut app,
                &ctx,
                vec![egui::Event::Text("Selo do contator".into())],
            );
            tap(&mut app, &ctx, egui::Key::Enter, egui::Modifiers::NONE);
            let after = texts(&frame(&mut app, &ctx, vec![]));
            if after.iter().any(|text| text == "Comentário da rede") {
                failures.push(
                    "Comentário da rede: o campo não recebeu foco; digitar o texto e Enter deixou o diálogo aberto"
                        .to_owned(),
                );
            }
        }
    }

    // 3. Biblioteca de cartas: digitar direto na busca deve filtrar, sem Tab pelo app inteiro.
    {
        let (mut app, ctx) = lesson("motor")?;
        let opened = run_command(&mut app, &ctx, "abrir biblioteca de cartas");
        if !opened.iter().any(|text| text == "Biblioteca de cartas") {
            failures.push("a Biblioteca de cartas não abriu pela paleta".to_owned());
        } else {
            frame(&mut app, &ctx, vec![]);
            frame(&mut app, &ctx, vec![egui::Event::Text("termico".into())]);
            for _ in 0..2 {
                frame(&mut app, &ctx, vec![]);
            }
            let after = texts(&frame(&mut app, &ctx, vec![]));
            let filtered = after.iter().any(|text| {
                let Some((shown, total)) = text.strip_suffix(" cartas").and_then(|s| s.split_once(" de ")) else {
                    return false;
                };
                matches!((shown.parse::<usize>(), total.parse::<usize>()), (Ok(n), Ok(all)) if n > 0 && n < all)
            });
            if !filtered || !after.iter().any(|text| text.starts_with("Relé térmico")) {
                failures.push(
                    "Biblioteca de cartas: digitar 'termico' ao abrir não filtrou as cartas pelo relé térmico"
                        .to_owned(),
                );
            }
        }
    }

    assert!(
        failures.is_empty(),
        "T-20: diálogos/janelas abertos pelo teclado não focam seu primeiro campo: {}",
        failures.join("; ")
    );
    Ok(())
}

#[test]
fn f1_shortcuts_window_lists_the_documented_shortcuts() -> Result<()> {
    let (mut app, ctx) = lesson("motor")?;
    tap(&mut app, &ctx, egui::Key::F1, egui::Modifiers::NONE);
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    let rendered = texts(&frame(&mut app, &ctx, vec![]));
    if !rendered.iter().any(|text| text == "Atalhos da bancada") {
        return Err("a janela 'Atalhos da bancada' não abriu com F1".into());
    }
    let lists = |shortcut: &str| {
        rendered.iter().any(|text| {
            text.match_indices(shortcut).any(|(at, matched)| {
                let before = text[..at].chars().next_back();
                let after = text[at + matched.len()..].chars().next();
                let boundary = |c: Option<char>| c.is_none_or(|c| !c.is_ascii_alphanumeric());
                boundary(before) && boundary(after)
            })
        })
    };
    let mut missing = Vec::new();
    for shortcut in [
        "F1",
        "Ctrl+1",
        "Ctrl+2",
        "Ctrl+3",
        "Ctrl+4",
        "Ctrl+5",
        "Ctrl+6",
        "Ctrl+7",
        "Ctrl+8",
        "Ctrl+9",
        "Ctrl+Shift+S",
        "Ctrl+Shift+Z",
        "Shift+F10",
        "Tab",
        "Ctrl+K",
        "Ctrl+F",
        "Ctrl+roda",
        "Duplo clique",
        "Esc",
        "← ↑ ↓ →",
    ] {
        if !lists(shortcut) {
            missing.push(shortcut);
        }
    }
    assert!(
        missing.is_empty(),
        "T-21: a janela F1 'Atalhos da bancada' omite atalhos ativos e documentados (docs/interface.md:24, docs/ui-inventario.md:53, cartas de Ajuda/Depurar/Arquivo): {}",
        missing.join(", ")
    );
    Ok(())
}

#[test]
fn text_page_accepts_typing_immediately_and_releases_focus() -> Result<()> {
    let (mut app, ctx) = lesson("motor")?;
    let opened = run_command(&mut app, &ctx, "Abrir aba Texto");
    assert!(opened.iter().any(|text| text == "Aplicar texto"));
    let field = ctx
        .memory(|m| m.focused())
        .ok_or("text editor is not focused")?;
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::Text("FOCUS_PROBE".into())],
    );
    assert!(
        texts(&frame(&mut app, &ctx, vec![]))
            .iter()
            .any(|text| text.contains("FOCUS_PROBE"))
    );
    ctx.memory_mut(|m| m.surrender_focus(field));
    frame(&mut app, &ctx, vec![]);
    assert_ne!(ctx.memory(|m| m.focused()), Some(field));
    Ok(())
}
