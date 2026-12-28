//! Layers that lie on the ground: areas, slopes, lines, pictures, and what the
//! application draws there.

use super::pipe::{GRID, Maker};
use super::solid::Solid;
use super::{Frame, GpuTile, ReliefFrame, Renderer};
use crate::cells::visible;
use crate::cover::{Piece, Placement};
use crate::overlay::{AreaVertex, Step, Stroke};
use crate::picture::Side;
use crate::prepare::{FILL_WATER, FillVertex, LINE_BUILDING, LINE_ROAD, LINE_TUNNEL, LineInstance};
use crate::style::Row;
use wgpu::util::DeviceExt;

const GRIDS: [i32; 3] = [1, 16, 64];

/// Pipelines of the layers that lie on the ground.
pub(super) struct Layers {
    pub(super) area: wgpu::RenderPipeline,
    pub(super) line: wgpu::RenderPipeline,
    pub(super) casing: wgpu::RenderPipeline,
    pub(super) mesh: Solid,
    pub(super) user_area: wgpu::RenderPipeline,
    pub(super) stroke: wgpu::RenderPipeline,
    pub(super) picture: wgpu::RenderPipeline,
    /// Pictures of the night, added to what is below.
    pub(super) lights: wgpu::RenderPipeline,
}

/// Which pictures a pass shows.
#[derive(Clone, Copy)]
pub(super) enum Cut {
    /// Those of one half of the map, everywhere; `Both`: all of them.
    Half(Side),
    /// Each half in its part of the screen, `at` is the first pixel of the
    /// right one.
    Screen { at: u32, size: [u32; 2] },
}

impl Cut {
    /// Calls `draw` for every half with everything outside of it cut off.
    pub(super) fn each(
        self,
        pass: &mut wgpu::RenderPass,
        mut draw: impl FnMut(&mut wgpu::RenderPass, Side),
    ) {
        let (at, [w, h]) = match self {
            Cut::Half(half) => return draw(pass, half),
            Cut::Screen { at, size } => (at.min(size[0]), size),
        };
        for (half, from, to) in [(Side::Left, 0, at), (Side::Right, at, w)] {
            if from < to {
                pass.set_scissor_rect(from, 0, to - from, h);
                draw(pass, half);
            }
        }
        pass.set_scissor_rect(0, 0, w, h);
    }
}

/// Where layers are drawn: uniforms of the frame, and what is seen there.
pub(super) struct Onto<'a> {
    pub(super) group: &'a wgpu::BindGroup,
    pub(super) shown: &'a dyn Fn(Placement) -> bool,
    pub(super) cut: Cut,
}

/// Pipelines that draw the slopes of the ground, as far as they are made.
#[derive(Clone, Copy)]
pub(super) struct Slopes<'a> {
    pub(super) shade: Option<&'a wgpu::RenderPipeline>,
    pub(super) classes: Option<&'a wgpu::RenderPipeline>,
}

/// Vertices that cost less than one more call.
pub(super) const GAP: u32 = 1200;

/// Whether anything of a row of the style can be seen.
fn has(rows: &[Row], row: u32, of: impl Fn(&Row) -> f32) -> bool {
    rows.get(row as usize).is_none_or(|r| of(r) > 0.0)
}

/// Square grids of [`GRIDS`] cells; the last one has a skirt.
pub(super) struct Grids {
    pub(super) vertices: wgpu::Buffer,
    pub(super) indices: wgpu::Buffer,
    pub(super) ranges: [std::ops::Range<u32>; 3],
}

impl Maker<'_> {
    pub(super) fn layers(&self, picture: &wgpu::BindGroupLayout) -> Layers {
        let with_picture = [self.layouts[0], Some(picture)];
        let pictures = Maker {
            layouts: &with_picture,
            ..*self
        };
        let line_attributes = wgpu::vertex_attr_array![0 => Sint16x4, 1 => Uint16x2, 2 => Float32];
        let line_buffer = Some((size_of::<LineInstance>(), true, &line_attributes[..]));
        Layers {
            area: self.make(
                "vs_area",
                "fs_area",
                Some((
                    size_of::<FillVertex>(),
                    false,
                    &wgpu::vertex_attr_array![0 => Sint16x2, 1 => Uint16x2],
                )),
                false,
            ),
            line: self.make("vs_line", "fs_line", line_buffer, false),
            casing: self.make("vs_casing", "fs_line", line_buffer, false),
            mesh: Renderer::usual(self.shader, self.samples, self.depth, self.layouts).make(self.gpu),
            user_area: self.make(
                "vs_user_area",
                "fs_area",
                Some((
                    size_of::<AreaVertex>(),
                    false,
                    &wgpu::vertex_attr_array![0 => Float32x2, 1 => Unorm8x4],
                )),
                false,
            ),
            stroke: self.make(
                "vs_stroke",
                "fs_stroke",
                Some((
                    size_of::<Stroke>(),
                    true,
                    &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Unorm8x4, 3 => Unorm8x4, 4 => Float32x2],
                )),
                false,
            ),
            picture: pictures.make("vs_picture", "fs_picture", GRID, false),
            lights: pictures.adding("vs_lights", "fs_lights", GRID),
        }
    }
}

/// Grids of [`GRIDS`] cells over one tile.
fn grids() -> (Vec<[i16; 4]>, Vec<u32>, [std::ops::Range<u32>; 3]) {
    let (mut v, mut i) = (Vec::new(), Vec::new());
    let ranges = GRIDS.map(|n| {
        let start = i.len() as u32;
        // The skirt is one more ring of cells folded down.
        let s = i32::from(n == 64);
        let base = v.len() as u32;
        let side = (n + 1 + 2 * s) as u32;
        for y in -s..=n + s {
            for x in -s..=n + s {
                let inside = |k: i32| (k.clamp(0, n) * 4096 / n) as i16;
                let out = x < 0 || y < 0 || x > n || y > n;
                v.push([inside(x), inside(y), i16::from(out), 0]);
            }
        }
        for y in 0..side - 1 {
            for x in 0..side - 1 {
                let a = base + y * side + x;
                i.extend([a, a + 1, a + side, a + 1, a + side + 1, a + side]);
            }
        }
        start..i.len() as u32
    });
    (v, i, ranges)
}

impl Renderer {
    pub(super) fn grids(&self) -> &Grids {
        self.grids.get_or_init(|| {
            let (vertices, indices, ranges) = grids();
            let make = |usage, contents| {
                self.gpu
                    .device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("grid"),
                        contents,
                        usage,
                    })
            };
            Grids {
                vertices: make(wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&vertices)),
                indices: make(wgpu::BufferUsages::INDEX, bytemuck::cast_slice(&indices)),
                ranges,
            }
        })
    }

    /// Layers on the ground, from the lowest to the highest.
    pub(super) fn flat_layers(
        &self,
        pass: &mut wgpu::RenderPass,
        f: &Frame,
        p: &Layers,
        slopes: Slopes,
        onto: &Onto,
    ) {
        let &Onto { group, shown, .. } = onto;
        let slot = |i: usize| [i as u32 * self.gpu.stride];
        let overlay = f.pieces.len();
        let fills = |pass: &mut wgpu::RenderPass, keys: std::ops::RangeInclusive<u32>| {
            pass.set_pipeline(&p.area);
            for key in keys {
                for (i, (piece, tile)) in f.pieces.iter().enumerate() {
                    let Some((v, idx)) = &tile.fills else {
                        continue;
                    };
                    if !shown(piece.place) {
                        continue;
                    }
                    let mut bound = false;
                    for r in tile.fill_ranges.iter().filter(|r| r.key == key) {
                        let all = r.start..r.start + r.count;
                        let inked = |row| has(f.rows, row, |r| r.ink[3]);
                        let cells = f.seen.ground[i];
                        visible(&tile.fill_spans, all, cells, GAP, inked, |part| {
                            if !std::mem::replace(&mut bound, true) {
                                pass.set_bind_group(0, group, &slot(i));
                                pass.set_vertex_buffer(0, v.slice(..));
                                pass.set_index_buffer(idx.slice(..), wgpu::IndexFormat::Uint32);
                            }
                            pass.draw_indexed(part, 0, 0..1);
                        });
                    }
                }
            }
        };
        let strips = |pass: &mut wgpu::RenderPass,
                      (tiles, cells): (&[(Piece, &GpuTile)], &[u64]),
                      first: usize,
                      key: u32,
                      casing: bool| {
            let drawn = |row| {
                has(f.rows, row, |r| {
                    let [ink, size] = [[r.ink[3], r.casing[3]], [r.size[0], r.size[1]]];
                    ink[usize::from(casing)].min(size[usize::from(casing)])
                })
            };
            for (i, (piece, tile)) in tiles.iter().enumerate() {
                let Some(v) = &tile.lines else { continue };
                if !shown(piece.place) {
                    continue;
                }
                for r in tile.line_ranges.iter().filter(|r| r.key == key) {
                    let all = r.start..r.start + r.count;
                    let mut bound = false;
                    visible(&tile.line_spans, all, cells[i], GAP / 6, drawn, |part| {
                        if !std::mem::replace(&mut bound, true) {
                            pass.set_bind_group(0, group, &slot(first + i));
                        }
                        // An offset instead of a first instance: WebGL 2 has none.
                        let size = size_of::<LineInstance>() as u64;
                        pass.set_vertex_buffer(0, v.slice(u64::from(part.start) * size..));
                        pass.draw(0..6, 0..part.end - part.start);
                    });
                }
            }
        };
        let lines = |pass: &mut wgpu::RenderPass, key: u32, casing: bool| {
            pass.set_pipeline(if casing { &p.casing } else { &p.line });
            strips(pass, (&f.pieces, &f.seen.ground), 0, key, casing);
        };
        let mut keys: Vec<u32> = f
            .pieces
            .iter()
            .flat_map(|(_, t)| t.line_ranges.iter().map(|r| r.key))
            .collect();
        keys.sort_unstable();
        keys.dedup();

        let tilted = |pass: &mut wgpu::RenderPass, r: &ReliefFrame, pipeline| {
            let first = overlay + 1 + r.contours.len();
            self.set_grids(pass);
            pass.set_pipeline(pipeline);
            for (i, plot) in r.plots.iter().enumerate() {
                if let Some(t) = plot.tile
                    && shown(plot.place)
                {
                    pass.set_bind_group(0, group, &slot(first + i));
                    pass.set_bind_group(1, &t.group, &[]);
                    pass.draw_indexed(self.grid(f, plot.place), 0, 0..1);
                }
            }
        };
        let classes = |pass: &mut wgpu::RenderPass| {
            if let (Some(r), Some(pipeline)) = (&f.relief, slopes.classes)
                && r.slopes > 0.0
            {
                tilted(pass, r, pipeline);
            }
        };
        // Under a picture of the ground nobody would see them.
        let covered = f.sheets.iter().any(|s| !s.night);

        fills(pass, 0..=0);
        if let Some(r) = &f.relief {
            let contours = overlay + 1;
            if !covered {
                classes(pass);
            }
            if let (Some(pipeline), true) = (slopes.shade, r.shade > 0.0) {
                tilted(pass, r, pipeline);
            }
            if !r.contours.is_empty() {
                pass.set_pipeline(&p.line);
                strips(pass, (&r.contours, &f.seen.contours), contours, 0, false);
            }
        }
        lines(pass, 0, false);
        fills(pass, FILL_WATER..=FILL_WATER + 1);
        self.sheets(pass, f, &p.picture, false, onto);
        if covered {
            classes(pass);
        }
        self.sunshine(pass, f, onto);
        // Elsewhere they come after the night, see `Renderer::draw`.
        if f.raised() {
            self.sheets(pass, f, &p.lights, true, onto);
        }
        let flat = f.growth <= 0.0;
        for key in keys.into_iter().filter(|k| *k > 0) {
            if key == LINE_BUILDING {
                if flat {
                    self.meshes(pass, f, &p.mesh, group, shown, false);
                    lines(pass, key, true);
                }
            } else if key == LINE_ROAD || key == LINE_TUNNEL || key > LINE_ROAD {
                // All edges below all surfaces, so junctions are open.
                lines(pass, key, true);
                lines(pass, key, false);
            } else {
                lines(pass, key, false);
            }
        }
    }

    /// Pictures of the day or those of the night.
    pub(super) fn sheets(
        &self,
        pass: &mut wgpu::RenderPass,
        f: &Frame,
        pipeline: &wgpu::RenderPipeline,
        night: bool,
        onto: &Onto,
    ) {
        if f.sheets.iter().all(|s| s.night != night) {
            return;
        }
        let first = Self::first_sheet(f);
        self.set_grids(pass);
        pass.set_pipeline(pipeline);
        onto.cut.each(pass, |pass, half| {
            for (i, s) in f.sheets.iter().enumerate() {
                if s.night == night && s.side.on(half) && (onto.shown)(s.place) {
                    pass.set_bind_group(0, onto.group, &self.gpu.slot(first + i));
                    pass.set_bind_group(1, &s.gpu.group, &[]);
                    pass.draw_indexed(self.grid(f, s.place), 0, 0..1);
                }
            }
        });
    }

    pub(super) fn set_grids(&self, pass: &mut wgpu::RenderPass) {
        let g = self.grids();
        pass.set_vertex_buffer(0, g.vertices.slice(..));
        pass.set_index_buffer(g.indices.slice(..), wgpu::IndexFormat::Uint32);
    }

    /// Cells of a tile that lies on the ground: more where that is bent.
    pub(super) fn grid(&self, f: &Frame, p: Placement) -> std::ops::Range<u32> {
        // Large tiles of a small body would show their corners on its rim.
        const ROUND: u8 = 4;
        let n = match f.view.globe > 0.0 {
            true if f.view.exact() && p.id.z < ROUND => 2,
            on => usize::from(on),
        };
        self.grids().ranges[n].clone()
    }

    /// Slot of the first sheet: after everything of [`Self::slots`] before.
    pub(super) fn first_sheet(f: &Frame) -> usize {
        let relief = f.relief.as_ref();
        f.pieces.len() + 1 + relief.map_or(0, |r| r.contours.len() + r.plots.len())
    }

    pub(super) fn overlay(
        &self,
        pass: &mut wgpu::RenderPass,
        f: &Frame,
        p: &Layers,
        group: &wgpu::BindGroup,
    ) {
        let Some(b) = f.overlay else { return };
        pass.set_bind_group(0, group, &[f.pieces.len() as u32 * self.gpu.stride]);
        for step in &b.steps {
            match *step {
                Step::Area { start, count } => {
                    pass.set_pipeline(&p.user_area);
                    pass.set_vertex_buffer(0, self.user_vertices.buffer.slice(..));
                    pass.set_index_buffer(
                        self.user_indices.buffer.slice(..),
                        wgpu::IndexFormat::Uint32,
                    );
                    pass.draw_indexed(start..start + count, 0, 0..1);
                }
                Step::Strokes { start, count } if count > 0 => {
                    pass.set_pipeline(&p.stroke);
                    let size = size_of::<Stroke>() as u64;
                    pass.set_vertex_buffer(0, self.strokes.buffer.slice(u64::from(start) * size..));
                    pass.draw(0..6, 0..count);
                }
                Step::Strokes { .. } => {}
            }
        }
    }
}
