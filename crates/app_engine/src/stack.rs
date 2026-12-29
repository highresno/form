//! The layers. Each is made alone: what it is made of, its mask, its filters. Then it is laid on what is below.

use crate::gpu::Give;
use crate::{CONTENT, Engine, FINISHED, MASK, Pictures, Tex};
use app_project::{Cover, Filter, FilterKind, Layer, LayerKind, Mask, MaskKind, MaskMode, PatternKind, Spot};
use std::collections::HashMap;
use std::sync::Arc;

type Three = [Tex; 3];

#[derive(Default)]
pub struct Stack {
    pub out: Option<Three>,
    /// One mask alone.
    pub solo: Option<Tex>,
    /// What was last laid together, with how far the strokes had come.
    last: Vec<(Layer, u64, Place)>,
    last_solo: Option<Seen>,
    is_made: bool,
    /// Everything below the layer he works on, so that a drag only does what is above.
    below: Option<(usize, So)>,
    pub thumbs: HashMap<Spot, Tex>,
    /// Counts every change of the strokes.
    pub version: u64,
    /// Counts every time the maps were made.
    pub made: u64,
    spare: Vec<Tex>,
}

impl Stack {
    pub fn forget(&mut self) {
        let (version, made) = (self.version + 1, self.made + 1);
        *self = Self { version, made, thumbs: std::mem::take(&mut self.thumbs), ..Self::default() };
    }
}

/// How a layer lies among the others.
#[derive(Clone, Debug, Default, PartialEq)]
struct Place {
    /// It, the groups it is in and what it is clipped to are all on.
    shows: bool,
    is_clipped: bool,
    /// Others are clipped to it.
    is_base: bool,
    /// The groups that begin with it, the outermost first, and whether others are clipped to them.
    opens: Vec<(u64, bool)>,
}

fn places(layers: &[Layer]) -> Vec<Place> {
    let mut out: Vec<Place> = layers.iter().map(|l| Place { shows: l.on, ..Place::default() }).collect();
    // The last layer in each group that is not clipped, and those that lie over it.
    let mut bases: HashMap<Option<u64>, usize> = HashMap::new();
    for (i, l) in layers.iter().enumerate() {
        match bases.get(&l.parent).copied().filter(|_| l.clip) {
            Some(base) => {
                out[base].is_base = true;
                out[i].is_clipped = true;
                out[i].shows &= layers[base].on;
            }
            None => drop(bases.insert(l.parent, i)),
        }
    }
    // A group lies over all that is in it, so from the top all is known about it when they come.
    for i in (0..layers.len()).rev() {
        if let Some(group) = layers[i].parent.and_then(|p| layers.iter().position(|l| l.id == p)) {
            out[i].shows &= out[group].shows;
        }
    }
    let mut open: Vec<u64> = Vec::new();
    for i in 0..layers.len() {
        if layers[i].is_group() && open.last() == Some(&layers[i].id) {
            open.pop();
        }
        let mut new = Vec::new();
        let mut now = layers[i].parent.filter(|p| !open.contains(p));
        while let Some(at) = now.and_then(|p| layers.iter().position(|l| l.id == p)).filter(|at| *at > i) {
            if new.len() > layers.len() {
                break;
            }
            new.insert(0, (layers[at].id, out[at].is_base));
            now = layers[at].parent.filter(|p| !open.contains(p));
        }
        open.extend(new.iter().map(|(id, _)| *id));
        out[i].opens = new;
    }
    out
}

/// A group that is being made: what was there before it, how much its layers cover, and what they are clipped to.
#[derive(Clone, Default)]
struct Level {
    group: u64,
    before: Option<Three>,
    covered: Option<Tex>,
    base: Option<Tex>,
}

/// How far the layers have come.
#[derive(Clone)]
struct So {
    /// Something in it may stick out from the surface.
    is_raised: bool,
    now: Three,
    levels: Vec<Level>,
}

impl So {
    fn has(&self, t: &Tex) -> bool {
        let is = |own: &Tex| own.texture == t.texture;
        self.now.iter().any(is)
            || self.levels.iter().any(|l| l.before.iter().flatten().chain(&l.covered).chain(&l.base).any(is))
    }
}

/// Which mask is wanted alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    /// All the masks of a layer together.
    Whole(u64),
    /// White where it hides nothing.
    One(Spot),
    /// The same, but grey where nothing is painted.
    Alone(Spot),
}

/// What the filter shader does with masks alone.
const EXPAND: u32 = 30;
const LEVEL: u32 = 31;

impl Seen {
    fn is_in(self, l: &Layer) -> bool {
        match self {
            Self::Whole(id) => l.id == id,
            Self::One(spot) | Self::Alone(spot) => l.cover(spot).is_some(),
        }
    }
}

/// How a mask is laid on those below it, besides the modes he can choose.
const OVER: f32 = 4.0;
const UNION: f32 = 5.0;
/// The kind of a mask that has been made already.
const READY: f32 = 100.0;

fn yes(b: bool) -> f32 {
    f32::from(u8::from(b))
}

/// Everything a pass over one layer is given.
struct Work<'a> {
    numbers: [f32; 64],
    under: &'a Three,
    pictures: Option<Arc<Pictures>>,
    /// Shade, edges and normal with what the layers below build up, for masks that read them.
    built: Option<[Tex; 2]>,
}

impl Engine {
    fn spare(&mut self, n: u32, format: wgpu::TextureFormat) -> Tex {
        let found = self.stack.spare.iter().position(|t| t.texture.format() == format && t.texture.width() == n);
        match found {
            Some(i) => self.stack.spare.swap_remove(i),
            None => self.gpu.square(n, format),
        }
    }

    fn three(&mut self, n: u32) -> Three {
        CONTENT.map(|f| self.spare(n, f))
    }

    fn layer_pass(
        &self,
        e: &mut wgpu::CommandEncoder,
        pass: &crate::Pass,
        to: &[&wgpu::TextureView],
        work: &Work,
        own: [&Tex; 3],
        mask: &Tex,
        one: &[f32],
    ) {
        let Some(maps) = &self.maps else { return };
        let mut all = [0.0; 32];
        all.iter_mut().zip(one).for_each(|(a, b)| *a = *b);
        let none = [&self.white, &self.grey, &self.white];
        let p = work.pictures.as_ref().map_or(none, |p| [&p.color, &p.normal, &p.matter]);
        self.gpu.run(
            e,
            pass,
            to,
            &[
                Give::Numbers(&work.numbers),
                Give::Picture(&work.built.as_ref().map_or(&maps.normal, |b| &b[1]).view),
                Give::Picture(&work.built.as_ref().map_or(&maps.light, |b| &b[0]).view),
                Give::Picture(&maps.place.view),
                Give::Picture(&work.under[0].view),
                Give::Picture(&work.under[1].view),
                Give::Picture(&work.under[2].view),
                Give::Picture(&own[0].view),
                Give::Picture(&own[1].view),
                Give::Picture(&own[2].view),
                Give::Picture(&mask.view),
                Give::Picture(&p[0].view),
                Give::Picture(&p[1].view),
                Give::Picture(&p[2].view),
                Give::Sampler(&self.tiled),
                Give::Numbers(&all),
            ],
        );
    }

    /// The finest level of a tiled picture that the map can show.
    fn level(&self, picture: &Tex, tiles: f32) -> f32 {
        let pixel = self.maps.as_ref().map_or(1.0, |m| m.pixel);
        (picture.size()[0] as f32 * tiles * 0.5 * pixel).max(1.0).log2()
    }

    fn numbers(&self, l: &Layer, pictures: Option<&Pictures>, first: bool) -> [f32; 64] {
        let maps_pixel = self.maps.as_ref().map_or(1.0, |m| m.pixel);
        let z = self.ground.as_ref().map_or([-1.0, 1.0], |g| g.z);
        let p = &l.pattern;
        let tiles = l.picture_scale.max(0.01) * 2.0;
        let level = pictures.map_or(0.0, |p| self.level(&p.color, tiles));
        // A height of one is a hundredth of the model. A tile is a `tiles` part of it.
        let relief = pictures.map_or(0.0, |p| p.depth * 100.0 / tiles);
        let mut n = [0.0; 64];
        n[..3].copy_from_slice(&l.color);
        n[3] = l.kind.number() as f32;
        n[4..8].copy_from_slice(&[l.roughness, l.metallic, l.height, l.opacity]);
        n[8..12].copy_from_slice(&[l.vary, l.grain, l.rim, l.seed as f32]);
        n[12..16].copy_from_slice(&l.channels.map(yes));
        n[16..20].copy_from_slice(&[p.kind.number() as f32, p.scale * p.kind.tiles(), p.amount, p.relief]);
        n[20..23].copy_from_slice(&p.color);
        n[23] = p.seed as f32;
        for more in &l.more_patterns {
            if (1..=3).contains(&more.channel) && more.kind != PatternKind::None {
                let at = 24 + (more.channel as usize - 1) * 4;
                let kind = (more.kind.number() + (more.seed % 64) * 32) as f32;
                n[at..at + 4].copy_from_slice(&[kind, more.scale * more.kind.tiles(), more.range[0], more.range[1]]);
            }
        }
        n[36..40].copy_from_slice(&[tiles, level, yes(pictures.is_some()), relief]);
        if let (Some(d), Some(ground)) = (&l.decal, &self.ground) {
            let ([right, up, _], sides, at) = (d.axes(), d.sides() * ground.fit.scale, ground.fit.point(d.at));
            let times = d.times();
            let (level, relief) = pictures.map_or((0.0, 0.0), |p| {
                let pixels = p.color.size()[0] as f32 * times.x / sides.x;
                ((pixels * maps_pixel).max(1.0).log2(), p.depth * sides.x / times.x * 50.0)
            });
            n[36..40].copy_from_slice(&[0.0, level, yes(pictures.is_some()), relief]);
            n[48..52].copy_from_slice(&[at.x, at.y, at.z, d.depth() * ground.fit.scale]);
            n[52..56].copy_from_slice(&[right.x, right.y, right.z, sides.x / 2.0]);
            n[56..60].copy_from_slice(&[up.x, up.y, up.z, sides.y / 2.0]);
            n[60..64].copy_from_slice(&[times.x, times.y, yes(d.repeats[0]), yes(d.repeats[1])]);
        }
        n[40..44].copy_from_slice(&[l.blend.number() as f32, yes(first), z[0], z[1]]);
        n[45] = maps_pixel;
        n
    }

    fn filter(
        &mut self,
        e: &mut wgpu::CommandEncoder,
        f: &Filter,
        own: &mut [Tex; 2],
        is_mask: bool,
        solo: Option<Seen>,
        n: u32,
    ) {
        let spot = Spot::Filter(f.id);
        let cover = self.covered(e, spot, &f.cover, n);
        self.show_mask(e, spot, cover.as_ref(), solo, n);
        if f.on && f.opacity > 0.0 {
            self.filter_as(e, f, f.kind.number(), cover.as_ref(), own, is_mask, n);
        }
        self.give_back(cover);
    }

    /// `kind`: a number of the shader, which has some more that are not on any list.
    fn filter_as(
        &mut self,
        e: &mut wgpu::CommandEncoder,
        f: &Filter,
        kind: u32,
        limit: Option<&Tex>,
        own: &mut [Tex; 2],
        is_mask: bool,
        n: u32,
    ) {
        let pixel = self.maps.as_ref().map_or(1.0, |m| m.pixel);
        let before = [own[0].clone(), own[1].clone()];
        let passes = if kind == FilterKind::Blur.number() { 2 } else { 1 };
        for pass in 0..passes {
            let mut numbers = [0.0; 24];
            numbers[..4].copy_from_slice(&f.values);
            // Two halves of a blur are mixed in as one.
            numbers[4..8].copy_from_slice(&[kind as f32, f.opacity, f.seed as f32, pass as f32]);
            f.colors.iter().enumerate().for_each(|(i, c)| numbers[8 + i * 4..11 + i * 4].copy_from_slice(c));
            numbers[20..22].copy_from_slice(&[pixel, yes(is_mask)]);
            let to = if is_mask {
                [self.spare(n, MASK), self.black.clone()]
            } else {
                [self.spare(n, CONTENT[0]), self.spare(n, CONTENT[1])]
            };
            let Some(maps) = &self.maps else { return };
            let views: Vec<&wgpu::TextureView> = to.iter().take(if is_mask { 1 } else { 2 }).map(|t| &t.view).collect();
            let shader = if is_mask { &self.p.on_mask } else { &self.p.on_content };
            self.gpu.run(
                e,
                shader,
                &views,
                &[
                    Give::Numbers(&numbers),
                    Give::Picture(&own[0].view),
                    Give::Picture(&own[1].view),
                    Give::Picture(&maps.normal.view),
                    Give::Picture(&maps.place.view),
                    Give::Picture(&limit.unwrap_or(&self.white).view),
                ],
            );
            let old = std::mem::replace(own, to);
            if pass > 0 {
                self.give_back(old);
            }
        }
        self.give_back(before);
    }

    fn give_back(&mut self, all: impl IntoIterator<Item = Tex>) {
        for t in all {
            // What is painted stays with the one that has it.
            if t.texture.width() > 1
                && t.texture.format() != wgpu::TextureFormat::R8Unorm
                && self.stack.spare.len() < 16
            {
                self.stack.spare.push(t);
            }
        }
    }

    /// A painted mask with its edge moved and softened. None: it hides nothing.
    fn covered(&mut self, e: &mut wgpu::CommandEncoder, spot: Spot, c: &Cover, n: u32) -> Option<Tex> {
        if !c.on || c.density <= 0.0 {
            return None;
        }
        let painted = self.painted_on(spot).cloned();
        if painted.is_none() && c.is_white() {
            return None;
        }
        let first = if c.black { self.black.clone() } else { self.white.clone() };
        let own = painted.unwrap_or_else(|| self.wide(e, &first, n));
        Some(self.edged(e, own, c, c.invert, 1.0, true, n))
    }

    /// The edge of a mask moved out and softened, and how dense it is: `none` is where it goes when it is thin.
    fn edged(
        &mut self,
        e: &mut wgpu::CommandEncoder,
        first: Tex,
        c: &Cover,
        invert: bool,
        none: f32,
        is_mask: bool,
        n: u32,
    ) -> Tex {
        let mut own = [first, self.black.clone()];
        let step = |values: [f32; 4]| Filter { values, ..Filter::new(FilterKind::Blur) };
        if invert {
            self.filter_as(e, &step([1.0, 1.0, none, 0.0]), LEVEL, None, &mut own, is_mask, n);
        }
        if c.expand != 0.0 {
            self.filter_as(e, &step([c.expand * 2.0, 0.0, 0.0, 0.0]), EXPAND, None, &mut own, is_mask, n);
        }
        if c.feather > 0.0 {
            // The blur reaches a fifth of its value squared.
            let far = (c.feather * 10.0).sqrt();
            self.filter_as(e, &step([far, 0.0, 0.0, 0.0]), FilterKind::Blur.number(), None, &mut own, is_mask, n);
        }
        if c.density < 1.0 {
            self.filter_as(e, &step([0.0, c.density, none, 0.0]), LEVEL, None, &mut own, is_mask, n);
        }
        let [out, rest] = own;
        self.give_back([rest]);
        out
    }

    /// One mask laid over another, and the first turned around if asked for.
    fn both(&mut self, e: &mut wgpu::CommandEncoder, a: &Tex, b: &Tex, invert: bool, work: &Work, n: u32) -> Tex {
        let thin = [a, b].map(|t| t.texture.width() == 1);
        let [a, b] = [a, b].map(|t| self.wide(e, t, n));
        let to = self.spare(n, MASK);
        let mut one = [0.0; 16];
        one[0] = yes(invert);
        self.layer_pass(e, &self.p.mask_paint, &[&to.view], work, [&b, &self.black, &self.black], &a, &one);
        self.give_back([a, b].into_iter().zip(thin).filter_map(|(t, thin)| thin.then_some(t)));
        to
    }

    /// The mask of a layer: all that makes it, and its filters. The master is not in it.
    fn mask(&mut self, e: &mut wgpu::CommandEncoder, l: &Layer, work: &Work, solo: Option<Seen>, n: u32) -> Tex {
        let mut now = self.white.clone();
        let mut is_first = true;
        for m in &l.masks {
            let own = if m.is_painted() { self.hand_made(e, m, n) } else { self.made_from_maps(e, m, work, n) };
            let spot = Spot::Mask(m.id);
            let (grey, white) = (self.grey.clone(), self.white.clone());
            let flat = match &own {
                Some(own) if m.is_painted() => Some(self.laid(e, &grey, own, OVER, work, n)),
                None if m.is_painted() => Some(self.wide(e, &grey, n)),
                _ => own.clone(),
            };
            self.show_mask(e, spot, flat.as_ref(), solo, n);
            if solo == Some(Seen::One(spot)) && m.is_painted() {
                let flat = own.as_ref().map_or(white.clone(), |own| self.laid(e, &white, own, OVER, work, n));
                self.keep_solo(e, &flat, n);
            }
            if m.is_painted() {
                self.give_back(flat);
            }
            if !m.is_on() {
                self.give_back(own);
                continue;
            }
            let Some(own) = own else {
                // The picture is gone. What it held back stays away.
                if m.kind == MaskKind::Library && m.mode == MaskMode::Multiply {
                    now = self.black.clone();
                    is_first = false;
                }
                continue;
            };
            let mode = if m.is_painted() { OVER } else { m.mode.number() as f32 };
            if is_first && !m.is_painted() && matches!(m.mode, MaskMode::Add | MaskMode::Max) {
                now = self.black.clone();
            }
            is_first = false;
            let to = self.laid(e, &now, &own, mode, work, n);
            self.give_back([std::mem::replace(&mut now, to), own]);
        }
        if l.mask_invert || now.texture.width() == 1 {
            let next = self.both(e, &now, &self.white.clone(), l.mask_invert, work, n);
            self.give_back([std::mem::replace(&mut now, next)]);
        }
        for f in &l.mask_filters {
            let mut own = [now, self.black.clone()];
            self.filter(e, f, &mut own, true, solo, n);
            let [next, _] = own;
            now = next;
        }
        now
    }

    /// One mask laid on what is below it.
    fn laid(&mut self, e: &mut wgpu::CommandEncoder, under: &Tex, own: &Tex, mode: f32, work: &Work, n: u32) -> Tex {
        let from = self.wide(e, under, n);
        let to = self.spare(n, MASK);
        let mut one = [0.0; 16];
        (one[4], one[6]) = (READY, mode);
        self.layer_pass(e, &self.p.mask_one, &[&to.view], work, [own, &self.black, &self.black], &from, &one);
        if under.texture.width() == 1 {
            self.give_back([from]);
        }
        to
    }

    /// A mask that is in no layer. `painted`: its strokes, if it is made of them.
    pub(crate) fn mask_picture(&mut self, m: &Mask, painted: Option<Tex>) -> Option<Tex> {
        let n = self.maps.as_ref()?.size;
        let blank = self.black_three();
        let work =
            Work { numbers: self.numbers(&Layer::default(), None, false), under: &blank, pictures: None, built: None };
        let mut e = self.gpu.begin();
        let out = if !m.is_painted() {
            self.made_from_maps(&mut e, m, &work, n)
        } else {
            let first = painted.unwrap_or_else(|| if m.cover.black { self.black.clone() } else { self.white.clone() });
            if first.texture.format() == wgpu::TextureFormat::R8Unorm {
                Some(self.edged(&mut e, first, &m.cover, m.is_inverted(), 1.0, true, n))
            } else if first.texture.width() == 1 {
                let first = self.wide(&mut e, &first, n);
                Some(self.edged(&mut e, first, &m.cover, m.is_inverted(), 1.0, true, n))
            } else {
                let own = self.spare(n, CONTENT[0]);
                self.gpu.copy(&mut e, &first, &own);
                let own = self.edged(&mut e, own, &m.cover, m.is_inverted(), 0.0, false, n);
                Some(self.laid(&mut e, &self.white.clone(), &own, OVER, &work, n))
            }
        };
        self.gpu.end(e);
        out
    }

    /// What is painted in the list, with its own cover. None: nothing is.
    fn hand_made(&mut self, e: &mut wgpu::CommandEncoder, m: &Mask, n: u32) -> Option<Tex> {
        let painted = self.painted_on(Spot::Mask(m.id))?.clone();
        // He may paint on this picture still, so another is given on.
        let first = self.spare(n, CONTENT[0]);
        self.gpu.copy(e, &painted, &first);
        Some(self.edged(e, first, &m.cover, m.is_inverted(), 0.0, false, n))
    }

    /// A smart mask alone. None: its picture is gone.
    fn made_from_maps(&mut self, e: &mut wgpu::CommandEncoder, m: &Mask, work: &Work, n: u32) -> Option<Tex> {
        let z = self.ground.as_ref().map_or([-1.0, 1.0], |g| g.z);
        let picture = m
            .picture
            .as_deref()
            .filter(|_| m.kind == MaskKind::Library)
            .and_then(|p| self.library.pictures(&self.gpu, &self.p.smaller, &self.smooth, p));
        if m.kind == MaskKind::Library && picture.is_none() {
            return None;
        }
        let tiles = if m.kind == MaskKind::Library { m.scale * 2.0 } else { m.scale * m.pattern.tiles() };
        let level = picture.as_ref().map_or(0.0, |p| self.level(&p.color, tiles));
        let mut one = [0.0; 32];
        one[..16].copy_from_slice(&[
            m.amount,
            m.contrast,
            m.scale,
            m.breakup,
            m.kind.number() as f32,
            m.seed as f32,
            MaskMode::Multiply.number() as f32,
            yes(m.is_inverted()),
            m.part as f32,
            m.pattern.number() as f32,
            level,
            tiles,
            z[0],
            z[1],
            0.0,
            0.0,
        ]);
        if let Some(ground) = self.ground.as_ref().filter(|_| m.kind.is_shape()) {
            let ([right, up, _], half) = (m.place.axes(), m.place.sides() * ground.fit.scale / 2.0);
            let (at, pixel) = (ground.fit.point(m.place.at), self.maps.as_ref().map_or(1.0, |m| m.pixel));
            one[16..20].copy_from_slice(&[at.x, at.y, at.z, m.place.depth() * ground.fit.scale]);
            one[20..24].copy_from_slice(&[right.x, right.y, right.z, half.x]);
            one[24..28].copy_from_slice(&[up.x, up.y, up.z, half.y]);
            one[28..32].copy_from_slice(&[m.soft, m.round, m.corners.round().clamp(3.0, 64.0), pixel]);
        }
        let built = work.built.clone().filter(|_| m.below && m.kind.reads_surface());
        let work = Work { numbers: work.numbers, under: work.under, pictures: picture, built };
        let to = self.spare(n, MASK);
        // A picture one pixel large reads as zero outside; so it is spread first.
        let from = self.wide(e, &self.white.clone(), n);
        let own = [&self.black, &self.black, &self.black];
        self.layer_pass(e, &self.p.mask_one, &[&to.view], &work, own, &from, &one);
        self.give_back([from]);
        // A thin mask is one that does less.
        let none = if m.mode == MaskMode::Multiply { 1.0 } else { 0.0 };
        Some(self.edged(e, to, &m.cover, false, none, true, n))
    }

    /// One value over a whole picture.
    fn wide(&mut self, e: &mut wgpu::CommandEncoder, t: &Tex, n: u32) -> Tex {
        if t.texture.width() > 1 {
            return t.clone();
        }
        let value = if t.texture == self.grey.texture { 0.5 } else { f64::from(yes(t.texture == self.white.texture)) };
        let to = self.spare(n, MASK);
        drop(crate::gpu::target(e, &[&to.view], Some(wgpu::Color { r: value, g: value, b: value, a: value }), None));
        to
    }

    /// Gives back what neither this nor what is kept below still needs.
    fn give_up(&mut self, all: impl IntoIterator<Item = Tex>, so: &So) {
        let kept = self.stack.below.take();
        let free = |t: &Tex| !so.has(t) && kept.as_ref().is_none_or(|(_, below)| !below.has(t));
        let all: Vec<Tex> = all.into_iter().filter(free).collect();
        self.stack.below = kept;
        self.give_back(all);
    }

    /// The grey that all layers lie on.
    fn ground(&mut self, e: &mut wgpu::CommandEncoder, n: u32) -> Three {
        let three = self.three(n);
        let numbers = self.numbers(&Layer::default(), None, true);
        let blank = [self.black.clone(), self.black.clone(), self.black.clone()];
        let work = Work { numbers, under: &blank, pictures: None, built: None };
        let own = [&self.black, &self.black, &self.black];
        let to = three.each_ref().map(|t| &t.view);
        self.layer_pass(e, &self.p.put, &to, &work, own, &self.black, &[0.0; 16]);
        three
    }

    pub(crate) fn compose(&mut self, layers: &[Layer], solo: Option<Seen>) {
        let Some(n) = self.maps.as_ref().map(|m| m.size) else { return };
        let places = places(layers);
        let now: Vec<_> =
            layers.iter().zip(&places).map(|(l, p)| (l.clone(), self.painted_version(l), p.clone())).collect();
        let first = now.iter().zip(&self.stack.last).position(|(a, b)| a != b);
        let first = first.unwrap_or(now.len().min(self.stack.last.len()));
        let is_same = first == now.len() && now.len() == self.stack.last.len();
        if is_same && self.stack.is_made && solo == self.stack.last_solo {
            return;
        }
        // The picture of one mask needs its layer made again.
        let first = match solo.and_then(|s| layers.iter().position(|l| s.is_in(l))) {
            Some(i) if solo != self.stack.last_solo => first.min(i),
            _ => first,
        };
        let mut e = self.gpu.begin();
        let mut from = 0;
        let mut so = match &self.stack.below {
            Some((count, so)) if *count <= first && self.stack.is_made => {
                from = *count;
                so.clone()
            }
            _ => So { is_raised: false, now: self.ground(&mut e, n), levels: vec![Level::default()] },
        };
        let mut new_below = (first > from && self.stack.is_made).then_some(first);
        if self.stack.below.is_some() && new_below.is_none() && from == 0 && first == 0 {
            self.stack.below = None;
        }
        for (i, (l, place)) in layers.iter().zip(&places).enumerate().skip(from) {
            if new_below == Some(i) {
                self.stack.below = Some((i, so.clone()));
                new_below = None;
            }
            for (group, is_base) in &place.opens {
                let is_asked = *is_base || so.levels.last().is_some_and(|v| v.covered.is_some());
                let covered = is_asked.then(|| self.wide(&mut e, &self.black.clone(), n));
                so.levels.push(Level { group: *group, before: Some(so.now.clone()), covered, base: None });
            }
            self.one_layer(&mut e, l, place, solo, &mut so, n);
        }
        if new_below == Some(layers.len()) {
            self.stack.below = Some((layers.len(), so.clone()));
        }
        let levels = n.ilog2() + 1;
        let out = match self.stack.out.take() {
            Some(o) if o[0].texture.width() == n => o,
            _ => FINISHED.map(|f| self.gpu.tex(n, n, f, levels, 1)),
        };
        let numbers = self.numbers(&Layer::default(), None, false);
        let work = Work { numbers, under: &so.now, pictures: None, built: None };
        let own = [&self.black, &self.black, &self.black];
        let tops = out.each_ref().map(|t| t.level(0));
        self.layer_pass(&mut e, &self.p.finish, &tops.each_ref(), &work, own, &self.black, &[0.0; 16]);
        for t in &out {
            crate::library::levels(&self.gpu, &mut e, &self.p.smaller, &self.smooth, t);
        }
        self.gpu.end(e);
        let ended = So { is_raised: false, now: self.black_three(), levels: Vec::new() };
        self.give_up(so.now, &ended);
        self.stack.out = Some(out);
        self.stack.last = now;
        self.stack.last_solo = solo;
        self.stack.is_made = true;
        self.stack.made += 1;
        let all: Vec<Spot> = layers.iter().flat_map(|l| l.covers()).map(|(spot, _)| spot).collect();
        self.stack.thumbs.retain(|spot, _| all.contains(spot));
    }

    fn black_three(&self) -> Three {
        [self.black.clone(), self.black.clone(), self.black.clone()]
    }

    /// Lays one layer on what is there, or closes a group.
    fn one_layer(
        &mut self,
        e: &mut wgpu::CommandEncoder,
        l: &Layer,
        place: &Place,
        solo: Option<Seen>,
        so: &mut So,
        n: u32,
    ) {
        // An empty group has no level.
        let level = if so.levels.last().is_some_and(|v| v.group == l.id) { so.levels.pop() } else { None };
        let is_solo = solo.is_some_and(|s| s.is_in(l));
        if !place.shows && !is_solo {
            return;
        }
        let pictures = l
            .decal
            .as_ref()
            .map(|d| &d.picture)
            .or(l.picture.as_ref())
            .and_then(|p| self.library.pictures(&self.gpu, &self.p.smaller, &self.smooth, p));
        let numbers = self.numbers(l, pictures.as_deref(), false);
        let under = level.as_ref().and_then(|v| v.before.clone()).unwrap_or_else(|| so.now.clone());
        let mut work = Work { numbers, under: &under, pictures, built: None };
        if so.is_raised && l.masks.iter().any(|m| m.below && m.is_on() && m.kind.reads_surface()) {
            let to = [self.spare(n, CONTENT[0]), self.spare(n, CONTENT[1])];
            let own = [&self.black, &self.black, &self.black];
            self.layer_pass(e, &self.p.built, &to.each_ref().map(|t| &t.view), &work, own, &self.black, &[]);
            work.built = Some(to);
        }
        let mut mask = self.mask(e, l, &work, solo, n);
        self.give_back(work.built.take().into_iter().flatten());
        let master = self.covered(e, Spot::Master(l.id), &l.master, n);
        self.show_mask(e, Spot::Master(l.id), master.as_ref(), solo, n);
        if let Some(master) = master {
            let all = self.both(e, &mask, &master, false, &work, n);
            self.give_back([std::mem::replace(&mut mask, all), master]);
        }
        if solo == Some(Seen::Whole(l.id)) {
            self.keep_solo(e, &mask, n);
        }
        if !place.shows || l.is_group() && level.is_none() {
            self.give_back([mask]);
            return;
        }
        if place.is_clipped
            && let Some(base) = so.levels.last().and_then(|v| v.base.clone())
        {
            let all = self.both(e, &mask, &base, false, &work, n);
            self.give_back([std::mem::replace(&mut mask, all)]);
        }
        so.is_raised |= l.channels[3] && !l.is_group();
        let next = self.three(n);
        let to = next.each_ref().map(|t| &t.view);
        let covers = if let Some(level) = level {
            let own = so.now.each_ref();
            self.layer_pass(e, &self.p.together, &to, &work, own, &mask, &[0.0; 16]);
            let covers = level.covered.map(|c| {
                let all = self.reach(e, &mask, &c, false, l.opacity, &work, n);
                self.give_back([c]);
                all
            });
            let old = std::mem::replace(&mut so.now, next);
            self.give_up(old.into_iter().chain(level.before.into_iter().flatten()), so);
            covers
        } else {
            let [a, b, d] = self.three(n);
            {
                let painted = self.painted_on(Spot::Content(l.id)).unwrap_or(&self.black);
                let own = [painted, &self.black, &self.black];
                self.layer_pass(e, &self.p.content, &[&a.view, &b.view, &d.view], &work, own, &mask, &[0.0; 16]);
            }
            let mut own = [a, b];
            for f in &l.filters {
                self.filter(e, f, &mut own, false, solo, n);
            }
            let [a, b] = own;
            self.layer_pass(e, &self.p.put, &to, &work, [&a, &b, &d], &mask, &[0.0; 16]);
            // Only asked for when something needs to know.
            let is_asked = place.is_base || so.levels.last().is_some_and(|v| v.covered.is_some());
            let covers = is_asked.then(|| self.reach(e, &mask, &a, true, l.opacity, &work, n));
            let old = std::mem::replace(&mut so.now, next);
            self.give_up(old, so);
            self.give_back([a, b, d]);
            covers
        };
        self.give_back([mask]);
        let (Some(covers), Some(level)) = (covers, so.levels.last().cloned()) else { return };
        if let Some(all) = level.covered {
            let more = self.laid(e, &all, &covers, UNION, &work, n);
            so.levels.last_mut().into_iter().for_each(|v| v.covered = Some(more.clone()));
            self.give_up([all], so);
        }
        if place.is_base {
            so.levels.last_mut().into_iter().for_each(|v| v.base = Some(covers.clone()));
        } else {
            self.give_back([covers]);
        }
    }

    /// How much a layer covers: its mask, times what it is made of, times its opacity.
    fn reach(
        &mut self,
        e: &mut wgpu::CommandEncoder,
        mask: &Tex,
        own: &Tex,
        is_content: bool,
        opacity: f32,
        work: &Work,
        n: u32,
    ) -> Tex {
        let to = self.spare(n, MASK);
        let mut one = [0.0; 16];
        (one[1], one[2]) = (1.0 - opacity, yes(is_content));
        self.layer_pass(e, &self.p.mask_paint, &[&to.view], work, [own, &self.black, &self.black], mask, &one);
        to
    }

    /// Its small picture, and a large one when it is wanted alone.
    fn show_mask(&mut self, e: &mut wgpu::CommandEncoder, spot: Spot, mask: Option<&Tex>, solo: Option<Seen>, n: u32) {
        let mask = mask.cloned().unwrap_or_else(|| self.white.clone());
        let thumb = self.gpu.square(48, wgpu::TextureFormat::Rgba8Unorm);
        self.stack.thumbs.entry(spot).or_insert(thumb);
        if let Some(t) = self.stack.thumbs.get(&spot) {
            self.small(e, &mask, t);
        }
        if solo == Some(Seen::One(spot)) || solo == Some(Seen::Alone(spot)) {
            self.keep_solo(e, &mask, n);
        }
    }

    fn keep_solo(&mut self, e: &mut wgpu::CommandEncoder, mask: &Tex, n: u32) {
        let mask = if mask.texture.format() == MASK { mask.clone() } else { self.alike(e, mask, n) };
        let to = self.gpu.square(n, MASK);
        self.gpu.copy(e, &mask, &to);
        self.stack.solo = Some(to);
    }

    /// The same mask in the format of all the others.
    fn alike(&mut self, e: &mut wgpu::CommandEncoder, mask: &Tex, n: u32) -> Tex {
        if mask.texture.width() == 1 {
            return self.wide(e, mask, n);
        }
        let mut own = [mask.clone(), self.black.clone()];
        let same = Filter { values: [0.0, 1.0, 0.0, 0.0], ..Filter::new(FilterKind::Blur) };
        self.filter_as(e, &same, LEVEL, None, &mut own, true, n);
        let [out, _] = own;
        out
    }

    fn small(&self, e: &mut wgpu::CommandEncoder, from: &Tex, to: &Tex) {
        let what =
            [Give::Nothing, Give::Nothing, Give::Nothing, Give::Sampler(&self.smooth), Give::Picture(&from.view)];
        self.gpu.run(e, &self.p.small, &[&to.view], &what);
    }

    /// A small picture of the mask of a layer.
    pub fn thumb(&self, mask: Spot) -> Option<&Tex> {
        self.stack.thumbs.get(&mask)
    }

    pub fn is_paint(layer: &Layer) -> bool {
        layer.kind == LayerKind::Paint
    }

    /// Changes each time the finished maps do.
    pub fn made(&self) -> u64 {
        self.stack.made
    }
}
