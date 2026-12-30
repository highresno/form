//! Masks painted by hand, on a real card or one made of software. Without any card nothing is tried.
#![allow(clippy::unwrap_used)]
use app_engine::{Engine, Seen, alone};
use app_mesh::Bvh;
use app_project::*;
use std::sync::Arc;
use std::time::Duration;

struct Bench {
    engine: Engine,
    project: Project,
    model: Model,
    /// How much of the map the model takes.
    used: f32,
}

/// A small model with small maps and one red layer.
fn bench() -> Option<Bench> {
    let mut engine = Engine::new(alone()?);
    let model = Model::new(app_mesh::sample(app_mesh::SAMPLES[0])?);
    let mut project = Project::default();
    project.retopo.settings.quads = 300;
    (project.bake.size, project.bake.rays, project.bake.smooth) = (256, 4, 1);
    let tree = Bvh::new(&model.source.points, &model.source.triangles);
    let pieces: Vec<_> =
        (0..model.source.parts.len()).map(|i| Arc::new(app_retopo::Piece::new(&model.source, i))).collect();
    let parts: Vec<_> = Laying::all(&project.retopo, &model, &pieces)
        .iter()
        .map(|l| lay_part(&pieces[l.part as usize], l).map(Arc::new))
        .collect();
    let shape = Shape::put_together(&project.retopo, &model, &model.source, &parts, &[], &tree);
    engine.set_model(&model, &tree);
    engine.set_surface(&Surface::new(shape.mesh, &project, Some(&model.source), &[]));
    engine.start_baking(&project.bake, true);
    while engine.bake_more(Duration::from_secs(1)).is_some_and(|d| d < 1.0) {}
    project.add_layers(vec![Layer { color: [1.0, 0.0, 0.0], ..Layer::default() }], None);
    let mut bench = Bench { engine, project, model, used: 1.0 };
    bench.used = bench.red();
    (bench.used > 0.2).then_some(bench)
}

impl Bench {
    /// How much of the model is red, 0 to 1.
    fn red(&mut self) -> f32 {
        while self.engine.update(&self.project, None, None) {}
        let [color, ..] = self.engine.read_maps().unwrap();
        let all = color.as_chunks::<4>().0;
        // Below lies grey, so green tells how much of it still shows.
        all.iter().map(|p| 1.0 - (f32::from(p[1]) / 158.0).min(1.0)).sum::<f32>() / all.len() as f32 / self.used
    }

    /// A stroke as wide as `part` of the model, through its middle.
    fn stroke(&self, grey: f32, part: f32) -> Arc<Stroke> {
        let [x, y, z] = self.model.middle.to_array();
        let (color, radius) = ([grey; 3], self.model.size * part);
        Arc::new(Stroke { color, radius, hardness: 0.9, flow: 1.0, points: vec![[x, y, z, 1.0]], ..Stroke::default() })
    }

    fn master(&mut self) -> &mut Cover {
        &mut self.project.layers[0].master
    }
}

#[test]
fn the_master_hides_shows_and_follows_its_values() {
    let Some(mut b) = bench() else { return };
    b.master().fill(true);
    assert!(b.red() < 0.02, "black hides all");
    b.master().density = 0.5;
    assert!((b.red() - 0.5).abs() < 0.03, "half as dense");
    *b.master() = Cover::default();
    let (black, white) = (b.stroke(0.0, 0.3), b.stroke(1.0, 0.3));
    b.master().strokes.push(black);
    let hidden = 1.0 - b.red();
    assert!(hidden > 0.02 && hidden < 0.98, "a stroke hides a part: {hidden}");
    b.master().expand = 0.03;
    let less = 1.0 - b.red();
    b.master().expand = -0.03;
    let more = 1.0 - b.red();
    assert!(less < hidden && hidden < more, "{less} {hidden} {more}");
    (b.master().expand, b.master().invert) = (0.0, true);
    assert!((b.red() - hidden).abs() < 0.02, "turned around");
    b.master().invert = false;
    b.master().feather = 0.05;
    assert!((1.0 - b.red() - hidden).abs() < 0.1, "soft, but as large");
    b.master().feather = 0.0;
    b.master().strokes.push(white);
    assert!(b.red() > 0.97, "white shows it again");
    b.master().on = false;
    b.master().fill(true);
    b.master().on = false;
    assert!(b.red() > 0.98, "a mask that is off hides nothing");
}

#[test]
fn one_mask_can_be_seen_alone() {
    let Some(mut b) = bench() else { return };
    let id = b.project.layers[0].id;
    b.master().black = true;
    let seen = Some(Seen::One(Spot::Master(id)));
    while b.engine.update(&b.project, None, seen) {}
    assert!(b.engine.thumb(Spot::Master(id)).is_some());
}

#[test]
fn a_painted_mask_in_the_list_adds_and_takes_away() {
    let Some(mut b) = bench() else { return };
    let part = |b: &mut Bench, masks: Vec<Mask>| {
        b.project.layers[0].masks = masks.into_iter().zip(100..).map(|(m, id)| Mask { id, ..m }).collect();
        b.red()
    };
    let (black, white) = (b.stroke(0.0, 0.3), b.stroke(1.0, 0.3));
    let painted = |s: &[&Arc<Stroke>]| {
        let mut m = Mask::painted();
        m.cover.strokes = s.iter().map(|s| (*s).clone()).collect();
        m
    };
    let mut nothing = Mask::painted();
    nothing.cover.fill(true);
    assert!(part(&mut b, vec![nothing.clone()]) < 0.02, "black hides all");
    let shown = part(&mut b, vec![nothing.clone(), painted(&[&white])]);
    assert!(shown > 0.02 && shown < 0.98, "white adds a part: {shown}");
    let hidden = 1.0 - part(&mut b, vec![painted(&[&black])]);
    assert!((hidden - shown).abs() < 0.02, "black takes the same away: {hidden} {shown}");
    assert!(part(&mut b, vec![painted(&[&white]), nothing.clone()]) < 0.02, "the upper one wins");
    let erase = Arc::new(Stroke { erase: true, ..(*white).clone() });
    assert!(part(&mut b, vec![painted(&[&black, &erase])]) > 0.97, "erased, it is see-through again");
    let mut half = painted(&[&white]);
    half.cover.density = 0.5;
    let half = part(&mut b, vec![nothing.clone(), half]);
    assert!((half - shown / 2.0).abs() < 0.02, "half as dense");
    let mut large = painted(&[&white]);
    large.cover.expand = 0.03;
    assert!(part(&mut b, vec![nothing.clone(), large]) > shown + 0.01, "its edge moved out");
    let mut turned = painted(&[&white]);
    turned.cover.invert = true;
    assert!((1.0 - part(&mut b, vec![turned]) - shown).abs() < 0.02, "turned around");
    // A smart mask below keeps what the painted one leaves alone.
    let noise = Mask { kind: MaskKind::Noise, ..Mask::default() };
    let alone = part(&mut b, vec![noise.clone()]);
    let both = part(&mut b, vec![noise.clone(), painted(&[&white])]);
    assert!(both > alone + 0.01, "{alone} {both}");
    let thin = Mask { cover: Cover { density: 0.0, ..Cover::default() }, ..noise };
    assert!(part(&mut b, vec![thin]) > 0.98, "a smart mask with no density hides nothing");
}

#[test]
fn a_filter_works_where_its_mask_is_white() {
    let Some(mut b) = bench() else { return };
    let levels = |cover: Cover| {
        let mut f = Filter { id: 200, cover, ..Filter::new(FilterKind::Contrast) };
        f.values = [0.0, 1.0, 0.0, 0.0];
        f
    };
    b.project.layers[0].filters = vec![levels(Cover::default())];
    assert!(b.red() < 0.05, "all of it is lighter");
    let mut cover = Cover::default();
    cover.fill(true);
    b.project.layers[0].filters = vec![levels(cover.clone())];
    assert!(b.red() > 0.98, "black: nothing happens");
    cover.strokes = vec![b.stroke(1.0, 0.3)];
    b.project.layers[0].filters = vec![levels(cover)];
    let red = b.red();
    assert!(red > 0.02 && red < 0.98, "only where it is painted: {red}");
}

#[test]
fn groups_and_clipping_hold_layers_back() {
    let Some(mut b) = bench() else { return };
    let red = b.project.layers[0].id;
    let group = b.project.group_layers(&[red]).unwrap();
    assert!(b.red() > 0.98, "a group alone changes nothing");
    b.project.layer_mut(group).unwrap().master.fill(true);
    assert!(b.red() < 0.02, "its mask is for all in it");
    b.project.layer_mut(group).unwrap().master.density = 0.5;
    assert!((b.red() - 0.5).abs() < 0.03, "half");
    *b.project.cover_mut(Spot::Master(group)).unwrap() = Cover::default();
    b.project.layer_mut(group).unwrap().opacity = 0.25;
    assert!((b.red() - 0.25).abs() < 0.03, "a quarter");
    b.project.layer_mut(group).unwrap().opacity = 1.0;
    b.project.layer_mut(group).unwrap().on = false;
    assert!(b.red() < 0.02, "hidden with its group");
    b.project.layer_mut(group).unwrap().on = true;

    // A grey layer that shows on a part of it, in the group below, and the red one clipped to it.
    let grey = Layer { color: [0.62; 3], ..Layer::default() };
    let base = b.project.add_layers_at(vec![grey], Some((red, Where::Under))).unwrap();
    let white = b.stroke(1.0, 0.3);
    let cover = Cover { black: true, strokes: vec![white], ..Cover::default() };
    b.project.layer_mut(base).unwrap().master = cover;
    b.project.layer_mut(red).unwrap().clip = true;
    let part = b.red();
    assert!(part > 0.02 && part < 0.98, "only where the one below is: {part}");
    let outer = b.project.group_layers(&[group]).unwrap();
    assert!((b.red() - part).abs() < 0.01, "groups in groups");
    b.project.layer_mut(base).unwrap().on = false;
    assert!(b.red() < 0.02, "hidden with the one it is clipped to");
    b.project.layer_mut(base).unwrap().on = true;

    // Clipped to a group: where any of its layers is.
    b.project.layer_mut(red).unwrap().on = false;
    let over = Layer { color: [1.0, 0.0, 0.0], clip: true, ..Layer::default() };
    let over = b.project.add_layers(vec![over], Some(outer)).unwrap();
    let on_group = b.red();
    assert!((on_group - part).abs() < 0.02, "{on_group} {part}");
    // Every change after the first builds on what is kept below, and must end the same.
    for opacity in [0.3, 0.8, 1.0] {
        b.project.layer_mut(over).unwrap().opacity = opacity;
        assert!((b.red() - part * opacity).abs() < 0.03);
    }
    b.project.layer_mut(over).unwrap().clip = false;
    assert!(b.red() > 0.98);
}

#[test]
fn an_area_holds_strokes_inside_and_can_be_a_mask() {
    let Some(mut b) = bench() else { return };
    let source = b.model.source.clone();
    let first = &source.parts[0];
    let part = Piece::Surface(vec![[first.first, first.count]]);
    let fill = |b: &mut Bench, area: Area| {
        b.project.select(Some(area));
        let within = b.project.selection;
        *b.master() = Cover::default();
        b.master().fill(true);
        b.master().strokes.push(Arc::new(Stroke::fill([1.0; 3], within)));
        b.red()
    };
    assert!(fill(&mut b, Area::of(Piece::All)) > 0.98, "all of it");
    let one = fill(&mut b, Area::of(part.clone()));
    assert!(one > 0.1 && one < 0.98, "one part: {one}");
    let turned = Area { steps: vec![Some((How::Add, part.clone())), None] };
    let rest = fill(&mut b, turned);
    assert!((one + rest - 1.0).abs() < 0.03, "all but it: {one} {rest}");
    let none = Area { steps: vec![Some((How::Add, part.clone())), Some((How::Take, part.clone()))] };
    assert!(fill(&mut b, none) < 0.02);
    let faces = (first.first..first.first + first.count).map(|t| source.corners(t as usize)).collect();
    let same = fill(&mut b, Area::of(Piece::Faces(faces)));
    assert!((same - one).abs() < 0.03, "the same as loose triangles: {same} {one}");

    // Drawn around the left half, seen from the front.
    let size = b.model.size;
    let clip = glam::Mat4::orthographic_rh(-size, size, -size, size, 0.0, size * 4.0)
        * glam::Mat4::look_to_rh(b.model.middle - glam::Vec3::Y * size * 2.0, glam::Vec3::Y, glam::Vec3::Z);
    let square = |x: f32| [[-x, -1.0], [x, -1.0], [x, 1.0], [-x, 1.0]].map(glam::Vec2::from).to_vec();
    let lasso = |x| Area::of(Piece::Lasso { clip, eye: glam::Vec3::NEG_Y.extend(0.0), line: square(x) });
    let front = fill(&mut b, lasso(1.0));
    let some = fill(&mut b, lasso(0.05));
    assert!(front > 0.2 && front < 0.75, "what is seen from the front: {front}");
    assert!(some > 0.0 && some < front * 0.8, "{some} {front}");

    // Painted inside it, and the mask as an area again.
    b.project.select(Some(Area::of(part)));
    let within = b.project.selection;
    *b.master() = Cover::default();
    b.master().fill(true);
    let mut wide = (*b.stroke(1.0, 3.0)).clone();
    wide.within = within;
    b.master().strokes.push(Arc::new(wide));
    assert!((b.red() - one).abs() < 0.03, "a large brush stays inside");
    for kind in [MaskKind::Painted, MaskKind::Noise] {
        let cover = if kind == MaskKind::Painted { b.master().clone() } else { Cover::default() };
        let mask = Mask { kind, cover, ..Mask::default() };
        let again = fill(&mut b, Area::of(Piece::Mask(Box::new(mask.clone()))));
        *b.master() = Cover::default();
        b.project.layers[0].masks = vec![Mask { id: 900, ..mask }];
        let direct = b.red();
        assert!((again - direct).abs() < 0.03, "{kind:?} {again} {direct}");
        b.project.layers[0].masks.clear();
    }
}

#[test]
fn shapes_lie_where_they_are_put() {
    let Some(mut b) = bench() else { return };
    let (middle, size) = (b.model.middle, b.model.size);
    // As large as can be: it goes through everything that faces it.
    let place = Decal { at: middle, size, reach: 2.0, ..Decal::default() };
    let show = |b: &mut Bench, m: Mask| {
        b.project.layers[0].masks = vec![Mask { id: 900, ..m }];
        b.red()
    };
    let small = Decal { size: size * 0.4, ..place.clone() };
    let of = |kind, place: &Decal| Mask { kind, place: place.clone(), ..Mask::default() };
    let all = show(&mut b, of(MaskKind::Rectangle, &place));
    let square = show(&mut b, of(MaskKind::Rectangle, &small));
    let circle = show(&mut b, of(MaskKind::Circle, &small));
    let six = show(&mut b, of(MaskKind::Polygon, &small));
    let three = show(&mut b, Mask { corners: 3.0, ..of(MaskKind::Polygon, &small) });
    let round = show(&mut b, Mask { round: 1.0, ..of(MaskKind::Rectangle, &small) });
    println!("{all} {square} {circle} {six} {three} {round}");
    assert!(all > square && square > circle && circle > six && six > three && three > 0.0);
    assert!((round - circle).abs() < 0.01, "a square with round corners is a circle");
    let up = show(&mut b, of(MaskKind::Linear, &place));
    let down = show(&mut b, of(MaskKind::Linear, &Decal { turn: 180.0, ..place.clone() }));
    assert!((up + down - 1.0).abs() < 0.03, "{up} {down}");
    let radial = show(&mut b, of(MaskKind::Radial, &place));
    assert!(radial > 0.05 && radial < 0.9);
}

#[test]
fn a_smart_mask_reads_what_the_layers_below_build() {
    let Some(mut b) = bench() else { return };
    b.project.layers[0].masks = vec![Mask { id: 900, breakup: 0.0, ..Mask::default() }];
    let bare = b.red();
    // A plate that sticks out, below the red one.
    let place = Decal { at: b.model.middle, size: b.model.size * 0.4, reach: 2.0, ..Decal::default() };
    let shape = Mask { id: 901, kind: MaskKind::Rectangle, place, ..Mask::default() };
    let mut plate =
        Layer { height: 0.8, channels: [false, false, false, true], masks: vec![shape], ..Layer::default() };
    plate.id = 902;
    b.project.layers.insert(0, plate);
    let index = b.project.layers.len() - 1;
    let read = b.red();
    b.project.layers[index].masks[0].below = false;
    let off = b.red();
    println!("{bare} {read} {off}");
    assert!(read > bare + 0.002, "its edges are worn too");
    assert!((off - bare).abs() < 0.001, "turned off it only reads the model");
}

#[test]
fn painting_begins_without_shade_and_keeps_its_strokes_when_shade_comes() {
    let Some(mut b) = bench() else { return };
    let bake = |b: &mut Bench, full: bool| {
        b.engine.start_baking(&b.project.bake, full);
        while b.engine.bake_more(Duration::from_secs(1)).is_some_and(|d| d < 1.0) {}
    };
    bake(&mut b, false);
    assert!(b.engine.has_maps() && !b.engine.has_light());
    let shade = |b: &mut Bench| {
        let all = b.engine.read_baked(app_engine::Channel::Shade).unwrap();
        all.as_chunks::<4>().0.iter().map(|p| f32::from(p[0])).sum::<f32>() / (all.len() / 4) as f32
    };
    let plain = shade(&mut b);
    let black = b.stroke(0.0, 0.3);
    b.master().strokes.push(black);
    let before = b.red();
    assert!(before < 0.98, "it can be painted: {before}");
    bake(&mut b, true);
    assert!(b.engine.has_light() && shade(&mut b) < plain, "now something lies in the shade");
    assert!((b.red() - before).abs() < 0.005, "and the stroke is where it was");
}

/// A picture as a file, from what was read off the card.
fn png(bytes: &[u8], n: u32) -> Picture {
    let mut file = std::io::Cursor::new(Vec::new());
    let (color, format) = (image::ColorType::Rgba8, image::ImageFormat::Png);
    image::write_buffer_with_format(&mut file, bytes, n, n, color, format).unwrap();
    Picture::new(file.into_inner())
}

#[test]
fn a_map_that_goes_out_and_comes_in_is_the_same_map() {
    let Some(mut b) = bench() else { return };
    let n = b.project.bake.size;
    let read = |b: &mut Bench, c| b.engine.read_baked(c).unwrap();
    let off =
        |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(a, b)| f32::from(a.abs_diff(*b))).sum::<f32>() / a.len() as f32;
    let normal = read(&mut b, app_engine::Channel::BakedNormal);
    let mut turned = normal.clone();
    turned.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[1] = 255 - p[1]);
    let bake = |b: &mut Bench, given: Vec<Given>, full| {
        b.project.bake.given = given;
        b.engine.start_baking(&b.project.bake, full);
        while b.engine.bake_more(Duration::from_secs(1)).is_some_and(|d| d < 1.0) {}
    };
    let given = |kind, flip, picture| Given { kind, name: String::new(), flip, picture };
    bake(&mut b, vec![given(MapKind::Normal, false, png(&normal, n))], false);
    let same = read(&mut b, app_engine::Channel::BakedNormal);
    assert!(off(&normal, &same) < 1.5, "{}", off(&normal, &same));
    bake(&mut b, vec![given(MapKind::Normal, true, png(&turned, n))], false);
    let same = read(&mut b, app_engine::Channel::BakedNormal);
    assert!(off(&normal, &same) < 1.5, "green turned: {}", off(&normal, &same));
    // Shade from a file is there without baking any.
    let grey = png(&[90, 90, 90, 255].repeat((n * n) as usize), n);
    bake(&mut b, vec![given(MapKind::Shade, false, grey)], false);
    let shade = read(&mut b, app_engine::Channel::Shade);
    let there = shade.as_chunks::<4>().0.iter().filter(|p| p[0].abs_diff(90) < 2).count() as f32;
    assert!(there / (n * n) as f32 > 0.3, "{there}");
}
