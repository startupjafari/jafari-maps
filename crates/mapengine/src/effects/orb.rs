//! Another body on the sky of this one: the Earth over the Moon. Where it
//! stands, how large it is and how much of it is lit come from an ephemeris.

use super::{Context, Effect, Pulse, Stage};
use crate::axes::in_frame;
use crate::camera::View;
use crate::render::{Depth, Frame, Gpu, Paint};
use crate::sun::Sun;
use geocore::Frame as Axes;
use std::cell::OnceCell;

/// A body on the sky, as an ephemeris tells it for the centre of this one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Distant {
    /// The place that has it overhead, true degrees.
    pub lng: f64,
    pub lat: f64,
    /// Its diameter, degrees.
    pub size: f64,
    /// Lit share of its disc, 0..=1.
    pub phase: f64,
    /// Metres from the centre of this body: without it the sky is the same
    /// everywhere.
    pub distance: Option<f64>,
}

/// White clouds and a blue sea from afar: nothing more is known here.
const COLOR: [f32; 4] = [0.72, 0.82, 0.96, 1.0];

/// Smallest radius on the screen, CSS pixels: a smaller one would flicker.
const LEAST: f64 = 1.0;

type V3 = [f64; 3];

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(v: V3) -> V3 {
    let long = dot(v, v).sqrt().max(1e-12);
    v.map(|x| x / long)
}

/// What of `v` is across `to`.
fn across(v: V3, to: V3) -> V3 {
    let k = dot(v, to);
    [0, 1, 2].map(|i| v[i] - to[i] * k)
}

type Numbers = [[f32; 4]; 5];

impl Distant {
    /// Direction and sine of the angular radius from an eye in radii of this
    /// body; `overhead` is the direction for its centre, same axes.
    fn seen(&self, overhead: V3, eye: V3, radius: f64) -> (V3, f64) {
        let sin = (self.size.to_radians() / 2.0).sin();
        let Some(far) = self.distance.map(|d| d / radius).filter(|d| *d > 2.0) else {
            return (overhead, sin);
        };
        let v = [0, 1, 2].map(|i| overhead[i] * far - eye[i]);
        (unit(v), (sin * far / dot(v, v).sqrt()).min(0.9))
    }

    fn numbers(&self, f: &Frame, radius: f64) -> Numbers {
        let frame = f.view.space.frame.unwrap_or(Axes::Main);
        let over = Sun {
            lng: self.lng,
            lat: self.lat,
        };
        let v = in_frame(frame, over.globe());
        let axes = f.view.axes();
        let overhead = axes.map(|a| dot(a, v));
        let r = f.view.radius;
        let e = f.view.eye();
        let (to, sin) = self.seen(overhead, [e[0] / r, e[1] / r, e[2] / r + 1.0], radius);
        // The lit side is towards the Sun.
        let sun = f.sun.map_or([0.0; 3], |s| axes.map(|a| dot(a, s.globe())));
        let mut right = across(sun, to);
        if dot(right, right) < 1e-9 {
            right = across([1.0, 0.0, 0.0], to);
        }
        if dot(right, right) < 1e-9 {
            right = across([0.0, 1.0, 0.0], to);
        }
        let right = unit(right);
        let up = [
            to[1] * right[2] - to[2] * right[1],
            to[2] * right[0] - to[0] * right[2],
            to[0] * right[1] - to[1] * right[0],
        ];
        // Between the eye and the Sun as seen from there.
        let cos = 2.0 * self.phase - 1.0;
        let q = |v: V3, w: f64| [v[0], v[1], v[2], w].map(|v| v as f32);
        [
            q(to, sin.max(LEAST / f.view.distance)),
            q([(1.0 - cos * cos).max(0.0).sqrt(), 0.0, cos], 0.0),
            q(right, 0.0),
            q(up, 0.0),
            COLOR,
        ]
    }
}

pub struct Orb {
    list: Vec<(String, Distant, wgpu::Buffer, wgpu::BindGroup)>,
    /// Of this body, metres.
    radius: f64,
    /// Less while the same body stands beside the globe as a ball.
    pub(crate) opacity: f64,
    shader: wgpu::ShaderModule,
    layout: wgpu::BindGroupLayout,
    pipeline: OnceCell<wgpu::RenderPipeline>,
}

impl Orb {
    pub fn new(gpu: &Gpu, radius: f64) -> Self {
        let layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("orb"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(size_of::<Numbers>() as u64),
                    },
                    count: None,
                }],
            });
        Self {
            list: Vec::new(),
            radius,
            opacity: 1.0,
            shader: gpu.shader(include_str!("../shaders/orb.wgsl")),
            layout,
            pipeline: OnceCell::new(),
        }
    }

    pub(crate) fn holds(&self, id: &str) -> bool {
        self.list.iter().any(|o| o.0 == id)
    }

    /// Names, centres and radii of those on the screen that the globe does not
    /// hide, CSS pixels.
    pub(crate) fn spots(&self, view: &View) -> Vec<(&str, [f64; 3])> {
        if view.globe <= 0.0 || self.opacity < 0.5 {
            return Vec::new();
        }
        let one = |b: &Distant| {
            let frame = view.space.frame.unwrap_or(Axes::Main);
            let over = Sun {
                lng: b.lng,
                lat: b.lat,
            };
            let v = in_frame(frame, over.globe());
            let r = view.radius;
            let eye = view.eye();
            let eye = [eye[0] / r, eye[1] / r, eye[2] / r + 1.0];
            let (to, sin) = b.seen(view.axes().map(|a| dot(a, v)), eye, self.radius);
            let [x, y, w] = view.turned(to);
            let deep = w - view.distance;
            // Beyond the horizon, or beside what the eye sees.
            let along = -dot(eye, to);
            let past = dot(eye, eye) - along * along;
            if deep < 0.05 || along > 0.0 && past < 1.0 {
                return None;
            }
            let k = view.distance / deep;
            Some([
                view.origin[0] + x * k,
                view.origin[1] - y * k,
                (sin * k).max(LEAST),
            ])
        };
        self.list
            .iter()
            .filter_map(|o| Some((o.0.as_str(), one(&o.1)?)))
            .collect()
    }

    /// `None` takes it away. True while anything is left.
    pub fn set(&mut self, gpu: &Gpu, id: &str, b: Option<Distant>) -> bool {
        let old = self.list.iter().position(|o| o.0 == id);
        match (old, b) {
            (Some(i), Some(b)) => self.list[i].1 = b,
            (Some(i), None) => drop(self.list.remove(i)),
            (None, Some(b)) => {
                let own = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("orb"),
                    size: size_of::<Numbers>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("orb"),
                    layout: &self.layout,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: own.as_entire_binding(),
                    }],
                });
                self.list.push((id.to_owned(), b, own, group));
            }
            (None, None) => {}
        }
        !self.list.is_empty()
    }
}

impl Effect for Orb {
    /// Over the stars.
    fn rank(&self) -> i32 {
        1
    }

    fn step(&mut self, _: &Context, _: f32) -> Pulse {
        Pulse::Still
    }

    fn prepare(&mut self, gpu: &Gpu, _: &mut wgpu::CommandEncoder, f: &Frame) {
        if f.view.globe <= 0.0 {
            return;
        }
        for (_, b, own, _) in &self.list {
            let mut n = b.numbers(f, self.radius);
            n[4][3] = self.opacity as f32;
            gpu.queue.write_buffer(own, 0, bytemuck::bytes_of(&n));
        }
        self.pipeline.get_or_init(|| {
            use wgpu::BlendFactor as By;
            let part = |src_factor, dst_factor| wgpu::BlendComponent {
                src_factor,
                dst_factor,
                operation: wgpu::BlendOperation::Add,
            };
            gpu.pipeline(&Paint {
                shader: &self.shader,
                vs: "vs_orb",
                fs: "fs_orb",
                buffers: &[],
                own: Some(&self.layout),
                stage: Stage::Sky,
                depth: Depth::Ignore,
                blend: wgpu::BlendState {
                    color: part(By::SrcAlpha, By::OneMinusSrcAlpha),
                    alpha: part(By::Zero, By::One),
                },
            })
        });
    }

    fn draw(&self, stage: Stage, pass: &mut wgpu::RenderPass, f: &Frame) {
        let (Stage::Sky, Some(p), true) = (stage, self.pipeline.get(), f.view.globe > 0.0) else {
            return;
        };
        pass.set_pipeline(p);
        for (.., group) in &self.list {
            pass.set_bind_group(2, group, &[]);
            pass.draw(0..6, 0..1);
        }
    }

    fn bytes(&self) -> usize {
        self.list.len() * size_of::<Numbers>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EARTH: Distant = Distant {
        lng: 0.0,
        lat: 0.0,
        size: 1.9,
        phase: 0.5,
        distance: Some(384_400_000.0),
    };

    #[test]
    fn it_is_seen_from_the_ground_and_not_from_the_centre() {
        let r = 1_737_400.0;
        // From below it is nearer, from the side it is lower.
        let (to, sin) = EARTH.seen([0.0, 0.0, 1.0], [0.0, 0.0, 1.0], r);
        assert_eq!(to, [0.0, 0.0, 1.0]);
        let flat = (0.95f64).to_radians().sin();
        assert!((sin / flat - 1.0 - r / 384_400_000.0).abs() < 1e-4);
        let (to, _) = EARTH.seen([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], r);
        let down = to[2].asin().to_degrees();
        assert!((down + 0.259).abs() < 0.001, "{down}");
        let far = Distant {
            distance: None,
            ..EARTH
        };
        assert_eq!(far.seen([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], r).0[2], 0.0);
    }

    #[test]
    fn the_shader_is_valid() {
        let whole = crate::shaders::with_common(include_str!("../shaders/orb.wgsl"));
        if let Err(e) = wgpu::naga::front::wgsl::parse_str(&whole) {
            panic!("{}", e.emit_to_string(&whole));
        }
    }
}
