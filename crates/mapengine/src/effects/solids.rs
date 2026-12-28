//! Bodies of the application on the ground: a planned building, a model.

use super::parts::{self, Floors, Layered, Slots, copies, fit, floor, sized, stale, world};
use super::{Context, Effect, Pulse, Stage};
use crate::camera::{View, World};
use crate::render::{Depth, Frame, Gpu, Paint, Stream};
use bytemuck::{Pod, Zeroable, cast_slice};
use wgpu::BufferUsages;

/// Triangles of one overlay.
pub const MOST: usize = 200_000;
const EARTH: f64 = 40_075_016.7;

#[derive(Clone, Debug, Default)]
pub struct Body {
    /// Longitude and latitude, three corners of every triangle.
    pub corners: Vec<[f64; 2]>,
    /// Metres above the ground, one for every corner.
    pub heights: Vec<f32>,
    /// One for every triangle.
    pub colors: Vec<[u8; 4]>,
    pub order: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Own {
    offset: [f32; 2],
    scale: f32,
    opacity: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    /// From the anchor, worlds; metres.
    pos: [f32; 3],
    color: [u8; 4],
}

struct Layer {
    id: String,
    order: i32,
    opacity: f32,
    corners: Vec<(World, f32)>,
    /// Lit once: the light of the map does not move.
    colors: Vec<[u8; 4]>,
    clear: bool,
    anchor: World,
    across: [f64; 2],
    built: bool,
    floors: Floors,
    slots: Option<Slots<Own>>,
    vertices: Option<Stream>,
    raise: Option<Stream>,
}

/// The same light as on buildings: from the north-west and from above.
fn lit(color: [u8; 4], t: &[(World, f32)]) -> [u8; 4] {
    // Mercator is wider than the ground by as much.
    let lat = t[0].0.to_lnglat().1.to_radians();
    let m = EARTH * lat.cos();
    let to = |a: &(World, f32), b: &(World, f32)| {
        [
            (b.0.x - a.0.x) * m,
            (b.0.y - a.0.y) * m,
            f64::from(b.1 - a.1),
        ]
    };
    let (p, q) = (to(&t[0], &t[1]), to(&t[0], &t[2]));
    let n = [
        p[1] * q[2] - p[2] * q[1],
        p[2] * q[0] - p[0] * q[2],
        p[0] * q[1] - p[1] * q[0],
    ];
    // Seen from above y goes down, so the order of the corners is turned.
    let long = -n.iter().map(|v| v * v).sum::<f64>().sqrt().max(1e-12);
    let light = (n[0] * -0.35 + n[1] * -0.6 + n[2] * 0.72) / long;
    let shade = 0.55 + 0.45 * (light * 0.5 + 0.5);
    let [r, g, b, a] = color;
    let [r, g, b] = [r, g, b].map(|v| (f64::from(v) * shade) as u8);
    [r, g, b, a]
}

impl Layer {
    fn build(&mut self, gpu: &Gpu, view: &View) {
        self.anchor = view.camera.center;
        self.built = true;
        let middle = self.corners.first().map_or(self.anchor, |c| c.0);
        let shift = -(middle.x - self.anchor.x).round() - self.anchor.x;
        self.across = [f64::MAX, f64::MIN];
        let mut all = Vec::with_capacity(self.corners.len());
        for (i, (w, h)) in self.corners.iter().enumerate() {
            let x = w.x + shift;
            self.across = [self.across[0].min(x), self.across[1].max(x)];
            all.push(Vertex {
                pos: [x as f32, (w.y - self.anchor.y) as f32, *h],
                color: self.colors[i / 3],
            });
        }
        fit(
            gpu,
            &mut self.vertices,
            BufferUsages::VERTEX,
            cast_slice(&all),
        );
    }

    /// It stands level on the highest ground under it; its foot follows the slope.
    fn raise(&mut self, gpu: &Gpu, view: &View) {
        let mut last = (World::default(), 0.0);
        let ground: Vec<f32> = self
            .corners
            .iter()
            .map(|(w, h)| {
                if *h > 0.0 {
                    return f32::NEG_INFINITY;
                }
                if last.0 != *w {
                    last = (*w, floor(view, *w) as f32);
                }
                last.1
            })
            .collect();
        let mut top = ground.iter().fold(f32::NEG_INFINITY, |a, b| a.max(*b));
        if !top.is_finite() {
            top = self
                .corners
                .first()
                .map_or(0.0, |c| floor(view, c.0) as f32);
        }
        let all: Vec<f32> = ground
            .iter()
            .map(|g| if g.is_finite() { *g } else { top })
            .collect();
        fit(gpu, &mut self.raise, BufferUsages::VERTEX, cast_slice(&all));
    }
}

pub struct Solids {
    layers: Vec<Layer>,
    layout: wgpu::BindGroupLayout,
    /// The depth alone, then what is seen.
    paint: [wgpu::RenderPipeline; 2],
}

impl Solids {
    pub fn new(gpu: &Gpu) -> Self {
        let layout = Slots::<Own>::layout(gpu, 0);
        let shader = parts::shader(gpu, include_str!("../shaders/solids.wgsl"));
        let base = wgpu::vertex_attr_array![0 => Float32x3, 1 => Unorm8x4];
        let raise = wgpu::vertex_attr_array![2 => Float32];
        let buffer = |stride: usize, attributes| {
            Some(wgpu::VertexBufferLayout {
                array_stride: stride as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes,
            })
        };
        let buffers = [buffer(size_of::<Vertex>(), &base), buffer(4, &raise)];
        let paint = ["fs_depth", "fs_solid"].map(|fs| {
            gpu.pipeline(&Paint {
                shader: &shader,
                vs: "vs_solid",
                fs,
                buffers: &buffers,
                own: Some(&layout),
                stage: Stage::Solid,
                depth: Depth::Write,
                blend: wgpu::BlendState::ALPHA_BLENDING,
            })
        });
        Self {
            layers: Vec::new(),
            layout,
            paint,
        }
    }

    /// The same id again replaces the body and keeps the opacity.
    pub fn set(&mut self, id: &str, data: Body) {
        let old = self.layers.iter().position(|l| l.id == id);
        let opacity = old.map_or(1.0, |i| self.layers.remove(i).opacity);
        let n = [data.corners.len() / 3, data.heights.len() / 3, MOST];
        let n = n.into_iter().fold(data.colors.len(), usize::min);
        let height = |h: &f32| {
            if h.is_finite() {
                h.clamp(0.0, 1e5)
            } else {
                0.0
            }
        };
        let corners: Vec<_> = data.corners[..n * 3]
            .iter()
            .zip(&data.heights)
            .map(|(c, h)| (world(c[0], c[1]), height(h)))
            .collect();
        let colors: Vec<_> = data
            .colors
            .iter()
            .zip(corners.as_chunks::<3>().0)
            .map(|(c, t)| lit(*c, t))
            .collect();
        let i = self.layers.partition_point(|l| l.order <= data.order);
        self.layers.insert(
            i,
            Layer {
                id: id.to_owned(),
                order: data.order,
                opacity,
                clear: colors.iter().any(|c| c[3] < 255),
                corners,
                colors,
                anchor: World::default(),
                across: [0.0; 2],
                built: false,
                floors: Floors::default(),
                slots: None,
                vertices: None,
                raise: None,
            },
        );
    }
}

impl Layered for Solids {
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

impl Effect for Solids {
    fn rank(&self) -> i32 {
        11
    }

    fn step(&mut self, _: &Context, _: f32) -> Pulse {
        Pulse::Still
    }

    fn prepare(&mut self, gpu: &Gpu, _: &mut wgpu::CommandEncoder, f: &Frame) {
        for l in &mut self.layers {
            if !l.built || stale(f.view, l.anchor) {
                l.build(gpu, f.view);
            }
            if l.floors.changed(f.view) || l.raise.is_none() {
                l.raise(gpu, f.view);
            }
            let own = |o: [f64; 2]| Own {
                offset: o.map(|v| v as f32),
                scale: f.view.world_size as f32,
                opacity: l.opacity,
            };
            let all = copies(f.view, l.anchor, l.across);
            l.slots
                .get_or_insert_with(|| Slots::new(gpu, &self.layout, &[]))
                .write(gpu, all.into_iter().map(own));
        }
    }

    fn draw(&self, stage: Stage, pass: &mut wgpu::RenderPass, _: &Frame) {
        if stage != Stage::Solid {
            return;
        }
        for l in self.layers.iter().filter(|l| l.opacity > 0.0) {
            let (Some(v), Some(r), Some(slots)) = (&l.vertices, &l.raise, &l.slots) else {
                continue;
            };
            pass.set_vertex_buffer(0, v.buffer.slice(..));
            pass.set_vertex_buffer(1, r.buffer.slice(..));
            for paint in &self.paint[usize::from(!l.clear && l.opacity >= 1.0)..] {
                pass.set_pipeline(paint);
                slots.each(pass, |pass| pass.draw(0..l.corners.len() as u32, 0..1));
            }
        }
    }

    fn bytes(&self) -> usize {
        let of =
            |l: &Layer| l.slots.as_ref().map_or(0, Slots::bytes) + sized(&[&l.vertices, &l.raise]);
        self.layers.iter().map(of).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_roof_is_lighter_than_the_wall_in_the_shade() {
        let at = |x: f64, y: f64, h: f32| (world(71.0 + x * 1e-4, 51.0 + y * 1e-4), h);
        let white = [255; 4];
        // Against the clock from outside: up, to the south-east, to the north-west.
        let roof = lit(
            white,
            &[at(0.0, 0.0, 9.0), at(1.0, 0.0, 9.0), at(1.0, 1.0, 9.0)],
        )[0];
        let south = lit(
            white,
            &[at(0.0, 0.0, 0.0), at(1.0, 0.0, 0.0), at(1.0, 0.0, 9.0)],
        )[0];
        let north = lit(
            white,
            &[at(1.0, 0.0, 0.0), at(0.0, 0.0, 0.0), at(0.0, 0.0, 9.0)],
        )[0];
        assert!(roof > north && north > south, "{roof} {north} {south}");
    }
}
