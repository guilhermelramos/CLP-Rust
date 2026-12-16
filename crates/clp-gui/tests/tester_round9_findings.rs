//! Findings from CLP-Tester round 9, kept ignored until the owners fix them.
//! Run with `cargo test -p clp-gui --test tester_round9_findings -- --ignored`.
use clp_gui::Workbench;
use clp_plant::{ContactForm, IoElement, IoKind};
use clp_scenario::Project;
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

/// Select `old` in the Tags pane and rename it to `new` through Projeto > Renomear tag…
fn rename_tag_via_dialog(
    app: &mut Workbench,
    ctx: &egui::Context,
    old: &str,
    new: &str,
) -> Result<()> {
    palette_command(app, ctx, "Painel lateral: Tags");
    // The tag name can also appear in the Ladder on the left; the Tags table is the rightmost.
    let shapes = frame(app, ctx, vec![]);
    let row = shapes
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Text(text) if text.galley.text() == old => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .max_by(|a, b| a.x.total_cmp(&b.x))
        .ok_or_else(|| format!("não achei a tag {old} na tabela do painel Tags"))?;
    click_at(app, ctx, row);
    palette_command(app, ctx, "Renomear tag");
    click_where(
        app,
        ctx,
        |text| text == "Ex.: PARTIDA",
        "campo Ex.: PARTIDA",
    )?;
    frame(app, ctx, vec![egui::Event::Text(new.into())]);
    for _ in 0..2 {
        frame(app, ctx, vec![]);
    }
    click_where(app, ctx, |text| text == "Renomear", "botão Renomear")?;
    for _ in 0..3 {
        frame(app, ctx, vec![]);
    }
    let after = current_texts(app, ctx);
    if after.iter().any(|text| text == "Renomear tag") {
        return Err(
            format!("a janela Renomear tag continuou aberta depois de {old} -> {new}").into(),
        );
    }
    Ok(())
}

/// T-32: Renomear tag changes the tag map, program, tag_meta and wiring, but not the active
/// scenario's assertions, events, retain list or copied tags/wiring. After renaming a tag of a
/// lesson, Verificar solução fails to resolve the old name in the assertions; retain/events keep
/// the old tag and break Simulation::new/run.
#[test]
fn rename_tag_keeps_scenario_assertions_events_and_retain_working() -> Result<()> {
    let mut failures = Vec::new();

    // Lesson coldroom has 9 assertions using COMP; renaming the tag must not break them.
    {
        let (mut app, ctx) = lesson("coldroom")?;
        rename_tag_via_dialog(&mut app, &ctx, "COMP", "COMPRESSOR")?;
        palette_command(&mut app, &ctx, "Verificar solução do exercício");
        let after = current_texts(&mut app, &ctx);
        let broken = after
            .iter()
            .find(|text| text.contains("COMP") && text.contains("inválido"))
            .cloned();
        let passed = after
            .iter()
            .any(|text| text.contains("9 de 9 verificações passaram"));
        if let Some(error) = broken {
            failures.push(format!(
                "aula Câmara fria: depois de COMP -> COMPRESSOR, Verificar solução mostrou '{error}' (a asserção ainda usa COMP)"
            ));
        } else if !passed {
            failures.push(
                "aula Câmara fria: depois de COMP -> COMPRESSOR, Verificar solução não mostrou '9 de 9 verificações passaram'"
                    .to_owned(),
            );
        }
    }

    // A retained tag renamed in a free project must still let RUN compile.
    {
        let mut project = Project::free("Memória", "siemens")?;
        project.add_io(IoElement::new(
            "start",
            IoKind::Button {
                form: ContactForm::NormallyOpen,
                latching: false,
            },
        ))?;
        project.add_io(IoElement::new("lamp", IoKind::Lamp))?;
        project.tags.insert("KEEP".into(), "M0.0".into());
        project.program = "NO(START) COIL(LAMP)".parse()?;
        project.scenarios[0].retain = vec!["KEEP".into()];
        let mut app = Workbench::new(project)?;
        let ctx = egui::Context::default();
        Workbench::configure(&ctx);
        for _ in 0..3 {
            frame(&mut app, &ctx, vec![]);
        }
        rename_tag_via_dialog(&mut app, &ctx, "KEEP", "GUARDA")?;
        tap(&mut app, &ctx, egui::Key::F5, egui::Modifiers::NONE);
        let after = current_texts(&mut app, &ctx);
        if let Some(error) = after
            .iter()
            .find(|text| text.contains("KEEP") && text.contains("inválido"))
            .cloned()
        {
            failures.push(format!(
                "projeto livre com retain KEEP: depois de KEEP -> GUARDA, F5 mostrou '{error}' (o retain ainda usa KEEP)"
            ));
        }
    }

    assert!(
        failures.is_empty(),
        "T-32: Renomear tag não acompanha o cenário ativo: {}",
        failures.join("; ")
    );
    Ok(())
}

/// T-34: After renaming a tag and pressing Undo, the project goes back to the old tag but the
/// Tags form stays on the new name and its button turns into "Adicionar tag", ready to create a
/// second tag instead of showing the restored tag.
#[test]
fn undo_rename_restores_tags_form_to_the_old_tag() -> Result<()> {
    let (mut app, ctx) = lesson("motor")?;
    rename_tag_via_dialog(&mut app, &ctx, "START", "PARTIDA")?;
    palette_command(&mut app, &ctx, "Desfazer");
    let after = current_texts(&mut app, &ctx);
    let offers_add = after.iter().any(|text| text == "Adicionar tag");
    let stale_name = after.iter().any(|text| text == "PARTIDA");
    assert!(
        !(offers_add && stale_name),
        "T-34: após Desfazer START -> PARTIDA, o projeto voltou para START, mas o formulário do painel Tags ainda mostra PARTIDA e o botão 'Adicionar tag' (em vez da tag restaurada)"
    );
    assert!(!stale_name && after.iter().any(|text| text == "Editar tag"));
    palette_command(&mut app, &ctx, "Refazer");
    let redone = current_texts(&mut app, &ctx);
    assert!(redone.iter().any(|text| text == "Editar tag"));
    assert!(redone.iter().any(|text| text == "PARTIDA"));
    Ok(())
}

/// T-35: The Text-tab shortcut handler consumes Ctrl+Z/Ctrl+Y/Ctrl+Enter before checking whether
/// another field has keyboard focus. With the Tags filter focused on the Text tab, Ctrl+Z leaves
/// the Text tab and undoes the last Ladder edit instead of staying in the field.
#[test]
fn text_tab_shortcuts_respect_other_focused_fields() -> Result<()> {
    let (mut app, ctx) = lesson("motor")?;
    tap(&mut app, &ctx, egui::Key::Enter, egui::Modifiers::COMMAND);
    let added = current_texts(&mut app, &ctx);
    if !added.iter().any(|text| text == "+ Inserir") {
        return Err("Ctrl+Enter no Ladder não criou a rede vazia (+ Inserir)".into());
    }
    palette_command(&mut app, &ctx, "Abrir aba Texto");
    palette_command(&mut app, &ctx, "Painel lateral: Tags");
    click_where(
        &mut app,
        &ctx,
        |text| text.contains("Filtrar por nome"),
        "campo de filtro do painel Tags",
    )?;
    let command = egui::Modifiers::COMMAND;
    frame(&mut app, &ctx, vec![egui::Event::Text("TERM".into())]);
    tap(&mut app, &ctx, egui::Key::Z, command);
    assert!(
        current_texts(&mut app, &ctx)
            .iter()
            .any(|text| text.contains("Filtrar por nome")),
        "Ctrl+Z não desfez o texto do filtro"
    );
    tap(&mut app, &ctx, egui::Key::Y, command);
    assert!(
        current_texts(&mut app, &ctx)
            .iter()
            .any(|text| text == "TERM")
    );
    for (key, modifiers) in [
        (egui::Key::Z, command | egui::Modifiers::SHIFT),
        (egui::Key::Enter, command),
    ] {
        assert!(ctx.egui_wants_keyboard_input());
        tap(&mut app, &ctx, key, modifiers);
        let after = current_texts(&mut app, &ctx);
        assert!(
            after.iter().any(|text| text == "Aplicar texto"),
            "T-35: {modifiers:?}+{key:?} no filtro de Tags saiu da aba Texto"
        );
    }
    palette_command(&mut app, &ctx, "Abrir aba Ladder");
    let ladder = current_texts(&mut app, &ctx);
    assert_eq!(
        ladder.iter().filter(|text| *text == "+ Inserir").count(),
        1,
        "T-35: os atalhos no filtro de Tags mudaram as redes do programa"
    );
    Ok(())
}

#[test]
fn text_tab_does_not_run_program_shortcuts_without_focus() -> Result<()> {
    let (mut app, ctx) = lesson("motor")?;
    palette_command(&mut app, &ctx, "Abrir aba Texto");
    let editor = ctx
        .memory(|m| m.focused())
        .ok_or("editor sem foco inicial")?;
    ctx.memory_mut(|m| m.surrender_focus(editor));
    for key in [egui::Key::Z, egui::Key::Y, egui::Key::Enter] {
        assert!(!ctx.egui_wants_keyboard_input());
        tap(&mut app, &ctx, key, egui::Modifiers::COMMAND);
        assert!(
            current_texts(&mut app, &ctx)
                .iter()
                .any(|text| text == "Aplicar texto")
        );
    }
    Ok(())
}
