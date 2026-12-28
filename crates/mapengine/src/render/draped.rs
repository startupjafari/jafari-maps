//! The raised ground of other bodies than the Earth. As there, pictures of the
//! flat map from above cover it, but they are kept: while the camera moves each
//! is used until it no longer shows what is needed, new ones are small, and only
//! one of those that would still do is taken again in a few frames. When the camera
//! stands they are taken once more in full, one in a frame.

use super::pipe::{GRID, Maker, SLICE_SAMPLES};
use super::raised::{Canvas, SLICES, Slice};
use super::{Frame, Gpu, Plot, ReliefFrame, Renderer};
use crate::camera::View;
use crate::effects::Effects;
use crate::picture::Side;
use bytemuck::{Pod, Zeroable};
use geocore::TileId;
use std::collections::HashSet;

/// Pictures of a moving map show so much more on every side, of the screen.
pub(crate) const ROOM: f64 = 0.12;

/// And so much deeper than they need to be, of their depth: a moving camera
/// comes to the end of one before the next one starts.
const DEEPER: f64 = 0.05;

/// Frames of a moving map between two pictures that would still do.
const REST: u32 = 3;

/// The small pictures are so much smaller along a side.
const SMALLER: u32 = 2;

/// Tiles reach at least so far over the edge of the screen, pixels.
const SLACK: f64 = 8.0;

/// Points of the screen along a side that have to be in some picture.
const POINTS: i32 = 9;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniform {
    rows: [[f32; 4]; 2 * SLICES],
    state: [[f32; 4]; SLICES],
}

/// A picture that was taken, and from where.
struct Shot {
    view: View,
    /// What the tiles were chosen for: it has more room around the screen.
    around: View,
    slice: Slice,
    /// The state of the map it shows.
    key: u64,
    small: bool,
    /// Counts all pictures.
    number: u64,
}

pub(super) struct Draped {
    /// Of the large pictures.
    size: [u32; 2],
    /// Changes with the textures of the large pictures.
    made: u64,
    small: [u32; 2],
    color: wgpu::TextureView,
    layers: Vec<wgpu::TextureView>,
    pipeline: wgpu::RenderPipeline,
    own: wgpu::Buffer,
    group: wgpu::BindGroup,
    shots: [Option<Shot>; SLICES],
    count: u64,
    /// Frames since the last picture.
    rested: u32,
    behind: bool,
}

impl Shot {
    /// Rows of the matrix from places of a newer view to 0..1 in the picture.
    fn rows(&self, now: &View) -> [[f64; 4]; 2] {
        let old = &self.view;
        let (sb, cb) = old.camera.bearing.to_radians().sin_cos();
        // To the right and ahead in the picture, pixels.
        let turned = |x: [f64; 4], y: [f64; 4]| {
            [
                [0, 1, 2, 3].map(|i| x[i] * cb + y[i] * sb),
                [0, 1, 2, 3].map(|i| x[i] * sb - y[i] * cb),
            ]
        };
        let [right, ahead] = if old.globe > 0.0 {
            let (a, b) = (old.axes(), now.axes());
            let part = |i: usize| {
                let k = [0, 1, 2].map(|k| {
                    let dot: f64 = (0..3).map(|n| a[i][n] * b[k][n]).sum();
                    dot * old.radius
                });
                // Places are counted from the one in the middle.
                [k[0], k[1], k[2], k[2]]
            };
            turned(part(0), part(1))
        } else {
            let k = old.world_size / now.world_size;
            let [x, y] = old.local(now.camera.center);
            turned([k, 0.0, 0.0, x], [0.0, k, 0.0, y])
        };
        let ([l, r], [n, f]) = (self.slice.across, self.slice.ahead);
        let (kx, ky) = (1.0 / (r - l), -1.0 / (f - n));
        let mut u = right.map(|v| v * kx);
        let mut v = ahead.map(|v| v * ky);
        u[3] -= l * kx;
        v[3] -= f * ky;
        [u, v]
    }

    /// Whether there were tiles at a place of a newer view. A picture is a
    /// rectangle, but what was seen is not: its corners are empty.
    fn tiled(&self, now: &View, at: [f64; 3]) -> bool {
        on_screen(&self.around, moved(now, &self.around, at))
    }

    /// Places of a newer view just behind the far edge of the picture, and how
    /// far ahead of the centre they are.
    fn behind(&self, now: &View) -> Vec<([f64; 3], f64)> {
        let old = &self.view;
        let (sb, cb) = old.camera.bearing.to_radians().sin_cos();
        let ([l, r], [n, f]) = (self.slice.across, self.slice.ahead);
        let one = |i: i32| {
            let a = l + (r - l) * f64::from(i) / f64::from(4 * POINTS);
            let b = f + (f - n) * 0.001;
            let at = [a * cb + b * sb, a * sb - b * cb];
            let q = if old.globe > 0.0 {
                let [x, y] = at.map(|v| v / old.radius);
                let k = x * x + y * y;
                // Behind the edge of the globe there is nothing.
                (k < 1.0).then(|| [x, y, -k / (1.0 + (1.0 - k).sqrt())])?
            } else {
                [at[0], at[1], 0.0]
            };
            let q = moved(old, now, q);
            on_screen(now, q).then(|| (q, ahead(now, q)))
        };
        (0..=4 * POINTS).filter_map(one).collect()
    }

    fn alike(&self, now: &View) -> bool {
        let old = &self.view;
        old.globe == now.globe && old.space == now.space && old.viewport == now.viewport
    }
}

/// How many times larger the cells of the neighbours are: on the left, above,
/// on the right, below. Never less than 1.
pub(super) fn coarser(plots: &[Plot]) -> Vec<[f32; 4]> {
    let all: HashSet<TileId> = plots.iter().map(|p| p.place.id).collect();
    let one = |p: &Plot| {
        let TileId { z, x, y } = p.place.id;
        let last = (1u32 << z) - 1;
        let around = |x: u32| x & last;
        [
            Some((around(x.wrapping_sub(1)), y)),
            y.checked_sub(1).map(|y| (x, y)),
            Some((around(x + 1), y)),
            (y < last).then_some((x, y + 1)),
        ]
        .map(|to| {
            let Some((x, y)) = to else { return 1.0 };
            let up = |n: u8| TileId {
                z: z - n,
                x: x >> n,
                y: y >> n,
            };
            // A tile has 64 cells: more than so many cannot be one of theirs.
            let n = (0..=z.min(6)).find(|n| all.contains(&up(*n)));
            f32::from(1u8 << n.unwrap_or(0))
        })
    };
    plots.iter().map(one).collect()
}

/// The same place of the ground in another view, as the shader has it.
fn moved(from: &View, to: &View, at: [f64; 3]) -> [f64; 3] {
    if from.globe > 0.0 {
        let (a, b) = (from.axes(), to.axes());
        let up = [at[0], at[1], at[2] + 1.0];
        let v = [0, 1, 2].map(|n| (0..3).map(|k| up[k] * a[k][n]).sum::<f64>());
        let q = b.map(|b| (0..3).map(|n| b[n] * v[n]).sum::<f64>());
        [q[0], q[1], q[2] - 1.0]
    } else {
        let [x, y] = to.local(from.world([at[0], at[1]]));
        [x, y, 0.0]
    }
}

/// Whether the ground at such a place can be on the screen, low or high.
fn on_screen(view: &View, at: [f64; 3]) -> bool {
    let unit = if view.globe > 0.0 { view.radius } else { 1.0 };
    let q = at.map(|v| v * unit);
    let size = [view.viewport.width, view.viewport.height];
    let s = (view.relief()).map(|z| view.to_screen([q[0], q[1], q[2] + z]));
    s.iter().all(|s| s[2] > 0.0)
        && (0..2).all(|k| s[0][k].max(s[1][k]) > -SLACK && s[0][k].min(s[1][k]) < size[k] + SLACK)
}

/// How far ahead of the centre such a place is, pixels.
fn ahead(view: &View, at: [f64; 3]) -> f64 {
    let (sb, cb) = view.camera.bearing.to_radians().sin_cos();
    let unit = if view.globe > 0.0 { view.radius } else { 1.0 };
    (at[0] * sb - at[1] * cb) * unit
}

/// Places of the ground on the screen as the shader has them, and how far ahead
/// of the centre they are.
fn places(view: &View) -> Vec<([f64; 3], f64)> {
    let (w, h) = (view.viewport.width, view.viewport.height);
    let mut out = Vec::new();
    for z in view.relief() {
        for j in 0..POINTS {
            for i in 0..POINTS {
                let s = [w * f64::from(i), h * f64::from(j)].map(|v| v / f64::from(POINTS - 1));
                let at = if view.globe > 0.0 {
                    let [x, y] = view.above(s, z).map(|v| v / view.radius);
                    let k = (x * x + y * y).min(1.0);
                    [x, y, -k / (1.0 + (1.0 - k).sqrt())]
                } else {
                    match view.unproject_plane(s, z) {
                        Some([x, y]) if x.hypot(y) < view.distance * crate::camera::FAR => {
                            [x, y, 0.0]
                        }
                        _ => continue,
                    }
                };
                out.push((at, ahead(view, at)));
            }
        }
    }
    out
}

fn layers(gpu: &Gpu, size: [u32; 2], count: u32, samples: u32) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("small slices"),
        size: wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: count,
        },
        mip_level_count: 1,
        sample_count: samples,
        dimension: wgpu::TextureDimension::D2,
        format: gpu.format,
        usage: if samples == 1 {
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING
        } else {
            wgpu::TextureUsages::RENDER_ATTACHMENT
        },
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

impl Draped {
    fn new(r: &Renderer, made: u64, size: [u32; 2], large: &[wgpu::TextureView]) -> Self {
        let gpu = &r.gpu;
        let array = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2Array,
                multisampled: false,
            },
            count: None,
        };
        let layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("draped"),
                entries: &[
                    array(0),
                    array(1),
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: wgpu::BufferSize::new(size_of::<Uniform>() as u64),
                        },
                        count: None,
                    },
                ],
            });
        let pipeline = Maker {
            gpu,
            shader: &r.shader,
            samples: gpu.samples,
            depth: true,
            layouts: &[Some(&gpu.layout), Some(&r.shading().layout), Some(&layout)],
        }
        .make("vs_draped", "fs_draped", GRID, true);
        let small = size.map(|v| (v / SMALLER).max(16));
        let pictures = layers(gpu, small, SLICES as u32, 1);
        let own = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("draped"),
            size: size_of::<Uniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let all = pictures.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("draped"),
            layout: &layout,
            entries: &[
                entry(0, wgpu::BindingResource::TextureView(&large[SLICES])),
                entry(1, wgpu::BindingResource::TextureView(&all)),
                entry(2, own.as_entire_binding()),
            ],
        });
        Self {
            size,
            made,
            small,
            color: layers(gpu, small, 1, SLICE_SAMPLES).create_view(&Default::default()),
            layers: (0..SLICES as u32)
                .map(|i| {
                    pictures.create_view(&wgpu::TextureViewDescriptor {
                        dimension: Some(wgpu::TextureViewDimension::D2),
                        base_array_layer: i,
                        array_layer_count: Some(1),
                        ..Default::default()
                    })
                })
                .collect(),
            pipeline,
            own,
            group,
            shots: [const { None }; SLICES],
            count: 0,
            rested: 0,
            behind: false,
        }
    }

    pub(super) fn behind(&self) -> bool {
        self.behind
    }

    pub(super) fn bytes(&self) -> usize {
        (self.small[0] * self.small[1] * 4) as usize * (SLICES + SLICE_SAMPLES as usize)
    }

    /// Which pictures have to be taken now, all of them small or one of full
    /// size.
    fn due(&self, f: &Frame, key: u64, fresh: &[Slice; SLICES]) -> [bool; SLICES] {
        let mut due = [false; SLICES];
        let old = |s: &Option<Shot>| s.as_ref().is_none_or(|s| !s.alike(f.view));
        if !f.moving {
            // The nearest first; those that show another ground would be seen.
            let bad = self.shots.each_ref().map(old);
            if bad.contains(&true) {
                return bad;
            }
            let rough = |s: &Option<Shot>| s.as_ref().is_none_or(|s| s.small || s.key != key);
            if let Some(i) = self.shots.iter().position(rough) {
                due[i] = true;
            }
            return due;
        }
        let rows = self.shots.each_ref().map(|s| {
            let s = s.as_ref().filter(|s| s.alike(f.view))?;
            Some(s.rows(f.view))
        });
        // As the shader chooses.
        let taken = |at: [f64; 3]| {
            rows.iter().position(|rows| {
                rows.is_some_and(|rows| {
                    rows.iter().all(|r| {
                        let v = r[0] * at[0] + r[1] * at[1] + r[2] * at[2] + r[3];
                        (0.002..=0.998).contains(&v)
                    })
                })
            })
        };
        let mut needed = places(f.view);
        // Two pictures from different places may leave a gap between them; the
        // last one ends at the horizon.
        let shots = self.shots[..SLICES - 1].iter().zip(&rows);
        for (s, _) in shots.filter(|(_, rows)| rows.is_some()) {
            needed.extend(s.iter().flat_map(|s| s.behind(f.view)));
        }
        // Farther than any new picture would reach one is of no use.
        let last = fresh[SLICES - 1].until;
        for (at, ahead) in needed.into_iter().filter(|n| n.1 <= last) {
            match taken(at) {
                Some(i) => {
                    let s = self.shots[i].as_ref();
                    due[i] |= s.is_some_and(|s| !s.tiled(f.view, at));
                }
                None => {
                    let i = fresh.iter().position(|s| ahead <= s.until);
                    due[i.unwrap_or(SLICES - 1)] = true;
                }
            }
        }
        if !due.contains(&true) && self.rested + 1 >= REST {
            let stale =
                (0..SLICES).filter(|i| self.shots[*i].as_ref().is_none_or(|s| s.key != key));
            let oldest = stale.min_by_key(|i| self.shots[*i].as_ref().map_or(0, |s| s.number));
            if let Some(i) = oldest {
                due[i] = true;
            }
        }
        due
    }
}

impl Renderer {
    /// Takes the pictures that this frame needs.
    pub(super) fn drape_ground(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        f: &Frame,
        effects: &Effects,
        globals: &super::Globals,
    ) {
        let Some(t) = self.raised.as_ref().and_then(|r| r.target.as_ref()) else {
            return;
        };
        let taken = self.draped.take().filter(|d| d.made == t.made);
        let mut d = match taken {
            Some(d) => d,
            None => Draped::new(self, t.made, t.size, &t.halves[0].layers),
        };
        let key = self.ground_key(f);
        let small = f.moving;
        let view = if small {
            f.view.wider(ROOM)
        } else {
            f.view.clone()
        };
        let mut slices = Slice::all(&view);
        if small {
            for s in &mut slices {
                s.ahead[1] += (s.ahead[1] - s.ahead[0]) * DEEPER;
            }
        }
        let due = d.due(f, key, &slices);
        d.rested = if due.contains(&true) { 0 } else { d.rested + 1 };
        for (i, slice) in slices.into_iter().enumerate() {
            if !due[i] {
                continue;
            }
            let canvas = Canvas {
                number: i,
                slice: &slice,
                size: if small { d.small } else { d.size },
                color: if small { &d.color } else { &t.color },
                layer: if small {
                    &d.layers[i]
                } else {
                    &t.halves[0].layers[i]
                },
                side: Side::Both,
            };
            self.paint_slice(encoder, f, effects, globals, &canvas);
            d.count += 1;
            d.shots[i] = Some(Shot {
                view: f.view.clone(),
                around: view.clone(),
                slice,
                key,
                small,
                number: d.count,
            });
        }
        let done = |s: &Option<Shot>| s.as_ref().is_some_and(|s| s.key == key && !s.small);
        d.behind = !d.shots.iter().all(done);
        let mut u = Uniform::zeroed();
        for (i, s) in d.shots.iter().enumerate() {
            let Some(s) = s.as_ref().filter(|s| s.alike(f.view)) else {
                continue;
            };
            for (to, row) in u.rows[2 * i..].iter_mut().zip(s.rows(f.view)) {
                *to = row.map(|v| v as f32);
            }
            u.state[i] = [1.0, f32::from(u8::from(s.small)), 0.0, 0.0];
        }
        let queue = &self.gpu.queue;
        queue.write_buffer(&d.own, 0, bytemuck::bytes_of(&u));
        self.draped = Some(d);
    }

    pub(super) fn draw_draped(&self, pass: &mut wgpu::RenderPass, f: &Frame, relief: &ReliefFrame) {
        let Some(d) = &self.draped else { return };
        pass.set_pipeline(&d.pipeline);
        self.set_grids(pass);
        pass.set_bind_group(2, &d.group, &[]);
        let first = f.pieces.len() + 1 + relief.contours.len();
        for (i, plot) in relief.plots.iter().enumerate() {
            let textures = plot.tile.map_or(&self.shading().nothing, |t| &t.group);
            pass.set_bind_group(0, &self.gpu.group, &self.gpu.slot(first + i));
            pass.set_bind_group(1, textures, &[]);
            pass.draw_indexed(self.grids().ranges[2].clone(), 0, 0..1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{Camera, Projection, Space, Viewport, World};
    use geocore::Frame as Axes;

    fn view(projection: Projection, lng: f64, zoom: f64, bearing: f64) -> View {
        let camera = Camera {
            center: World::from_sphere(lng, 20.0),
            zoom,
            bearing,
            pitch: 60.0,
        };
        let vp = Viewport {
            width: 800.0,
            height: 600.0,
            ratio: 1.0,
            padding: Default::default(),
        };
        View::new(
            camera,
            vp,
            Space::sphere(projection, 1_737_400.0, Axes::Main),
        )
    }

    /// Where a place of the world is in a picture, by its own view.
    fn own(s: &Shot, w: World) -> [f64; 2] {
        let v = &s.view;
        let p = v.local(w);
        let q = if v.globe > 0.0 {
            v.bend(p, 0.0).0
        } else {
            [p[0], p[1], 0.0]
        };
        let (sb, cb) = v.camera.bearing.to_radians().sin_cos();
        let (x, y) = (q[0] * cb + q[1] * sb, q[0] * sb - q[1] * cb);
        let ([l, r], [n, f]) = (s.slice.across, s.slice.ahead);
        [(x - l) / (r - l), (f - y) / (f - n)]
    }

    #[test]
    fn a_picture_is_good_only_where_it_had_tiles() {
        for projection in [Projection::Globe, Projection::Mercator] {
            let old = view(projection, 10.0, 7.0, 15.0);
            let s = Shot {
                around: old.wider(ROOM),
                slice: Slice::all(&old).into_iter().next().unwrap(),
                view: old.clone(),
                key: 1,
                small: true,
                number: 1,
            };
            let all = |v: &View| places(v).iter().all(|(at, _)| s.tiled(v, *at));
            assert!(all(&old), "{projection:?}: the same view");
            assert!(all(&view(projection, 10.1, 7.0, 15.0)), "a small step");
            assert!(!all(&view(projection, 13.0, 7.0, 15.0)), "a large one");
            assert!(!all(&view(projection, 10.0, 7.0, 60.0)), "a turn");
        }
    }

    #[test]
    fn an_edge_knows_the_larger_cells_beside_it() {
        let ids = [(2, 0, 1), (3, 2, 2), (3, 7, 2), (4, 6, 4), (2, 2, 1)];
        let plots: Vec<Plot> = ids
            .map(|(z, x, y)| Plot {
                place: crate::cover::Placement {
                    id: TileId { z, x, y },
                    wrap: 0,
                },
                tile: None,
                window: [0.0; 3],
            })
            .into();
        let c = coarser(&plots);
        assert_eq!(c[1], [2.0, 1.0, 1.0, 1.0], "beside the first one");
        assert_eq!(c[2], [1.0, 1.0, 2.0, 1.0], "around the world");
        assert_eq!(c[3], [2.0, 1.0, 1.0, 1.0], "beside the second one");
        assert_eq!([c[0], c[4]], [[1.0; 4]; 2], "the largest ones do not bend");
    }

    #[test]
    fn a_gap_between_two_pictures_is_found() {
        for projection in [Projection::Globe, Projection::Mercator] {
            let now = view(projection, 10.0, 7.0, 15.0);
            let [first, second, ..] = Slice::all(&now);
            let s = Shot {
                around: now.clone(),
                view: now.clone(),
                slice: first,
                key: 1,
                small: true,
                number: 1,
            };
            let behind = s.behind(&now);
            assert!(!behind.is_empty(), "{projection:?}");
            for (at, far) in behind {
                let [_, v] = s.rows(&now);
                let v = v[0] * at[0] + v[1] * at[1] + v[2] * at[2] + v[3];
                // Out of this one, but in the next one of the same view.
                assert!((-0.002..0.0).contains(&v), "{projection:?} {v}");
                assert!(second.ahead[0] < far && far < second.ahead[1]);
            }
        }
    }

    #[test]
    fn an_old_picture_is_put_where_it_was_taken() {
        for (projection, zoom) in [
            (Projection::Globe, 5.0),
            (Projection::Globe, 13.0),
            (Projection::Mercator, 4.0),
        ] {
            let step = 40.0 / 2f64.powf(zoom);
            let old = view(projection, 10.0, zoom, 15.0);
            let now = view(projection, 10.0 + step, zoom + 0.2, 21.0);
            let slice = Slice::all(&old).into_iter().next().unwrap();
            let s = Shot {
                around: old.clone(),
                view: old,
                slice,
                key: 1,
                small: true,
                number: 1,
            };
            let rows = s.rows(&now);
            for (dx, dy) in [(0.0, 0.0), (100.0, -80.0), (-200.0, 150.0)] {
                let w = now.world([dx, dy]);
                let q = if now.globe > 0.0 {
                    now.bend([dx, dy], 0.0).0.map(|v| v / now.radius)
                } else {
                    [dx, dy, 0.0]
                };
                let at = rows.map(|r| r[0] * q[0] + r[1] * q[1] + r[2] * q[2] + r[3]);
                let is = own(&s, w);
                let off = (at[0] - is[0]).hypot(at[1] - is[1]);
                assert!(off < 1e-6, "{projection:?} {zoom}: {at:?} {is:?}");
            }
        }
    }
}
