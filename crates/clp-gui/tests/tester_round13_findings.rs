//! Findings from CLP-Tester round 13, fixed and kept as regression tests.
//! Run with `cargo test -p clp-gui --test tester_round13_findings`.
use clp_gui::Workbench;
use clp_scenario::Project;
use eframe::egui;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn frame(
    app: &mut Workbench,
    ctx: &egui::Context,
    width: f32,
    height: f32,
    events: Vec<egui::Event>,
) -> Vec<egui::epaint::ClippedShape> {
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(width, height),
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

fn text_rect(shapes: &[egui::epaint::ClippedShape], title: &str) -> Option<egui::Rect> {
    shapes.iter().find_map(|item| match &item.shape {
        egui::Shape::Text(text) if text.galley.text() == title => Some(text.visual_bounding_rect()),
        _ => None,
    })
}

/// The plant header is below the menu/toolbar; the window title at the top bar also repeats
/// the lesson name.
fn panel_text_rect(shapes: &[egui::epaint::ClippedShape], title: &str) -> Option<egui::Rect> {
    shapes.iter().find_map(|item| match &item.shape {
        egui::Shape::Text(text) if text.galley.text() == title => {
            let rect = text.visual_bounding_rect();
            (rect.top() > 90.0).then_some(rect)
        }
        _ => None,
    })
}

fn text_center(shapes: &[egui::epaint::ClippedShape], title: &str) -> Option<egui::Pos2> {
    text_rect(shapes, title).map(|r| r.center())
}

fn click_at(app: &mut Workbench, ctx: &egui::Context, pos: egui::Pos2) {
    for pressed in [true, false] {
        frame(
            app,
            ctx,
            1400.0,
            880.0,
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

fn key(key: egui::Key, modifiers: egui::Modifiers, pressed: bool) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    }
}

/// A shortcut typed at normal speed: modifiers and key down in one frame, key up in the next.
fn slow_chord(
    app: &mut Workbench,
    ctx: &egui::Context,
    key_code: egui::Key,
    modifiers: egui::Modifiers,
) {
    frame(
        app,
        ctx,
        1400.0,
        880.0,
        vec![
            egui::Event::ModifiersChanged(modifiers),
            key(key_code, modifiers, true),
        ],
    );
    frame(
        app,
        ctx,
        1400.0,
        880.0,
        vec![
            key(key_code, modifiers, false),
            egui::Event::ModifiersChanged(egui::Modifiers::NONE),
        ],
    );
    frame(app, ctx, 1400.0, 880.0, vec![]);
}

/// A fast chord whose Ctrl-down, key-down, key-up and Ctrl-up are all delivered in the same
/// frame (what happens with keyboard automation or when a slow frame batches the events).
fn fast_chord(
    app: &mut Workbench,
    ctx: &egui::Context,
    key_code: egui::Key,
    modifiers: egui::Modifiers,
) {
    frame(
        app,
        ctx,
        1400.0,
        880.0,
        vec![
            egui::Event::ModifiersChanged(modifiers),
            key(key_code, modifiers, true),
            key(key_code, modifiers, false),
            egui::Event::ModifiersChanged(egui::Modifiers::NONE),
        ],
    );
    frame(app, ctx, 1400.0, 880.0, vec![]);
    frame(app, ctx, 1400.0, 880.0, vec![]);
}

fn rung_project() -> Result<Project> {
    let mut project = Project::free("Rodada 13", "siemens")?;
    for (tag, address) in [
        ("A", "I0.0"),
        ("B", "I0.1"),
        ("LAMP", "Q0.0"),
        ("LAMP2", "Q0.1"),
    ] {
        project.tags.insert(tag.into(), address.into());
    }
    project.program = "NO(A) COIL(LAMP)\nNO(B) COIL(LAMP2)".parse()?;
    Ok(project)
}

fn select_first_element(app: &mut Workbench, ctx: &egui::Context) -> Result<()> {
    let shapes = frame(app, ctx, 1400.0, 880.0, vec![]);
    let Some(pos) = text_center(&shapes, "A") else {
        return Err("o contato A precisa aparecer no Ladder".into());
    };
    click_at(app, ctx, pos);
    let shapes = frame(app, ctx, 1400.0, 880.0, vec![]);
    if text_center(&shapes, "A").is_none() {
        return Err("o Ladder precisa continuar desenhado depois de selecionar A".into());
    }
    Ok(())
}

/// T-48 regression: Ctrl+Z, Ctrl+Delete and Ctrl+Enter delivered in a single frame (modifiers,
/// key-down and key-up together) must act as their chords, never fall through to the unmodified
/// key. Before the fix the shortcuts read the end-of-frame global modifier snapshot instead of
/// the modifiers of their own key event: Ctrl+Z did not undo, Ctrl+Delete removed the selected
/// element instead of the rung and Ctrl+Enter opened "Editar elemento" instead of adding a rung.
#[test]
fn fast_control_chords_use_the_key_event_modifiers() -> Result<()> {
    let mut failures: Vec<String> = Vec::new();

    // Ctrl+C and Ctrl+V at normal speed duplicate rung 1; a fast Ctrl+Z must undo it.
    let mut app = Workbench::new(rung_project()?)?;
    let ctx = egui::Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, 1400.0, 880.0, vec![]);
    }
    select_first_element(&mut app, &ctx)?;
    slow_chord(&mut app, &ctx, egui::Key::C, egui::Modifiers::COMMAND);
    slow_chord(&mut app, &ctx, egui::Key::V, egui::Modifiers::COMMAND);
    let before = texts(&frame(&mut app, &ctx, 1400.0, 880.0, vec![]));
    let a_before = before.iter().filter(|t| t.as_str() == "A").count();
    let lamp_before = before.iter().filter(|t| t.as_str() == "LAMP").count();
    if a_before != 2 || lamp_before != 2 {
        failures.push(format!(
            "preparação: Ctrl+C/Ctrl+V deveria duplicar a rede (A={a_before}, LAMP={lamp_before}, esperado 2 e 2)"
        ));
    }
    fast_chord(&mut app, &ctx, egui::Key::Z, egui::Modifiers::COMMAND);
    let after = texts(&frame(&mut app, &ctx, 1400.0, 880.0, vec![]));
    let a_after = after.iter().filter(|t| t.as_str() == "A").count();
    let lamp_after = after.iter().filter(|t| t.as_str() == "LAMP").count();
    if a_after != 1 || lamp_after != 1 {
        failures.push(format!(
            "Ctrl+Z rápido: A passou de {a_before} para {a_after} ocorrências no Ladder e LAMP de {lamp_before} para {lamp_after} (esperado 1 e 1 depois do desfazer)"
        ));
    }

    // Ctrl+Delete with the rung 1 contact selected must remove rung 1 (both A and LAMP disappear).
    let mut app = Workbench::new(rung_project()?)?;
    let ctx = egui::Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, 1400.0, 880.0, vec![]);
    }
    select_first_element(&mut app, &ctx)?;
    fast_chord(&mut app, &ctx, egui::Key::Delete, egui::Modifiers::COMMAND);
    let shapes = frame(&mut app, &ctx, 1400.0, 880.0, vec![]);
    let after = texts(&shapes);
    let has_lamp = after.iter().any(|t| t == "LAMP");
    let has_a = after.iter().any(|t| t == "A");
    if has_lamp || has_a {
        failures.push(format!(
            "Ctrl+Delete rápido com a rede 01 selecionada: A presente={has_a}, LAMP presente={has_lamp} (esperado rede removida: A=false, LAMP=false; o contato A sumiu sozinho e LAMP ficou)"
        ));
    }

    // Ctrl+Enter with an element selected must add a rung, not open the element editor.
    let mut app = Workbench::new(rung_project()?)?;
    let ctx = egui::Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, 1400.0, 880.0, vec![]);
    }
    select_first_element(&mut app, &ctx)?;
    fast_chord(&mut app, &ctx, egui::Key::Enter, egui::Modifiers::COMMAND);
    let after = texts(&frame(&mut app, &ctx, 1400.0, 880.0, vec![]));
    let opened_editor = after.iter().any(|t| t == "Editar elemento");
    let added_rung = after
        .iter()
        .any(|t| t == "Inserir" || t.contains("Adicionar comentário"));
    if opened_editor || !added_rung {
        failures.push(format!(
            "Ctrl+Enter rápido com o contato A selecionado: abriu o diálogo Editar elemento={opened_editor} em vez de só adicionar a rede"
        ));
    }

    if failures.is_empty() {
        return Ok(());
    }
    Err(format!(
        "T-48: atalhos com Ctrl em um único quadro caíram nos comandos sem Ctrl: {}",
        failures.join("; ")
    )
    .into())
}

/// T-49: at the minimum supported window (920x620) the Plant panel header used to draw the plant
/// name under the "Visão elétrica" button ("Tanque li" instead of "Tanque liga-desliga"), and
/// long names such as "Estacionamento com vagas" and "Cruzamento com pedestre" still overlapped
/// at 1240x800, 1280x720, 1366x768 and 1400x880. The full name must stay readable, wrapped in
/// at most two lines (or elided with a tooltip if even two lines do not fit), never under the
/// buttons.
#[test]
fn plant_panel_title_does_not_overlap_buttons_at_minimum_width() -> Result<()> {
    let ctx = egui::Context::default();
    Workbench::configure(&ctx);
    let mut failures: Vec<String> = Vec::new();
    for (lesson, name) in [
        ("tank", "Tanque liga-desliga"),
        ("traffic", "Cruzamento com pedestre"),
        ("parking", "Estacionamento com vagas"),
        ("pneumatic", "Cilindros pneumáticos"),
        ("elevator", "Elevador de três andares"),
        ("mixer", "Misturador por batelada"),
        ("diagnostic", "Diagnóstico da partida"),
    ] {
        let mut app = Workbench::from_lesson(lesson)?;
        for (width, height) in [
            (920.0_f32, 620.0_f32),
            (1024.0, 700.0),
            (1240.0, 800.0),
            (1280.0, 720.0),
            (1366.0, 768.0),
            (1400.0, 880.0),
        ] {
            for _ in 0..4 {
                frame(&mut app, &ctx, width, height, vec![]);
            }
            let shapes = frame(&mut app, &ctx, width, height, vec![]);
            let title = panel_text_rect(&shapes, name);
            let button = panel_text_rect(&shapes, "Visão elétrica");
            let (Some(title), Some(button)) = (title, button) else {
                failures.push(format!(
                    "{lesson} em {width:.0}x{height:.0}: título {name:?} presente={}, botão Visão elétrica presente={}",
                    title.is_some(),
                    button.is_some()
                ));
                continue;
            };
            let overlap = title.right() - button.left();
            if overlap > 0.5 {
                failures.push(format!(
                    "{lesson} em {width:.0}x{height:.0}: o título {name:?} ocupa x={:.0}..{:.0} e o botão Visão elétrica x={:.0}..{:.0} (sobreposição de {overlap:.0} px)",
                    title.left(),
                    title.right(),
                    button.left(),
                    button.right(),
                ));
            }
        }
    }
    if failures.is_empty() {
        return Ok(());
    }
    Err(format!(
        "T-49: o nome da planta fica coberto pelos botões no painel Planta: {}",
        failures.join("; ")
    )
    .into())
}
