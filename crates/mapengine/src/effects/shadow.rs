//! Shadows of buildings and the light on their faces, from where the Sun is.
//!
//! The map of shadows is seen from above, not from the Sun: see
//! `shadow.wgsl`. It holds two squares of the ground side by side, a detailed
//! one around the middle of the screen and a wide one behind it. Their size
//! changes in steps and their texels are tied to the world, so an edge of a
//! shadow does not swim while the camera moves.

use super::{Context, Effect, Profile, Pulse, Stage};
use crate::camera::{View, World, smoothstep};
use crate::cover::{Coverage, Placement, Reach, local_rect, overlaps};
use crate::render::{
    DEPTH, Depth, Frame, Gpu, Lit, Mesh, Meshes, Paint, no_terrain, terrain_layout,
};
use crate::shaders::SHADOW;
use crate::style::{Group, Theme, rgb};
use crate::sun::Sun;
use bytemuck::{Pod, Zeroable};
use geocore::{Class, TileId};
use std::hash::{DefaultHasher, Hash, Hasher};

/// Degrees over the horizon: lower, the light is even, and it comes slowly.
/// Endless shadows of a low Sun say nothing.
const DAWN: [f64; 2] = [3.0, 8.0];

/// How far the squares reach, in camera distances of view depth. Behind the
/// second the haze begins.
const FAR: [f64; 2] = [1.25, 3.2];

/// Heights that fit into the map of shadows, metres from the camera centre.
const HEIGHTS: [f64; 2] = [-10_000.0, 12_000.0];

/// Roofs lie so much above their own shadow, metres.
const BIAS: f64 = 0.3;

/// The Sun turns a little with every move over the map. It is taken for the
/// middle of a square of 1.8 km (at 43°): a step between two of them moves the
/// shadow of a tower of 100 m by a few centimetres.
const SQUARES: f64 = 16_384.0;

/// Tiles this far towards the Sun may throw something into the picture: the
/// shadow of so high a building, metres, and no more than the second number.
const BEYOND: [f64; 2] = [80.0, 900.0];

/// Texels along a square, taps along the filter.
fn detail(p: Profile) -> Option<[u32; 2]> {
    match p {
        Profile::Performance => None,
        Profile::Balanced => Some([1024, 2]),
        Profile::Ultra => Some([2048, 4]),
    }
}

/// `Shade` of shadow.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
struct Shade {
    slant: [f32; 4],
    squares: [[f32; 4]; 2],
    light: [f32; 4],
    ink: [f32; 4],
    look: [f32; 4],
}

/// Direction to the Sun and what its height leaves of the light.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Light {
    to: [f64; 3],
    strength: f64,
}

impl Light {
    fn new(sun: Sun, view: &View) -> Self {
        let middle = |v: f64| ((v * SQUARES).floor() + 0.5) / SQUARES;
        let c = view.camera.center;
        let to = sun.local(World {
            x: middle(c.x),
            y: middle(c.y),
        });
        let height = to[2].clamp(-1.0, 1.0).asin().to_degrees();
        Self {
            to,
            strength: smoothstep(DAWN[0], DAWN[1], height),
        }
    }

    /// How far a shadow goes per height, to the east and to the south; the
    /// other way round.
    fn slant(&self) -> [f64; 2] {
        [0, 1].map(|i| self.to[i] / self.to[2].max(0.01))
    }
}

struct Atlas {
    view: wgpu::TextureView,
    side: u32,
    /// What it shows.
    key: u64,
}

pub struct Shadow {
    light: Option<Light>,
    growth: f32,
    profile: Profile,

    shader: wgpu::ShaderModule,
    /// Group 2 of what the shadows fall on, and of what throws them.
    layout: wgpu::BindGroupLayout,
    own_layout: wgpu::BindGroupLayout,
    terrain: wgpu::BindGroupLayout,
    nothing: wgpu::BindGroup,
    sampler: wgpu::Sampler,
    uniform: wgpu::Buffer,
    /// The same with each square as the first one.
    squares: [(wgpu::Buffer, wgpu::BindGroup); 2],
    lit: Lit,
    ground: wgpu::RenderPipeline,
    cast: wgpu::RenderPipeline,
    cast_raised: Option<wgpu::RenderPipeline>,
    atlas: Option<Atlas>,
    /// Stands in for the map while there are no shadows.
    blank: wgpu::TextureView,
}

fn depth_texture(gpu: &Gpu, size: [u32; 2]) -> wgpu::TextureView {
    gpu.device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("shadows"),
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
        .create_view(&Default::default())
}

fn group(
    gpu: &Gpu,
    layout: &wgpu::BindGroupLayout,
    uniform: &wgpu::Buffer,
    map: Option<(&wgpu::TextureView, &wgpu::Sampler)>,
) -> wgpu::BindGroup {
    let mut entries = vec![wgpu::BindGroupEntry {
        binding: 1,
        resource: uniform.as_entire_binding(),
    }];
    if let Some((view, sampler)) = map {
        entries.push(wgpu::BindGroupEntry {
            binding: 2,
            resource: wgpu::BindingResource::TextureView(view),
        });
        entries.push(wgpu::BindGroupEntry {
            binding: 3,
            resource: wgpu::BindingResource::Sampler(sampler),
        });
    }
    gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("shadows"),
        layout,
        entries: &entries,
    })
}

/// Tiles without a place in the picture whose buildings may throw shadows into
/// it, the nearest first. `seen`: what the picture itself needs.
pub(crate) fn throwers(
    view: &View,
    sun: Sun,
    profile: Profile,
    data: &Coverage,
    seen: &[Placement],
) -> Vec<Placement> {
    let light = Light::new(sun, view);
    if light.strength <= 0.0 || detail(profile).is_none() {
        return Vec::new();
    }
    let pixels = 1.0 / view.meters_per_pixel();
    let slant = light.slant();
    let long = slant[0].hypot(slant[1]);
    let far = (long * BEYOND[0]).min(BEYOND[1]) * pixels / long.max(1e-9);
    let (corners, _) = trapezoid(view, FAR[1]);
    let moved = |t: f64| corners.map(|c| [0, 1].map(|i| c[i] + slant[i] * far * t));
    let quads = [0.25, 0.5, 0.75, 1.0].map(moved);
    let z = data.max_zoom.min(view.camera.zoom as u8);
    let n = f64::from(1u32 << z);
    let at = [view.camera.center.x, view.camera.center.y];
    let span = |i: usize| {
        let all = quads.iter().flatten().map(|p| p[i]);
        let (lo, hi) = all.fold((f64::MAX, f64::MIN), |a, v| (a.0.min(v), a.1.max(v)));
        [lo, hi].map(|v| ((at[i] + v / view.world_size) * n).floor() as i64)
    };
    let ([x0, x1], [y0, y1]) = (span(0), span(1));
    let mut out: Vec<(f64, Placement)> = Vec::new();
    for y in y0.max(0)..=y1.min(n as i64 - 1).min(y0 + 15) {
        for x in x0..=x1.min(x0 + 15) {
            let id = TileId {
                z,
                x: x.rem_euclid(n as i64) as u32,
                y: y as u32,
            };
            let place = Placement {
                id,
                wrap: x.div_euclid(n as i64) as i32,
            };
            let (o, side) = local_rect(view, place);
            let same = |p: &Placement| {
                let k = p.id.z.min(z);
                let up = |t: TileId| (t.x >> (t.z - k), t.y >> (t.z - k));
                p.wrap == place.wrap && up(p.id) == up(id)
            };
            if data.touches(id)
                && quads.iter().any(|q| overlaps(q, o, side))
                && !seen.iter().any(same)
            {
                out.push(((o[0] + side / 2.0).hypot(o[1] + side / 2.0), place));
            }
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.truncate(MOST);
    out.into_iter().map(|t| t.1).collect()
}

/// More tiles out of sight than this are not worth their memory.
const MOST: usize = 6;

/// Ground that is seen up to a view depth, in camera distances: its corners,
/// and the way along the middle of the view.
fn trapezoid(view: &View, until: f64) -> ([[f64; 2]; 4], impl Fn(f64, f64) -> [f64; 2]) {
    let reach = Reach::new(view);
    let near = reach.ahead[0];
    let far = reach
        .at_depth(until * view.distance)
        .clamp(near + 1.0, reach.ahead[1].max(near + 1.0));
    let (sb, cb) = view.camera.bearing.to_radians().sin_cos();
    let at = move |across: f64, along: f64| {
        let a = near + (far - near) * along;
        let [l, r] = reach.sides.map(|s| s * reach.depth(a));
        let x = l + (r - l) * across;
        [x * cb + a * sb, x * sb - a * cb]
    };
    let corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].map(|(x, a)| at(x, a));
    (corners, at)
}

/// A square of the plane in local pixels: corner and side.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Square {
    corner: [f64; 2],
    side: f64,
}

/// The smallest quarter of an octave that is not less.
fn step_up(v: f64) -> f64 {
    ((v.max(1e-30).log2() * 4.0).ceil() / 4.0).exp2()
}

impl Square {
    /// Around the ground that is seen up to a view depth, moved along the rays
    /// of the Sun to where its shadows are looked up.
    fn new(view: &View, slant: [f64; 2], until: f64, texels: f64) -> Self {
        let (corners, at) = trapezoid(view, until);
        let far_from = |c: [f64; 2]| {
            corners
                .iter()
                .map(|p| (p[0] - c[0]).hypot(p[1] - c[1]))
                .fold(0.0, f64::max)
        };
        let middle = |t: f64| at(0.5, t);
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..24 {
            let (a, b) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
            if far_from(middle(a)) < far_from(middle(b)) {
                hi = b;
            } else {
                lo = a;
            }
        }
        let mut center = middle((lo + hi) / 2.0);
        let mut radius = far_from(center);
        if view.ground().is_some() {
            let (mut low, mut high) = (0.0f64, 0.0f64);
            for i in 0..25 {
                let h = view.height(at(f64::from(i % 5) / 4.0, f64::from(i / 5) / 4.0));
                (low, high) = (low.min(h), high.max(h));
            }
            // Under a low Sun the whole valley would take all the detail.
            let long = slant[0].hypot(slant[1]);
            let most = radius / long.max(1e-9);
            let (low, high) = (low.max(-most), high.min(most));
            center = [0, 1].map(|i| center[i] - (low + high) / 2.0 * slant[i]);
            radius += (high - low) / 2.0 * long;
        }
        // In shares of the world: a texel stays where it is when the camera
        // moves, and the height of its centre does not matter either.
        let world = view.world_size;
        let side = step_up(radius * 2.0 * (1.0 + 4.0 / texels) / world) * world;
        let texel = side / texels;
        let base = view.ground().map_or(0.0, |g| g.base * view.rise);
        let origin = [view.camera.center.x, view.camera.center.y];
        let corner = [0, 1].map(|i| {
            // Of the plane at the sea level in the world.
            let shift = origin[i] * world - base * slant[i];
            let v = center[i] - side / 2.0;
            ((v + shift) / texel).floor() * texel - shift
        });
        Self { corner, side }
    }

    fn pack(self, texels: f64) -> [f32; 4] {
        [
            self.corner[0],
            self.corner[1],
            1.0 / self.side,
            self.side / texels,
        ]
        .map(|v| v as f32)
    }
}

impl Shadow {
    pub fn new(gpu: &Gpu) -> Self {
        let uniform = |visibility| wgpu::BindGroupLayoutEntry {
            binding: 1,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: wgpu::BufferSize::new(size_of::<Shade>() as u64),
            },
            count: None,
        };
        let layout = |entries: &[wgpu::BindGroupLayoutEntry]| {
            gpu.device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("shadows"),
                    entries,
                })
        };
        let own_layout = layout(&[uniform(wgpu::ShaderStages::VERTEX)]);
        let layout = layout(&[
            uniform(wgpu::ShaderStages::VERTEX_FRAGMENT),
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Depth,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                count: None,
            },
        ]);
        let sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadows"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let buffer = || {
            gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("shadows"),
                size: size_of::<Shade>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let shader = gpu.shader(SHADOW);
        let terrain = terrain_layout(&gpu.device);
        let uniform = buffer();
        let blank = depth_texture(gpu, [1, 1]);
        let lit = Lit {
            flat: Self::mesh(gpu, &shader, &[Some(&gpu.layout), None, Some(&layout)]).make(gpu),
            raised: None,
            group: group(gpu, &layout, &uniform, Some((&blank, &sampler))),
        };
        Self {
            light: None,
            growth: 0.0,
            profile: Profile::default(),
            squares: [(); 2].map(|()| {
                let b = buffer();
                let g = group(gpu, &own_layout, &b, None);
                (b, g)
            }),
            ground: Self::ground(gpu, &shader, &layout),
            cast: gpu.depth_pipeline(
                &shader,
                "vs_cast",
                &[Some(&gpu.layout), None, Some(&own_layout)],
                false,
            ),
            cast_raised: None,
            nothing: no_terrain(gpu, &terrain).0,
            terrain,
            atlas: None,
            shader,
            layout,
            own_layout,
            sampler,
            uniform,
            lit,
            blank,
        }
    }

    fn mesh<'a>(
        gpu: &Gpu,
        shader: &'a wgpu::ShaderModule,
        layouts: &'a [Option<&'a wgpu::BindGroupLayout>],
    ) -> Mesh<'a> {
        let raised = layouts[1].is_some();
        Mesh {
            shader,
            vs: if raised { "vs_lit_raised" } else { "vs_lit" },
            fs: "fs_lit",
            layouts,
            raised,
            samples: gpu.samples,
            depth: true,
        }
    }

    fn ground(
        gpu: &Gpu,
        shader: &wgpu::ShaderModule,
        layout: &wgpu::BindGroupLayout,
    ) -> wgpu::RenderPipeline {
        gpu.pipeline(&Paint {
            shader,
            vs: "vs_shadow",
            fs: "fs_shadow",
            buffers: &[],
            own: Some(layout),
            stage: Stage::Ground { slice: false },
            depth: Depth::Ignore,
            blend: wgpu::BlendState::ALPHA_BLENDING,
        })
    }

    /// There is anything to throw.
    fn throws(&self) -> bool {
        self.growth > 0.0 && self.light.is_some_and(|l| l.strength > 0.0)
    }

    fn shade(&self, f: &Frame, light: Light, texels: u32, taps: u32) -> Shade {
        let view = f.view;
        let pixels = 1.0 / view.meters_per_pixel();
        let slant = light.slant();
        let [low, high] = HEIGHTS.map(|h| h * pixels);
        let throws = self.throws();
        let squares = FAR.map(|until| {
            if throws {
                Square::new(view, slant, until, f64::from(texels)).pack(f64::from(texels))
            } else {
                [0.0, 0.0, 1.0, 0.0]
            }
        });
        // Glass throws a faint shadow.
        let solid = f.look.alpha(Group::Buildings) * f.look.class_alpha(Class::BUILDING);
        let (ink, alpha) = match f.look.theme {
            Theme::Dark => (0x01_040b, 0.55),
            Theme::Light => (0x1d_2b4d, 0.34),
        };
        let [r, g, b] = rgb(ink);
        let strength = if throws { light.strength as f32 } else { 0.0 };
        let q = |v: [f64; 4]| v.map(|v| v as f32);
        Shade {
            slant: q([slant[0], slant[1], -1.0 / (high - low), high / (high - low)]),
            squares,
            light: q([light.to[0], light.to[1], light.to[2], f64::from(strength)]),
            ink: [r, g, b, alpha * strength * solid],
            look: q([f64::from(taps), 1.0 / f64::from(texels), BIAS * pixels, 0.0]),
        }
    }

    /// Everything that is seen in the map of shadows.
    fn key(shade: &Shade, f: &Frame, raised: bool) -> u64 {
        let mut h = DefaultHasher::new();
        bytemuck::bytes_of(&shade.slant).hash(&mut h);
        bytemuck::bytes_of(&shade.squares).hash(&mut h);
        (f.growth.to_bits(), raised, f.relief.is_some()).hash(&mut h);
        f.view.rise.to_bits().hash(&mut h);
        f.view.ground().map(|g| g.base.to_bits()).hash(&mut h);
        for c in [Class::BUILDING, Class::BUILDING_PART] {
            f.look.class_alpha(c).to_bits().hash(&mut h);
        }
        f.look.alpha(Group::Buildings).to_bits().hash(&mut h);
        // The squares come back to the same place in the pixels of another
        // centre.
        let c = f.view.camera;
        [c.center.x, c.center.y, c.zoom]
            .map(f64::to_bits)
            .hash(&mut h);
        let floors = f.relief.iter().flat_map(|r| &r.floors);
        for p in floors.chain(f.casters.iter().map(|c| &c.0)) {
            p.tile.map(|t| t.id()).hash(&mut h);
        }
        for t in f
            .pieces
            .iter()
            .map(|p| p.1)
            .chain(f.casters.iter().map(|c| c.1))
        {
            t.mesh.as_ref().map(|m| &m.0).hash(&mut h);
        }
        h.finish()
    }
}

impl Effect for Shadow {
    fn rank(&self) -> i32 {
        30
    }

    fn step(&mut self, c: &Context, _: f32) -> Pulse {
        self.growth = c.growth;
        self.profile = c.profile;
        self.light = c
            .sun
            .filter(|_| detail(c.profile).is_some())
            .map(|s| Light::new(s, c.view));
        Pulse::Still
    }

    fn ground(&self) -> u64 {
        if !self.throws() {
            return 0;
        }
        let mut h = DefaultHasher::new();
        self.light
            .map(|l| (l.to.map(f64::to_bits), l.strength.to_bits()))
            .hash(&mut h);
        (self.growth.to_bits(), self.profile as u8).hash(&mut h);
        h.finish()
    }

    fn prepare(&mut self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder, f: &Frame) {
        let (Some(light), Some([wish, taps])) = (self.light, detail(self.profile)) else {
            self.forget(gpu);
            return;
        };
        let texels = wish.min(gpu.device.limits().max_texture_dimension_2d / 2);
        let shade = self.shade(f, light, texels, taps);
        gpu.queue
            .write_buffer(&self.uniform, 0, bytemuck::bytes_of(&shade));
        let raised = f.raised();
        let painted = f.pieces.iter().any(|p| p.1.paint.is_some());
        let main = Some(&gpu.layout);
        let own = Some(&self.layout);
        if painted {
            Self::mesh(gpu, &self.shader, &[main, None, own]).paint(gpu, &mut self.lit.flat);
        }
        if raised {
            self.raise(gpu);
            if painted && let Some((solid, _)) = &mut self.lit.raised {
                let layouts = [main, Some(&self.terrain), Some(&self.layout)];
                Self::mesh(gpu, &self.shader, &layouts).paint(gpu, solid);
            }
        }
        if !self.throws() {
            self.forget(gpu);
            return;
        }
        if self.atlas.as_ref().is_none_or(|a| a.side != texels) {
            self.atlas = None;
            let view = depth_texture(gpu, [texels * 2, texels]);
            self.lit.group = group(
                gpu,
                &self.layout,
                &self.uniform,
                Some((&view, &self.sampler)),
            );
            self.atlas = Some(Atlas {
                view,
                side: texels,
                key: 0,
            });
        }
        let key = Self::key(&shade, f, raised);
        let Some(atlas) = self.atlas.as_mut().filter(|a| a.key != key) else {
            return;
        };
        atlas.key = key;
        for (i, (b, _)) in self.squares.iter().enumerate() {
            let own = Shade {
                squares: [shade.squares[i]; 2],
                ..shade
            };
            gpu.queue.write_buffer(b, 0, bytemuck::bytes_of(&own));
        }
        let pipeline = if raised {
            self.cast_raised.get_or_insert_with(|| {
                Self::cast_raised(gpu, &self.shader, &self.terrain, &self.own_layout)
            })
        } else {
            &self.cast
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("shadows"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &atlas.view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        let meshes = Meshes {
            gpu,
            group: &gpu.group,
            raised: raised.then_some(&self.nothing),
            shown: &|_| true,
        };
        let side = texels as f32;
        for (i, (_, group)) in self.squares.iter().enumerate() {
            pass.set_viewport(i as f32 * side, 0.0, side, side, 0.0, 1.0);
            pass.set_scissor_rect(i as u32 * texels, 0, texels, texels);
            pass.set_bind_group(1, &gpu.nothing, &[]);
            pass.set_bind_group(2, group, &[]);
            meshes.cast(&mut pass, f, pipeline);
        }
    }

    fn warm(&mut self, gpu: &Gpu) {
        if detail(self.profile).is_none() {
            return;
        }
        self.raise(gpu);
        self.cast_raised.get_or_insert_with(|| {
            Self::cast_raised(gpu, &self.shader, &self.terrain, &self.own_layout)
        });
    }

    fn draw(&self, stage: Stage, pass: &mut wgpu::RenderPass, _: &Frame) {
        if stage == (Stage::Ground { slice: false }) && self.throws() && self.atlas.is_some() {
            pass.set_pipeline(&self.ground);
            pass.set_bind_group(2, &self.lit.group, &[]);
            pass.draw(0..6, 0..1);
        }
    }

    fn lit(&self) -> Option<&Lit> {
        self.light.map(|_| &self.lit)
    }

    fn direct(&self) -> f32 {
        self.light.map_or(0.0, |l| l.strength as f32)
    }

    fn bytes(&self) -> usize {
        let map = self.atlas.as_ref().map_or(0, |a| a.side as usize);
        map * map * 2 * 4 + 3 * size_of::<Shade>()
    }
}

impl Shadow {
    /// Lit buildings on the raised surface and shadows on its slopes.
    fn raise(&mut self, gpu: &Gpu) {
        let layouts = [Some(&gpu.layout), Some(&self.terrain), Some(&self.layout)];
        self.lit.raised.get_or_insert_with(|| {
            (
                Self::mesh(gpu, &self.shader, &layouts).make(gpu),
                gpu.drape_pipeline(&self.shader, "vs_draped", "fs_shadow", &layouts),
            )
        });
    }

    fn cast_raised(
        gpu: &Gpu,
        shader: &wgpu::ShaderModule,
        terrain: &wgpu::BindGroupLayout,
        own: &wgpu::BindGroupLayout,
    ) -> wgpu::RenderPipeline {
        let layouts = [Some(&gpu.layout), Some(terrain), Some(own)];
        gpu.depth_pipeline(shader, "vs_cast_raised", &layouts, true)
    }

    /// Frees the map of shadows.
    fn forget(&mut self, gpu: &Gpu) {
        if self.atlas.take().is_some() {
            self.lit.group = group(
                gpu,
                &self.layout,
                &self.uniform,
                Some((&self.blank, &self.sampler)),
            );
        }
    }
}
