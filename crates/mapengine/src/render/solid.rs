//! Buildings.

use super::flat::GAP;
use super::pipe::{Depth, Recipe, texture_layout, view_group};
use super::{Frame, Gpu, GpuTerrain, GpuTile, Renderer};
use crate::cells::visible;
use crate::cover::Placement;
use crate::prepare::MeshVertex;
use crate::style::Group;
use geocore::Class;

const MESH: &[wgpu::VertexAttribute] =
    &wgpu::vertex_attr_array![0 => Sint16x2, 1 => Uint16x2, 2 => Snorm8x4, 3 => Sint16x2];

/// Colours of single buildings, see [`GpuTile::paint`].
const PAINT: &[wgpu::VertexAttribute] = &wgpu::vertex_attr_array![4 => Unorm8x4];

/// Buildings. Translucent ones are drawn twice, first only into the depth:
/// otherwise walls would shine through each other.
pub struct Solid {
    depth: wgpu::RenderPipeline,
    color: wgpu::RenderPipeline,
    /// For tiles with colours of their own; made when there is one.
    painted: Option<wgpu::RenderPipeline>,
}

/// How to make a [`Solid`].
pub(crate) struct Mesh<'a> {
    pub(crate) shader: &'a wgpu::ShaderModule,
    /// With `_painted` behind it: the entry for painted tiles.
    pub(crate) vs: &'a str,
    pub(crate) fs: &'a str,
    pub(crate) layouts: &'a [Option<&'a wgpu::BindGroupLayout>],
    /// Every building stands on the terrain of group 1.
    pub(crate) raised: bool,
    pub(crate) samples: u32,
    /// The target has a depth.
    pub(crate) depth: bool,
}

/// Buffer 0 of buildings.
pub(super) fn vertices(raised: bool) -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: size_of::<MeshVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: if raised { MESH } else { &MESH[..3] },
    }
}

impl Mesh<'_> {
    fn pipeline(&self, gpu: &Gpu, painted: bool, mask: wgpu::ColorWrites) -> wgpu::RenderPipeline {
        let paint = wgpu::VertexBufferLayout {
            array_stride: 4,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: PAINT,
        };
        let buffers = [Some(vertices(self.raised)), Some(paint)];
        let vs = format!("{}{}", self.vs, if painted { "_painted" } else { "" });
        gpu.assemble(&Recipe {
            shader: self.shader,
            vs: &vs,
            fs: self.fs,
            buffers: &buffers[..if painted { 2 } else { 1 }],
            layouts: self.layouts,
            samples: self.samples,
            depth: self.depth.then_some(Depth::Write),
            blend: wgpu::BlendState::ALPHA_BLENDING,
            mask,
        })
    }

    pub(crate) fn make(&self, gpu: &Gpu) -> Solid {
        Solid {
            depth: self.pipeline(gpu, false, wgpu::ColorWrites::empty()),
            color: self.pipeline(gpu, false, wgpu::ColorWrites::ALL),
            painted: None,
        }
    }

    pub(crate) fn paint(&self, gpu: &Gpu, s: &mut Solid) {
        if s.painted.is_none() {
            s.painted = Some(self.pipeline(gpu, true, wgpu::ColorWrites::ALL));
        }
    }
}

/// Buildings and ground in the light of an effect.
pub struct Lit {
    pub(crate) flat: Solid,
    /// Buildings on the raised surface, and its shadows in the slices.
    pub(crate) raised: Option<(Solid, wgpu::RenderPipeline)>,
    pub(crate) group: wgpu::BindGroup,
}

/// What a pipeline draws all buildings with.
pub(crate) struct Meshes<'a> {
    pub(crate) gpu: &'a Gpu,
    /// Group 0.
    pub(crate) group: &'a wgpu::BindGroup,
    /// On the raised surface: group 1 where a tile has no terrain.
    pub(crate) raised: Option<&'a wgpu::BindGroup>,
    pub(crate) shown: &'a dyn Fn(Placement) -> bool,
}

impl Meshes<'_> {
    /// `tiles`: slot, place, buffers and the terrain below.
    fn tile<'t>(
        &self,
        pass: &mut wgpu::RenderPass,
        slot: usize,
        place: Placement,
        tile: &'t GpuTile,
        floor: Option<&GpuTerrain>,
    ) -> Option<(&'t wgpu::Buffer, u32)> {
        let (v, idx, n) = tile.mesh.as_ref()?;
        if !(self.shown)(place) {
            return None;
        }
        if let Some(nothing) = self.raised {
            pass.set_bind_group(1, floor.map_or(nothing, |t| &t.group), &[]);
        }
        pass.set_bind_group(0, self.group, &self.gpu.slot(slot));
        pass.set_index_buffer(idx.slice(..), wgpu::IndexFormat::Uint32);
        Some((v, *n))
    }

    fn draw(
        &self,
        pass: &mut wgpu::RenderPass,
        f: &Frame,
        plain: &wgpu::RenderPipeline,
        painted: Option<&wgpu::RenderPipeline>,
    ) {
        pass.set_pipeline(plain);
        let mut was = false;
        // Walls without a height have no area.
        let flat = f.growth <= 0.0;
        for (i, (piece, tile)) in f.pieces.iter().enumerate() {
            let floor = f.relief.as_ref().and_then(|r| r.floors.get(i)?.tile);
            let cells = if flat {
                f.seen.ground[i]
            } else {
                f.seen.solid[i]
            };
            if cells == 0 {
                continue;
            }
            let Some((v, n)) = self.tile(pass, i, piece.place, tile, floor) else {
                continue;
            };
            let paint = painted.and_then(|p| Some((p, tile.paint.as_ref()?)));
            if paint.is_some() != was {
                was = paint.is_some();
                pass.set_pipeline(paint.map_or(plain, |p| p.0));
            }
            pass.set_vertex_buffer(0, v.slice(..));
            if let Some((_, colors)) = paint {
                pass.set_vertex_buffer(1, colors.slice(..));
            }
            let all = 0..if flat { tile.roofs } else { n };
            visible(
                &tile.mesh_spans,
                all,
                cells,
                GAP,
                |_| true,
                |part| {
                    pass.draw_indexed(part, 0, 0..1);
                },
            );
        }
    }

    /// All that throws a shadow, those out of sight as well.
    pub(crate) fn cast(
        &self,
        pass: &mut wgpu::RenderPass,
        f: &Frame,
        pipeline: &wgpu::RenderPipeline,
    ) {
        pass.set_pipeline(pipeline);
        let floors = f.relief.iter().flat_map(|r| &r.floors).map(|p| p.tile);
        let floors = floors.chain(std::iter::repeat(None));
        let seen = f.pieces.iter().zip(floors).enumerate();
        let seen = seen.map(|(i, ((p, t), floor))| (i, p.place, *t, floor));
        let first = Renderer::first_sheet(f) + f.sheets.len();
        let more = f.casters.iter().enumerate();
        let more = more.map(|(i, (p, t))| (first + i, p.place, *t, p.tile));
        for (slot, place, tile, floor) in seen.chain(more) {
            if let Some((v, n)) = self.tile(pass, slot, place, tile, floor) {
                pass.set_vertex_buffer(0, v.slice(..));
                pass.draw_indexed(0..n, 0, 0..1);
            }
        }
    }
}

/// Group 1 of everything on the raised surface: slopes and heights.
pub(crate) fn terrain_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    texture_layout(device, &[(true, false), (false, false)])
}

/// Stands in for the textures that a tile does not have: all of them, and the
/// heights alone.
pub(crate) fn no_terrain(
    gpu: &Gpu,
    layout: &wgpu::BindGroupLayout,
) -> (wgpu::BindGroup, wgpu::TextureView) {
    let blank = |format| gpu.texture([1, 1], format).create_view(&Default::default());
    let level = blank(wgpu::TextureFormat::Rg16Float);
    let blank = blank(wgpu::TextureFormat::R32Float);
    (view_group(&gpu.device, layout, &[&level, &blank]), blank)
}

impl Renderer {
    /// How buildings are drawn in the usual light: on the screen, in the
    /// slices, on the raised surface.
    pub(super) fn usual<'a>(
        shader: &'a wgpu::ShaderModule,
        samples: u32,
        depth: bool,
        layouts: &'a [Option<&'a wgpu::BindGroupLayout>],
    ) -> Mesh<'a> {
        let raised = layouts.len() > 1;
        Mesh {
            shader,
            vs: if raised { "vs_raised" } else { "vs_mesh" },
            fs: "fs_mesh",
            layouts,
            raised,
            samples,
            depth,
        }
    }

    pub(super) fn meshes(
        &self,
        pass: &mut wgpu::RenderPass,
        f: &Frame,
        solid: &Solid,
        group: &wgpu::BindGroup,
        shown: &dyn Fn(Placement) -> bool,
        raised: bool,
    ) {
        let m = Meshes {
            gpu: &self.gpu,
            group,
            raised: raised.then(|| &self.shading().nothing),
            shown,
        };
        let clear = |c| f.look.class_alpha(c) < 1.0;
        if f.growth > 0.0
            && (f.look.alpha(Group::Buildings) < 1.0
                || clear(Class::BUILDING)
                || clear(Class::BUILDING_PART))
        {
            m.draw(pass, f, &solid.depth, None);
        }
        m.draw(pass, f, &solid.color, solid.painted.as_ref());
    }

    /// Colours of the vertices of one tile; `None` when there is nothing to
    /// paint.
    pub fn paint(&self, tile: &mut GpuTile, colors: Option<&[[u8; 4]]>) {
        use wgpu::util::DeviceExt;
        tile.bytes -= tile.paint.take().map_or(0, |b| b.size() as usize);
        tile.paint = colors.map(|c| {
            self.gpu
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("paint"),
                    contents: bytemuck::cast_slice(c),
                    usage: wgpu::BufferUsages::VERTEX,
                })
        });
        tile.bytes += tile.paint.as_ref().map_or(0, |b| b.size() as usize);
    }
}
