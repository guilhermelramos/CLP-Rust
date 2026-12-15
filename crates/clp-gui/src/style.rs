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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub ink: Color,
    pub sub: Color,
    pub surface: Color,
    pub paper: Color,
    pub pale: Color,
    pub line: Color,
    pub blue: Color,
    pub live: Color,
    pub mint: Color,
    pub red: Color,
    pub amber: Color,
    pub header_bg: Color,
    pub header_fg: Color,
    pub rung_selected: Color,
    pub rung_stopped: Color,
    pub chart: [Color; 5],
}

pub const LIGHT: Palette = Palette {
    ink: INK,
    sub: SUB,
    surface: WHITE,
    paper: PAPER,
    pale: PALE,
    line: LINE,
    blue: BLUE,
    live: LIVE,
    mint: MINT,
    red: RED,
    amber: AMBER,
    header_bg: INK,
    header_fg: WHITE,
    rung_selected: Color::from_rgb(226, 239, 249),
    rung_stopped: Color::from_rgb(255, 230, 196),
    chart: [BLUE, LIVE, AMBER, Color::from_rgb(119, 72, 169), RED],
};

pub const DARK: Palette = Palette {
    ink: Color::from_rgb(228, 237, 245),
    sub: Color::from_rgb(152, 174, 194),
    surface: Color::from_rgb(24, 32, 41),
    paper: Color::from_rgb(18, 25, 33),
    pale: Color::from_rgb(32, 43, 55),
    line: Color::from_rgb(56, 73, 91),
    blue: Color::from_rgb(96, 175, 255),
    live: Color::from_rgb(45, 212, 174),
    mint: Color::from_rgb(17, 63, 56),
    red: Color::from_rgb(248, 113, 127),
    amber: Color::from_rgb(247, 183, 64),
    header_bg: Color::from_rgb(12, 19, 27),
    header_fg: Color::from_rgb(235, 243, 248),
    rung_selected: Color::from_rgb(27, 48, 70),
    rung_stopped: Color::from_rgb(82, 52, 18),
    chart: [
        Color::from_rgb(96, 175, 255),
        Color::from_rgb(45, 212, 174),
        Color::from_rgb(247, 183, 64),
        Color::from_rgb(186, 140, 255),
        Color::from_rgb(248, 113, 127),
    ],
};

pub fn palette(ui: &egui::Ui) -> Palette {
    if ui.visuals().dark_mode { DARK } else { LIGHT }
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("heading".into()))
}
pub fn label(s: impl Into<String>, size: f32, color: Color) -> RichText {
    RichText::new(s).font(bold(size)).color(color)
}

fn apply_style(s: &mut egui::Style, dark: bool) {
    let p = if dark { DARK } else { LIGHT };
    s.visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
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
    s.visuals.panel_fill = p.surface;
    s.visuals.window_fill = p.surface;
    s.visuals.extreme_bg_color = p.paper;
    s.visuals.code_bg_color = p.paper;
    s.visuals.faint_bg_color = if dark {
        Color::from_rgb(29, 39, 50)
    } else {
        Color::from_rgb(243, 247, 249)
    };
    s.visuals.override_text_color = Some(p.ink);
    s.visuals.error_fg_color = p.red;
    s.visuals.warn_fg_color = p.amber;
    s.visuals.hyperlink_color = p.blue;
    s.visuals.selection.bg_fill = if dark {
        Color::from_rgb(30, 68, 108)
    } else {
        Color::from_rgb(202, 230, 251)
    };
    s.visuals.selection.stroke = Stroke::new(1.5, p.blue);
    s.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
    let (hovered_fill, active_fill) = if dark {
        (Color::from_rgb(42, 60, 79), Color::from_rgb(33, 62, 92))
    } else {
        (
            Color::from_rgb(219, 235, 249),
            Color::from_rgb(195, 222, 245),
        )
    };
    for (w, fill, edge) in [
        (&mut s.visuals.widgets.inactive, p.pale, p.line),
        (&mut s.visuals.widgets.hovered, hovered_fill, p.blue),
        (&mut s.visuals.widgets.active, active_fill, p.blue),
        (&mut s.visuals.widgets.open, p.mint, p.live),
    ] {
        w.weak_bg_fill = fill;
        w.bg_fill = fill;
        w.bg_stroke = Stroke::new(1.0, edge);
        w.fg_stroke = Stroke::new(1.6, p.ink);
        w.corner_radius = 5.into();
    }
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
    ctx.style_mut_of(egui::Theme::Light, |s| apply_style(s, false));
    ctx.style_mut_of(egui::Theme::Dark, |s| apply_style(s, true));
    ctx.options_mut(|o| o.fallback_theme = egui::Theme::Light);
    ctx.set_theme(egui::ThemePreference::Light);
}

pub fn button(text: &str, color: Color) -> egui::Button<'static> {
    egui::Button::new(label(text, 12.5, WHITE))
        .fill(color)
        .stroke(Stroke::NONE)
        .min_size(vec2(0.0, 29.0))
}

pub fn tab(ui: &mut egui::Ui, active: bool, name: &str) -> bool {
    tab_with(ui, active, name, None)
}

/// Tab with an optional accent colour from the Industrial brand skin.
pub fn tab_with(
    ui: &mut egui::Ui,
    active: bool,
    name: &str,
    accent: Option<egui::Color32>,
) -> bool {
    let p = palette(ui);
    let active_color = accent.unwrap_or(p.blue);
    let response = ui.add(
        egui::Button::new(if active {
            label(name, 13.0, active_color)
        } else {
            RichText::new(name).color(p.sub).size(14.0)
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
                if active { active_color } else { p.line },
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
    let p = palette(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(12.0, 14.0), egui::Sense::hover());
    ui.painter()
        .circle_filled(rect.center(), 4.7, if on { color } else { p.line });
}
