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
    last: Vec<(Layer, u64)>,
    last_solo: Option<Seen>,
    is_made: bool,
    /// Everything below the layer he works on, so that a drag only does what is above.
    below: Option<(usize, Three)>,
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
        let none = [&self.white, &self.grey, &self.white];
        let p = work.pictures.as_ref().map_or(none, |p| [&p.color, &p.normal, &p.matter]);
        self.gpu.run(
            e,
            pass,
            to,
            &[
                Give::Numbers(&work.numbers),
                Give::Picture(&maps.normal.view),
                Give::Picture(&maps.light.view),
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
                Give::Numbers(one),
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
        let one = [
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
        ];
        let work = Work { numbers: work.numbers, under: work.under, pictures: picture };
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

    pub(crate) fn compose(&mut self, layers: &[Layer], solo: Option<Seen>) {
        let Some(n) = self.maps.as_ref().map(|m| m.size) else { return };
        let now: Vec<(Layer, u64)> = layers.iter().map(|l| (l.clone(), self.painted_version(l))).collect();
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
        let mut now_three = match &self.stack.below {
            Some((count, three)) if *count <= first && self.stack.is_made => {
                from = *count;
                three.clone()
            }
            _ => {
                let three = self.three(n);
                let numbers = self.numbers(&Layer::default(), None, true);
                let blank = [self.black.clone(), self.black.clone(), self.black.clone()];
                let work = Work { numbers, under: &blank, pictures: None };
                let own = [&self.black, &self.black, &self.black];
                self.layer_pass(
                    &mut e,
                    &self.p.put,
                    &three.each_ref().map(|t| &t.view),
                    &work,
                    own,
                    &self.black,
                    &[0.0; 16],
                );
                three
            }
        };
        let mut new_below = (first > from && self.stack.is_made).then_some(first);
        if self.stack.below.is_some() && new_below.is_none() && from == 0 && first == 0 {
            self.stack.below = None;
        }
        for (i, l) in layers.iter().enumerate().skip(from) {
            if new_below == Some(i) {
                self.stack.below = Some((i, now_three.clone()));
                new_below = None;
            }
            let is_solo = solo.is_some_and(|s| s.is_in(l));
            if !l.on && !is_solo {
                continue;
            }
            let pictures = l
                .decal
                .as_ref()
                .map(|d| &d.picture)
                .or(l.picture.as_ref())
                .and_then(|p| self.library.pictures(&self.gpu, &self.p.smaller, &self.smooth, p));
            let numbers = self.numbers(l, pictures.as_deref(), false);
            let under = now_three.clone();
            let work = Work { numbers, under: &under, pictures };
            let mut mask = self.mask(&mut e, l, &work, solo, n);
            let master = self.covered(&mut e, Spot::Master(l.id), &l.master, n);
            self.show_mask(&mut e, Spot::Master(l.id), master.as_ref(), solo, n);
            if let Some(master) = master {
                let all = self.both(&mut e, &mask, &master, false, &work, n);
                self.give_back([std::mem::replace(&mut mask, all)]);
            }
            if solo == Some(Seen::Whole(l.id)) {
                self.keep_solo(&mut e, &mask, n);
            }
            if !l.on {
                self.give_back([mask]);
                continue;
            }
            let [a, b, d] = self.three(n);
            {
                let painted = self.painted_on(Spot::Content(l.id)).unwrap_or(&self.black);
                let own = [painted, &self.black, &self.black];
                let to = [&a.view, &b.view, &d.view];
                self.layer_pass(&mut e, &self.p.content, &to, &work, own, &mask, &[0.0; 16]);
            }
            let mut own = [a, b];
            for f in &l.filters {
                self.filter(&mut e, f, &mut own, false, solo, n);
            }
            let [a, b] = own;
            let next = self.three(n);
            self.layer_pass(
                &mut e,
                &self.p.put,
                &next.each_ref().map(|t| &t.view),
                &work,
                [&a, &b, &d],
                &mask,
                &[0.0; 16],
            );
            // What is kept below must not be written over.
            let is_kept = self.stack.below.as_ref().is_some_and(|(_, t)| t[0].texture == now_three[0].texture);
            let old = std::mem::replace(&mut now_three, next);
            if !is_kept {
                self.give_back(old);
            }
            self.give_back([a, b, d, mask]);
        }
        if new_below == Some(layers.len()) {
            self.stack.below = Some((layers.len(), now_three.clone()));
        }
        let levels = n.ilog2() + 1;
        let out = match self.stack.out.take() {
            Some(o) if o[0].texture.width() == n => o,
            _ => FINISHED.map(|f| self.gpu.tex(n, n, f, levels, 1)),
        };
        let numbers = self.numbers(&Layer::default(), None, false);
        let work = Work { numbers, under: &now_three, pictures: None };
        let own = [&self.black, &self.black, &self.black];
        let tops = out.each_ref().map(|t| t.level(0));
        self.layer_pass(&mut e, &self.p.finish, &tops.each_ref(), &work, own, &self.black, &[0.0; 16]);
        for t in &out {
            crate::library::levels(&self.gpu, &mut e, &self.p.smaller, &self.smooth, t);
        }
        self.gpu.end(e);
        let is_kept = self.stack.below.as_ref().is_some_and(|(_, t)| t[0].texture == now_three[0].texture);
        if !is_kept {
            self.give_back(now_three);
        }
        self.stack.out = Some(out);
        self.stack.last = now;
        self.stack.last_solo = solo;
        self.stack.is_made = true;
        self.stack.made += 1;
        let all: Vec<Spot> = layers.iter().flat_map(|l| l.covers()).map(|(spot, _)| spot).collect();
        self.stack.thumbs.retain(|spot, _| all.contains(spot));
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
