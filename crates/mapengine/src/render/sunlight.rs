//! Day, night and shadows of mountains on bodies without air. What the passes
//! do is told in `sunlight.wgsl`, where the net of shadows lies in `shade.rs`.

use super::flat::Onto;
use super::pipe::{Depth, Recipe, SLICE_SAMPLES};
use super::raised::Shading;
use super::{Frame, Gpu, Plot, Renderer, Stream};
use crate::camera::View;
use crate::shade::{Net, Nets};
use crate::shaders::{self, SUNLIGHT};
use crate::sun::Sun;
use bytemuck::{Pod, Zeroable};
use std::f64::consts::TAU;

/// The light of a body without air.
pub struct Sunlight<'a> {
    /// Radius of the body, metres.
    pub radius: f64,
    pub shadows: Option<Shadows<'a>>,
}

/// Where shadows of mountains are looked for, and the heights there.
pub struct Shadows<'a> {
    pub nets: &'a Nets,
    pub near: Vec<High<'a>>,
    pub wide: Vec<High<'a>>,
    /// Texels along a side of the textures.
    pub side: u32,
    pub wide_side: u32,
    /// Changes with everything above.
    pub key: u64,
    /// Axes that everything above is in.
    pub frame: u8,
    /// The camera moves: what is begun is finished first.
    pub moving: bool,
}

/// Heights of a tile.
pub struct High<'a> {
    pub plot: Plot<'a>,
    /// See [`crate::shade::around`].
    pub around: f64,
}

/// Texels that the passes of one frame may fill when there are shadows to look
/// at meanwhile.
const SHARE: u64 = 1 << 20;

/// The Sun may go so far, radians, before old shadows are worse than none.
const OLD: f64 = 0.03;

/// No mountain throws its shadow farther, radians: from the highest one into
/// the lowest valley, with the Sun on the horizon.
const REACH: f64 = 0.35;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Night {
    net: [f32; 4],
    span: [f32; 4],
    bake: [f32; 4],
    wide: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct HighTile {
    to: [f32; 4],
    window: [f32; 4],
    more: f32,
}

const HIGH: [wgpu::VertexAttribute; 3] =
    wgpu::vertex_attr_array![1 => Float32x4, 2 => Float32x4, 3 => Float32];

const GRID: wgpu::VertexBufferLayout = wgpu::VertexBufferLayout {
    array_stride: 8,
    step_mode: wgpu::VertexStepMode::Vertex,
    attributes: &wgpu::vertex_attr_array![0 => Sint16x4],
};

struct Pipes {
    globe: wgpu::RenderPipeline,
    tile: wgpu::RenderPipeline,
    whole: wgpu::RenderPipeline,
}

/// Pipelines that make a net.
struct Bakery {
    high: wgpu::RenderPipeline,
    pass: wgpu::RenderPipeline,
    top: wgpu::RenderPipeline,
    open: wgpu::RenderPipeline,
    beyond: wgpu::RenderPipeline,
}

/// Textures of one net on its way.
struct Bench {
    side: u32,
    high: wgpu::TextureView,
    rays: [wgpu::TextureView; 2],
    own: wgpu::Buffer,
}

/// A net that is finished, or that is on its way.
struct Job {
    nets: Nets,
    key: u64,
    frame: u8,
    /// The next one of [`steps`].
    next: usize,
}

/// One pass over a net.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    High { wide: bool },
    Ray { wide: bool, number: u32 },
    Top,
    Open,
    Beyond,
}

impl Step {
    fn wide(self) -> bool {
        matches!(
            self,
            Step::High { wide: true } | Step::Ray { wide: true, .. } | Step::Top
        )
    }

    fn net(self, n: &Nets) -> Option<&Net> {
        if self.wide() {
            n.wide.as_ref()
        } else {
            Some(&n.near)
        }
    }
}

/// How many passes look over a net.
fn passes(net: &Net) -> u32 {
    let far = (REACH / net.step[0]).min(f64::from(net.size[0])).max(2.0);
    far.log2().ceil() as u32 + 1
}

fn steps(n: &Nets) -> Vec<Step> {
    let rays = |net: &Net, wide| (0..passes(net)).map(move |number| Step::Ray { wide, number });
    // Heights first: the tiles of a later frame may be others.
    let mut out = vec![Step::High { wide: false }];
    if let Some(w) = &n.wide {
        out.push(Step::High { wide: true });
        out.extend(rays(w, true));
        out.push(Step::Top);
    }
    out.extend(rays(&n.near, false));
    out.push(Step::Open);
    if n.wide.is_some() {
        out.push(Step::Beyond);
    }
    out
}

const COPY: wgpu::BlendState = wgpu::BlendState::REPLACE;

fn times(src_factor: wgpu::BlendFactor, dst_factor: wgpu::BlendFactor) -> wgpu::BlendState {
    wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor,
            dst_factor,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent::REPLACE,
    }
}

fn pipes(
    gpu: &Gpu,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::BindGroupLayout,
    shading: &Shading,
    slice: bool,
) -> Pipes {
    let make = |vs, fs, buffers: &[_], blend, mask| {
        gpu.assemble(&Recipe {
            shader,
            vs,
            fs,
            buffers,
            layouts: &[Some(&gpu.layout), Some(&shading.layout), Some(layout)],
            samples: if slice { SLICE_SAMPLES } else { gpu.samples },
            depth: (!slice).then_some(Depth::Ignore),
            blend,
            mask,
        })
    };
    use wgpu::BlendFactor as By;
    let alpha = wgpu::ColorWrites::ALPHA;
    Pipes {
        globe: make("vs_whole", "fs_globe", &[], COPY, alpha),
        tile: make("vs_lit", "fs_lit", &[Some(GRID)], COPY, alpha),
        whole: make(
            "vs_whole",
            "fs_whole",
            &[],
            times(By::Zero, By::DstAlpha),
            wgpu::ColorWrites::ALL,
        ),
    }
}

const NET: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

fn bakery(
    gpu: &Gpu,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::BindGroupLayout,
    shading: &Shading,
) -> Bakery {
    let bind = [Some(&gpu.layout), Some(&shading.layout), Some(layout)];
    let whole = gpu
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("net"),
            bind_group_layouts: &bind,
            immediate_size: 0,
        });
    let make = |vs, fs, buffers: &[_], blend| {
        gpu.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fs),
                layout: Some(&whole),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers,
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: NET,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
    };
    let tiles = [
        Some(GRID),
        Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<HighTile>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &HIGH,
        }),
    ];
    use wgpu::BlendFactor as By;
    Bakery {
        high: make("vs_high", "fs_high", &tiles, COPY),
        pass: make("vs_pass", "fs_pass", &[], COPY),
        top: make("vs_pass", "fs_top", &[], COPY),
        open: make("vs_pass", "fs_open", &[], COPY),
        beyond: make("vs_pass", "fs_beyond", &[], times(By::Dst, By::Zero)),
    }
}

fn plane(gpu: &Gpu, side: u32) -> wgpu::TextureView {
    gpu.device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("net"),
            size: wgpu::Extent3d {
                width: side,
                height: side,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: NET,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
        .create_view(&Default::default())
}

fn uniform(gpu: &Gpu) -> wgpu::Buffer {
    gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("sunlight"),
        size: size_of::<Night>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn group(
    gpu: &Gpu,
    layout: &wgpu::BindGroupLayout,
    own: &wgpu::Buffer,
    [a, b]: [&wgpu::TextureView; 2],
) -> wgpu::BindGroup {
    let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
    gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("sunlight"),
        layout,
        entries: &[
            entry(0, own.as_entire_binding()),
            entry(1, wgpu::BindingResource::TextureView(a)),
            entry(2, wgpu::BindingResource::TextureView(b)),
        ],
    })
}

/// How a net lies in a view: the numbers of the shader.
fn numbers(view: &View, sun: Sun, n: &Net, side: u32, radius: f64) -> Night {
    let at = n.centre(view, sun);
    let part = n.size.map(|s| f64::from(s) / f64::from(side));
    let scale = n.step.map(|s| 1.0 / (s * f64::from(side)));
    let q = |v: [f64; 4]| v.map(|v| v as f32);
    let pixel = view.meters_per_pixel() / view.viewport.ratio / radius;
    let coarse = n.step.iter().any(|s| *s > pixel * 0.7);
    Night {
        net: q([at[0], at[1], scale[0], scale[1]]),
        span: q([
            part[0],
            part[1],
            f64::from(u8::from(n.round)),
            if coarse { 2.0 } else { 1.0 },
        ]),
        bake: q([n.from[0], n.step[0], radius, f64::from(side)]),
        wide: [0.0; 4],
    }
}

pub(super) struct Sunlit {
    layout: wgpu::BindGroupLayout,
    shader: wgpu::ShaderModule,
    screen: Pipes,
    slice: Option<Pipes>,
    bakery: Option<Bakery>,
    /// Of the near net and of the wide one.
    benches: [Option<Bench>; 2],
    /// Shares of the Sun: the one that is seen, and the next one.
    fields: Option<(u32, [wgpu::TextureView; 2])>,
    front: usize,
    ready: Option<Job>,
    job: Option<Job>,
    tiles: Stream,
    own: wgpu::Buffer,
    blank: wgpu::TextureView,
    group: wgpu::BindGroup,
    /// Changes when other shadows are seen.
    pub(super) version: u64,
}

impl Sunlit {
    fn new(gpu: &Gpu, shading: &Shading) -> Self {
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("sunlight"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: wgpu::BufferSize::new(size_of::<Night>() as u64),
                        },
                        count: None,
                    },
                    texture(1),
                    texture(2),
                ],
            });
        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("sunlight"),
                source: wgpu::ShaderSource::Wgsl(shaders::with_common(SUNLIGHT).into()),
            });
        let own = uniform(gpu);
        let blank = gpu.texture([1, 1], NET).create_view(&Default::default());
        Self {
            screen: pipes(gpu, &shader, &layout, shading, false),
            slice: None,
            bakery: None,
            benches: [None, None],
            fields: None,
            front: 0,
            ready: None,
            job: None,
            tiles: Stream::new(&gpu.device, wgpu::BufferUsages::VERTEX, 1 << 12),
            group: group(gpu, &layout, &own, [&blank, &blank]),
            own,
            blank,
            version: 0,
            layout,
            shader,
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub(super) fn bytes(&self) -> usize {
        let square = |s: u32| (s * s * 4) as usize;
        let benches = self.benches.iter().flatten().map(|b| 3 * square(b.side));
        benches.sum::<usize>() + self.fields.as_ref().map_or(0, |f| 2 * square(f.0))
    }

    fn forget(&mut self) {
        self.version += u64::from(self.ready.is_some());
        (self.ready, self.job) = (None, None);
        (self.benches, self.fields) = ([None, None], None);
    }

    /// Numbers of the nets and the tiles under them, for all steps of a job.
    fn write_nets(&mut self, gpu: &Gpu, view: &View, w: &Shadows, radius: f64) {
        let n = w.nets;
        let near = numbers(view, n.sun, &n.near, w.side, radius);
        let mut own = [near, near];
        if let Some(wide) = &n.wide {
            own[1] = numbers(view, n.sun, wide, w.wide_side, radius);
            // The last texel that is wholly before the near net.
            let texel = ((n.near.from[0] - wide.from[0]) / wide.step[0] - 1.0)
                .floor()
                .clamp(0.0, f64::from(wide.size[0] - 1));
            own[0].wide = [
                texel,
                wide.from[0] + (texel + 0.5) * wide.step[0],
                (n.near.from[1] - wide.from[1]) / wide.step[1],
                n.near.step[1] / wide.step[1],
            ]
            .map(|v| v as f32);
        }
        for (b, own) in self.benches.iter().zip(&own) {
            if let Some(b) = b {
                gpu.queue.write_buffer(&b.own, 0, bytemuck::bytes_of(own));
            }
        }
        let mut tiles: Vec<HighTile> = Vec::new();
        for (list, net) in [(&w.near, Some(&n.near)), (&w.wide, n.wide.as_ref())] {
            let Some(net) = net else { continue };
            let off = net.centre(view, n.sun)[1];
            let half = net.step[1] * f64::from(net.size[1]) / 2.0;
            for t in list {
                let (o, side) = crate::cover::local_rect(view, t.plot.place);
                let q = t.plot.window;
                // The turn that brings the tile nearest to the middle of the
                // net; on a whole one its other half may be on the other side.
                let v = t.around + off - half;
                let first = -TAU * (v / TAU).round();
                let second = first - TAU * (v + first).signum();
                tiles.extend([first, second].map(|more| HighTile {
                    to: [o[0], o[1], side / 4096.0, t.around].map(|v| v as f32),
                    window: [q[0], q[1], q[2], 1.0],
                    more: more as f32,
                }));
            }
        }
        let data = bytemuck::cast_slice(&tiles);
        self.tiles.write(&gpu.device, &gpu.queue, data);
    }
}

impl Renderer {
    /// Everything that comes before the light is seen: the nets of shadows.
    pub(super) fn prepare_sunlight(&mut self, encoder: &mut wgpu::CommandEncoder, f: &Frame) {
        let (Some(light), Some(sun)) = (&f.sunlight, f.sun) else {
            self.sunlit = None;
            return;
        };
        let taken = self.sunlit.take();
        let shading = self.shading();
        let mut s = match taken {
            Some(s) => s,
            None => Sunlit::new(&self.gpu, shading),
        };
        if f.raised() && s.slice.is_none() {
            s.slice = Some(pipes(&self.gpu, &s.shader, &s.layout, shading, true));
        }
        match &light.shadows {
            None => s.forget(),
            Some(w) => self.bake(encoder, f, &mut s, w, (sun, light.radius)),
        }
        let blank = [&s.blank, &s.blank];
        let (own, views) = match (&s.ready, &s.fields) {
            // The net may be a little older than the Sun: it is counted from
            // where that is now all the same.
            (Some(r), Some((side, views))) => (
                numbers(f.view, sun, &r.nets.near, *side, light.radius),
                [&views[s.front], &s.blank],
            ),
            _ => (Night::zeroed(), blank),
        };
        s.group = group(&self.gpu, &s.layout, &s.own, views);
        let queue = &self.gpu.queue;
        queue.write_buffer(&s.own, 0, bytemuck::bytes_of(&own));
        self.sunlit = Some(s);
    }

    fn bake(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        f: &Frame,
        s: &mut Sunlit,
        w: &Shadows,
        (sun, radius): (Sun, f64),
    ) {
        let gpu = &self.gpu;
        if s.fields.as_ref().is_none_or(|f| f.0 != w.side) {
            s.forget();
            s.fields = Some((w.side, [0; 2].map(|_| plane(gpu, w.side))));
        }
        let away = |a: Sun| {
            let (a, b) = (a.globe(), sun.globe());
            let square: f64 = (0..3).map(|i| (a[i] - b[i]).powi(2)).sum();
            square.sqrt()
        };
        let old = |j: &Job| away(j.nets.sun) > OLD || j.frame != w.frame;
        if s.ready.as_ref().is_some_and(old) {
            s.ready = None;
            s.version += 1;
        }
        if s.ready.as_ref().is_some_and(|r| r.key == w.key) {
            s.job = None;
            return;
        }
        // While the map moves, what is on its way is finished first: otherwise
        // nothing ever would be.
        let spread = s.ready.is_some();
        let on_its_way = |j: &Job| j.key == w.key || spread && w.moving && !old(j);
        if !s.job.as_ref().is_some_and(on_its_way) {
            let sides = [(w.side, true), (w.wide_side, w.nets.wide.is_some())];
            for (b, (side, needed)) in s.benches.iter_mut().zip(sides) {
                if needed && b.as_ref().is_none_or(|b| b.side != side) {
                    *b = Some(Bench {
                        side,
                        high: plane(gpu, side),
                        rays: [0; 2].map(|_| plane(gpu, side)),
                        own: uniform(gpu),
                    });
                }
            }
            if s.bakery.is_none() {
                s.bakery = Some(bakery(gpu, &s.shader, &s.layout, self.shading()));
            }
            s.write_nets(gpu, f.view, w, radius);
            s.job = Some(Job {
                nets: *w.nets,
                key: w.key,
                frame: w.frame,
                next: 0,
            });
        }
        let Some(mut job) = s.job.take() else { return };
        let all = steps(&job.nets);
        let mut filled = 0;
        // Under a moving map in smaller parts: no frame may take much longer than the others.
        let share = if w.moving { SHARE / 2 } else { SHARE };
        while let Some(step) = all.get(job.next) {
            if spread && filled >= share && !matches!(step, Step::High { .. }) {
                s.job = Some(job);
                return;
            }
            if let Some(net) = step.net(&job.nets) {
                filled += u64::from(net.size[0]) * u64::from(net.size[1]);
                self.run(encoder, s, w, &job.nets, *step);
            }
            job.next += 1;
        }
        s.front = 1 - s.front;
        s.version += 1;
        s.ready = Some(job);
    }

    /// One pass.
    fn run(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        s: &Sunlit,
        w: &Shadows,
        n: &Nets,
        step: Step,
    ) {
        let wide = step.wide();
        let (Some(net), Some(bench), Some(pipes), Some((_, fields))) = (
            step.net(n),
            &s.benches[usize::from(wide)],
            &s.bakery,
            &s.fields,
        ) else {
            return;
        };
        let last = passes(net) as usize;
        let rays = |i: usize| &bench.rays[i % 2];
        let back = &fields[1 - s.front];
        let (pipeline, from, to, number) = match step {
            Step::High { .. } => (&pipes.high, [&s.blank; 2], &bench.high, 0),
            Step::Ray { number: 0, .. } => (&pipes.pass, [&bench.high, &s.blank], rays(0), 0),
            Step::Ray { number, .. } => {
                let i = number as usize;
                (&pipes.pass, [rays(i - 1), &s.blank], rays(i), number)
            }
            Step::Top => (&pipes.top, [rays(last - 1), &bench.high], rays(last), 0),
            Step::Open => (&pipes.open, [rays(last - 1), &bench.high], back, 0),
            Step::Beyond => {
                let Some((b, far)) = s.benches[1].as_ref().zip(n.wide.as_ref()) else {
                    return;
                };
                let top = &b.rays[passes(far) as usize % 2];
                (&pipes.beyond, [top, &bench.high], back, 0)
            }
        };
        let load = match step {
            Step::Beyond => wgpu::LoadOp::Load,
            // Zero metres where no tile lies.
            Step::High { .. } => wgpu::LoadOp::Clear(wgpu::Color {
                r: 127.0 / 255.0,
                g: 1.0,
                b: 1.0,
                a: 0.0,
            }),
            _ => wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("net"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: to,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_scissor_rect(0, 0, net.size[0], net.size[1]);
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &self.gpu.group, &[0]);
        pass.set_bind_group(1, &self.shading().nothing, &[]);
        let own = group(&self.gpu, &s.layout, &bench.own, from);
        pass.set_bind_group(2, &own, &[]);
        if !matches!(step, Step::High { .. }) {
            pass.draw(3 * number..3 * number + 3, 0..1);
            return;
        }
        let whole = self.grids().ranges[2].clone();
        self.set_grids(&mut pass);
        let (list, first) = if wide {
            (&w.wide, w.near.len())
        } else {
            (&w.near, 0)
        };
        for (i, t) in list.iter().enumerate() {
            let Some(tile) = t.plot.tile else { continue };
            let at = ((first + i) * 2 * size_of::<HighTile>()) as u64;
            pass.set_vertex_buffer(1, s.tiles.buffer.slice(at..));
            pass.set_bind_group(1, &tile.group, &[]);
            pass.draw_indexed(whole.clone(), 0, 0..if net.round { 2 } else { 1 });
        }
    }

    /// Lets the light fall on what this pass has drawn.
    pub(super) fn sunshine(&self, pass: &mut wgpu::RenderPass, f: &Frame, onto: &Onto) {
        let (Some(s), Some(_)) = (&self.sunlit, &f.sunlight) else {
            return;
        };
        let raised = f.raised();
        let pipes = if raised {
            s.slice.as_ref()
        } else {
            Some(&s.screen)
        };
        let Some(p) = pipes else { return };
        let nothing = &self.shading().nothing;
        pass.set_bind_group(0, onto.group, &[0]);
        pass.set_bind_group(1, nothing, &[]);
        pass.set_bind_group(2, &s.group, &[]);
        pass.set_pipeline(&p.globe);
        pass.draw(0..3, 0..1);
        self.set_grids(pass);
        pass.set_pipeline(&p.tile);
        // What this frame of the body cannot show, then its own ground.
        let caps = f.other.as_deref().zip(self.other.as_ref());
        let caps = caps.filter(|_| !raised).map(|(o, own)| (o, &own.group));
        for (f, group) in caps.into_iter().chain([(f, onto.group)]) {
            let Some(r) = &f.relief else { continue };
            let first = f.pieces.len() + 1 + r.contours.len();
            for (i, plot) in r.plots.iter().enumerate() {
                if let Some(t) = plot.tile
                    && (f.caps || (onto.shown)(plot.place))
                {
                    pass.set_bind_group(0, group, &self.gpu.slot(first + i));
                    pass.set_bind_group(1, &t.group, &[]);
                    pass.draw_indexed(self.grid(f, plot.place), 0, 0..1);
                }
            }
        }
        pass.set_bind_group(0, onto.group, &[0]);
        pass.set_bind_group(1, nothing, &[]);
        pass.set_pipeline(&p.whole);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_passes_look_over_the_whole_net() {
        let net = |size| Net {
            from: [1.0, 0.0],
            step: [1e-3; 2],
            size: [size, 64],
            round: false,
        };
        // 1 + 1 + 2 + 4 + … texels.
        assert_eq!(passes(&net(1024)), 10);
        assert_eq!(passes(&net(64)), 7);
        let n = Nets {
            near: net(64),
            wide: Some(net(32)),
            sun: Sun { lng: 0.0, lat: 0.0 },
        };
        let all = steps(&n);
        assert_eq!(all[1], Step::High { wide: true });
        assert_eq!(all[all.len() - 2..], [Step::Open, Step::Beyond]);
    }
}
