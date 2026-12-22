//! Drawing with wgpu. Everything here is a function of the current state:
//! no decisions about what to show are made in this file.

use crate::camera::View;
use crate::cover::{Piece, local_rect};
use crate::labels::{Quad, Quads};
use crate::overlay::{AreaVertex, Built, Step, Stroke};
use crate::prepare::{
    FILL_WATER, FillVertex, LINE_BUILDING, LINE_ROAD, LINE_TUNNEL, LineInstance, MeshVertex,
    Prepared, Range,
};
use crate::style::{self, ROWS, Row, SCENE, Theme, rgb};
use crate::text::{ATLAS, Atlas};
use bytemuck::{Pod, Zeroable};
use geocore::Class;
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    matrix: [[f32; 4]; 4],
    eye: [f32; 4],
    globe: [f32; 4],
    misc: [f32; 4],
    screen: [f32; 4],
    angles: [f32; 4],
    land: [f32; 4],
    sky: [f32; 4],
    space: [f32; 4],
    glow: [f32; 4],
    graticule: [f32; 4],
    wall: [f32; 4],
    more: [f32; 4],
    cap: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct DrawData {
    offset: [f32; 2],
    scale: f32,
    pad: f32,
    clip: [f32; 4],
}

/// Buffers of one tile.
pub struct GpuTile {
    fills: Option<(wgpu::Buffer, wgpu::Buffer)>,
    fill_ranges: Vec<Range>,
    lines: Option<wgpu::Buffer>,
    line_ranges: Vec<Range>,
    mesh: Option<(wgpu::Buffer, wgpu::Buffer, u32)>,
    pub bytes: usize,
}

/// A buffer that grows and is rewritten every frame.
struct Stream {
    buffer: wgpu::Buffer,
    usage: wgpu::BufferUsages,
}

impl Stream {
    fn new(device: &wgpu::Device, usage: wgpu::BufferUsages, size: u64) -> Self {
        let usage = usage | wgpu::BufferUsages::COPY_DST;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("stream"),
            size,
            usage,
            mapped_at_creation: false,
        });
        Self { buffer, usage }
    }

    /// True when the buffer was replaced by a larger one.
    fn write(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, data: &[u8]) -> bool {
        let need = data.len() as u64;
        let grow = need > self.buffer.size();
        if grow {
            *self = Self::new(device, self.usage, need.next_power_of_two());
        }
        if need > 0 {
            queue.write_buffer(&self.buffer, 0, data);
        }
        grow
    }
}

struct Targets {
    size: [u32; 2],
    color: Option<wgpu::TextureView>,
    depth: wgpu::TextureView,
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    samples: u32,
    back: wgpu::RenderPipeline,
    area: wgpu::RenderPipeline,
    line: wgpu::RenderPipeline,
    casing: wgpu::RenderPipeline,
    mesh: wgpu::RenderPipeline,
    user_area: wgpu::RenderPipeline,
    stroke: wgpu::RenderPipeline,
    quad: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    group: wgpu::BindGroup,
    globals: wgpu::Buffer,
    rows: wgpu::Buffer,
    draws: Stream,
    draw_stride: u32,
    atlas: wgpu::Texture,
    quads: Stream,
    strokes: Stream,
    user_vertices: Stream,
    user_indices: Stream,
    targets: Option<Targets>,
}

/// Everything a frame depends on.
pub struct Frame<'a> {
    pub view: &'a View,
    pub theme: Theme,
    pub rows: &'a [Row],
    pub pieces: Vec<(Piece, &'a GpuTile)>,
    /// 0 = flat buildings, 1 = full height.
    pub growth: f32,
    pub overlay: Option<&'a Built>,
    pub quads: &'a Quads,
    pub points: &'a [Quad],
}

const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;

fn c4(hex: u32, a: f32) -> [f32; 4] {
    let [r, g, b] = rgb(hex);
    [r, g, b, a]
}

impl Renderer {
    /// Smallest limits the engine works with: those of WebGL 2.
    pub fn limits(adapter: &wgpu::Adapter) -> wgpu::Limits {
        wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits())
    }

    /// `format` must not be an sRGB one: colours are blended as they are.
    pub fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        format: wgpu::TextureFormat,
        samples: u32,
    ) -> Self {
        let source = include_str!("shader.wgsl").replace("ROW_COUNT", &format!("{ROWS}u"));
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("map"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let uniform = |binding, dynamic, size| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: dynamic,
                min_binding_size: wgpu::BufferSize::new(size as u64),
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("map"),
            entries: &[
                uniform(0, false, size_of::<Globals>()),
                uniform(1, false, ROWS * size_of::<Row>()),
                uniform(2, true, size_of::<DrawData>()),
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
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("map"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |vs: &str,
                        fs: &str,
                        buffer: Option<(usize, bool, &[wgpu::VertexAttribute])>,
                        solid: bool| {
            let buffers = buffer.map(|(stride, instanced, attributes)| wgpu::VertexBufferLayout {
                array_stride: stride as u64,
                step_mode: if instanced {
                    wgpu::VertexStepMode::Instance
                } else {
                    wgpu::VertexStepMode::Vertex
                },
                attributes,
            });
            let buffers: &[Option<wgpu::VertexBufferLayout>] =
                if buffers.is_some() { &[buffers] } else { &[] };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(vs),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers,
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(solid),
                    depth_compare: Some(if solid {
                        wgpu::CompareFunction::LessEqual
                    } else {
                        wgpu::CompareFunction::Always
                    }),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: samples,
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let line_attributes = wgpu::vertex_attr_array![0 => Sint16x4, 1 => Uint16x2, 2 => Float32];
        let line_buffer = Some((size_of::<LineInstance>(), true, &line_attributes[..]));
        let buffer = |size: usize| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("uniform"),
                size: size as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let (globals, rows) = (
            buffer(size_of::<Globals>()),
            buffer(ROWS * size_of::<Row>()),
        );
        let draw_stride = device.limits().min_uniform_buffer_offset_alignment.max(32);
        let draws = Stream::new(
            &device,
            wgpu::BufferUsages::UNIFORM,
            u64::from(draw_stride) * 64,
        );
        let atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("atlas"),
            size: wgpu::Extent3d {
                width: ATLAS[0],
                height: ATLAS[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let vertex = wgpu::BufferUsages::VERTEX;
        Self {
            back: pipeline("vs_back", "fs_back", None, false),
            area: pipeline(
                "vs_area",
                "fs_area",
                Some((
                    size_of::<FillVertex>(),
                    false,
                    &wgpu::vertex_attr_array![0 => Sint16x2, 1 => Uint16x2],
                )),
                false,
            ),
            line: pipeline("vs_line", "fs_line", line_buffer, false),
            casing: pipeline("vs_casing", "fs_line", line_buffer, false),
            mesh: pipeline(
                "vs_mesh",
                "fs_mesh",
                Some((
                    size_of::<MeshVertex>(),
                    false,
                    &wgpu::vertex_attr_array![0 => Sint16x2, 1 => Uint16x2, 2 => Snorm8x4],
                )),
                true,
            ),
            user_area: pipeline(
                "vs_user_area",
                "fs_area",
                Some((
                    size_of::<AreaVertex>(),
                    false,
                    &wgpu::vertex_attr_array![0 => Float32x2, 1 => Unorm8x4],
                )),
                false,
            ),
            stroke: pipeline(
                "vs_stroke",
                "fs_stroke",
                Some((
                    size_of::<Stroke>(),
                    true,
                    &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Unorm8x4, 3 => Unorm8x4, 4 => Float32x2],
                )),
                false,
            ),
            quad: pipeline(
                "vs_quad",
                "fs_quad",
                Some((
                    size_of::<Quad>(),
                    true,
                    &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x2, 2 => Uint16x4, 3 => Unorm8x4, 4 => Unorm8x4, 5 => Float32x3],
                )),
                false,
            ),
            group: Self::group(&device, &layout, &globals, &rows, &draws.buffer, &atlas),
            layout,
            globals,
            rows,
            draws,
            draw_stride,
            atlas,
            quads: Stream::new(&device, vertex, 1 << 16),
            strokes: Stream::new(&device, vertex, 1 << 12),
            user_vertices: Stream::new(&device, vertex, 1 << 12),
            user_indices: Stream::new(&device, wgpu::BufferUsages::INDEX, 1 << 12),
            targets: None,
            device,
            queue,
            format,
            samples,
        }
    }

    fn group(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        globals: &wgpu::Buffer,
        rows: &wgpu::Buffer,
        draws: &wgpu::Buffer,
        atlas: &wgpu::Texture,
    ) -> wgpu::BindGroup {
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("map"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: globals.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: rows.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: draws,
                        offset: 0,
                        size: wgpu::BufferSize::new(size_of::<DrawData>() as u64),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(
                        &atlas.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        })
    }

    pub fn upload(&self, p: &Prepared) -> GpuTile {
        let make = |usage, data: &[u8]| {
            self.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("tile"),
                    contents: data,
                    usage,
                })
        };
        let (v, i) = (wgpu::BufferUsages::VERTEX, wgpu::BufferUsages::INDEX);
        GpuTile {
            fills: (!p.fill_indices.is_empty()).then(|| {
                (
                    make(v, bytemuck::cast_slice(&p.fill_vertices)),
                    make(i, bytemuck::cast_slice(&p.fill_indices)),
                )
            }),
            fill_ranges: p.fill_ranges.clone(),
            lines: (!p.lines.is_empty()).then(|| make(v, bytemuck::cast_slice(&p.lines))),
            line_ranges: p.line_ranges.clone(),
            mesh: (!p.mesh_indices.is_empty()).then(|| {
                (
                    make(v, bytemuck::cast_slice(&p.mesh_vertices)),
                    make(i, bytemuck::cast_slice(&p.mesh_indices)),
                    p.mesh_indices.len() as u32,
                )
            }),
            bytes: p.gpu_bytes(),
        }
    }

    pub fn update_atlas(&self, atlas: &mut Atlas) {
        for (r, data) in atlas.pending.drain(..) {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.atlas,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: r[0],
                        y: r[1],
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(r[2]),
                    rows_per_image: Some(r[3]),
                },
                wgpu::Extent3d {
                    width: r[2],
                    height: r[3],
                    depth_or_array_layers: 1,
                },
            );
        }
        atlas.restarted = false;
    }

    pub fn update_overlay(&mut self, b: &Built) {
        self.strokes
            .write(&self.device, &self.queue, bytemuck::cast_slice(&b.strokes));
        self.user_vertices
            .write(&self.device, &self.queue, bytemuck::cast_slice(&b.vertices));
        self.user_indices
            .write(&self.device, &self.queue, bytemuck::cast_slice(&b.indices));
    }

    /// Bytes in textures and shared buffers, without tiles.
    pub fn shared_bytes(&self) -> usize {
        let t = self.targets.as_ref().map_or(0, |t| {
            let px = t.size[0] as usize * t.size[1] as usize * self.samples as usize;
            px * if t.color.is_some() { 8 } else { 4 }
        });
        let streams = [
            &self.draws,
            &self.quads,
            &self.strokes,
            &self.user_vertices,
            &self.user_indices,
        ];
        t + (ATLAS[0] * ATLAS[1]) as usize
            + streams
                .iter()
                .map(|s| s.buffer.size() as usize)
                .sum::<usize>()
    }

    fn target(&mut self, size: [u32; 2]) {
        if self.targets.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let make = |format| {
            self.device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("target"),
                    size: wgpu::Extent3d {
                        width: size[0],
                        height: size[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: self.samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
                .create_view(&Default::default())
        };
        self.targets = Some(Targets {
            size,
            color: (self.samples > 1).then(|| make(self.format)),
            depth: make(DEPTH),
        });
    }

    fn globals(&self, f: &Frame) -> Globals {
        let v = f.view;
        let t = f.theme as usize;
        let e = v.eye();
        let (sp, cp) = v.camera.pitch.to_radians().sin_cos();
        let (sb, cb) = v.camera.bearing.to_radians().sin_cos();
        let q = |a: [f64; 4]| a.map(|x| x as f32);
        Globals {
            matrix: v.matrix(),
            eye: q([e[0], e[1], e[2], v.distance]),
            globe: q([v.globe, v.radius, v.world_size, v.camera.center.y]),
            misc: q([v.sin_lat, v.cos_lat, v.viewport.ratio, f64::from(f.growth)]),
            screen: q([
                v.viewport.width,
                v.viewport.height,
                v.origin[0],
                v.origin[1],
            ]),
            angles: q([sp, cp, sb, cb]),
            land: c4(SCENE.land[t], 1.0),
            sky: c4(SCENE.sky[t], 1.0),
            space: c4(SCENE.space[t], 1.0),
            glow: c4(
                SCENE.glow[t],
                if f.theme == Theme::Dark { 1.0 } else { 0.7 },
            ),
            graticule: c4(SCENE.graticule[t], 1.0),
            wall: c4(SCENE.building_wall[t], 1.0),
            more: q([
                1.0 / v.meters_per_pixel(),
                (v.camera.center.x - 0.5) * std::f64::consts::TAU,
                if f.theme == Theme::Dark { 1.0 } else { 0.15 },
                0.0,
            ]),
            cap: style::row_of(Class::OCEAN).map_or([0.0; 4], |i| f.rows[usize::from(i)].ink),
        }
    }

    pub fn draw(&mut self, f: &Frame, target: &wgpu::TextureView, size: [u32; 2]) {
        self.target(size);
        let globals = self.globals(f);
        self.queue
            .write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));
        self.queue
            .write_buffer(&self.rows, 0, bytemuck::cast_slice(f.rows));

        // One uniform slot per piece, and the last one for the overlay.
        let mut slots: Vec<DrawData> = f
            .pieces
            .iter()
            .map(|(p, _)| {
                let (o, side) = local_rect(f.view, p.place);
                DrawData {
                    offset: o.map(|v| v as f32),
                    scale: (side / 4096.0) as f32,
                    pad: 0.0,
                    clip: p.clip,
                }
            })
            .collect();
        let overlay = f.overlay.map(|b| {
            let everywhere = [f32::MIN, f32::MIN, f32::MAX, f32::MAX];
            DrawData {
                offset: f.view.local(b.anchor).map(|v| v as f32),
                scale: (f.view.camera.zoom - b.zoom).exp2() as f32,
                pad: 0.0,
                clip: everywhere,
            }
        });
        slots.push(overlay.unwrap_or(DrawData::zeroed()));
        let stride = self.draw_stride as usize;
        let mut raw = vec![0u8; slots.len() * stride];
        for (chunk, s) in raw.chunks_exact_mut(stride).zip(&slots) {
            chunk[..size_of::<DrawData>()].copy_from_slice(bytemuck::bytes_of(s));
        }
        if self.draws.write(&self.device, &self.queue, &raw) {
            self.group = Self::group(
                &self.device,
                &self.layout,
                &self.globals,
                &self.rows,
                &self.draws.buffer,
                &self.atlas,
            );
        }
        let slot = |i: usize| [(i * stride) as u32];

        let parts = [f.points, &f.quads.plates, &f.quads.halos, &f.quads.glyphs];
        let all: Vec<Quad> = parts.concat();
        self.quads
            .write(&self.device, &self.queue, bytemuck::cast_slice(&all));

        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let Some(t) = &self.targets else { return };
            let (view, resolve) = match &t.color {
                Some(c) => (c, Some(target)),
                None => (target, None),
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("map"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: resolve,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: if resolve.is_some() {
                            wgpu::StoreOp::Discard
                        } else {
                            wgpu::StoreOp::Store
                        },
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.group, &slot(0));
            pass.set_pipeline(&self.back);
            pass.draw(0..3, 0..1);

            let fills = |pass: &mut wgpu::RenderPass, keys: std::ops::RangeInclusive<u32>| {
                pass.set_pipeline(&self.area);
                for key in keys {
                    for (i, (_, tile)) in f.pieces.iter().enumerate() {
                        let Some((v, idx)) = &tile.fills else {
                            continue;
                        };
                        for r in tile.fill_ranges.iter().filter(|r| r.key == key) {
                            pass.set_bind_group(0, &self.group, &slot(i));
                            pass.set_vertex_buffer(0, v.slice(..));
                            pass.set_index_buffer(idx.slice(..), wgpu::IndexFormat::Uint32);
                            pass.draw_indexed(r.start..r.start + r.count, 0, 0..1);
                        }
                    }
                }
            };
            let lines = |pass: &mut wgpu::RenderPass, key: u32, casing: bool| {
                pass.set_pipeline(if casing { &self.casing } else { &self.line });
                for (i, (_, tile)) in f.pieces.iter().enumerate() {
                    let Some(v) = &tile.lines else { continue };
                    for r in tile.line_ranges.iter().filter(|r| r.key == key) {
                        pass.set_bind_group(0, &self.group, &slot(i));
                        // An offset instead of a first instance: WebGL 2 has none.
                        let size = size_of::<LineInstance>() as u64;
                        pass.set_vertex_buffer(0, v.slice(u64::from(r.start) * size..));
                        pass.draw(0..6, 0..r.count);
                    }
                }
            };
            let meshes = |pass: &mut wgpu::RenderPass| {
                pass.set_pipeline(&self.mesh);
                for (i, (_, tile)) in f.pieces.iter().enumerate() {
                    let Some((v, idx, n)) = &tile.mesh else {
                        continue;
                    };
                    pass.set_bind_group(0, &self.group, &slot(i));
                    pass.set_vertex_buffer(0, v.slice(..));
                    pass.set_index_buffer(idx.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..*n, 0, 0..1);
                }
            };
            let mut keys: Vec<u32> = f
                .pieces
                .iter()
                .flat_map(|(_, t)| t.line_ranges.iter().map(|r| r.key))
                .collect();
            keys.sort_unstable();
            keys.dedup();

            fills(&mut pass, 0..=0);
            lines(&mut pass, 0, false);
            fills(&mut pass, FILL_WATER..=FILL_WATER + 1);
            let flat = f.growth <= 0.0;
            for key in keys.into_iter().filter(|k| *k > 0) {
                if key == LINE_BUILDING {
                    if flat {
                        meshes(&mut pass);
                        lines(&mut pass, key, true);
                    }
                } else if key == LINE_ROAD || key == LINE_TUNNEL || key > LINE_ROAD {
                    // All edges below all surfaces, so junctions are open.
                    lines(&mut pass, key, true);
                    lines(&mut pass, key, false);
                } else {
                    lines(&mut pass, key, false);
                }
            }
            if !flat {
                meshes(&mut pass);
            }
            if let Some(b) = f.overlay {
                pass.set_bind_group(0, &self.group, &slot(slots.len() - 1));
                for step in &b.steps {
                    match *step {
                        Step::Area { start, count } => {
                            pass.set_pipeline(&self.user_area);
                            pass.set_vertex_buffer(0, self.user_vertices.buffer.slice(..));
                            pass.set_index_buffer(
                                self.user_indices.buffer.slice(..),
                                wgpu::IndexFormat::Uint32,
                            );
                            pass.draw_indexed(start..start + count, 0, 0..1);
                        }
                        Step::Strokes { start, count } if count > 0 => {
                            pass.set_pipeline(&self.stroke);
                            let size = size_of::<Stroke>() as u64;
                            pass.set_vertex_buffer(
                                0,
                                self.strokes.buffer.slice(u64::from(start) * size..),
                            );
                            pass.draw(0..6, 0..count);
                        }
                        Step::Strokes { .. } => {}
                    }
                }
            }
            if !all.is_empty() {
                pass.set_bind_group(0, &self.group, &slot(0));
                pass.set_pipeline(&self.quad);
                pass.set_vertex_buffer(0, self.quads.buffer.slice(..));
                pass.draw(0..6, 0..all.len() as u32);
            }
        }
        self.queue.submit([encoder.finish()]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shader_constants_match() {
        let s = include_str!("shader.wgsl");
        assert_eq!(s.matches("ROW_COUNT").count(), 1);
        assert!(s.contains(&format!("ATLAS = vec2f({}.0, {}.0)", ATLAS[0], ATLAS[1])));
        assert!(s.contains(&format!("const FAR: f32 = {:.1};", crate::camera::FAR)));
    }
}
