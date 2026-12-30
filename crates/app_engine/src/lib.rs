//! What runs on the graphics card: baking, the layers with their masks and filters, the brush, and the picture of it
//! all. In here the model is two units large with its middle in zero; `Fit` goes between.

mod area;
mod bake;
mod given;
mod gpu;
mod library;
mod paint;
mod stack;
mod view;

pub use given::read_picture;
pub use gpu::{Gpu, Tex};
pub use library::{Entry, Library, Pictures};
pub use stack::Seen;
pub use view::{Aim, Around, Channel, Fill, Line, Look, Mode, Scene, View};

use app_mesh::Bvh;
use app_project::{Bake, Model, Project, Spot, Stroke, Surface};
use glam::{Vec2, Vec3};
use gpu::{GpuCorner, Pass, SCREEN, Slot, Way};
use std::collections::HashMap;
use std::sync::Arc;
use wgpu::TextureFormat as F;

/// From the world of the model to that of the card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub middle: Vec3,
    pub scale: f32,
}

impl Fit {
    pub fn of(model: &Model) -> Self {
        Self { middle: model.middle, scale: 2.0 / model.size.max(1e-9) }
    }

    pub fn point(&self, p: Vec3) -> Vec3 {
        (p - self.middle) * self.scale
    }

    pub fn back(&self, p: Vec3) -> Vec3 {
        p / self.scale + self.middle
    }
}

#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct GpuTriangle {
    a: [f32; 3],
    part: u32,
    b: [f32; 3],
    na: u32,
    c: [f32; 3],
    nb: u32,
    nc: u32,
    rest: [u32; 3],
}

#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct GpuNode {
    low: [f32; 3],
    first: u32,
    high: [f32; 3],
    count: u32,
}

struct Ground {
    fit: Fit,
    nodes: wgpu::Buffer,
    triangles: wgpu::Buffer,
    count: u32,
    /// Which triangle of the model each of them is.
    order: Vec<u32>,
    /// Lowest and highest.
    z: [f32; 2],
}

/// The quads as the card has them.
struct Skin {
    corners: wgpu::Buffer,
    count: u32,
    /// How large a pixel is on the model, for a map one pixel large.
    pixel: f32,
}

/// Baked maps, all with the space around the islands filled.
pub struct Maps {
    pub size: u32,
    /// Normal, and how far the source is from the quads.
    pub normal: Tex,
    /// Shade, edges, thickness.
    pub light: Tex,
    /// Place, and part + 1. Zero: nothing is here.
    pub place: Tex,
    seeds: Tex,
    pixel: f32,
    /// The light is there too, not only the shape.
    is_full: bool,
    /// What they were baked with.
    settings: Bake,
}

struct Passes {
    shape: Pass,
    light: Pass,
    even: Pass,
    seed: Pass,
    jump: Pass,
    fill: Pass,
    fill_one: Pass,
    given_normal: Pass,
    given_light: Pass,
    cover: Pass,
    area: Pass,
    put_color: Pass,
    put_mask: Pass,
    content: Pass,
    mask_one: Pass,
    mask_paint: Pass,
    built: Pass,
    put: Pass,
    together: Pass,
    finish: Pass,
    on_content: Pass,
    on_mask: Pass,
    tangent: Pass,
    smaller: HashMap<F, Pass>,
    small: Pass,
}

/// Colour with its cover; roughness, metal, height; what bends the normal.
pub(crate) const CONTENT: [F; 3] = [F::Rgba8Unorm, F::Rgba16Float, F::Rgba8Unorm];
pub(crate) const MASK: F = F::R16Float;
pub(crate) const FINISHED: [F; 3] = [F::Rgba8Unorm, F::Rgba8Unorm, F::Rgb10a2Unorm];

pub struct Engine {
    pub gpu: Gpu,
    p: Passes,
    ground: Option<Arc<Ground>>,
    skin: Option<Skin>,
    pub maps: Option<Maps>,
    baking: Option<bake::Baking>,
    painted: HashMap<Spot, paint::Painted>,
    live: Option<paint::Live>,
    areas: area::Areas,
    stack: stack::Stack,
    shown: view::Shown,
    pub library: Library,
    white: Tex,
    black: Tex,
    grey: Tex,
    tiled: wgpu::Sampler,
    smooth: wgpu::Sampler,
}

/// What the device must be able to do, from what the card has.
pub fn limits(adapter: &wgpu::Adapter) -> wgpu::Limits {
    let has = adapter.limits();
    wgpu::Limits {
        max_texture_dimension_2d: has.max_texture_dimension_2d.min(16384),
        max_storage_buffer_binding_size: has.max_storage_buffer_binding_size.min(2 << 30),
        max_buffer_size: has.max_buffer_size.min(2 << 30),
        max_color_attachment_bytes_per_sample: has.max_color_attachment_bytes_per_sample.min(64),
        ..wgpu::Limits::default()
    }
}

/// Without a window, for tests and thumbnails.
pub fn alone() -> Option<Gpu> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).ok()?;
    let (device, queue) = pollster::block_on(
        adapter.request_device(&wgpu::DeviceDescriptor { required_limits: limits(&adapter), ..Default::default() }),
    )
    .ok()?;
    Some(Gpu { device, queue })
}

const NOISE: &str = include_str!("shaders/noise.wgsl");
const ON_SCREEN: &str = include_str!("shaders/screen.wgsl");

impl Engine {
    pub fn new(gpu: Gpu) -> Self {
        use Slot::{List as L, Numbers as N, Pixels as P, Sampler as S, Skip as X, Smooth as T, Whole as W};
        let with = |name: &str, parts: &[&str]| gpu.module(name, &parts.concat());
        let bake = with("bake", &[include_str!("shaders/bake.wgsl")]);
        let spread = with("spread", &[ON_SCREEN, include_str!("shaders/spread.wgsl")]);
        let given_normal = with("given_normal", &[include_str!("shaders/given_normal.wgsl")]);
        let given_light = with("given_light", &[ON_SCREEN, include_str!("shaders/given_light.wgsl")]);
        let stroke = include_str!("shaders/stroke.wgsl");
        let (cover_code, put_code) = stroke.split_at(stroke.find("@group(0) @binding(0) var<uniform> w").unwrap_or(0));
        let cover = with("cover", &[NOISE, ON_SCREEN, cover_code]);
        let brush = "struct Put { color: vec3f, flow: f32, erase: f32, fill: f32, y: f32, z: f32 }\n";
        let put = with("put", &[ON_SCREEN, brush, put_code]);
        // The rays that bake find the way for areas too.
        let bake_code = include_str!("shaders/bake.wgsl");
        let cut = |from: &str, to: &str| {
            let start = bake_code.find(from).unwrap_or(0);
            let end = bake_code[start..].find(to).map_or(bake_code.len(), |i| start + i);
            &bake_code[start..end]
        };
        let trees = "@group(0) @binding(1) var<storage, read> nodes: array<Node>;\n\
            @group(0) @binding(2) var<storage, read> tris: array<Tri>;\n";
        let rays = [cut("struct Node", "struct Settings"), trees, cut("struct Hit", "fn unpack")];
        let area = with("area", &[ON_SCREEN, &rays.concat(), include_str!("shaders/area.wgsl")]);
        let layer = with("layer", &[NOISE, ON_SCREEN, include_str!("shaders/layer.wgsl")]);
        let filter = with("filter", &[NOISE, ON_SCREEN, include_str!("shaders/filter.wgsl")]);
        let view_code = include_str!("shaders/view.wgsl");
        let (big, small_code) = view_code.split_at(view_code.find("@group(0) @binding(4) var picture").unwrap_or(0));
        let view = with("view", &[big]);
        let sampler = "@group(0) @binding(3) var smooth_: sampler;\n";
        let small = with("small", &[ON_SCREEN, sampler, small_code]);
        let unfold = Way { vertex: "unfold", corners: true, ..SCREEN };
        let steps = [N, P, P, P, W];
        let layers = [N, P, P, P, P, P, P, P, P, P, P, T, T, T, S, N];
        let filters = [N, P, P, P, P, P];
        let to_tangent = [N, X, X, X, X, X, X, X, P, P, X, X, X, X, X];
        let smaller = [F::Rgba8Unorm, F::Rgb10a2Unorm, F::Rgba16Float]
            .map(|f| (f, gpu.pass(&small, "smaller", &[X, X, X, S, T], &[f], SCREEN)));
        let p = Passes {
            shape: gpu.pass(&bake, "shape", &[N, L, L], &[F::Rgba16Float, F::Rgba32Float], unfold),
            light: gpu.pass(&bake, "light", &[N, L, L], &[F::Rgba8Unorm], unfold),
            even: gpu.pass(&spread, "even", &steps, &[F::Rgba8Unorm], SCREEN),
            seed: gpu.pass(&spread, "seed", &steps, &[F::Rg16Uint], SCREEN),
            jump: gpu.pass(&spread, "jump", &steps, &[F::Rg16Uint], SCREEN),
            fill: gpu.pass(&spread, "fill", &steps, &[F::Rgba16Float, F::Rgba8Unorm, F::Rgba32Float], SCREEN),
            fill_one: gpu.pass(&spread, "fill_one", &steps, &[F::Rgba8Unorm], SCREEN),
            given_normal: gpu.pass(&given_normal, "given_normal", &[N, P, T, S], &[F::Rgba16Float], unfold),
            given_light: gpu.pass(&given_light, "given_light", &[N, P, T, T, T, S], &[F::Rgba8Unorm], SCREEN),
            cover: gpu.pass(
                &cover,
                "cover",
                &[N, L, P, P, T, S],
                &[F::R8Unorm],
                Way { blend: Some(gpu::MAX), ..SCREEN },
            ),
            area: gpu.pass(&area, "area", &[N, L, L, L, P, P, P, P], &[F::R8Unorm], SCREEN),
            put_color: gpu.pass(&put, "put", &[N, P, P, P], &[F::Rgba8Unorm], SCREEN),
            put_mask: gpu.pass(&put, "put", &[N, P, P, P], &[F::R8Unorm], SCREEN),
            content: gpu.pass(&layer, "content", &layers, &CONTENT, SCREEN),
            mask_one: gpu.pass(&layer, "mask_one", &layers, &[MASK], SCREEN),
            mask_paint: gpu.pass(&layer, "mask_paint", &layers, &[MASK], SCREEN),
            built: gpu.pass(&layer, "built", &layers, &CONTENT[..2], SCREEN),
            put: gpu.pass(&layer, "put", &layers, &CONTENT, SCREEN),
            together: gpu.pass(&layer, "together", &layers, &CONTENT, SCREEN),
            finish: gpu.pass(&layer, "finish", &layers, &FINISHED, SCREEN),
            on_content: gpu.pass(&filter, "on_content", &filters, &CONTENT[..2], SCREEN),
            on_mask: gpu.pass(&filter, "on_mask", &filters, &[MASK], SCREEN),
            tangent: gpu.pass(&view, "to_tangent", &to_tangent, &[F::Rgba8Unorm], unfold),
            smaller: HashMap::from(smaller),
            small: gpu.pass(&small, "small", &[X, X, X, S, T], &[F::Rgba8Unorm], SCREEN),
        };
        let shown = view::Shown::new(&gpu, &view);
        let dot = |c: [u8; 4]| {
            let t = gpu.square(1, F::Rgba8Unorm);
            gpu.write(&t, 0, &c, 4);
            t
        };
        let sampler = |mode, sharp| {
            gpu.device.create_sampler(&wgpu::SamplerDescriptor {
                address_mode_u: mode,
                address_mode_v: mode,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                anisotropy_clamp: sharp,
                ..Default::default()
            })
        };
        let mut engine = Self {
            white: dot([255; 4]),
            black: dot([0; 4]),
            grey: dot([128, 128, 255, 255]),
            tiled: sampler(wgpu::AddressMode::Repeat, 1),
            smooth: sampler(wgpu::AddressMode::ClampToEdge, 8),
            p,
            ground: None,
            skin: None,
            maps: None,
            baking: None,
            painted: HashMap::new(),
            live: None,
            areas: Default::default(),
            stack: stack::Stack::default(),
            shown,
            library: Library::default(),
            gpu,
        };
        engine.set_around(&Around::Studio);
        engine
    }

    /// The collection has been looked through again. Layers that missed a picture are made anew.
    pub fn take_library(&mut self, new: Library) {
        let old = std::mem::replace(&mut self.library, new);
        if self.library.take_over(old) {
            self.stack.forget();
        }
    }

    pub fn set_model(&mut self, model: &Model, tree: &Bvh) {
        let fit = Fit::of(model);
        let s = &model.source;
        let nodes: Vec<GpuNode> = tree
            .nodes
            .iter()
            .map(|n| GpuNode {
                low: fit.point(n.low.into()).into(),
                first: n.first,
                high: fit.point(n.high.into()).into(),
                count: n.count,
            })
            .collect();
        let mut part_of = vec![0u32; s.triangles.len()];
        for (i, part) in s.parts.iter().enumerate() {
            part_of[part.first as usize..(part.first + part.count) as usize].fill(i as u32);
        }
        let triangles: Vec<GpuTriangle> = tree
            .order
            .iter()
            .map(|&t| {
                let [a, b, c] = s.corners(t as usize).map(|p| fit.point(p).into());
                let [na, nb, nc] = s.normals[t as usize].map(pack);
                GpuTriangle { a, part: part_of[t as usize], b, na, c, nb, nc, rest: [0; 3] }
            })
            .collect();
        let [low, high] = s.bounds().map(|p| fit.point(p).z);
        self.ground = Some(Arc::new(Ground {
            fit,
            nodes: self.gpu.list(&nodes),
            triangles: self.gpu.list(&triangles),
            count: triangles.len() as u32,
            order: tree.order.clone(),
            z: [low, high],
        }));
        (self.skin, self.maps, self.baking, self.live) = (None, None, None, None);
        self.painted.clear();
        self.areas = Default::default();
        self.stack = stack::Stack::default();
    }

    /// New quads or a new flat map. What was baked no longer fits.
    pub fn set_surface(&mut self, surface: &Surface) {
        let Some(ground) = &self.ground else { return };
        let fit = ground.fit;
        let mut corners = Vec::with_capacity(surface.corners.len());
        let (mut flat, mut real) = (0.0f64, 0.0f64);
        for (t, triangle) in surface.corners.as_chunks::<3>().0.iter().enumerate() {
            let face = surface.mesh.faces.get(surface.from[t] as usize);
            let count = face.map_or(3, |f| app_mesh::QuadMesh::corners(f).len() as u32);
            let island = surface.unwrap.island_of.get(surface.from[t] as usize).copied().unwrap_or(0) & 0xffff;
            flat += f64::from((triangle[1].uv - triangle[0].uv).perp_dot(triangle[2].uv - triangle[0].uv).abs());
            let [a, b, c] = [0, 1, 2].map(|k| fit.point(triangle[k].point));
            real += f64::from((b - a).cross(c - a).length());
            corners.extend(triangle.iter().map(|c| GpuCorner {
                point: fit.point(c.point).into(),
                normal: c.normal.into(),
                cage: c.cage.into(),
                uv: Vec2::new(c.uv.x, 1.0 - c.uv.y).into(),
                tangent: c.tangent.into(),
                id: c.part & 0xffff | island << 16,
                corners: count,
            }));
        }
        self.skin = Some(Skin {
            corners: self.gpu.buffer(bytemuck::cast_slice(&corners), wgpu::BufferUsages::VERTEX),
            count: corners.len() as u32,
            pixel: (real / flat.max(1e-12)).sqrt() as f32,
        });
        self.baking = None;
        self.maps = None;
        self.forget_painted();
    }

    pub fn has_maps(&self) -> bool {
        self.maps.is_some()
    }

    /// The maps have shade, edges and thickness too.
    pub fn has_light(&self) -> bool {
        self.maps.as_ref().is_some_and(|m| m.is_full)
    }

    /// `full`: with shade, edges and thickness, which take most of the time. Painting itself needs none of them.
    pub fn start_baking(&mut self, settings: &Bake, full: bool) {
        match &mut self.baking {
            // The same is on its way: it only goes on for longer.
            Some(b) if b.settings == *settings => b.full |= full,
            _ => self.baking = bake::Baking::new(self, settings, full),
        }
    }

    /// Works for about `time` and says how far it has come. None: nothing is being baked.
    pub fn bake_more(&mut self, time: std::time::Duration) -> Option<f32> {
        let mut baking = self.baking.take()?;
        if let Some(maps) = baking.more(self, time) {
            // The same place in every pixel: what is painted there still fits, and so does the stroke he is making.
            let shape = |s: &Bake| {
                let start = Bake::default();
                Bake { shade: start.shade, edge: start.edge, rays: start.rays, given: vec![], ..s.clone() }
            };
            let fits = self.maps.as_ref().is_some_and(|old| shape(&old.settings) == shape(&maps.settings));
            let is_done = maps.is_full || !baking.full;
            // What is there has the shape already, and perhaps more.
            if is_done || !fits {
                self.maps = Some(maps);
            }
            if !is_done {
                self.baking = Some(baking);
            }
            match (fits, is_done) {
                (false, _) => self.forget_painted(),
                (true, true) => self.stack.forget(),
                (true, false) => {}
            }
            if is_done {
                return Some(1.0);
            }
            return self.baking.as_ref().map(bake::Baking::done);
        }
        let done = baking.done();
        self.baking = Some(baking);
        Some(done)
    }

    pub fn stop_baking(&mut self) {
        self.baking = None;
    }

    fn forget_painted(&mut self) {
        self.painted.clear();
        self.areas = Default::default();
        self.live = None;
        self.stack.forget();
    }

    /// Brings the textures up to what the project says. `live` is the stroke he is making now. True: there is more to do.
    pub fn update(&mut self, project: &Project, live: Option<(Spot, &Stroke)>, solo: Option<Seen>) -> bool {
        if self.maps.is_none() {
            return false;
        }
        let is_painting = self.bring_strokes(project, live);
        self.compose(&project.layers, solo);
        if self.bring_selection(project) {
            self.stack.made += 1;
        }
        is_painting
    }

    /// Pictures of the finished maps, for files. Colour, normal (against the surface, y up), shade-roughness-metal.
    pub fn read_maps(&mut self) -> Option<[Vec<u8>; 3]> {
        let out = self.stack.out.clone()?;
        let color = self.gpu.read(&out[0], 4)?;
        let matter = self.gpu.read(&out[1], 4)?;
        let normal = self.tangent_map(true)?;
        let normal = self.gpu.read(&normal, 4)?;
        let packed = matter.as_chunks::<4>().0.iter().flat_map(|&[r, m, a, _]| [a, r, m, 255]).collect();
        Some([color, normal, packed])
    }

    /// The baked maps alone, by code name.
    pub fn read_baked(&mut self, channel: Channel) -> Option<Vec<u8>> {
        if channel == Channel::BakedNormal {
            let t = self.tangent_map(false)?;
            return self.gpu.read(&t, 4);
        }
        let k = match channel {
            Channel::Shade => 0,
            Channel::Edges => 1,
            Channel::Thickness => 2,
            _ => return None,
        };
        let all = self.gpu.read(&self.maps.as_ref()?.light, 4)?;
        Some(all.as_chunks::<4>().0.iter().flat_map(|p| [p[k], p[k], p[k], 255]).collect())
    }

    /// Height as sixteen bits would need its own format; eight are kept here, half is level.
    pub fn read_height(&self) -> Option<Vec<u8>> {
        let all = self.gpu.read(&self.stack.out.as_ref()?[1], 4)?;
        Some(all.as_chunks::<4>().0.iter().flat_map(|p| [p[3], p[3], p[3], 255]).collect())
    }

    fn tangent_map(&self, finished: bool) -> Option<Tex> {
        let (maps, skin) = (self.maps.as_ref()?, self.skin.as_ref()?);
        let normal = if finished { &self.stack.out.as_ref()?[2] } else { &self.grey };
        let rough = self.gpu.square(maps.size, F::Rgba8Unorm);
        let out = self.gpu.square(maps.size, F::Rgba8Unorm);
        let mut numbers = [0.0; view::VIEW];
        numbers[20] = f32::from(u8::from(finished));
        let mut e = self.gpu.begin();
        let mut what: Vec<gpu::Give> = (0..15).map(|_| gpu::Give::Nothing).collect();
        what[0] = gpu::Give::Numbers(&numbers);
        what[8] = gpu::Give::Picture(&normal.view);
        what[9] = gpu::Give::Picture(&maps.normal.view);
        let group = self.gpu.give(&self.p.tangent, &what);
        {
            let mut p = gpu::target(&mut e, &[&rough.view], Some(wgpu::Color::TRANSPARENT), None);
            p.set_pipeline(&self.p.tangent.pipeline);
            p.set_bind_group(0, &group, &[]);
            p.set_vertex_buffer(0, skin.corners.slice(..));
            p.draw(0..skin.count, 0..1);
        }
        self.spread_one(&mut e, maps, &rough, &out);
        self.gpu.end(e);
        Some(out)
    }
}

/// A direction in 32 bits.
fn pack(n: Vec3) -> u32 {
    let n = n / (n.x.abs() + n.y.abs() + n.z.abs()).max(1e-9);
    let e = if n.z >= 0.0 { [n.x, n.y] } else { [(1.0 - n.y.abs()).copysign(n.x), (1.0 - n.x.abs()).copysign(n.y)] };
    let [x, y] = e.map(|v| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16 as u16 as u32);
    x | y << 16
}
