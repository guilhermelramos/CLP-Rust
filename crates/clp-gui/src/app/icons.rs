//! Toolbar icons drawn with the egui painter, so they follow the theme and need no image files.
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Shape, Stroke, vec2};

/// One glyph per toolbar button. Every icon is our own drawing, 16 x 16 logical points.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Icon {
    New,
    Open,
    Save,
    Undo,
    Redo,
    Pause,
    Resume,
    Step,
    Breakpoint,
    Phases,
    Theme,
    Plant,
}

impl Icon {
    /// Draws the icon centred on `center` with the given line colour.
    pub(super) fn paint(self, painter: &Painter, center: Pos2, color: Color32) {
        let stroke = Stroke::new(1.6, color);
        let at = |x: f32, y: f32| center + vec2(x, y);
        match self {
            Self::New => {
                // A sheet with a folded corner and a plus.
                painter.add(Shape::line(
                    vec![
                        at(-5.0, 7.0),
                        at(-5.0, -7.0),
                        at(2.0, -7.0),
                        at(5.0, -4.0),
                        at(5.0, 7.0),
                        at(-5.0, 7.0),
                    ],
                    stroke,
                ));
                painter.line_segment([at(-2.0, 1.0), at(2.0, 1.0)], stroke);
                painter.line_segment([at(0.0, -1.0), at(0.0, 3.0)], stroke);
            }
            Self::Open => {
                // A folder.
                painter.add(Shape::line(
                    vec![
                        at(-7.0, 6.0),
                        at(-7.0, -5.0),
                        at(-2.0, -5.0),
                        at(0.0, -3.0),
                        at(5.0, -3.0),
                        at(5.0, 6.0),
                        at(-7.0, 6.0),
                    ],
                    stroke,
                ));
                painter.add(Shape::line(
                    vec![at(-7.0, 6.0), at(-4.0, 0.0), at(8.0, 0.0), at(5.0, 6.0)],
                    stroke,
                ));
            }
            Self::Save => {
                // A floppy disk.
                painter.rect_stroke(
                    Rect::from_center_size(center, vec2(14.0, 14.0)),
                    2.0,
                    stroke,
                    egui::StrokeKind::Middle,
                );
                painter.rect_stroke(
                    Rect::from_min_size(at(-3.5, -7.0), vec2(7.0, 4.5)),
                    0.0,
                    stroke,
                    egui::StrokeKind::Middle,
                );
                painter.rect_filled(
                    Rect::from_min_size(at(-4.0, 1.5), vec2(8.0, 5.0)),
                    1.0,
                    color,
                );
            }
            Self::Undo | Self::Redo => {
                let flip = if self == Self::Redo { -1.0 } else { 1.0 };
                let p = |x: f32, y: f32| at(x * flip, y);
                painter.add(Shape::line(
                    vec![
                        p(-6.0, -3.0),
                        p(2.0, -3.0),
                        p(6.0, 0.0),
                        p(6.0, 4.0),
                        p(1.0, 6.5),
                    ],
                    stroke,
                ));
                painter.add(Shape::line(
                    vec![p(-3.0, -6.5), p(-6.5, -3.0), p(-3.0, 0.5)],
                    stroke,
                ));
            }
            Self::Pause => {
                for x in [-3.5, 3.5] {
                    painter.rect_filled(
                        Rect::from_center_size(at(x, 0.0), vec2(3.2, 12.0)),
                        1.0,
                        color,
                    );
                }
            }
            Self::Resume => {
                painter.add(Shape::convex_polygon(
                    vec![at(-4.0, -7.0), at(6.0, 0.0), at(-4.0, 7.0)],
                    color,
                    Stroke::NONE,
                ));
            }
            Self::Step => {
                painter.add(Shape::convex_polygon(
                    vec![at(-6.0, -6.0), at(3.0, 0.0), at(-6.0, 6.0)],
                    color,
                    Stroke::NONE,
                ));
                painter.line_segment([at(6.0, -6.5), at(6.0, 6.5)], Stroke::new(2.0, color));
            }
            Self::Breakpoint => {
                // The red dot of a debugger gutter, over a rung line.
                painter.line_segment([at(-8.0, 0.0), at(8.0, 0.0)], Stroke::new(1.2, color));
                painter.circle_filled(center, 5.0, Color32::from_rgb(232, 82, 96));
            }
            Self::Phases => {
                // Three stacked bars: read inputs, run rungs, write outputs.
                for (i, width) in [12.0, 8.0, 12.0].into_iter().enumerate() {
                    let y = -5.5 + i as f32 * 5.5;
                    painter.rect_filled(
                        Rect::from_center_size(at(0.0, y), vec2(width, 3.0)),
                        1.0,
                        color,
                    );
                }
            }
            Self::Theme => {
                // A disc with its right half filled: light and dark in one shape.
                painter.circle_stroke(center, 7.0, stroke);
                let half: Vec<Pos2> = (0..=12)
                    .map(|i| {
                        let angle =
                            -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / 12.0;
                        at(7.0 * angle.cos(), 7.0 * angle.sin())
                    })
                    .collect();
                painter.add(Shape::convex_polygon(half, color, Stroke::NONE));
            }
            Self::Plant => {
                // A tank with a water line and an outlet pipe.
                painter.add(Shape::line(
                    vec![at(-6.0, -7.0), at(-6.0, 6.0), at(3.0, 6.0), at(3.0, -7.0)],
                    stroke,
                ));
                painter.line_segment([at(-6.0, -1.0), at(3.0, -1.0)], stroke);
                painter.line_segment([at(3.0, 3.0), at(8.0, 3.0)], stroke);
            }
        }
    }
}
