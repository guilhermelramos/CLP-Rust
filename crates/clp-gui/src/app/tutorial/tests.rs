use super::*;
use clp_scenario::tours::{TourTarget, all_mini_lessons, all_tours};
use egui::{Context, RawInput, Rect, pos2};
use std::error::Error;

type TestResult = Result<(), Box<dyn Error>>;

fn app() -> Result<Workbench, Box<dyn Error>> {
    Ok(Workbench::from_lesson("tank")?)
}

fn frame(
    app: &mut Workbench,
    ctx: &Context,
    events: Vec<egui::Event>,
) -> Vec<egui::epaint::ClippedShape> {
    let mut raw = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 880.0))),
        ..Default::default()
    };
    raw.events = events;
    let mut output = ctx.run_ui(raw, |ui| app.show(ui));
    output.textures_delta.clear();
    output.shapes
}

fn shape_has_text(shape: &egui::Shape, needle: &str) -> bool {
    match shape {
        egui::Shape::Text(t) => t.galley.text().contains(needle),
        egui::Shape::Vec(list) => list.iter().any(|sub| shape_has_text(sub, needle)),
        _ => false,
    }
}

fn has_text(shapes: &[egui::epaint::ClippedShape], needle: &str) -> bool {
    shapes
        .iter()
        .any(|item| shape_has_text(&item.shape, needle))
}

fn key_press(key: Key) -> Vec<egui::Event> {
    [true, false]
        .into_iter()
        .map(|pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        })
        .collect()
}

#[test]
fn every_tour_target_resolves_to_a_real_panel_or_control() -> TestResult {
    let mut app = app()?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for target in TourTarget::ALL {
        app.prepare_tour_target(target);
        frame(&mut app, &ctx, vec![]);
        frame(&mut app, &ctx, vec![]);
        let rect = app
            .tutorial_anchors
            .rect_for_target(target)
            .ok_or_else(|| format!("target {target:?} did not capture a screen rect"))?;
        assert!(
            rect.width() > 4.0 && rect.height() > 4.0,
            "target {target:?} captured empty rect: {rect:?}"
        );
    }
    Ok(())
}

#[test]
fn every_tour_step_highlights_an_existing_control_and_closes_on_escape() -> TestResult {
    let mut app = app()?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for tour in all_tours()? {
        assert!(app.start_tour(&tour.id), "could not start {}", tour.id);
        for (idx, step) in tour.steps.iter().enumerate() {
            if idx > 0 {
                app.set_guided_step(idx);
            }
            frame(&mut app, &ctx, vec![]);
            let shapes = frame(&mut app, &ctx, vec![]);
            let rect = app
                .tutorial_anchors
                .rect_for_target(step.target)
                .ok_or_else(|| {
                    format!(
                        "tour '{}' step {} target {:?} missing anchor",
                        tour.id,
                        idx + 1,
                        step.target
                    )
                })?;
            assert!(rect.width() > 4.0 && rect.height() > 4.0);
            assert!(
                has_text(&shapes, &step.title),
                "tour '{}' step {} title '{}' not rendered",
                tour.id,
                idx + 1,
                step.title
            );
        }
        frame(&mut app, &ctx, key_press(Key::Escape));
        assert!(
            app.guided.active.is_none(),
            "Esc must close active tour '{}'",
            tour.id
        );
    }
    Ok(())
}

#[test]
fn every_plant_mini_lesson_guides_through_all_four_steps() -> TestResult {
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for mini in all_mini_lessons()? {
        let mut app = Workbench::from_lesson(&mini.lesson_id)?;
        assert!(
            app.start_mini_lesson(&mini.plant),
            "failed to start mini-lesson for {}",
            mini.plant
        );
        for step_idx in 0..MINI_LESSON_STEPS {
            if step_idx > 0 {
                app.set_guided_step(step_idx);
            }
            frame(&mut app, &ctx, vec![]);
            let shapes = frame(&mut app, &ctx, vec![]);
            let target = mini_lesson_target(mini, step_idx);
            let rect = app
                .tutorial_anchors
                .rect_for_target(target)
                .ok_or_else(|| {
                    format!(
                        "mini-lesson '{}' step {} target {:?} missing anchor",
                        mini.plant,
                        step_idx + 1,
                        target
                    )
                })?;
            assert!(rect.width() > 4.0 && rect.height() > 4.0);
            let expected = match step_idx {
                0 => "1. O que é esta máquina",
                1 => "2. Sensores e atuadores",
                2 => "3. O que o programa deve fazer",
                _ => mini.challenge.title.as_str(),
            };
            assert!(
                has_text(&shapes, expected),
                "mini-lesson '{}' step {} missing '{expected}'",
                mini.plant,
                step_idx + 1
            );
        }
    }
    Ok(())
}

#[test]
fn trail_window_tabs_and_command_palette_expose_tours_and_mini_lessons() -> TestResult {
    let mut app = app()?;
    let ctx = Context::default();
    Workbench::configure(&ctx);

    let commands = palette::all_commands();
    for tour in all_tours()? {
        assert!(
            commands
                .iter()
                .any(|c| c.title.contains(&tour.title) && c.category == "Aprender"),
            "Ctrl+K missing tour '{}'",
            tour.title
        );
    }
    assert!(
        commands
            .iter()
            .any(|c| c.title.contains("Mini-aulas por planta") && c.category == "Aprender")
    );
    assert!(
        commands
            .iter()
            .any(|c| c.title.contains("Mini-aula desta planta") && c.category == "Aprender")
    );

    app.open_learn_tab(TrailTab::Tours);
    frame(&mut app, &ctx, vec![]);
    let tour_shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&tour_shapes, "Conheça a tela"));
    assert!(has_text(&tour_shapes, "Seu primeiro programa"));

    app.open_learn_tab(TrailTab::MiniLessons);
    frame(&mut app, &ctx, vec![]);
    let mini_shapes = frame(&mut app, &ctx, vec![]);
    assert!(has_text(&mini_shapes, "O que é a máquina"));
    assert!(has_text(&mini_shapes, "Sensores (entradas)"));
    assert!(has_text(&mini_shapes, "Guiar na tela"));
    Ok(())
}

fn click_text(app: &mut Workbench, ctx: &Context, title: &str) -> Result<(), Box<dyn Error>> {
    let pos = frame(app, ctx, vec![])
        .iter()
        .find_map(|item| match &item.shape {
            egui::Shape::Text(text) if text.galley.text() == title => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .ok_or_else(|| format!("missing widget {title}"))?;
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
    Ok(())
}

#[test]
fn learn_menu_opens_tours_and_mini_lessons_and_starts_current_plant() -> TestResult {
    let mut app = app()?;
    let ctx = Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    click_text(&mut app, &ctx, "Aprender")?;
    click_text(&mut app, &ctx, "Tours guiados (30–60 s)")?;
    assert!(app.show_trail);
    assert_eq!(app.guided.trail_tab, TrailTab::Tours);

    app.show_trail = false;
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    click_text(&mut app, &ctx, "Aprender")?;
    click_text(&mut app, &ctx, "Mini-aulas (15 plantas)")?;
    assert!(app.show_trail);
    assert_eq!(app.guided.trail_tab, TrailTab::MiniLessons);

    app.show_trail = false;
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    click_text(&mut app, &ctx, "Aprender")?;
    click_text(&mut app, &ctx, "Mini-aula desta planta")?;
    assert!(!app.show_trail);
    assert_eq!(
        app.guided.active,
        Some(GuidedSession::MiniLesson {
            plant: "tank".into(),
            step: 0,
        })
    );
    Ok(())
}

#[test]
fn render_u7_screenshots() -> TestResult {
    let Some(folder) = std::env::var_os("CLPSIM_TOUR_SHOTS") else {
        return Ok(());
    };
    let folder = std::path::PathBuf::from(folder);
    std::fs::create_dir_all(&folder)?;
    let (w, h) = (1400, 880);
    for (name, dark, mode) in [
        ("tour-guiado-claro", false, 0),
        ("tour-guiado-escuro", true, 0),
        ("mini-aula-claro", false, 1),
        ("mini-aula-escuro", true, 1),
    ] {
        let mut app = Workbench::from_lesson("tank")?;
        app.play_lesson();
        if dark {
            app.theme = crate::style::AppTheme::Dark;
        }
        while app.playing && app.sim.now_ms < 4_000 {
            app.scan(false);
        }
        if mode == 0 {
            app.start_tour("primeiro_programa");
        } else {
            app.start_mini_lesson("tank");
            app.set_guided_step(1);
        }
        let mut renderer = crate::capture::Renderer::new(w, h, dark)?;
        let pixels = renderer.render(&mut app, 4)?;
        let mut encoder = png::Encoder::new(
            std::io::BufWriter::new(std::fs::File::create(folder.join(format!("{name}.png")))?),
            w as u32,
            h as u32,
        );
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(pixels)?;
    }
    Ok(())
}
