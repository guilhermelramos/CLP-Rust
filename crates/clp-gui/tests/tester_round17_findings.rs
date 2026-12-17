//! Findings from CLP-Tester round 17. These tests reproduce confirmed usability defects and stay
//! `#[ignore]` until the owners fix them; run with
//! `cargo test -p clp-gui --test tester_round17_findings -- --ignored`.
use clp_gui::Workbench;
use clp_profiles::Profile;
use clp_scenario::challenge::CHALLENGES;
use eframe::egui;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const W: f32 = 1400.0;
const H: f32 = 900.0;

fn send(
    app: &mut Workbench,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) -> Vec<(String, egui::Rect)> {
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(W, H),
        )),
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(raw, |ui| app.show(ui));
    out.textures_delta.clear();
    out.shapes
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Text(t) => Some((t.galley.text().to_owned(), t.visual_bounding_rect())),
            _ => None,
        })
        .collect()
}

fn frame(app: &mut Workbench, ctx: &egui::Context) -> Vec<(String, egui::Rect)> {
    send(app, ctx, vec![])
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

fn click_at(app: &mut Workbench, ctx: &egui::Context, pos: egui::Pos2) {
    for pressed in [true, false] {
        send(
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
    frame(app, ctx);
}

fn click_text(app: &mut Workbench, ctx: &egui::Context, text: &str) -> Result<()> {
    let pos = frame(app, ctx)
        .iter()
        .find(|(t, _)| t == text)
        .map(|(_, r)| r.center())
        .ok_or_else(|| format!("widget {text:?} não apareceu"))?;
    click_at(app, ctx, pos);
    Ok(())
}

fn command(app: &mut Workbench, ctx: &egui::Context, query: &str) {
    send(
        app,
        ctx,
        vec![
            egui::Event::ModifiersChanged(egui::Modifiers::COMMAND),
            key(egui::Key::K, egui::Modifiers::COMMAND, true),
            key(egui::Key::K, egui::Modifiers::COMMAND, false),
            egui::Event::ModifiersChanged(egui::Modifiers::NONE),
        ],
    );
    frame(app, ctx);
    send(
        app,
        ctx,
        vec![
            egui::Event::Text(query.into()),
            key(egui::Key::Enter, egui::Modifiers::NONE, true),
            key(egui::Key::Enter, egui::Modifiers::NONE, false),
        ],
    );
    for _ in 0..3 {
        frame(app, ctx);
    }
}

fn has(shapes: &[(String, egui::Rect)], text: &str) -> bool {
    shapes.iter().any(|(t, _)| t.contains(text))
}

/// D-44: the Desafios window recognizes the open challenge by the exact scenario name and
/// description. Both fields are editable in the new Cenário tab, so a student who personalizes
/// the scenario loses the "Avaliar" button silently and gets "Abrir desafio" instead: grading
/// disappears with no explanation and no way to recover except reopening the challenge.
#[test]
#[ignore]
fn renaming_the_scenario_silently_unloads_the_open_challenge() -> Result<()> {
    let project = CHALLENGES[0].starter_in(Profile::builtin("siemens")?)?;
    let original_name = project.scenario()?.name.clone();
    let mut app = Workbench::new(project)?;
    let ctx = egui::Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx);
    }

    command(&mut app, &ctx, "Desafios");
    let shapes = frame(&mut app, &ctx);
    assert!(
        has(&shapes, "Avaliar"),
        "preparação: o desafio aberto deveria mostrar Avaliar"
    );

    command(&mut app, &ctx, "Cenário: eventos e verificações");
    click_text(
        &mut app,
        &ctx,
        "Ajustes do cenário: nome, enunciado, duração e seed",
    )?;
    let shapes = frame(&mut app, &ctx);
    let field = shapes
        .iter()
        .find(|(t, r)| t == &original_name && r.top() > 800.0)
        .map(|(_, r)| *r)
        .ok_or("campo Nome do cenário não apareceu")?;
    click_at(&mut app, &ctx, field.center());
    send(
        &mut app,
        &ctx,
        vec![
            egui::Event::ModifiersChanged(egui::Modifiers::COMMAND),
            key(egui::Key::A, egui::Modifiers::COMMAND, true),
            key(egui::Key::A, egui::Modifiers::COMMAND, false),
            egui::Event::ModifiersChanged(egui::Modifiers::NONE),
        ],
    );
    send(
        &mut app,
        &ctx,
        vec![egui::Event::Text("Meu cenário".into())],
    );
    send(
        &mut app,
        &ctx,
        vec![
            key(egui::Key::Enter, egui::Modifiers::NONE, true),
            key(egui::Key::Enter, egui::Modifiers::NONE, false),
        ],
    );
    let shapes = frame(&mut app, &ctx);
    assert!(
        has(&shapes, "Meu cenário"),
        "o nome editado deveria aparecer no campo"
    );

    let shapes = frame(&mut app, &ctx);
    assert!(
        has(&shapes, "Avaliar"),
        "D-44: depois de editar o nome do cenário o desafio continua aberto e deve manter Avaliar; \
         a interface mostrou 'Abrir desafio' sem explicar que a edição desvinculou o desafio"
    );
    Ok(())
}
