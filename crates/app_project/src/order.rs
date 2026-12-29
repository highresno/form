//! Where layers lie: in groups, over and under each other, and masks that are one in several places.

use crate::{Cover, Layer, Mask, Project, Spot};
use std::collections::HashMap;

/// A place beside a layer, or on top in a group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Where {
    Over,
    Under,
    Into,
}

impl Project {
    /// The groups it lies in, the innermost first.
    pub fn parents(&self, id: u64) -> Vec<u64> {
        let mut out = Vec::new();
        let mut now = self.layer(id).and_then(|l| l.parent);
        while let Some(p) = now.filter(|p| *p != id && !out.contains(p)) {
            out.push(p);
            now = self.layer(p).and_then(|l| l.parent);
        }
        out
    }

    /// It and all the groups it is in are on.
    pub fn is_shown(&self, id: u64) -> bool {
        let is_on = |id: u64| self.layer(id).is_none_or(|l| l.on);
        is_on(id) && self.parents(id).into_iter().all(is_on)
    }

    /// The layer with all that lies in it, the lowest first.
    pub fn block(&self, id: u64) -> Vec<Layer> {
        self.layers.iter().filter(|l| l.id == id || self.parents(l.id).contains(&id)).cloned().collect()
    }

    /// What lies in a group comes right below it, and nothing lies in what is not there.
    pub fn tidy(&mut self) {
        fn put(all: &mut HashMap<Option<u64>, Vec<Layer>>, parent: Option<u64>, out: &mut Vec<Layer>) {
            for layer in all.remove(&parent).unwrap_or_default() {
                if layer.is_group() {
                    put(all, Some(layer.id), out);
                }
                out.push(layer);
            }
        }
        let groups: Vec<u64> = self.layers.iter().filter(|l| l.is_group()).map(|l| l.id).collect();
        let lost: Vec<u64> = self
            .layers
            .iter()
            .filter(|l| l.parent.is_some_and(|p| !groups.contains(&p)) || is_in_itself(self, l.id))
            .map(|l| l.id)
            .collect();
        let mut all: HashMap<Option<u64>, Vec<Layer>> = HashMap::new();
        for mut layer in std::mem::take(&mut self.layers) {
            layer.parent = layer.parent.filter(|_| !lost.contains(&layer.id));
            all.entry(layer.parent).or_default().push(layer);
        }
        put(&mut all, None, &mut self.layers);
    }

    /// Where in the list something beside `at` goes, and which group that is in.
    fn slot(&self, at: u64, place: Where) -> (usize, Option<u64>) {
        let Some(i) = self.layers.iter().position(|l| l.id == at) else { return (self.layers.len(), None) };
        let parent = self.layers[i].parent;
        match place {
            Where::Over => (i + 1, parent),
            Where::Under => (self.layers.iter().position(|l| self.parents(l.id).contains(&at)).unwrap_or(i), parent),
            Where::Into => (i, Some(at)),
        }
    }

    /// A place for new layers: over the one that is chosen, or on top.
    pub fn add_layers(&mut self, layers: Vec<Layer>, over: Option<u64>) -> Option<u64> {
        self.add_layers_at(layers, over.map(|id| (id, Where::Over)))
    }

    /// Puts copies of them in, with numbers of their own. Tells the number of the highest.
    pub fn add_layers_at(&mut self, layers: Vec<Layer>, beside: Option<(u64, Where)>) -> Option<u64> {
        let (at, parent) = beside.map_or((self.layers.len(), None), |(id, place)| self.slot(id, place));
        let new: HashMap<u64, u64> = layers.iter().filter(|l| l.is_group()).map(|l| (l.id, self.new_id())).collect();
        let mut last = None;
        for (i, mut layer) in layers.into_iter().enumerate() {
            layer.id = if layer.is_group() { new.get(&layer.id).copied().unwrap_or(0) } else { self.new_id() };
            layer.parent = layer.parent.and_then(|p| new.get(&p).copied()).or(parent);
            layer.ids().for_each(|id| *id = self.new_id());
            last = Some(layer.id);
            self.layers.insert(at + i, layer);
        }
        self.tidy();
        last
    }

    /// Moves layers with all that is in them.
    pub fn move_layers(&mut self, ids: &[u64], to: (u64, Where)) {
        let is_inside = |id: &u64| ids.contains(id) || self.parents(*id).iter().any(|p| ids.contains(p));
        if is_inside(&to.0) {
            return;
        }
        let moved: Vec<u64> = self.layers.iter().map(|l| l.id).filter(is_inside).collect();
        let (own, rest): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.layers).into_iter().partition(|l| moved.contains(&l.id));
        self.layers = rest;
        let (at, parent) = self.slot(to.0, to.1);
        let own = own.into_iter().map(|mut l| {
            // Those that come with their group stay in it.
            if l.parent.is_none_or(|p| !moved.contains(&p)) {
                l.parent = parent;
            }
            l
        });
        self.layers.splice(at..at, own);
        self.tidy();
    }

    /// Puts layers into a new group, where the highest of them was.
    pub fn group_layers(&mut self, ids: &[u64]) -> Option<u64> {
        let top = self.layers.iter().rev().find(|l| ids.contains(&l.id))?.id;
        let group = self.add_layers(vec![Layer::group()], Some(top))?;
        self.move_layers(ids, (group, Where::Into));
        Some(group)
    }

    /// Takes the group away and leaves what was in it.
    pub fn ungroup(&mut self, id: u64) {
        let Some(parent) = self.layer(id).map(|l| l.parent) else { return };
        self.layers.iter_mut().filter(|l| l.parent == Some(id)).for_each(|l| l.parent = parent);
        self.layers.retain(|l| l.id != id);
        self.tidy();
    }

    pub fn delete_layers(&mut self, ids: &[u64]) {
        let gone: Vec<u64> = ids.iter().flat_map(|id| self.block(*id)).map(|l| l.id).collect();
        self.layers.retain(|l| !gone.contains(&l.id));
    }

    // ---- masks that are one ----

    pub fn has_links(&self) -> bool {
        self.layers.iter().any(|l| l.covers().any(|(_, c)| c.link != 0))
    }

    /// Makes all that are linked like the one that was changed since `before`.
    pub(crate) fn follow(&mut self, before: &Self) {
        let mut all: HashMap<u64, Vec<Spot>> = HashMap::new();
        for (spot, c) in self.layers.iter().flat_map(Layer::covers).filter(|(_, c)| c.link != 0) {
            all.entry(c.link).or_default().push(spot);
        }
        for spots in all.into_values() {
            if let [alone] = spots[..] {
                self.cover_mut(alone).into_iter().for_each(|c| c.link = 0);
                continue;
            }
            let is_changed = |spot: &&Spot| {
                before.cover(**spot).is_some_and(|old| self.cover(**spot) != Some(old))
                    || mask_of(before, **spot).is_some_and(|old| mask_of(self, **spot) != Some(old))
            };
            let Some(from) = spots.iter().find(is_changed).copied() else { continue };
            let cover = self.cover(from).cloned().unwrap_or_default();
            let mask = mask_of(self, from).cloned();
            for to in spots.iter().filter(|s| **s != from) {
                match (&mask, *to) {
                    (Some(m), Spot::Mask(id)) => {
                        let old = self.layer_of_mut(*to).and_then(|l| l.mask_mut(id));
                        old.into_iter().for_each(|old| *old = Mask { id, ..m.clone() });
                    }
                    _ => self.cover_mut(*to).into_iter().for_each(|c| *c = cover.clone()),
                }
            }
        }
    }

    /// The mask in `spot` with a number that others can take, so that they are one.
    pub fn link(&mut self, spot: Spot) -> Option<Cover> {
        let new = self.new_id();
        let cover = self.cover_mut(spot)?;
        if cover.link == 0 {
            cover.link = new;
        }
        Some(cover.clone())
    }
}

fn mask_of(p: &Project, spot: Spot) -> Option<&Mask> {
    let Spot::Mask(id) = spot else { return None };
    p.layer_of(spot)?.mask(id)
}

fn is_in_itself(p: &Project, id: u64) -> bool {
    let last = p.parents(id).last().copied().unwrap_or(id);
    p.layer(last).is_some_and(|l| l.parent.is_some_and(|up| p.layer(up).is_some()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;

    fn three() -> (Project, [u64; 3]) {
        let mut p = Project::default();
        let ids = [0; 3].map(|_| p.add_layers(vec![Layer::default()], None).unwrap());
        (p, ids)
    }

    fn order(p: &Project) -> Vec<u64> {
        p.layers.iter().map(|l| l.id).collect()
    }

    #[test]
    fn layers_go_into_groups_and_out_again() {
        let (mut p, [a, b, c]) = three();
        let g = p.group_layers(&[a, b]).unwrap();
        assert_eq!(order(&p), [a, b, g, c]);
        assert_eq!((p.layer(a).unwrap().parent, p.layer(c).unwrap().parent), (Some(g), None));
        p.move_layers(&[c], (a, Where::Under));
        assert_eq!((order(&p), p.parents(c)), (vec![c, a, b, g], vec![g]));
        p.move_layers(&[g], (a, Where::Over));
        assert_eq!(order(&p), [c, a, b, g], "not into itself");
        p.move_layers(&[c], (g, Where::Under));
        assert_eq!((order(&p), p.parents(c)), (vec![c, a, b, g], vec![]));
        let outer = p.group_layers(&[g, c]).unwrap();
        assert_eq!((order(&p), p.parents(a)), (vec![c, a, b, g, outer], vec![g, outer]));
        let copy = p.add_layers(p.block(outer), Some(outer)).unwrap();
        assert_eq!((p.layers.len(), p.block(copy).len()), (10, 5));
        p.delete_layers(&[copy]);
        p.ungroup(outer);
        p.ungroup(g);
        assert_eq!((order(&p), p.parents(a)), (vec![c, a, b], vec![]));
    }

    #[test]
    fn a_loop_in_a_file_is_broken() {
        let (mut p, [a, b, _]) = three();
        for (id, up) in [(a, b), (b, a)] {
            let l = p.layer_mut(id).unwrap();
            (l.kind, l.parent) = (crate::LayerKind::Group, Some(up));
        }
        p.tidy();
        assert_eq!(p.layers.len(), 3);
    }

    #[test]
    fn linked_masks_follow_each_other() {
        let (mut p, [a, b, _]) = three();
        let same = p.link(Spot::Master(a)).unwrap();
        *p.cover_mut(Spot::Master(b)).unwrap() = same;
        let mut store = Store::new(p);
        store.edit("x", |p| p.layer_mut(b).unwrap().master.density = 0.25);
        assert_eq!(store.get().layer(a).unwrap().master.density, 0.25);
        store.edit("x", |p| p.layer_mut(b).unwrap().master.link = 0);
        let (first, second) = (store.get().layer(a).unwrap(), store.get().layer(b).unwrap());
        assert_eq!([first.master.link, second.master.link], [0, 0], "one alone is not linked");
        assert_eq!(first.master.density, 0.25);
    }
}
