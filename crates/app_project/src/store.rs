//! The project and all it has been. One action is one step back.

use crate::Project;
use std::sync::Arc;

const MOST: usize = 300;
/// Meshes worked on by hand are kept whole for every step. More than this is not remembered.
const MOST_BYTES: usize = 1_500_000_000;

struct Past {
    name: &'static str,
    project: Arc<Project>,
}

#[derive(Default)]
pub struct Store {
    now: Arc<Project>,
    back: Vec<Past>,
    forward: Vec<Past>,
    /// What it was before the drag that is going on.
    held: Option<Arc<Project>>,
    /// Counts every change, so that others know when to look.
    pub changes: u64,
    saved: Option<Arc<Project>>,
}

impl Store {
    pub fn new(project: Project) -> Self {
        let now = Arc::new(project);
        Self { saved: Some(now.clone()), now, changes: 1, ..Self::default() }
    }

    pub fn get(&self) -> &Arc<Project> {
        &self.now
    }

    pub fn edit(&mut self, name: &'static str, change: impl FnOnce(&mut Project)) {
        self.end_drag(name);
        let before = self.now.clone();
        self.change(change);
        self.remember(name, before);
    }

    /// Linked masks follow each other in all that he does.
    fn change(&mut self, change: impl FnOnce(&mut Project)) {
        let before = self.now.has_links().then(|| self.now.clone());
        change(Arc::make_mut(&mut self.now));
        if before.is_some() || self.now.has_links() {
            let before = before.unwrap_or_default();
            Arc::make_mut(&mut self.now).follow(&before);
        }
    }

    fn remember(&mut self, name: &'static str, before: Arc<Project>) {
        if *before == *self.now {
            return;
        }
        self.back.push(Past { name, project: before });
        if self.back.len() > MOST {
            self.back.remove(0);
        }
        while self.back.len() > 1 && self.hand_bytes() > MOST_BYTES {
            self.back.remove(0);
        }
        self.forward.clear();
        self.changes += 1;
    }

    fn hand_bytes(&self) -> usize {
        let mut last = None;
        let mut sum = 0;
        for hand in self.back.iter().filter_map(|p| p.project.retopo.hand.as_ref()) {
            if last != Some(hand) {
                sum += hand.bytes();
            }
            last = Some(hand);
        }
        sum
    }

    /// Changes while he drags. It becomes one step when he lets go.
    pub fn drag(&mut self, change: impl FnOnce(&mut Project)) {
        if self.held.is_none() {
            self.held = Some(self.now.clone());
        }
        self.change(change);
        self.changes += 1;
    }

    pub fn is_dragging(&self) -> bool {
        self.held.is_some()
    }

    /// What it was when the drag began.
    pub fn before_drag(&self) -> Option<&Arc<Project>> {
        self.held.as_ref()
    }

    pub fn end_drag(&mut self, name: &'static str) {
        if let Some(before) = self.held.take() {
            self.remember(name, before);
        }
    }

    pub fn cancel_drag(&mut self) {
        if let Some(before) = self.held.take() {
            self.now = before;
            self.changes += 1;
        }
    }

    pub fn undo(&mut self) -> Option<&'static str> {
        self.cancel_drag();
        let past = self.back.pop()?;
        let name = past.name;
        self.forward.push(Past { name, project: std::mem::replace(&mut self.now, past.project) });
        self.changes += 1;
        Some(name)
    }

    pub fn redo(&mut self) -> Option<&'static str> {
        self.cancel_drag();
        let next = self.forward.pop()?;
        let name = next.name;
        self.back.push(Past { name, project: std::mem::replace(&mut self.now, next.project) });
        self.changes += 1;
        Some(name)
    }

    pub fn can_undo(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.forward.is_empty()
    }

    pub fn is_saved(&self) -> bool {
        self.saved.as_ref().is_some_and(|s| Arc::ptr_eq(s, &self.now) || **s == *self.now)
    }

    /// Nothing on disk is like this.
    pub fn mark_unsaved(&mut self) {
        self.saved = None;
    }

    pub fn mark_saved(&mut self, what: &Arc<Project>) {
        self.saved = Some(what.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drag_is_one_step_and_a_cancelled_one_is_none() {
        let mut s = Store::new(Project::default());
        for i in 0..5 {
            s.drag(|p| p.retopo.settings.quads = i);
        }
        s.end_drag("quads");
        assert_eq!(s.get().retopo.settings.quads, 4);
        s.drag(|p| p.retopo.settings.quads = 99);
        s.cancel_drag();
        assert_eq!(s.get().retopo.settings.quads, 4);
        assert_eq!(s.undo(), Some("quads"));
        assert_eq!(s.get().retopo.settings.quads, 2400);
        assert!(s.is_saved() && !s.can_undo());
        assert_eq!(s.redo(), Some("quads"));
        s.edit("nothing", |_| {});
        assert_eq!(s.undo(), Some("quads"));
    }
}
