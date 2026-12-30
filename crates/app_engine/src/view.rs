//! The picture of the model, and of its flat map.

use crate::gpu::{DEPTH, Give, Gpu, OVER, Pass, SCREEN, Slot, Way, target};
use crate::{Engine, Tex};
use glam::{Mat4, Vec3};
use wgpu::TextureFormat as F;

/// What surrounds the model.
#[derive(Clone, Debug, PartialEq)]
pub enum Around {
    Studio,
    Overcast,
    Sunset,
    Night,
    /// A picture from the library.
    Library(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Clay,
    Finished,
    Map,
    Islands,
    Parts,
    /// The quads in a colour of their own, over the model or alone.
    Quads,
}

/// One map alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Channel {
    #[default]
    Color,
    Roughness,
    Metal,
    Height,
    Normal,
    BakedNormal,
    Shade,
    Edges,
    Thickness,
    Place,
    Part,
    Mask,
}

impl Channel {
    fn number(self) -> f32 {
        match self {
            Self::Color => 0.0,
            Self::Roughness => 1.0,
            Self::Metal => 2.0,
            Self::Height => 3.0,
            Self::Normal | Self::BakedNormal => 4.0,
            Self::Shade => 11.0,
            Self::Edges => 12.0,
            Self::Thickness => 13.0,
            Self::Place => 14.0,
            Self::Part => 15.0,
            Self::Mask => 20.0,
        }
    }

    pub fn is_baked(self) -> bool {
        matches!(self, Self::BakedNormal | Self::Shade | Self::Edges | Self::Thickness | Self::Place | Self::Part)
    }
}

/// A line on the model, in the world of the model. Width in points; below zero it is not seen through the model.
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct Line {
    pub a: [f32; 3],
    pub width: f32,
    pub b: [f32; 3],
    /// Red, green, blue, cover.
    pub color: [u8; 4],
}

/// A triangle that is laid over the model in a colour: what is chosen, or what is on its way.
#[derive(Clone, Copy, Debug)]
pub struct Fill {
    pub corners: [Vec3; 3],
    /// Red, green, blue, cover.
    pub color: [u8; 4],
}

/// How many numbers `View` in view.wgsl takes. All passes in that file get as many.
pub(crate) const VIEW: usize = 52;

/// What something he drags will lie on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aim {
    Whole,
    Part(u32),
    /// What he has chosen.
    Picked,
}

#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub mode: Mode,
    pub channel: Channel,
    pub exposure: f32,
    /// The light turned around the model, 0 to 1.
    pub turn: f32,
    /// Show the model as it came, not the quads.
    pub source: bool,
    pub part: Option<u32>,
    pub island: Option<u32>,
    /// How much shows of lines behind the model.
    pub behind: f32,
    pub checker: f32,
    /// Colour where the mask that is alone hides, and how strongly.
    pub hidden: [f32; 4],
    /// The line around what he has chosen is drawn.
    pub picked: bool,
    /// Shown in the colour of what is chosen.
    pub aim: Option<Aim>,
    /// How far lines are brought towards the eye, as part of the size of the model.
    pub lift: f32,
    /// The model is seen where there are no quads over it, and through them as much as `quads` lets it.
    pub under: bool,
    /// The colour of quads and of triangles in `Mode::Quads`, and how much they cover. Nothing: only their lines.
    pub quads: [f32; 4],
    pub triangles: [f32; 4],
}

impl Default for Look {
    fn default() -> Self {
        Self {
            mode: Mode::Clay,
            channel: Channel::Color,
            exposure: 1.0,
            turn: 0.0,
            source: false,
            part: None,
            island: None,
            behind: 0.12,
            checker: 24.0,
            hidden: [0.0; 4],
            picked: false,
            aim: None,
            lift: 0.002,
            under: false,
            quads: [0.6, 0.6, 0.63, 1.0],
            triangles: [0.6, 0.6, 0.63, 1.0],
        }
    }
}

/// A picture that is drawn again and again.
#[derive(Default)]
pub struct View {
    pub shown: Option<Tex>,
    many: Option<Tex>,
    depth: Option<Tex>,
    /// Where he has chosen something, and its depth.
    picked: Option<[Tex; 2]>,
    /// Counts new pictures, not new drawings.
    pub made: u64,
}

pub(crate) struct Shown {
    mesh: Pass,
    source: Pass,
    line: Pass,
    behind: Pass,
    line_flat: Pass,
    fill: Pass,
    sheet: Pass,
    pick: Pass,
    pick_flat: Pass,
    ants: Pass,
    around: Tex,
    soft: Tex,
    env: [Pass; 3],
    tangent: Option<(u64, bool, Tex)>,
    lines: Option<(u64, wgpu::Buffer, u32)>,
}

const SAMPLES: u32 = 4;

impl Shown {
    pub fn new(gpu: &Gpu, module: &wgpu::ShaderModule) -> Self {
        use Slot::{List as L, Numbers as N, Pixels as P, Sampler as S, Smooth as T};
        let slots = [N, L, L, S, T, T, T, T, T, P, P, P, P, T, T];
        let solid = Some((true, wgpu::CompareFunction::Less));
        let on = |vertex, corners, depth, blend| Way { vertex, corners, depth, blend, samples: SAMPLES, ..SCREEN };
        let to = [F::Rgba8Unorm];
        let lines = |depth| on("line", false, depth, Some(OVER));
        let lines_of = |vertex| on(vertex, false, Some((false, wgpu::CompareFunction::LessEqual)), Some(OVER));
        let single = |vertex, corners, depth| Way { vertex, corners, depth, ..SCREEN };
        let ants = gpu.module("ants", &[crate::ON_SCREEN, include_str!("shaders/ants.wgsl")].concat());
        let env = gpu.module("env", &[crate::ON_SCREEN, include_str!("shaders/env.wgsl")].concat());
        let env = ["draw", "soften", "diffuse"].map(|n| gpu.pass(&env, n, &[N, T, S], &[F::Rgba16Float], SCREEN));
        let empty = || gpu.tex(4, 2, F::Rgba16Float, 1, 1);
        Self {
            mesh: gpu.pass(module, "shade", &slots, &to, on("mesh", true, solid, None)),
            source: gpu.pass(module, "shade", &slots, &to, on("source", false, solid, None)),
            line: gpu.pass(module, "stroke", &slots, &to, lines(Some((false, wgpu::CompareFunction::LessEqual)))),
            behind: gpu.pass(module, "stroke", &slots, &to, lines(Some((false, wgpu::CompareFunction::Greater)))),
            line_flat: gpu.pass(module, "stroke", &slots, &to, lines(Some((false, wgpu::CompareFunction::Always)))),
            fill: gpu.pass(module, "filled", &slots, &to, lines_of("fill")),
            sheet: gpu.pass(
                module,
                "paper",
                &slots,
                &to,
                Way { strip: true, ..on("sheet", false, Some((false, wgpu::CompareFunction::Always)), None) },
            ),
            pick: gpu.pass(module, "pick", &slots, &[F::R8Unorm], single("mesh", true, solid)),
            pick_flat: gpu.pass(
                module,
                "pick_flat",
                &slots,
                &[F::R8Unorm],
                Way { strip: true, ..single("sheet", false, None) },
            ),
            ants: gpu.pass(&ants, "ants", &[N, P], &to, Way { blend: Some(OVER), ..SCREEN }),
            around: empty(),
            soft: empty(),
            env,
            tangent: None,
            lines: None,
        }
    }
}

impl View {
    /// `size` in pixels.
    fn fit(&mut self, gpu: &Gpu, size: [u32; 2]) -> Option<[&Tex; 3]> {
        let size = size.map(|s| s.clamp(1, 8192));
        if self.shown.as_ref().is_none_or(|t| t.size() != size) {
            let [w, h] = size;
            self.shown = Some(gpu.tex(w, h, F::Rgba8Unorm, 1, 1));
            self.many = Some(gpu.tex(w, h, F::Rgba8Unorm, 1, SAMPLES));
            self.depth = Some(gpu.tex(w, h, DEPTH, 1, SAMPLES));
            self.picked = None;
            self.made += 1;
        }
        Some([self.shown.as_ref()?, self.many.as_ref()?, self.depth.as_ref()?])
    }
}

/// What a picture is made from.
pub struct Scene<'a> {
    pub size: [u32; 2],
    pub points: f32,
    pub clip: Mat4,
    /// Where he looks from, in the world of the model. `flat`: straight on, then it is a direction.
    pub eye: Vec3,
    pub ortho: bool,
    pub look: Look,
    pub background: [f32; 4],
    /// Lines that stay the same are sent once: `lines_key` changes when they do.
    pub lines_key: u64,
    pub lines: &'a [Line],
    /// Lines that are new for every picture.
    pub more: &'a [Line],
    pub fills: &'a [Fill],
}

impl Engine {
    pub fn set_around(&mut self, around: &Around) {
        let kind = match around {
            Around::Studio => 0.0,
            Around::Overcast => 1.0,
            Around::Sunset => 2.0,
            Around::Night => 3.0,
            Around::Library(path) => {
                if let Some(t) = self.library.file(path).and_then(|p| self.hdr(&p)) {
                    self.spread_light(&t);
                }
                return;
            }
        };
        let t = self.gpu.tex(1024, 512, F::Rgba16Float, 1, 1);
        let mut e = self.gpu.begin();
        let what =
            [Give::Numbers(&[kind, 0.0, 0.0, 0.0]), Give::Picture(&self.black.view), Give::Sampler(&self.smooth)];
        self.gpu.run(&mut e, &self.shown.env[0], &[&t.view], &what);
        self.gpu.end(e);
        self.spread_light(&t);
    }

    fn hdr(&self, path: &std::path::Path) -> Option<Tex> {
        let picture = image::open(path).ok()?.to_rgb32f();
        let picture = image::imageops::resize(&picture, 1024, 512, image::imageops::FilterType::Triangle);
        // Made even, so that every one of them is about as bright as the studio.
        let all: f32 = picture.pixels().map(|p| p.0.iter().map(|x| x.min(20.0)).sum::<f32>() / 3.0).sum();
        let even = (0.55 / (all / (1024.0 * 512.0)).max(1e-4)).clamp(0.02, 50.0);
        let half: Vec<half::f16> = picture
            .pixels()
            .flat_map(|p| [p.0[0], p.0[1], p.0[2], 1.0 / even].map(|x| half::f16::from_f32((x * even).min(60000.0))))
            .collect();
        let t = self.gpu.tex(1024, 512, F::Rgba16Float, 1, 1);
        self.gpu.write(&t, 0, bytemuck::cast_slice(&half), 8);
        Some(t)
    }

    /// The light as rough and as dull things see it.
    fn spread_light(&mut self, from: &Tex) {
        const LEVELS: u32 = 7;
        let around = self.gpu.tex(512, 256, F::Rgba16Float, LEVELS, 1);
        let soft = self.gpu.tex(64, 32, F::Rgba16Float, 1, 1);
        let mut e = self.gpu.begin();
        for level in 0..LEVELS {
            let rough = (level as f32 / (LEVELS - 1) as f32).max(0.02);
            let what = [Give::Numbers(&[0.0, rough, 0.0, 0.0]), Give::Picture(&from.view), Give::Sampler(&self.smooth)];
            self.gpu.run(&mut e, &self.shown.env[1], &[&around.level(level)], &what);
        }
        let what = [Give::Numbers(&[0.0; 4]), Give::Picture(&from.view), Give::Sampler(&self.smooth)];
        self.gpu.run(&mut e, &self.shown.env[2], &[&soft.view], &what);
        self.gpu.end(e);
        (self.shown.around, self.shown.soft) = (around, soft);
    }

    /// The map against the surface is only made when someone looks at it.
    fn bring_tangent(&mut self, channel: Channel) {
        let finished = channel == Channel::Normal;
        if !finished && channel != Channel::BakedNormal || self.maps.is_none() {
            return;
        }
        let made = self.stack.made;
        if self.shown.tangent.as_ref().is_some_and(|(m, f, _)| *m == made && *f == finished) {
            return;
        }
        self.shown.tangent = self.tangent_map(finished).map(|t| (made, finished, t));
    }

    pub fn draw(&mut self, view: &mut View, scene: &Scene) {
        self.bring_tangent(scene.look.channel);
        let fit = self.ground.as_ref().map(|g| g.fit);
        self.draw_any(view, scene, fit, false);
    }

    /// The flat map, with 0 to 1 as its corners. `clip` places it, and V goes down.
    pub fn draw_flat(&mut self, view: &mut View, scene: &Scene) {
        self.bring_tangent(scene.look.channel);
        self.draw_any(view, scene, None, true);
    }

    fn draw_any(&mut self, view: &mut View, scene: &Scene, fit: Option<crate::Fit>, flat: bool) {
        let gpu = self.gpu.clone();
        let Some([shown, many, depth]) = view.fit(&gpu, scene.size) else { return };
        let (shown, many, depth) = (shown.clone(), many.clone(), depth.clone());
        let picked = self.areas.shown.as_ref().filter(|_| scene.look.picked).map(|(_, t)| t.clone());
        let on_screen = picked.is_some().then(|| {
            let [w, h] = shown.size();
            let new = || [gpu.tex(w, h, F::R8Unorm, 1, 1), gpu.tex(w, h, DEPTH, 1, 1)];
            view.picked.get_or_insert_with(new).clone()
        });
        let moved = fit.unwrap_or(crate::Fit { middle: Vec3::ZERO, scale: 1.0 });
        let to_card = |l: &Line| Line { a: moved.point(l.a.into()).into(), b: moved.point(l.b.into()).into(), ..*l };
        if self.shown.lines.as_ref().is_none_or(|(key, ..)| *key != scene.lines_key) {
            let lines: Vec<Line> = scene.lines.iter().map(to_card).collect();
            self.shown.lines = Some((scene.lines_key, gpu.list(&lines), lines.len() as u32));
        }
        let more: Vec<Line> = scene.more.iter().map(to_card).collect();
        let more_list = gpu.list(&more);
        let fills: Vec<Line> = scene
            .fills
            .iter()
            .flat_map(|f| {
                let [a, b, c] = f.corners.map(|p| moved.point(p).into());
                [Line { a, width: 0.0, b, color: f.color }, Line { a: c, width: 0.0, b: c, color: f.color }]
            })
            .collect();
        let fill_list = gpu.list(&fills);
        let clip = scene.clip * Mat4::from_translation(moved.middle) * Mat4::from_scale(Vec3::splat(1.0 / moved.scale));
        let look = &scene.look;
        let eye = if scene.ortho { scene.eye.normalize_or_zero() } else { moved.point(scene.eye) };
        let has_maps = self.maps.is_some();
        let channel = match look.channel {
            Channel::Mask if self.stack.solo.is_none() => -1.0,
            c => c.number(),
        };
        let mode = match look.mode {
            Mode::Clay => 0.0,
            Mode::Finished if self.stack.out.is_some() => 1.0,
            Mode::Map if has_maps && (look.channel.is_baked() || self.stack.out.is_some()) => 2.0,
            Mode::Islands => 3.0,
            Mode::Parts => 4.0,
            Mode::Quads => 5.0,
            _ => 0.0,
        };
        let mut n = [0.0f32; VIEW];
        n[..16].copy_from_slice(&clip.to_cols_array());
        n[16..20].copy_from_slice(&[eye.x, eye.y, eye.z, f32::from(u8::from(!scene.ortho))]);
        n[20..24].copy_from_slice(&[mode, channel, look.exposure, look.turn]);
        n[24..28].copy_from_slice(&[1.0, scene.size[0] as f32, scene.size[1] as f32, scene.points]);
        let chosen = |c: Option<u32>| c.map_or(-1.0, |c| c as f32);
        let lift = if flat { 0.0 } else { look.lift };
        n[28..32].copy_from_slice(&[chosen(look.part), chosen(look.island), look.checker, lift]);
        if self.stack.solo.is_some() {
            n[32..36].copy_from_slice(&look.hidden);
        }
        n[36] = match look.aim {
            None => 0.0,
            Some(Aim::Whole) => 1.0,
            Some(Aim::Picked) => 2.0,
            Some(Aim::Part(_)) => 3.0,
        };
        n[37] = if let Some(Aim::Part(part)) = look.aim { part as f32 } else { -1.0 };
        n[40..44].copy_from_slice(&look.quads);
        n[44..48].copy_from_slice(&look.triangles);
        n[48] = if look.under { lift * 0.85 } else { 0.0 };
        let Some((_, still, still_count)) = &self.shown.lines else { return };
        let empty = gpu.list::<u32>(&[]);
        let triangles = self.ground.as_ref().map_or(&empty, |g| &g.triangles);
        let (white, black, grey) = (&self.white, &self.black, &self.grey);
        let out = self.stack.out.as_ref();
        let [t0, t1, t2] = [0, 1, 2].map(|i| out.map_or([white, white, grey][i], |o| &o[i]));
        let maps = self.maps.as_ref();
        let solo = self.stack.solo.as_ref().unwrap_or(black);
        let tangent = self.shown.tangent.as_ref().map_or(grey, |(_, _, t)| t);
        let s = &self.shown;
        let give = |pass: &Pass, numbers: &[f32], lines: &wgpu::Buffer| {
            gpu.give(
                pass,
                &[
                    Give::Numbers(numbers),
                    Give::List(triangles),
                    Give::List(lines),
                    Give::Sampler(&self.smooth),
                    Give::Picture(&s.around.view),
                    Give::Picture(&s.soft.view),
                    Give::Picture(&t0.view),
                    Give::Picture(&t1.view),
                    Give::Picture(&t2.view),
                    Give::Picture(&maps.map_or(grey, |m| &m.normal).view),
                    Give::Picture(&maps.map_or(grey, |m| &m.light).view),
                    Give::Picture(&maps.map_or(black, |m| &m.place).view),
                    Give::Picture(&solo.view),
                    Give::Picture(&tangent.view),
                    Give::Picture(&picked.as_ref().unwrap_or(black).view),
                ],
            )
        };
        let mut e = gpu.begin();
        {
            let [r, g, b, a] = scene.background.map(f64::from);
            let mut p = target(&mut e, &[&many.view], Some(wgpu::Color { r, g, b, a }), Some((&depth.view, true)));
            if flat {
                p.set_pipeline(&s.sheet.pipeline);
                p.set_bind_group(0, &give(&s.sheet, &n, still), &[]);
                p.draw(0..4, 0..1);
            } else if let (true, Some(ground)) = (look.source || self.skin.is_none(), &self.ground) {
                p.set_pipeline(&s.source.pipeline);
                p.set_bind_group(0, &give(&s.source, &n, still), &[]);
                p.draw(0..ground.count * 3, 0..1);
            } else {
                if let (true, Some(ground)) = (look.under, &self.ground) {
                    let mut plain = n;
                    plain[20] = 0.0;
                    p.set_pipeline(&s.source.pipeline);
                    p.set_bind_group(0, &give(&s.source, &plain, still), &[]);
                    p.draw(0..ground.count * 3, 0..1);
                }
                if let Some(skin) = self.skin.as_ref().filter(|_| !look.under || look.quads[3] > 0.0) {
                    p.set_pipeline(&s.mesh.pipeline);
                    p.set_bind_group(0, &give(&s.mesh, &n, still), &[]);
                    p.set_vertex_buffer(0, skin.corners.slice(..));
                    p.draw(0..skin.count, 0..1);
                }
            }
            if !fills.is_empty() {
                p.set_pipeline(&s.fill.pipeline);
                p.set_bind_group(0, &give(&s.fill, &n, &fill_list), &[]);
                p.draw(0..fills.len() as u32 / 2 * 3, 0..1);
            }
            for (list, count, is_more) in [(still, *still_count, false), (&more_list, more.len() as u32, true)] {
                if count == 0 {
                    continue;
                }
                let mut n = n;
                if is_more && !flat {
                    // What he points at is to be seen whole, also where the quads stand out from the model.
                    n[31] = n[31].max(0.025);
                }
                let mut faint = n;
                faint[24] = look.behind;
                if !flat && look.behind > 0.0 {
                    p.set_pipeline(&s.behind.pipeline);
                    p.set_bind_group(0, &give(&s.behind, &faint, list), &[]);
                    p.draw(0..6, 0..count);
                }
                let pass = if flat { &s.line_flat } else { &s.line };
                p.set_pipeline(&pass.pipeline);
                p.set_bind_group(0, &give(pass, &n, list), &[]);
                p.draw(0..6, 0..count);
            }
        }
        {
            let to = wgpu::RenderPassColorAttachment {
                view: &many.view,
                depth_slice: None,
                resolve_target: Some(&shown.view),
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Discard },
            };
            drop(e.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(to)],
                ..Default::default()
            }));
        }
        if let Some([on, deep]) = &on_screen {
            {
                let depth = (!flat).then_some((&deep.view, true));
                let mut p = target(&mut e, &[&on.view], Some(wgpu::Color::TRANSPARENT), depth);
                if flat {
                    p.set_pipeline(&s.pick_flat.pipeline);
                    p.set_bind_group(0, &give(&s.pick_flat, &n, still), &[]);
                    p.draw(0..4, 0..1);
                } else if let Some(skin) = &self.skin {
                    p.set_pipeline(&s.pick.pipeline);
                    p.set_bind_group(0, &give(&s.pick, &n, still), &[]);
                    p.set_vertex_buffer(0, skin.corners.slice(..));
                    p.draw(0..skin.count, 0..1);
                }
            }
            let group = gpu.give(&s.ants, &[Give::Numbers(&[scene.points, 0.0, 0.0, 0.0]), Give::Picture(&on.view)]);
            let mut p = target(&mut e, &[&shown.view], None, None);
            p.set_pipeline(&s.ants.pipeline);
            p.set_bind_group(0, &group, &[]);
            p.draw(0..3, 0..1);
        }
        gpu.end(e);
    }
}
