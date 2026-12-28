//! MacDock patch: draws rust-glass's Liquid Glass inside gpui's render pass.
//!
//! The shaders in `glass/` are those of <https://github.com/MasterKPG/rust-glass>
//! (MIT OR Apache-2.0), unmodified. rust-glass copies what is below a glass
//! element out of its own scene; a dock has the desktop below it, which a
//! Wayland client cannot read, so the app hands over a picture of it instead
//! (`GlassBackdrop`). It is uploaded and blurred once, not every frame.

use bytemuck::{Pod, Zeroable};
use gpui::{GlassBackdrop, PaintSurface};
use gpui_util::collections::FxHashMap;

const MIPS: u32 = 6;
const BACKDROP_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    size: [f32; 2],
    tex_size: [f32; 2],
    light: [f32; 2],
    time: f32,
    ppp: f32,
    quality: f32,
    pad: [f32; 3],
}

struct Backdrop {
    bind_group: wgpu::BindGroup,
}

pub(crate) struct GlassRenderer {
    pipeline: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    main_layout: wgpu::BindGroupLayout,
    backdrop_layout: wgpu::BindGroupLayout,
    blur_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    globals: wgpu::Buffer,
    masks: wgpu::Buffer,
    elements: wgpu::Buffer,
    shapes: wgpu::Buffer,
    main: wgpu::BindGroup,
    format: wgpu::TextureFormat,
    backdrops: FxHashMap<u64, Backdrop>,
}

fn storage(device: &wgpu::Device, label: &str, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn main_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    buffers: [&wgpu::Buffer; 4],
) -> wgpu::BindGroup {
    let [globals, masks, elements, shapes] = buffers;
    fn entry(binding: u32, buffer: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
        wgpu::BindGroupEntry {
            binding,
            resource: buffer.as_entire_binding(),
        }
    }
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("glass"),
        layout,
        entries: &[
            entry(0, globals),
            entry(1, masks),
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
            entry(3, elements),
            entry(4, shapes),
        ],
    })
}

impl GlassRenderer {
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
    ) -> Self {
        let both = wgpu::ShaderStages::VERTEX_FRAGMENT;
        let frag = wgpu::ShaderStages::FRAGMENT;
        let buffer = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: both,
            ty: wgpu::BindingType::Buffer {
                ty,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: frag,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let sampler_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: frag,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let read = wgpu::BufferBindingType::Storage { read_only: true };
        let main_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glass"),
            entries: &[
                buffer(0, wgpu::BufferBindingType::Uniform),
                buffer(1, read),
                sampler_entry(2),
                buffer(3, read),
                buffer(4, read),
            ],
        });
        let backdrop_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glass_backdrop"),
            entries: &[texture(0)],
        });
        let blur_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glass_blur"),
            entries: &[texture(0), sampler_entry(1)],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("glass"),
            // The lens looks past the backdrop near the edge of the screen.
            // Repeating the last row there would show as streaks.
            address_mode_u: wgpu::AddressMode::MirrorRepeat,
            address_mode_v: wgpu::AddressMode::MirrorRepeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let glass_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rust-glass"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(include_str!("glass/common.wgsl"), include_str!("glass/glass.wgsl")).into(),
            ),
        });
        let blur_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rust-glass blur"),
            source: wgpu::ShaderSource::Wgsl(include_str!("glass/blur.wgsl").into()),
        });
        let pipeline = |label: &str,
                        module: &wgpu::ShaderModule,
                        layouts: &[Option<&wgpu::BindGroupLayout>],
                        topology,
                        target: wgpu::ColorTargetState,
                        depth_stencil| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: layouts,
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some("vs"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some("fs"),
                    targets: &[Some(target)],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology,
                    ..Default::default()
                },
                depth_stencil,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let glass = pipeline(
            "glass",
            &glass_module,
            &[Some(&main_layout), Some(&backdrop_layout)],
            wgpu::PrimitiveTopology::TriangleStrip,
            wgpu::ColorTargetState {
                format,
                // The shader's output is premultiplied.
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            },
            // As gpui's own blended pipelines: the viewport sets the depth.
            Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Greater),
                stencil: Default::default(),
                bias: Default::default(),
            }),
        );
        let blur = pipeline(
            "glass_blur",
            &blur_module,
            &[Some(&blur_layout)],
            wgpu::PrimitiveTopology::TriangleList,
            wgpu::ColorTargetState {
                format: BACKDROP_FORMAT,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            },
            None,
        );
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glass_globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // Clipping is gpui's (scissor), so no mask is ever referenced.
        let masks = storage(device, "glass_masks", 64);
        let elements = storage(device, "glass_elements", 240 * 8);
        let shapes = storage(device, "glass_shapes", 80 * 16);
        let main = main_bind_group(device, &main_layout, &sampler, [&globals, &masks, &elements, &shapes]);
        Self {
            pipeline: glass,
            blur,
            main_layout,
            backdrop_layout,
            blur_layout,
            sampler,
            globals,
            masks,
            elements,
            shapes,
            main,
            format,
            backdrops: FxHashMap::default(),
        }
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// Uploads this frame's elements, and any backdrop not seen before. Must
    /// run before the main pass begins.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        surfaces: &[PaintSurface],
        size: [f32; 2],
    ) {
        let Some(first) = surfaces.first() else { return };
        let mut elements: Vec<[u32; 60]> = Vec::with_capacity(surfaces.len());
        let mut shapes: Vec<[u32; 20]> = Vec::new();
        for surface in surfaces {
            let mut element = surface.glass.element;
            element[12] = shapes.len() as u32;
            element[13] = surface.glass.shapes.len() as u32;
            elements.push(element);
            shapes.extend_from_slice(&surface.glass.shapes);
        }
        let element_bytes: &[u8] = bytemuck::cast_slice(&elements);
        let shape_bytes: &[u8] = bytemuck::cast_slice(&shapes);
        let mut grown = false;
        if element_bytes.len() as u64 > self.elements.size() {
            self.elements = storage(device, "glass_elements", element_bytes.len() as u64 * 2);
            grown = true;
        }
        if shape_bytes.len() as u64 > self.shapes.size() {
            self.shapes = storage(device, "glass_shapes", shape_bytes.len() as u64 * 2);
            grown = true;
        }
        if grown {
            self.main = main_bind_group(
                device,
                &self.main_layout,
                &self.sampler,
                [&self.globals, &self.masks, &self.elements, &self.shapes],
            );
        }
        queue.write_buffer(&self.elements, 0, element_bytes);
        queue.write_buffer(&self.shapes, 0, shape_bytes);
        let ppp = f32::from_bits(first.glass.element[59]).max(1.0);
        queue.write_buffer(
            &self.globals,
            0,
            bytemuck::bytes_of(&Globals {
                size,
                tex_size: size,
                light: first.glass.light,
                time: 0.0,
                ppp,
                quality: 0.0,
                pad: [0.0; 3],
            }),
        );

        self.backdrops
            .retain(|id, _| surfaces.iter().any(|s| s.glass.backdrop.id == *id));
        for surface in surfaces {
            let backdrop = &surface.glass.backdrop;
            if !self.backdrops.contains_key(&backdrop.id) {
                let made = self.upload(device, queue, encoder, backdrop);
                self.backdrops.insert(backdrop.id, made);
            }
        }
    }

    fn upload(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        backdrop: &GlassBackdrop,
    ) -> Backdrop {
        let (width, height) = (backdrop.width.max(1), backdrop.height.max(1));
        let mips = MIPS.min(width.min(height).ilog2() + 1);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glass_backdrop"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: mips,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: BACKDROP_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        queue.write_texture(
            texture.as_image_copy(),
            &backdrop.rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        let level = |mip| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: mip,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        for mip in 1..mips {
            let source = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("glass_blur"),
                layout: &self.blur_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&level(mip - 1)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
            let target = level(mip);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("glass_blur"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.blur);
            pass.set_bind_group(0, &source, &[]);
            pass.draw(0..3, 0..1);
        }
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glass_backdrop"),
            layout: &self.backdrop_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&texture.create_view(&Default::default())),
            }],
        });
        Backdrop { bind_group }
    }

    /// Draws `surfaces[range]`. Leaves its own bind groups set: the caller
    /// restores group 0.
    pub fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        surfaces: &[PaintSurface],
        range: std::ops::Range<usize>,
    ) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.main, &[]);
        for index in range {
            let Some(backdrop) = self.backdrops.get(&surfaces[index].glass.backdrop.id) else {
                continue;
            };
            pass.set_bind_group(1, &backdrop.bind_group, &[]);
            pass.draw(0..4, index as u32..index as u32 + 1);
        }
    }
}
