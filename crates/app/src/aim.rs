//! What he drags from the asset browser onto the model, and where on it that will lie.

use crate::app::App;
use crate::pick::only_within;
use app_engine::Aim;
use app_labels::{label, of};
use app_project::{Layer, Mask, MaskKind, Project};
use app_ui_kit::{plate, tokens};
use egui::{Align2, Color32, Pos2, Rect, TextureId, Ui, Vec2, vec2};

/// How large the picture is while it is carried. The model must be seen under it.
const CARRIED: f32 = 44.0;

/// The number a group has until the project gives it one.
const GROUP: u64 = u64::MAX;

/// Puts layers over all the others, where they were aimed. Several of them come in a group with one mask.
fn put_on(p: &mut Project, name: &str, mut layers: Vec<Layer>, aim: Aim) -> Option<u64> {
    if layers.len() > 1 {
        layers.iter_mut().filter(|l| l.parent.is_none()).for_each(|l| l.parent = Some(GROUP));
        layers.push(Layer { id: GROUP, name: name.to_owned(), is_named: true, ..Layer::group() });
    }
    let top = layers.last_mut()?;
    match aim {
        Aim::Whole => {}
        Aim::Part(part) => top.masks.push(Mask { kind: MaskKind::Part, part, ..Mask::default() }),
        Aim::Picked => top.master = only_within(p.selection),
    }
    let id = p.add_layers(layers, None);
    if aim == Aim::Picked {
        p.select(None);
    }
    id
}

impl App {
    /// Where it would lie if he let go now: on the part under the pointer, on what he has chosen, or on all of it.
    pub fn aim_at(&self, at: Pos2, whole: bool) -> Option<Aim> {
        let d = self.doc.as_ref()?;
        let shaped = d.shaped.as_ref().filter(|s| !s.quick)?;
        let space = self.space_eye.filter(|e| e.rect.contains(at));
        let flat = self.flat_now.filter(|e| e.rect.contains(at));
        if whole {
            return (space.is_some() || flat.is_some()).then_some(Aim::Whole);
        }
        let hit = |at: Pos2| match (space, flat) {
            (Some(eye), _) => shaped.hit(eye.ray(at)),
            (_, Some(eye)) => shaped.from_flat(eye.uv(at)),
            _ => None,
        };
        // Thin things are hard to meet, so right beside them counts too.
        let near = [0.0, 8.0, 16.0].into_iter().flat_map(|far| {
            let around = if far > 0.0 { 8 } else { 1 };
            (0..around).map(move |i| at + Vec2::angled(std::f32::consts::TAU * i as f32 / around as f32) * far)
        });
        let (.., triangle) = near.into_iter().find_map(hit)?;
        if self.has_selection() {
            return Some(Aim::Picked);
        }
        let part = *shaped.surface.mesh.part.get(shaped.face(triangle) as usize)?;
        Some(if d.loaded.model.source.parts.len() > 1 { Aim::Part(part) } else { Aim::Whole })
    }

    pub fn part_name(&self, part: u32) -> Option<String> {
        let parts = &self.doc.as_ref()?.loaded.model.source.parts;
        parts.get(part as usize).map(|p| of("part", &p.name))
    }

    /// The picture beside the pointer, and the name of what it would lie on.
    pub fn carry_card(&self, ui: &Ui, picture: Option<(TextureId, Rect)>, at: Pos2) {
        let place = Rect::from_min_size(at + Vec2::splat(tokens::SPACE_4), Vec2::splat(CARRIED));
        if let Some((id, uv)) = picture {
            let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("carried"));
            let shape = egui::epaint::RectShape::filled(place, tokens::RADIUS, Color32::WHITE).with_texture(id, uv);
            ui.ctx().layer_painter(layer).add(shape);
        }
        let words = match self.aim {
            None => return,
            Some(Aim::Whole) => label("aim.whole").to_owned(),
            Some(Aim::Picked) => label("aim.picked").to_owned(),
            Some(Aim::Part(n)) => self.part_name(n).unwrap_or_default(),
        };
        let beside = place.right_center() + vec2(tokens::SPACE_1, 0.0);
        plate(ui, beside, Align2::LEFT_CENTER, None, &words, tokens::TEXT);
    }

    /// He let go of it.
    pub fn put_layers(&mut self, name: &str, layers: Vec<Layer>, aim: Aim) {
        let mut id = None;
        self.edit("done.preset", |p| id = put_on(p, name, layers, aim));
        self.choose_layer(id);
        if let (Some(id), Aim::Part(_)) = (id, aim) {
            self.open_layers.insert(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_project::{Area, Piece, Spot};

    fn project() -> Project {
        let mut p = Project::default();
        p.add_layers(vec![Layer::paint(), Layer::paint()], None);
        p
    }

    #[test]
    fn one_layer_is_held_on_the_part() {
        let mut p = project();
        let own = Mask { kind: MaskKind::Dust, ..Mask::default() };
        let id = put_on(&mut p, "Dust", vec![Layer { masks: vec![own], ..Layer::default() }], Aim::Part(3));
        let top = p.layers.last().unwrap();
        assert_eq!((Some(top.id), p.layers.len()), (id, 3));
        assert_eq!(
            top.masks.iter().map(|m| (m.kind, m.part)).collect::<Vec<_>>(),
            [(MaskKind::Dust, 0), (MaskKind::Part, 3)]
        );
    }

    #[test]
    fn a_whole_look_comes_in_a_group_with_one_mask() {
        let mut p = project();
        let id = put_on(&mut p, "Steel", vec![Layer::default(), Layer::default()], Aim::Part(1)).unwrap();
        let group = p.layers.last().unwrap();
        assert!(group.is_group() && group.id == id && group.masks.len() == 1);
        assert_eq!(p.layers.iter().filter(|l| l.parent == Some(id)).count(), 2);
        assert!(p.layers.iter().filter(|l| l.parent == Some(id)).all(|l| l.masks.is_empty()));
    }

    #[test]
    fn what_he_has_chosen_becomes_the_mask() {
        let mut p = project();
        p.select(Some(Area::of(Piece::All)));
        let chosen = p.selection;
        let id = put_on(&mut p, "Rust", vec![Layer::default()], Aim::Picked).unwrap();
        assert_eq!(p.selection, None);
        let master = p.cover(Spot::Master(id)).unwrap();
        assert!(master.black && master.strokes[0].within == chosen && p.areas.len() == 1);
    }

    #[test]
    fn on_the_whole_model_there_is_no_mask() {
        let mut p = project();
        p.select(Some(Area::of(Piece::All)));
        let id = put_on(&mut p, "Rust", vec![Layer::default()], Aim::Whole).unwrap();
        let l = p.layer(id).unwrap();
        assert!(l.masks.is_empty() && l.master.is_white() && p.selection.is_some());
    }
}
