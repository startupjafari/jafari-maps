//! Shaded slopes and the raised surface.

use super::flat::{Cut, Layers, Onto, Slopes};
use super::globals::Globals;
use super::pipe::{GRID, Maker, SLICE_SAMPLES, attachment, texture_layout, view_group};
use super::solid::{Lit, Solid, no_terrain, terrain_layout};
use super::{Frame, GpuTerrain, ReliefFrame, Renderer};
use crate::camera::View;
use crate::cover::{Placement, Reach, from_above, local_rect};
use crate::effects::{Effects, Stage};
use crate::picture::Side;
use crate::terrain::{RIM, SLOPE_SIDE, Slope, Terrain};
use geoformat::raster::{CELLS, SAMPLES};
use std::cell::RefCell;
use std::collections::HashMap;

pub(super) const SLICES: usize = 4;

/// Each takes 32 bytes in all slices together.
const SLICE_PIXELS: f64 = 4e6;

/// What shaded slopes need. Made when they are first switched on.
pub(super) struct Shading {
    pub(super) layout: wgpu::BindGroupLayout,
    pub(super) pipeline: wgpu::RenderPipeline,
    /// Stands in for textures that a tile does not have.
    pub(super) blank: wgpu::TextureView,
    pub(super) nothing: wgpu::BindGroup,
}

/// What the raised surface needs. The flat map is first drawn from above into
/// a few slices, nearer ones in finer detail, and these cover the surface:
/// cascades as in shadow maps (Engel 2006), so every layer lies on the ground
/// exactly and keeps its shape.
pub(super) struct Raised {
    pub(super) layers: Layers,
    pub(super) shade: wgpu::RenderPipeline,
    pub(super) slopes: Option<wgpu::RenderPipeline>,
    pub(super) ground: wgpu::RenderPipeline,
    pub(super) mesh: Solid,
    pub(super) layout: wgpu::BindGroupLayout,
    /// Uniforms and their groups, one per slice.
    pub(super) globals: [wgpu::Buffer; SLICES],
    pub(super) groups: Vec<wgpu::BindGroup>,
    pub(super) target: Option<SliceTarget>,
}

pub(super) struct SliceTarget {
    pub(super) size: [u32; 2],
    /// Counts targets.
    pub(super) made: u64,
    pub(super) color: wgpu::TextureView,
    /// One; with a divider the ground as it is left and right of it. Each half
    /// is cut on the screen: in the pictures, which know no heights, a line
    /// that is straight on the screen would have to bend over every hill.
    pub(super) halves: Vec<Half>,
}

pub(super) struct Half {
    /// One by one, then all together.
    pub(super) layers: Vec<wgpu::TextureView>,
    pub(super) group: wgpu::BindGroup,
    /// The state of the map these pictures show.
    pub(super) key: u64,
}

/// A rectangle of the ground, turned with the view, that one picture shows.
pub(super) struct Slice {
    /// To the right of the centre, pixels: from, to.
    pub(super) across: [f64; 2],
    pub(super) ahead: [f64; 2],
    /// The next slice takes over here.
    pub(super) until: f64,
}

/// One picture to draw.
pub(super) struct Canvas<'a> {
    pub(super) number: usize,
    pub(super) slice: &'a Slice,
    pub(super) size: [u32; 2],
    pub(super) color: &'a wgpu::TextureView,
    pub(super) layer: &'a wgpu::TextureView,
    pub(super) side: Side,
}

impl Slice {
    /// As the shaders know it, `Globals.slices`.
    pub(super) fn uniform(&self) -> [f32; 4] {
        let ([l, r], [n, a]) = (self.across, self.ahead);
        [l, 1.0 / (r - l), a, 1.0 / (a - n)].map(|v| v as f32)
    }

    /// Size of the pictures. A tilted map needs few rows for much ground.
    fn texture(view: &View) -> [u32; 2] {
        let ratio = view.viewport.ratio.min(2.0);
        let (w, h) = (view.viewport.width * ratio, view.viewport.height * ratio);
        let wide = (w * 1.5).min(w.max(2560.0));
        // Whole steps: the size must not change with every pixel of a resize.
        [wide, h * 0.8].map(|v| ((v / 64.0).ceil() * 64.0) as u32)
    }

    /// Depth grows by the same factor in every slice, so all of them are
    /// about equally sharp on the screen.
    pub(super) fn all(view: &View) -> [Slice; SLICES] {
        let reach = Reach::new(view);
        let [near, far] = reach.ahead.map(|f| reach.depth(f));
        let factor = (far / near).max(1.001).powf(1.0 / SLICES as f64);
        let mut from = reach.ahead[0];
        std::array::from_fn(|i| {
            let depth = near * factor.powi(i as i32 + 1);
            let to = if i + 1 == SLICES {
                reach.ahead[1]
            } else {
                reach.at_depth(depth)
            };
            let to = to.max(from + 1.0);
            // Room for the filter on every side.
            let pad = (to - from) * 0.01;
            let wide = reach.sides.map(|s| s * reach.depth(to));
            let side = (wide[1] - wide[0]) * 0.01;
            let s = Slice {
                across: [wide[0] - side, wide[1] + side],
                ahead: [from - pad, to + pad],
                until: to,
            };
            from = to;
            s
        })
    }

    fn matrix(&self, view: &View) -> [[f32; 4]; 4] {
        let (sb, cb) = view.camera.bearing.to_radians().sin_cos();
        let ([l, r], [n, a]) = (self.across, self.ahead);
        let (kx, ky) = (2.0 / (r - l), 2.0 / (a - n));
        [
            [cb * kx, sb * ky, 0.0, 0.0],
            [sb * kx, -cb * ky, 0.0, 0.0],
            [0.0; 4],
            [-(l + r) / (r - l), -(n + a) / (a - n), 0.5, 1.0],
        ]
        .map(|c| c.map(|v| v as f32))
    }

    fn touches(&self, view: &View, p: Placement) -> bool {
        if view.globe > 0.0 {
            return from_above(view, p).is_some_and(|[lo, hi]| {
                lo[0] - 40.0 < self.across[1]
                    && hi[0] + 40.0 > self.across[0]
                    && lo[1] - 40.0 < self.ahead[1]
                    && hi[1] + 40.0 > self.ahead[0]
            });
        }
        let (sb, cb) = view.camera.bearing.to_radians().sin_cos();
        let (o, side) = local_rect(view, p);
        // Strokes reach a little out of their tile.
        let edge = side * 0.02 + 40.0;
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for (x, y) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let q = [o[0] + x * side, o[1] + y * side];
            let q = [q[0] * cb + q[1] * sb, q[0] * sb - q[1] * cb];
            for i in 0..2 {
                lo[i] = lo[i].min(q[i]);
                hi[i] = hi[i].max(q[i]);
            }
        }
        lo[0] - edge < self.across[1]
            && hi[0] + edge > self.across[0]
            && lo[1] - edge < self.ahead[1]
            && hi[1] + edge > self.ahead[0]
    }
}

impl Renderer {
    pub(super) fn shading(&self) -> &Shading {
        self.shading.get_or_init(|| {
            let layout = terrain_layout(&self.gpu.device);
            let pipeline = Maker {
                gpu: &self.gpu,
                shader: &self.shader,
                samples: self.gpu.samples,
                depth: true,
                layouts: &[Some(&self.gpu.layout), Some(&layout)],
            }
            .make("vs_shade", "fs_shade", GRID, false);
            let (nothing, blank) = no_terrain(&self.gpu, &layout);
            Shading {
                nothing,
                layout,
                pipeline,
                blank,
            }
        })
    }

    pub fn upload_terrain(&self, t: &Terrain, raised: bool) -> GpuTerrain {
        let s = self.shading();
        let side = SLOPE_SIDE as u32;
        let slopes = self.gpu.texture([side; 2], wgpu::TextureFormat::Rg16Float);
        self.gpu.write(
            &slopes,
            [0; 2],
            [SLOPE_SIDE; 2],
            bytemuck::cast_slice(&t.slope_texture()),
        );
        let heights = raised.then(|| {
            let h = self
                .gpu
                .texture([SAMPLES as u32; 2], wgpu::TextureFormat::R32Float);
            self.gpu
                .write(&h, [0; 2], [SAMPLES; 2], bytemuck::cast_slice(&t.heights));
            h
        });
        let view = slopes.create_view(&Default::default());
        let high = heights.as_ref().map(|h| h.create_view(&Default::default()));
        GpuTerrain {
            group: view_group(
                &self.gpu.device,
                &s.layout,
                &[&view, high.as_ref().unwrap_or(&s.blank)],
            ),
            bytes: SLOPE_SIDE * SLOPE_SIDE * 4 + if raised { SAMPLES * SAMPLES * 4 } else { 0 },
            slopes,
        }
    }

    /// Slopes of the neighbour at (`dx`, `dy`), from [`Terrain::rim_for`].
    pub fn write_rim(&self, t: &GpuTerrain, dx: i32, dy: i32, rim: &[Slope]) {
        let span = |d: i32| match d {
            -1 => (0, RIM),
            1 => (RIM + CELLS, RIM),
            _ => (RIM, CELLS),
        };
        let ((x, w), (y, h)) = (span(dx), span(dy));
        self.gpu
            .write(&t.slopes, [x, y], [w, h], bytemuck::cast_slice(rim));
    }

    pub(super) fn draw_ground(
        &self,
        pass: &mut wgpu::RenderPass,
        f: &Frame,
        r: &Raised,
        relief: &ReliefFrame,
        half: usize,
    ) {
        let Some(t) = r.target.as_ref().and_then(|t| t.halves.get(half)) else {
            return;
        };
        let (s, g) = (self.shading(), self.grids());
        pass.set_pipeline(&r.ground);
        pass.set_vertex_buffer(0, g.vertices.slice(..));
        pass.set_index_buffer(g.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.set_bind_group(2, &t.group, &[]);
        let first = f.pieces.len() + 1 + relief.contours.len();
        for (i, plot) in relief.plots.iter().enumerate() {
            let textures = plot.tile.map_or(&s.nothing, |t| &t.group);
            pass.set_bind_group(0, &self.gpu.group, &[(first + i) as u32 * self.gpu.stride]);
            pass.set_bind_group(1, textures, &[]);
            pass.draw_indexed(g.ranges[2].clone(), 0, 0..1);
        }
    }

    /// Draws the flat map from above into every slice.
    pub(super) fn draw_slices(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        f: &Frame,
        effects: &Effects,
        globals: &Globals,
        slices: &[Slice; SLICES],
        (number, side): (usize, Side),
    ) {
        let key = self.ground_key(f);
        let target = self.raised.as_mut().and_then(|r| r.target.as_mut());
        let Some(half) = target.and_then(|t| t.halves.get_mut(number)) else {
            return;
        };
        // Labels that fade do not change the ground.
        if half.key == key {
            return;
        }
        half.key = key;
        let Some(t) = self.raised.as_ref().and_then(|r| r.target.as_ref()) else {
            return;
        };
        for (i, slice) in slices.iter().enumerate() {
            let canvas = Canvas {
                number: i,
                slice,
                size: t.size,
                color: &t.color,
                layer: &t.halves[number].layers[i],
                side,
            };
            self.paint_slice(encoder, f, effects, globals, &canvas);
        }
    }

    /// Identity of what lies on the ground now.
    pub(super) fn ground_key(&self, f: &Frame) -> u64 {
        let key = f.relief.as_ref().map_or(0, |r| r.key);
        // Shadows of mountains come when they are ready.
        key.wrapping_add(self.sunlit.as_ref().map_or(0, |s| s.version << 1))
    }

    /// Draws the flat map from above into one slice.
    pub(super) fn paint_slice(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        f: &Frame,
        effects: &Effects,
        globals: &Globals,
        c: &Canvas,
    ) {
        let (Some(r), clear) = (&self.raised, globals.land.map(f64::from)) else {
            return;
        };
        let (i, s) = (c.number, c.slice);
        let mut g = *globals;
        g.matrix = s.matrix(f.view);
        g.slices[0] = s.uniform();
        let [l, a] = [s.across[1] - s.across[0], s.ahead[1] - s.ahead[0]];
        let texels = (f64::from(c.size[0]) / l).min(f64::from(c.size[1]) / a);
        // One texel here is what one device pixel is on the screen.
        g.misc[2] = texels as f32;
        g.eye[3] = 1.0;
        if f.view.globe > 0.0 {
            // A slice shows the globe from high above its centre.
            g.eye[..3].copy_from_slice(&[0.0, 0.0, g.globe[1] * 1e3]);
        }
        let slant = f.view.camera.pitch.to_radians().sin() / f.view.distance;
        let (sb, cb) = f.view.camera.bearing.to_radians().sin_cos();
        g.flat_map = [(sb * slant) as f32, (-cb * slant) as f32, 0.0, 1.0];
        self.gpu
            .queue
            .write_buffer(&r.globals[i], 0, bytemuck::bytes_of(&g));
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("slice"),
            color_attachments: &[Some(attachment(
                c.color,
                Some(c.layer),
                wgpu::Color {
                    r: clear[0],
                    g: clear[1],
                    b: clear[2],
                    a: 1.0,
                },
            ))],
            ..Default::default()
        });
        // Every layer asks for the same tiles.
        let known = RefCell::new(HashMap::new());
        let shown = |p: Placement| {
            let mut known = known.borrow_mut();
            *known.entry(p).or_insert_with(|| s.touches(f.view, p))
        };
        let onto = Onto {
            group: &r.groups[i],
            shown: &shown,
            cut: Cut::Half(c.side),
        };
        let slopes = Slopes {
            shade: Some(&r.shade),
            classes: r.slopes.as_ref(),
        };
        self.flat_layers(&mut pass, f, &r.layers, slopes, &onto);
        let stage = Stage::Ground { slice: true };
        let drape = |pass: &mut wgpu::RenderPass, lit: &Lit| {
            self.drape(pass, f, lit, &r.groups[i], &shown);
        };
        effects.draw(stage, &self.gpu, &r.groups[i], &mut pass, f, &drape);
        self.overlay(&mut pass, f, &r.layers, &r.groups[i]);
    }

    /// Shadows on the ground of a slice, which knows no heights by itself.
    fn drape(
        &self,
        pass: &mut wgpu::RenderPass,
        f: &Frame,
        lit: &Lit,
        group: &wgpu::BindGroup,
        shown: &dyn Fn(Placement) -> bool,
    ) {
        let (Some((_, pipeline)), Some(relief)) = (&lit.raised, &f.relief) else {
            return;
        };
        let (s, g) = (self.shading(), self.grids());
        pass.set_pipeline(pipeline);
        pass.set_vertex_buffer(0, g.vertices.slice(..));
        pass.set_index_buffer(g.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.set_bind_group(2, &lit.group, &[]);
        let first = f.pieces.len() + 1 + relief.contours.len();
        for (i, plot) in relief.plots.iter().enumerate() {
            if shown(plot.place) {
                pass.set_bind_group(0, group, &self.gpu.slot(first + i));
                pass.set_bind_group(1, plot.tile.map_or(&s.nothing, |t| &t.group), &[]);
                pass.draw_indexed(g.ranges[2].clone(), 0, 0..1);
            }
        }
    }

    /// Pipelines that colour slopes, on the screen and in the slices.
    pub(super) fn make_slopes(&mut self) {
        let make = |samples, depth| {
            Maker {
                gpu: &self.gpu,
                shader: &self.shader,
                samples,
                depth,
                layouts: &[Some(&self.gpu.layout), Some(&self.shading().layout)],
            }
            .make("vs_shade", "fs_slopes", GRID, false)
        };
        let flat = self.slopes.is_none().then(|| make(self.gpu.samples, true));
        let raised = self.raised.as_ref().is_some_and(|r| r.slopes.is_none());
        let raised = raised.then(|| make(SLICE_SAMPLES, false));
        self.slopes = flat.or(self.slopes.take());
        if let (Some(r), Some(p)) = (&mut self.raised, raised) {
            r.slopes = Some(p);
        }
    }

    /// Everything of the raised surface that does not depend on the view. A
    /// graphics card takes a fifth of a second for it: in the middle of a
    /// flight that is seen, on a map that stands it is not.
    pub fn warm_raised(&mut self, effects: &mut Effects) {
        self.grids();
        self.make_raised_pipelines();
        effects.warm(&self.gpu);
    }

    fn make_raised_pipelines(&mut self) {
        if self.raised.is_none() {
            let textures = &self.shading().layout;
            let layout = texture_layout(&self.gpu.device, &[(true, true)]);
            let maker = |samples, depth, layouts| Maker {
                gpu: &self.gpu,
                shader: &self.shader,
                samples,
                depth,
                layouts,
            };
            let main = Some(&self.gpu.layout);
            let globals = [0; SLICES].map(|_| {
                self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("slice"),
                    size: size_of::<Globals>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            });
            self.raised = Some(Raised {
                layers: maker(SLICE_SAMPLES, false, &[main]).layers(&self.picture_layout),
                shade: maker(SLICE_SAMPLES, false, &[main, Some(textures)])
                    .make("vs_shade", "fs_shade", GRID, false),
                slopes: None,
                ground: maker(
                    self.gpu.samples,
                    true,
                    &[main, Some(textures), Some(&layout)],
                )
                .make("vs_ground", "fs_ground", GRID, true),
                mesh: Self::usual(
                    &self.shader,
                    self.gpu.samples,
                    true,
                    &[main, Some(textures)],
                )
                .make(&self.gpu),
                groups: globals.iter().map(|g| self.group_for(g)).collect(),
                globals,
                layout,
                target: None,
            });
        }
    }

    /// `halves`: how many sets of slices, see [`SliceTarget::halves`].
    pub(super) fn make_raised(&mut self, view: &View, halves: usize) {
        self.make_raised_pipelines();
        let limit = self.gpu.device.limits().max_texture_dimension_2d.min(4096);
        let wish = Slice::texture(view).map(f64::from);
        // On sharp screens the ground is drawn a little softer instead of
        // taking hundreds of megabytes.
        let less = (SLICE_PIXELS / (wish[0] * wish[1])).sqrt().min(1.0);
        let size = wish.map(|v| ((v * less) as u32).clamp(16, limit));
        let Some(r) = &mut self.raised else { return };
        let old = r.target.take_if(|t| t.size == size);
        if old.as_ref().is_some_and(|t| t.halves.len() == halves) {
            r.target = old;
            return;
        }
        let make = |layers, samples| {
            self.gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("slices"),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: layers,
                },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format: self.gpu.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | if samples == 1 {
                        wgpu::TextureUsages::TEXTURE_BINDING
                    } else {
                        wgpu::TextureUsages::empty()
                    },
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        self.targets_made += 1;
        let mut target = old.unwrap_or_else(|| SliceTarget {
            size,
            made: self.targets_made,
            color: make(1, SLICE_SAMPLES).create_view(&Default::default()),
            halves: Vec::new(),
        });
        target.halves.truncate(halves);
        while target.halves.len() < halves {
            let pictures = make(SLICES as u32, 1);
            let all = pictures.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            });
            target.halves.push(Half {
                layers: (0..SLICES as u32)
                    .map(|i| {
                        pictures.create_view(&wgpu::TextureViewDescriptor {
                            dimension: Some(wgpu::TextureViewDimension::D2),
                            base_array_layer: i,
                            array_layer_count: Some(1),
                            ..Default::default()
                        })
                    })
                    .chain([all.clone()])
                    .collect(),
                group: view_group(&self.gpu.device, &r.layout, &[&all]),
                key: 0,
            });
        }
        r.target = Some(target);
    }

    /// Frees what only the raised surface needs.
    pub fn drop_raised(&mut self) {
        self.raised = None;
        self.draped = None;
    }
}
