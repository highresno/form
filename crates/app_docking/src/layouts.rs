//! His layouts: named arrangements in the top bar, each with the one he saved and its own way back.

use super::tree::{Arrangement, Node};
use crate::Panel;
use app_ui_kit::tokens;
use serde::{Deserialize, Serialize};

const STEPS: usize = 200;

/// What was done with the panels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutStep {
    Split,
    Join,
    Swap,
    Close,
    Float,
    Dock,
    DockWindow,
    ChangePanel,
    AddTab,
    CloseTab,
    Tabs,
    SwapSides,
    EqualSizes,
    Resize,
    Revert,
}

impl LayoutStep {
    pub fn label(self) -> &'static str {
        match self {
            Self::Split => "layout_step.split",
            Self::Join => "layout_step.join",
            Self::Swap => "layout_step.swap",
            Self::Close => "layout_step.close",
            Self::Float => "layout_step.float",
            Self::Dock => "layout_step.dock",
            Self::DockWindow => "layout_step.dock_window",
            Self::ChangePanel => "layout_step.change_panel",
            Self::AddTab => "layout_step.add_tab",
            Self::CloseTab => "layout_step.close_tab",
            Self::Tabs => "layout_step.tabs",
            Self::SwapSides => "layout_step.swap_sides",
            Self::EqualSizes => "layout_step.equal_sizes",
            Self::Resize => "layout_step.resize",
            Self::Revert => "layout_step.revert",
        }
    }

    /// He sees it happen under his hand, and gets it back the same way.
    fn is_quiet(self) -> bool {
        matches!(self, Self::Resize | Self::AddTab | Self::Tabs)
    }
}

/// What he is told about the panels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Told {
    Did(LayoutStep),
    TakenBack(LayoutStep),
    DoneAgain(LayoutStep),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    /// A word from the labels that begins with `layout.`, or his own.
    pub name: String,
    pub now: Arrangement,
    /// What "Revert to saved" goes back to.
    pub saved: Arrangement,
    #[serde(skip)]
    before: Vec<(LayoutStep, Arrangement)>,
    #[serde(skip)]
    after: Vec<(LayoutStep, Arrangement)>,
    #[serde(skip)]
    told: Option<Told>,
    /// The size of the room it is shown in.
    #[serde(skip)]
    pub(crate) room: [f32; 2],
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Layouts {
    all: Vec<Layout>,
    current: usize,
    #[serde(skip)]
    deleted: Option<Deleted>,
}

/// The last one he deleted, where it was, and how much had been done to the panels by then.
#[derive(Debug, Clone, PartialEq)]
struct Deleted {
    place: usize,
    layout: Layout,
    steps: usize,
}

impl Layout {
    fn new(name: String, arrangement: Arrangement) -> Self {
        Self {
            name,
            saved: arrangement.clone(),
            now: arrangement,
            before: Vec::new(),
            after: Vec::new(),
            told: None,
            room: [0.0; 2],
        }
    }

    pub fn is_changed(&self) -> bool {
        !self.shown().is_like(&self.saved.fitted(self.room))
    }

    /// As it is in the room there is.
    pub fn shown(&self) -> Arrangement {
        self.now.fitted(self.room)
    }

    /// From here on it is as it is seen now, so that it can be changed.
    pub fn settle(&mut self) {
        self.now = self.shown();
    }

    /// One step. `false` = nothing changed.
    pub fn change(&mut self, step: LayoutStep, how: impl FnOnce(&mut Arrangement) -> bool) -> bool {
        let old = self.now.clone();
        self.settle();
        let done = how(&mut self.now);
        self.remember(step, old) && done
    }

    /// Something was dragged and has changed `now` all the way: that is one step from `old`.
    pub fn remember(&mut self, step: LayoutStep, old: Arrangement) -> bool {
        if old.fitted(self.room) == self.now {
            self.now = old;
            return false;
        }
        self.told = (!step.is_quiet()).then_some(Told::Did(step));
        self.before.push((step, old));
        if self.before.len() > STEPS {
            self.before.remove(0);
        }
        self.after.clear();
        true
    }

    pub fn can_undo(&self) -> bool {
        !self.before.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.after.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some((step, old)) = self.before.pop() {
            self.after.push((step, std::mem::replace(&mut self.now, old)));
            self.told = Some(Told::TakenBack(step));
        }
    }

    pub fn redo(&mut self) {
        if let Some((step, new)) = self.after.pop() {
            self.before.push((step, std::mem::replace(&mut self.now, new)));
            self.told = Some(Told::DoneAgain(step));
        }
    }

    /// Once: what he should hear.
    pub fn take_told(&mut self) -> Option<Told> {
        self.told.take()
    }
}

/// The room those from the start were made in: the window as it opens, without the bar.
const ROOM: [f32; 2] = [1432.0, 816.0];

fn usual(word: &str, root: Node) -> Layout {
    Layout::new(word.to_owned(), Arrangement { room: ROOM, ..Arrangement::of(root) })
}

/// Beside the pictures: the list, and what is chosen in it.
fn beside(pictures: Node, left: bool) -> Node {
    let gap = tokens::AREA_GAP;
    let (list, side) = (tokens::LIST_WIDTH, tokens::SIDE_WIDTH);
    let both = |a, b, first: f32| Node::split(true, first / (list + side), Node::area(a), Node::area(b));
    let part = (list + side + gap) / (ROOM[0] - gap);
    if left {
        Node::split(true, part, both(Panel::Properties, Panel::List, side), pictures)
    } else {
        Node::split(true, 1.0 - part, pictures, both(Panel::List, Panel::Properties, list))
    }
}

impl Layouts {
    /// Those from the start, for a place in the app that has these panels.
    pub fn of(panels: &[Panel], with_map: bool) -> Self {
        let canvas = Node::area(Panel::Canvas);
        let pictures = if with_map { Node::split(true, 0.5, canvas, Node::area(Panel::Map)) } else { canvas };
        let whole = if panels.contains(&Panel::Assets) {
            let part = tokens::SHELF / (ROOM[1] - tokens::AREA_GAP);
            Node::split(false, 1.0 - part, pictures.clone(), Node::area(Panel::Assets))
        } else {
            pictures.clone()
        };
        let all = vec![
            usual("layout.standard", beside(whole.clone(), false)),
            usual("layout.left", beside(whole, true)),
            usual("layout.canvas", pictures),
        ];
        Self { all, current: 0, deleted: None }
    }

    /// From a file: those that make sense.
    pub fn sound(mut self, panels: &[Panel]) -> Option<Self> {
        let is_known = |a: &Arrangement| Panel::ALL.iter().all(|p| panels.contains(p) || !a.has(*p));
        let is_sound = |a: &Arrangement| a.is_sound() && is_known(a);
        self.all.retain(|l| is_sound(&l.now) && is_sound(&l.saved));
        self.current = self.current.min(self.all.len().saturating_sub(1));
        (!self.all.is_empty()).then_some(self)
    }

    /// For the file. The way back is only for as long as the app is open.
    pub fn without_steps(&self) -> Self {
        let bare = |l: &Layout| Layout { saved: l.saved.clone(), ..Layout::new(l.name.clone(), l.now.clone()) };
        Self { all: self.all.iter().map(bare).collect(), current: self.current, deleted: None }
    }

    pub fn all(&self) -> &[Layout] {
        &self.all
    }

    pub fn current_place(&self) -> usize {
        self.current
    }

    /// There is always one: nothing takes the last away.
    pub fn current(&mut self) -> &mut Layout {
        if self.all.is_empty() {
            *self = Self::of(&[Panel::Canvas], false);
        }
        self.current = self.current.min(self.all.len() - 1);
        &mut self.all[self.current]
    }

    pub fn open(&mut self, n: usize) {
        self.current = n.min(self.all.len().saturating_sub(1));
    }

    pub fn save(&mut self) {
        let layout = self.current();
        layout.settle();
        layout.saved = layout.now.clone();
    }

    pub fn revert(&mut self) {
        let layout = self.current();
        let saved = layout.saved.clone();
        layout.change(LayoutStep::Revert, |now| {
            *now = saved;
            true
        });
    }

    /// The current one as it is now, under a new name beside it.
    pub fn save_as_new(&mut self) {
        let now = self.current().shown();
        let word = app_labels::label("layout.layout");
        let names = (1..).map(|n| format!("{word} {n}"));
        let is_free = |n: &String| self.all.iter().all(|l| l.name != *n);
        let name = names.take(self.all.len() + 1).find(is_free).unwrap_or_else(|| word.to_owned());
        self.current += 1;
        self.all.insert(self.current, Layout::new(name, now));
    }

    pub fn can_delete(&self) -> bool {
        self.all.len() > 1
    }

    pub fn delete(&mut self) {
        if self.can_delete() {
            let layout = self.all.remove(self.current);
            self.deleted = Some(Deleted { place: self.current, layout, steps: self.steps() });
            self.current = self.current.min(self.all.len() - 1);
        }
    }

    fn steps(&self) -> usize {
        self.all.iter().map(|l| l.before.len()).sum()
    }

    /// The last thing he did was to delete one.
    fn has_just_deleted(&self) -> bool {
        self.deleted.as_ref().is_some_and(|d| d.steps == self.steps())
    }

    pub fn can_undo(&mut self) -> bool {
        self.has_just_deleted() || self.current().can_undo()
    }

    /// The last step with the panels, or the layout he deleted after it.
    pub fn undo(&mut self) {
        if self.has_just_deleted()
            && let Some(Deleted { place, layout, .. }) = self.deleted.take()
        {
            self.current = place.min(self.all.len());
            self.all.insert(self.current, layout);
            return;
        }
        self.current().undo();
    }

    pub fn rename(&mut self, n: usize, name: &str) {
        let name = name.trim();
        if let (Some(layout), false) = (self.all.get_mut(n), name.is_empty()) {
            layout.name = name.to_owned();
        }
    }
}

impl Layout {
    pub fn words(&self) -> &str {
        app_labels::find(&self.name).unwrap_or(&self.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Panel; 5] = Panel::ALL;

    fn start() -> Layouts {
        Layouts::of(&ALL, false)
    }

    #[test]
    fn those_from_the_start_make_sense() {
        for with_map in [false, true] {
            assert!(Layouts::of(&ALL, with_map).sound(&ALL).is_some_and(|l| l.all().len() == 3));
        }
        let few = [Panel::Canvas, Panel::List, Panel::Properties];
        assert!(Layouts::of(&few, false).sound(&few).is_some_and(|l| l.all().len() == 3));
        assert!(start().sound(&few).is_some_and(|l| l.all().len() == 1), "only the one without the others");
    }

    #[test]
    fn each_layout_has_its_own_way_back() {
        let mut all = start();
        assert!(all.current().change(LayoutStep::Close, |a| a.close(Panel::List)));
        assert!(!all.current().change(LayoutStep::Close, |_| true), "nothing changed, no step");
        all.open(1);
        assert!(!all.current().can_undo());
        all.open(0);
        all.current().undo();
        assert!(!all.current().is_changed() && all.current().can_redo());
        all.current().redo();
        assert_eq!(all.current().now.count(), 3);
    }

    #[test]
    fn a_window_of_another_size_is_no_change() {
        let mut all = start();
        all.current().room = [2500.0, 1300.0];
        assert!(!all.current().is_changed());
        assert!(!all.current().change(LayoutStep::Resize, |_| true));
        assert!(!all.current().can_undo());
    }

    #[test]
    fn a_saved_layout_can_be_gone_back_to() {
        let mut all = start();
        all.current().change(LayoutStep::Close, |a| a.close(Panel::List));
        all.save();
        assert!(!all.current().is_changed());
        all.current().change(LayoutStep::Close, |a| a.close(Panel::Assets));
        assert!(all.current().is_changed());
        all.revert();
        assert_eq!(all.current().now.count(), 3);
        assert!(all.current().can_undo(), "going back is a step too");
    }

    #[test]
    fn new_ones_get_a_name_and_a_deleted_one_comes_back() {
        let mut all = start();
        all.save_as_new();
        all.save_as_new();
        assert_eq!((all.all().len(), all.current_place()), (5, 2));
        assert_ne!(all.all()[1].name, all.all()[2].name);
        all.rename(2, "  Mine ");
        all.rename(1, " ");
        assert_eq!(all.current().words(), "Mine");
        let before = all.clone();
        all.delete();
        assert!(all.can_undo() && all.all().len() == 4);
        all.undo();
        assert_eq!(all, before);
        (0..9).for_each(|_| all.delete());
        assert_eq!((all.all().len(), all.can_delete()), (1, false));
    }
}
