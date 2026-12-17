//! Panel gestures have their own snapshots. The project revision orders them relative to
//! Ladder edits without cloning the project, marking it dirty or interrupting a running PLC.

use super::*;

const LIMIT: usize = 64;

pub(super) struct LayoutStep {
    revision: u64,
    draft_edit: u64,
    tree: Tree<Pane>,
    minimized: BTreeSet<Pane>,
}

impl LayoutStep {
    pub(super) fn capture(app: &Workbench, tree: &Tree<Pane>) -> Self {
        Self {
            revision: app.editor.revision,
            draft_edit: app.panel_history.draft_edit,
            tree: tree.clone(),
            minimized: app.panels.minimized.clone(),
        }
    }

    pub(super) fn restore(&mut self, tree: &mut Tree<Pane>, minimized: &mut BTreeSet<Pane>) {
        std::mem::swap(tree, &mut self.tree);
        std::mem::swap(minimized, &mut self.minimized);
    }
}

/// Kept on the workbench, separately from the layout carried into the next project.
#[derive(Default)]
pub(in crate::app) struct LayoutHistory {
    undo: VecDeque<LayoutStep>,
    redo: Vec<LayoutStep>,
    redo_generation: u64,
    draft_edit: u64,
    pub(super) resizing: Option<LayoutStep>,
}

impl LayoutHistory {
    /// Moving the editor can recreate its widget and give it focus. Count actual text
    /// edits so that an older, even invalid, draft cannot block undoing the move.
    pub(in crate::app) fn source_edited(&mut self) {
        self.draft_edit += 1;
    }

    pub(super) fn record(
        &mut self,
        before: LayoutStep,
        tree: &Tree<Pane>,
        minimized: &BTreeSet<Pane>,
    ) {
        if before.tree == *tree && before.minimized == *minimized {
            return;
        }
        if self.undo.len() == LIMIT {
            self.undo.pop_front();
        }
        self.undo.push_back(before);
        self.redo.clear();
    }

    fn next(&self, editor: &Editor, undo: bool) -> Option<&LayoutStep> {
        let step = if undo {
            self.undo.back()
        } else if self.redo_generation == editor.edit_generation() {
            self.redo.last()
        } else {
            None
        };
        step.filter(|s| s.revision == editor.revision)
    }
}

impl Workbench {
    /// Explicit layout actions only. Revealing a diagnostic or focusing a tab while
    /// navigating a project must never get in the way of undoing a program edit.
    pub(super) fn change_layout(&mut self, request: Request) {
        let before = self
            .panels
            .tree
            .as_ref()
            .map(|tree| LayoutStep::capture(self, tree));
        self.panels.apply(request);
        if let (Some(before), Some(tree)) = (before, self.panels.tree.as_ref()) {
            self.panel_history
                .record(before, tree, &self.panels.minimized);
        }
    }

    pub(in crate::app) fn history_availability(&self) -> (bool, bool) {
        (
            self.editor.can_undo() || self.panel_history.next(&self.editor, true).is_some(),
            self.editor.can_redo() || self.panel_history.next(&self.editor, false).is_some(),
        )
    }

    /// A layout step at this revision precedes the next project step in either direction.
    /// Holding a tab or splitter owns the gesture until release or Escape.
    pub(in crate::app) fn step_layout_history(&mut self, undo: bool) -> bool {
        let history = &mut self.panel_history;
        if self.panels.drag_source.is_some() || history.resizing.is_some() {
            return true;
        }
        let Some(next) = history.next(&self.editor, undo) else {
            return false;
        };
        if self.page == Page::Text
            && next.draft_edit != history.draft_edit
            && self.source != formatted_program(&self.editor.project)
        {
            return false;
        }
        let Some(tree) = self.panels.tree.as_mut() else {
            return false;
        };
        if history.redo_generation != self.editor.edit_generation() {
            history.redo.clear();
            history.redo_generation = self.editor.edit_generation();
        }
        let step = if undo {
            history.undo.pop_back()
        } else {
            history.redo.pop()
        };
        let Some(mut step) = step else { return false };
        step.restore(tree, &mut self.panels.minimized);
        if undo {
            history.redo.push(step);
        } else {
            history.undo.push_back(step);
        }
        self.panels.hovered_tab = None;
        self.panels.tab_rects.clear();
        true
    }
}
