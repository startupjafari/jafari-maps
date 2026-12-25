//! Cells of H3: filled on the ground, or as columns.

use super::parts::{self, Floors, Hit, Layered, Slots, copies, fit, floor, sized, stale, world};
use super::{Context, Effect, Profile, Pulse, Stage};
use crate::camera::{View, World, smoothstep};
use crate::render::{Depth, Frame, Gpu, Paint, Stream};
use bytemuck::{Pod, Zeroable, cast_slice};
use geocore::Coord;
pub use hexgrid::Cell;
use std::collections::HashMap;
use wgpu::BufferUsages;

/// Cells of one overlay.
pub const MOST: usize = 20_000;
/// Columns on the screen at once; with more all are flat.
const COLUMNS: usize = 5_000;
/// New columns grow, ms.
const GROWTH: f32 = 600.0;

#[derive(Clone, Debug, Default)]
pub struct Cells {
    pub cells: Vec<Cell>,
    /// One for every cell.
    pub colors: Vec<[u8; 4]>,
    /// Metres; empty: all are flat.
    pub heights: Vec<f32>,
    /// Instead of the gap between cells.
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
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    /// From the anchor, worlds; then 0 on the edge and 1 in the middle.
    pos: [f32; 3],
    color: [u8; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Wall {
    ab: [f32; 4],
    /// Ground at both ends, the ground of the cell, height.
    raise: [f32; 4],
    color: [u8; 4],
}

/// The outline of a cell on the flat map.
struct Shape {
    middle: World,
    ring: Vec<World>,
    /// Of a cell with a pole in it: where that is. The ring goes around the
    /// world and is not closed.
    pole: Option<f64>,
}

/// An edge of a large cell is an arc: so many straight parts.
fn bends(resolution: u8) -> usize {
    [12, 6, 3, 2].get(usize::from(resolution)).map_or(1, |n| *n)
}

impl Shape {
    fn new(cell: Cell) -> Self {
        let all = cell.boundary();
        let n = bends(cell.resolution());
        let vector = |c: &Coord| {
            let (sin, cos) = c.lat_deg().to_radians().sin_cos();
            let (y, x) = c.lon_deg().to_radians().sin_cos();
            [cos * x, cos * y, sin]
        };
        let mut points = Vec::with_capacity(all.len() * n + 3);
        for (i, a) in all.iter().enumerate() {
            points.push([a.lon_deg(), a.lat_deg()]);
            let (p, q) = (vector(a), vector(&all[(i + 1) % all.len()]));
            for k in 1..n {
                let t = k as f64 / n as f64;
                let [x, y, z] = [0, 1, 2].map(|i| p[i] + (q[i] - p[i]) * t);
                points.push([y.atan2(x).to_degrees(), z.atan2(x.hypot(y)).to_degrees()]);
            }
        }
        let c = cell.center();
        let middle = [c.lon_deg(), c.lat_deg()];
        let count = points.len();
        let mut ring = hexgrid::unroll(points.into_iter(), middle);
        let polar = ring.len() > count;
        ring.truncate(count + usize::from(polar));
        Self {
            middle: world(middle[0], middle[1]),
            ring: ring.iter().map(|p| world(p[0], p[1])).collect(),
            pole: polar.then(|| world(0.0, 90f64.copysign(middle[1])).y),
        }
    }

    /// Corners with 0 on the edge and 1 in the middle, and triangles of them.
    fn mesh(&self, mut vertex: impl FnMut(World, f32), mut triangle: impl FnMut([u32; 3])) {
        let n = self.ring.len() as u32;
        if let Some(y) = self.pole {
            for p in &self.ring {
                vertex(*p, 0.0);
                vertex(World { x: p.x, y }, 1.0);
            }
            for i in 0..n - 1 {
                let i = i * 2;
                triangle([i, i + 1, i + 2]);
                triangle([i + 1, i + 3, i + 2]);
            }
            return;
        }
        vertex(self.middle, 1.0);
        for p in &self.ring {
            vertex(*p, 0.0);
        }
        for i in 0..n {
            triangle([0, i + 1, (i + 1) % n + 1]);
        }
    }

    fn edges(&self) -> impl Iterator<Item = (World, World)> {
        let n = self.ring.len();
        let last = if self.pole.is_some() { n - 1 } else { n };
        (0..last).map(move |i| (self.ring[i], self.ring[(i + 1) % n]))
    }

    fn bounds(&self) -> (World, World) {
        let end = |f: fn(f64, f64) -> f64, y: f64| {
            let p = self.ring.iter().fold(self.ring[0], |a, p| World {
                x: f(a.x, p.x),
                y: f(a.y, p.y),
            });
            World {
                x: p.x,
                y: f(p.y, self.pole.unwrap_or(y)).clamp(0.0, 1.0),
            }
        };
        let y = self.ring[0].y;
        (end(f64::min, y), end(f64::max, y))
    }
}

struct Layer {
    id: String,
    data: Cells,
    opacity: f32,
    shapes: Vec<Shape>,
    /// Number of a cell and the resolutions there are.
    index: HashMap<Cell, u32>,
    resolutions: Vec<u8>,
    /// Of the cells with a height.
    tall: Vec<u32>,
    clear: bool,
    grown: f32,
    anchor: World,
    /// West and east of it, worlds: a cell may lie over the end of the world.
    across: [f64; 2],
    built: bool,
    floors: Floors,
    /// Made before the first frame, like all that follows.
    slots: Option<Slots<Own>>,
    vertices: Option<Stream>,
    /// Cells without a height first.
    indices: Option<Stream>,
    /// Where those with a height begin, and the end.
    ranges: [u32; 2],
    raise: Option<Stream>,
    walls: Option<Stream>,
    wall_count: u32,
}

impl Layer {
    fn height(&self, i: u32) -> f32 {
        self.data.heights.get(i as usize).copied().unwrap_or(0.0)
    }

    fn shift(&self, s: &Shape) -> f64 {
        let dx = s.middle.x - self.anchor.x;
        -dx.round() - self.anchor.x
    }

    fn build(&mut self, gpu: &Gpu, view: &View) {
        self.anchor = view.camera.center;
        self.built = true;
        let mut vertices = Vec::with_capacity(self.shapes.len() * 7);
        let mut indices: [Vec<u32>; 2] = Default::default();
        let mut across = [f64::MAX, f64::MIN];
        for (i, s) in (0..).zip(&self.shapes) {
            let (dx, color) = (self.shift(s), self.data.colors[i as usize]);
            let base = vertices.len() as u32;
            let list = &mut indices[usize::from(self.height(i) > 0.0)];
            s.mesh(
                |w, middle| {
                    across = [across[0].min(w.x + dx), across[1].max(w.x + dx)];
                    vertices.push(Vertex {
                        pos: [(w.x + dx) as f32, (w.y - self.anchor.y) as f32, middle],
                        color,
                    });
                },
                |t| list.extend(t.map(|n| base + n)),
            );
        }
        self.across = across;
        let [flat, tall] = indices;
        self.ranges = [flat.len() as u32, (flat.len() + tall.len()) as u32];
        let all = [flat, tall].concat();
        fit(
            gpu,
            &mut self.vertices,
            BufferUsages::VERTEX,
            cast_slice(&vertices),
        );
        fit(
            gpu,
            &mut self.indices,
            BufferUsages::INDEX,
            cast_slice(&all),
        );
    }

    /// Columns stand on the ground: again whenever that is known better.
    fn raise(&mut self, gpu: &Gpu, view: &View) {
        let mut raise: Vec<[f32; 2]> = Vec::new();
        let mut walls = Vec::with_capacity(self.tall.len() * 6);
        for (i, s) in (0..).zip(&self.shapes) {
            let height = self.height(i);
            let from = raise.len();
            let ground = |w: World| floor(view, w) as f32;
            if height <= 0.0 {
                s.mesh(|_, _| raise.push([0.0; 2]), |_| {});
                continue;
            }
            let (dx, color) = (self.shift(s), self.data.colors[i as usize]);
            let feet: Vec<f32> = s.ring.iter().map(|w| ground(*w)).collect();
            // No hill comes out of the roof.
            let top = feet.iter().fold(ground(s.middle), |a, f| a.max(*f));
            s.mesh(|_, _| raise.push([top, height]), |_| {});
            debug_assert!(raise.len() > from);
            for (n, (a, b)) in s.edges().enumerate() {
                let at = |w: World| [(w.x + dx) as f32, (w.y - self.anchor.y) as f32];
                let ([ax, ay], [bx, by]) = (at(a), at(b));
                walls.push(Wall {
                    ab: [ax, ay, bx, by],
                    raise: [feet[n], feet[(n + 1) % feet.len()], top, height],
                    color,
                });
            }
        }
        self.wall_count = walls.len() as u32;
        fit(
            gpu,
            &mut self.raise,
            BufferUsages::VERTEX,
            cast_slice(&raise),
        );
        fit(
            gpu,
            &mut self.walls,
            BufferUsages::VERTEX,
            cast_slice(&walls),
        );
    }

    fn hit(&self, i: u32) -> Hit {
        let s = &self.shapes[i as usize];
        let (min, max) = s.bounds();
        Hit {
            overlay: self.id.clone(),
            index: i,
            at: s.middle,
            min,
            max,
        }
    }

    /// The column in front of a place of the screen, and how far it is.
    fn column(&self, view: &View, at: [f64; 2], growth: f64) -> Option<(f64, u32)> {
        let mut best: Option<(f64, u32)> = None;
        let ppm = 1.0 / view.meters_per_pixel();
        for &i in &self.tall {
            let s = &self.shapes[i as usize];
            let high = f64::from(self.height(i)) * growth * ppm;
            let p = view.local(s.middle);
            // The foot decides, as in the shader.
            let Some(foot) = view.project_raised(p, 0.0) else {
                continue;
            };
            let head = view.project_raised(p, high).unwrap_or(foot);
            // Roughly first: twenty thousand columns take their time.
            let q = view.local(s.ring[0]);
            let wide = (q[0] - p[0]).hypot(q[1] - p[1]) * 2.0 * view.distance
                / foot[2].min(head[2])
                + view.relief()[1].min(100.0);
            let (dx, dy) = (head[0] - foot[0], head[1] - foot[1]);
            let t =
                ((at[0] - foot[0]) * dx + (at[1] - foot[1]) * dy) / (dx * dx + dy * dy).max(1e-9);
            let t = t.clamp(0.0, 1.0);
            let far = (at[0] - foot[0] - dx * t).hypot(at[1] - foot[1] - dy * t);
            if s.pole.is_none() && far > wide + 8.0 {
                continue;
            }
            let height = |w: World| view.height(view.local(w));
            let top = s
                .ring
                .iter()
                .fold(height(s.middle), |a, w| a.max(height(*w)))
                + high;
            let corner = |w: World, z: Option<f64>| {
                let p = view.local(w);
                view.project_raised(p, z.map_or(0.0, |z| z - view.height(p)))
            };
            let mut try_face = |face: &[Option<[f64; 3]>]| {
                let Some(face) = face.iter().copied().collect::<Option<Vec<_>>>() else {
                    return;
                };
                if covers(&face, at) {
                    let w = face.iter().map(|p| p[2]).sum::<f64>() / face.len() as f64;
                    if best.is_none_or(|b| w < b.0) {
                        best = Some((w, i));
                    }
                }
            };
            if s.pole.is_none() {
                let roof: Vec<_> = s.ring.iter().map(|w| corner(*w, Some(top))).collect();
                try_face(&roof);
            }
            for (a, b) in s.edges() {
                try_face(&[
                    corner(a, None),
                    corner(b, None),
                    corner(b, Some(top)),
                    corner(a, Some(top)),
                ]);
            }
        }
        best
    }
}

/// Whether a polygon has a point in it.
fn covers(face: &[[f64; 3]], at: [f64; 2]) -> bool {
    let mut inside = false;
    for (i, a) in face.iter().enumerate() {
        let b = face[(i + 1) % face.len()];
        if (a[1] > at[1]) != (b[1] > at[1])
            && at[0] < a[0] + (at[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
        {
            inside = !inside;
        }
    }
    inside
}

pub struct Hexes {
    layers: Vec<Layer>,
    layout: wgpu::BindGroupLayout,
    screen: wgpu::RenderPipeline,
    slice: wgpu::RenderPipeline,
    /// Roofs and walls: their depth alone, then what is seen of them.
    roof: [wgpu::RenderPipeline; 2],
    wall: [wgpu::RenderPipeline; 2],
    /// 0: columns lie flat on the ground.
    growth: f32,
    version: u64,
}

impl Hexes {
    pub fn new(gpu: &Gpu) -> Self {
        let layout = Slots::<Own>::layout(gpu, 0);
        let shader = parts::shader(gpu, include_str!("../shaders/hexes.wgsl"));
        let each = wgpu::VertexStepMode::Vertex;
        let buffer = |stride: usize, step_mode, attributes| {
            Some(wgpu::VertexBufferLayout {
                array_stride: stride as u64,
                step_mode,
                attributes,
            })
        };
        let base = wgpu::vertex_attr_array![0 => Float32x3, 1 => Unorm8x4];
        let raise = wgpu::vertex_attr_array![2 => Float32x2];
        let wall = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Unorm8x4];
        let make = |vs, fs, buffers: &[_], stage, depth| {
            gpu.pipeline(&Paint {
                shader: &shader,
                vs,
                fs,
                buffers,
                own: Some(&layout),
                stage,
                depth,
                blend: wgpu::BlendState::ALPHA_BLENDING,
            })
        };
        let flat = [buffer(size_of::<Vertex>(), each, &base)];
        let roof = [flat[0].clone(), buffer(8, each, &raise)];
        let instance = wgpu::VertexStepMode::Instance;
        let wall = [buffer(size_of::<Wall>(), instance, &wall)];
        let ground = |slice| {
            let stage = Stage::Ground { slice };
            make("vs_flat", "fs_flat", &flat, stage, Depth::Ignore)
        };
        let solid = |vs, buffers: &[_]| {
            ["fs_depth", "fs_solid"].map(|fs| make(vs, fs, buffers, Stage::Solid, Depth::Write))
        };
        Self {
            layers: Vec::new(),
            screen: ground(false),
            slice: ground(true),
            roof: solid("vs_roof", &roof),
            wall: solid("vs_wall", &wall),
            layout,
            growth: 0.0,
            version: 0,
        }
    }

    /// The same id again replaces the cells and keeps the opacity.
    pub fn set(&mut self, id: &str, data: Cells) {
        let old = self.layers.iter().position(|l| l.id == id);
        let old = old.map(|i| self.layers.remove(i));
        let mut data = data;
        data.cells.truncate(MOST);
        data.colors.resize(data.cells.len(), [0; 4]);
        for h in &mut data.heights {
            *h = if h.is_finite() {
                h.clamp(0.0, 5e6)
            } else {
                0.0
            };
        }
        let mut resolutions: Vec<u8> = data.cells.iter().map(|c| c.resolution()).collect();
        resolutions.sort_unstable_by(|a, b| b.cmp(a));
        resolutions.dedup();
        let tall = (0..).zip(&data.heights).take(data.cells.len());
        let layer = Layer {
            id: id.to_owned(),
            opacity: old.as_ref().map_or(1.0, |l| l.opacity),
            shapes: data.cells.iter().map(|c| Shape::new(*c)).collect(),
            index: data.cells.iter().copied().zip(0..).collect(),
            resolutions,
            tall: tall.filter(|h| *h.1 > 0.0).map(|h| h.0).collect(),
            clear: data.colors.iter().any(|c| c[3] < 255),
            grown: old.as_ref().map_or(0.0, |l| l.grown),
            anchor: World::default(),
            across: [0.0; 2],
            built: false,
            floors: Floors::default(),
            slots: None,
            vertices: None,
            indices: None,
            ranges: [0; 2],
            raise: None,
            walls: None,
            wall_count: 0,
            data,
        };
        let i = self
            .layers
            .partition_point(|l| l.data.order <= layer.data.order);
        self.layers.insert(i, layer);
        self.version += 1;
    }

    /// Cells at a place of the screen, the topmost first.
    pub fn at(&self, view: &View, at: [f64; 2]) -> Vec<Hit> {
        let shown = || self.layers.iter().rev().filter(|l| l.opacity > 0.0);
        let mut out = Vec::new();
        if self.growth > 0.0 {
            let mut columns: Vec<(f64, Hit)> = shown()
                .filter_map(|l| {
                    let growth = f64::from(self.growth * l.grown);
                    let (w, i) = l.column(view, at, growth)?;
                    Some((w, l.hit(i)))
                })
                .collect();
            columns.sort_by(|a, b| a.0.total_cmp(&b.0));
            out.extend(columns.into_iter().map(|c| c.1));
        }
        let Some(w) = view.unproject(at) else {
            return out;
        };
        let (_, lat) = w.to_lnglat();
        let c = Coord::from_degrees((w.x.rem_euclid(1.0) - 0.5) * 360.0, lat);
        for l in shown() {
            let of = |r: &u8| l.index.get(&Cell::at(c, *r)?).copied();
            let found = l.resolutions.iter().find_map(of);
            // The foot of a column is behind its walls.
            if let Some(i) = found.filter(|i| self.growth <= 0.0 || l.height(*i) <= 0.0) {
                out.push(l.hit(i));
            }
        }
        out
    }
}

impl Layered for Hexes {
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

impl Effect for Hexes {
    fn rank(&self) -> i32 {
        10
    }

    fn step(&mut self, c: &Context, ms: f32) -> Pulse {
        let most = match c.profile {
            Profile::Performance => 0,
            Profile::Balanced => COLUMNS,
            Profile::Ultra => MOST,
        };
        let tall: usize = self.layers.iter().map(|l| l.tall.len()).sum();
        let v = c.view;
        // From above columns only hide each other; the globe has a side.
        self.growth = if tall > 0 && tall <= most {
            v.globe.max(smoothstep(1.0, 24.0, v.camera.pitch)) as f32
        } else {
            0.0
        };
        let mut busy = false;
        for l in &mut self.layers {
            if self.growth <= 0.0 || c.reduced_motion {
                l.grown = 1.0;
            }
            l.grown = (l.grown + ms / GROWTH).min(1.0);
            busy |= l.grown < 1.0;
        }
        if busy { Pulse::Busy } else { Pulse::Still }
    }

    fn ground(&self) -> u64 {
        self.version * 2 + u64::from(self.growth > 0.0)
    }

    fn prepare(&mut self, gpu: &Gpu, _: &mut wgpu::CommandEncoder, f: &Frame) {
        for l in &mut self.layers {
            let moved = !l.built || stale(f.view, l.anchor);
            if moved {
                l.build(gpu, f.view);
            }
            // The ground is followed only while something stands on it.
            if self.growth > 0.0 && !l.tall.is_empty() {
                let ground = l.floors.changed(f.view);
                if ground || moved || l.raise.is_none() {
                    l.raise(gpu, f.view);
                }
            } else {
                (l.raise, l.walls, l.wall_count) = (None, None, 0);
            }
            let (outline, width) = l.data.outline.unwrap_or_default();
            let grown = l.grown * l.grown * (3.0 - 2.0 * l.grown);
            let own = |o: [f64; 2]| Own {
                offset: o.map(|v| v as f32),
                scale: f.view.world_size as f32,
                opacity: l.opacity,
                outline,
                size: [width, self.growth * grown, 0.0, 0.0],
            };
            let all = copies(f.view, l.anchor, l.across);
            let slots = &mut l.slots;
            slots
                .get_or_insert_with(|| Slots::new(gpu, &self.layout, &[]))
                .write(gpu, all.into_iter().map(own));
        }
    }

    fn draw(&self, stage: Stage, pass: &mut wgpu::RenderPass, _: &Frame) {
        for l in self.layers.iter().filter(|l| l.opacity > 0.0) {
            let (Some(v), Some(i), Some(slots)) = (&l.vertices, &l.indices, &l.slots) else {
                continue;
            };
            pass.set_vertex_buffer(0, v.buffer.slice(..));
            pass.set_index_buffer(i.buffer.slice(..), wgpu::IndexFormat::Uint32);
            let [flat, all] = l.ranges;
            match stage {
                Stage::Ground { slice } => {
                    pass.set_pipeline(if slice { &self.slice } else { &self.screen });
                    let end = if self.growth > 0.0 { flat } else { all };
                    slots.each(pass, |pass| pass.draw_indexed(0..end, 0, 0..1));
                }
                Stage::Solid => {
                    let (Some(raise), Some(walls)) = (&l.raise, &l.walls) else {
                        continue;
                    };
                    let first = usize::from(!l.clear && l.opacity >= 1.0);
                    for step in first..2 {
                        pass.set_vertex_buffer(0, v.buffer.slice(..));
                        pass.set_vertex_buffer(1, raise.buffer.slice(..));
                        pass.set_pipeline(&self.roof[step]);
                        slots.each(pass, |pass| pass.draw_indexed(flat..all, 0, 0..1));
                        pass.set_vertex_buffer(0, walls.buffer.slice(..));
                        pass.set_pipeline(&self.wall[step]);
                        slots.each(pass, |pass| pass.draw(0..6, 0..l.wall_count));
                    }
                }
                _ => {}
            }
        }
    }

    fn bytes(&self) -> usize {
        let of = |l: &Layer| {
            l.slots.as_ref().map_or(0, Slots::bytes)
                + sized(&[&l.vertices, &l.indices, &l.raise, &l.walls])
        };
        self.layers.iter().map(of).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_of_odd_cells() {
        // All pentagons, cells with a pole in them and over the 180th meridian.
        for r in [0u8, 2, 5] {
            for (lng, lat) in [
                (0.0, 90.0),
                (0.0, -90.0),
                (180.0, 0.0),
                (-180.0, 66.0),
                (10.536, 64.7),
                (71.0, 51.0),
            ] {
                let c = Cell::at(Coord::from_degrees(lng, lat), r).unwrap();
                let s = Shape::new(c);
                let (mut n, mut corners) = (0u32, vec![]);
                s.mesh(
                    |w, m| {
                        assert!(w.x.is_finite() && w.y.is_finite() && (0.0..=1.0).contains(&m));
                        corners.push(w);
                    },
                    |t| n = t.into_iter().fold(n, u32::max),
                );
                assert_eq!(n as usize + 1, corners.len());
                let wide = corners
                    .iter()
                    .fold(0f64, |a, w| a.max((w.x - s.middle.x).abs()));
                assert!(
                    wide <= if s.pole.is_some() { 1.5 } else { 0.5 },
                    "{lng} {lat} {r}: {wide}"
                );
                assert_eq!(s.pole.is_some(), lat.abs() == 90.0, "{lat} {r}");
            }
        }
        for c in ["821c07fffffffff", "8a1c00000007fff"] {
            let c = Cell::parse(c).unwrap();
            let s = Shape::new(c);
            assert_eq!(
                s.edges().count(),
                c.boundary().len() * bends(c.resolution())
            );
        }
    }
}
