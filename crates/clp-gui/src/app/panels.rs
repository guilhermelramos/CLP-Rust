//! Dockable panels (U1): every side and bottom panel lives in one `egui_tiles` tree, so each
//! one can be hidden, minimized, dragged, reordered, tabbed or placed side by side. The layout
//! is saved with the eframe storage and restored on the next session.
//!
//! Nothing ever leaves the tree: a hidden or minimized panel is only invisible, and a layout
//! loaded from disk that does not list every panel is repaired or replaced by the default one.
use super::*;
use eframe::egui::{Modifiers, UiBuilder, WidgetText};
use egui_tiles::{
    Behavior, Container, SimplificationOptions, Tile, TileId, Tiles, Tree, UiResponse,
};
use serde::{Deserialize, Serialize};

mod drag;
mod history;
pub(super) use history::LayoutHistory;

/// Key under which the layout is stored in the eframe storage.
const LAYOUT_KEY: &str = "clpsim.panels.v1";
const LAYOUT_VERSION: u32 = 1;

/// One panel of the workbench. The editor is a panel too, but it can never be hidden.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub(super) enum Pane {
    Editor,
    Instructions,
    Diagnostics,
    CpuDiagnostics,
    CallStack,
    Plant,
    Io,
    Faults,
    Tags,
    Properties,
    Xref,
    Electrical,
    Terminals,
    Pous,
    Trend,
    Bits,
    Watch,
    Forces,
    Alarms,
    Events,
    Exercise,
}

impl Pane {
    /// Every panel that can be hidden, in the order of the menu.
    pub(super) const OPTIONAL: [Self; 20] = [
        Self::Plant,
        Self::Instructions,
        Self::Diagnostics,
        Self::CpuDiagnostics,
        Self::CallStack,
        Self::Io,
        Self::Faults,
        Self::Tags,
        Self::Properties,
        Self::Xref,
        Self::Electrical,
        Self::Terminals,
        Self::Pous,
        Self::Trend,
        Self::Bits,
        Self::Watch,
        Self::Forces,
        Self::Alarms,
        Self::Events,
        Self::Exercise,
    ];

    pub(super) const fn title(self) -> &'static str {
        match self {
            Self::Editor => "Programa",
            Self::Instructions => "Paleta de instruções",
            Self::Diagnostics => "Diagnósticos",
            Self::CpuDiagnostics => "Diagnóstico da CPU",
            Self::CallStack => "Pilha de chamadas",
            Self::Plant => "Planta",
            Self::Io => "E/S",
            Self::Faults => "Falhas",
            Self::Tags => "Tags",
            Self::Properties => "Propriedades",
            Self::Xref => "Referência cruzada",
            Self::Electrical => "Visão elétrica",
            Self::Terminals => "Bornes 24 V",
            Self::Pous => "Árvore de POUs",
            Self::Trend => "Tendências",
            Self::Bits => "Diagrama de bits",
            Self::Watch => "Observação e força",
            Self::Forces => "Tabela de forçamentos",
            Self::Alarms => "Alarmes",
            Self::Events => "Eventos",
            Self::Exercise => "Exercício",
        }
    }

    /// Digit of the `Ctrl+1..9` shortcut that toggles the panel.
    pub(super) const fn digit(self) -> Option<u8> {
        match self {
            Self::Plant => Some(1),
            Self::Instructions => Some(2),
            Self::Diagnostics => Some(8),
            Self::Tags => Some(3),
            Self::Properties => Some(4),
            Self::Watch => Some(5),
            Self::Trend => Some(6),
            Self::Bits => Some(7),
            Self::Events => Some(9),
            _ => None,
        }
    }

    /// Panels of the bottom monitor, which share the play-back controls.
    const fn is_monitor(self) -> bool {
        matches!(
            self,
            Self::Trend
                | Self::Bits
                | Self::Watch
                | Self::Forces
                | Self::Alarms
                | Self::Events
                | Self::Exercise
        )
    }
}

const DIGIT_KEYS: [(u8, Key); 9] = [
    (1, Key::Num1),
    (2, Key::Num2),
    (3, Key::Num3),
    (4, Key::Num4),
    (5, Key::Num5),
    (6, Key::Num6),
    (7, Key::Num7),
    (8, Key::Num8),
    (9, Key::Num9),
];

/// A change to the layout. Requests made while the tree is being drawn wait for the frame end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Request {
    Reveal(Pane),
    Hide(Pane),
    Minimize(Pane),
    Restore,
}

#[derive(Serialize, Deserialize)]
struct SavedLayout {
    version: u32,
    tree: Tree<Pane>,
    minimized: Vec<Pane>,
}

pub(super) struct PanelLayout {
    hovered_tab: Option<Pane>,
    /// `None` only while the tree is drawn, because the host borrows the whole workbench.
    tree: Option<Tree<Pane>>,
    minimized: BTreeSet<Pane>,
    pending: Vec<Request>,
    /// `(pane, visible, active)` taken just before the tree is lent to the host, so the
    /// editor can still ask which panels are on screen while it draws.
    frame_state: Vec<(Pane, bool, bool)>,
    /// Pane tile being dragged by its tab, if any.
    drag_source: Option<TileId>,
    /// Pointer was released this frame; the drag is committed after the tree is drawn.
    drag_released: bool,
    /// Current destination of the active drag, kept between frames for hysteresis.
    drag_preview: Option<drag::DropPreview>,
    /// Visible tab rectangles from the last drawn frame (used by the drop map and tests).
    tab_rects: std::collections::HashMap<TileId, Rect>,
}

impl Default for PanelLayout {
    fn default() -> Self {
        Self {
            tree: Some(default_tree()),
            minimized: BTreeSet::new(),
            pending: Vec::new(),
            frame_state: Vec::new(),
            hovered_tab: None,
            drag_source: None,
            drag_released: false,
            drag_preview: None,
            tab_rects: std::collections::HashMap::new(),
        }
    }
}

/// The classic arrangement: editor on the left, process panels on the right, monitor below.
fn default_tree() -> Tree<Pane> {
    let mut tiles = Tiles::default();
    let editor = tiles.insert_pane(Pane::Editor);
    let palette = tiles.insert_pane(Pane::Instructions);
    let workspace = tiles.insert_vertical_tile(vec![palette, editor]);
    set_shares(&mut tiles, workspace, &[(palette, 0.16), (editor, 0.84)]);
    let side: Vec<TileId> = [
        Pane::Plant,
        Pane::Io,
        Pane::Faults,
        Pane::Tags,
        Pane::Properties,
        Pane::Xref,
        Pane::Electrical,
        Pane::Terminals,
        Pane::Pous,
    ]
    .into_iter()
    .map(|pane| {
        let id = tiles.insert_pane(pane);
        // The cross reference and the electrical view start hidden; it is one click away in the panels menu.
        tiles.set_visible(
            id,
            !matches!(
                pane,
                Pane::Xref | Pane::Electrical | Pane::Terminals | Pane::Pous
            ),
        );
        id
    })
    .collect();
    let side = tiles.insert_tab_tile(side);
    let bottom: Vec<TileId> = [
        Pane::Trend,
        Pane::Diagnostics,
        Pane::Bits,
        Pane::Watch,
        Pane::Forces,
        Pane::Alarms,
        Pane::Events,
        Pane::Exercise,
        Pane::CpuDiagnostics,
        Pane::CallStack,
    ]
    .into_iter()
    .map(|pane| {
        let id = tiles.insert_pane(pane);
        tiles.set_visible(
            id,
            !matches!(
                pane,
                Pane::Diagnostics | Pane::CpuDiagnostics | Pane::Alarms | Pane::CallStack
            ),
        );
        id
    })
    .collect();
    let bottom = tiles.insert_tab_tile(bottom);
    let top = tiles.insert_horizontal_tile(vec![workspace, side]);
    let root = tiles.insert_vertical_tile(vec![top, bottom]);
    set_shares(&mut tiles, top, &[(workspace, 0.68), (side, 0.32)]);
    set_shares(&mut tiles, root, &[(top, 0.74), (bottom, 0.26)]);
    // Build the same tab containers the first frame would add. Restoring an already
    // standard layout must not register as an edit just because the wrappers differ.
    let mut tree = Tree::new(egui::Id::NULL.with("clpsim_panels"), root, tiles);
    tree.simplify(&layout_options());
    tree
}

fn layout_options() -> SimplificationOptions {
    SimplificationOptions {
        // Even a pane split out on its own keeps its title, close, minimize and drag handle.
        prune_single_child_tabs: false,
        all_panes_must_have_tabs: true,
        ..SimplificationOptions::default()
    }
}

fn set_shares(tiles: &mut Tiles<Pane>, container: TileId, shares: &[(TileId, f32)]) {
    if let Some(Tile::Container(Container::Linear(linear))) = tiles.get_mut(container) {
        for (id, share) in shares {
            linear.shares.set_share(*id, *share);
        }
    }
}

/// Every panel reachable from the root, once per occurrence.
fn reachable_panes(tree: &Tree<Pane>) -> Vec<(TileId, Pane)> {
    let mut found = Vec::new();
    let mut stack: Vec<TileId> = tree.root().into_iter().collect();
    let mut seen = std::collections::HashSet::new();
    while let Some(id) = stack.pop() {
        if !seen.insert(id) {
            continue;
        }
        match tree.tiles.get(id) {
            Some(Tile::Pane(pane)) => found.push((id, *pane)),
            Some(Tile::Container(container)) => stack.extend(container.children().copied()),
            None => {}
        }
    }
    found
}

/// Makes a loaded tree safe to draw: every panel exactly once and a visible editor.
/// Panels that a newer or older version did not know are added hidden. Returns `false` when
/// the tree cannot be trusted, and the caller falls back to the default layout.
fn repair(tree: &mut Tree<Pane>) -> bool {
    let found = reachable_panes(tree);
    let mut count: BTreeMap<Pane, usize> = BTreeMap::new();
    for (_, pane) in &found {
        *count.entry(*pane).or_default() += 1;
    }
    if count.values().any(|n| *n > 1) || count.get(&Pane::Editor).copied() != Some(1) {
        return false;
    }
    if tree.tiles.len() != tree.tiles.tile_ids().count() {
        return false;
    }
    if let Some((id, _)) = found.iter().find(|(_, pane)| *pane == Pane::Editor)
        && !tree.is_visible(*id)
    {
        return false;
    }
    let missing: Vec<Pane> = Pane::OPTIONAL
        .into_iter()
        .filter(|pane| !count.contains_key(pane))
        .collect();
    if missing.is_empty() {
        return true;
    }
    let Some(root) = tree.root() else {
        return false;
    };
    let ids: Vec<TileId> = missing
        .into_iter()
        .map(|pane| {
            let id = tree.tiles.insert_pane(pane);
            tree.tiles.set_visible(id, false);
            id
        })
        .collect();
    let tabs = tree.tiles.insert_tab_tile(ids);
    if let Some(Tile::Container(Container::Linear(linear))) = tree.tiles.get_mut(root) {
        linear.add_child(tabs);
    } else {
        // An older layout can have all its panes in a single tab group.
        tree.root = Some(tree.tiles.insert_vertical_tile(vec![root, tabs]));
    }
    true
}

/// Makes `id` the shown tab of every tab container above it.
fn activate(tree: &mut Tree<Pane>, id: TileId) {
    let mut child = id;
    while let Some(parent) = tree.tiles.parent_of(child) {
        if let Some(Tile::Container(Container::Tabs(tabs))) = tree.tiles.get_mut(parent) {
            tabs.set_active(child);
        }
        child = parent;
    }
}

impl PanelLayout {
    fn apply(&mut self, request: Request) {
        let Some(tree) = self.tree.as_mut() else {
            self.pending.push(request);
            return;
        };
        match request {
            Request::Restore => {
                *tree = default_tree();
                self.minimized.clear();
            }
            Request::Reveal(pane) => {
                if let Some(id) = tree.tiles.find_pane(&pane) {
                    tree.set_visible(id, true);
                    activate(tree, id);
                }
                self.minimized.remove(&pane);
            }
            Request::Hide(pane) | Request::Minimize(pane) => {
                if pane == Pane::Editor {
                    return;
                }
                if let Some(id) = tree.tiles.find_pane(&pane) {
                    tree.set_visible(id, false);
                }
                if matches!(request, Request::Minimize(_)) {
                    self.minimized.insert(pane);
                } else {
                    self.minimized.remove(&pane);
                }
            }
        }
    }

    fn drain(&mut self) {
        for request in std::mem::take(&mut self.pending) {
            self.apply(request);
        }
    }

    fn is_visible(&self, pane: Pane) -> bool {
        match self.tree.as_ref() {
            Some(tree) => tree
                .tiles
                .find_pane(&pane)
                .is_some_and(|id| tree.is_visible(id)),
            None => self.drawn_state(pane).is_some_and(|(visible, _)| visible),
        }
    }

    /// Visible and the tab that is shown, in every tab container above it.
    fn is_active(&self, pane: Pane) -> bool {
        match self.tree.as_ref() {
            Some(tree) => Self::tree_is_active(tree, pane),
            None => self.drawn_state(pane).is_some_and(|(_, active)| active),
        }
    }

    fn drawn_state(&self, pane: Pane) -> Option<(bool, bool)> {
        self.frame_state
            .iter()
            .find(|(p, _, _)| *p == pane)
            .map(|(_, visible, active)| (*visible, *active))
    }

    fn tree_is_active(tree: &Tree<Pane>, pane: Pane) -> bool {
        let Some(id) = tree.tiles.find_pane(&pane) else {
            return false;
        };
        if !tree.is_visible(id) {
            return false;
        }
        let mut child = id;
        while let Some(parent) = tree.tiles.parent_of(child) {
            if let Some(Tile::Container(Container::Tabs(tabs))) = tree.tiles.get(parent)
                && !tabs.is_active(child)
            {
                return false;
            }
            child = parent;
        }
        true
    }

    fn remember_frame_state(&mut self) {
        let Some(tree) = self.tree.as_ref() else {
            return;
        };
        self.frame_state = reachable_panes(tree)
            .into_iter()
            .map(|(id, pane)| (pane, tree.is_visible(id), Self::tree_is_active(tree, pane)))
            .collect();
    }
}

impl Workbench {
    /// Shows `pane`: unhides or restores it and brings its tab to the front.
    pub(super) fn reveal(&mut self, pane: Pane) {
        self.panels.apply(Request::Reveal(pane));
    }

    /// Like [`Self::reveal`], but only when the user has not hidden or minimized the panel.
    pub(super) fn focus(&mut self, pane: Pane) {
        if self.panels.is_visible(pane) {
            self.reveal(pane);
        }
    }

    pub(super) fn hide_panel(&mut self, pane: Pane) {
        self.change_layout(Request::Hide(pane));
    }

    #[cfg(test)]
    pub(super) fn minimize_panel(&mut self, pane: Pane) {
        self.change_layout(Request::Minimize(pane));
    }

    /// Opening a closed panel changes the layout, selecting a visible tab is navigation.
    pub(super) fn show_panel(&mut self, pane: Pane) {
        if self.panels.is_visible(pane) {
            self.reveal(pane);
        } else {
            self.change_layout(Request::Reveal(pane));
        }
    }

    /// Hides the panel when it is on screen, shows it otherwise.
    pub(super) fn toggle_panel(&mut self, pane: Pane) {
        if self.panels.is_active(pane) {
            self.hide_panel(pane);
        } else {
            self.show_panel(pane);
        }
    }

    pub(super) fn restore_default_layout(&mut self) {
        self.change_layout(Request::Restore);
    }

    #[cfg(test)]
    pub(super) fn is_pane_visible(&self, pane: Pane) -> bool {
        self.panels.is_visible(pane)
    }

    pub(super) fn is_pane_active(&self, pane: Pane) -> bool {
        self.panels.is_active(pane)
    }

    /// Reads the layout saved by a previous session. A missing or damaged entry keeps the
    /// default layout, so an old or foreign storage never prevents the app from opening.
    pub fn restore_layout(&mut self, storage: Option<&dyn eframe::Storage>) {
        self.restore_experience(storage);
        // Native sessions already read the theme from the configuration directory.
        if !self.uses_native_settings()
            && let Some(theme) = storage
                .and_then(|s| s.get_string(THEME_KEY))
                .and_then(|tag| platform::parse_theme(&tag))
        {
            self.theme = theme;
        }
        let Some(text) = storage.and_then(|s| s.get_string(LAYOUT_KEY)) else {
            return;
        };
        self.load_layout(&text);
    }

    fn load_layout(&mut self, text: &str) {
        let Ok(mut saved) = ron::from_str::<SavedLayout>(text) else {
            return;
        };
        if saved.version != LAYOUT_VERSION || !repair(&mut saved.tree) {
            return;
        }
        let minimized = saved
            .minimized
            .into_iter()
            .filter(|pane| {
                *pane != Pane::Editor
                    && saved
                        .tree
                        .tiles
                        .find_pane(pane)
                        .is_some_and(|id| !saved.tree.is_visible(id))
            })
            .collect();
        self.panel_history = LayoutHistory::default();
        self.panels = PanelLayout {
            tree: Some(saved.tree),
            minimized,
            pending: Vec::new(),
            frame_state: Vec::new(),
            hovered_tab: None,
            drag_source: None,
            drag_released: false,
            drag_preview: None,
            tab_rects: std::collections::HashMap::new(),
        };
    }

    fn layout_text(&self) -> Option<String> {
        let tree = self.panels.tree.as_ref()?;
        let saved = SavedLayout {
            version: LAYOUT_VERSION,
            tree: tree.clone(),
            minimized: self.panels.minimized.iter().copied().collect(),
        };
        ron::to_string(&saved).ok()
    }

    pub(super) fn save_layout(&self, storage: &mut dyn eframe::Storage) {
        if let Some(text) = self.layout_text() {
            storage.set_string(LAYOUT_KEY, text);
        }
    }

    /// File where the native build keeps the layout, next to the other settings.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn layout_path() -> Option<PathBuf> {
        platform::config_dir().map(|dir| dir.join("layout.ron"))
    }

    /// F1 on a tab opens its card. Ctrl+1..9 toggle the main panels.
    pub(super) fn panel_shortcuts(&mut self, ctx: &egui::Context) -> bool {
        if let Some(id) = self
            .panels
            .hovered_tab
            .and_then(cards_view::feature_for_pane)
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F1))
        {
            return self.open_feature_card(id, ctx.input(|i| i.time));
        }
        for (digit, key) in DIGIT_KEYS {
            if !ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, key)) {
                continue;
            }
            if let Some(pane) = Pane::OPTIONAL
                .into_iter()
                .find(|p| p.digit() == Some(digit))
            {
                self.toggle_panel(pane);
            }
            return true;
        }
        false
    }

    /// The check list of the panels menu, with "restore layout" at the end.
    pub(super) fn panels_menu(&mut self, ui: &mut Ui) {
        for pane in Pane::OPTIONAL {
            let shown = self.panels.is_visible(pane);
            let mut checked = shown;
            let title = match pane.digit() {
                Some(digit) => format!("{}    Ctrl+{digit}", self.look.pane_title(pane)),
                None => self.look.pane_title(pane).to_owned(),
            };
            if ui.checkbox(&mut checked, title).changed() {
                if checked {
                    self.show_panel(pane);
                } else {
                    self.hide_panel(pane);
                }
            }
        }
        ui.separator();
        if ui
            .button("Restaurar layout padrão")
            .on_hover_text("Volta todos os painéis ao lugar original")
            .clicked()
        {
            self.restore_default_layout();
            ui.close();
        }
    }

    /// Strip with the minimized panels; a click puts the panel back where it was.
    pub(super) fn minimized_bar(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        ui.horizontal_wrapped(|ui| {
            ui.label(label("Minimizados", 12.0, p.sub));
            let minimized: Vec<Pane> = self.panels.minimized.iter().copied().collect();
            for pane in minimized {
                if ui
                    .button(self.look.pane_title(pane))
                    .on_hover_text("Clique para restaurar o painel")
                    .clicked()
                {
                    self.show_panel(pane);
                }
            }
        });
    }

    pub(super) fn has_minimized_panels(&self) -> bool {
        !self.panels.minimized.is_empty()
    }

    /// Draws the tree in the space left by the header and the status bar.
    pub(super) fn panels_ui(&mut self, ui: &mut Ui) {
        self.panels.remember_frame_state();
        self.panels.hovered_tab = None;
        let Some(mut tree) = self.panels.tree.take() else {
            return;
        };
        let editor_tile = tree.tiles.find_pane(&Pane::Editor);
        let hidden: std::collections::HashSet<TileId> = reachable_panes(&tree)
            .into_iter()
            .filter(|(id, _)| !tree.is_visible(*id))
            .map(|(id, _)| id)
            .collect();
        let mut host = Host {
            app: self,
            editor_tile,
            hidden,
            requests: Vec::new(),
            tab_rects: std::collections::HashMap::new(),
        };
        tree.ui(&mut host, ui);
        host.handle_splitters(ui, &mut tree);
        host.process_panel_drag(ui, &mut tree);
        let requests = host.requests;
        let tab_rects = std::mem::take(&mut host.tab_rects);
        self.panels.tab_rects = tab_rects;
        self.panels.tree = Some(tree);
        self.panels.drain();
        for request in requests {
            self.change_layout(request);
        }
    }

    fn pane_content(&mut self, ui: &mut Ui, pane: Pane) {
        let p = palette(ui);
        let mut rect = ui.max_rect();
        // Em janelas muito baixas a divisória pode espremer o painel monitor até altura zero.
        // Reserva uma área mínima acima da barra de status para o conteúdo continuar alcançável.
        if pane.is_monitor() && rect.height() < 24.0 {
            let screen = ui.ctx().content_rect();
            let bottom = rect.bottom().max(rect.top() + 1.0).min(screen.bottom());
            let top = (bottom - 150.0).max(screen.top());
            if bottom - top > rect.height() + 0.5 {
                rect = Rect::from_min_max(
                    egui::pos2(rect.left(), top),
                    egui::pos2(rect.right(), bottom),
                );
                ui.painter().rect_filled(rect.expand(1.0), 0.0, p.line);
                ui.painter().rect_filled(rect, 0.0, p.surface);
                ui.set_clip_rect(rect.intersect(ui.ctx().content_rect()));
            }
        }
        let (fill, margin) = match pane {
            Pane::Editor => (p.paper, vec2(0.0, 0.0)),
            Pane::Instructions => (
                p.surface,
                vec2(13.0, ((rect.height() - 28.0) * 0.5).clamp(0.0, 8.0)),
            ),
            Pane::Plant
            | Pane::Io
            | Pane::Faults
            | Pane::Tags
            | Pane::Properties
            | Pane::Xref
            | Pane::Electrical
            | Pane::Terminals
            | Pane::Pous => (p.surface, vec2(14.0, 9.0)),
            _ => (p.surface, vec2(13.0, 6.0)),
        };
        ui.painter().rect_filled(rect, 0.0, fill);
        match pane {
            Pane::Editor => self.tutorial_anchors.ladder = Some(rect),
            Pane::Plant => self.tutorial_anchors.plant = Some(rect),
            Pane::Watch => self.tutorial_anchors.watch_panel = Some(rect),
            Pane::Tags => self.tutorial_anchors.tags_panel = Some(rect),
            Pane::Events => self.tutorial_anchors.events_panel = Some(rect),
            Pane::Io => self.tutorial_anchors.io_panel = Some(rect),
            _ => {}
        }
        ui.scope_builder(
            UiBuilder::new().max_rect(rect.shrink2(margin)),
            |ui| match pane {
                Pane::Editor => self.editor_ui(ui),
                Pane::Instructions => self.instruction_panel(ui),
                Pane::Diagnostics => self.diagnostics_panel(ui),
                Pane::CpuDiagnostics => self.cpu_diagnostics_panel(ui),
                Pane::CallStack => self.call_stack_panel(ui),
                Pane::Trend => self.trend(ui),
                Pane::Bits => self.bits(ui),
                Pane::Watch => self.watch(ui),
                Pane::Forces => self.forces_panel(ui),
                Pane::Alarms => self.alarms_panel(ui),
                Pane::Events => self.events_panel(ui),
                Pane::Exercise => self.exercise_and_hunt_ui(ui),
                Pane::Xref => self.xref_panel(ui),
                Pane::Electrical => self.electrical_panel(ui),
                Pane::Terminals => self.terminals_panel(ui),
                Pane::Pous => self.pou_tree_panel(ui),
                Pane::Plant | Pane::Io | Pane::Faults | Pane::Tags | Pane::Properties => {
                    self.sidebar_panel(ui, pane);
                }
            },
        );
    }

    /// Where each rung reads and writes each address, as a list that jumps to the rung.
    fn xref_panel(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        ui.label(label(self.look.pane_title(Pane::Xref), 16.0, p.ink));
        self.explain(
            ui,
            "Em quais degraus cada endereço é lido (L) ou escrito (E). Clique para ir ao degrau.",
            12.0,
            p.sub,
        );
        ui.separator();
        let rows: Vec<(Address, String)> = self
            .references
            .iter()
            .map(|(address, uses)| {
                let rungs = |access| {
                    uses.iter()
                        .filter(|r| r.access == access)
                        .map(|r| format!("{}", r.rung + 1))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                let read = rungs(clp_ladder::Access::Read);
                let write = rungs(clp_ladder::Access::Write);
                let mut text = String::new();
                if !write.is_empty() {
                    text.push_str(&format!("E: {write}"));
                }
                if !read.is_empty() {
                    if !text.is_empty() {
                        text.push_str("   ");
                    }
                    text.push_str(&format!("L: {read}"));
                }
                (address, text)
            })
            .collect();
        if rows.is_empty() {
            ui.label(label(
                "O programa ainda não usa nenhum endereço.",
                13.0,
                p.sub,
            ));
            return;
        }
        let mut jump = None;
        ScrollArea::vertical()
            .auto_shrink([false; 2])
            .id_salt("xref")
            .show_rows(ui, 22.0, rows.len(), |ui, range| {
                for (address, text) in &rows[range] {
                    ui.horizontal(|ui| {
                        if ui
                            .selectable_label(false, self.address_label(*address))
                            .clicked()
                        {
                            jump = Some(*address);
                        }
                        ui.label(RichText::new(text).monospace().color(p.sub));
                    });
                }
            });
        if let Some(address) = jump {
            self.jump_to_address(address);
        }
    }
}

/// Draws the panels and collects what the user asked for while they were drawn.
struct Host<'a> {
    app: &'a mut Workbench,
    editor_tile: Option<TileId>,
    /// Panels the user hid or minimized; their tabs do not count when sizing a group.
    hidden: std::collections::HashSet<TileId>,
    requests: Vec<Request>,
    /// Visible tab rectangles collected while drawing, used by the drop-zone map.
    tab_rects: std::collections::HashMap<TileId, Rect>,
}

impl Behavior<Pane> for Host<'_> {
    fn pane_ui(&mut self, ui: &mut Ui, _tile_id: TileId, pane: &mut Pane) -> UiResponse {
        self.app.pane_content(ui, *pane);
        UiResponse::None
    }

    fn tab_ui(
        &mut self,
        tiles: &mut Tiles<Pane>,
        ui: &mut Ui,
        id: egui::Id,
        tile_id: TileId,
        state: &egui_tiles::TabState,
    ) -> egui::Response {
        drag::tab_ui(self, tiles, ui, id, tile_id, state)
    }

    fn tab_title_for_pane(&mut self, pane: &Pane) -> WidgetText {
        let faults = self.app.sim.plant.faults().len();
        let title = self.app.look.pane_title(*pane);
        if *pane == Pane::Faults && faults > 0 && self.app.hunt.active.is_none() {
            format!("{title} ({faults})").into()
        } else {
            title.into()
        }
    }

    fn is_tab_closable(&self, tiles: &Tiles<Pane>, tile_id: TileId) -> bool {
        tiles.get_pane(&tile_id) != Some(&Pane::Editor)
    }

    /// Closing a tab only hides the panel, so it stays in the menu and in the saved layout.
    fn on_tab_close(&mut self, tiles: &mut Tiles<Pane>, tile_id: TileId) -> bool {
        if let Some(pane) = tiles.get_pane(&tile_id) {
            self.requests.push(Request::Hide(*pane));
        }
        false
    }

    /// Disables the built-in `egui_tiles` drag/drop; `drag.rs` owns tab dragging and uses a
    /// private interaction id so the library never paints or commits its own preview.
    fn is_tile_draggable(&self, _tiles: &Tiles<Pane>, _tile_id: TileId) -> bool {
        false
    }

    /// Disables the built-in splitters; `drag::handle_splitters` implements them with per-panel
    /// minimum sizes and a wider grab area.
    fn is_container_resizable(&self, _tiles: &Tiles<Pane>, _tile_id: TileId) -> bool {
        false
    }

    fn is_tab_bar_visible(&self, _tile_id: TileId, tabs: &egui_tiles::Tabs) -> bool {
        // The editor never shows a tab strip of its own, even when its group-mates are hidden.
        let Some(editor) = self.editor_tile else {
            return true;
        };
        !(tabs.children.contains(&editor)
            && tabs
                .children
                .iter()
                .all(|id| *id == editor || self.hidden.contains(id)))
    }

    fn simplification_options(&self) -> SimplificationOptions {
        layout_options()
    }

    fn min_size(&self) -> f32 {
        110.0
    }

    fn tab_bar_height(&self, _style: &egui::Style) -> f32 {
        drag::TAB_BAR_HEIGHT
    }

    fn gap_width(&self, _style: &egui::Style) -> f32 {
        drag::SPLIT_GAP
    }

    fn tab_bar_color(&self, visuals: &egui::Visuals) -> egui::Color32 {
        palette_from_visuals(visuals).pale
    }

    fn tab_bg_color(
        &self,
        visuals: &egui::Visuals,
        _tiles: &Tiles<Pane>,
        _tile_id: TileId,
        state: &egui_tiles::TabState,
    ) -> egui::Color32 {
        let p = palette_from_visuals(visuals);
        if state.active {
            p.surface
        } else {
            egui::Color32::TRANSPARENT
        }
    }

    fn tab_outline_stroke(
        &self,
        visuals: &egui::Visuals,
        _tiles: &Tiles<Pane>,
        _tile_id: TileId,
        state: &egui_tiles::TabState,
    ) -> Stroke {
        let p = palette_from_visuals(visuals);
        if state.active {
            let color = self.app.look.accent(visuals.dark_mode).unwrap_or(p.line);
            Stroke::new(if self.app.look.industrial() { 1.6 } else { 1.0 }, color)
        } else {
            Stroke::NONE
        }
    }

    fn tab_bar_hline_stroke(&self, visuals: &egui::Visuals) -> Stroke {
        let p = palette_from_visuals(visuals);
        Stroke::new(1.0, p.line)
    }

    fn tab_text_color(
        &self,
        visuals: &egui::Visuals,
        _tiles: &Tiles<Pane>,
        _tile_id: TileId,
        state: &egui_tiles::TabState,
    ) -> egui::Color32 {
        let p = palette_from_visuals(visuals);
        let active = self.app.look.accent(visuals.dark_mode).unwrap_or(p.blue);
        if state.active { active } else { p.sub }
    }

    fn on_tab_button(
        &mut self,
        tiles: &mut Tiles<Pane>,
        tile_id: TileId,
        button_response: egui::Response,
    ) -> egui::Response {
        if button_response.hovered() {
            self.app.panels.hovered_tab = tiles.get_pane(&tile_id).copied();
        }
        if self.app.tutorial_anchors.panel_tabs.is_none() {
            self.app.tutorial_anchors.panel_tabs = Some(button_response.rect);
        }
        match tiles.get_pane(&tile_id) {
            Some(Pane::Watch) => self.app.tutorial_anchors.force_tab = Some(button_response.rect),
            Some(Pane::Exercise) => {
                self.app.tutorial_anchors.verify_tab = Some(button_response.rect);
            }
            _ => {}
        }
        button_response
    }

    fn top_bar_right_ui(
        &mut self,
        tiles: &Tiles<Pane>,
        ui: &mut Ui,
        _tile_id: TileId,
        tabs: &egui_tiles::Tabs,
        _scroll_offset: &mut f32,
    ) {
        let p = palette(ui);
        let active = tabs
            .active
            .and_then(|id| tiles.get_pane(&id))
            .copied()
            .or_else(|| {
                tabs.children
                    .iter()
                    .find(|id| tiles.is_visible(**id))
                    .and_then(|id| tiles.get_pane(id))
                    .copied()
            });
        let Some(active) = active else {
            return;
        };
        // Keep the button off the window edge.
        ui.add_space(8.0);
        if active != Pane::Editor
            && ui
                .add(egui::Button::new(label("–", 15.0, p.sub)).frame(false))
                .on_hover_text("Minimizar painel (volta pela faixa Minimizados)")
                .clicked()
        {
            self.requests.push(Request::Minimize(active));
        }
        if active.is_monitor() {
            if self.app.demonstration.is_some() {
                if ui.button("Encerrar reprodução").clicked() {
                    self.app.demonstration = None;
                    self.app.pause();
                }
            } else if !self.app.is_free_project() && ui.button("Reproduzir cenário").clicked() {
                self.app.play_lesson();
            }
            if matches!(active, Pane::Trend | Pane::Bits) {
                ui.label(
                    RichText::new("Clique no gráfico para voltar no tempo (s)")
                        .size(12.5)
                        .color(p.sub),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests;
