//! Air, stars and night: how the Earth looks from outside, and where the Sun
//! is down. Nothing here moves by itself.

use super::{Context, Effect, Profile, Pulse, Stage};
use crate::axes::Turn;
use crate::render::{Depth, Frame, Gpu, Paint, Stream};
use crate::sun;
use std::cell::OnceCell;

/// What is switched on. With a Sun ([`Frame::sun`]) the night falls anyway.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SkyLook {
    /// Air around the globe instead of its usual glow.
    pub haze: bool,
    pub stars: bool,
}

/// A star of the catalogue.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Star {
    /// Degrees.
    pub ascension: f32,
    pub declination: f32,
    /// Smaller is brighter.
    pub magnitude: f32,
    /// Blue minus visual magnitude: negative is blue, large is red.
    pub tint: f32,
}

/// Bytes of one star in a file for [`stars`].
pub const STAR_BYTES: usize = 6;

/// Reads what `packages/maps-sdk/scripts/stars.mjs` writes: right ascension
/// `u16` (a whole turn), declination `i16` (a right angle), magnitude `u8`
/// (`(m + 2) * 25`), tint `u8` (`(t + 0.5) * 60`), the brightest first.
pub fn stars(bytes: &[u8]) -> Option<Vec<Star>> {
    let (list, rest) = bytes.as_chunks::<STAR_BYTES>();
    if !rest.is_empty() || list.len() > 20_000 {
        return None;
    }
    let star = |b: &[u8; STAR_BYTES]| Star {
        ascension: f32::from(u16::from_le_bytes([b[0], b[1]])) / 65_536.0 * 360.0,
        declination: f32::from(i16::from_le_bytes([b[2], b[3]])) / 32_767.0 * 90.0,
        magnitude: f32::from(b[4]) / 25.0 - 2.0,
        tint: f32::from(b[5]) / 60.0 - 0.5,
    };
    Some(list.iter().map(star).collect())
}

/// Direction, brightness, radius in CSS pixels, colour.
type Point = [f32; 8];

/// The faintest star of a profile.
fn limit(p: Profile) -> f32 {
    match p {
        Profile::Performance => f32::MIN,
        Profile::Balanced => 4.5,
        Profile::Ultra => 6.0,
    }
}

fn point(s: &Star) -> Point {
    let (sin, cos) = s.declination.to_radians().sin_cos();
    let (y, x) = s.ascension.to_radians().sin_cos();
    // The eye sees far less difference than there is.
    let bright = 10f32.powf(-0.4 * s.magnitude.max(-1.5) * 0.45);
    let warm = (s.tint / 1.6).clamp(-0.2, 1.0);
    let color = if warm < 0.0 {
        [1.0 + warm, 1.0 + warm * 0.5, 1.0]
    } else {
        [1.0, 1.0 - warm * 0.22, 1.0 - warm * 0.5]
    };
    [
        cos * x,
        cos * y,
        sin,
        (bright * 2.2).clamp(0.35, 1.0),
        (1.5 + bright * 1.5).min(4.2),
        color[0],
        color[1],
        color[2],
    ]
}

// The same numbers as in sky.wgsl, a test compares them.
const TOP: f32 = 0.028;
const AIR: f32 = 0.0035;
const DUST: f32 = 0.0009;
const AIR_DEPTH: [f32; 3] = [0.0464, 0.1085, 0.2648];
const DUST_DEPTH: f32 = 0.012;
const LOWEST: f32 = -0.3;
/// Ozone takes light away and sends none: it makes the twilight blue. A layer
/// around this height, as wide on both sides.
const OZONE: f32 = 0.011;
const OZONE_HALF: f32 = 0.0066;
const OZONE_DEPTH: [f32; 3] = [0.0098, 0.0282, 0.0013];

const TABLE: [usize; 2] = [256, 64];
const STEPS: usize = 48;

/// Light that is left on the way from the Sun: across the cosine of its
/// distance from the zenith, down the height.
fn table() -> Vec<u8> {
    let mut out = Vec::with_capacity(TABLE[0] * TABLE[1] * 4);
    for j in 0..TABLE[1] {
        let r = 1.0 + (j as f32 + 0.5) / TABLE[1] as f32 * TOP;
        for i in 0..TABLE[0] {
            let c = LOWEST + (i as f32 + 0.5) / TABLE[0] as f32 * (1.0 - LOWEST);
            let across = r * r * (1.0 - c * c);
            // The Sun is half a degree wide: it does not go out at once.
            let above = if c < 0.0 { across.sqrt() - 1.0 } else { 1.0 };
            let seen = (above / 0.0015 + 0.5).clamp(0.0, 1.0);
            let end = -r * c + ((1.0 + TOP) * (1.0 + TOP) - across).max(0.0).sqrt();
            let step = end / STEPS as f32;
            let (mut air, mut dust, mut ozone) = (0.0, 0.0, 0.0);
            for k in 0..STEPS {
                let t = (k as f32 + 0.5) * step;
                let h = ((r * r + t * t + 2.0 * r * t * c).sqrt() - 1.0).max(0.0);
                air += (-h / AIR).exp() / AIR * step;
                dust += (-h / DUST).exp() / DUST * step;
                ozone += (1.0 - (h - OZONE).abs() / OZONE_HALF).max(0.0) / OZONE_HALF * step;
            }
            let byte = |depth: f32| ((-depth).exp() * seen * 255.0).round() as u8;
            out.extend([0, 1, 2].map(|k| byte(AIR_DEPTH[k] * air + OZONE_DEPTH[k] * ozone)));
            // The shadow is in the colours; the shader multiplies both.
            out.push(((-DUST_DEPTH * 1.1 * dust).exp() * 255.0).round() as u8);
        }
    }
    out
}

pub struct Sky {
    look: SkyLook,
    /// Seconds since 1970: how the stars stand.
    time: f64,
    /// The same on another body; without it no star is drawn there.
    turn: Option<Turn>,
    /// The brightest first.
    list: Vec<Star>,
    profile: Profile,
    /// On the GPU, and how many of them are drawn.
    points: Option<(Stream, u32)>,
    fresh: bool,

    shader: wgpu::ShaderModule,
    layout: wgpu::BindGroupLayout,
    group: wgpu::BindGroup,
    own: wgpu::Buffer,
    space: OnceCell<wgpu::RenderPipeline>,
    veil: OnceCell<wgpu::RenderPipeline>,
    dots: OnceCell<wgpu::RenderPipeline>,
}

const OWN: usize = 80;

/// Leaves the opacity of the picture alone.
fn blend(src: wgpu::BlendFactor, dst: wgpu::BlendFactor) -> wgpu::BlendState {
    let part = |src_factor, dst_factor| wgpu::BlendComponent {
        src_factor,
        dst_factor,
        operation: wgpu::BlendOperation::Add,
    };
    wgpu::BlendState {
        color: part(src, dst),
        alpha: part(wgpu::BlendFactor::Zero, wgpu::BlendFactor::One),
    }
}

impl Sky {
    pub fn new(gpu: &Gpu) -> Self {
        let layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("sky"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: wgpu::BufferSize::new(OWN as u64),
                        },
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
                ],
            });
        let own = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sky"),
            size: OWN as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let arrives = gpu.texture(TABLE.map(|v| v as u32), wgpu::TextureFormat::Rgba8Unorm);
        gpu.write(&arrives, [0; 2], TABLE, &table());
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sky"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: own.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(
                        &arrives.create_view(&Default::default()),
                    ),
                },
            ],
        });
        Self {
            look: SkyLook::default(),
            time: 0.0,
            turn: None,
            list: Vec::new(),
            profile: Profile::default(),
            points: None,
            fresh: true,
            shader: gpu.shader(include_str!("../shaders/sky.wgsl")),
            layout,
            group,
            own,
            space: OnceCell::new(),
            veil: OnceCell::new(),
            dots: OnceCell::new(),
        }
    }

    pub fn set(&mut self, look: SkyLook) {
        self.look = look;
        self.fresh = true;
    }

    /// Seconds since 1970.
    pub fn turn_to(&mut self, time: f64) {
        self.time = time;
    }

    /// How another body stands under the stars.
    pub fn set_turn(&mut self, turn: Option<Turn>) {
        self.turn = turn;
    }

    pub fn set_stars(&mut self, mut list: Vec<Star>) {
        list.sort_by(|a, b| a.magnitude.total_cmp(&b.magnitude));
        self.list = list;
        self.fresh = true;
    }

    /// Haze and stars cost pixels: the weakest devices keep the usual sky.
    fn deep(&self, f: &Frame) -> bool {
        f.view.globe > 0.0
            && f.profile != Profile::Performance
            && (self.look.haze || self.look.stars)
    }

    fn update_points(&mut self, gpu: &Gpu) {
        let n = if self.look.stars {
            let last = limit(self.profile);
            self.list.partition_point(|s| s.magnitude <= last)
        } else {
            0
        };
        if n == 0 {
            self.points = None;
            return;
        }
        let points: Vec<Point> = self.list[..n].iter().map(point).collect();
        let data: &[u8] = bytemuck::cast_slice(&points);
        let mut stream = Stream::new(&gpu.device, wgpu::BufferUsages::VERTEX, data.len() as u64);
        stream.write(&gpu.device, &gpu.queue, data);
        self.points = Some((stream, n as u32));
    }
}

impl Effect for Sky {
    fn rank(&self) -> i32 {
        0
    }

    fn step(&mut self, c: &Context, _: f32) -> Pulse {
        self.fresh |= c.profile != self.profile;
        self.profile = c.profile;
        Pulse::Still
    }

    fn prepare(&mut self, gpu: &Gpu, _: &mut wgpu::CommandEncoder, f: &Frame) {
        if std::mem::take(&mut self.fresh) {
            self.update_points(gpu);
        }
        let deep = self.deep(f);
        let (lng, _) = f.view.camera.center.to_lnglat();
        let (sin, cos) = (sun::sidereal(self.time) + lng).to_radians().sin_cos();
        let on = |v: bool| f32::from(u8::from(v));
        let body = f.view.space.frame.zip(self.turn);
        let axes = body.map(|(frame, t)| t.onto(frame, f.view.axes()));
        let [x, y, z] = axes.unwrap_or_default().map(|a| a.map(|v| v as f32));
        let own: [f32; OWN / 4] = [
            cos as f32,
            sin as f32,
            0.0,
            0.0,
            on(deep && self.look.haze && !f.view.exact()),
            on(self.look.stars),
            if f.profile == Profile::Ultra {
                24.0
            } else {
                14.0
            },
            0.0,
            x[0],
            x[1],
            x[2],
            on(body.is_some()),
            y[0],
            y[1],
            y[2],
            0.0,
            z[0],
            z[1],
            z[2],
            0.0,
        ];
        gpu.queue
            .write_buffer(&self.own, 0, bytemuck::cast_slice(&own));
        let full = |fs, stage, blend| {
            gpu.pipeline(&Paint {
                shader: &self.shader,
                vs: "vs_sky",
                fs,
                buffers: &[],
                own: Some(&self.layout),
                stage,
                depth: Depth::Ignore,
                blend,
            })
        };
        use wgpu::BlendFactor as By;
        if deep {
            self.space.get_or_init(|| {
                full(
                    "fs_space",
                    Stage::Sky,
                    blend(By::SrcAlpha, By::OneMinusSrcAlpha),
                )
            });
        }
        if self.veiled(f) {
            self.veil.get_or_init(|| {
                full(
                    "fs_veil",
                    Stage::Solid,
                    blend(By::One, By::OneMinusSrcAlpha),
                )
            });
        }
        if self.starry(f) {
            self.dots.get_or_init(|| {
                gpu.pipeline(&Paint {
                    shader: &self.shader,
                    vs: "vs_star",
                    fs: "fs_star",
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<Point>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x3],
                    })],
                    own: Some(&self.layout),
                    stage: Stage::Sky,
                    depth: Depth::Ignore,
                    blend: blend(By::SrcAlpha, By::One),
                })
            });
        }
    }

    fn draw(&self, stage: Stage, pass: &mut wgpu::RenderPass, f: &Frame) {
        match stage {
            Stage::Sky if self.deep(f) => {
                let Some(p) = self.space.get() else { return };
                pass.set_pipeline(p);
                pass.set_bind_group(2, &self.group, &[]);
                pass.draw(0..3, 0..1);
                if let (Some(p), Some((points, n)), true) =
                    (self.dots.get(), &self.points, self.starry(f))
                {
                    pass.set_pipeline(p);
                    pass.set_vertex_buffer(0, points.buffer.slice(..));
                    pass.draw(0..6, 0..*n);
                }
            }
            // After the buildings: the night comes for them as well.
            Stage::Solid if self.veiled(f) => {
                let Some(p) = self.veil.get() else { return };
                pass.set_pipeline(p);
                pass.set_bind_group(2, &self.group, &[]);
                pass.draw(0..3, 0..1);
            }
            _ => {}
        }
    }

    fn bytes(&self) -> usize {
        let points = self.points.as_ref().map_or(0, |p| p.0.buffer.size());
        OWN + TABLE[0] * TABLE[1] * 4 + points as usize
    }
}

impl Sky {
    /// The night and the air over the map: a body without air has a light of
    /// its own, see `sunlight.wgsl`.
    fn veiled(&self, f: &Frame) -> bool {
        !f.view.exact() && (f.sun.is_some() || self.look.haze && self.deep(f))
    }

    fn starry(&self, f: &Frame) -> bool {
        self.deep(f) && self.points.is_some() && (self.turn.is_some() || !f.view.exact())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shader_has_the_same_numbers_and_is_valid() {
        let text = include_str!("../shaders/sky.wgsl");
        for (name, v) in [
            ("TOP", TOP),
            ("AIR", AIR),
            ("DUST", DUST),
            ("DUST_DEPTH", DUST_DEPTH),
            ("LOWEST", LOWEST),
        ] {
            assert!(
                text.contains(&format!("const {name}: f32 = {v};")),
                "{name}"
            );
        }
        let [r, g, b] = AIR_DEPTH;
        assert!(text.contains(&format!("AIR_DEPTH = vec3f({r}, {g}, {b})")));
        let whole = crate::shaders::with_common(text);
        if let Err(e) = wgpu::naga::front::wgsl::parse_str(&whole) {
            panic!("{}", e.emit_to_string(&whole));
        }
    }

    #[test]
    fn less_light_comes_from_a_low_sun_and_none_through_the_earth() {
        let t = table();
        let at = |c: f32, row: usize| {
            let i = ((c - LOWEST) / (1.0 - LOWEST) * TABLE[0] as f32) as usize;
            &t[(row * TABLE[0] + i) * 4..][..4]
        };
        let (noon, evening) = (at(0.99, 0), at(0.03, 0));
        assert!(noon[2] > 190 && noon[0] > 235, "{noon:?}");
        assert!(evening[0] > evening[1] && evening[1] > evening[2], "red");
        assert_eq!(at(-0.1, 0)[..3], [0; 3], "night");
        assert!(at(-0.1, TABLE[1] - 1)[0] > 200, "the top is still lit");
    }

    #[test]
    fn stars_are_read_or_refused() {
        assert_eq!(stars(&[0; 7]), None);
        let one = stars(&[0, 128, 0xff, 0x7f, 50, 30]).unwrap()[0];
        assert_eq!((one.ascension, one.declination), (180.0, 90.0));
        assert_eq!((one.magnitude, one.tint), (0.0, 0.0));
    }
}
