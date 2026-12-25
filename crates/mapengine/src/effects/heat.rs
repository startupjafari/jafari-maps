//! Heat: how close together points are, as a picture on the ground. It is
//! computed for the window when the camera comes to rest, and until then the
//! old one moves with the map.

use super::parts::{self, Layered, Slots, copies, world};
use super::{Context, Effect, Pulse, Stage};
use crate::camera::{View, World};
use crate::cover;
use crate::render::{Depth, Frame, Gpu, Paint};
use bytemuck::{Pod, Zeroable};

/// Values along each side of the picture.
const SIDE: usize = 256;
const MESH: u32 = 48 * 48 * 6;
/// The camera rests for so long before the work begins, ms.
const REST: f32 = 120.0;
/// Of a camera that never rests: when the picture leaves the screen.
const LATE: f32 = 500.0;
const FADE: f32 = 220.0;
/// Room around the window, and how much of it may be used up: that is soft.
const ROOM: f64 = 0.15;
const EDGE: f64 = 0.05;

#[derive(Clone, Debug, Default)]
pub struct Points {
    /// Degrees.
    pub points: Vec<[f64; 2]>,
    /// Not negative; empty: all count the same.
    pub weights: Vec<f32>,
    /// Pixels.
    pub radius: f64,
    /// From the coldest to the hottest.
    pub ramp: Vec<[f32; 4]>,
    pub order: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Own {
    offset: [f32; 2],
    size: [f32; 2],
    look: [f32; 4],
}

/// A rectangle of the flat world, `x` around the camera.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Window {
    min: World,
    max: World,
    /// As wide as the world: its ends meet.
    whole: bool,
}

impl Window {
    /// What the view shows and `room` around, as a share of it, but not the distance, which
    /// would take all of the values.
    fn new(view: &View, room: f64) -> Self {
        let c = view.camera.center;
        let far = view.viewport.width.max(view.viewport.height) * 2.5;
        let (mut min, mut max) = (c, c);
        let mut add = |w: World| {
            min = World {
                x: min.x.min(w.x),
                y: min.y.min(w.y),
            };
            max = World {
                x: max.x.max(w.x),
                y: max.y.max(w.y),
            };
        };
        if view.globe > 0.0 {
            // A cap of the sphere: up to the horizon or the edge of the screen.
            let r = view.radius;
            let seen = (r / (r + view.distance)).acos().to_degrees();
            let v = &view.viewport;
            let half = v.width.hypot(v.height) / 2.0;
            // The angle at which the globe leaves the corner of the screen.
            let on = |a: &i32| {
                let (sin, cos) = f64::from(*a).to_radians().sin_cos();
                let d = view.distance;
                d * r * sin / (d + r * (1.0 - cos)) < half
            };
            let screen = (1..90).take_while(on).count() as f64 + 1.0;
            let tilt = 1.0 + view.camera.pitch / 35.0;
            let cap = (screen * tilt)
                .min(seen + view.camera.pitch * 0.5)
                .min(120.0);
            let (lng, lat) = c.to_lnglat();
            let wide = if lat.abs() + cap >= 88.0 {
                180.0
            } else {
                let s = cap.to_radians().sin() / lat.to_radians().cos();
                if cap < 90.0 && s < 1.0 {
                    s.asin().to_degrees()
                } else {
                    180.0
                }
            };
            add(world(lng - wide, (lat + cap).min(85.05)));
            add(world(lng + wide, (lat - cap).max(-85.05)));
        }
        if view.globe < 1.0 {
            for p in cover::ground(view) {
                let k = (far / p[0].hypot(p[1]).max(1.0)).min(1.0);
                add(view.world([p[0] * k, p[1] * k]));
            }
        }
        let (dx, dy) = ((max.x - min.x) * room, (max.y - min.y) * room);
        let whole = max.x - min.x + 2.0 * dx >= 1.0;
        Self {
            min: World {
                x: if whole { c.x - 0.5 } else { min.x - dx },
                y: (min.y - dy).max(0.0),
            },
            max: World {
                x: if whole { c.x + 0.5 } else { max.x + dx },
                y: (max.y + dy).min(1.0),
            },
            whole,
        }
    }

    fn holds(&self, o: &Self) -> bool {
        let dx = (o.min.x - self.min.x).round();
        self.min.y <= o.min.y + 1e-9
            && self.max.y >= o.max.y - 1e-9
            && (self.whole || (self.min.x <= o.min.x - dx && self.max.x >= o.max.x - dx))
    }
}

/// Running sums over the values of a row, for the parabola of the kernel.
struct Sums {
    /// Of the weights, of them times their place, times its square.
    all: Vec<[f64; 3]>,
    /// Columns before the first one.
    pad: usize,
}

/// The density of points with the kernel of Epanechnikov, 1 - d² / r², divided
/// by its largest value.
fn density(data: &Points, view: &View, win: &Window) -> Option<Vec<u8>> {
    let n = SIDE as f64;
    let (w, h) = (win.max.x - win.min.x, win.max.y - win.min.y);
    let mut bins = vec![0f32; SIDE * SIDE];
    let mut used = vec![false; SIDE];
    let r = data.radius / view.world_size;
    // Points outside still warm what is near them.
    let room = [r / w * n * 4.0, r / h * n * 4.0];
    let mut any = false;
    for (i, p) in data.points.iter().enumerate() {
        let weight = data.weights.get(i).copied().unwrap_or(1.0);
        let at = world(p[0], p[1]);
        let mut dx = at.x - (win.min.x + w / 2.0);
        dx -= dx.round();
        let (x, y) = ((dx / w + 0.5) * n - 0.5, (at.y - win.min.y) / h * n - 0.5);
        if weight <= 0.0 || x < -room[0] || x > n + room[0] || y < -1.0 || y > n {
            continue;
        }
        let (i, j) = (x.floor(), y.floor());
        let (tx, ty) = ((x - i) as f32, (y - j) as f32);
        for (di, dj, k) in [
            (0.0, 0.0, (1.0 - tx) * (1.0 - ty)),
            (1.0, 0.0, tx * (1.0 - ty)),
            (0.0, 1.0, (1.0 - tx) * ty),
            (1.0, 1.0, tx * ty),
        ] {
            let (mut c, l) = (i + di, j + dj);
            if win.whole {
                c = c.rem_euclid(n);
            }
            if (0.0..n).contains(&c) && (0.0..n).contains(&l) {
                bins[l as usize * SIDE + c as usize] += k * weight;
                used[l as usize] = true;
                any = true;
            }
        }
    }
    if !any {
        return None;
    }
    let (cw, ch) = (w / n, h / n);
    let mut out = vec![0f64; SIDE * SIDE];
    for (j, _) in used.iter().enumerate().filter(|u| *u.1) {
        // Of the size of the screen: on the globe degrees are shorter near
        // the poles. Not finer than the values are.
        let y = win.min.y + (j as f64 + 0.5) * ch;
        let t = (std::f64::consts::PI * (1.0 - 2.0 * y)).cosh();
        let r = r * (1.0 + (view.cos_lat * t - 1.0) * view.globe).min(20.0);
        let r = r.max(1.7 * cw.max(ch));
        let sums = Sums::new(&bins[j * SIDE..][..SIDE], win.whole, (r / cw) as usize + 1);
        let down = (r / ch) as usize;
        for l in j.saturating_sub(down)..=(j + down).min(SIDE - 1) {
            let dy = (l as f64 - j as f64) * ch;
            let left = 1.0 - dy * dy / (r * r);
            if left <= 0.0 {
                continue;
            }
            let reach = ((r * r - dy * dy).sqrt() / cw) as usize;
            let k = cw * cw / (r * r);
            for (i, v) in out[l * SIDE..][..SIDE].iter_mut().enumerate() {
                *v += sums.over(i, reach, left, k);
            }
        }
    }
    let top = out.iter().fold(0f64, |a, v| a.max(*v));
    (top > 0.0).then(|| {
        out.iter()
            .map(|v| (v / top * 255.0).round() as u8)
            .collect()
    })
}

impl Sums {
    fn new(row: &[f32], around: bool, room: usize) -> Self {
        let pad = room.min(SIDE);
        let mut all = Vec::with_capacity(SIDE + 2 * pad + 1);
        let mut s = [0f64; 3];
        all.push(s);
        for i in 0..SIDE + 2 * pad {
            let x = i as f64 - pad as f64;
            let c = if around {
                (i + SIDE - pad) % SIDE
            } else {
                i.wrapping_sub(pad)
            };
            let w = f64::from(row.get(c).copied().unwrap_or(0.0));
            s = [s[0] + w, s[1] + w * x, s[2] + w * x * x];
            all.push(s);
        }
        Self { all, pad }
    }

    /// Of w · (left - k · dx²) from `i - reach` to `i + reach`.
    fn over(&self, i: usize, reach: usize, left: f64, k: f64) -> f64 {
        let reach = reach.min(self.pad);
        let (a, b) = (
            self.all[i + self.pad - reach],
            self.all[i + self.pad + reach + 1],
        );
        let [s, sx, sxx] = [0, 1, 2].map(|n| b[n] - a[n]);
        let x = i as f64;
        (s * left - k * (x * x * s - 2.0 * x * sx + sxx)).max(0.0)
    }
}

struct Sheet {
    window: Window,
    slots: Slots<Own>,
    /// 0..=1.
    shown: f32,
}

struct Layer {
    id: String,
    data: Points,
    opacity: f32,
    colors: [[u8; 4]; 256],
    ramp: Option<wgpu::TextureView>,
    /// The old picture and the new one; `None`: nothing is there.
    sheets: Vec<Sheet>,
    /// Zoom and the cosine of the latitude it was made for.
    made: [f64; 2],
    window: Option<Window>,
    due: bool,
    since: f32,
}

pub struct Heat {
    layers: Vec<Layer>,
    layout: wgpu::BindGroupLayout,
    screen: wgpu::RenderPipeline,
    slice: wgpu::RenderPipeline,
    last: Option<View>,
    rest: f32,
    version: u64,
    instant: bool,
}

impl Heat {
    pub fn new(gpu: &Gpu) -> Self {
        let layout = Slots::<Own>::layout(gpu, 2);
        let shader = parts::shader(gpu, include_str!("../shaders/heat.wgsl"));
        let make = |slice| {
            gpu.pipeline(&Paint {
                shader: &shader,
                vs: "vs_heat",
                fs: "fs_heat",
                buffers: &[],
                own: Some(&layout),
                stage: Stage::Ground { slice },
                depth: Depth::Ignore,
                blend: wgpu::BlendState::ALPHA_BLENDING,
            })
        };
        Self {
            layers: Vec::new(),
            screen: make(false),
            slice: make(true),
            layout,
            last: None,
            rest: 0.0,
            version: 0,
            instant: false,
        }
    }

    /// The same id again replaces the points and keeps the opacity.
    pub fn set(&mut self, id: &str, data: Points) {
        let old = self.layers.iter().position(|l| l.id == id);
        let old = old.map(|i| self.layers.remove(i));
        let mut texels = [[0u8; 4]; 256];
        let last = data.ramp.len().saturating_sub(1);
        for (i, t) in texels.iter_mut().enumerate() {
            let at = i as f32 / 255.0 * last as f32;
            let n = (at as usize).min(last.saturating_sub(1));
            let (Some(a), Some(b)) = (data.ramp.get(n), data.ramp.get((n + 1).min(last))) else {
                break;
            };
            *t = [0, 1, 2, 3]
                .map(|c| ((a[c] + (b[c] - a[c]) * (at - n as f32)) * 255.0).round() as u8);
        }
        let layer = Layer {
            id: id.to_owned(),
            opacity: old.as_ref().map_or(1.0, |l| l.opacity),
            colors: texels,
            ramp: None,
            sheets: old.map_or_else(Vec::new, |l| l.sheets),
            made: [0.0; 2],
            window: None,
            due: true,
            since: LATE,
            data,
        };
        let i = self
            .layers
            .partition_point(|l| l.data.order <= layer.data.order);
        self.layers.insert(i, layer);
        self.version += 1;
    }
}

impl Layered for Heat {
    fn remove(&mut self, id: &str) {
        self.layers.retain(|l| l.id != id);
        self.version += 1;
    }

    fn is_empty(&self) -> bool {
        self.layers.is_empty()
    }

    fn set_opacity(&mut self, id: &str, opacity: f32) {
        for l in self.layers.iter_mut().filter(|l| l.id == id) {
            l.opacity = opacity.clamp(0.0, 1.0);
            self.version += 1;
        }
    }
}

impl Effect for Heat {
    fn rank(&self) -> i32 {
        20
    }

    fn step(&mut self, c: &Context, ms: f32) -> Pulse {
        let v = c.view;
        self.instant = c.reduced_motion;
        let still = self.last.as_ref().is_some_and(|l| {
            l.camera == v.camera && l.viewport == v.viewport && l.globe == v.globe
        });
        self.last = Some(v.clone());
        self.rest = if still { self.rest + ms } else { 0.0 };
        let mut busy = false;
        let need = Window::new(v, EDGE);
        for l in &mut self.layers {
            l.since += ms;
            // Values that still fit are not computed again: the colours would
            // change with every step aside.
            let inside = l.window.is_some_and(|w| w.holds(&need));
            let [zoom, scale] = l.made;
            let alike = zoom == v.camera.zoom
                && (v.globe <= 0.0 || (0.95..1.05).contains(&(scale / v.cos_lat)));
            let stale = !inside || !alike;
            let first = l.window.is_none();
            l.due = first || stale && (self.rest >= REST || !inside && l.since > LATE);
            busy |= stale;
            let fading = l.sheets.len() > 1 || l.sheets.iter().any(|s| s.shown < 1.0);
            if fading {
                let n = l.sheets.len();
                let step = if self.instant { 1.0 } else { ms / FADE };
                for (i, s) in l.sheets.iter_mut().enumerate() {
                    let goal = f32::from(u8::from(i + 1 == n && l.window.is_some()));
                    s.shown += (goal - s.shown).clamp(-step, step);
                }
                l.sheets.retain(|s| s.shown > 0.0);
                self.version += 1;
                busy |= l.sheets.len() > 1 || l.sheets.iter().any(|s| s.shown < 1.0);
            }
        }
        if busy { Pulse::Busy } else { Pulse::Still }
    }

    fn ground(&self) -> u64 {
        // What `prepare` is about to make counts as well.
        self.version + u64::from(self.layers.iter().any(|l| l.due))
    }

    fn prepare(&mut self, gpu: &Gpu, _: &mut wgpu::CommandEncoder, f: &Frame) {
        for l in &mut self.layers {
            if std::mem::take(&mut l.due) {
                let window = Window::new(f.view, ROOM);
                l.made = [f.view.camera.zoom, f.view.cos_lat];
                l.window = Some(window);
                l.since = 0.0;
                self.version += 1;
                // Only the last one stays below the new one.
                let extra = l.sheets.len().saturating_sub(1);
                l.sheets.drain(..extra);
                let made = density(&l.data, f.view, &window);
                if self.instant || made.is_none() {
                    l.sheets.clear();
                }
                if let Some(values) = made {
                    let ramp = l.ramp.get_or_insert_with(|| {
                        let t = gpu.texture([256, 1], wgpu::TextureFormat::Rgba8Unorm);
                        gpu.write(&t, [0; 2], [256, 1], l.colors.as_flattened());
                        t.create_view(&Default::default())
                    });
                    let t = gpu.texture([SIDE as u32; 2], wgpu::TextureFormat::R8Unorm);
                    write(gpu, &t, &values);
                    let view = t.create_view(&Default::default());
                    l.sheets.push(Sheet {
                        window,
                        slots: Slots::new(gpu, &self.layout, &[&view, ramp]),
                        shown: f32::from(u8::from(self.instant)),
                    });
                }
            }
            for s in &mut l.sheets {
                let (w, size) = (s.window, f.view.world_size);
                let (wide, high) = (w.max.x - w.min.x, w.max.y - w.min.y);
                let own = |o: [f64; 2]| Own {
                    offset: o.map(|v| v as f32),
                    size: [(wide * size) as f32, (high * size) as f32],
                    look: [
                        l.opacity * s.shown,
                        if w.whole { 0.0 } else { EDGE as f32 },
                        0.0,
                        0.0,
                    ],
                };
                let all = copies(f.view, w.min, [0.0, wide]);
                s.slots.write(gpu, all.into_iter().map(own));
            }
        }
    }

    fn draw(&self, stage: Stage, pass: &mut wgpu::RenderPass, _: &Frame) {
        let Stage::Ground { slice } = stage else {
            return;
        };
        pass.set_pipeline(if slice { &self.slice } else { &self.screen });
        for s in self.layers.iter().flat_map(|l| &l.sheets) {
            s.slots.each(pass, |pass| pass.draw(0..MESH, 0..1));
        }
    }

    fn bytes(&self) -> usize {
        let of = |l: &Layer| {
            let sheets = l.sheets.iter().map(|s| s.slots.bytes() + SIDE * SIDE);
            sheets.sum::<usize>() + 256 * 4
        };
        self.layers.iter().map(of).sum()
    }
}

fn write(gpu: &Gpu, t: &wgpu::Texture, values: &[u8]) {
    gpu.queue.write_texture(
        t.as_image_copy(),
        values,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(SIDE as u32),
            rows_per_image: None,
        },
        wgpu::Extent3d {
            width: SIDE as u32,
            height: SIDE as u32,
            depth_or_array_layers: 1,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{Camera, Projection, Viewport};

    fn view(globe: bool, center: [f64; 2], zoom: f64) -> View {
        let camera = Camera {
            center: World::from_lnglat(center[0], center[1]),
            zoom,
            bearing: 0.0,
            pitch: 0.0,
        };
        let size = Viewport {
            width: 800.0,
            height: 600.0,
            ratio: 1.0,
            padding: Default::default(),
        };
        let p = if globe {
            Projection::Globe
        } else {
            Projection::Mercator
        };
        View::new(camera, size, p)
    }

    #[test]
    fn sums_give_the_same_as_the_kernel_itself() {
        let points: Vec<[f64; 2]> = (0..300)
            .map(|i| {
                let i = f64::from(i);
                [71.0 + (i * 1.7).sin() * 6.0, 51.0 + (i * 0.9).cos() * 3.0]
            })
            .collect();
        let data = Points {
            points,
            weights: (0..300).map(|i| (i % 7) as f32).collect(),
            radius: 60.0,
            ..Points::default()
        };
        let v = view(false, [71.0, 51.0], 5.0);
        let win = Window::new(&v, ROOM);
        let fast = density(&data, &v, &win).unwrap();
        let (w, h) = (win.max.x - win.min.x, win.max.y - win.min.y);
        let r = data.radius / v.world_size;
        let slow = |i: usize, j: usize| -> f64 {
            let x = win.min.x + (i as f64 + 0.5) / SIDE as f64 * w;
            let y = win.min.y + (j as f64 + 0.5) / SIDE as f64 * h;
            let of = |(p, k): (&[f64; 2], &f32)| {
                let at = world(p[0], p[1]);
                let d = ((at.x - x).powi(2) + (at.y - y).powi(2)) / (r * r);
                (1.0 - d).max(0.0) * f64::from(*k)
            };
            data.points.iter().zip(&data.weights).map(of).sum()
        };
        let all: Vec<[usize; 2]> = (0..64 * 64).map(|n| [n % 64 * 4, n / 64 * 4]).collect();
        let exact: Vec<f64> = all.iter().map(|&[i, j]| slow(i, j)).collect();
        let top = exact.iter().fold(0f64, |a, v| a.max(*v));
        for (&[i, j], v) in all.iter().zip(&exact) {
            let got = f64::from(fast[j * SIDE + i]) / 255.0;
            assert!((got - v / top).abs() < 0.03, "{i} {j}: {got} {}", v / top);
        }
    }

    #[test]
    fn the_whole_world_has_no_seam() {
        let v = view(false, [180.0, 0.0], 0.5);
        let win = Window::new(&v, ROOM);
        assert!(win.whole);
        // The point is where both ends of the picture meet.
        let data = Points {
            points: vec![[0.0, 0.0]],
            radius: 50.0,
            ..Points::default()
        };
        let d = density(&data, &v, &win).unwrap();
        let row = &d[SIDE / 2 * SIDE..][..SIDE];
        assert!(row[0] > 200 && row[SIDE - 1] > 200 && row[SIDE / 2] == 0);
    }

    #[test]
    fn nothing_near_the_window_is_no_picture() {
        let v = view(false, [71.0, 51.0], 8.0);
        let win = Window::new(&v, ROOM);
        let mut data = Points {
            points: vec![[-70.0, -30.0]],
            radius: 30.0,
            ..Points::default()
        };
        assert!(density(&data, &v, &win).is_none());
        data.points = vec![[71.0, 51.0]];
        data.weights = vec![0.0];
        assert!(density(&data, &v, &win).is_none());
        assert!(density(&Points::default(), &v, &win).is_none());
    }

    #[test]
    fn the_window_takes_in_what_is_seen() {
        for (globe, at, zoom) in [
            (false, [71.0, 51.0], 5.0),
            (true, [71.0, 51.0], 3.0),
            (true, [71.0, 84.0], 2.0),
            (true, [179.0, 0.0], 0.0),
        ] {
            let v = view(globe, at, zoom);
            let win = Window::new(&v, 0.0);
            for i in 0..100 {
                let s = [f64::from(i % 10) * 88.8, f64::from(i / 10) * 66.6];
                let Some(p) = v.unproject_local(s) else {
                    continue;
                };
                let w = v.world(p);
                let dx = w.x - (win.min.x + win.max.x) / 2.0;
                let dx = (dx - dx.round()).abs();
                let y = w.y.clamp(0.0, 1.0);
                assert!(
                    dx <= (win.max.x - win.min.x) / 2.0 + 1e-6
                        && y >= win.min.y - 1e-4
                        && y <= win.max.y + 1e-4,
                    "{at:?} {s:?} {w:?} {win:?}"
                );
            }
        }
    }
}
