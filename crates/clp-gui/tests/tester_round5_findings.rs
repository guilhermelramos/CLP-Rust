//! Findings from CLP-Tester round 5, kept ignored until the owners fix them.
//! Run with `cargo test -p clp-gui --test tester_round5_findings -- --ignored`.
use clp_gui::Workbench;
use eframe::egui;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const BOARD: egui::Color32 = egui::Color32::from_rgb(236, 244, 248);
const SCENE_W: f32 = 400.0;
const SCENE_H: f32 = 246.0;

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
    let mut output = ctx.run_ui(raw, |ui| app.show(ui));
    output.textures_delta.clear();
    output.shapes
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

fn click(app: &mut Workbench, ctx: &egui::Context, pos: egui::Pos2) {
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
}

/// Opens the Events panel, clicks the plant board at a scene coordinate and returns rendered texts.
fn click_scene(scene_x: f32, scene_y: f32) -> Result<Vec<String>> {
    let mut app = Workbench::from_lesson("panel")?;
    let ctx = egui::Context::default();
    Workbench::configure(&ctx);
    for _ in 0..4 {
        frame(&mut app, &ctx, vec![]);
    }
    for pressed in [true, false] {
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::Key {
                key: egui::Key::Num9,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            }],
        );
    }
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    let shapes = frame(&mut app, &ctx, vec![]);
    let board = shapes
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Rect(rect)
                if rect.fill == BOARD
                    && (rect.rect.width() / rect.rect.height() - SCENE_W / SCENE_H).abs()
                        < 0.03 =>
            {
                Some(rect.rect)
            }
            _ => None,
        })
        .max_by(|a, b| a.width().total_cmp(&b.width()))
        .ok_or("plant board not found")?;
    let pos = egui::pos2(
        board.left() + scene_x / SCENE_W * board.width(),
        board.top() + scene_y / SCENE_H * board.height(),
    );
    click(&mut app, &ctx, pos);
    for _ in 0..4 {
        frame(&mut app, &ctx, vec![]);
    }
    let shapes = frame(&mut app, &ctx, vec![]);
    Ok(texts(&shapes))
}

#[test]
#[ignore = "T-19: controles desenhados da planta panel (cogumelo, Partida e Parada) não respondem ao clique; só abrem a ficha do equipamento"]
fn drawn_panel_controls_respond_to_clicks_like_the_sidebar_buttons() -> Result<()> {
    // Scene coordinates from plant_view/panel.rs: mushroom (258, 70), start (258, 152), stop (302, 152).
    let cases = [
        (
            258.0,
            70.0,
            "Emergência solta (NF) = 0",
            "cogumelo de emergência",
        ),
        (258.0, 152.0, "Partida = 1", "botão Partida"),
        (302.0, 152.0, "Parada = 1", "botão Parada"),
    ];
    let mut missing = Vec::new();
    for (x, y, expected, label) in cases {
        let rendered = click_scene(x, y)?;
        if !rendered.iter().any(|text| text == expected) {
            let opened_card = rendered
                .iter()
                .any(|text| text == "Botão de emergência" || text == "Botão Liga");
            missing.push(format!(
                "{label}: log '{expected}' não apareceu{}",
                if opened_card {
                    " (o clique abriu a ficha do equipamento)"
                } else {
                    ""
                }
            ));
        }
    }
    assert!(
        missing.is_empty(),
        "T-19: controles desenhados da planta panel não acionam a planta pelo desenho: {}",
        missing.join("; ")
    );
    Ok(())
}
