//! Drawing with wgpu. Everything here is a function of the current state:
//! no decisions about what to show are made in this file.

use crate::camera::View;
use crate::cover::{Piece, Placement, Reach, local_rect};
use crate::labels::{Quad, Quads};
use crate::overlay::{AreaVertex, Built, Marks, Step, Stroke};
use crate::prepare::{
    FILL_WATER, FillVertex, LINE_BUILDING, LINE_ROAD, LINE_TUNNEL, LineInstance, MeshVertex,
    Prepared, Range,
};
use crate::style::{self, Group, Look, ROWS, Row, SCENE, Surface, Theme, rgb};
use crate::terrain::{RIM, SLOPE_SIDE, Slope, Terrain};
use crate::text::{ATLAS, Atlas};
use bytemuck::{Pod, Zeroable};
use geocore::Class;
use geoformat::raster::{CELLS, SAMPLES};
use std::cell::OnceCell;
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
    relief: [f32; 4],
    light: [f32; 4],
    shade: [f32; 4],
    gleam: [f32; 4],
    flat_map: [f32; 4],
    slices: [[f32; 4]; SLICES],
    splits: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct DrawData {
    offset: [f32; 2],
    scale: f32,
    /// Of a picture.
    opacity: f32,
    clip: [f32; 4],
    relief: [f32; 4],
    bounds: [f32; 4],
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

/// Textures of one terrain tile.
pub struct GpuTerrain {
    slopes: wgpu::Texture,
    group: wgpu::BindGroup,
    pub bytes: usize,
}

/// Texture of one tile of a picture layer.
pub struct GpuPicture {
    group: wgpu::BindGroup,
    pub bytes: usize,
}

/// A part of such a tile at its place on the map.
pub struct Sheet<'a> {
    pub place: Placement,
    /// Visible part of the place, tile units.
    pub clip: [f32; 4],
    pub gpu: &'a GpuPicture,
    /// Corner in the texture (0..=1) and share of it per tile unit.
    pub window: [f32; 3],
    pub opacity: f32,
    /// Bounds of the layer, tile units of the place.
    pub bounds: [f32; 4],
    /// Width of the soft edge along them, tile units.
    pub edge: f32,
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

/// Pipelines of the layers that lie on the ground.
struct Layers {
    area: wgpu::RenderPipeline,
    line: wgpu::RenderPipeline,
    casing: wgpu::RenderPipeline,
    mesh: Solid,
    user_area: wgpu::RenderPipeline,
    stroke: wgpu::RenderPipeline,
    picture: wgpu::RenderPipeline,
}

/// Buildings. Translucent ones are drawn twice, first only into the depth:
/// otherwise walls would shine through each other.
struct Solid {
    depth: wgpu::RenderPipeline,
    color: wgpu::RenderPipeline,
}

/// What shaded slopes need. Made when they are first switched on.
struct Shading {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    /// Stands in for textures that a tile does not have.
    blank: wgpu::TextureView,
    nothing: wgpu::BindGroup,
}

/// Square grids of [`GRIDS`] cells; the last one has a skirt.
struct Grids {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    ranges: [std::ops::Range<u32>; 3],
}

/// What the raised surface needs. The flat map is first drawn from above into
/// a few slices, nearer ones in finer detail, and these cover the surface:
/// cascades as in shadow maps (Engel 2006), so every layer lies on the ground
/// exactly and keeps its shape.
struct Raised {
    layers: Layers,
    shade: wgpu::RenderPipeline,
    ground: wgpu::RenderPipeline,
    mesh: Solid,
    layout: wgpu::BindGroupLayout,
    /// Uniforms and their groups, one per slice.
    globals: [wgpu::Buffer; SLICES],
    groups: Vec<wgpu::BindGroup>,
    target: Option<SliceTarget>,
}

struct SliceTarget {
    size: [u32; 2],
    color: wgpu::TextureView,
    layers: Vec<wgpu::TextureView>,
    group: wgpu::BindGroup,
    /// The state of the map these pictures show.
    key: u64,
}

const SLICES: usize = 4;
/// Each takes 32 bytes in all slices together.
const SLICE_PIXELS: f64 = 4e6;
const GRIDS: [i32; 3] = [1, 16, 64];

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    samples: u32,
    shader: wgpu::ShaderModule,
    back: wgpu::RenderPipeline,
    layers: Layers,
    quad: wgpu::RenderPipeline,
    grids: OnceCell<Grids>,
    shading: OnceCell<Shading>,
    /// One texture for the fragment shader.
    picture_layout: wgpu::BindGroupLayout,
    raised: Option<Raised>,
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
    pub look: &'a Look,
    pub rows: &'a [Row],
    pub pieces: Vec<(Piece, &'a GpuTile)>,
    /// 0 = flat buildings, 1 = full height.
    pub growth: f32,
    /// Above land and water, the lowest first.
    pub sheets: Vec<Sheet<'a>>,
    pub overlay: Option<&'a Built>,
    pub quads: &'a Quads,
    pub marks: &'a Marks,
    pub relief: Option<ReliefFrame<'a>>,
}

/// Terrain tile behind a placement, and which part of it.
pub struct Plot<'a> {
    pub place: Placement,
    pub tile: Option<&'a GpuTerrain>,
    /// Corner in the terrain tile (0..=1) and share of it per tile unit.
    pub window: [f32; 3],
}

pub struct ReliefFrame<'a> {
    pub plots: Vec<Plot<'a>>,
    pub contours: Vec<(Piece, &'a GpuTile)>,
    /// Terrain under every piece of the map, for buildings.
    pub floors: Vec<Plot<'a>>,
    /// 0..=1.
    pub shade: f32,
    pub exaggeration: f32,
    /// Changes whenever the flat layers look different.
    pub key: u64,
}

const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;

fn c4(hex: u32, a: f32) -> [f32; 4] {
    let [r, g, b] = rgb(hex);
    [r, g, b, a]
}

type VertexInput<'a> = Option<(usize, bool, &'a [wgpu::VertexAttribute])>;

const MESH: &[wgpu::VertexAttribute] =
    &wgpu::vertex_attr_array![0 => Sint16x2, 1 => Uint16x2, 2 => Snorm8x4, 3 => Sint16x2];
const GRID: VertexInput = Some((8, false, &wgpu::vertex_attr_array![0 => Sint16x4]));

/// Makes pipelines that differ only in their entry points.
struct Maker<'a> {
    device: &'a wgpu::Device,
    shader: &'a wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    samples: u32,
    depth: bool,
    layouts: &'a [Option<&'a wgpu::BindGroupLayout>],
}

impl Maker<'_> {
    fn make(&self, vs: &str, fs: &str, buffer: VertexInput, solid: bool) -> wgpu::RenderPipeline {
        self.masked(vs, fs, buffer, solid, wgpu::ColorWrites::ALL)
    }

    fn solid(&self, vs: &str, fs: &str, buffer: VertexInput) -> Solid {
        Solid {
            depth: self.masked(vs, fs, buffer, true, wgpu::ColorWrites::empty()),
            color: self.make(vs, fs, buffer, true),
        }
    }

    fn masked(
        &self,
        vs: &str,
        fs: &str,
        buffer: VertexInput,
        solid: bool,
        write_mask: wgpu::ColorWrites,
    ) -> wgpu::RenderPipeline {
        let layout = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("map"),
                bind_group_layouts: self.layouts,
                immediate_size: 0,
            });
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
        self.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(vs),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: self.shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers,
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: self.depth.then(|| wgpu::DepthStencilState {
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
                    count: self.samples,
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: self.shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: self.format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
    }

    fn layers(&self, picture: &wgpu::BindGroupLayout) -> Layers {
        let with_picture = [self.layouts[0], Some(picture)];
        let line_attributes = wgpu::vertex_attr_array![0 => Sint16x4, 1 => Uint16x2, 2 => Float32];
        let line_buffer = Some((size_of::<LineInstance>(), true, &line_attributes[..]));
        Layers {
            area: self.make(
                "vs_area",
                "fs_area",
                Some((
                    size_of::<FillVertex>(),
                    false,
                    &wgpu::vertex_attr_array![0 => Sint16x2, 1 => Uint16x2],
                )),
                false,
            ),
            line: self.make("vs_line", "fs_line", line_buffer, false),
            casing: self.make("vs_casing", "fs_line", line_buffer, false),
            mesh: self.solid(
                "vs_mesh",
                "fs_mesh",
                Some((size_of::<MeshVertex>(), false, &MESH[..3])),
            ),
            user_area: self.make(
                "vs_user_area",
                "fs_area",
                Some((
                    size_of::<AreaVertex>(),
                    false,
                    &wgpu::vertex_attr_array![0 => Float32x2, 1 => Unorm8x4],
                )),
                false,
            ),
            stroke: self.make(
                "vs_stroke",
                "fs_stroke",
                Some((
                    size_of::<Stroke>(),
                    true,
                    &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Unorm8x4, 3 => Unorm8x4, 4 => Float32x2],
                )),
                false,
            ),
            picture: Maker {
                layouts: &with_picture,
                ..*self
            }
            .make("vs_picture", "fs_picture", GRID, false),
        }
    }
}

/// Grids of [`GRIDS`] cells over one tile.
fn grids() -> (Vec<[i16; 4]>, Vec<u32>, [std::ops::Range<u32>; 3]) {
    let (mut v, mut i) = (Vec::new(), Vec::new());
    let ranges = GRIDS.map(|n| {
        let start = i.len() as u32;
        // The skirt is one more ring of cells folded down.
        let s = i32::from(n == 64);
        let base = v.len() as u32;
        let side = (n + 1 + 2 * s) as u32;
        for y in -s..=n + s {
            for x in -s..=n + s {
                let inside = |k: i32| (k.clamp(0, n) * 4096 / n) as i16;
                let out = x < 0 || y < 0 || x > n || y > n;
                v.push([inside(x), inside(y), i16::from(out), 0]);
            }
        }
        for y in 0..side - 1 {
            for x in 0..side - 1 {
                let a = base + y * side + x;
                i.extend([a, a + 1, a + side, a + 1, a + side + 1, a + side]);
            }
        }
        start..i.len() as u32
    });
    (v, i, ranges)
}

fn texture_layout(device: &wgpu::Device, entries: &[(bool, bool)]) -> wgpu::BindGroupLayout {
    let entries: Vec<_> = entries
        .iter()
        .enumerate()
        .map(|(i, &(filterable, array))| wgpu::BindGroupLayoutEntry {
            binding: i as u32,
            visibility: if filterable {
                wgpu::ShaderStages::FRAGMENT
            } else {
                wgpu::ShaderStages::VERTEX
            },
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable },
                view_dimension: if array {
                    wgpu::TextureViewDimension::D2Array
                } else {
                    wgpu::TextureViewDimension::D2
                },
                multisampled: false,
            },
            count: None,
        })
        .collect();
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("textures"),
        entries: &entries,
    })
}

fn view_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    views: &[&wgpu::TextureView],
) -> wgpu::BindGroup {
    let entries: Vec<_> = views
        .iter()
        .enumerate()
        .map(|(i, v)| wgpu::BindGroupEntry {
            binding: i as u32,
            resource: wgpu::BindingResource::TextureView(v),
        })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("textures"),
        layout,
        entries: &entries,
    })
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
        let picture_layout = texture_layout(&device, &[(true, false)]);
        let maker = Maker {
            device: &device,
            shader: &shader,
            format,
            samples,
            depth: true,
            layouts: &[Some(&layout)],
        };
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
        let draw_stride = (size_of::<DrawData>() as u32)
            .next_multiple_of(device.limits().min_uniform_buffer_offset_alignment);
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
            back: maker.make("vs_back", "fs_back", None, false),
            layers: maker.layers(&picture_layout),
            quad: maker.make(
                "vs_quad",
                "fs_quad",
                Some((
                    size_of::<Quad>(),
                    true,
                    &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x2, 2 => Uint16x4, 3 => Unorm8x4, 4 => Unorm8x4, 5 => Float32x3],
                )),
                false,
            ),
            grids: OnceCell::new(),
            shading: OnceCell::new(),
            picture_layout,
            raised: None,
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
            shader,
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

    fn grids(&self) -> &Grids {
        self.grids.get_or_init(|| {
            let (vertices, indices, ranges) = grids();
            let make = |usage, contents| {
                self.device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("grid"),
                        contents,
                        usage,
                    })
            };
            Grids {
                vertices: make(wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&vertices)),
                indices: make(wgpu::BufferUsages::INDEX, bytemuck::cast_slice(&indices)),
                ranges,
            }
        })
    }

    /// A square of `rgba`, straight alpha; `None` when the size is wrong.
    pub fn upload_picture(&self, mut rgba: Vec<u8>) -> Option<GpuPicture> {
        let side = (rgba.len() / 4).isqrt();
        if !(1..=1024).contains(&side) || side * side * 4 != rgba.len() {
            return None;
        }
        // Filtering mixes colours by their weight only when they carry it:
        // transparent pixels would leave dark rims.
        for p in rgba.as_chunks_mut::<4>().0 {
            let a = u16::from(p[3]);
            for v in &mut p[..3] {
                *v = ((u16::from(*v) * a + 127) / 255) as u8;
            }
        }
        let t = self.texture([side as u32; 2], wgpu::TextureFormat::Rgba8Unorm);
        self.write(&t, [0; 2], [side; 2], &rgba);
        let view = t.create_view(&Default::default());
        Some(GpuPicture {
            group: view_group(&self.device, &self.picture_layout, &[&view]),
            bytes: rgba.len(),
        })
    }

    fn shading(&self) -> &Shading {
        self.shading.get_or_init(|| {
            let layout = texture_layout(&self.device, &[(true, false), (false, false)]);
            let pipeline = Maker {
                device: &self.device,
                shader: &self.shader,
                format: self.format,
                samples: self.samples,
                depth: true,
                layouts: &[Some(&self.layout), Some(&layout)],
            }
            .make("vs_shade", "fs_shade", GRID, false);
            let blank = |format| {
                self.texture([1, 1], format)
                    .create_view(&Default::default())
            };
            let level = blank(wgpu::TextureFormat::Rg16Float);
            let blank = blank(wgpu::TextureFormat::R32Float);
            Shading {
                nothing: view_group(&self.device, &layout, &[&level, &blank]),
                layout,
                pipeline,
                blank,
            }
        })
    }

    fn texture(&self, size: [u32; 2], format: wgpu::TextureFormat) -> wgpu::Texture {
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("terrain"),
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
    }

    /// All texels here take four bytes.
    fn write(&self, texture: &wgpu::Texture, at: [usize; 2], size: [usize; 2], data: &[u8]) {
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: at[0] as u32,
                    y: at[1] as u32,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size[0] as u32 * 4),
                rows_per_image: Some(size[1] as u32),
            },
            wgpu::Extent3d {
                width: size[0] as u32,
                height: size[1] as u32,
                depth_or_array_layers: 1,
            },
        );
    }

    pub fn upload_terrain(&self, t: &Terrain, raised: bool) -> GpuTerrain {
        let s = self.shading();
        let side = SLOPE_SIDE as u32;
        let slopes = self.texture([side; 2], wgpu::TextureFormat::Rg16Float);
        self.write(
            &slopes,
            [0; 2],
            [SLOPE_SIDE; 2],
            bytemuck::cast_slice(&t.slope_texture()),
        );
        let heights = raised.then(|| {
            let h = self.texture([SAMPLES as u32; 2], wgpu::TextureFormat::R32Float);
            self.write(&h, [0; 2], [SAMPLES; 2], bytemuck::cast_slice(&t.heights));
            h
        });
        let view = slopes.create_view(&Default::default());
        let high = heights.as_ref().map(|h| h.create_view(&Default::default()));
        GpuTerrain {
            group: view_group(
                &self.device,
                &s.layout,
                &[&view, high.as_ref().unwrap_or(&s.blank)],
            ),
            bytes: SLOPE_SIDE * SLOPE_SIDE * 4 + if raised { SAMPLES * SAMPLES * 4 } else { 0 },
            slopes,
        }
    }

    /// Slopes of the neighbour at (`dx`, `dy`), from [`Terrain::rim_for`].
    pub fn write_rim(&self, t: &GpuTerrain, dx: i32, dy: i32, rim: &[Slope]) {
        let span = |d: i32| match d {
            -1 => (0, RIM),
            1 => (RIM + CELLS, RIM),
            _ => (RIM, CELLS),
        };
        let ((x, w), (y, h)) = (span(dx), span(dy));
        self.write(&t.slopes, [x, y], [w, h], bytemuck::cast_slice(rim));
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
        let slices = self.raised.as_ref().and_then(|r| r.target.as_ref());
        let slices = slices.map_or(0, |t| {
            t.size[0] as usize * t.size[1] as usize * 4 * (SLICES + 4)
        });
        let grid = self
            .grids
            .get()
            .map_or(0, |s| s.vertices.size() + s.indices.size());
        t + slices
            + grid as usize
            + (ATLAS[0] * ATLAS[1]) as usize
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
        let look = f.look;
        let t = look.theme as usize;
        let e = v.eye();
        let (sp, cp) = v.camera.pitch.to_radians().sin_cos();
        let (sb, cb) = v.camera.bearing.to_radians().sin_cos();
        let q = |a: [f64; 4]| a.map(|x| x as f32);
        let r = f.relief.as_ref();
        // From the upper left of the screen: lit from below, relief looks
        // turned inside out.
        let (up, side) = (0.62, -0.5);
        let light = [cb * side + sb * up, sb * side - cb * up, 0.95];
        let long = light.iter().map(|v| v * v).sum::<f64>().sqrt();
        Globals {
            relief: q([
                v.ground().map_or(0.0, |g| g.base),
                v.rise,
                r.map_or(1.0, |r| f64::from(r.exaggeration)),
                r.map_or(0.0, |r| f64::from(r.shade)),
            ]),
            light: q([light[0] / long, light[1] / long, light[2] / long, 0.0]),
            shade: c4(SCENE.shade[t], SCENE.shade_alpha[t]),
            gleam: c4(SCENE.gleam[t], SCENE.gleam_alpha[t]),
            flat_map: [0.0; 4],
            slices: [[0.0; 4]; SLICES],
            splits: [0.0; 4],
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
            land: look.scene(Surface::Land, SCENE.land),
            sky: look.scene(Surface::Sky, SCENE.sky),
            space: look.scene(Surface::Space, SCENE.space),
            glow: c4(
                SCENE.glow[t],
                if look.theme == Theme::Dark { 1.0 } else { 0.7 },
            ),
            graticule: c4(SCENE.graticule[t], 1.0),
            wall: look.scene(Surface::BuildingWall, SCENE.building_wall),
            more: q([
                1.0 / v.meters_per_pixel(),
                (v.camera.center.x - 0.5) * std::f64::consts::TAU,
                if look.theme == Theme::Dark { 1.0 } else { 0.15 },
                0.0,
            ]),
            cap: {
                let sea =
                    style::row_of(Class::OCEAN).map_or([0.0; 4], |i| f.rows[usize::from(i)].ink);
                let land = look.scene(Surface::Land, SCENE.land);
                [0, 1, 2, 3].map(|i| land[i] + (sea[i] - land[i]) * sea[3])
            },
        }
    }

    /// Layers on the ground, from the lowest to the highest.
    fn flat_layers(
        &self,
        pass: &mut wgpu::RenderPass,
        f: &Frame,
        p: &Layers,
        shade: Option<&wgpu::RenderPipeline>,
        group: &wgpu::BindGroup,
        shown: &dyn Fn(Placement) -> bool,
    ) {
        let slot = |i: usize| [i as u32 * self.draw_stride];
        let overlay = f.pieces.len();
        let fills = |pass: &mut wgpu::RenderPass, keys: std::ops::RangeInclusive<u32>| {
            pass.set_pipeline(&p.area);
            for key in keys {
                for (i, (piece, tile)) in f.pieces.iter().enumerate() {
                    let Some((v, idx)) = &tile.fills else {
                        continue;
                    };
                    if !shown(piece.place) {
                        continue;
                    }
                    for r in tile.fill_ranges.iter().filter(|r| r.key == key) {
                        pass.set_bind_group(0, group, &slot(i));
                        pass.set_vertex_buffer(0, v.slice(..));
                        pass.set_index_buffer(idx.slice(..), wgpu::IndexFormat::Uint32);
                        pass.draw_indexed(r.start..r.start + r.count, 0, 0..1);
                    }
                }
            }
        };
        let strips =
            |pass: &mut wgpu::RenderPass, tiles: &[(Piece, &GpuTile)], first: usize, key: u32| {
                for (i, (piece, tile)) in tiles.iter().enumerate() {
                    let Some(v) = &tile.lines else { continue };
                    if !shown(piece.place) {
                        continue;
                    }
                    for r in tile.line_ranges.iter().filter(|r| r.key == key) {
                        pass.set_bind_group(0, group, &slot(first + i));
                        // An offset instead of a first instance: WebGL 2 has none.
                        let size = size_of::<LineInstance>() as u64;
                        pass.set_vertex_buffer(0, v.slice(u64::from(r.start) * size..));
                        pass.draw(0..6, 0..r.count);
                    }
                }
            };
        let lines = |pass: &mut wgpu::RenderPass, key: u32, casing: bool| {
            pass.set_pipeline(if casing { &p.casing } else { &p.line });
            strips(pass, &f.pieces, 0, key);
        };
        let mut keys: Vec<u32> = f
            .pieces
            .iter()
            .flat_map(|(_, t)| t.line_ranges.iter().map(|r| r.key))
            .collect();
        keys.sort_unstable();
        keys.dedup();

        fills(pass, 0..=0);
        if let Some(r) = &f.relief {
            let contours = overlay + 1;
            if let (Some(pipeline), true) = (shade, r.shade > 0.0) {
                let grid = self.set_grid(pass, f);
                pass.set_pipeline(pipeline);
                for (i, plot) in r.plots.iter().enumerate() {
                    if let Some(t) = plot.tile
                        && shown(plot.place)
                    {
                        pass.set_bind_group(0, group, &slot(contours + r.contours.len() + i));
                        pass.set_bind_group(1, &t.group, &[]);
                        pass.draw_indexed(grid.clone(), 0, 0..1);
                    }
                }
            }
            if !r.contours.is_empty() {
                pass.set_pipeline(&p.line);
                strips(pass, &r.contours, contours, 0);
            }
        }
        lines(pass, 0, false);
        fills(pass, FILL_WATER..=FILL_WATER + 1);
        if !f.sheets.is_empty() {
            let first = Self::first_sheet(f);
            let grid = self.set_grid(pass, f);
            pass.set_pipeline(&p.picture);
            for (i, s) in f.sheets.iter().enumerate() {
                if shown(s.place) {
                    pass.set_bind_group(0, group, &slot(first + i));
                    pass.set_bind_group(1, &s.gpu.group, &[]);
                    pass.draw_indexed(grid.clone(), 0, 0..1);
                }
            }
        }
        let flat = f.growth <= 0.0;
        for key in keys.into_iter().filter(|k| *k > 0) {
            if key == LINE_BUILDING {
                if flat {
                    self.meshes(pass, f, &p.mesh, group, shown, false);
                    lines(pass, key, true);
                }
            } else if key == LINE_ROAD || key == LINE_TUNNEL || key > LINE_ROAD {
                // All edges below all surfaces, so junctions are open.
                lines(pass, key, true);
                lines(pass, key, false);
            } else {
                lines(pass, key, false);
            }
        }
    }

    /// Cells of a tile that lies on the ground: more where that is bent.
    fn set_grid(&self, pass: &mut wgpu::RenderPass, f: &Frame) -> std::ops::Range<u32> {
        let g = self.grids();
        pass.set_vertex_buffer(0, g.vertices.slice(..));
        pass.set_index_buffer(g.indices.slice(..), wgpu::IndexFormat::Uint32);
        g.ranges[usize::from(f.view.globe > 0.0)].clone()
    }

    /// Slot of the first sheet: after everything of [`Self::slots`] before.
    fn first_sheet(f: &Frame) -> usize {
        let relief = f.relief.as_ref();
        f.pieces.len() + 1 + relief.map_or(0, |r| r.contours.len() + r.plots.len())
    }

    fn meshes(
        &self,
        pass: &mut wgpu::RenderPass,
        f: &Frame,
        solid: &Solid,
        group: &wgpu::BindGroup,
        shown: &dyn Fn(Placement) -> bool,
        raised: bool,
    ) {
        let clear = |c| f.look.class_alpha(c) < 1.0;
        if f.growth > 0.0
            && (f.look.alpha(Group::Buildings) < 1.0
                || clear(Class::BUILDING)
                || clear(Class::BUILDING_PART))
        {
            self.mesh_pass(pass, f, &solid.depth, group, shown, raised);
        }
        self.mesh_pass(pass, f, &solid.color, group, shown, raised);
    }

    fn mesh_pass(
        &self,
        pass: &mut wgpu::RenderPass,
        f: &Frame,
        pipeline: &wgpu::RenderPipeline,
        group: &wgpu::BindGroup,
        shown: &dyn Fn(Placement) -> bool,
        raised: bool,
    ) {
        pass.set_pipeline(pipeline);
        for (i, (piece, tile)) in f.pieces.iter().enumerate() {
            let Some((v, idx, n)) = &tile.mesh else {
                continue;
            };
            if !shown(piece.place) {
                continue;
            }
            if raised {
                let floor = f.relief.as_ref().and_then(|r| r.floors.get(i)?.tile);
                let textures = floor.map_or(&self.shading().nothing, |t| &t.group);
                pass.set_bind_group(1, textures, &[]);
            }
            pass.set_bind_group(0, group, &[i as u32 * self.draw_stride]);
            pass.set_vertex_buffer(0, v.slice(..));
            pass.set_index_buffer(idx.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..*n, 0, 0..1);
        }
    }

    fn overlay(&self, pass: &mut wgpu::RenderPass, f: &Frame, p: &Layers, group: &wgpu::BindGroup) {
        let Some(b) = f.overlay else { return };
        pass.set_bind_group(0, group, &[f.pieces.len() as u32 * self.draw_stride]);
        for step in &b.steps {
            match *step {
                Step::Area { start, count } => {
                    pass.set_pipeline(&p.user_area);
                    pass.set_vertex_buffer(0, self.user_vertices.buffer.slice(..));
                    pass.set_index_buffer(
                        self.user_indices.buffer.slice(..),
                        wgpu::IndexFormat::Uint32,
                    );
                    pass.draw_indexed(start..start + count, 0, 0..1);
                }
                Step::Strokes { start, count } if count > 0 => {
                    pass.set_pipeline(&p.stroke);
                    let size = size_of::<Stroke>() as u64;
                    pass.set_vertex_buffer(0, self.strokes.buffer.slice(u64::from(start) * size..));
                    pass.draw(0..6, 0..count);
                }
                Step::Strokes { .. } => {}
            }
        }
    }

    /// Uniforms of all pieces: map tiles, the overlay, contours, terrain.
    fn slots(f: &Frame) -> Vec<DrawData> {
        // Vertical drop of skirts: more than any step between two tiles.
        let drop = |side: f64| (side * 0.08 + 150.0 * f.view.rise) as f32;
        let window = |plot: Option<&Plot>, side: f64| match plot {
            Some(p) if p.tile.is_some() => [p.window[0], p.window[1], p.window[2], drop(side)],
            _ => [0.0, 0.0, 0.0, -drop(side)],
        };
        let data = |place: Placement, clip: [f32; 4], plot: Option<&Plot>| {
            let (o, side) = local_rect(f.view, place);
            DrawData {
                offset: o.map(|v| v as f32),
                scale: (side / 4096.0) as f32,
                opacity: 1.0,
                clip,
                relief: window(plot, side),
                bounds: [0.0; 4],
            }
        };
        let relief = f.relief.as_ref();
        let mut slots: Vec<DrawData> = f
            .pieces
            .iter()
            .enumerate()
            .map(|(i, (p, _))| data(p.place, p.clip, relief.and_then(|r| r.floors.get(i))))
            .collect();
        slots.push(f.overlay.map_or(DrawData::zeroed(), |b| DrawData {
            offset: f.view.local(b.anchor).map(|v| v as f32),
            scale: (f.view.camera.zoom - b.zoom).exp2() as f32,
            opacity: 1.0,
            clip: [f32::MIN, f32::MIN, f32::MAX, f32::MAX],
            relief: [0.0; 4],
            bounds: [0.0; 4],
        }));
        if let Some(r) = relief {
            slots.extend(r.contours.iter().map(|(p, _)| data(p.place, p.clip, None)));
            let whole = [0.0, 0.0, 4096.0, 4096.0];
            slots.extend(r.plots.iter().map(|p| data(p.place, whole, Some(p))));
        }
        slots.extend(f.sheets.iter().map(|s| {
            let [x, y, share] = s.window;
            DrawData {
                opacity: s.opacity,
                relief: [x, y, share, 1.0 / s.edge],
                bounds: s.bounds,
                ..data(s.place, s.clip, None)
            }
        }));
        slots
    }

    pub fn draw(&mut self, f: &Frame, target: &wgpu::TextureView, size: [u32; 2]) {
        self.target(size);
        let raised = f.view.ground().is_some() && f.relief.is_some();
        if raised {
            self.make_raised(f.view);
        }
        let mut globals = self.globals(f);
        let slices = raised.then(|| Slice::all(f.view));
        if let Some(all) = &slices {
            for (i, s) in all.iter().enumerate() {
                let [l, r] = s.across;
                let [n, a] = s.ahead;
                globals.slices[i] = [l, 1.0 / (r - l), a, 1.0 / (a - n)].map(|v| v as f32);
                globals.splits[i] = s.until as f32;
            }
        }
        self.queue
            .write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));
        self.queue
            .write_buffer(&self.rows, 0, bytemuck::cast_slice(f.rows));

        let slots = Self::slots(f);
        let stride = self.draw_stride as usize;
        let mut raw = vec![0u8; slots.len() * stride];
        for (chunk, s) in raw.chunks_exact_mut(stride).zip(&slots) {
            chunk[..size_of::<DrawData>()].copy_from_slice(bytemuck::bytes_of(s));
        }
        if self.draws.write(&self.device, &self.queue, &raw) {
            self.group = self.group_for(&self.globals);
            if let Some(mut r) = self.raised.take() {
                r.groups = r.globals.iter().map(|g| self.group_for(g)).collect();
                self.raised = Some(r);
            }
        }

        let q = f.quads;
        let m = f.marks;
        let parts: [&[Quad]; 6] = [
            &m.points, &q.plates, &q.halos, &q.glyphs, &m.signs, &m.groups,
        ];
        let all: Vec<Quad> = parts.concat();
        self.quads
            .write(&self.device, &self.queue, bytemuck::cast_slice(&all));

        let mut encoder = self.device.create_command_encoder(&Default::default());
        if let Some(all) = &slices {
            self.draw_slices(&mut encoder, f, &globals, all);
        }
        {
            let Some(t) = &self.targets else { return };
            let (view, resolve) = match &t.color {
                Some(c) => (c, Some(target)),
                None => (target, None),
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("map"),
                color_attachments: &[Some(attachment(view, resolve, wgpu::Color::BLACK))],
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
            pass.set_bind_group(0, &self.group, &[0]);
            pass.set_pipeline(&self.back);
            pass.draw(0..3, 0..1);
            let all_pieces = |_: Placement| true;
            match (&self.raised, &f.relief) {
                (Some(r), Some(relief)) if raised => {
                    self.draw_ground(&mut pass, f, r, relief);
                    if f.growth > 0.0 {
                        self.meshes(&mut pass, f, &r.mesh, &self.group, &all_pieces, true);
                    }
                }
                _ => {
                    let shade = f.relief.as_ref().map(|_| &self.shading().pipeline);
                    self.flat_layers(&mut pass, f, &self.layers, shade, &self.group, &all_pieces);
                    if f.growth > 0.0 {
                        self.meshes(
                            &mut pass,
                            f,
                            &self.layers.mesh,
                            &self.group,
                            &all_pieces,
                            false,
                        );
                    }
                    self.overlay(&mut pass, f, &self.layers, &self.group);
                }
            }
            if !all.is_empty() {
                pass.set_bind_group(0, &self.group, &[0]);
                pass.set_pipeline(&self.quad);
                pass.set_vertex_buffer(0, self.quads.buffer.slice(..));
                pass.draw(0..6, 0..all.len() as u32);
            }
        }
        self.queue.submit([encoder.finish()]);
    }

    // -------------------------------------------------- the raised surface --

    fn group_for(&self, globals: &wgpu::Buffer) -> wgpu::BindGroup {
        Self::group(
            &self.device,
            &self.layout,
            globals,
            &self.rows,
            &self.draws.buffer,
            &self.atlas,
        )
    }

    fn draw_ground(
        &self,
        pass: &mut wgpu::RenderPass,
        f: &Frame,
        r: &Raised,
        relief: &ReliefFrame,
    ) {
        let Some(t) = &r.target else { return };
        let (s, g) = (self.shading(), self.grids());
        pass.set_pipeline(&r.ground);
        pass.set_vertex_buffer(0, g.vertices.slice(..));
        pass.set_index_buffer(g.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.set_bind_group(2, &t.group, &[]);
        let first = f.pieces.len() + 1 + relief.contours.len();
        for (i, plot) in relief.plots.iter().enumerate() {
            let textures = plot.tile.map_or(&s.nothing, |t| &t.group);
            pass.set_bind_group(0, &self.group, &[(first + i) as u32 * self.draw_stride]);
            pass.set_bind_group(1, textures, &[]);
            pass.draw_indexed(g.ranges[2].clone(), 0, 0..1);
        }
    }

    /// Draws the flat map from above into every slice.
    fn draw_slices(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        f: &Frame,
        globals: &Globals,
        slices: &[Slice; SLICES],
    ) {
        let key = f.relief.as_ref().map_or(0, |r| r.key);
        let Some(t) = self.raised.as_mut().and_then(|r| r.target.as_mut()) else {
            return;
        };
        // Labels that fade do not change the ground.
        if t.key == key {
            return;
        }
        t.key = key;
        let (Some(r), clear) = (&self.raised, globals.land.map(f64::from)) else {
            return;
        };
        let Some(t) = &r.target else { return };
        for (i, s) in slices.iter().enumerate() {
            let mut g = *globals;
            g.matrix = s.matrix(f.view);
            let [l, a] = [s.across[1] - s.across[0], s.ahead[1] - s.ahead[0]];
            let texels = (f64::from(t.size[0]) / l).min(f64::from(t.size[1]) / a);
            // One texel here is what one device pixel is on the screen.
            g.misc[2] = texels as f32;
            g.eye[3] = 1.0;
            let slant = f.view.camera.pitch.to_radians().sin() / f.view.distance;
            let (sb, cb) = f.view.camera.bearing.to_radians().sin_cos();
            g.flat_map = [(sb * slant) as f32, (-cb * slant) as f32, 0.0, 1.0];
            self.queue
                .write_buffer(&r.globals[i], 0, bytemuck::bytes_of(&g));
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("slice"),
                color_attachments: &[Some(attachment(
                    &t.color,
                    Some(&t.layers[i]),
                    wgpu::Color {
                        r: clear[0],
                        g: clear[1],
                        b: clear[2],
                        a: 1.0,
                    },
                ))],
                ..Default::default()
            });
            let shown = |p: Placement| s.touches(f.view, p);
            self.flat_layers(
                &mut pass,
                f,
                &r.layers,
                Some(&r.shade),
                &r.groups[i],
                &shown,
            );
            self.overlay(&mut pass, f, &r.layers, &r.groups[i]);
        }
    }

    fn make_raised(&mut self, view: &View) {
        if self.raised.is_none() {
            let textures = &self.shading().layout;
            let layout = texture_layout(&self.device, &[(true, true)]);
            let maker = |samples, depth, layouts| Maker {
                device: &self.device,
                shader: &self.shader,
                format: self.format,
                samples,
                depth,
                layouts,
            };
            let main = Some(&self.layout);
            let globals = [0; SLICES].map(|_| {
                self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("slice"),
                    size: size_of::<Globals>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            });
            self.raised = Some(Raised {
                layers: maker(4, false, &[main]).layers(&self.picture_layout),
                shade: maker(4, false, &[main, Some(textures)])
                    .make("vs_shade", "fs_shade", GRID, false),
                ground: maker(self.samples, true, &[main, Some(textures), Some(&layout)]).make(
                    "vs_ground",
                    "fs_ground",
                    GRID,
                    true,
                ),
                mesh: maker(self.samples, true, &[main, Some(textures)]).solid(
                    "vs_raised",
                    "fs_mesh",
                    Some((size_of::<MeshVertex>(), false, MESH)),
                ),
                groups: globals.iter().map(|g| self.group_for(g)).collect(),
                globals,
                layout,
                target: None,
            });
        }
        let limit = self.device.limits().max_texture_dimension_2d.min(4096);
        let wish = Slice::texture(view).map(f64::from);
        // On sharp screens the ground is drawn a little softer instead of
        // taking hundreds of megabytes.
        let less = (SLICE_PIXELS / (wish[0] * wish[1])).sqrt().min(1.0);
        let size = wish.map(|v| ((v * less) as u32).clamp(16, limit));
        let Some(r) = &mut self.raised else { return };
        if r.target.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let make = |layers, samples| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("slices"),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: layers,
                },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | if samples == 1 {
                        wgpu::TextureUsages::TEXTURE_BINDING
                    } else {
                        wgpu::TextureUsages::empty()
                    },
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let pictures = make(SLICES as u32, 1);
        let all = pictures.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        r.target = Some(SliceTarget {
            size,
            color: make(1, 4).create_view(&Default::default()),
            layers: (0..SLICES as u32)
                .map(|i| {
                    pictures.create_view(&wgpu::TextureViewDescriptor {
                        dimension: Some(wgpu::TextureViewDimension::D2),
                        base_array_layer: i,
                        array_layer_count: Some(1),
                        ..Default::default()
                    })
                })
                .collect(),
            group: view_group(&self.device, &r.layout, &[&all]),
            key: 0,
        });
    }

    /// Frees what only the raised surface needs.
    pub fn drop_raised(&mut self) {
        self.raised = None;
    }
}

fn attachment<'a>(
    view: &'a wgpu::TextureView,
    resolve: Option<&'a wgpu::TextureView>,
    clear: wgpu::Color,
) -> wgpu::RenderPassColorAttachment<'a> {
    wgpu::RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: resolve,
        ops: wgpu::Operations {
            load: wgpu::LoadOp::Clear(clear),
            store: if resolve.is_some() {
                wgpu::StoreOp::Discard
            } else {
                wgpu::StoreOp::Store
            },
        },
    }
}

/// A rectangle of the ground, turned with the view, that one picture shows.
struct Slice {
    /// To the right of the centre, pixels: from, to.
    across: [f64; 2],
    ahead: [f64; 2],
    /// The next slice takes over here.
    until: f64,
}

impl Slice {
    /// Size of the pictures. A tilted map needs few rows for much ground.
    fn texture(view: &View) -> [u32; 2] {
        let ratio = view.viewport.ratio.min(2.0);
        let (w, h) = (view.viewport.width * ratio, view.viewport.height * ratio);
        let wide = (w * 1.5).min(w.max(2560.0));
        // Whole steps: the size must not change with every pixel of a resize.
        [wide, h * 0.8].map(|v| ((v / 64.0).ceil() * 64.0) as u32)
    }

    /// Depth grows by the same factor in every slice, so all of them are
    /// about equally sharp on the screen.
    fn all(view: &View) -> [Slice; SLICES] {
        let reach = Reach::new(view);
        let [near, far] = reach.ahead.map(|f| reach.depth(f));
        let factor = (far / near).max(1.001).powf(1.0 / SLICES as f64);
        let mut from = reach.ahead[0];
        std::array::from_fn(|i| {
            let depth = near * factor.powi(i as i32 + 1);
            let to = if i + 1 == SLICES {
                reach.ahead[1]
            } else {
                reach.at_depth(depth)
            };
            let to = to.max(from + 1.0);
            // Room for the filter on every side.
            let pad = (to - from) * 0.01;
            let wide = reach.sides.map(|s| s * reach.depth(to));
            let side = (wide[1] - wide[0]) * 0.01;
            let s = Slice {
                across: [wide[0] - side, wide[1] + side],
                ahead: [from - pad, to + pad],
                until: to,
            };
            from = to;
            s
        })
    }

    fn matrix(&self, view: &View) -> [[f32; 4]; 4] {
        let (sb, cb) = view.camera.bearing.to_radians().sin_cos();
        let ([l, r], [n, a]) = (self.across, self.ahead);
        let (kx, ky) = (2.0 / (r - l), 2.0 / (a - n));
        [
            [cb * kx, sb * ky, 0.0, 0.0],
            [sb * kx, -cb * ky, 0.0, 0.0],
            [0.0; 4],
            [-(l + r) / (r - l), -(n + a) / (a - n), 0.5, 1.0],
        ]
        .map(|c| c.map(|v| v as f32))
    }

    fn touches(&self, view: &View, p: Placement) -> bool {
        let (sb, cb) = view.camera.bearing.to_radians().sin_cos();
        let (o, side) = local_rect(view, p);
        // Strokes reach a little out of their tile.
        let edge = side * 0.02 + 40.0;
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for (x, y) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let q = [o[0] + x * side, o[1] + y * side];
            let q = [q[0] * cb + q[1] * sb, q[0] * sb - q[1] * cb];
            for i in 0..2 {
                lo[i] = lo[i].min(q[i]);
                hi[i] = hi[i].max(q[i]);
            }
        }
        lo[0] - edge < self.across[1]
            && hi[0] + edge > self.across[0]
            && lo[1] - edge < self.ahead[1]
            && hi[1] + edge > self.ahead[0]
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
    #[test]
    fn the_shader_is_valid() {
        let source = include_str!("shader.wgsl").replace("ROW_COUNT", "8u");
        if let Err(e) = wgpu::naga::front::wgsl::parse_str(&source) {
            panic!("{}", e.emit_to_string(&source));
        }
    }
}
