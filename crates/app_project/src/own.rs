//! What he keeps from a layer to use on others: its smart masks and filters. Nothing that belongs to one model.

use crate::{Filter, Layer, Mask, MaskKind, Project};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OwnRecipe {
    pub name: String,
    pub masks: Vec<Mask>,
    pub mask_invert: bool,
    pub mask_filters: Vec<Filter>,
    pub filters: Vec<Filter>,
}

/// What is painted, and what lies on one place or one part, says nothing on another model.
fn fits_all(m: &Mask) -> bool {
    !m.is_painted() && !m.kind.is_shape() && m.kind != MaskKind::Part
}

fn bare(f: &Filter) -> Filter {
    Filter { id: 0, cover: Default::default(), ..f.clone() }
}

impl OwnRecipe {
    /// None when there is nothing to keep.
    pub fn of(layer: &Layer, name: &str) -> Option<Self> {
        let of = |m: &Mask| {
            // How soft and how strong it is belongs to it, strokes and links do not.
            let cover = crate::Cover { strokes: Vec::new(), black: false, clear: false, link: 0, ..m.cover.clone() };
            Mask { id: 0, cover, ..m.clone() }
        };
        let out = Self {
            name: name.to_owned(),
            masks: layer.masks.iter().filter(|m| fits_all(m)).map(of).collect(),
            mask_invert: layer.mask_invert,
            mask_filters: layer.mask_filters.iter().map(bare).collect(),
            filters: layer.filters.iter().map(bare).collect(),
        };
        (!out.masks.is_empty() || !out.mask_filters.is_empty() || !out.filters.is_empty()).then_some(out)
    }

    /// Lays it over what the layer has. A group has no filters of its own.
    pub fn put_on(&self, project: &mut Project, layer: u64) {
        let masks: Vec<Mask> = self.masks.iter().map(|m| Mask { id: project.new_id(), ..m.clone() }).collect();
        let mut new = |all: &[Filter]| -> Vec<Filter> {
            all.iter().map(|f| Filter { id: project.new_id(), ..f.clone() }).collect()
        };
        let (mask_filters, filters) = (new(&self.mask_filters), new(&self.filters));
        let Some(l) = project.layer_mut(layer) else { return };
        if l.masks.is_empty() && !masks.is_empty() {
            l.mask_invert = self.mask_invert;
        }
        l.masks.extend(masks);
        l.mask_filters.extend(mask_filters);
        if !l.is_group() {
            l.filters.extend(filters);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FilterKind;

    #[test]
    fn keeps_what_fits_all_models() {
        let mut p = Project::default();
        let painted = Mask::painted();
        let shape = Mask { kind: MaskKind::Circle, ..Mask::default() };
        let dust = Mask { kind: MaskKind::Dust, amount: 0.7, ..Mask::default() };
        let layer = Layer {
            masks: vec![painted.clone(), shape, dust],
            filters: vec![Filter::new(FilterKind::Blur)],
            ..Layer::default()
        };
        let own = OwnRecipe::of(&layer, "Mine").expect("something");
        assert_eq!(own.masks.len(), 1);
        assert!(OwnRecipe::of(&Layer { masks: vec![painted], ..Layer::default() }, "None").is_none());
        // It comes back from a file as it was.
        let text = serde_json::to_string(&own).expect("text");
        assert_eq!(serde_json::from_str::<OwnRecipe>(&text).expect("read"), own);
        let id = p.add_layers(vec![Layer::default()], None).expect("a layer");
        own.put_on(&mut p, id);
        own.put_on(&mut p, id);
        let l = p.layer(id).expect("it");
        assert_eq!((l.masks.len(), l.filters.len(), l.masks[0].amount), (2, 2, 0.7));
        assert!(l.masks[0].id != l.masks[1].id && l.masks[0].id != 0);
    }
}
