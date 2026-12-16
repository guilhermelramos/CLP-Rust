//! Findings from CLP-Tester round 4, kept ignored until the owners fix them.
//! Run with `cargo test -p clp-gui --test tester_round4_findings -- --ignored`.
use clp_gui::Workbench;
use clp_plant::{IoElement, IoKind, IoPanel};
use clp_scenario::{ContactForm, LESSONS, Project};
use eframe::egui;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn frame(
    app: &mut Workbench,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
    height: f32,
) -> Vec<egui::epaint::ClippedShape> {
    let mut raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1400.0, height),
        )),
        ..Default::default()
    };
    raw.events = events;
    let mut out = ctx.run_ui(raw, |ui| app.show(ui));
    out.textures_delta.clear();
    out.shapes
}

fn click_at(app: &mut Workbench, ctx: &egui::Context, pos: egui::Pos2, height: f32) {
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
            height,
        );
    }
}

#[test]
#[ignore = "T-15: RON com painel livre numa planta pronta é aceito e deixa a bancada num estado híbrido"]
fn inconsistent_panel_and_builtin_plant_do_not_open_a_broken_workbench() -> Result<()> {
    let mut project = LESSONS
        .iter()
        .find(|lesson| lesson.id == "motor")
        .ok_or("motor lesson missing")?
        .project()?;
    project.panel = Some(IoPanel {
        elements: vec![IoElement::new("lamp", IoKind::Lamp)],
    });
    let ron = project.to_ron()?;
    // Either rejecting at parse_ron or at Workbench::new is a valid fix.
    let Ok(project) = Project::parse_ron(&ron) else {
        return Ok(());
    };
    let Ok(mut app) = Workbench::new(project) else {
        return Ok(());
    };
    let ctx = egui::Context::default();
    Workbench::configure(&ctx);
    let height = 1600.0;
    let texts: Vec<String> = (0..3)
        .flat_map(|_| frame(&mut app, &ctx, vec![], height))
        .filter_map(|item| match item.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        })
        .collect();
    let free_editor = texts.iter().any(|t| t.contains("Dispositivos do painel"));
    let plant_control = texts.iter().any(|t| t == "Partida");
    assert!(
        !(free_editor && !plant_control),
        "T-15: RON com painel numa planta motor abre com o editor do painel livre visível e sem os controles da planta (Partida)"
    );
    Ok(())
}

#[test]
#[ignore = "T-16: erro de endereço inválido continua na tela depois de religar com sucesso no painel livre"]
fn free_panel_rewire_error_clears_after_success() -> Result<()> {
    let mut project = Project::free("Painel", "siemens")?;
    project.add_io(IoElement::new(
        "btn",
        IoKind::Button {
            form: ContactForm::NormallyOpen,
            latching: false,
        },
    ))?;
    project.add_io(IoElement::new("lamp", IoKind::Lamp))?;
    let mut app = Workbench::new(project)?;
    let ctx = egui::Context::default();
    Workbench::configure(&ctx);
    // Tall viewport keeps the free panel editor (and its error line) inside the clipped scroll area.
    let height = 1600.0;
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![], height);
    }
    let find = |app: &mut Workbench, ctx: &egui::Context, exact: &str| -> Option<egui::Pos2> {
        frame(app, ctx, vec![], height)
            .iter()
            .find_map(|item| match &item.shape {
                egui::Shape::Text(t) if t.galley.text() == exact => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
    };
    let has = |app: &mut Workbench, ctx: &egui::Context, needle: &str| -> bool {
        frame(app, ctx, vec![], height)
            .iter()
            .any(|item| match &item.shape {
                egui::Shape::Text(t) => t.galley.text().contains(needle),
                _ => false,
            })
    };
    let key = |key: egui::Key, mods: egui::Modifiers, pressed: bool| egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: mods,
    };
    let edit = |app: &mut Workbench, ctx: &egui::Context, old: &str, new: &str| -> Result<()> {
        let pos = find(app, ctx, old).ok_or_else(|| format!("missing field text {old}"))?;
        frame(app, ctx, vec![egui::Event::PointerMoved(pos)], height);
        click_at(app, ctx, pos, height);
        frame(app, ctx, vec![], height);
        frame(
            app,
            ctx,
            vec![
                key(egui::Key::A, egui::Modifiers::COMMAND, true),
                key(egui::Key::A, egui::Modifiers::COMMAND, false),
            ],
            height,
        );
        frame(app, ctx, vec![], height);
        frame(app, ctx, vec![egui::Event::Text(new.into())], height);
        frame(app, ctx, vec![], height);
        frame(
            app,
            ctx,
            vec![
                key(egui::Key::Enter, egui::Modifiers::NONE, true),
                key(egui::Key::Enter, egui::Modifiers::NONE, false),
            ],
            height,
        );
        frame(app, ctx, vec![], height);
        Ok(())
    };

    edit(&mut app, &ctx, "I0.0", "Z9")?;
    assert!(
        has(&mut app, &ctx, "inválido"),
        "setup: invalid address must show its error"
    );
    assert!(
        find(&mut app, &ctx, "I0.0").is_some(),
        "setup: invalid edit reverts the field"
    );
    edit(&mut app, &ctx, "I0.0", "I0.1")?;
    assert!(
        find(&mut app, &ctx, "I0.1").is_some(),
        "valid rewire must update the field"
    );
    assert!(
        !has(&mut app, &ctx, "inválido"),
        "T-16: depois de religar para o endereço válido I0.1, o erro de 'Z9' não deveria continuar na tela"
    );
    Ok(())
}
