//! Port labels on the drawing: "TAG · address", a live LED and a leader line to the equipment.
use super::equipment::{self, Part, Side};
use super::*;
use clp_plant::Direction;
use eframe::egui::CursorIcon;
use std::collections::BTreeMap;

/// What to print next to each piece of equipment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LabelMode {
    #[default]
    Off,
    /// `TAG · address`.
    Tag,
    /// The equipment name above `TAG · address`.
    Full,
}

/// Wiring facts about one port, prepared by the application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortInfo {
    pub tag: Option<String>,
    pub address: String,
    /// Zero-based Ladder networks that read or write the address.
    pub rungs: Vec<usize>,
}

impl PortInfo {
    /// `LS1 · I0.2`, or just the address when the program names no tag for it.
    pub fn caption(&self) -> String {
        match &self.tag {
            Some(tag) => format!("{tag} · {}", self.address),
            None => self.address.clone(),
        }
    }

    pub fn networks(&self) -> String {
        if self.rungs.is_empty() {
            return "Nenhuma rede do Ladder usa este endereço.".into();
        }
        let list: Vec<_> = self.rungs.iter().map(|r| (r + 1).to_string()).collect();
        let word = if list.len() == 1 { "Rede" } else { "Redes" };
        format!("{word} do Ladder: {}", list.join(", "))
    }
}

pub type Info = BTreeMap<String, PortInfo>;

const INPUT: Color = Color::from_rgb(37, 99, 235);
const OUTPUT: Color = Color::from_rgb(217, 119, 6);

struct Pill {
    port: &'static str,
    part: &'static Part,
    area: Rect,
    size: eframe::egui::Vec2,
    input: bool,
}

impl Scene<'_> {
    /// Hover text for a piece of equipment: name, TAG · address and the networks that use it.
    pub(super) fn tooltip(&self, name: &str, port: &str) -> String {
        match self.info.and_then(|i| i.get(port)) {
            Some(info) => format!(
                "{name}\n{}\n{}\nClique para ver a rede no Ladder.",
                info.caption(),
                info.networks()
            ),
            None => format!("{name}\nClique para ver a rede no Ladder."),
        }
    }

    pub(super) fn labels(&self) {
        if self.labels == LabelMode::Off || self.plant == clp_plant::FREE {
            return;
        }
        let Some(info) = self.info else {
            return;
        };
        let board = Rect::from_min_size(self.origin, vec2(WIDTH, HEIGHT) * self.z);
        let size = (5.6 * self.z).clamp(10.0, 13.5);
        let mut pills = Vec::new();
        for part in equipment::parts(self.plant) {
            let Some(item) = info.get(part.port) else {
                continue;
            };
            let input = self.sim.plant.port(part.port).map_or(true, |p| {
                matches!(p.direction, Direction::Sensor | Direction::Control)
            });
            let text = self.pill_text(part, item);
            let galley = self.p.layout_no_wrap(text, FontId::monospace(size), INK);
            let mut dims = galley.size();
            dims.x += size * 1.9;
            dims.y += size * 0.55;
            if self.labels == LabelMode::Full {
                let name = self
                    .p
                    .layout_no_wrap(part.name.to_string(), bold(size * 0.92), INK);
                dims.x = dims.x.max(name.size().x + size * 1.9);
                dims.y += size * 1.05;
            }
            let rect = self.rect(part.area.0, part.area.1, part.area.2, part.area.3);
            pills.push(Pill {
                port: part.port,
                part,
                area: rect,
                size: dims,
                input,
            });
        }
        let mut placed: Vec<Rect> = Vec::new();
        for pill in &pills {
            let rect = self.place(pill, board, &placed);
            placed.push(rect);
            self.pill(pill, rect, size);
        }
    }

    fn pill_text(&self, part: &Part, item: &PortInfo) -> String {
        let value = if self
            .sim
            .plant
            .port(part.port)
            .is_ok_and(|p| p.kind() == clp_core::DataType::Real)
        {
            format!(" = {:.1}", self.signal(part.port))
        } else {
            String::new()
        };
        format!("{}{value}", item.caption())
    }

    /// First candidate side that does not cover another label; falls back to nudging downward.
    fn place(&self, pill: &Pill, board: Rect, placed: &[Rect]) -> Rect {
        if let Some((x, y)) = pill.part.place {
            let centre = self.origin + vec2(x, y) * self.z;
            let first = clamp_into(Rect::from_center_size(centre, pill.size), board.shrink(2.0));
            let free = |r: Rect| placed.iter().all(|o| !o.expand(2.0).intersects(r));
            if free(first) {
                return first;
            }
            // Hand-picked spot taken by another label: step up and down from it.
            let step = pill.size.y + 2.0;
            for n in 1..=6 {
                for sign in [1.0, -1.0] {
                    let r = clamp_into(
                        first.translate(vec2(0.0, sign * step * n as f32)),
                        board.shrink(2.0),
                    );
                    if free(r) {
                        return r;
                    }
                }
            }
        }
        let gap = 7.0 * self.z.clamp(0.6, 2.0);
        let sides = [
            pill.part.side,
            Side::Below,
            Side::Above,
            Side::Right,
            Side::Left,
        ];
        let at = |side: Side| {
            let a = pill.area;
            let s = pill.size;
            let pos = match side {
                Side::Below => Pos2::new(a.center().x - s.x * 0.5, a.bottom() + gap),
                Side::Above => Pos2::new(a.center().x - s.x * 0.5, a.top() - gap - s.y),
                Side::Right => Pos2::new(a.right() + gap, a.center().y - s.y * 0.5),
                Side::Left => Pos2::new(a.left() - gap - s.x, a.center().y - s.y * 0.5),
            };
            clamp_into(Rect::from_min_size(pos, s), board.shrink(2.0))
        };
        let free = |r: Rect| placed.iter().all(|o| !o.expand(2.0).intersects(r));
        for side in sides {
            let r = at(side);
            if free(r) {
                return r;
            }
        }
        let mut r = at(pill.part.side);
        for _ in 0..12 {
            if free(r) {
                break;
            }
            r = clamp_into(r.translate(vec2(0.0, pill.size.y + 2.0)), board.shrink(2.0));
        }
        r
    }

    fn pill(&self, pill: &Pill, rect: Rect, size: f32) {
        let hot = self.highlight == Some(pill.port);
        let accent = if pill.input { INPUT } else { OUTPUT };
        let anchor = pill.area.clamp(rect.center());
        let edge = rect.clamp(anchor);
        self.p
            .line_segment([edge, anchor], Stroke::new(1.3, accent));
        self.p.circle_filled(anchor, 2.6, accent);
        let fill = if hot {
            mix(WHITE, BLUE, 0.2)
        } else {
            Color::from_white_alpha(238)
        };
        self.p.rect_filled(rect, size * 0.45, fill);
        self.p.rect_stroke(
            rect,
            size * 0.45,
            Stroke::new(if hot { 2.6 } else { 1.4 }, if hot { BLUE } else { accent }),
            StrokeKind::Inside,
        );
        let on = self.signal(pill.port) != 0.0;
        let led = rect.left_center() + vec2(size * 0.8, 0.0);
        self.p.circle_filled(led, size * 0.34, INK);
        self.p
            .circle_filled(led, size * 0.26, if on { LIVE } else { LINE });
        let text_left = rect.left() + size * 1.45;
        let item = self.info.and_then(|i| i.get(pill.port));
        let mut y = rect.center().y;
        if self.labels == LabelMode::Full {
            self.p.text(
                Pos2::new(text_left, rect.top() + size * 0.55),
                Align2::LEFT_CENTER,
                pill.part.name,
                bold(size * 0.92),
                SUB,
            );
            y = rect.bottom() - size * 0.65;
        }
        if let Some(item) = item {
            self.p.text(
                Pos2::new(text_left, y),
                Align2::LEFT_CENTER,
                self.pill_text(pill.part, item),
                FontId::monospace(size),
                INK,
            );
        }
        let id = self
            .ui
            .scope_id()
            .with(("plant_label", self.plant, pill.port));
        let response = self
            .ui
            .interact(rect, id, Sense::click())
            .on_hover_text(self.tooltip(pill.part.name, pill.port));
        if response.hovered() {
            *self.hovered.borrow_mut() = Some(pill.port);
            self.ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        if response.clicked() {
            *self.inspected.borrow_mut() = Some(pill.port);
        }
    }
}

/// Shift `rect` the least needed to lie inside `bounds` (it keeps its size).
fn clamp_into(rect: Rect, bounds: Rect) -> Rect {
    let dx = (bounds.left() - rect.left()).max(0.0) + (bounds.right() - rect.right()).min(0.0);
    let dy = (bounds.top() - rect.top()).max(0.0) + (bounds.bottom() - rect.bottom()).min(0.0);
    rect.translate(vec2(dx, dy))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(tag: Option<&str>, rungs: &[usize]) -> PortInfo {
        PortInfo {
            tag: tag.map(str::to_string),
            address: "%IX0.2".into(),
            rungs: rungs.to_vec(),
        }
    }

    #[test]
    fn caption_joins_tag_and_address() {
        assert_eq!(info(Some("LS1"), &[]).caption(), "LS1 · %IX0.2");
        assert_eq!(info(None, &[]).caption(), "%IX0.2");
    }

    #[test]
    fn networks_are_numbered_from_one() {
        assert_eq!(info(None, &[0]).networks(), "Rede do Ladder: 1");
        assert_eq!(info(None, &[0, 2]).networks(), "Redes do Ladder: 1, 3");
        assert!(info(None, &[]).networks().starts_with("Nenhuma rede"));
    }
}
