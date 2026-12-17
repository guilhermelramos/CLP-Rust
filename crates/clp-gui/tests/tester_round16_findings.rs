//! Findings from CLP-Tester round 16. These tests reproduce confirmed usability defects and stay
//! `#[ignore]` until the GUI is fixed; run with `cargo test -p clp-gui --test
//! tester_round16_findings -- --ignored`.
use clp_gui::Workbench;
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

fn key(k: egui::Key, modifiers: egui::Modifiers, pressed: bool) -> egui::Event {
    egui::Event::Key {
        key: k,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    }
}

fn palette_command(app: &mut Workbench, ctx: &egui::Context, query: &str, w: f32, h: f32) {
    frame(app, ctx, w, h, vec![]);
    frame(
        app,
        ctx,
        w,
        h,
        vec![
            key(egui::Key::K, egui::Modifiers::COMMAND, true),
            key(egui::Key::K, egui::Modifiers::COMMAND, false),
        ],
    );
    frame(app, ctx, w, h, vec![]);
    frame(
        app,
        ctx,
        w,
        h,
        vec![
            egui::Event::Text(query.into()),
            key(egui::Key::Enter, egui::Modifiers::NONE, true),
            key(egui::Key::Enter, egui::Modifiers::NONE, false),
        ],
    );
    for _ in 0..3 {
        frame(app, ctx, w, h, vec![]);
    }
}

fn click_text(app: &mut Workbench, ctx: &egui::Context, label: &str, w: f32, h: f32) {
    let shapes = frame(app, ctx, w, h, vec![]);
    let pos = shapes.iter().find_map(|item| match &item.shape {
        egui::Shape::Text(t) if t.galley.text() == label => Some(t.visual_bounding_rect().center()),
        _ => None,
    });
    if let Some(pos) = pos {
        for pressed in [true, false] {
            frame(
                app,
                ctx,
                w,
                h,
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
            frame(app, ctx, w, h, vec![]);
        }
    }
}

/// The hunt answer selector draws two ComboBoxes (port and fault) in the Exercise pane. Their
/// selected values should stay inside the visible pane, above the status bar, so a student can
/// read what they are choosing.
#[test]
#[ignore = "D-43: fault-hunt answer controls fall below the visible pane"]
fn fault_hunt_answer_controls_are_visible() -> Result {
    let ctx = egui::Context::default();
    Workbench::configure(&ctx);
    let mut failures = Vec::new();
    for (w, h) in [(920.0_f32, 620.0_f32), (1366.0, 768.0)] {
        let mut app = Workbench::from_lesson("tank")?;
        palette_command(&mut app, &ctx, "caca falhas", w, h);
        click_text(&mut app, &ctx, "Iniciar caça-falhas", w, h);
        let shapes = frame(&mut app, &ctx, w, h, vec![]);
        let mut found = Vec::new();
        for item in &shapes {
            if let egui::Shape::Text(t) = &item.shape {
                let value = t.galley.text();
                let rect = t.visual_bounding_rect();
                if (value == "Partida" || value == "Travado em 0")
                    && rect.left() < 300.0
                    && rect.top() > 500.0
                {
                    found.push((value.to_owned(), rect));
                }
            }
        }
        if found.len() < 2 {
            failures.push(format!(
                "{w:.0}x{h:.0}: não encontrei os dois controles de resposta"
            ));
            continue;
        }
        for (label, rect) in found {
            if rect.bottom() > h - 24.0 {
                failures.push(format!(
                    "{w:.0}x{h:.0}: '{label}' {rect:?} fica abaixo da área visível (status bar começa em {:.0})",
                    h - 24.0
                ));
            }
        }
    }
    if failures.is_empty() {
        return Ok(());
    }
    Err(format!("D-43: {}", failures.join("; ")).into())
}
