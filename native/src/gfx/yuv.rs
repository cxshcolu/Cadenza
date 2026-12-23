// gpu nv12 and i420 (yuv420p) to rgba8 converter so video frames upload raw chroma planes (~62% smaller than rgba) with zero cpu color conversion

use super::{Gpu, LAYER_FORMAT};
use std::borrow::Cow;

const YUV_WGSL: &str = r#"
struct Params {
    mode: u32, // 0 = NV12 (t_y = Y, t_u = interleaved UV), 1 = I420 (t_y = Y, t_u = U, t_v = V)
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
};

@group(0) @binding(0) var s_lin: sampler;
@group(0) @binding(1) var t_y: texture_2d<f32>;
@group(0) @binding(2) var t_u: texture_2d<f32>;
@group(0) @binding(3) var t_v: texture_2d<f32>;
@group(0) @binding(4) var<uniform> params: Params;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VsOut {
    let x = f32((idx << 1u) & 2u);
    let y = f32(idx & 2u);
    var out: VsOut;
    out.pos = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    out.uv = vec2<f32>(x, y);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let y_raw = textureSample(t_y, s_lin, in.uv).r;
    var cb: f32;
    var cr: f32;
    if (params.mode == 0u) {
        let uv_s = textureSample(t_u, s_lin, in.uv).rg;
        cb = uv_s.x - 0.5;
        cr = uv_s.y - 0.5;
    } else {
        cb = textureSample(t_u, s_lin, in.uv).r - 0.5;
        cr = textureSample(t_v, s_lin, in.uv).r - 0.5;
    }
    // bt.709 limited-range yuv to rgb
    let y = max(0.0, (y_raw - (16.0 / 255.0)) * (255.0 / 219.0));
    let r = clamp(y + 1.5748 * cr, 0.0, 1.0);
    let g = clamp(y - 0.1873 * cb - 0.4681 * cr, 0.0, 1.0);
    let b = clamp(y + 1.8556 * cb, 0.0, 1.0);
    return vec4<f32>(r, g, b, 1.0);
}
"#;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum YuvLayout {
    Nv12,
    I420,
}

pub struct YuvPlanes<'a> {
    pub layout: YuvLayout,
    pub width: u32,
    pub height: u32,
    pub y: &'a [u8],
    pub y_stride: u32,
    pub u: &'a [u8],
    pub u_stride: u32,
    pub v: &'a [u8],
    pub v_stride: u32,
}

struct PlaneSlot {
    layout: YuvLayout,
    width: u32,
    height: u32,
    tex_y: wgpu::Texture,
    tex_u: wgpu::Texture,
    tex_v: wgpu::Texture,
    bind: wgpu::BindGroup,
}

pub(crate) struct YuvConverter {
    pipeline: wgpu::RenderPipeline,
    bind_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniform_nv12: wgpu::Buffer,
    uniform_i420: wgpu::Buffer,
    slot: Option<PlaneSlot>,
}

impl YuvConverter {
    pub fn new(gpu: &Gpu) -> Self {
        let shader = gpu.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("cadenza-yuv-shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(YUV_WGSL)),
        });
        let bind_layout = gpu.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cadenza-yuv-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let pipe_layout = gpu.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("cadenza-yuv-pipe-layout"),
            bind_group_layouts: &[Some(&bind_layout)],
            immediate_size: 0,
        });
        let pipeline = gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("cadenza-yuv-pipe"),
            layout: Some(&pipe_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: LAYER_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("cadenza-yuv-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let make_uni = |mode: u32| {
            let buf = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("cadenza-yuv-params"),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let data: [u32; 4] = [mode, 0, 0, 0];
            gpu.queue.write_buffer(&buf, 0, bytemuck::cast_slice(&data));
            buf
        };
        Self {
            pipeline,
            bind_layout,
            sampler,
            uniform_nv12: make_uni(0),
            uniform_i420: make_uni(1),
            slot: None,
        }
    }

    pub fn trim(&mut self) {
        if let Some(old) = self.slot.take() {
            old.tex_y.destroy();
            old.tex_u.destroy();
            old.tex_v.destroy();
        }
    }

    fn ensure_slot(&mut self, gpu: &Gpu, layout: YuvLayout, width: u32, height: u32) {
        let reuse = self
            .slot
            .as_ref()
            .is_some_and(|s| s.layout == layout && s.width == width && s.height == height);
        if !reuse {
            self.trim();
            let cw = (width / 2).max(1);
            let ch = (height / 2).max(1);
            let make_tex = |w: u32, h: u32, fmt: wgpu::TextureFormat| {
                gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: None,
                    size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: fmt,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                })
            };
            let tex_y = make_tex(width, height, wgpu::TextureFormat::R8Unorm);
            let (tex_u, tex_v, uni) = match layout {
                YuvLayout::Nv12 => (
                    make_tex(cw, ch, wgpu::TextureFormat::Rg8Unorm),
                    make_tex(1, 1, wgpu::TextureFormat::R8Unorm),
                    &self.uniform_nv12,
                ),
                YuvLayout::I420 => (
                    make_tex(cw, ch, wgpu::TextureFormat::R8Unorm),
                    make_tex(cw, ch, wgpu::TextureFormat::R8Unorm),
                    &self.uniform_i420,
                ),
            };
            let vy = tex_y.create_view(&wgpu::TextureViewDescriptor::default());
            let vu = tex_u.create_view(&wgpu::TextureViewDescriptor::default());
            let vv = tex_v.create_view(&wgpu::TextureViewDescriptor::default());
            let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("cadenza-yuv-bind"),
                layout: &self.bind_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&vy) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&vu) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&vv) },
                    wgpu::BindGroupEntry { binding: 4, resource: uni.as_entire_binding() },
                ],
            });
            self.slot = Some(PlaneSlot { layout, width, height, tex_y, tex_u, tex_v, bind });
        }
    }

    pub fn convert(&mut self, gpu: &Gpu, planes: &YuvPlanes<'_>, target: &wgpu::TextureView) {
        let w = planes.width.max(2);
        let h = planes.height.max(2);
        let cw = (w / 2).max(1);
        let ch = (h / 2).max(1);
        self.ensure_slot(gpu, planes.layout, w, h);
        let slot = self.slot.as_ref().unwrap();

        let upload = |tex: &wgpu::Texture, data: &[u8], stride: u32, tw: u32, th: u32| {
            gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(th),
                },
                wgpu::Extent3d { width: tw, height: th, depth_or_array_layers: 1 },
            );
        };

        upload(&slot.tex_y, planes.y, planes.y_stride, w, h);
        match planes.layout {
            YuvLayout::Nv12 => {
                upload(&slot.tex_u, planes.u, planes.u_stride, cw, ch);
            }
            YuvLayout::I420 => {
                upload(&slot.tex_u, planes.u, planes.u_stride, cw, ch);
                upload(&slot.tex_v, planes.v, planes.v_stride, cw, ch);
            }
        }

        let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("cadenza-yuv-enc"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("cadenza-yuv-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &slot.bind, &[]);
            pass.draw(0..3, 0..1);
        }
        gpu.queue.submit([encoder.finish()]);
    }
}
