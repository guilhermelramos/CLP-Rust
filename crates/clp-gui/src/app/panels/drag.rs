//! Custom drag-and-drop for dockable panels.
//!
//! `egui_tiles` chooses the drop target by nearest centre among overlapping candidates and smooths the
//! painted preview over time, so the highlighted area can lag behind or differ from where the panel
//! actually lands. This layer keeps the tree/layout from `egui_tiles` but owns the interaction:
//! an explicit five-zone map per tab group (left/right/top/bottom split and centre tab), a tab-bar
//! insertion map, hysteresis around zone edges, a panel ghost pinned to the pointer, and a preview
//! rectangle that is exactly the destination rectangle for split drops. Escape cancels without
//! touching the tree.
use super::history::LayoutStep;
use super::*;
use eframe::egui::{
    Align2, Color32, CursorIcon, FontFamily, FontId, Id, Key, LayerId, Order, PointerButton, Pos2,
    Rect, Response, Sense, Stroke, StrokeKind, Vec2, pos2, vec2,
};
use egui_tiles::TabState;
use std::collections::HashMap;

/// Height of the tab strip; kept in sync with [`Host::tab_bar_height`].
pub(super) const TAB_BAR_HEIGHT: f32 = 28.0;
/// Fraction of a pane's width or height that belongs to the edge split zones.
pub(super) const EDGE_FRACTION: f32 = 0.28;
/// Extra margin that keeps a drop zone from flickering around a boundary.
const STICKY_MARGIN: f32 = 6.0;
const GHOST_MAX: Vec2 = vec2(300.0, 210.0);
const GHOST_MIN: Vec2 = vec2(150.0, 80.0);
const GHOST_OFFSET: Vec2 = vec2(18.0, 18.0);
/// Width of a splitter's pointer target; wider than the 2 px visual gap for precision.
const SPLITTER_GRAB: f32 = 10.0;
/// Gap between children of a linear container; kept in sync with [`Host::gap_width`].
pub(super) const SPLIT_GAP: f32 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DropKind {
    Tab,
    Left,
    Right,
    Up,
    Down,
}

impl DropKind {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Tab => "Aba",
            Self::Left => "Esquerda",
            Self::Right => "Direita",
            Self::Up => "Acima",
            Self::Down => "Abaixo",
        }
    }

    fn is_split(self) -> bool {
        !matches!(self, Self::Tab)
    }
}

/// Where a dragged panel will land and the exact area to highlight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct DropPreview {
    pub(super) kind: DropKind,
    /// Tab container that receives the panel (tab drop) or is split beside it.
    pub(super) target: TileId,
    /// Child index for a tab drop before the source is detached from its old parent.
    pub(super) index: usize,
    /// Painted destination area: the exact moved-pane rect for split drops.
    pub(super) rect: Rect,
    /// Hit area that chose this target (expanded by [`STICKY_MARGIN`] for hysteresis).
    pub(super) zone: Rect,
    /// Tab inserted at a specific tab-bar slot, rather than taking over the group as a tab.
    pub(super) tab_slot: bool,
    /// Share of the split axis given to the moved panel (0 for tab drops).
    pub(super) fraction: f32,
}

/// Minimum size of a pane's tile, including its tab strip. The custom splitter and split drop
/// use these to keep panels usable and never allow a zero-width or zero-height pane.
pub(super) fn pane_min_tile_size(pane: Pane) -> Vec2 {
    match pane {
        Pane::Editor => vec2(300.0, 180.0),
        Pane::Instructions => vec2(190.0, 80.0),
        Pane::Diagnostics => vec2(200.0, 120.0),
        Pane::CpuDiagnostics => vec2(240.0, 130.0),
        Pane::CallStack => vec2(240.0, 130.0),
        Pane::Plant => vec2(200.0, 200.0),
        Pane::Io => vec2(180.0, 120.0),
        Pane::Faults => vec2(230.0, 260.0),
        Pane::Tags => vec2(200.0, 130.0),
        Pane::Properties => vec2(230.0, 150.0),
        Pane::Xref => vec2(200.0, 120.0),
        Pane::Electrical => vec2(240.0, 160.0),
        Pane::Terminals => vec2(240.0, 170.0),
        Pane::Pous => vec2(240.0, 170.0),
        Pane::Trend => vec2(260.0, 140.0),
        Pane::Bits => vec2(260.0, 130.0),
        Pane::Watch => vec2(220.0, 140.0),
        Pane::Forces => vec2(320.0, 160.0),
        Pane::Alarms => vec2(320.0, 170.0),
        Pane::Events => vec2(200.0, 110.0),
        Pane::Exercise => vec2(260.0, 170.0),
    }
}

fn max_size(a: Vec2, b: Vec2) -> Vec2 {
    vec2(a.x.max(b.x), a.y.max(b.y))
}

/// Recursive minimum tile size: panes use their own minimum, tab groups the largest tab, and
/// linear containers sum along their axis and take the maximum on the other.
pub(super) fn tile_min_size(tree: &Tree<Pane>, tile_id: TileId) -> Vec2 {
    match tree.tiles.get(tile_id) {
        Some(Tile::Pane(pane)) => pane_min_tile_size(*pane),
        Some(Tile::Container(Container::Tabs(tabs))) => {
            let mut size = Vec2::ZERO;
            let mut found = false;
            for &child in &tabs.children {
                if tree.is_visible_in_layout(child) {
                    size = if found {
                        max_size(size, tile_min_size(tree, child))
                    } else {
                        tile_min_size(tree, child)
                    };
                    found = true;
                }
            }
            if found { size } else { vec2(110.0, 110.0) }
        }
        Some(Tile::Container(Container::Linear(linear))) => {
            let visible: Vec<TileId> = linear
                .children
                .iter()
                .copied()
                .filter(|&child| tree.is_visible_in_layout(child))
                .collect();
            if visible.is_empty() {
                return vec2(110.0, 110.0);
            }
            let gap = SPLIT_GAP * visible.len().saturating_sub(1) as f32;
            let mut along = gap;
            let mut across: f32 = 0.0;
            for child in visible {
                let size = tile_min_size(tree, child);
                match linear.dir {
                    egui_tiles::LinearDir::Horizontal => {
                        along += size.x;
                        across = across.max(size.y);
                    }
                    egui_tiles::LinearDir::Vertical => {
                        along += size.y;
                        across = across.max(size.x);
                    }
                }
            }
            match linear.dir {
                egui_tiles::LinearDir::Horizontal => vec2(along, across),
                egui_tiles::LinearDir::Vertical => vec2(across, along),
            }
        }
        Some(Tile::Container(Container::Grid(_))) | None => vec2(110.0, 110.0),
    }
}

fn min_extent(tree: &Tree<Pane>, tile_id: TileId, horizontal: bool) -> f32 {
    let size = tile_min_size(tree, tile_id);
    if horizontal { size.x } else { size.y }
}

/// A pane tab can be dragged unless it is the main editor.
pub(super) fn can_drag_tab(tiles: &Tiles<Pane>, tile_id: TileId) -> bool {
    tiles
        .get_pane(&tile_id)
        .is_some_and(|pane| *pane != Pane::Editor)
}

/// Tab strip title with the same visuals and close button as the default `egui_tiles` tab, but
/// using a private interaction id so `egui_tiles` never starts its own drag/drop.
pub(super) fn tab_ui(
    host: &mut Host<'_>,
    tiles: &mut Tiles<Pane>,
    ui: &mut Ui,
    id: Id,
    tile_id: TileId,
    state: &TabState,
) -> Response {
    let text = host.tab_title_for_tile(tiles, tile_id);
    let close_btn_size = Vec2::splat(host.close_button_outer_size());
    let close_btn_left_padding = 4.0;
    let font_id = egui::TextStyle::Button.resolve(ui.style());
    let galley = text.into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, font_id);

    let x_margin = host.tab_title_spacing(ui.visuals());
    let button_width = galley.size().x
        + 2.0 * x_margin
        + f32::from(state.closable) * (close_btn_left_padding + close_btn_size.x);
    let (_, tab_rect) = ui.allocate_space(vec2(button_width, ui.available_height()));
    host.tab_rects.insert(tile_id, tab_rect);

    let draggable = can_drag_tab(tiles, tile_id);
    let sense = if draggable {
        Sense::click_and_drag()
    } else {
        Sense::click()
    };
    // The id intentionally differs from `tile_id.egui_id(tree.id)`: `egui_tiles` checks that id
    // to start its built-in drag preview/drop, which this module replaces.
    let interaction_id = id.with("clpsim_tab_drag");
    let tab_response = ui.interact(tab_rect, interaction_id, sense);
    let tab_response = if draggable {
        tab_response.on_hover_cursor(CursorIcon::Grab)
    } else {
        tab_response
    };
    tab_response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Button,
            ui.is_enabled(),
            state.active,
            galley.text(),
        )
    });

    if draggable {
        if tab_response.drag_started()
            || (tab_response.dragged() && host.app.panels.drag_source.is_none())
        {
            host.app.panels.drag_source = Some(tile_id);
            host.app.panels.drag_released = false;
            host.app.panels.drag_preview = None;
        }
        if tab_response.drag_stopped() && host.app.panels.drag_source == Some(tile_id) {
            host.app.panels.drag_released = true;
        }
    }

    let being_dragged = host.app.panels.drag_source == Some(tile_id);
    if ui.is_rect_visible(tab_rect) && !being_dragged && !state.is_being_dragged {
        let bg_color = host.tab_bg_color(ui.visuals(), tiles, tile_id, state);
        let stroke = host.tab_outline_stroke(ui.visuals(), tiles, tile_id, state);
        ui.painter().rect(
            tab_rect.shrink(0.5),
            0.0,
            bg_color,
            stroke,
            StrokeKind::Inside,
        );
        if state.active {
            ui.painter().hline(
                tab_rect.x_range(),
                tab_rect.bottom(),
                Stroke::new(stroke.width + 1.0, bg_color),
            );
        }
        let text_color = host.tab_text_color(ui.visuals(), tiles, tile_id, state);
        let text_position = Align2::LEFT_CENTER
            .align_size_within_rect(galley.size(), tab_rect.shrink(x_margin))
            .min;
        ui.painter().galley(text_position, galley, text_color);

        if state.closable {
            let close_btn_rect = Align2::RIGHT_CENTER
                .align_size_within_rect(close_btn_size, tab_rect.shrink(x_margin));
            let close_btn_response = ui
                .interact(
                    close_btn_rect,
                    id.with("clpsim_tab_close"),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(CursorIcon::Default);
            close_btn_response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "Close")
            });
            let visuals = ui.style().interact(&close_btn_response);
            let rect = close_btn_rect
                .shrink(host.close_button_inner_margin())
                .expand(visuals.expansion);
            let close_stroke = visuals.fg_stroke;
            ui.painter()
                .line_segment([rect.left_top(), rect.right_bottom()], close_stroke);
            ui.painter()
                .line_segment([rect.right_top(), rect.left_bottom()], close_stroke);
            if (close_btn_response.clicked() || tab_response.clicked_by(PointerButton::Middle))
                && host.on_tab_close(tiles, tile_id)
            {
                tiles.remove(tile_id);
            }
        }
    }

    host.on_tab_button(tiles, tile_id, tab_response)
}

fn tab_groups(tree: &Tree<Pane>) -> Vec<(TileId, Rect)> {
    tree.tiles
        .iter()
        .filter_map(|(&id, tile)| {
            if matches!(tile, Tile::Container(Container::Tabs(_))) {
                tree.tiles.rect(id).map(|rect| (id, rect))
            } else {
                None
            }
        })
        .collect()
}

fn visible_tabs(
    tree: &Tree<Pane>,
    tabs: &egui_tiles::Tabs,
    tab_rects: &HashMap<TileId, Rect>,
) -> Vec<(usize, TileId, Rect)> {
    let mut visible: Vec<(usize, TileId, Rect)> = tabs
        .children
        .iter()
        .enumerate()
        .filter_map(|(index, child)| {
            let rect = *tab_rects.get(child)?;
            tree.is_visible_in_layout(*child)
                .then_some((index, *child, rect))
        })
        .collect();
    visible.sort_by(|a, b| a.2.left().total_cmp(&b.2.left()));
    visible
}

fn source_is_only_visible_tab(
    tree: &Tree<Pane>,
    tabs: &egui_tiles::Tabs,
    source: TileId,
    target: TileId,
) -> bool {
    tree.tiles.parent_of(source) == Some(target)
        && !tabs
            .children
            .iter()
            .any(|&child| child != source && tree.is_visible_in_layout(child))
}

/// Where `target` will be laid out once `source` leaves its group. Moving the only tab out of
/// its group removes that (empty) tab container, which can in turn collapse a linear parent
/// with a single remaining child: dropping the Paleta (the only tab above the editor) into the
/// editor makes the editor take over the whole vertical workspace. Returns the predicted final
/// rect so the preview matches the landed pane instead of the pre-drop layout.
fn target_rect_after_removal(tree: &Tree<Pane>, source: TileId, target: TileId) -> Option<Rect> {
    let source_group = tree.tiles.parent_of(source)?;
    let target_rect = tree.tiles.rect(target)?;
    if source_group == target {
        return Some(target_rect);
    }
    let source_group_empties = match tree.tiles.get(source_group) {
        Some(Tile::Container(Container::Tabs(tabs))) => {
            tabs.children.len() == 1 && tabs.children[0] == source
        }
        _ => false,
    };
    if !source_group_empties {
        return Some(target_rect);
    }
    let Some(parent) = tree.tiles.parent_of(source_group) else {
        return Some(target_rect);
    };
    let Some(Tile::Container(Container::Linear(linear))) = tree.tiles.get(parent) else {
        return Some(target_rect);
    };
    let remaining: Vec<TileId> = linear
        .children
        .iter()
        .copied()
        .filter(|&child| child != source_group)
        .collect();
    match remaining.as_slice() {
        // The linear parent keeps a single child, the target itself: egui_tiles replaces
        // the parent by that child, which inherits the parent's whole rect.
        [only] if *only == target => tree.tiles.rect(parent),
        // A remaining branch that merely contains the target is re-laid out internally;
        // keep the current rect for it rather than guessing its child shares.
        _ => Some(target_rect),
    }
}

/// The current and predicted post-drop rects of a tab group.
#[derive(Clone, Copy)]
struct GroupRects {
    /// Current layout: hit testing and sticky zones.
    hit: Rect,
    /// After the source leaves: painted destination and split fraction.
    paint: Rect,
}

fn preview_of_group(
    tree: &Tree<Pane>,
    target: TileId,
    rects: GroupRects,
    tabs: &egui_tiles::Tabs,
    tab_rects: &HashMap<TileId, Rect>,
    source: TileId,
    pointer: Pos2,
) -> Option<DropPreview> {
    let GroupRects {
        hit: group_rect,
        paint: paint_rect,
    } = rects;
    let visible = visible_tabs(tree, tabs, tab_rects);
    let has_bar = !visible.is_empty();
    // `group_rect` is the current layout (hit testing and sticky zones); `paint_rect` is where
    // the group will be after the source leaves (painted destination and split fraction).
    let bar_height = TAB_BAR_HEIGHT.min(group_rect.height());
    let paint_bar_height = TAB_BAR_HEIGHT.min(paint_rect.height());
    let bar_rect = Rect::from_min_size(group_rect.min, vec2(group_rect.width(), bar_height));
    // The editor's own tab strip stays hidden while it is alone (or only has hidden mates),
    // but dropping a panel as a tab makes that strip appear and pushes the content down.
    let drop_reveals_bar = !has_bar
        && tabs.children.iter().all(|&child| {
            !tree.is_visible_in_layout(child) || tree.tiles.get_pane(&child) == Some(&Pane::Editor)
        })
        && tree.tiles.get_pane(&source) != Some(&Pane::Editor);

    if has_bar && bar_rect.contains(pointer) {
        let chosen = visible
            .iter()
            .position(|(_, _, rect)| pointer.x < rect.center().x)
            .unwrap_or(visible.len());
        let index = visible
            .get(chosen)
            .map_or(tabs.children.len(), |(child_index, _, _)| *child_index);
        let boundary_x = visible.get(chosen).map_or_else(
            || {
                visible
                    .last()
                    .map_or(group_rect.left(), |(_, _, r)| r.right())
            },
            |(_, _, r)| r.left(),
        );
        let low = if chosen == 0 {
            group_rect.left()
        } else {
            visible[chosen - 1].2.center().x
        };
        let high = visible
            .get(chosen)
            .map_or(group_rect.right(), |(_, _, r)| r.center().x);
        let zone = Rect::from_min_max(
            pos2(low.min(high), bar_rect.top()),
            pos2(low.max(high), bar_rect.bottom()),
        );
        let source_width = tab_rects
            .get(&source)
            .map(|rect| rect.width())
            .or_else(|| visible.get(chosen).map(|(_, _, rect)| rect.width()))
            .unwrap_or(72.0)
            .clamp(24.0, paint_rect.width().max(24.0));
        let max_x = (paint_rect.right() - source_width).max(paint_rect.left());
        let slot = Rect::from_min_size(
            pos2(boundary_x.clamp(paint_rect.left(), max_x), paint_rect.top()),
            vec2(source_width, paint_bar_height),
        );
        return Some(DropPreview {
            kind: DropKind::Tab,
            target,
            index,
            rect: slot,
            zone,
            tab_slot: true,
            fraction: 0.0,
        });
    }

    let content = if has_bar {
        Rect::from_min_max(
            pos2(group_rect.left(), group_rect.top() + bar_height),
            group_rect.max,
        )
    } else {
        group_rect
    };
    if content.width() <= 0.0 || content.height() <= 0.0 || !content.contains(pointer) {
        return None;
    }
    let paint_content = if has_bar {
        Rect::from_min_max(
            pos2(paint_rect.left(), paint_rect.top() + paint_bar_height),
            paint_rect.max,
        )
    } else {
        paint_rect
    };
    let width = content.width();
    let height = content.height();
    let left_cut = content.left() + width * EDGE_FRACTION;
    let right_cut = content.right() - width * EDGE_FRACTION;
    let top_cut = content.top() + height * EDGE_FRACTION;
    let bottom_cut = content.bottom() - height * EDGE_FRACTION;
    let (kind, zone) = if pointer.y < top_cut {
        (
            DropKind::Up,
            Rect::from_min_max(content.min, pos2(content.right(), top_cut)),
        )
    } else if pointer.y > bottom_cut {
        (
            DropKind::Down,
            Rect::from_min_max(pos2(content.left(), bottom_cut), content.max),
        )
    } else if pointer.x < left_cut {
        (
            DropKind::Left,
            Rect::from_min_max(pos2(content.left(), top_cut), pos2(left_cut, bottom_cut)),
        )
    } else if pointer.x > right_cut {
        (
            DropKind::Right,
            Rect::from_min_max(pos2(right_cut, top_cut), pos2(content.right(), bottom_cut)),
        )
    } else {
        (
            DropKind::Tab,
            Rect::from_min_max(pos2(left_cut, top_cut), pos2(right_cut, bottom_cut)),
        )
    };
    let horizontal = matches!(kind, DropKind::Left | DropKind::Right);
    let (rect, fraction) = if kind.is_split() {
        // The split wrapper replaces the target inside its parent (which may itself have
        // collapsed to the target's new rect), so the final shares are relative to paint_rect.
        let extent = if horizontal {
            paint_rect.width()
        } else {
            paint_rect.height()
        };
        let usable = (extent - SPLIT_GAP).max(1.0);
        let source_min = min_extent(tree, source, horizontal);
        let target_min = min_extent(tree, target, horizontal);
        let fraction = if source_min + target_min <= usable {
            let low = (source_min / usable).clamp(0.05, 0.95);
            let high = (1.0 - target_min / usable).clamp(low, 1.0);
            0.5_f32.clamp(low, high)
        } else {
            (source_min / (source_min + target_min).max(1.0)).clamp(0.15, 0.85)
        };
        let source_extent = usable * fraction;
        let rect = match kind {
            DropKind::Left => {
                Rect::from_min_size(paint_rect.min, vec2(source_extent, paint_rect.height()))
            }
            DropKind::Right => Rect::from_min_max(
                pos2(paint_rect.right() - source_extent, paint_rect.min.y),
                paint_rect.max,
            ),
            DropKind::Up => {
                Rect::from_min_size(paint_rect.min, vec2(paint_rect.width(), source_extent))
            }
            DropKind::Down => Rect::from_min_max(
                pos2(paint_rect.min.x, paint_rect.bottom() - source_extent),
                paint_rect.max,
            ),
            DropKind::Tab => unreachable!(),
        };
        (rect, fraction)
    } else {
        let mut tab_content = paint_content;
        if drop_reveals_bar && tab_content.height() > paint_bar_height + 1.0 {
            tab_content.min.y += paint_bar_height;
        }
        (tab_content, 0.0)
    };
    let index = if kind == DropKind::Tab && tree.tiles.parent_of(source) == Some(target) {
        tabs.children
            .iter()
            .position(|&child| child == source)
            .unwrap_or(tabs.children.len())
    } else {
        tabs.children.len()
    };
    Some(DropPreview {
        kind,
        target,
        index,
        rect,
        zone,
        tab_slot: false,
        fraction,
    })
}

fn preview_still_valid(
    tree: &Tree<Pane>,
    tab_rects: &HashMap<TileId, Rect>,
    source: TileId,
    preview: DropPreview,
) -> bool {
    let Some(Tile::Container(Container::Tabs(tabs))) = tree.tiles.get(preview.target) else {
        return false;
    };
    if source_is_only_visible_tab(tree, tabs, source, preview.target) {
        return false;
    }
    if preview.kind == DropKind::Tab && preview.tab_slot {
        preview.index <= tabs.children.len() && !visible_tabs(tree, tabs, tab_rects).is_empty()
    } else {
        tree.tiles.rect(preview.target).is_some()
    }
}

/// Chooses the drop preview for `pointer`, keeping the previous one while the pointer stays in its
/// slightly expanded zone so boundaries do not flicker.
pub(super) fn preview_for(
    tree: &Tree<Pane>,
    tab_rects: &HashMap<TileId, Rect>,
    source: TileId,
    pointer: Pos2,
    last: Option<DropPreview>,
) -> Option<DropPreview> {
    let root_rect = tree.root().and_then(|root| tree.tiles.rect(root))?;
    if !root_rect.contains(pointer) {
        return None;
    }
    if let Some(last) = last {
        let inside_same_group = tree
            .tiles
            .rect(last.target)
            .is_some_and(|rect| rect.contains(pointer));
        if inside_same_group
            && last.zone.expand(STICKY_MARGIN).contains(pointer)
            && preview_still_valid(tree, tab_rects, source, last)
        {
            return Some(last);
        }
    }
    let mut target: Option<(TileId, Rect)> = None;
    for (id, rect) in tab_groups(tree) {
        if !rect.contains(pointer) {
            continue;
        }
        if target.is_none_or(|(_, best)| rect.area() < best.area()) {
            target = Some((id, rect));
        }
    }
    let (target, group_rect) = target?;
    let Some(Tile::Container(Container::Tabs(tabs))) = tree.tiles.get(target) else {
        return None;
    };
    if source_is_only_visible_tab(tree, tabs, source, target) {
        return None;
    }
    let paint_rect = target_rect_after_removal(tree, source, target).unwrap_or(group_rect);
    let rects = GroupRects {
        hit: group_rect,
        paint: paint_rect,
    };
    preview_of_group(tree, target, rects, tabs, tab_rects, source, pointer)
}

/// Detaches `tile` from its parent container without removing it from the tile arena.
fn detach_tile(tree: &mut Tree<Pane>, tile: TileId) -> bool {
    let Some(parent) = tree.tiles.parent_of(tile) else {
        return false;
    };
    let Some(Tile::Container(container)) = tree.tiles.get(parent) else {
        return false;
    };
    let fallback_active = match container {
        Container::Tabs(tabs) => {
            if tabs.active != Some(tile) {
                None
            } else {
                let remaining: Vec<TileId> = tabs
                    .children
                    .iter()
                    .copied()
                    .filter(|&child| child != tile)
                    .collect();
                remaining
                    .iter()
                    .copied()
                    .find(|&child| tree.tiles.is_visible_in_layout(child))
                    .or_else(|| remaining.first().copied())
            }
        }
        Container::Grid(_) => return false,
        Container::Linear(_) => None,
    };
    let Some(Tile::Container(container)) = tree.tiles.get_mut(parent) else {
        return false;
    };
    if container.remove_child(tile).is_none() {
        return false;
    }
    if let Container::Tabs(tabs) = container
        && tabs.active == Some(tile)
    {
        tabs.active = fallback_active;
    }
    true
}

fn split_source_into_group(
    tree: &mut Tree<Pane>,
    source: TileId,
    target: TileId,
    kind: DropKind,
    fraction: f32,
) -> bool {
    let Some(Tile::Container(Container::Tabs(tabs))) = tree.tiles.get(target) else {
        return false;
    };
    if source_is_only_visible_tab(tree, tabs, source, target) {
        return false;
    }
    let parent = tree.tiles.parent_of(target);
    if parent.is_none() && tree.root() != Some(target) {
        return false;
    }
    if !detach_tile(tree, source) {
        return false;
    }
    let Some(Tile::Container(Container::Tabs(_))) = tree.tiles.get(target) else {
        return false;
    };
    let dir = match kind {
        DropKind::Left | DropKind::Right => egui_tiles::LinearDir::Horizontal,
        DropKind::Up | DropKind::Down => egui_tiles::LinearDir::Vertical,
        DropKind::Tab => return false,
    };
    let children = match kind {
        DropKind::Left | DropKind::Up => vec![source, target],
        DropKind::Right | DropKind::Down => vec![target, source],
        DropKind::Tab => unreachable!(),
    };
    let wrapper = tree.tiles.insert_horizontal_tile(Vec::new());
    let Some(Tile::Container(Container::Linear(linear))) = tree.tiles.get_mut(wrapper) else {
        return false;
    };
    linear.dir = dir;
    linear.children = children;
    let source_share = fraction.clamp(0.05, 0.95);
    linear.shares.set_share(source, source_share);
    linear.shares.set_share(target, 1.0 - source_share);

    let Some(parent) = parent else {
        tree.root = Some(wrapper);
        return true;
    };
    let old_share = match tree.tiles.get(parent) {
        Some(Tile::Container(Container::Linear(linear))) => Some(linear.shares[target]),
        _ => None,
    };
    match tree.tiles.get_mut(parent) {
        Some(Tile::Container(container)) => {
            if container.replace_child(target, wrapper).is_none() {
                false
            } else {
                if let (Container::Linear(linear), Some(share)) = (container, old_share) {
                    linear.shares.set_share(wrapper, share);
                }
                true
            }
        }
        _ => false,
    }
}

/// Applies the previewed drop to the tree. Returns `true` when the layout changed (or the tab was
/// activated); callers simplify/gc afterwards.
pub(super) fn apply_drop(tree: &mut Tree<Pane>, source: TileId, preview: DropPreview) -> bool {
    if !matches!(tree.tiles.get(source), Some(Tile::Pane(_))) {
        return false;
    }
    let Some(Tile::Container(Container::Tabs(tabs))) = tree.tiles.get(preview.target) else {
        return false;
    };
    if source_is_only_visible_tab(tree, tabs, source, preview.target)
        && preview.kind != DropKind::Tab
    {
        return false;
    }
    match preview.kind {
        DropKind::Tab => {
            let index = preview.index.min(tabs.children.len());
            // egui_tiles activates the source even on a drop into its original slot.
            // Avoid changing the active tab and adding a phantom undo step in that case.
            if tabs
                .children
                .iter()
                .position(|&id| id == source)
                .is_some_and(|from| index == from || index == from + 1)
            {
                return false;
            }
            tree.move_tile_to_container(source, preview.target, index, false);
            true
        }
        DropKind::Left | DropKind::Right | DropKind::Up | DropKind::Down => {
            split_source_into_group(tree, source, preview.target, preview.kind, preview.fraction)
        }
    }
}

fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

fn ghost_size(source_size: Vec2) -> Vec2 {
    let width = source_size.x.max(1.0);
    let height = source_size.y.max(1.0);
    let scale = (GHOST_MAX.x / width).min(GHOST_MAX.y / height).min(1.0);
    vec2(
        (width * scale).clamp(GHOST_MIN.x, GHOST_MAX.x),
        (height * scale).clamp(GHOST_MIN.y, GHOST_MAX.y),
    )
}

/// Paints the drop preview and the panel ghost following the pointer on a foreground layer.
pub(super) fn paint_drag(
    ui: &Ui,
    tree: &Tiles<Pane>,
    look: Look,
    source: TileId,
    title: &str,
    pointer: Pos2,
    preview: Option<DropPreview>,
) {
    let p = palette(ui);
    let dark = ui.visuals().dark_mode;
    let accent = look.accent(dark).unwrap_or(p.blue);
    let screen = ui.ctx().content_rect();
    let painter = ui.ctx().layer_painter(LayerId::new(
        Order::Foreground,
        egui::Id::unique("clpsim_panel_drag_overlay"),
    ));

    if let Some(preview) = preview {
        let only_center = preview.kind == DropKind::Tab && !preview.tab_slot;
        let fill_alpha = if only_center { 38 } else { 58 };
        painter.rect_filled(preview.rect, 4.0, with_alpha(accent, fill_alpha));
        painter.rect_stroke(
            preview.rect,
            4.0,
            Stroke::new(2.5, accent),
            StrokeKind::Inside,
        );
        let label = if only_center {
            "Aba"
        } else {
            preview.kind.label()
        };
        let compact =
            preview.kind == DropKind::Tab && preview.tab_slot && preview.rect.width() < 54.0;
        if !compact {
            painter.text(
                preview.rect.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::new(13.5, FontFamily::Name("heading".into())),
                accent,
            );
        }
    }

    let source_size = tree
        .rect(source)
        .map_or(vec2(220.0, 150.0), |rect| rect.size());
    let size = ghost_size(source_size);
    let mut rect = Rect::from_min_size(pointer + GHOST_OFFSET, size);
    let margin = 8.0;
    let dx = if rect.right() > screen.right() - margin {
        screen.right() - margin - rect.right()
    } else if rect.left() < screen.left() + margin {
        screen.left() + margin - rect.left()
    } else {
        0.0
    };
    let dy = if rect.bottom() > screen.bottom() - margin {
        screen.bottom() - margin - rect.bottom()
    } else if rect.top() < screen.top() + margin {
        screen.top() + margin - rect.top()
    } else {
        0.0
    };
    rect = rect.translate(vec2(dx, dy));

    painter.rect_filled(
        rect.translate(vec2(4.0, 5.0)),
        9.0,
        with_alpha(Color32::BLACK, if dark { 90 } else { 38 }),
    );
    painter.rect_filled(
        rect,
        9.0,
        with_alpha(p.surface, if dark { 238 } else { 246 }),
    );
    painter.rect_stroke(rect, 9.0, Stroke::new(1.8, accent), StrokeKind::Inside);
    let header_height = TAB_BAR_HEIGHT.min(rect.height());
    let header = Rect::from_min_size(rect.min, vec2(rect.width(), header_height));
    painter.rect_filled(
        header,
        9.0,
        with_alpha(p.pale, if dark { 220 } else { 235 }),
    );
    painter.hline(
        rect.x_range(),
        header.bottom(),
        Stroke::new(1.0, with_alpha(p.line, 180)),
    );
    painter.text(
        pos2(rect.left() + 12.0, header.center().y),
        Align2::LEFT_CENTER,
        title,
        FontId::new(13.0, FontFamily::Name("heading".into())),
        accent,
    );
    if rect.height() > header_height + 18.0 {
        let body = Rect::from_min_max(
            pos2(rect.left() + 12.0, header.bottom() + 10.0),
            pos2(rect.right() - 12.0, rect.bottom() - 12.0),
        );
        painter.rect_stroke(
            body,
            4.0,
            Stroke::new(1.0, with_alpha(p.line, 150)),
            StrokeKind::Inside,
        );
    }
}

struct Splitter {
    parent: TileId,
    dir: egui_tiles::LinearDir,
    visible: Vec<TileId>,
    boundary: usize,
    line_rect: Rect,
    parent_rect: Rect,
    line_pos: f32,
}

fn splitters(tree: &Tree<Pane>) -> Vec<Splitter> {
    let mut found = Vec::new();
    for (&parent_id, tile) in tree.tiles.iter() {
        let Tile::Container(Container::Linear(linear)) = tile else {
            continue;
        };
        let Some(parent_rect) = tree.tiles.rect(parent_id) else {
            continue;
        };
        let visible: Vec<TileId> = linear
            .children
            .iter()
            .copied()
            .filter(|&child| tree.is_visible_in_layout(child))
            .collect();
        for boundary in 1..visible.len() {
            let (Some(first), Some(second)) = (
                tree.tiles.rect(visible[boundary - 1]),
                tree.tiles.rect(visible[boundary]),
            ) else {
                continue;
            };
            let (line_rect, line_pos) = match linear.dir {
                egui_tiles::LinearDir::Horizontal => {
                    let x = egui::lerp(first.right()..=second.left(), 0.5);
                    (
                        Rect::from_center_size(
                            pos2(x, parent_rect.center().y),
                            vec2(SPLITTER_GRAB, parent_rect.height()),
                        ),
                        x,
                    )
                }
                egui_tiles::LinearDir::Vertical => {
                    let y = egui::lerp(first.bottom()..=second.top(), 0.5);
                    (
                        Rect::from_center_size(
                            pos2(parent_rect.center().x, y),
                            vec2(parent_rect.width(), SPLITTER_GRAB),
                        ),
                        y,
                    )
                }
            };
            found.push(Splitter {
                parent: parent_id,
                dir: linear.dir,
                visible: visible.clone(),
                boundary,
                line_rect,
                parent_rect,
                line_pos,
            });
        }
    }
    found
}

fn resize_shares(tree: &mut Tree<Pane>, splitter: &Splitter, pointer_pos: f32) {
    let horizontal = splitter.dir == egui_tiles::LinearDir::Horizontal;
    let extent = if horizontal {
        splitter.parent_rect.width()
    } else {
        splitter.parent_rect.height()
    };
    let gaps = SPLIT_GAP * splitter.visible.len().saturating_sub(1) as f32;
    let available = (extent - gaps).max(1.0);
    let mins: Vec<f32> = splitter
        .visible
        .iter()
        .map(|&child| min_extent(tree, child, horizontal))
        .collect();
    let Some(Tile::Container(Container::Linear(linear))) = tree.tiles.get_mut(splitter.parent)
    else {
        return;
    };
    let total_share: f32 = splitter
        .visible
        .iter()
        .map(|child| linear.shares[*child].max(0.0))
        .sum();
    if total_share <= 0.0 || !total_share.is_finite() {
        return;
    }
    let shares_per_px = total_share / available;
    let delta = pointer_pos - splitter.line_pos;
    if delta > 0.0 {
        let mut remaining = delta * shares_per_px;
        let left = splitter.visible[splitter.boundary - 1];
        let mut lost = 0.0;
        for (offset, &child) in splitter.visible[splitter.boundary..].iter().enumerate() {
            if remaining <= 0.0 {
                break;
            }
            let share = linear.shares[child].max(0.0);
            let min_share = mins[splitter.boundary + offset] * shares_per_px;
            let spare = (share - min_share).max(0.0);
            let take = spare.min(remaining);
            if take > 0.0 {
                linear.shares.set_share(child, share - take);
                lost += take;
                remaining -= take;
            }
        }
        if lost > 0.0 {
            linear
                .shares
                .set_share(left, linear.shares[left].max(0.0) + lost);
        }
    } else if delta < 0.0 {
        let mut remaining = -delta * shares_per_px;
        let right = splitter.visible[splitter.boundary];
        let mut lost = 0.0;
        for i in (0..splitter.boundary).rev() {
            if remaining <= 0.0 {
                break;
            }
            let child = splitter.visible[i];
            let share = linear.shares[child].max(0.0);
            let min_share = mins[i] * shares_per_px;
            let spare = (share - min_share).max(0.0);
            let take = spare.min(remaining);
            if take > 0.0 {
                linear.shares.set_share(child, share - take);
                lost += take;
                remaining -= take;
            }
        }
        if lost > 0.0 {
            linear
                .shares
                .set_share(right, linear.shares[right].max(0.0) + lost);
        }
    }
}

struct ShareFix {
    parent: TileId,
    visible: Vec<TileId>,
    desired: Vec<f32>,
    mins: Vec<f32>,
    available: f32,
}

/// If a resized container (or the window) squeezed a child below its minimum, redistributes that
/// container's shares so every visible child gets its minimum when the available space allows;
/// otherwise distributes space proportionally to the minimums so no panel becomes zero-sized.
fn normalize_min_sizes(tree: &mut Tree<Pane>) {
    let mut fixes = Vec::new();
    for (&parent, tile) in tree.tiles.iter() {
        let Tile::Container(Container::Linear(linear)) = tile else {
            continue;
        };
        let Some(parent_rect) = tree.tiles.rect(parent) else {
            continue;
        };
        let visible: Vec<TileId> = linear
            .children
            .iter()
            .copied()
            .filter(|&child| tree.is_visible_in_layout(child))
            .collect();
        if visible.len() < 2 {
            continue;
        }
        let horizontal = linear.dir == egui_tiles::LinearDir::Horizontal;
        let extent = if horizontal {
            parent_rect.width()
        } else {
            parent_rect.height()
        };
        let gaps = SPLIT_GAP * visible.len().saturating_sub(1) as f32;
        let available = (extent - gaps).max(0.0);
        let mut desired = Vec::with_capacity(visible.len());
        let mut mins = Vec::with_capacity(visible.len());
        for &child in &visible {
            let Some(rect) = tree.tiles.rect(child) else {
                desired.clear();
                break;
            };
            desired.push(if horizontal {
                rect.width()
            } else {
                rect.height()
            });
            mins.push(min_extent(tree, child, horizontal));
        }
        if desired.len() != visible.len() {
            continue;
        }
        if desired
            .iter()
            .zip(&mins)
            .any(|(size, min)| *size + 0.5 < *min)
        {
            fixes.push(ShareFix {
                parent,
                visible,
                desired,
                mins,
                available,
            });
        }
    }
    for fix in fixes {
        let total_min: f32 = fix.mins.iter().sum();
        let new_sizes = if total_min <= fix.available && total_min > 0.0 {
            let mut next = fix.desired.clone();
            for (size, min) in next.iter_mut().zip(&fix.mins) {
                if *size < *min {
                    *size = *min;
                }
            }
            let sum: f32 = next.iter().sum();
            if sum > fix.available + 0.01 {
                let excess: f32 = next
                    .iter()
                    .zip(&fix.mins)
                    .map(|(size, min)| (size - min).max(0.0))
                    .sum();
                let need = sum - fix.available;
                if excess > 0.0 {
                    for (size, min) in next.iter_mut().zip(&fix.mins) {
                        let extra = (*size - *min).max(0.0);
                        *size -= extra * need / excess;
                    }
                }
            } else if sum < fix.available - 0.01 {
                let current: f32 = fix.desired.iter().map(|size| size.max(0.0)).sum();
                if current > 0.0 {
                    let extra = fix.available - sum;
                    for (size, old) in next.iter_mut().zip(&fix.desired) {
                        *size += old.max(0.0) / current * extra;
                    }
                }
            }
            next
        } else if total_min > 0.0 {
            fix.mins
                .iter()
                .map(|min| (fix.available * min / total_min).max(0.01))
                .collect()
        } else {
            fix.desired.clone()
        };
        if let Some(Tile::Container(Container::Linear(linear))) = tree.tiles.get_mut(fix.parent) {
            for (&child, size) in fix.visible.iter().zip(new_sizes) {
                if size.is_finite() && size > 0.0 {
                    linear.shares.set_share(child, size);
                }
            }
        }
    }
}

impl Host<'_> {
    /// Custom splitters: a 10 px grab area, live at the pointer, and per-panel minimum extents
    /// so dragging never collapses a pane to zero width or height.
    pub(super) fn handle_splitters(&mut self, ui: &mut Ui, tree: &mut Tree<Pane>) {
        // Capture once on the first real motion. All intermediate frames are one edit.
        let cancelled = ui.input(|i| i.key_pressed(Key::Escape));
        if (cancelled || !ui.input(|i| i.pointer.primary_down()))
            && let Some(mut before) = self.app.panel_history.resizing.take()
        {
            if cancelled {
                before.restore(tree, &mut self.app.panels.minimized);
                ui.ctx().stop_dragging();
                ui.ctx().request_repaint();
                return;
            }
            self.app
                .panel_history
                .record(before, tree, &self.app.panels.minimized);
        }
        normalize_min_sizes(tree);
        if self.app.panels.drag_source.is_some() {
            return;
        }
        let p = palette(ui);
        let accent = self
            .app
            .look
            .accent(ui.visuals().dark_mode)
            .unwrap_or(p.blue);
        for splitter in splitters(tree) {
            let id = ui
                .scope_id()
                .with(("clpsim_splitter", splitter.parent, splitter.boundary));
            let response = ui.interact(splitter.line_rect, id, Sense::click_and_drag());
            if response.dragged_by(PointerButton::Primary)
                && let Some(pointer) =
                    ui.input(|i| i.pointer.interact_pos().or_else(|| i.pointer.latest_pos()))
            {
                if self.app.panel_history.resizing.is_none() {
                    self.app.panel_history.resizing = Some(LayoutStep::capture(self.app, tree));
                }
                let pos = match splitter.dir {
                    egui_tiles::LinearDir::Horizontal => pointer.x,
                    egui_tiles::LinearDir::Vertical => pointer.y,
                };
                resize_shares(tree, &splitter, pos);
            }
            let active = response.dragged() || response.hovered();
            if active {
                let horizontal = splitter.dir == egui_tiles::LinearDir::Horizontal;
                ui.ctx().set_cursor_icon(if horizontal {
                    CursorIcon::ResizeHorizontal
                } else {
                    CursorIcon::ResizeVertical
                });
                let painter = ui.painter();
                let stroke = Stroke::new(3.0, accent);
                if horizontal {
                    painter.vline(splitter.line_pos, splitter.parent_rect.y_range(), stroke);
                } else {
                    painter.hline(splitter.parent_rect.x_range(), splitter.line_pos, stroke);
                }
            }
        }
    }

    /// Processes an active tab drag after the tree was drawn: computes the preview, paints the
    /// ghost and drop area, commits the drop on release or cancels on Escape.
    pub(super) fn process_panel_drag(&mut self, ui: &mut Ui, tree: &mut Tree<Pane>) {
        let ctx = ui.ctx().clone();
        let Some(source) = self.app.panels.drag_source else {
            self.app.panels.drag_released = false;
            return;
        };
        let pointer = ctx.input(|i| i.pointer.interact_pos().or_else(|| i.pointer.latest_pos()));
        let released = self.app.panels.drag_released || ctx.input(|i| i.pointer.any_released());
        let cancelled = ctx.input(|i| i.key_pressed(Key::Escape));

        if cancelled {
            ctx.stop_dragging();
            self.app.panels.drag_source = None;
            self.app.panels.drag_released = false;
            self.app.panels.drag_preview = None;
            ctx.request_repaint();
            return;
        }
        if !matches!(tree.tiles.get(source), Some(Tile::Pane(_))) {
            self.app.panels.drag_source = None;
            self.app.panels.drag_released = false;
            self.app.panels.drag_preview = None;
            return;
        }

        if released {
            // Drop to the preview the student actually saw, never to a target computed only
            // on the release frame (a fast move + release in one frame must not teleport).
            let preview = self
                .app
                .panels
                .drag_preview
                .filter(|preview| preview_still_valid(tree, &self.tab_rects, source, *preview));
            if let Some(preview) = preview {
                let mut before = LayoutStep::capture(self.app, tree);
                if apply_drop(tree, source, preview) {
                    tree.simplify(&self.simplification_options());
                    tree.gc(self);
                    self.app
                        .panel_history
                        .record(before, tree, &self.app.panels.minimized);
                } else {
                    // A split may have detached the source before discovering an invalid parent.
                    before.restore(tree, &mut self.app.panels.minimized);
                }
            }
            self.app.panels.drag_source = None;
            self.app.panels.drag_released = false;
            self.app.panels.drag_preview = None;
            ctx.request_repaint();
            return;
        }

        let preview = pointer.and_then(|pos| {
            preview_for(
                tree,
                &self.tab_rects,
                source,
                pos,
                self.app.panels.drag_preview,
            )
        });
        self.app.panels.drag_preview = preview;
        if let Some(pointer) = pointer {
            ctx.set_cursor_icon(CursorIcon::Grabbing);
            let title = tree
                .tiles
                .get_pane(&source)
                .map(|pane| self.app.look.pane_title(*pane))
                .unwrap_or("Painel");
            paint_drag(
                ui,
                &tree.tiles,
                self.app.look,
                source,
                title,
                pointer,
                preview,
            );
        }
        ctx.request_repaint();
    }
}
