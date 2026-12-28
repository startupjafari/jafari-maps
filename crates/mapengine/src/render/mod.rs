//! Drawing with wgpu. Everything here is a function of the current state:
//! no decisions about what to show are made in this module.

mod draped;
mod flat;
mod globals;
mod pipe;
mod quads;
mod raised;
mod solid;
mod sunlight;

use crate::camera::View;
use crate::cells::{Sight, Span};
use crate::cover::{Piece, Placement};
use crate::effects::{Effects, Profile, Stage};
use crate::labels::Quads;
use crate::overlay::{Built, Marks};
use crate::picture::Side;
use crate::prepare::{Prepared, Range};
use crate::shaders;
use crate::style::{Look, ROWS, Row};
use crate::sun::Sun;
use crate::text::ATLAS;
pub(crate) use draped::ROOM;
use flat::{Cut, Grids, Layers, Onto, Slopes};
use globals::{DrawData, Globals};
pub use pipe::{DEPTH, Depth, Gpu, Paint, Stream, texture_layout, view_group};
use pipe::{Maker, attachment};
use raised::{Raised, SLICES, Shading, Slice};
pub use solid::{Lit, Solid};
pub(crate) use solid::{Mesh, Meshes, no_terrain, terrain_layout};
use std::cell::OnceCell;
pub use sunlight::{High, Shadows, Sunlight};
use wgpu::util::DeviceExt;

/// Buffers of one tile.
pub struct GpuTile {
    pub(crate) fills: Option<(wgpu::Buffer, wgpu::Buffer)>,
    pub(crate) fill_ranges: Vec<Range>,
    pub(crate) lines: Option<wgpu::Buffer>,
    pub(crate) line_ranges: Vec<Range>,
    pub(crate) fill_spans: Vec<Span>,
    pub(crate) line_spans: Vec<Span>,
    pub(crate) mesh_spans: Vec<Span>,
    /// Indices of roofs in `mesh`; those of walls follow.
    pub(crate) roofs: u32,
    /// Metres.
    pub(crate) tallest: f32,
    pub(crate) mesh: Option<(wgpu::Buffer, wgpu::Buffer, u32)>,
    /// A colour for every vertex of `mesh` and how much of it there is, when
    /// some building here stands out.
    pub(crate) paint: Option<wgpu::Buffer>,
    pub bytes: usize,
}

/// Textures of one terrain tile.
pub struct GpuTerrain {
    slopes: wgpu::Texture,
    group: wgpu::BindGroup,
    pub bytes: usize,
}

impl GpuTerrain {
    /// The same only for the same heights.
    pub(crate) fn id(&self) -> &wgpu::BindGroup {
        &self.group
    }
}

/// Texture of one tile of a picture layer.
pub struct GpuPicture {
    group: wgpu::BindGroup,
    pub bytes: usize,
    /// Pixels along a side.
    pub side: usize,
    /// One more texel on every side, for those of the neighbours.
    rim: Option<wgpu::Texture>,
    /// Upper, lower, left and right pixels: what the neighbours need.
    edges: Option<[Vec<[u8; 4]>; 4]>,
}

/// What a picture has to do with its neighbours.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Beside {
    /// It lends them its edges.
    pub lends: bool,
    /// It has a rim made of theirs, see [`Renderer::write_picture_rim`].
    pub rim: bool,
}

impl GpuPicture {
    pub fn has_rim(&self) -> bool {
        self.rim.is_some()
    }

    /// Where the picture begins in the texture, and its share of that.
    pub fn inner(&self) -> (f64, f64) {
        match self.rim {
            Some(_) => {
                let all = self.side as f64 + 2.0;
                (1.0 / all, self.side as f64 / all)
            }
            None => (0.0, 1.0),
        }
    }

    /// The colour at a place of the picture (0..=1) that lies at its edge.
    pub fn at_edge(&self, [u, v]: [f64; 2]) -> Option<[u8; 4]> {
        let away = [v, 1.0 - v, u, 1.0 - u];
        let nearest = (0..4).min_by(|a, b| away[*a].total_cmp(&away[*b]))?;
        let edge = &self.edges.as_ref()?[nearest];
        let along = if nearest < 2 { u } else { v };
        let last = edge.len() - 1;
        let at = (along * edge.len() as f64 - 0.5).clamp(0.0, last as f64);
        let (i, part) = (at as usize, at.fract());
        let (a, b) = (edge[i], edge[(i + 1).min(last)]);
        Some(std::array::from_fn(|k| {
            let (a, b) = (f64::from(a[k]), f64::from(b[k]));
            (a + (b - a) * part).round() as u8
        }))
    }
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
    /// Shines where the Sun is down.
    pub night: bool,
    pub side: Side,
    /// See [`crate::Picture::poles`].
    pub poles: Option<[[f32; 4]; 2]>,
    /// Bounds of the layer, tile units of the place.
    pub bounds: [f32; 4],
    /// Width of the soft edge along them, tile units.
    pub edge: f32,
}

struct Targets {
    size: [u32; 2],
    color: Option<wgpu::TextureView>,
    depth: wgpu::TextureView,
}

struct Other {
    globals: wgpu::Buffer,
    draws: Stream,
    group: wgpu::BindGroup,
}

pub struct Renderer {
    gpu: Gpu,
    shader: wgpu::ShaderModule,
    back: wgpu::RenderPipeline,
    layers: Layers,
    quad: wgpu::RenderPipeline,
    grids: OnceCell<Grids>,
    shading: OnceCell<Shading>,
    /// Made when slopes are first coloured.
    slopes: Option<wgpu::RenderPipeline>,
    /// One texture for the fragment shader.
    picture_layout: wgpu::BindGroupLayout,
    raised: Option<Raised>,
    sunlit: Option<sunlight::Sunlit>,
    draped: Option<draped::Draped>,
    targets_made: u64,
    globals: wgpu::Buffer,
    rows: wgpu::Buffer,
    draws: Stream,
    /// Uniforms of [`Frame::other`].
    other: Option<Other>,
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
    pub seen: Seen,
    /// Tiles out of sight whose buildings throw shadows into it.
    pub casters: Vec<(Plot<'a>, &'a GpuTile)>,
    /// 0 = flat buildings, 1 = full height.
    pub growth: f32,
    /// Above land and water, the lowest first.
    pub sheets: Vec<Sheet<'a>>,
    /// The divider between pictures of the two sides, 0..=1 of the width.
    pub compare: Option<f64>,
    pub overlay: Option<&'a Built>,
    pub quads: &'a Quads,
    pub marks: &'a Marks,
    pub relief: Option<ReliefFrame<'a>>,
    pub sun: Option<Sun>,
    /// The camera or the Sun moves: pictures of the ground may be rough. Means
    /// nothing on the Earth.
    pub moving: bool,
    /// Its light on a body without air.
    pub sunlight: Option<Sunlight<'a>>,
    /// Seconds the background has moved.
    pub time: f64,
    pub profile: Profile,
    /// Only the circles that the tiles of the other frame leave out, see
    /// `beyond` in `common.wgsl`.
    pub caps: bool,
    /// The same ground in another frame of the body: what this one cannot show.
    pub other: Option<Box<Frame<'a>>>,
}

/// Cells of the pieces of a frame that can be on the screen.
#[derive(Default)]
pub struct Seen {
    pub(crate) ground: Vec<u64>,
    /// Buildings that stand up reach farther.
    pub(crate) solid: Vec<u64>,
    pub(crate) contours: Vec<u64>,
}

impl Seen {
    pub fn new(
        view: &View,
        rows: &[Row],
        growth: f32,
        pieces: &[(Piece, &GpuTile)],
        contours: &[(Piece, &GpuTile)],
    ) -> Self {
        let sight = Sight::new(view);
        let widest = rows.iter().map(|r| r.size[0] + 2.0 * r.size[1]);
        // Smoothed edges, and hairlines far from the eye.
        let edge = f64::from(widest.fold(0.0, f32::max)) / 2.0 + 16.0;
        // A high roof hides or shows far behind its foot on a tilted map.
        let lean = 6.0 * f64::from(growth) / view.meters_per_pixel();
        // Most tiles of a body have nothing but names.
        let cells = |(p, t): &(Piece, &GpuTile)| {
            let empty = t.fills.is_none() && t.lines.is_none() && t.mesh.is_none();
            if empty { 0 } else { sight.cells(p, edge) }
        };
        let ground = |of: &[(Piece, &GpuTile)]| of.iter().map(cells).collect();
        Self {
            ground: ground(pieces),
            solid: pieces
                .iter()
                .map(|(p, t)| match t.mesh {
                    Some(_) => sight.cells(p, edge + f64::from(t.tallest) * lean),
                    None => 0,
                })
                .collect(),
            contours: ground(contours),
        }
    }
}

impl Frame<'_> {
    /// The ground is a surface with pictures on it, not a plane.
    pub(crate) fn raised(&self) -> bool {
        self.view.ground().is_some() && self.relief.is_some()
    }

    /// The first pixel right of the divider, when it divides anything.
    fn split(&self, width: u32) -> Option<u32> {
        let at = self.compare?;
        let sided = self.sheets.iter().any(|s| s.side != Side::Both);
        sided.then(|| (at * f64::from(width)).round() as u32)
    }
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
    /// Strength of the colours of slopes, 0..=1.
    pub slopes: f32,
    pub exaggeration: f32,
    /// Changes whenever the flat layers look different.
    pub key: u64,
}

impl Renderer {
    pub fn gpu(&self) -> &Gpu {
        &self.gpu
    }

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
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("map"),
            source: wgpu::ShaderSource::Wgsl(shaders::source().into()),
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
        let stride = (size_of::<DrawData>() as u32)
            .next_multiple_of(device.limits().min_uniform_buffer_offset_alignment);
        let draws = Stream::new(&device, wgpu::BufferUsages::UNIFORM, u64::from(stride) * 64);
        let atlas = quads::atlas(&device);
        let empty = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("empty"),
            entries: &[],
        });
        let gpu = Gpu {
            group: Self::group(&device, &layout, &globals, &rows, &draws.buffer, &atlas),
            nothing: view_group(&device, &empty, &[]),
            empty,
            layout,
            stride,
            device,
            queue,
            format,
            samples,
        };
        let picture_layout = texture_layout(&gpu.device, &[(true, false)]);
        let maker = Maker {
            gpu: &gpu,
            shader: &shader,
            samples,
            depth: true,
            layouts: &[Some(&gpu.layout)],
        };
        let stream = |usage, size| Stream::new(&gpu.device, usage, size);
        let vertex = wgpu::BufferUsages::VERTEX;
        Self {
            back: maker.make("vs_back", "fs_back", None, false),
            layers: maker.layers(&picture_layout),
            quad: quads::pipeline(&maker),
            grids: OnceCell::new(),
            shading: OnceCell::new(),
            slopes: None,
            raised: None,
            sunlit: None,
            draped: None,
            targets_made: 0,
            globals,
            rows,
            draws,
            other: None,
            atlas,
            quads: stream(vertex, 1 << 16),
            strokes: stream(vertex, 1 << 12),
            user_vertices: stream(vertex, 1 << 12),
            user_indices: stream(wgpu::BufferUsages::INDEX, 1 << 12),
            targets: None,
            picture_layout,
            shader,
            gpu,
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
            self.gpu
                .device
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
            fill_spans: p.fill_spans.clone(),
            line_spans: p.line_spans.clone(),
            mesh_spans: p.mesh_spans.clone(),
            roofs: p.roofs,
            tallest: f32::from(p.mesh_vertices.iter().map(|v| v.height).max().unwrap_or(0)) / 10.0,
            mesh: (!p.mesh_indices.is_empty()).then(|| {
                (
                    make(v, bytemuck::cast_slice(&p.mesh_vertices)),
                    make(i, bytemuck::cast_slice(&p.mesh_indices)),
                    p.mesh_indices.len() as u32,
                )
            }),
            paint: None,
            bytes: p.gpu_bytes(),
        }
    }

    /// A square of `rgba`, straight alpha; `None` when the size is wrong.
    pub fn upload_picture(&self, mut rgba: Vec<u8>, beside: Beside) -> Option<GpuPicture> {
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
        let room = usize::from(beside.rim);
        let all = [(side + 2 * room) as u32; 2];
        let t = self.gpu.texture(all, wgpu::TextureFormat::Rgba8Unorm);
        self.gpu.write(&t, [room; 2], [side; 2], &rgba);
        let edges = beside.lends.then(|| {
            let (px, last) = (rgba.as_chunks::<4>().0, side - 1);
            let line = |at: &dyn Fn(usize) -> usize| (0..side).map(|i| px[at(i)]).collect();
            [
                line(&|i| i),
                line(&|i| last * side + i),
                line(&|i| i * side),
                line(&|i| i * side + last),
            ]
        });
        let view = t.create_view(&Default::default());
        Some(GpuPicture {
            group: view_group(&self.gpu.device, &self.picture_layout, &[&view]),
            bytes: (all[0] * all[1] * 4) as usize,
            side,
            rim: beside.rim.then_some(t),
            edges,
        })
    }

    /// The texels around a picture; `color` tells them by column and row, both
    /// from -1 to the side of the picture.
    pub fn write_picture_rim(&self, p: &GpuPicture, color: impl Fn([i32; 2]) -> [u8; 4]) {
        let Some(t) = &p.rim else { return };
        let (n, all) = (p.side as i32, p.side + 2);
        for (at, y) in [(0, -1), (all - 1, n)] {
            let row: Vec<_> = (-1..=n).map(|x| color([x, y])).collect();
            self.gpu.write(t, [0, at], [all, 1], row.as_flattened());
        }
        for (at, x) in [(0, -1), (all - 1, n)] {
            let column: Vec<_> = (0..n).map(|y| color([x, y])).collect();
            (self.gpu).write(t, [at, 1], [1, p.side], column.as_flattened());
        }
    }

    pub fn update_overlay(&mut self, b: &Built) {
        self.strokes.write(
            &self.gpu.device,
            &self.gpu.queue,
            bytemuck::cast_slice(&b.strokes),
        );
        self.user_vertices.write(
            &self.gpu.device,
            &self.gpu.queue,
            bytemuck::cast_slice(&b.vertices),
        );
        self.user_indices.write(
            &self.gpu.device,
            &self.gpu.queue,
            bytemuck::cast_slice(&b.indices),
        );
    }

    /// Bytes in textures and shared buffers, without tiles.
    pub fn shared_bytes(&self) -> usize {
        let t = self.targets.as_ref().map_or(0, |t| {
            let px = t.size[0] as usize * t.size[1] as usize * self.gpu.samples as usize;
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
            t.size[0] as usize * t.size[1] as usize * 4 * (SLICES * t.halves.len() + 4)
        });
        let grid = self
            .grids
            .get()
            .map_or(0, |s| s.vertices.size() + s.indices.size());
        t + slices
            + self.draped.as_ref().map_or(0, draped::Draped::bytes)
            + self.sunlit.as_ref().map_or(0, sunlight::Sunlit::bytes)
            + grid as usize
            + (ATLAS[0] * ATLAS[1]) as usize
            + streams
                .iter()
                .map(|s| s.buffer.size() as usize)
                .sum::<usize>()
    }

    /// Work is left for the next frame.
    pub fn behind(&self) -> bool {
        self.sunlit.as_ref().is_some_and(sunlight::Sunlit::busy)
            || self.draped.as_ref().is_some_and(draped::Draped::behind)
    }

    fn target(&mut self, size: [u32; 2]) {
        if self.targets.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let make = |format| {
            self.gpu
                .device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("target"),
                    size: wgpu::Extent3d {
                        width: size[0],
                        height: size[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: self.gpu.samples,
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
            color: (self.gpu.samples > 1).then(|| make(self.gpu.format)),
            depth: make(DEPTH),
        });
    }

    pub fn draw(
        &mut self,
        f: &Frame,
        effects: &mut Effects,
        target: &wgpu::TextureView,
        size: [u32; 2],
    ) {
        self.target(size);
        let raised = f.raised();
        let split = f.split(size[0]);
        if raised {
            self.make_raised(f.view, if split.is_some() { 2 } else { 1 });
        }
        if f.relief.as_ref().is_some_and(|r| r.slopes > 0.0) {
            self.make_slopes();
        }
        if f.pieces.iter().any(|p| p.1.paint.is_some()) {
            self.make_painted();
        }
        let mut globals = self.globals(f, effects.direct());
        let slices = raised.then(|| Slice::all(f.view));
        if let Some(all) = &slices {
            for (i, s) in all.iter().enumerate() {
                globals.slices[i] = s.uniform();
                globals.splits[i] = s.until as f32;
            }
        }
        self.gpu
            .queue
            .write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));
        self.gpu
            .queue
            .write_buffer(&self.rows, 0, bytemuck::cast_slice(f.rows));

        let raw = self.packed(&Self::slots(f));
        if self.draws.write(&self.gpu.device, &self.gpu.queue, &raw) {
            self.gpu.group = self.group_for(&self.globals);
            if let Some(mut r) = self.raised.take() {
                r.groups = r.globals.iter().map(|g| self.group_for(g)).collect();
                self.raised = Some(r);
            }
        }

        if let Some(o) = &f.other {
            self.write_other(o);
        }

        let quads = self.write_quads(f);

        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        effects.prepare(&self.gpu, &mut encoder, f);
        self.prepare_sunlight(&mut encoder, f);
        let effects = &*effects;
        // With a divider there are two grounds, as on the Earth.
        let draped = raised && split.is_none() && f.view.exact();
        if draped {
            self.drape_ground(&mut encoder, f, effects, &globals);
        } else {
            self.draped = None;
        }
        if let Some(all) = slices.as_ref().filter(|_| !draped) {
            let halves: &[Side] = match split {
                Some(_) => &[Side::Left, Side::Right],
                None => &[Side::Both],
            };
            for (i, half) in halves.iter().enumerate() {
                self.draw_slices(&mut encoder, f, effects, &globals, all, (i, *half));
            }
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
            pass.set_bind_group(0, &self.gpu.group, &[0]);
            pass.set_pipeline(&self.back);
            pass.draw(0..3, 0..1);
            let all_pieces = |_: Placement| true;
            let onto = Onto {
                group: &self.gpu.group,
                shown: &all_pieces,
                cut: match split {
                    Some(at) => Cut::Screen { at, size },
                    None => Cut::Half(Side::Both),
                },
            };
            let add = |stage, pass: &mut wgpu::RenderPass| {
                effects.draw(stage, &self.gpu, &self.gpu.group, pass, f, &|_, _| {});
            };
            let lit = effects.lit();
            let solid = |pass: &mut wgpu::RenderPass, own: Option<&Solid>, usual, raised| {
                if let Some(l) = lit {
                    pass.set_bind_group(1, &self.gpu.nothing, &[]);
                    pass.set_bind_group(2, &l.group, &[]);
                }
                self.meshes(
                    pass,
                    f,
                    own.unwrap_or(usual),
                    &self.gpu.group,
                    &all_pieces,
                    raised,
                );
            };
            add(Stage::Sky, &mut pass);
            if let (Some(o), Some(own)) = (&f.other, &self.other) {
                let slopes = Slopes {
                    shade: o.relief.as_ref().map(|_| &self.shading().pipeline),
                    classes: self.slopes.as_ref(),
                };
                let onto = Onto {
                    group: &own.group,
                    ..onto
                };
                self.flat_layers(&mut pass, o, &self.layers, slopes, &onto);
            }
            match (&self.raised, &f.relief) {
                (Some(r), Some(relief)) if raised => {
                    if draped {
                        self.draw_draped(&mut pass, f, relief);
                    } else {
                        onto.cut.each(&mut pass, |pass, half| {
                            let i = usize::from(half == Side::Right);
                            self.draw_ground(pass, f, r, relief, i);
                        });
                    }
                    if f.growth > 0.0 {
                        let own = lit.and_then(|l| Some(&l.raised.as_ref()?.0));
                        solid(&mut pass, own, &r.mesh, true);
                    }
                    add(Stage::Solid, &mut pass);
                }
                _ => {
                    let slopes = Slopes {
                        shade: f.relief.as_ref().map(|_| &self.shading().pipeline),
                        classes: self.slopes.as_ref(),
                    };
                    self.flat_layers(&mut pass, f, &self.layers, slopes, &onto);
                    add(Stage::Ground { slice: false }, &mut pass);
                    if f.growth > 0.0 {
                        solid(&mut pass, lit.map(|l| &l.flat), &self.layers.mesh, false);
                    }
                    add(Stage::Solid, &mut pass);
                    // Not before the night of the effects: that would put them out.
                    self.sheets(&mut pass, f, &self.layers.lights, true, &onto);
                    self.overlay(&mut pass, f, &self.layers, &self.gpu.group);
                }
            }
            add(Stage::Above, &mut pass);
            self.draw_quads(&mut pass, quads);
            add(Stage::Top, &mut pass);
        }
        self.gpu.queue.submit([encoder.finish()]);
    }

    /// Uniforms of the draws, one after another as the GPU wants them.
    fn packed(&self, slots: &[DrawData]) -> Vec<u8> {
        let stride = self.gpu.stride as usize;
        let mut raw = vec![0u8; slots.len() * stride];
        for (chunk, s) in raw.chunks_exact_mut(stride).zip(slots) {
            chunk[..size_of::<DrawData>()].copy_from_slice(bytemuck::bytes_of(s));
        }
        raw
    }

    fn write_other(&mut self, f: &Frame) {
        let raw = self.packed(&Self::slots(f));
        let globals = self.globals(f, 0.0);
        let mut own = self.other.take().unwrap_or_else(|| {
            let device = &self.gpu.device;
            let globals = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("other frame"),
                size: size_of::<Globals>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let size = u64::from(self.gpu.stride) * 32;
            let draws = Stream::new(device, wgpu::BufferUsages::UNIFORM, size);
            Other {
                group: self.group_with(&globals, &draws),
                globals,
                draws,
            }
        });
        let queue = &self.gpu.queue;
        queue.write_buffer(&own.globals, 0, bytemuck::bytes_of(&globals));
        if own.draws.write(&self.gpu.device, queue, &raw) {
            own.group = self.group_with(&own.globals, &own.draws);
        }
        self.other = Some(own);
    }

    /// Pipelines for buildings with colours of their own.
    fn make_painted(&mut self) {
        let (gpu, shader) = (&self.gpu, &self.shader);
        let main = Some(&gpu.layout);
        Self::usual(shader, gpu.samples, true, &[main]).paint(gpu, &mut self.layers.mesh);
        if let (Some(r), Some(s)) = (&mut self.raised, self.shading.get()) {
            Self::usual(shader, pipe::SLICE_SAMPLES, false, &[main]).paint(gpu, &mut r.layers.mesh);
            Self::usual(shader, gpu.samples, true, &[main, Some(&s.layout)])
                .paint(gpu, &mut r.mesh);
        }
    }

    fn group_for(&self, globals: &wgpu::Buffer) -> wgpu::BindGroup {
        self.group_with(globals, &self.draws)
    }

    fn group_with(&self, globals: &wgpu::Buffer, draws: &Stream) -> wgpu::BindGroup {
        Self::group(
            &self.gpu.device,
            &self.gpu.layout,
            globals,
            &self.rows,
            &draws.buffer,
            &self.atlas,
        )
    }
}
