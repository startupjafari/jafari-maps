//! Events in the order of time. All of them are on the GPU from the start, and
//! only the moment that is shown changes: tens of thousands play as smoothly
//! as ten.

use super::parts::{self, Layered, Slots, copies, fit, sized, world};
use super::{Context, Effect, Pulse, Stage};
use crate::camera::World;
use crate::render::{Depth, Frame, Gpu, Paint, Stream};
use bytemuck::{Pod, Zeroable, cast_slice};

#[derive(Clone, Debug, Default)]
pub struct Moments {
    /// Degrees.
    pub points: Vec<[f64; 2]>,
    /// Of every point, in any unit and from any start that `f32` can tell.
    pub times: Vec<f32>,
    /// Diameters, pixels.
    pub widths: Vec<f32>,
    /// Radius of the wave when it happens, pixels; 0: it only appears.
    pub flares: Vec<f32>,
    pub colors: Vec<[u8; 4]>,
    pub order: i32,
}

/// What of them is shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    /// In the unit of the times; what comes later is not drawn.
    pub at: f32,
    /// How long an event flares up.
    pub flare: f32,
    /// What is left of the colours some time later, 0..=1.
    pub rest: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Own {
    offset: [f32; 2],
    size: f32,
    opacity: f32,
    clock: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Spot {
    /// From the anchor, in worlds.
    at: [f32; 2],
    time: f32,
    radius: f32,
    flare: f32,
    color: [u8; 4],
}

struct Layer {
    id: String,
    order: i32,
    opacity: f32,
    moment: Moment,
    anchor: World,
    /// From the west to the east of the anchor, in worlds.
    across: [f64; 2],
    /// In the order of time: what lies above has happened later.
    spots: Vec<Spot>,
    buffer: Option<Stream>,
    fresh: bool,
    slots: Slots<Own>,
}

pub struct Timed {
    layers: Vec<Layer>,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    still: bool,
}

impl Layer {
    /// So many have happened by now: the others need no vertices.
    fn begun(&self) -> usize {
        self.spots.partition_point(|s| s.time <= self.moment.at)
    }
}

fn spots(data: &Moments) -> (World, [f64; 2], Vec<Spot>) {
    let all: Vec<World> = data.points.iter().map(|p| world(p[0], p[1])).collect();
    let anchor = all.first().copied().unwrap_or(World { x: 0.5, y: 0.5 });
    let mut across = [0f64; 2];
    let mut out: Vec<Spot> = all
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let x = w.x - anchor.x;
            across = [across[0].min(x), across[1].max(x)];
            Spot {
                at: [x as f32, (w.y - anchor.y) as f32],
                time: data.times[i],
                radius: data.widths[i] / 2.0,
                flare: data.flares[i],
                color: data.colors[i],
            }
        })
        .collect();
    out.sort_by(|a, b| a.time.total_cmp(&b.time));
    (anchor, across, out)
}

impl Timed {
    pub fn new(gpu: &Gpu) -> Self {
        let layout = Slots::<Own>::layout(gpu, 0);
        let shader = parts::shader(gpu, include_str!("../shaders/moments.wgsl"));
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32, 2 => Unorm8x4];
        let pipeline = gpu.pipeline(&Paint {
            shader: &shader,
            vs: "vs_moment",
            fs: "fs_moment",
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<Spot>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &attributes,
            })],
            own: Some(&layout),
            stage: Stage::Above,
            depth: Depth::Ignore,
            blend: wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
        });
        Self {
            layers: Vec::new(),
            layout,
            pipeline,
            still: false,
        }
    }

    /// The same id again replaces the events and keeps the moment and the
    /// opacity. Every list has an entry for every point.
    pub fn set(&mut self, gpu: &Gpu, id: &str, data: &Moments) {
        let old = self.layers.iter().position(|l| l.id == id);
        let old = old.map(|i| self.layers.remove(i));
        let (anchor, across, spots) = spots(data);
        let layer = Layer {
            id: id.to_owned(),
            order: data.order,
            opacity: old.as_ref().map_or(1.0, |l| l.opacity),
            // Until a moment is told all of it is there.
            moment: old.as_ref().map_or(
                Moment {
                    at: f32::MAX,
                    flare: 1.0,
                    rest: 1.0,
                },
                |l| l.moment,
            ),
            anchor,
            across,
            spots,
            buffer: None,
            fresh: true,
            slots: Slots::new(gpu, &self.layout, &[]),
        };
        let i = self.layers.partition_point(|l| l.order <= layer.order);
        self.layers.insert(i, layer);
    }

    /// Whether that changes the picture.
    pub fn show(&mut self, id: &str, m: Moment) -> bool {
        let mut any = false;
        for l in self.layers.iter_mut().filter(|l| l.id == id) {
            any |= l.moment != m;
            l.moment = m;
        }
        any
    }
}

impl Layered for Timed {
    fn remove(&mut self, id: &str) {
        self.layers.retain(|l| l.id != id);
    }

    fn is_empty(&self) -> bool {
        self.layers.is_empty()
    }

    fn set_opacity(&mut self, id: &str, opacity: f32) {
        for l in self.layers.iter_mut().filter(|l| l.id == id) {
            l.opacity = opacity.clamp(0.0, 1.0);
        }
    }
}

impl Effect for Timed {
    fn rank(&self) -> i32 {
        50
    }

    /// The host leads the time: nothing moves by itself.
    fn step(&mut self, c: &Context, _: f32) -> Pulse {
        self.still = c.reduced_motion;
        Pulse::Still
    }

    fn prepare(&mut self, gpu: &Gpu, _: &mut wgpu::CommandEncoder, f: &Frame) {
        for l in &mut self.layers {
            if std::mem::take(&mut l.fresh) {
                fit(
                    gpu,
                    &mut l.buffer,
                    wgpu::BufferUsages::VERTEX,
                    cast_slice(&l.spots),
                );
            }
            let m = l.moment;
            let own = |o: [f64; 2]| Own {
                offset: o.map(|v| v as f32),
                size: f.view.world_size as f32,
                opacity: l.opacity,
                clock: [
                    m.at,
                    m.flare.max(1e-3),
                    m.rest,
                    f32::from(u8::from(self.still)),
                ],
            };
            let all = copies(f.view, l.anchor, l.across);
            l.slots.write(gpu, all.into_iter().map(own));
        }
    }

    fn draw(&self, stage: Stage, pass: &mut wgpu::RenderPass, _: &Frame) {
        if stage != Stage::Above {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        for l in &self.layers {
            let (Some(b), n) = (&l.buffer, l.begun() as u32) else {
                continue;
            };
            if n == 0 || l.opacity <= 0.0 {
                continue;
            }
            pass.set_vertex_buffer(0, b.buffer.slice(..));
            l.slots.each(pass, |pass| pass.draw(0..6, 0..n));
        }
    }

    fn bytes(&self) -> usize {
        let of = |l: &Layer| sized(&[&l.buffer]) + l.slots.bytes();
        self.layers.iter().map(of).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_latest_lie_above_and_the_anchor_is_near() {
        let data = Moments {
            points: vec![[71.0, 51.0], [179.0, -20.0], [-170.0, 10.0]],
            times: vec![30.0, 10.0, 20.0],
            widths: vec![4.0, 6.0, 8.0],
            flares: vec![0.0; 3],
            colors: vec![[1; 4], [2; 4], [3; 4]],
            order: 0,
        };
        let (anchor, across, spots) = spots(&data);
        assert_eq!(
            spots.iter().map(|s| s.color[0]).collect::<Vec<_>>(),
            [2, 3, 1]
        );
        assert_eq!(spots[0].radius, 3.0);
        for (s, p) in spots
            .iter()
            .zip([[179.0, -20.0], [-170.0, 10.0], [71.0, 51.0]])
        {
            let w = world(p[0], p[1]);
            assert!((anchor.x + f64::from(s.at[0]) - w.x).abs() < 1e-7);
            assert!((anchor.y + f64::from(s.at[1]) - w.y).abs() < 1e-7);
            assert!(
                across[0] <= f64::from(s.at[0]) + 1e-7 && across[1] >= f64::from(s.at[0]) - 1e-7
            );
        }
    }
}
