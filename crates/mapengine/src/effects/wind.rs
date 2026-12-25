//! Wind: particles that a field of speeds carries along, or arrows when
//! nothing may move. All of it is computed on the processor, so it looks the
//! same on the plane, on the globe and with WebGL 2.

use super::parts::{self, Slots, fit, floor, same, sized};
use super::{Context, Effect, Profile, Pulse, Stage};
use crate::camera::{Camera, View, World};
use crate::render::{Depth, Frame, Gpu, Paint, Stream};
use crate::style::Theme;
use bytemuck::{Pod, Zeroable, cast_slice};
use wgpu::BufferUsages;

/// Pixels a second for one metre a second, at every zoom.
pub const PACE: f64 = 8.0;
/// Length of an arrow for one metre a second.
pub const ARROW: f64 = 2.5;
const ARROWS: [f64; 2] = [7.0, 46.0];
/// Pixels between arrows, at least.
const GRID: f64 = 60.0;
/// Of a field.
pub const LARGEST: usize = 2048;
/// Stronger wind is a mistake in the data, m/s.
const STORM: f32 = 150.0;
/// Pixels of a window that gets all particles of the profile.
const WINDOW: f64 = 1440.0 * 900.0;
/// Between two places of a tail, ms.
const TICK: f32 = 160.0;
const TAIL: usize = 6;
/// Life of a particle, ms.
const LIFE: [f32; 2] = [2400.0, 5600.0];
const FADE: f32 = 350.0;

/// Speeds on a grid of longitudes and latitudes, its outer points on the
/// bounds, rows from the north.
#[derive(Clone, Debug)]
pub struct Field {
    /// West, south, east, north; east may be more than 180.
    bounds: [f64; 4],
    columns: usize,
    rows: usize,
    /// To the east and to the north, m/s; `NaN`: no data.
    speeds: Vec<[f32; 2]>,
}

impl Field {
    /// `None` when the numbers do not fit together.
    pub fn new(
        bounds: [f64; 4],
        columns: usize,
        rows: usize,
        east: &[f32],
        north: &[f32],
    ) -> Option<Self> {
        let [w, s, e, n] = bounds;
        let size = 2..=LARGEST;
        let good = bounds.iter().all(|v| v.is_finite())
            && (-540.0..=540.0).contains(&w)
            && w < e
            && e - w <= 360.0
            && s < n
            && s >= -90.0
            && n <= 90.0
            && size.contains(&columns)
            && size.contains(&rows)
            && east.len() == columns * rows
            && north.len() == east.len();
        let known = |(u, v): (&f32, &f32)| {
            let ok = |v: f32| v.abs() <= STORM;
            if ok(*u) && ok(*v) {
                [*u, *v]
            } else {
                [f32::NAN; 2]
            }
        };
        good.then(|| Self {
            bounds,
            columns,
            rows,
            speeds: east.iter().zip(north).map(known).collect(),
        })
    }

    /// Bilinear, as the server answers for a point; `None` outside and next
    /// to a gap.
    pub fn at(&self, lng: f64, lat: f64) -> Option<[f64; 2]> {
        let [w, s, e, n] = self.bounds;
        let x = (lng - w).rem_euclid(360.0) / (e - w) * (self.columns - 1) as f64;
        let y = (n - lat) / (n - s) * (self.rows - 1) as f64;
        if !(0.0..=(self.columns - 1) as f64).contains(&x)
            || !(0.0..=(self.rows - 1) as f64).contains(&y)
        {
            return None;
        }
        let (i, j) = (
            (x as usize).min(self.columns - 2),
            (y as usize).min(self.rows - 2),
        );
        let (tx, ty) = (x - i as f64, y - j as f64);
        let mut out = [0.0; 2];
        for (di, dj, k) in [
            (0, 0, (1.0 - tx) * (1.0 - ty)),
            (1, 0, tx * (1.0 - ty)),
            (0, 1, (1.0 - tx) * ty),
            (1, 1, tx * ty),
        ] {
            // A corner without weight may be a gap.
            if k > 0.0 {
                let v = self.speeds[(j + dj) * self.columns + i + di];
                out[0] += k * f64::from(v[0]);
                out[1] += k * f64::from(v[1]);
            }
        }
        (out[0] + out[1]).is_finite().then_some(out)
    }

    fn bytes(&self) -> usize {
        self.speeds.len() * size_of::<[f32; 2]>()
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Own {
    color: [f32; 4],
    size: [f32; 4],
}

/// A straight part of a tail or an arrow.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Part {
    /// Local pixels.
    ab: [f32; 4],
    heights: [f32; 2],
    /// Opacity at both ends, more width.
    look: [u8; 4],
}

#[derive(Clone, Copy, Default)]
struct Particle {
    /// The head, then where it has been; `x` goes on beyond the world.
    trail: [World; TAIL + 1],
    /// Ground there, metres.
    floors: [f32; TAIL + 1],
    age: f32,
    life: f32,
    /// m/s.
    speed: f32,
    zoom: f32,
}

pub struct Wind {
    field: Field,
    /// What was shown before, and how much of the new field is.
    old: Option<Field>,
    share: f32,
    /// ms of the change.
    slow: f32,
    color: Option<[f32; 4]>,
    density: f64,
    ink: [f32; 4],

    particles: Vec<Particle>,
    /// Since the last tick, ms.
    since: f32,
    /// Part of the screen with wind on it, and what it was found for.
    part: f64,
    found: Option<View>,
    /// Longitude of the camera, worlds: it jumps at the 180th meridian.
    middle: f64,
    dice: u64,
    /// The view that the particles are spread over.
    spread: Option<Camera>,
    parts: Vec<Part>,
    /// Arrows have been laid out for the view `found`.
    still: bool,

    pipeline: wgpu::RenderPipeline,
    slots: Slots<Own>,
    buffer: Option<Stream>,
}

impl Wind {
    pub fn new(gpu: &Gpu, field: Field) -> Self {
        let layout = Slots::<Own>::layout(gpu, 0);
        let shader = parts::shader(gpu, include_str!("../shaders/wind.wgsl"));
        let pipeline = gpu.pipeline(&Paint {
            shader: &shader,
            vs: "vs_wind",
            fs: "fs_wind",
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<Part>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x2, 2 => Unorm8x4],
            })],
            own: Some(&layout),
            stage: Stage::Above,
            depth: Depth::Test,
            blend: wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
        });
        Self {
            field,
            old: None,
            share: 1.0,
            slow: 0.0,
            color: None,
            density: 1.0,
            ink: [0.0; 4],
            particles: Vec::new(),
            since: 0.0,
            part: 0.0,
            found: None,
            middle: 0.0,
            spread: None,
            dice: 0x9E37_79B9_7F4A_7C15,
            parts: Vec::new(),
            still: false,
            slots: Slots::new(gpu, &layout, &[]),
            pipeline,
            buffer: None,
        }
    }

    /// Another field, for example of the next hour, in `ms`.
    pub fn change(&mut self, field: Field, ms: f32) {
        // In the middle of a change the nearer one is left.
        let shown = std::mem::replace(&mut self.field, field);
        if self.share >= 0.5 {
            self.old = Some(shown);
        }
        self.share = 0.0;
        self.slow = ms.max(0.0);
        self.found = None;
    }

    /// `None`: a colour that suits the theme.
    pub fn look(&mut self, color: Option<[f32; 4]>, density: f64) {
        self.color = color;
        self.density = density.clamp(0.1, 3.0);
        self.found = None;
    }

    fn at(&self, w: World) -> Option<[f64; 2]> {
        let (lng, lat) = w.to_lnglat();
        let new = self.field.at(lng, lat);
        let Some(old) = self.old.as_ref() else {
            return new;
        };
        let k = f64::from(self.share);
        match (old.at(lng, lat), new) {
            (Some(a), Some(b)) => Some([0, 1].map(|i| a[i] + (b[i] - a[i]) * k)),
            (a, b) => {
                if k < 0.5 {
                    a
                } else {
                    b
                }
            }
        }
    }

    fn random(&mut self) -> f64 {
        // Marsaglia, "Xorshift RNGs", 2003.
        self.dice ^= self.dice << 13;
        self.dice ^= self.dice >> 7;
        self.dice ^= self.dice << 17;
        (self.dice >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Where the wind takes a place in some seconds.
    fn carried(view: &View, w: World, [u, v]: [f64; 2], seconds: f64) -> World {
        // On the globe degrees are shorter near the poles.
        let longer = if view.globe > 0.0 {
            let t = (std::f64::consts::PI * (1.0 - 2.0 * w.y)).cosh();
            1.0 + (view.cos_lat * t - 1.0) * view.globe
        } else {
            1.0
        };
        let k = PACE * seconds / view.world_size * longer.min(20.0);
        World {
            x: w.x + u * k,
            y: w.y - v * k,
        }
    }

    /// Ground at a place of the screen, not the relief: that takes long and
    /// does not matter for a random place.
    fn ground(view: &View, s: [f64; 2]) -> Option<World> {
        let p = if view.ground().is_some() {
            view.unproject_plane(s, 0.0)
        } else {
            view.unproject_local(s)
        };
        p.filter(|p| p[0].hypot(p[1]) < view.distance * crate::camera::FAR)
            .map(|p| view.world(p))
    }

    /// How much of the screen has wind on it.
    fn explore(&mut self, view: &View) {
        const SIDE: [usize; 2] = [16, 12];
        let mut n = 0;
        for i in 0..SIDE[0] * SIDE[1] {
            let s = [
                ((i % SIDE[0]) as f64 + 0.5) / SIDE[0] as f64 * view.viewport.width,
                ((i / SIDE[0]) as f64 + 0.5) / SIDE[1] as f64 * view.viewport.height,
            ];
            n += u32::from(Self::ground(view, s).is_some_and(|w| self.at(w).is_some()));
        }
        self.part = f64::from(n) / (SIDE[0] * SIDE[1]) as f64;
    }

    fn born(&mut self, view: &View) -> Option<Particle> {
        let s = [
            self.random() * view.viewport.width,
            self.random() * view.viewport.height,
        ];
        let mut w = Self::ground(view, s)?;
        let mut v = self.at(w)?;
        let mut p = Particle {
            speed: v[0].hypot(v[1]) as f32,
            ..Particle::default()
        };
        // It has already come a little way: its tail is there at once, but
        // not over the edge of what is known.
        for i in 0..=TAIL {
            p.trail[i] = w;
            p.floors[i] = floor(view, w) as f32;
            let before = Self::carried(view, w, v, f64::from(-TICK) / 1000.0);
            if let Some(there) = self.at(before) {
                (w, v) = (before, there);
            }
        }
        p.zoom = view.camera.zoom as f32;
        p.life = LIFE[0] + (LIFE[1] - LIFE[0]) * self.random() as f32;
        Some(p)
    }

    fn fly(&mut self, view: &View, most: usize, ms: f32) {
        let area = view.viewport.width * view.viewport.height / WINDOW;
        // A small part of the screen gets more than its share: few would tell
        // nothing.
        let want = most as f64 * self.density * self.part.powf(0.75) * area.min(1.0);
        let want = (want as usize).min(most * 3 / 2);
        // The camera goes around the world: so do the particles.
        let jump = (view.camera.center.x - self.middle).round();
        self.middle = view.camera.center.x;
        self.since += ms;
        let tick = self.since >= TICK;
        if tick {
            self.since %= TICK;
        }
        let c = view.camera;
        let apart = |o: &Camera| {
            let [x, y] = view.local(o.center);
            x.hypot(y) > view.viewport.width * 0.3
                || (o.zoom - c.zoom).abs() > 0.4
                || (o.pitch - c.pitch).abs() > 8.0
        };
        // Another place: those that are here gather where they were seen
        // before, so all of them are spread again little by little.
        let again = self.spread.as_ref().is_none_or(apart);
        if again {
            self.spread = Some(c);
            for i in 0..self.particles.len() {
                let left = FADE + 900.0 * self.random() as f32;
                let p = &mut self.particles[i];
                p.life = p.life.min(p.age + left);
            }
        }
        let zoom = view.camera.zoom as f32;
        let (w, h) = (view.viewport.width + 30.0, view.viewport.height + 30.0);
        let mut all = std::mem::take(&mut self.particles);
        all.retain_mut(|p| {
            if jump != 0.0 {
                p.trail.iter_mut().for_each(|t| t.x += jump);
            }
            p.age += ms;
            if tick {
                p.trail.copy_within(0..TAIL, 1);
                p.floors.copy_within(0..TAIL, 1);
            }
            let head = p.trail[0];
            match self.at(head) {
                Some(v) => {
                    p.trail[0] = Self::carried(view, head, v, f64::from(ms) / 1000.0);
                    p.speed = v[0].hypot(v[1]) as f32;
                    p.floors[0] = floor(view, p.trail[0]) as f32;
                }
                // A gap: it fades where it stands.
                None => p.life = p.life.min(p.age + FADE),
            }
            if (p.zoom - zoom).abs() > 0.8 {
                p.life = p.life.min(p.age + FADE);
            }
            let seen = || {
                let s = view.project_raised(Self::local(view, p.trail[0]), 0.0);
                s.is_some_and(|s| s[0] > -30.0 && s[1] > -30.0 && s[0] < w && s[1] < h)
            };
            p.age < p.life && (!tick || seen())
        });
        let first = all.is_empty();
        if all.len() > want * 5 / 4 {
            all.truncate(want);
        }
        // Not all at once: they would die together as well.
        for _ in 0..want.saturating_sub(all.len()) * 3 {
            if all.len() >= want {
                break;
            }
            if let Some(mut p) = self.born(view) {
                if first {
                    p.age = p.life * self.random() as f32 * 0.8;
                }
                all.push(p);
            }
        }
        self.particles = all;
    }

    /// Without the shortest way around the world: a particle knows its copy.
    fn local(view: &View, w: World) -> [f64; 2] {
        [
            (w.x - view.camera.center.x) * view.world_size,
            (w.y - view.camera.center.y) * view.world_size,
        ]
    }

    fn trails(&mut self, view: &View, tail: usize) {
        self.parts.clear();
        let (base, rise) = (view.ground().map_or(0.0, |g| g.base), view.rise);
        // The end of a tail does not wait for the tick.
        let k = f64::from(self.since / TICK);
        // Behind the head, in ticks; the last place ends a whole number of
        // them away.
        let alphas: [f32; TAIL + 1] = std::array::from_fn(|i| {
            let t = if i == 0 { 0.0 } else { i as f64 - 1.0 + k };
            let left = 1.0 - (t / (tail - 1) as f64).min(1.0);
            left.powf(1.4) as f32 * 255.0
        });
        for p in &self.particles {
            let fade = (p.age / FADE).min((p.life - p.age) / FADE).clamp(0.0, 1.0);
            let strong = fade * (0.55 + 0.45 * (p.speed / 14.0).min(1.0));
            let point = |i: usize| {
                let [x, y] = Self::local(view, p.trail[i]);
                let h = (f64::from(p.floors[i]) - base) * rise + 2.0;
                [x, y, if rise > 0.0 { h } else { 0.0 }]
            };
            let mut a = point(0);
            for i in 0..tail {
                let mut b = point(i + 1);
                if i + 1 == tail {
                    let from = point(i);
                    b = [0, 1, 2].map(|n| from[n] + (b[n] - from[n]) * (1.0 - k));
                }
                self.parts.push(Part {
                    ab: [a[0], a[1], b[0], b[1]].map(|v| v as f32),
                    heights: [a[2] as f32, b[2] as f32],
                    look: [
                        (strong * alphas[i]) as u8,
                        (strong * alphas[i + 1]) as u8,
                        (p.speed * 6.0).min(160.0) as u8,
                        0,
                    ],
                });
                a = b;
            }
        }
    }

    /// Arrows on a grid that lies on the ground, so they stay where they are
    /// when the map moves.
    fn arrows(&mut self, view: &View) {
        self.parts.clear();
        let grid = GRID / self.density.sqrt();
        // Rows by powers of two: another zoom keeps every other arrow.
        let n = (view.world_size / grid).log2().floor().exp2().max(1.0);
        let step = 1.0 / n;
        let c = view.camera.center;
        let far = if view.globe >= 1.0 {
            [0.5, 1.0]
        } else {
            let all = crate::cover::ground(view);
            let most = |i: usize| all.iter().fold(0f64, |a, p| a.max(p[i].abs()));
            let k = (1.0 + view.globe) / view.world_size;
            [(most(0) * k).min(1.5), (most(1) * k).min(1.0)]
        };
        let (base, rise) = (view.ground().map_or(0.0, |g| g.base), view.rise);
        let rows =
            ((c.y - far[1]) * n).floor().max(0.0) as i64..=((c.y + far[1]) * n).min(n) as i64;
        for j in rows {
            let y = (j as f64 + 0.5) * step;
            // Near the poles of the globe there are fewer.
            let t = (std::f64::consts::PI * (1.0 - 2.0 * y)).cosh();
            let skip = 1.0 + (view.cos_lat * t - 1.0) * view.globe;
            let skip = skip.log2().round().clamp(0.0, 8.0).exp2() as i64;
            if j % skip != 0 {
                continue;
            }
            let from = ((c.x - far[0]) * n / skip as f64).ceil() as i64;
            let to = ((c.x + far[0]) * n / skip as f64).ceil() as i64;
            for i in from..to {
                let w = World {
                    x: ((i * skip) as f64 + 0.5) * step,
                    y,
                };
                let p = Self::local(view, w);
                let Some(s) = view.project_raised(p, 0.0) else {
                    continue;
                };
                let room = ARROWS[1];
                if s[0] < -room
                    || s[1] < -room
                    || s[0] > view.viewport.width + room
                    || s[1] > view.viewport.height + room
                    || s[2] > view.distance * 2.6
                {
                    continue;
                }
                // Far away the ground is narrow: fewer are left there.
                let rare = (1.5 * (s[2] / view.distance).log2()).round();
                let rare = rare.clamp(0.0, 6.0).exp2() as i64;
                if i % rare != 0 || (j / skip) % rare != 0 {
                    continue;
                }
                let Some(v) = self.at(w) else { continue };
                let speed = v[0].hypot(v[1]);
                if speed < 0.2 {
                    continue;
                }
                // Farther away they are smaller.
                let k = view.distance / s[2];
                let long = (speed * ARROW).clamp(ARROWS[0], ARROWS[1]) / k.max(1.0) * skip as f64;
                let dir = [v[0] / speed, -v[1] / speed];
                let at = |along: f64, side: f64| {
                    [
                        p[0] + dir[0] * along - dir[1] * side,
                        p[1] + dir[1] * along + dir[0] * side,
                    ]
                };
                let metres = floor(view, w);
                let h = if rise > 0.0 {
                    (metres - base) * rise + 3.0
                } else {
                    0.0
                };
                let tip = at(long / 2.0, 0.0);
                let barb = (long * 0.45).min(9.0 * skip as f64);
                let look = [235, 235, (speed * 5.0).min(120.0) as u8, 0];
                for end in [
                    at(-long / 2.0, 0.0),
                    at(long / 2.0 - barb, barb * 0.55),
                    at(long / 2.0 - barb, -barb * 0.55),
                ] {
                    self.parts.push(Part {
                        ab: [tip[0], tip[1], end[0], end[1]].map(|v| v as f32),
                        heights: [h as f32; 2],
                        look,
                    });
                }
            }
        }
    }
}

impl Effect for Wind {
    fn rank(&self) -> i32 {
        40
    }

    fn step(&mut self, c: &Context, ms: f32) -> Pulse {
        self.ink = self.color.unwrap_or(match c.look.theme {
            Theme::Dark => [0.86, 0.93, 1.0, 0.95],
            Theme::Light => [0.05, 0.24, 0.53, 0.95],
        });
        let still = c.reduced_motion || c.profile == Profile::Performance;
        let mut change = false;
        if self.share < 1.0 {
            self.share = if still || self.slow <= 0.0 {
                1.0
            } else {
                (self.share + ms / self.slow).min(1.0)
            };
            change = true;
            if self.share >= 1.0 {
                self.old = None;
            }
        }
        if still != self.still {
            self.still = still;
            self.found = None;
            self.particles = Vec::new();
        }
        let v = c.view;
        let new = change || self.found.as_ref().is_none_or(|f| !same(f, v));
        if new {
            self.found = Some(v.clone());
        }
        if still {
            if new {
                self.arrows(v);
            }
            return Pulse::Still;
        }
        if new {
            self.explore(v);
        }
        let (most, tail) = match c.profile {
            Profile::Ultra => (6000, TAIL),
            _ => (2000, 5),
        };
        self.fly(v, most, c.ambient);
        self.trails(v, tail);
        if self.share < 1.0 {
            Pulse::Busy
        } else if self.part > 0.0 || !self.particles.is_empty() {
            Pulse::Ambient
        } else {
            Pulse::Still
        }
    }

    fn prepare(&mut self, gpu: &Gpu, _: &mut wgpu::CommandEncoder, _: &Frame) {
        let data: &[u8] = cast_slice(&self.parts);
        match &mut self.buffer {
            // A number of particles that goes up and down makes no buffers.
            Some(b) if b.buffer.size() >= data.len() as u64 && !data.is_empty() => {
                b.write(&gpu.device, &gpu.queue, data);
            }
            b => fit(gpu, b, BufferUsages::VERTEX, data),
        }
        let own = Own {
            color: self.ink,
            size: [1.5, 0.45, 0.0, 0.0],
        };
        self.slots.write(gpu, std::iter::once(own));
    }

    fn draw(&self, stage: Stage, pass: &mut wgpu::RenderPass, _: &Frame) {
        let (Stage::Above, Some(b)) = (stage, &self.buffer) else {
            return;
        };
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, b.buffer.slice(..));
        self.slots
            .each(pass, |pass| pass.draw(0..6, 0..self.parts.len() as u32));
    }

    fn bytes(&self) -> usize {
        self.slots.bytes() + sized(&[&self.buffer])
    }
}

impl Wind {
    /// On the processor: fields and particles.
    pub fn memory(&self) -> usize {
        self.field.bytes()
            + self.old.as_ref().map_or(0, Field::bytes)
            + self.particles.capacity() * size_of::<Particle>()
            + self.parts.capacity() * size_of::<Part>()
    }

    pub fn count(&self) -> usize {
        self.particles.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(bounds: [f64; 4]) -> Option<Field> {
        let east = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        let north = [0.0, 0.0, 0.0, 0.0, f32::NAN, 0.0];
        Field::new(bounds, 3, 2, &east, &north)
    }

    #[test]
    fn a_field_is_read_between_its_points() {
        let f = field([10.0, 40.0, 30.0, 50.0]).unwrap();
        assert_eq!(f.at(10.0, 50.0), Some([1.0, 0.0]));
        assert_eq!(f.at(15.0, 50.0), Some([1.5, 0.0]));
        assert_eq!(f.at(10.0, 40.0), Some([4.0, 0.0]));
        assert_eq!(f.at(10.0, 45.0), Some([2.5, 0.0]));
        assert_eq!(f.at(20.0, 41.0), None, "next to a gap");
        assert_eq!(f.at(9.9, 45.0), None);
        assert_eq!(f.at(15.0, 50.1), None);
    }

    #[test]
    fn a_field_may_go_over_the_180th_meridian() {
        let f = field([170.0, 40.0, 190.0, 50.0]).unwrap();
        assert_eq!(f.at(-180.0, 50.0), Some([2.0, 0.0]));
        assert_eq!(f.at(-170.0, 50.0), Some([3.0, 0.0]));
        assert_eq!(f.at(-169.0, 50.0), None);
        let whole = field([-180.0, -90.0, 180.0, 90.0]).unwrap();
        assert!(whole.at(180.0, 90.0).is_some() && whole.at(-180.0, 90.0).is_some());
    }

    #[test]
    fn wrong_fields_are_refused() {
        for bounds in [
            [f64::NAN, 40.0, 30.0, 50.0],
            [30.0, 40.0, 10.0, 50.0],
            [10.0, 50.0, 30.0, 40.0],
            [10.0, 40.0, 371.0, 50.0],
            [10.0, 40.0, 30.0, 91.0],
            [1e300, 40.0, f64::INFINITY, 50.0],
        ] {
            assert!(field(bounds).is_none(), "{bounds:?}");
        }
        let b = [0.0, 0.0, 1.0, 1.0];
        assert!(Field::new(b, 1, 6, &[0.0; 6], &[0.0; 6]).is_none());
        assert!(Field::new(b, 2, 2, &[0.0; 4], &[0.0; 3]).is_none());
        assert!(Field::new(b, usize::MAX, 2, &[], &[]).is_none());
        // Impossible speeds are gaps.
        let f = Field::new(b, 2, 2, &[f32::INFINITY, 1.0, 1e9, 1.0], &[0.0; 4]).unwrap();
        assert_eq!(f.at(0.5, 0.5), None);
        assert!(f.at(1.0, 0.5).is_some());
    }
}
