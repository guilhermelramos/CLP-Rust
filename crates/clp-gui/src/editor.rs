//! Structural edits are transactions. A path describes each nested parallel
//! element and the branch taken there, followed by a series insertion index.
use clp_ladder::{Diagram, Element, Rung};
use clp_scenario::Project;

/// The most recent changes kept in the undo/redo stacks (see the Desfazer/Refazer cards).
const HISTORY_LIMIT: usize = 1000;

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Cursor {
    pub rung: usize,
    pub path: Vec<(usize, usize)>,
    pub index: usize,
}

#[derive(Clone, Debug)]
pub(crate) struct Placement {
    pub at: Cursor,
    pub parallel: bool,
}

impl Cursor {
    pub fn root(rung: usize, index: usize) -> Self {
        Self {
            rung,
            path: vec![],
            index,
        }
    }
    pub fn child(&self, branch: usize) -> Self {
        let mut path = self.path.clone();
        path.push((self.index, branch));
        Self {
            rung: self.rung,
            path,
            index: 0,
        }
    }
    pub fn parent(&self) -> Option<Self> {
        let mut parent = self.clone();
        let (index, _) = parent.path.pop()?;
        parent.index = index;
        Some(parent)
    }
    pub fn series<'a>(&self, d: &'a Diagram) -> Option<&'a Vec<Element>> {
        let mut series = &d.rungs.get(self.rung)?.elements;
        for &(index, branch) in &self.path {
            let Element::Parallel(paths) = series.get(index)? else {
                return None;
            };
            series = paths.get(branch)?;
        }
        Some(series)
    }
    fn series_mut<'a>(&self, d: &'a mut Diagram) -> Option<&'a mut Vec<Element>> {
        let mut series = &mut d.rungs.get_mut(self.rung)?.elements;
        for &(index, branch) in &self.path {
            let Element::Parallel(paths) = series.get_mut(index)? else {
                return None;
            };
            series = paths.get_mut(branch)?;
        }
        Some(series)
    }
    pub fn element<'a>(&self, d: &'a Diagram) -> Option<&'a Element> {
        self.series(d)?.get(self.index)
    }
    fn normalize(&mut self, d: &Diagram) {
        self.rung = self.rung.min(d.rungs.len().saturating_sub(1));
        while self.series(d).is_none() && !self.path.is_empty() {
            self.path.pop();
        }
        self.index = self.index.min(self.series(d).map_or(0, Vec::len));
    }
}

#[derive(Clone)]
struct Snapshot {
    revision: u64,
    project: Project,
    selected: Cursor,
}

pub struct Editor {
    pub project: Project,
    pub selected: Cursor,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    pub revision: u64,
    next_revision: u64,
}

impl Editor {
    pub fn new(project: Project) -> Self {
        Self {
            project,
            selected: Cursor::default(),
            undo: vec![],
            redo: vec![],
            revision: 0,
            next_revision: 1,
        }
    }
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            revision: self.revision,
            project: self.project.clone(),
            selected: self.selected.clone(),
        }
    }
    pub fn change(&mut self, edit: impl FnOnce(&mut Project, &mut Cursor)) {
        let prev = self.snapshot();
        edit(&mut self.project, &mut self.selected);
        self.selected.normalize(&self.project.program);
        if prev.project == self.project {
            return;
        }
        if self.undo.len() >= HISTORY_LIMIT {
            self.undo.remove(0);
        }
        self.undo.push(prev);
        self.redo.clear();
        self.revision = self.next_revision;
        self.next_revision += 1;
    }
    /// Inspect the target of the next history step without cloning the project.
    pub(crate) fn history_target(&self, undo: bool) -> Option<&Project> {
        let stack = if undo { &self.undo } else { &self.redo };
        stack.last().map(|snapshot| &snapshot.project)
    }

    pub fn history(&mut self, undo: bool) {
        let previous = if undo {
            self.undo.pop()
        } else {
            self.redo.pop()
        };
        if let Some(snapshot) = previous {
            let current = self.snapshot();
            if undo {
                self.redo.push(current);
            } else {
                self.undo.push(current);
            }
            self.project = snapshot.project;
            self.selected = snapshot.selected;
            self.revision = snapshot.revision;
        }
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn insert(&mut self, element: Element, replace: bool) {
        self.change(move |p, c| {
            if p.program.rungs.is_empty() {
                p.program.rungs.push(Rung::default());
                *c = Cursor::default();
            }
            if let Some(series) = c.series_mut(&mut p.program) {
                if replace && c.index < series.len() {
                    series[c.index] = element;
                } else {
                    c.index = (c.index + usize::from(c.index < series.len())).min(series.len());
                    series.insert(c.index, element);
                }
            }
        });
    }

    /// Commit the exact previewed gap or fork and its first block together.
    pub(crate) fn place(&mut self, placement: Placement, element: Element) {
        self.change(move |p, selected| {
            let Placement { at, parallel } = placement;
            let Some(series) = at.series_mut(&mut p.program) else {
                return;
            };
            if parallel {
                if at.path.len() >= 32 || at.index >= series.len() {
                    return;
                }
                let original = series.remove(at.index);
                series.insert(
                    at.index,
                    Element::Parallel(vec![vec![original], vec![element]]),
                );
                *selected = at.child(1);
            } else if at.index <= series.len() {
                series.insert(at.index, element);
                *selected = at;
            }
        });
    }

    pub(crate) fn move_rung(&mut self, from: usize, to: usize) {
        let len = self.project.program.rungs.len();
        if from == to || from >= len || to >= len {
            return;
        }
        self.change(|p, selected| {
            let rung = p.program.rungs.remove(from);
            p.program.rungs.insert(to, rung);
            if selected.rung == from {
                selected.rung = to;
            } else {
                *selected = Cursor::root(to, 0);
            }
        });
    }

    pub fn add_rung(&mut self) {
        self.change(|p, c| {
            let at = (c.rung + 1).min(p.program.rungs.len());
            p.program.rungs.insert(at, Rung::default());
            *c = Cursor::root(at, 0);
        });
    }
    pub fn delete_rung(&mut self) {
        self.change(|p, c| {
            if c.rung < p.program.rungs.len() {
                p.program.rungs.remove(c.rung);
            }
            *c = Cursor::root(c.rung, 0);
        });
    }
    pub fn shift_rung(&mut self, direction: isize) {
        self.change(|p, c| {
            let new = c.rung.saturating_add_signed(direction);
            if new < p.program.rungs.len() && c.rung < p.program.rungs.len() {
                p.program.rungs.swap(c.rung, new);
                c.rung = new;
            }
        });
    }
    pub fn remove(&mut self) {
        self.change(|p, c| {
            if let Some(series) = c.series_mut(&mut p.program)
                && c.index < series.len()
            {
                series.remove(c.index);
                c.index = c.index.min(series.len().saturating_sub(1));
            }
        });
    }

    /// Wrap a selection, or append a branch when the junction itself is selected.
    pub fn branch(&mut self) {
        self.change(|p, c| {
            if p.program.rungs.is_empty() {
                p.program.rungs.push(Rung::default());
            }
            let Some(series) = c.series_mut(&mut p.program) else {
                return;
            };
            if let Some(Element::Parallel(paths)) = series.get_mut(c.index) {
                paths.push(vec![]);
                *c = c.child(paths.len() - 1);
            } else if c.path.len() < 32 {
                let first = if c.index < series.len() {
                    vec![series.remove(c.index)]
                } else {
                    vec![]
                };
                series.insert(c.index, Element::Parallel(vec![first, vec![]]));
                *c = c.child(1);
            }
        });
    }
    pub fn remove_branch(&mut self) {
        self.change(|p, c| {
            let Some(parent) = c.parent() else {
                return;
            };
            let Some(&(_, branch)) = c.path.last() else {
                return;
            };
            let Some(series) = parent.series_mut(&mut p.program) else {
                return;
            };
            if let Some(Element::Parallel(paths)) = series.get_mut(parent.index)
                && branch < paths.len()
            {
                paths.remove(branch);
                if paths.len() <= 1 {
                    let rest = paths.pop().unwrap_or_default();
                    series.splice(parent.index..=parent.index, rest);
                }
                *c = parent;
            }
        });
    }
    pub fn shift_branch(&mut self, direction: isize) {
        self.change(|p, c| {
            let Some(parent) = c.parent() else {
                return;
            };
            let Some((_, branch)) = c.path.last_mut() else {
                return;
            };
            let Some(series) = parent.series_mut(&mut p.program) else {
                return;
            };
            let other = branch.saturating_add_signed(direction);
            if let Some(Element::Parallel(paths)) = series.get_mut(parent.index)
                && other < paths.len()
                && *branch < paths.len()
            {
                paths.swap(*branch, other);
                *branch = other;
            }
        });
    }
    pub fn shift(&mut self, direction: isize) {
        self.change(|p, c| {
            if let Some(series) = c.series_mut(&mut p.program) {
                let other = c.index.saturating_add_signed(direction);
                if c.index < series.len() && other < series.len() {
                    series.swap(c.index, other);
                    c.index = other;
                }
            }
        });
    }
    pub fn drag(&mut self, from: Cursor, mut to: Cursor) {
        self.change(|p, c| {
            if from == to || from.element(&p.program).is_none() || to.series(&p.program).is_none() {
                return;
            }
            if from.rung == to.rung
                && to.path.starts_with(&from.path)
                && let Some((index, _)) = to.path.get_mut(from.path.len())
            {
                // Cannot insert a junction into one of its descendants.
                if *index == from.index {
                    return;
                }
                if *index > from.index {
                    *index -= 1;
                }
            }
            if let Some(src) = from.series_mut(&mut p.program) {
                let element = src.remove(from.index);
                if let Some(dest) = to.series_mut(&mut p.program) {
                    to.index = to.index.min(dest.len());
                    dest.insert(to.index, element);
                    *c = to;
                }
            }
        });
    }
    pub fn move_selection(&mut self, horizontal: isize, vertical: isize) {
        let c = &mut self.selected;
        if vertical != 0 {
            *c = Cursor::root(c.rung.saturating_add_signed(vertical), c.index);
        }
        c.index = c.index.saturating_add_signed(horizontal);
        c.normalize(&self.project.program);
    }
}
