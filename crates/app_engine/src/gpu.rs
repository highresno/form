//! The graphics card, with less to write each time.

use std::sync::Arc;
use wgpu::TextureFormat as F;

/// What a shader is given, in the order of its numbers.
#[derive(Clone, Copy, PartialEq)]
pub enum Slot {
    Numbers,
    List,
    /// Read pixel by pixel.
    Pixels,
    Whole,
    Smooth,
    Sampler,
    /// Not used by this one.
    Skip,
}

pub enum Give<'a> {
    Numbers(&'a [f32]),
    List(&'a wgpu::Buffer),
    Picture(&'a wgpu::TextureView),
    Sampler(&'a wgpu::Sampler),
    Nothing,
}

#[derive(Clone)]
pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

pub struct Pass {
    pub pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    slots: Vec<Slot>,
}

/// How a pass draws, apart from what it draws on.
#[derive(Clone, Copy)]
pub struct Way<'a> {
    pub vertex: &'a str,
    pub corners: bool,
    pub strip: bool,
    pub depth: Option<(bool, wgpu::CompareFunction)>,
    pub samples: u32,
    pub blend: Option<wgpu::BlendState>,
    pub cull: bool,
}

pub const SCREEN: Way<'static> =
    Way { vertex: "screen", corners: false, strip: false, depth: None, samples: 1, blend: None, cull: false };

pub const OVER: wgpu::BlendState = wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING;
pub const MAX: wgpu::BlendState = {
    let c = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Max,
    };
    wgpu::BlendState { color: c, alpha: c }
};

pub const DEPTH: F = F::Depth32Float;

/// One corner of a triangle as the card has it.
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct GpuCorner {
    pub point: [f32; 3],
    pub normal: [f32; 3],
    pub cage: [f32; 3],
    pub uv: [f32; 2],
    pub tangent: [f32; 4],
    pub id: u32,
    /// Corners of the face it belongs to.
    pub corners: u32,
}

const CORNER: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32x2, 4 => Float32x4, 5 => Uint32, 6 => Uint32];

/// A picture on the card.
#[derive(Clone)]
pub struct Tex {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
}

impl Tex {
    pub fn size(&self) -> [u32; 2] {
        [self.texture.width(), self.texture.height()]
    }

    pub fn level(&self, level: u32) -> wgpu::TextureView {
        self.texture.create_view(&wgpu::TextureViewDescriptor {
            base_mip_level: level,
            mip_level_count: Some(1),
            ..Default::default()
        })
    }
}

impl Gpu {
    pub fn module(&self, name: &str, code: &str) -> Arc<wgpu::ShaderModule> {
        Arc::new(self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(name),
            source: wgpu::ShaderSource::Wgsl(code.into()),
        }))
    }

    pub fn pass(&self, module: &wgpu::ShaderModule, name: &str, slots: &[Slot], targets: &[F], way: Way) -> Pass {
        let texture = |filterable| wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let entries: Vec<_> = slots
            .iter()
            .enumerate()
            .filter_map(|(i, slot)| {
                let ty = match slot {
                    Slot::Numbers | Slot::List => wgpu::BindingType::Buffer {
                        ty: if *slot == Slot::List {
                            wgpu::BufferBindingType::Storage { read_only: true }
                        } else {
                            wgpu::BufferBindingType::Uniform
                        },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    Slot::Pixels => texture(false),
                    Slot::Smooth => texture(true),
                    Slot::Whole => wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    Slot::Sampler => wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    Slot::Skip => return None,
                };
                Some(wgpu::BindGroupLayoutEntry {
                    binding: i as u32,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty,
                    count: None,
                })
            })
            .collect();
        let layout = self
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(name), entries: &entries });
        let whole = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(name),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let targets: Vec<_> = targets
            .iter()
            .map(|&format| {
                Some(wgpu::ColorTargetState { format, blend: way.blend, write_mask: wgpu::ColorWrites::ALL })
            })
            .collect();
        let buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<GpuCorner>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &CORNER,
        })];
        let pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(name),
            layout: Some(&whole),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some(way.vertex),
                compilation_options: Default::default(),
                buffers: &buffers[..usize::from(way.corners)],
            },
            primitive: wgpu::PrimitiveState {
                topology: if way.strip {
                    wgpu::PrimitiveTopology::TriangleStrip
                } else {
                    wgpu::PrimitiveTopology::TriangleList
                },
                cull_mode: way.cull.then_some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: way.depth.map(|(write, compare)| wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(write),
                depth_compare: Some(compare),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: way.samples, ..Default::default() },
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some(name),
                compilation_options: Default::default(),
                targets: &targets,
            }),
            multiview_mask: None,
            cache: None,
        });
        Pass { pipeline, layout, slots: slots.to_vec() }
    }

    pub fn give(&self, pass: &Pass, what: &[Give]) -> wgpu::BindGroup {
        let numbers: Vec<Option<wgpu::Buffer>> = what
            .iter()
            .map(|g| match g {
                Give::Numbers(n) => Some(self.buffer(bytemuck::cast_slice(n), wgpu::BufferUsages::UNIFORM)),
                _ => None,
            })
            .collect();
        let entries: Vec<_> = what
            .iter()
            .zip(&numbers)
            .enumerate()
            .filter(|(i, _)| pass.slots.get(*i).is_some_and(|s| *s != Slot::Skip))
            .filter_map(|(i, (g, n))| {
                let resource = match g {
                    Give::Numbers(_) => n.as_ref()?.as_entire_binding(),
                    Give::List(b) => b.as_entire_binding(),
                    Give::Picture(v) => wgpu::BindingResource::TextureView(v),
                    Give::Sampler(s) => wgpu::BindingResource::Sampler(s),
                    Give::Nothing => return None,
                };
                Some(wgpu::BindGroupEntry { binding: i as u32, resource })
            })
            .collect();
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pass.layout,
            entries: &entries,
        })
    }

    pub fn buffer(&self, bytes: &[u8], usage: wgpu::BufferUsages) -> wgpu::Buffer {
        let size = (bytes.len() as u64).next_multiple_of(16).max(64);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        if !bytes.is_empty() {
            self.queue.write_buffer(&buffer, 0, bytes);
        }
        buffer
    }

    pub fn list<T: bytemuck::NoUninit>(&self, items: &[T]) -> wgpu::Buffer {
        self.buffer(bytemuck::cast_slice(items), wgpu::BufferUsages::STORAGE)
    }

    pub fn tex(&self, w: u32, h: u32, format: F, levels: u32, samples: u32) -> Tex {
        use wgpu::TextureUsages as U;
        let mut usage = U::RENDER_ATTACHMENT | U::TEXTURE_BINDING;
        if samples == 1 {
            usage |= U::COPY_SRC | U::COPY_DST;
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
            mip_level_count: levels,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        });
        Tex { view: texture.create_view(&Default::default()), texture }
    }

    pub fn square(&self, n: u32, format: F) -> Tex {
        self.tex(n, n, format, 1, 1)
    }

    /// `each`: bytes for one pixel.
    pub fn write(&self, tex: &Tex, level: u32, bytes: &[u8], each: u32) {
        let (w, h) = ((tex.texture.width() >> level).max(1), (tex.texture.height() >> level).max(1));
        if bytes.len() < (w * h * each) as usize {
            return;
        }
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex.texture,
                mip_level: level,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytes,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * each), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
    }

    pub fn begin(&self) -> wgpu::CommandEncoder {
        self.device.create_command_encoder(&Default::default())
    }

    pub fn end(&self, encoder: wgpu::CommandEncoder) {
        self.queue.submit([encoder.finish()]);
    }

    /// Fills whole pictures with one pass.
    pub fn run(&self, e: &mut wgpu::CommandEncoder, pass: &Pass, to: &[&wgpu::TextureView], what: &[Give]) {
        let group = self.give(pass, what);
        let mut p = target(e, to, Some(wgpu::Color::TRANSPARENT), None);
        p.set_pipeline(&pass.pipeline);
        p.set_bind_group(0, &group, &[]);
        p.draw(0..3, 0..1);
    }

    pub fn copy(&self, e: &mut wgpu::CommandEncoder, from: &Tex, to: &Tex) {
        e.copy_texture_to_texture(from.texture.as_image_copy(), to.texture.as_image_copy(), from.texture.size());
    }

    /// Waits for the card, so only for writing files. The bytes come back tightly packed.
    pub fn read(&self, tex: &Tex, each: u32) -> Option<Vec<u8>> {
        let [w, h] = tex.size();
        let row = (w * each).next_multiple_of(256);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row) * u64::from(h),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut e = self.begin();
        e.copy_texture_to_buffer(
            tex.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.end(e);
        let (say, hear) = std::sync::mpsc::channel();
        buffer.map_async(wgpu::MapMode::Read, .., move |r| {
            let _ = say.send(r.is_ok());
        });
        self.wait();
        if !hear.recv().unwrap_or(false) {
            return None;
        }
        let data = buffer.get_mapped_range(..).ok()?;
        let mut out = Vec::with_capacity((w * h * each) as usize);
        data.chunks(row as usize).for_each(|r| out.extend_from_slice(&r[..(w * each) as usize]));
        Some(out)
    }

    pub fn wait(&self) {
        let _ = self.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None });
    }
}

/// `clear` None keeps what is there.
pub fn target<'e>(
    e: &'e mut wgpu::CommandEncoder,
    to: &[&wgpu::TextureView],
    clear: Option<wgpu::Color>,
    depth: Option<(&wgpu::TextureView, bool)>,
) -> wgpu::RenderPass<'e> {
    let colors: Vec<_> = to
        .iter()
        .map(|view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: clear.map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear),
                    store: wgpu::StoreOp::Store,
                },
            })
        })
        .collect();
    e.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &colors,
        depth_stencil_attachment: depth.map(|(view, clear)| wgpu::RenderPassDepthStencilAttachment {
            view,
            depth_ops: Some(wgpu::Operations {
                load: if clear { wgpu::LoadOp::Clear(1.0) } else { wgpu::LoadOp::Load },
                store: wgpu::StoreOp::Store,
            }),
            stencil_ops: None,
        }),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}
