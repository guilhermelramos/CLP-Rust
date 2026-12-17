//! Findings from CLP-Tester round 15. These tests reproduce confirmed overlaps and stay
//! `#[ignore]` until the GUI is fixed; run with `cargo test -p clp-gui --test
//! tester_round15_findings -- --ignored`.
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

/// Start the lesson reproduction through the public command palette, so the status bar shows
/// "Cenário / Encerrar" just as it does when a student presses F5 on a lesson.
fn start_demo(app: &mut Workbench, ctx: &egui::Context, width: f32, height: f32) {
    frame(app, ctx, width, height, vec![]);
    frame(
        app,
        ctx,
        width,
        height,
        vec![
            key(egui::Key::K, egui::Modifiers::COMMAND, true),
            key(egui::Key::K, egui::Modifiers::COMMAND, false),
        ],
    );
    frame(app, ctx, width, height, vec![]);
    frame(
        app,
        ctx,
        width,
        height,
        vec![
            egui::Event::Text("Reproduzir cenário".into()),
            key(egui::Key::Enter, egui::Modifiers::NONE, true),
            key(egui::Key::Enter, egui::Modifiers::NONE, false),
        ],
    );
    frame(app, ctx, width, height, vec![]);
}

fn rect_for(shapes: &[egui::epaint::ClippedShape], text: &str) -> Option<egui::Rect> {
    shapes.iter().find_map(|item| match &item.shape {
        egui::Shape::Text(t) if t.galley.text() == text => Some(t.visual_bounding_rect()),
        _ => None,
    })
}

/// The lesson name is also drawn in the top bar; only the panel header is below y=90.
fn panel_rect_for(shapes: &[egui::epaint::ClippedShape], text: &str) -> Option<egui::Rect> {
    shapes.iter().find_map(|item| match &item.shape {
        egui::Shape::Text(t) if t.galley.text() == text => {
            let rect = t.visual_bounding_rect();
            (rect.top() > 90.0).then_some(rect)
        }
        _ => None,
    })
}

fn rect_starting_with(shapes: &[egui::epaint::ClippedShape], prefix: &str) -> Option<egui::Rect> {
    shapes.iter().find_map(|item| match &item.shape {
        egui::Shape::Text(t) if t.galley.text().starts_with(prefix) => {
            Some(t.visual_bounding_rect())
        }
        _ => None,
    })
}

/// Both axes matter: a fix may move one label to a different line while the x ranges still
/// cross, which is not an overlap.
fn overlap(a: egui::Rect, b: egui::Rect) -> (f32, f32) {
    (
        (a.right().min(b.right()) - a.left().max(b.left())).max(0.0),
        (a.bottom().min(b.bottom()) - a.top().max(b.top())).max(0.0),
    )
}

/// T-51: below the documented 920x620 minimum, the status bar keeps the "Cenário / Encerrar"
/// controls and the execution-cost label at fixed positions, so "Encerrar" is painted over
/// "Custo 22 µs / limite 50000 µs" and neither is readable.
#[test]
#[ignore = "T-51: status bar overlap at narrow window widths"]
fn status_bar_controls_do_not_overlap_at_narrow_widths() -> Result {
    let ctx = egui::Context::default();
    Workbench::configure(&ctx);
    let mut failures = Vec::new();
    for width in [800.0_f32, 840.0, 880.0, 900.0] {
        let mut app = Workbench::from_lesson("tank")?;
        start_demo(&mut app, &ctx, width, 600.0);
        let shapes = frame(&mut app, &ctx, width, 600.0, vec![]);
        let (Some(end), Some(cost)) = (
            rect_for(&shapes, "Encerrar"),
            rect_starting_with(&shapes, "Custo "),
        ) else {
            failures.push(format!("{width:.0}: missing status-bar labels"));
            continue;
        };
        let (overlap_x, overlap_y) = overlap(end, cost);
        if overlap_x > 0.5 && overlap_y > 0.5 {
            failures.push(format!(
                "{width:.0}px: 'Encerrar' {end:?} overlaps the cost label {cost:?} by {overlap_x:.0}x{overlap_y:.0}px"
            ));
        }
    }
    if failures.is_empty() {
        return Ok(());
    }
    Err(format!("T-51: {}", failures.join("; ")).into())
}

/// T-52: T-49 fixed the Plant header for widths >= 920px, but at smaller native windows the
/// wrapped name "Tanque liga-desliga" still slips under the "Visão elétrica" button.
#[test]
#[ignore = "T-52: plant header overlap below the minimum window width"]
fn plant_header_stays_clear_of_buttons_at_narrow_widths() -> Result {
    let ctx = egui::Context::default();
    Workbench::configure(&ctx);
    let mut failures = Vec::new();
    for width in [800.0_f32, 840.0, 880.0, 900.0] {
        let mut app = Workbench::from_lesson("tank")?;
        let shapes = frame(&mut app, &ctx, width, 600.0, vec![]);
        let (Some(title), Some(button)) = (
            panel_rect_for(&shapes, "Tanque liga-desliga"),
            panel_rect_for(&shapes, "Visão elétrica"),
        ) else {
            failures.push(format!("{width:.0}: missing plant header labels"));
            continue;
        };
        let (overlap_x, overlap_y) = overlap(title, button);
        if overlap_x > 0.5 && overlap_y > 0.5 {
            failures.push(format!(
                "{width:.0}px: plant title {title:?} overlaps 'Visão elétrica' {button:?} by {overlap_x:.0}x{overlap_y:.0}px"
            ));
        }
    }
    if failures.is_empty() {
        return Ok(());
    }
    Err(format!("T-52: {}", failures.join("; ")).into())
}
