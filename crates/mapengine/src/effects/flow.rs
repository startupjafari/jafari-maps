//! Flows: lines and arcs of great circles with light that runs along them.
//! The geometry is made once; the motion is a few numbers for every frame.

use super::parts::{
    self, Floors, Hit, Layered, Slots, copies, fit, floor, level, same, sized, stale, world,
};
use super::{Context, Effect, Profile, Pulse, Stage};
use crate::camera::{TILE_SIZE, View, World};
use crate::render::{Depth, Frame, Gpu, Paint, Stream};
use bytemuck::{Pod, Zeroable, cast_slice};
use std::cell::RefCell;
use std::f64::consts::PI;
use wgpu::BufferUsages;

const EARTH: f64 = 6_371_008.8;
/// Pixels between two lights at a whole zoom; at the next one there is
/// another between them.
const PERIOD: f64 = 180.0;
/// Deeper the lights are farther apart: `f32` has no more digits for them.
const FINEST: f64 = 15.0;
/// Different speeds of one overlay.
const LEVELS: usize = 16;
/// Lines are divided so that they follow the ground and the globe: into so
/// many parts for a whole overlay, if they are no longer than `LONGEST`.
const PARTS: f64 = 40_000.0;
const LONGEST: f64 = 1.0 / 128.0;
const SHORTEST: f64 = 1.0 / 32_768.0;

#[derive(Clone, Debug, Default)]
pub struct Flows {
    /// Degrees.
    pub lines: Vec<Vec<[f64; 2]>>,
    /// Every part of a line is an arc of a great circle.
    pub arc: bool,
    /// Of an arc, as a share of its length.
    pub height: f64,
    /// Lists have one entry for every line.
    pub widths: Vec<f32>,
    pub colors: Vec<[u8; 4]>,
    /// Pixels a second.
    pub speeds: Vec<f32>,
    pub outline: Option<([f32; 4], f32)>,
    pub order: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Own {
    offset: [f32; 2],
    scale: f32,
    opacity: f32,
    outline: [f32; 4],
    size: [f32; 4],
    phases: [f32; LEVELS],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Point {
    /// From the anchor, worlds; metres above the ground; way from the start.
    pos: [f32; 4],
    /// Ground, metres; width; whole way; number of the line.
    more: [f32; 4],
    color: [u8; 4],
    /// Speed, phase.
    kind: [u8; 4],
}

/// One point of a line as it is on the flat map, without its anchor.
struct Place {
    at: World,
    metres: f32,
    way: f64,
}

struct Layer {
    id: String,
    data: Flows,
    opacity: f32,
    lines: Vec<Vec<Place>>,
    /// Fastest, px/s.
    top: f64,
    /// Ways of the lights by speed, worlds.
    gone: [f64; LEVELS],
    anchor: World,
    across: [f64; 2],
    down: [f64; 2],
    points: Vec<Point>,
    floors: Floors,
    /// Made before the first frame, like all that follows.
    slots: Option<Slots<Own>>,
    buffer: Option<Stream>,
    /// Points on the screen, by copies of the world: the pointer asks again
    /// and again while the map rests.
    seen: RefCell<Option<Seen>>,
}

type Seen = (View, Vec<([f64; 2], Vec<Option<[f32; 2]>>)>);

fn vector([lng, lat]: [f64; 2]) -> [f64; 3] {
    let (sin, cos) = lat.to_radians().sin_cos();
    let (y, x) = lng.to_radians().sin_cos();
    [cos * x, cos * y, sin]
}

/// `x` of the same place next to `to`.
fn near(x: f64, to: f64) -> f64 {
    x - (x - to).round()
}

fn push(line: &mut Vec<Place>, mut at: World, metres: f64) {
    let way = match line.last() {
        Some(p) => {
            at.x = near(at.x, p.at.x);
            p.way + (at.x - p.at.x).hypot(at.y - p.at.y)
        }
        None => 0.0,
    };
    if line.last().is_none_or(|p| way > p.way) {
        line.push(Place {
            at,
            metres: metres as f32,
            way,
        });
    }
}

fn arc(line: &mut Vec<Place>, a: [f64; 2], b: [f64; 2], height: f64) {
    let (p, q) = (vector(a), vector(b));
    let dot = p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
    let angle = dot.clamp(-1.0, 1.0).acos();
    let sin = angle.sin();
    let n = 28 + (angle / PI * 68.0) as usize;
    for i in 0..=n {
        let t = i as f64 / n as f64;
        // Between opposite places every way is as good: over the pole.
        let v = if angle > PI - 1e-4 {
            let h = [0.0, 0.0, (t * PI).sin()];
            let c = (t * PI).cos();
            [p[0] * c + h[0], p[1] * c + h[1], p[2] * c + h[2]]
        } else if sin < 1e-9 {
            p
        } else {
            let (u, w) = (((1.0 - t) * angle).sin() / sin, (t * angle).sin() / sin);
            [0, 1, 2].map(|i| p[i] * u + q[i] * w)
        };
        let lng = v[1].atan2(v[0]).to_degrees();
        let lat = v[2].atan2(v[0].hypot(v[1])).to_degrees();
        push(
            line,
            world(lng, lat),
            height * angle * EARTH * 4.0 * t * (1.0 - t),
        );
    }
}

fn lines(data: &Flows) -> Vec<Vec<Place>> {
    if data.arc {
        let of = |l: &Vec<[f64; 2]>| {
            let mut out = Vec::new();
            for p in l.windows(2) {
                arc(&mut out, p[0], p[1], data.height);
            }
            out
        };
        return data.lines.iter().map(of).collect();
    }
    let worlds: Vec<Vec<World>> = data
        .lines
        .iter()
        .map(|l| {
            let mut out: Vec<World> = Vec::with_capacity(l.len());
            for p in l {
                let mut w = world(p[0], p[1]);
                w.x = near(w.x, out.last().map_or(w.x, |o| o.x));
                out.push(w);
            }
            out
        })
        .collect();
    let long = |a: &World, b: &World| (b.x - a.x).hypot(b.y - a.y);
    let whole: f64 = worlds
        .iter()
        .flat_map(|l| l.windows(2).map(|p| long(&p[0], &p[1])))
        .sum();
    let step = (whole / PARTS).clamp(SHORTEST, LONGEST);
    let of = |l: &Vec<World>| {
        let mut out = Vec::with_capacity(l.len());
        if let Some(p) = l.first() {
            push(&mut out, *p, 0.0);
        }
        for p in l.windows(2) {
            let n = (long(&p[0], &p[1]) / step).ceil().max(1.0) as usize;
            for i in 1..=n {
                let t = i as f64 / n as f64;
                let at = World {
                    x: p[0].x + (p[1].x - p[0].x) * t,
                    y: p[0].y + (p[1].y - p[0].y) * t,
                };
                push(&mut out, at, 0.0);
            }
        }
        out
    };
    worlds.iter().map(of).collect()
}

impl Layer {
    fn build(&mut self, view: &View) {
        self.seen.take();
        self.anchor = view.camera.center;
        self.points.clear();
        (self.across, self.down) = ([f64::MAX, f64::MIN], [f64::MAX, f64::MIN]);
        for (i, l) in self.lines.iter().enumerate() {
            let (Some(first), Some(last)) = (l.first(), l.last()) else {
                continue;
            };
            // The number separates neighbours in the list, and no two lights
            // of neighbours go side by side.
            let number = i as f32;
            let phase = (i as f64 * 0.618_034).fract();
            let speed = self.speed(i);
            let kind = [speed as u8, (phase * 255.0) as u8, 0, 0];
            let dx = near(first.at.x, self.anchor.x) - first.at.x - self.anchor.x;
            let start = self.points.len();
            for p in l {
                let (x, y) = (p.at.x + dx, p.at.y - self.anchor.y);
                self.across = [self.across[0].min(x), self.across[1].max(x)];
                self.down = [self.down[0].min(p.at.y), self.down[1].max(p.at.y)];
                self.points.push(Point {
                    pos: [x as f32, y as f32, p.metres, p.way as f32],
                    more: [0.0, self.data.widths[i], last.way as f32, number],
                    color: self.data.colors[i],
                    kind,
                });
            }
            // Points that only close the list have numbers of nobody.
            let mut end = self.points[start];
            end.more[3] = -1.0;
            if start == 0 {
                self.points.insert(0, end);
            }
            self.points.push(end);
        }
    }

    fn speed(&self, i: usize) -> usize {
        if self.top <= 0.0 {
            return 0;
        }
        let v = f64::from(self.data.speeds[i]) / self.top * (LEVELS - 1) as f64;
        if v <= 0.0 {
            0
        } else {
            (v.round() as usize).max(1)
        }
    }

    fn settle(&mut self, view: &View) {
        self.seen.take();
        for p in &mut self.points {
            let at = World {
                x: self.anchor.x + f64::from(p.pos[0]),
                y: self.anchor.y + f64::from(p.pos[1]),
            };
            p.more[0] = floor(view, at) as f32;
        }
    }

    fn look(&self, view: &View) -> Seen {
        let ppm = 1.0 / view.meters_per_pixel();
        let of = |o: [f64; 2]| {
            let place = |p: &Point| {
                let (x, y) = (f64::from(p.pos[0]), f64::from(p.pos[1]));
                let local = [o[0] + x * view.world_size, o[1] + y * view.world_size];
                let s = view.project_raised(local, f64::from(p.pos[2]) * ppm)?;
                Some([s[0] as f32, s[1] as f32])
            };
            (o, self.points.iter().map(place).collect())
        };
        let all = copies(view, self.anchor, self.across);
        (view.clone(), all.into_iter().map(of).collect())
    }

    fn at(&self, view: &View, at: [f64; 2], radius: f64) -> Vec<Hit> {
        let mut best: Vec<Option<(f32, World)>> = vec![None; self.lines.len()];
        let mut seen = self.seen.borrow_mut();
        if seen.as_ref().is_none_or(|s| !same(&s.0, view)) {
            *seen = Some(self.look(view));
        }
        let at = at.map(|v| v as f32);
        for (o, places) in seen.iter().flat_map(|s| &s.1) {
            let pairs = self.points.windows(2).zip(places.windows(2));
            for (p, s) in pairs {
                let (&[Some(a), Some(b)], number) = (s, p[0].more[3]) else {
                    continue;
                };
                if number < 0.0 || number != p[1].more[3] {
                    continue;
                }
                let d = [b[0] - a[0], b[1] - a[1]];
                let t = ((at[0] - a[0]) * d[0] + (at[1] - a[1]) * d[1])
                    / (d[0] * d[0] + d[1] * d[1]).max(1e-9);
                let t = t.clamp(0.0, 1.0);
                let far = (a[0] + d[0] * t - at[0]).hypot(a[1] + d[1] * t - at[1]);
                let i = number as usize;
                if far <= radius as f32 + p[0].more[1] / 2.0 && best[i].is_none_or(|b| far < b.0) {
                    let [x, y] = [0, 1].map(|n| {
                        let v = p[0].pos[n] + (p[1].pos[n] - p[0].pos[n]) * t;
                        o[n] + f64::from(v) * view.world_size
                    });
                    best[i] = Some((far, view.world([x, y])));
                }
            }
        }
        best.into_iter()
            .enumerate()
            .rev()
            .filter_map(|(i, b)| {
                let line = &self.lines[i];
                let end = |f: fn(f64, f64) -> f64| {
                    line.iter().fold(line[0].at, |a, p| World {
                        x: f(a.x, p.at.x),
                        y: f(a.y, p.at.y),
                    })
                };
                let hit = Hit {
                    overlay: self.id.clone(),
                    index: i as u32,
                    at: b?.1,
                    min: end(f64::min),
                    max: end(f64::max),
                };
                Some(hit)
            })
            .collect()
    }
}

pub struct Flow {
    layers: Vec<Layer>,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    /// Nothing moves: the lines show their direction by arrows.
    still: bool,
}

impl Flow {
    pub fn new(gpu: &Gpu) -> Self {
        let layout = Slots::<Own>::layout(gpu, 0);
        let shader = parts::shader(gpu, include_str!("../shaders/flow.wgsl"));
        let before = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4];
        let a =
            wgpu::vertex_attr_array![2 => Float32x4, 3 => Float32x4, 4 => Unorm8x4, 5 => Unorm8x4];
        let b = wgpu::vertex_attr_array![6 => Float32x4, 7 => Float32x4];
        let after = wgpu::vertex_attr_array![8 => Float32x4, 9 => Float32x4];
        let buffer = |attributes| {
            Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<Point>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes,
            })
        };
        let pipeline = gpu.pipeline(&Paint {
            shader: &shader,
            vs: "vs_flow",
            fs: "fs_flow",
            buffers: &[buffer(&before), buffer(&a), buffer(&b), buffer(&after)],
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

    /// The same id again replaces the lines and keeps the opacity.
    pub fn set(&mut self, view: &View, id: &str, mut data: Flows) {
        let old = self.layers.iter().position(|l| l.id == id);
        let old = old.map(|i| self.layers.remove(i));
        let n = data.lines.len();
        data.widths.resize(n, 3.0);
        data.colors.resize(n, [0; 4]);
        data.speeds.resize(n, 0.0);
        let top = data.speeds.iter().fold(0f32, |a, v| a.max(*v));
        let mut layer = Layer {
            id: id.to_owned(),
            opacity: old.as_ref().map_or(1.0, |l| l.opacity),
            lines: lines(&data),
            top: f64::from(top),
            // Lights go on from where they are.
            gone: old.map_or([0.0; LEVELS], |l| l.gone),
            anchor: World::default(),
            across: [0.0; 2],
            down: [0.0; 2],
            points: Vec::new(),
            floors: Floors::default(),
            slots: None,
            buffer: None,
            seen: RefCell::default(),
            data,
        };
        layer.build(view);
        if layer.floors.changed(view) {
            layer.settle(view);
        }
        let i = self
            .layers
            .partition_point(|l| l.data.order <= layer.data.order);
        self.layers.insert(i, layer);
    }

    /// Lines near a place of the screen, the topmost first.
    pub fn at(&self, view: &View, at: [f64; 2], radius: f64) -> Vec<Hit> {
        let shown = self.layers.iter().rev().filter(|l| l.opacity > 0.0);
        shown.flat_map(|l| l.at(view, at, radius)).collect()
    }
}

/// Way between two lights, worlds, and how far those between them have come up.
fn period(zoom: f64) -> (f64, f64) {
    let z = zoom.clamp(0.0, FINEST);
    let up = if zoom >= FINEST { 0.0 } else { z.fract() };
    (PERIOD / TILE_SIZE / z.floor().exp2(), up)
}

impl Layered for Flow {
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

impl Effect for Flow {
    fn rank(&self) -> i32 {
        50
    }

    fn step(&mut self, c: &Context, _: f32) -> Pulse {
        self.still = c.reduced_motion || c.profile == Profile::Performance;
        let mut moves = false;
        // All shorter periods go into this one.
        let around = 2.0 * period(0.0).0;
        for l in &mut self.layers {
            let step = l.top / (LEVELS - 1) as f64 * f64::from(c.ambient) / 1000.0;
            for (i, g) in l.gone.iter_mut().enumerate() {
                *g = (*g + i as f64 * step / c.view.world_size) % around;
            }
            let seen = level(c.view, l.down) && !copies(c.view, l.anchor, l.across).is_empty();
            moves |= l.top > 0.0 && l.opacity > 0.0 && seen;
        }
        if moves && !self.still {
            Pulse::Ambient
        } else {
            Pulse::Still
        }
    }

    fn prepare(&mut self, gpu: &Gpu, _: &mut wgpu::CommandEncoder, f: &Frame) {
        for l in &mut self.layers {
            let moved = stale(f.view, l.anchor);
            if moved {
                l.build(f.view);
            }
            let ground = l.floors.changed(f.view);
            if ground || moved && f.view.ground().is_some() {
                l.settle(f.view);
            }
            if ground || moved || l.buffer.is_none() {
                fit(
                    gpu,
                    &mut l.buffer,
                    BufferUsages::VERTEX,
                    cast_slice(&l.points),
                );
            }
            let (outline, width) = l.data.outline.unwrap_or_default();
            let (way, up) = period(f.view.camera.zoom);
            let own = |o: [f64; 2]| Own {
                offset: o.map(|v| v as f32),
                scale: f.view.world_size as f32,
                opacity: l.opacity,
                outline,
                size: [
                    width,
                    way as f32,
                    up as f32,
                    f32::from(u8::from(self.still)),
                ],
                phases: l.gone.map(|g| (g / (2.0 * way)).fract() as f32),
            };
            let all = copies(f.view, l.anchor, l.across);
            let slots = &mut l.slots;
            slots
                .get_or_insert_with(|| Slots::new(gpu, &self.layout, &[]))
                .write(gpu, all.into_iter().map(own));
        }
    }

    fn draw(&self, stage: Stage, pass: &mut wgpu::RenderPass, _: &Frame) {
        if stage != Stage::Above {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        let size = size_of::<Point>() as u64;
        for l in self.layers.iter().filter(|l| l.opacity > 0.0) {
            let n = l.points.len().checked_sub(3);
            let (Some(b), Some(slots), Some(n)) = (&l.buffer, &l.slots, n) else {
                continue;
            };
            for i in 0..4 {
                pass.set_vertex_buffer(i, b.buffer.slice(u64::from(i) * size..));
            }
            slots.each(pass, |pass| pass.draw(0..6, 0..n as u32));
        }
    }

    fn bytes(&self) -> usize {
        self.layers
            .iter()
            .map(|l| l.slots.as_ref().map_or(0, Slots::bytes) + sized(&[&l.buffer]))
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(points: Vec<[f64; 2]>, arc: bool) -> Vec<Place> {
        let all = lines(&Flows {
            lines: vec![points],
            arc,
            height: 0.2,
            ..Flows::default()
        });
        all.into_iter().next().unwrap()
    }

    #[test]
    fn an_arc_is_the_shortest_way() {
        let (a, b) = ([76.9, 43.2], [-74.0, 40.7]);
        let l = one(vec![a, b], true);
        let ends = [l[0].at.to_lnglat(), l[l.len() - 1].at.to_lnglat()];
        assert!((ends[0].0 - a[0]).abs() < 1e-6 && (ends[0].1 - a[1]).abs() < 1e-6);
        assert!((ends[1].0.rem_euclid(360.0) - 286.0).abs() < 1e-6);
        let top = l.iter().map(|p| p.at.to_lnglat().1).fold(0.0, f64::max);
        assert!(top > 70.0, "over the north: {top}");
        assert!(l.windows(2).all(|w| w[1].way > w[0].way));
        // About 10 300 km of way, a fifth of it high.
        let high = l.iter().map(|p| p.metres).fold(0.0, f32::max);
        assert!((1.9e6..2.3e6).contains(&high), "{high}");
        assert!(l[0].metres == 0.0 && l[l.len() - 1].metres.abs() < 1.0);
    }

    #[test]
    fn odd_arcs_have_no_odd_numbers() {
        for l in [
            vec![[0.0, 0.0], [180.0, 0.0]],
            vec![[10.0, 50.0], [-170.0, -50.0]],
            vec![[0.0, 90.0], [0.0, -90.0]],
            vec![[5.0, 5.0], [5.0, 5.0]],
            vec![[5.0, 5.0]],
            vec![],
        ] {
            for arc in [true, false] {
                for p in one(l.clone(), arc) {
                    assert!(p.at.x.is_finite() && p.at.y.is_finite(), "{l:?}");
                    assert!(p.metres.is_finite() && p.way.is_finite(), "{l:?}");
                }
            }
        }
    }

    #[test]
    fn a_line_goes_the_short_way_over_the_180th_meridian() {
        let l = one(vec![[170.0, 10.0], [-170.0, 10.0], [-160.0, 10.0]], false);
        assert!((l[l.len() - 1].way - 30.0 / 360.0).abs() < 1e-9);
    }
}
