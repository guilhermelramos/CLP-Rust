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

/// Visual theme chosen by the user. `HighContrast` reuses egui's dark preference with a
/// dedicated high-contrast palette and reinforced strokes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppTheme {
    Light,
    Dark,
    HighContrast,
    System,
}

impl AppTheme {
    pub const ALL: [Self; 4] = [Self::Light, Self::Dark, Self::HighContrast, Self::System];

    pub fn label(self) -> &'static str {
        match self {
            Self::Light => "Claro",
            Self::Dark => "Escuro",
            Self::HighContrast => "Alto contraste",
            Self::System => "Seguir o sistema",
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::HighContrast => "high-contrast",
            Self::System => "system",
        }
    }

    pub fn parse(tag: &str) -> Option<Self> {
        match tag.trim() {
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            "high-contrast" | "high_contrast" | "contrast" | "hc" => Some(Self::HighContrast),
            "system" => Some(Self::System),
            _ => None,
        }
    }

    pub fn preference(self) -> egui::ThemePreference {
        match self {
            Self::Light => egui::ThemePreference::Light,
            Self::Dark | Self::HighContrast => egui::ThemePreference::Dark,
            Self::System => egui::ThemePreference::System,
        }
    }
}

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

pub const HIGH_CONTRAST: Palette = Palette {
    ink: Color::from_rgb(255, 255, 255),
    sub: Color::from_rgb(214, 224, 235),
    surface: Color::from_rgb(0, 0, 0),
    paper: Color::from_rgb(0, 0, 0),
    pale: Color::from_rgb(18, 26, 36),
    line: Color::from_rgb(176, 196, 214),
    blue: Color::from_rgb(102, 204, 255),
    live: Color::from_rgb(92, 255, 148),
    mint: Color::from_rgb(0, 58, 34),
    red: Color::from_rgb(255, 122, 138),
    amber: Color::from_rgb(255, 214, 102),
    header_bg: Color::from_rgb(0, 0, 0),
    header_fg: Color::from_rgb(255, 255, 255),
    rung_selected: Color::from_rgb(0, 74, 128),
    rung_stopped: Color::from_rgb(92, 54, 0),
    chart: [
        Color::from_rgb(102, 204, 255),
        Color::from_rgb(92, 255, 148),
        Color::from_rgb(255, 214, 102),
        Color::from_rgb(218, 182, 255),
        Color::from_rgb(255, 122, 138),
    ],
};

pub fn palette_from_visuals(visuals: &egui::Visuals) -> Palette {
    if visuals.dark_mode && visuals.panel_fill == HIGH_CONTRAST.paper {
        HIGH_CONTRAST
    } else if visuals.dark_mode {
        DARK
    } else {
        LIGHT
    }
}

pub fn palette(ui: &egui::Ui) -> Palette {
    palette_from_visuals(ui.visuals())
}

pub fn palette_ctx(ctx: &egui::Context) -> Palette {
    palette_from_visuals(&ctx.global_style().visuals)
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

fn apply_high_contrast_style(s: &mut egui::Style) {
    apply_style(s, true);
    let p = HIGH_CONTRAST;
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = p.paper;
    visuals.window_fill = p.surface;
    visuals.extreme_bg_color = p.paper;
    visuals.code_bg_color = p.paper;
    visuals.faint_bg_color = Color::from_rgb(24, 24, 24);
    visuals.override_text_color = Some(p.ink);
    visuals.error_fg_color = p.red;
    visuals.warn_fg_color = p.amber;
    visuals.hyperlink_color = p.blue;
    visuals.selection.bg_fill = Color::from_rgb(0, 78, 138);
    visuals.selection.stroke = Stroke::new(2.0, p.ink);
    visuals.window_stroke = Stroke::new(2.0, p.line);
    visuals.widgets.noninteractive.bg_fill = p.paper;
    visuals.widgets.noninteractive.weak_bg_fill = p.paper;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.5, p.line);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.6, p.ink);
    for (w, fill, edge) in [
        (&mut visuals.widgets.inactive, p.pale, p.line),
        (
            &mut visuals.widgets.hovered,
            Color::from_rgb(24, 52, 78),
            p.blue,
        ),
        (
            &mut visuals.widgets.active,
            Color::from_rgb(0, 74, 122),
            p.ink,
        ),
        (&mut visuals.widgets.open, p.mint, p.live),
    ] {
        w.weak_bg_fill = fill;
        w.bg_fill = fill;
        w.bg_stroke = Stroke::new(2.0, edge);
        w.fg_stroke = Stroke::new(2.0, p.ink);
        w.corner_radius = 5.into();
    }
    visuals.widgets.hovered.fg_stroke = Stroke::new(2.2, p.ink);
    visuals.widgets.active.fg_stroke = Stroke::new(2.2, p.ink);
    s.visuals = visuals;
}

const APPLIED_THEME_KEY: &str = "clpsim.applied-theme";

pub fn applied_theme(ctx: &egui::Context) -> Option<AppTheme> {
    ctx.data(|data| data.get_temp::<AppTheme>(egui::Id::unique(APPLIED_THEME_KEY)))
}

/// Applies one app theme to the egui context, rebuilding both base styles first so switching
/// away from high contrast never leaves reinforced strokes behind.
pub fn apply_theme(ctx: &egui::Context, theme: AppTheme) {
    ctx.style_mut_of(egui::Theme::Light, |s| apply_style(s, false));
    ctx.style_mut_of(egui::Theme::Dark, |s| apply_style(s, true));
    if theme == AppTheme::HighContrast {
        ctx.style_mut_of(egui::Theme::Dark, apply_high_contrast_style);
    }
    ctx.set_theme(theme.preference());
    ctx.data_mut(|data| {
        data.insert_temp(egui::Id::unique(APPLIED_THEME_KEY), theme);
    });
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
    ctx.options_mut(|o| o.fallback_theme = egui::Theme::Light);
    apply_theme(ctx, AppTheme::Light);
}

pub fn button(text: &str, color: Color) -> egui::Button<'static> {
    let hc_ink = [
        HIGH_CONTRAST.blue,
        HIGH_CONTRAST.live,
        HIGH_CONTRAST.amber,
        HIGH_CONTRAST.red,
    ]
    .contains(&color);
    egui::Button::new(label(
        text,
        12.5,
        if hc_ink {
            Color::from_rgb(0, 0, 0)
        } else {
            WHITE
        },
    ))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(color: Color) -> f32 {
        let channel = |v: u8| {
            let c = f32::from(v) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
    }

    fn contrast(a: Color, b: Color) -> f32 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    #[test]
    fn app_theme_tags_roundtrip_and_unknown_tags_are_rejected() {
        for theme in AppTheme::ALL {
            assert_eq!(AppTheme::parse(theme.tag()), Some(theme), "{theme:?}");
        }
        assert_eq!(
            AppTheme::parse("high_contrast"),
            Some(AppTheme::HighContrast)
        );
        assert_eq!(AppTheme::parse("contrast"), Some(AppTheme::HighContrast));
        assert_eq!(AppTheme::parse("unknown"), None);
        assert_eq!(
            AppTheme::HighContrast.preference(),
            egui::ThemePreference::Dark
        );
        assert_eq!(AppTheme::System.preference(), egui::ThemePreference::System);
    }

    #[test]
    fn high_contrast_palette_meets_contrast_targets() {
        let black = Color::from_rgb(0, 0, 0);
        assert!(contrast(HIGH_CONTRAST.ink, HIGH_CONTRAST.surface) >= 7.0);
        assert!(contrast(HIGH_CONTRAST.ink, HIGH_CONTRAST.paper) >= 7.0);
        assert!(contrast(HIGH_CONTRAST.ink, HIGH_CONTRAST.pale) >= 7.0);
        assert!(contrast(HIGH_CONTRAST.ink, HIGH_CONTRAST.rung_selected) >= 4.5);
        assert!(contrast(HIGH_CONTRAST.ink, HIGH_CONTRAST.header_bg) >= 7.0);
        for color in [
            HIGH_CONTRAST.sub,
            HIGH_CONTRAST.blue,
            HIGH_CONTRAST.live,
            HIGH_CONTRAST.amber,
            HIGH_CONTRAST.red,
            HIGH_CONTRAST.line,
        ] {
            assert!(
                contrast(color, HIGH_CONTRAST.surface) >= 4.5,
                "text/line color {color:?} contrast against surface is only {:.2}",
                contrast(color, HIGH_CONTRAST.surface)
            );
        }
        for fill in [
            HIGH_CONTRAST.blue,
            HIGH_CONTRAST.live,
            HIGH_CONTRAST.amber,
            HIGH_CONTRAST.red,
        ] {
            assert!(
                contrast(black, fill) >= 4.5,
                "button fill {fill:?} needs black ink contrast, got {:.2}",
                contrast(black, fill)
            );
        }
    }

    #[test]
    fn apply_theme_switches_palette_and_restores_dark_strokes() {
        let ctx = egui::Context::default();
        configure(&ctx);
        assert_eq!(applied_theme(&ctx), Some(AppTheme::Light));
        assert_eq!(palette_from_visuals(&ctx.global_style().visuals), LIGHT);
        apply_theme(&ctx, AppTheme::HighContrast);
        assert_eq!(applied_theme(&ctx), Some(AppTheme::HighContrast));
        assert_eq!(ctx.theme(), egui::Theme::Dark);
        let visuals = ctx.global_style().visuals.clone();
        assert_eq!(palette_from_visuals(&visuals), HIGH_CONTRAST);
        assert_eq!(visuals.panel_fill, HIGH_CONTRAST.paper);
        assert_eq!(visuals.widgets.inactive.bg_stroke.width, 2.0);
        apply_theme(&ctx, AppTheme::Dark);
        assert_eq!(applied_theme(&ctx), Some(AppTheme::Dark));
        assert_eq!(palette_from_visuals(&ctx.global_style().visuals), DARK);
        assert_eq!(
            ctx.global_style().visuals.widgets.inactive.bg_stroke.width,
            1.0
        );
        apply_theme(&ctx, AppTheme::Light);
        assert_eq!(palette_from_visuals(&ctx.global_style().visuals), LIGHT);
    }
}
