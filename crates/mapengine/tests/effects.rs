//! What the map promises to effects, shown on one that exists only here.

use geoformat::raster::{HeightTile, SAMPLES};
use mapengine::camera::{Camera, World};
use mapengine::effects::{Context, Effect, Profile, Pulse, Stage};
use mapengine::relief::Relief;
use mapengine::render::{Depth, Frame, Gpu, Paint, Stream, texture_layout, view_group};
use mapengine::style::SCENE;
use mapengine::sun::Sun;
use mapengine::wgpu;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

mod common;
use common::Bench;

/// A square of 40 pixels around the centre of the map. Its colour is made of
/// what every effect gets: common uniforms, own data, own texture.
const SHADER: &str = "
@group(2) @binding(0) var made: texture_2d<f32>;

struct Out { @builtin(position) clip: vec4f, @location(0) blue: f32 }

@vertex
fn vs(@builtin(vertex_index) i: u32, @location(0) own: vec2f) -> Out {
    let c = corner(i);
    return Out(place(vec2f(c.x * 2.0 - 1.0, c.y) * own.x, 0.0).clip, own.y);
}

@fragment
fn fs(in: Out) -> @location(0) vec4f {
    let made = textureSampleLevel(made, smooth_sampler, vec2f(0.5), 0.0).r;
    return vec4f(made, fract(g.time.x), in.blue, 1.0);
}

@fragment
fn fs_sun(in: Out) -> @location(0) vec4f {
    return vec4f(g.sun.w, g.sun_globe.xy * 0.5 + 0.5, 1.0);
}
";

/// What a test sees of a probe without asking the engine, which would count as
/// a change.
#[derive(Default)]
struct Watch {
    version: AtomicU64,
    /// Drawn so many times into the slices.
    slices: AtomicU64,
}

struct Probe {
    at: Stage,
    pulse: Pulse,
    /// Frames until the probe is done, if it is busy.
    left: u32,
    made: wgpu::TextureView,
    group: wgpu::BindGroup,
    screen: wgpu::RenderPipeline,
    slice: wgpu::RenderPipeline,
    vertices: Stream,
    watch: Arc<Watch>,
}

impl Probe {
    fn new(gpu: &Gpu, at: Stage, pulse: Pulse, fs: &str, watch: Arc<Watch>) -> Self {
        let layout = texture_layout(&gpu.device, &[(true, false)]);
        let shader = gpu.shader(SHADER);
        let pipeline = |stage| {
            gpu.pipeline(&Paint {
                shader: &shader,
                vs: "vs",
                fs,
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 8,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2],
                })],
                own: Some(&layout),
                stage,
                depth: Depth::Test,
                blend: wgpu::BlendState::ALPHA_BLENDING,
            })
        };
        let made = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d::default(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let made = made.create_view(&Default::default());
        Self {
            at,
            pulse,
            left: 5,
            group: view_group(&gpu.device, &layout, &[&made]),
            made,
            screen: pipeline(at),
            slice: pipeline(Stage::Ground { slice: true }),
            vertices: Stream::new(&gpu.device, wgpu::BufferUsages::VERTEX, 1 << 16),
            watch,
        }
    }
}

impl Effect for Probe {
    fn rank(&self) -> i32 {
        0
    }

    fn step(&mut self, c: &Context, _ms: f32) -> Pulse {
        assert!(!c.reduced_motion || c.ambient == 0.0);
        if self.pulse != Pulse::Busy {
            return self.pulse;
        }
        self.left = self.left.saturating_sub(1);
        if self.left > 0 {
            Pulse::Busy
        } else {
            Pulse::Still
        }
    }

    fn ground(&self) -> u64 {
        self.watch.version.load(Ordering::Relaxed)
    }

    fn prepare(&mut self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder, _: &Frame) {
        // Half the side, blue.
        let own = [20.0, 1.0 - self.ground() as f32];
        self.vertices
            .write(&gpu.device, &gpu.queue, bytemuck::cast_slice(&own));
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.made,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::RED),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
    }

    fn draw(&self, stage: Stage, pass: &mut wgpu::RenderPass, _: &Frame) {
        let slice = stage == Stage::Ground { slice: true };
        let here = match self.at {
            Stage::Ground { .. } => matches!(stage, Stage::Ground { .. }),
            at => at == stage,
        };
        if !here {
            return;
        }
        (self.watch.slices).fetch_add(u64::from(slice), Ordering::Relaxed);
        pass.set_pipeline(if slice { &self.slice } else { &self.screen });
        pass.set_bind_group(2, &self.group, &[]);
        pass.set_vertex_buffer(0, self.vertices.buffer.slice(..));
        pass.draw(0..6, 0..1);
    }

    fn bytes(&self) -> usize {
        self.vertices.buffer.size() as usize + 4
    }
}

const ZOOM: u8 = 11;

fn center() -> World {
    let n = f64::from(1u32 << ZOOM);
    World {
        x: 1462.5 / n,
        y: 752.5 / n,
    }
}

fn camera(pitch: f64) -> Camera {
    Camera {
        center: center(),
        zoom: 12.0,
        bearing: 0.0,
        pitch,
    }
}

fn settle(b: &mut Bench) {
    for _ in 0..100 {
        b.frame(20.0);
        for id in b.engine.wanted().to_vec() {
            b.engine.tile_empty(id);
        }
        for id in b.engine.terrain_wanted().to_vec() {
            let land = HeightTile::new(vec![1000.0; SAMPLES * SAMPLES]).unwrap();
            let land = land.encode(10, 1).unwrap();
            b.engine.terrain_blob(id, &land).unwrap();
        }
        if b.engine.idle() {
            return;
        }
    }
    panic!("the map never settles");
}

fn bench(pitch: f64) -> Bench {
    let mut b = Bench::new([200, 200], 1.0);
    b.engine.jump(camera(pitch));
    settle(&mut b);
    b
}

fn add(b: &mut Bench, at: Stage, pulse: Pulse) -> Arc<Watch> {
    let watch = Arc::new(Watch::default());
    let mine = watch.clone();
    b.engine
        .effect(|gpu| Probe::new(gpu, at, pulse, "fs", mine));
    watch
}

fn at(b: &Bench, x: usize, y: usize) -> [u8; 3] {
    let (px, i) = (b.picture(), (y * 200 + x) * 4);
    [px[i], px[i + 1], px[i + 2]]
}

const GROUND: Stage = Stage::Ground { slice: false };

#[test]
fn an_effect_draws_at_every_stage_and_leaves_no_trace() {
    let mut b = bench(0.0);
    let (before, bytes) = (b.picture(), b.engine.gpu_bytes());
    let land = SCENE.land[0].to_be_bytes();
    for stage in [Stage::Sky, GROUND, Stage::Solid, Stage::Above, Stage::Top] {
        let watch = add(&mut b, stage, Pulse::Still);
        assert!(b.engine.needs_frame() && b.engine.has_effect::<Probe>());
        settle(&mut b);
        let [r, _, blue] = at(&b, 100, 100);
        assert_eq!((r, blue), (255, 255), "{stage:?}");
        assert_eq!(at(&b, 100, 130), land[1..], "{stage:?}");
        assert_eq!(b.engine.gpu_bytes(), bytes + (1 << 16) + 4);

        b.engine.drop_effect::<Probe>();
        assert_eq!(Arc::strong_count(&watch), 1, "nothing is kept");
        settle(&mut b);
        assert!(b.picture() == before, "{stage:?}");
        assert_eq!(b.engine.gpu_bytes(), bytes);
        assert!(!b.engine.needs_frame());
    }
}

#[test]
fn the_background_moves_while_the_map_is_idle() {
    let mut b = bench(0.0);
    add(&mut b, Stage::Above, Pulse::Ambient);
    settle(&mut b);
    let mut last = at(&b, 100, 100)[1];
    for _ in 0..5 {
        assert!(b.engine.idle() && b.engine.needs_frame() && b.engine.ambient());
        b.frame(20.0);
        let green = at(&b, 100, 100)[1];
        assert!(
            (4..=6).contains(&green.wrapping_sub(last)),
            "{last} {green}"
        );
        last = green;
    }

    // Hidden from everybody: no frames, and the clock stands.
    b.engine.set_background(false);
    assert!(b.engine.idle() && !b.engine.needs_frame() && !b.engine.ambient());
    b.frame(20.0);
    assert_eq!(at(&b, 100, 100)[1], last);
    b.now += 60_000.0;
    b.engine.set_background(true);
    assert!(b.engine.needs_frame());
    b.frame(0.0);
    let green = at(&b, 100, 100)[1];
    assert!(
        green.wrapping_sub(last) <= 26,
        "a tenth of a second at most"
    );

    // The wish of the user: one more frame for the still look, then none.
    b.engine.set_reduced_motion(true);
    assert!(b.engine.needs_frame());
    b.frame(20.0);
    assert!(b.engine.idle() && !b.engine.needs_frame());
    assert_eq!(at(&b, 100, 100)[1], green);
    b.engine.set_reduced_motion(false);
    b.frame(20.0);
    assert!(b.engine.needs_frame());
    b.engine.set_profile(Profile::Performance);
    b.frame(20.0);
    assert!(b.engine.idle() && !b.engine.needs_frame());
}

#[test]
fn a_finite_change_delays_idle() {
    let mut b = bench(0.0);
    add(&mut b, Stage::Top, Pulse::Busy);
    let mut frames = 0;
    while !b.engine.idle() {
        b.frame(20.0);
        frames += 1;
        assert!(frames < 20);
    }
    assert_eq!(frames, 5);
    assert!(!b.engine.needs_frame());
}

#[test]
fn the_ground_of_a_raised_map_is_redrawn_only_when_it_changes() {
    let mut b = bench(0.0);
    let c = center();
    let corner = |d: f64| World {
        x: c.x + d,
        y: c.y + d,
    };
    b.engine.set_terrain(corner(-0.01), corner(0.01), ZOOM);
    b.engine.set_relief(Relief {
        surface: true,
        ..Relief::default()
    });
    b.engine.jump(camera(50.0));
    settle(&mut b);
    assert!(b.engine.view().ground().is_some());
    let watch = add(&mut b, GROUND, Pulse::Ambient);
    settle(&mut b);
    let [r, _, blue] = at(&b, 100, 100);
    assert!(r > 250 && blue > 250, "it lies on the raised ground");
    let slices = || watch.slices.load(Ordering::Relaxed);
    let drawn = slices();
    for _ in 0..5 {
        b.frame(20.0);
    }
    assert_eq!(slices(), drawn, "the background redraws nothing");
    watch.version.store(1, Ordering::Relaxed);
    b.frame(20.0);
    assert_eq!(slices(), drawn + 4, "one per slice");
    assert!(at(&b, 100, 100)[2] < 5);
}

#[test]
fn shaders_know_the_sun() {
    let mut b = bench(0.0);
    let watch = Arc::new(Watch::default());
    b.engine
        .effect(|gpu| Probe::new(gpu, Stage::Above, Pulse::Still, "fs_sun", watch));
    settle(&mut b);
    assert_eq!(at(&b, 100, 100), [255, 128, 128], "even light");
    let (lng, lat) = center().to_lnglat();
    let mut sun = |s| {
        b.engine.set_sun(Some(s));
        assert!(b.engine.needs_frame());
        settle(&mut b);
        at(&b, 100, 100)
    };
    assert_eq!(sun(Sun { lng, lat })[0], 255, "noon");
    assert_eq!(
        sun(Sun {
            lng: 180.0,
            lat: 0.0
        })[1..],
        [0, 128],
        "axes of the Earth"
    );
    let night = Sun {
        lng: lng - 180.0,
        lat: -lat,
    };
    assert_eq!(sun(night)[0], 0, "midnight");
}
