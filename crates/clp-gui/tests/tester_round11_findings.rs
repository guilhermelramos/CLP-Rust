//! GUI regressions from CLP-Tester round 11.
use clp_gui::Workbench;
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
    frame(app, ctx, vec![]);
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
    frame(app, ctx, vec![egui::Event::Text(query.into())]);
    frame(app, ctx, vec![]);
    tap(app, ctx, egui::Key::Enter, egui::Modifiers::NONE);
    for _ in 0..3 {
        frame(app, ctx, vec![]);
    }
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

/// T-44: the watch field must accept the same FB labels it displays.
#[test]
fn watch_field_accepts_internal_fb_instance_labels() -> Result<()> {
    let mut project = Project::free("FB", "siemens")?;
    project.tags.insert("START".into(), "I0.0".into());
    project.tags.insert("LAMP".into(), "Q0.0".into());
    project.program =
        "USE(U1, Delay, START, LAMP)\nFB(Delay, IN, OUT)\nNO(IN) TON(T1, T#100ms) COIL(OUT)\nEND()"
            .parse()?;
    let mut app = Workbench::new(project)?;
    let ctx = egui::Context::default();
    Workbench::configure(&ctx);
    for _ in 0..4 {
        frame(&mut app, &ctx, vec![]);
    }
    palette_command(&mut app, &ctx, "Monitor: Observação e força");
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    let shapes = frame(&mut app, &ctx, vec![]);
    let hint = shapes
        .iter()
        .find_map(|item| match &item.shape {
            egui::Shape::Text(text) if text.galley.text().contains("Endereço ou símbolo") => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .ok_or("não achei o campo Endereço ou símbolo do painel Observação e força")?;
    click_at(&mut app, &ctx, hint);
    frame(&mut app, &ctx, vec![egui::Event::Text("U1.T1.ET".into())]);
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    let typed = texts(&frame(&mut app, &ctx, vec![]));
    assert!(!typed.iter().any(|text| text == "Endereço ou símbolo"));
    if let Some(error) = typed.iter().find(|text| text.contains("Endereço inválido")) {
        return Err(format!(
            "T-44: o campo Observação e força rejeitou o rótulo interno U1.T1.ET ({error}); Simulation::variable aceita e o monitor lista U1.T1.ET"
        )
        .into());
    }
    tap(&mut app, &ctx, egui::Key::Enter, egui::Modifiers::NONE);
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    let submitted = texts(&frame(&mut app, &ctx, vec![]));
    assert!(
        submitted.iter().any(|text| text == "Endereço ou símbolo"),
        "successful submission must clear the watch field"
    );
    assert!(
        submitted.iter().any(|text| text == "U1.T1.ET"),
        "the submitted timer member must appear in the watch table"
    );
    assert!(submitted.iter().any(|text| text == "Só leitura"));
    if let Some(error) = submitted
        .iter()
        .find(|text| text.contains("U1.T1.ET") && text.contains("inválido"))
    {
        return Err(format!("T-44: ao confirmar U1.T1.ET o monitor respondeu {error}").into());
    }
    Ok(())
}
