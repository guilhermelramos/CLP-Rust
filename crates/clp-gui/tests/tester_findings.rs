//! Findings from the CLP-Tester round 2 for the GUI/web, kept ignored until fixed.
//! Run with `cargo test -p clp-gui --test tester_findings -- --ignored`.
use clp_gui::Workbench;
use eframe::egui;
use std::{collections::BTreeMap, error::Error};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

#[derive(Default)]
struct MemoryStorage(BTreeMap<String, String>);

impl eframe::Storage for MemoryStorage {
    fn get_string(&self, key: &str) -> Option<String> {
        self.0.get(key).cloned()
    }
    fn set_string(&mut self, key: &str, value: String) {
        self.0.insert(key.to_owned(), value);
    }
    fn remove_string(&mut self, key: &str) {
        self.0.remove(key);
    }
    fn flush(&mut self) {}
}

fn viewport() -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1400.0, 880.0),
        )),
        ..Default::default()
    }
}

fn frame(
    app: &mut Workbench,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) -> Vec<egui::epaint::ClippedShape> {
    let mut raw = viewport();
    raw.events = events;
    let mut output = ctx.run_ui(raw, |ui| app.show(ui));
    output.textures_delta.clear();
    output.shapes
}

fn click(app: &mut Workbench, ctx: &egui::Context, title: &str) -> Result<()> {
    let pos = frame(app, ctx, vec![])
        .iter()
        .find_map(|item| {
            if let egui::Shape::Text(text) = &item.shape
                && text.galley.text() == title
            {
                Some(text.visual_bounding_rect().center())
            } else {
                None
            }
        })
        .ok_or_else(|| format!("Missing widget {title}"))?;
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
#[ignore = "T-14: tema escolhido não é salvo na storage do app; no navegador o reload volta ao claro"]
fn theme_preference_is_persisted_in_app_storage() -> Result<()> {
    let mut app = Workbench::from_lesson("tank")?;
    let ctx = egui::Context::default();
    Workbench::configure(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    assert_eq!(ctx.theme(), egui::Theme::Light);
    click(&mut app, &ctx, "Tema")?;
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    assert_eq!(ctx.theme(), egui::Theme::Dark);

    let mut storage = MemoryStorage::default();
    <Workbench as eframe::App>::save(&mut app, &mut storage);

    // The web build restores preferences from the eframe storage; the theme must be there.
    let mut reopened = Workbench::from_lesson("tank")?;
    let next = egui::Context::default();
    Workbench::configure(&next);
    reopened.restore_layout(Some(&storage));
    for _ in 0..2 {
        frame(&mut reopened, &next, vec![]);
    }
    assert_eq!(
        next.theme(),
        egui::Theme::Dark,
        "T-14: a preferência de tema deve ser restaurada da storage do app, como o modo e o layout"
    );
    Ok(())
}
