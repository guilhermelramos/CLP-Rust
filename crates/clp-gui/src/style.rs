use eframe::egui::{self, Color32 as Color, FontFamily, FontId, RichText, Stroke, vec2};
use std::sync::Arc;

pub const INK: Color = Color::from_rgb(22, 53, 75);
pub const SUB: Color = Color::from_rgb(75, 101, 120);
pub const PAPER: Color = Color::from_rgb(250, 252, 253);
pub const PALE: Color = Color::from_rgb(232, 241, 245);
pub const LINE: Color = Color::from_rgb(185, 206, 218);
pub const BLUE: Color = Color::from_rgb(22, 100, 169);
pub const LIVE: Color = Color::from_rgb(0, 126, 109);
pub const MINT: Color = Color::from_rgb(207, 244, 232);
pub const RED: Color = Color::from_rgb(189, 50, 69);
pub const AMBER: Color = Color::from_rgb(168, 88, 0);
pub const WHITE: Color = Color::WHITE;

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("heading".into()))
}
pub fn label(s: impl Into<String>, size: f32, color: Color) -> RichText {
    RichText::new(s).font(bold(size)).color(color)
}

pub fn configure(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "heading".to_owned(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/DejaVuSans-Bold.ttf"
        ))),
    );
    fonts
        .families
        .insert(FontFamily::Name("heading".into()), vec!["heading".into()]);
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Light);
    ctx.global_style_mut(|s| {
        s.text_styles.insert(egui::TextStyle::Heading, bold(17.0));
        s.text_styles
            .insert(egui::TextStyle::Body, FontId::proportional(15.0));
        s.text_styles
            .insert(egui::TextStyle::Button, FontId::proportional(14.5));
        s.text_styles
            .insert(egui::TextStyle::Monospace, FontId::monospace(13.5));
        s.text_styles
            .insert(egui::TextStyle::Small, FontId::proportional(12.5));
        s.spacing.item_spacing = vec2(7.0, 6.0);
        s.spacing.button_padding = vec2(9.0, 5.0);
        s.spacing.interact_size.y = 27.0;
        s.visuals.panel_fill = WHITE;
        s.visuals.window_fill = WHITE;
        s.visuals.extreme_bg_color = PAPER;
        s.visuals.faint_bg_color = Color::from_rgb(243, 247, 249);
        s.visuals.override_text_color = Some(INK);
        s.visuals.selection.bg_fill = Color::from_rgb(202, 230, 251);
        s.visuals.selection.stroke = Stroke::new(1.5, BLUE);
        s.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        for (w, fill, edge) in [
            (&mut s.visuals.widgets.inactive, PALE, LINE),
            (
                &mut s.visuals.widgets.hovered,
                Color::from_rgb(219, 235, 249),
                BLUE,
            ),
            (
                &mut s.visuals.widgets.active,
                Color::from_rgb(195, 222, 245),
                BLUE,
            ),
            (&mut s.visuals.widgets.open, MINT, LIVE),
        ] {
            w.weak_bg_fill = fill;
            w.bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0, edge);
            w.fg_stroke = Stroke::new(1.6, INK);
            w.corner_radius = 5.into();
        }
    });
}

pub fn button(text: &str, color: Color) -> egui::Button<'static> {
    egui::Button::new(label(text, 12.5, WHITE))
        .fill(color)
        .stroke(Stroke::NONE)
        .min_size(vec2(0.0, 29.0))
}

pub fn tab(ui: &mut egui::Ui, active: bool, name: &str) -> bool {
    let response = ui.add(
        egui::Button::new(if active {
            label(name, 13.0, BLUE)
        } else {
            RichText::new(name).color(SUB).size(14.0)
        })
        .frame(false)
        .min_size(vec2(0.0, 30.0)),
    );
    if active || response.hovered() {
        let rect = response.rect;
        ui.painter().line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(
                if active { 2.5 } else { 1.0 },
                if active { BLUE } else { LINE },
            ),
        );
    }
    ui.add_space(5.0);
    response.clicked()
}

pub fn display(value: clp_core::Value) -> String {
    match value {
        clp_core::Value::Bool(b) => if b { "1" } else { "0" }.into(),
        clp_core::Value::Real(v) => format!("{v:.2}"),
        clp_core::Value::Time(t) => format!("{t} ms"),
        _ => value.to_string(),
    }
}

pub fn led(ui: &mut egui::Ui, on: bool, color: Color) {
    let (rect, _) = ui.allocate_exact_size(vec2(12.0, 14.0), egui::Sense::hover());
    ui.painter()
        .circle_filled(rect.center(), 4.7, if on { color } else { LINE });
}
