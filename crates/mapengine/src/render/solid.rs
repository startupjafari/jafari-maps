//! Buildings.

use super::pipe::{Maker, VertexInput};
use super::{Frame, Renderer};
use crate::cover::Placement;
use crate::prepare::MeshVertex;
use crate::style::Group;
use geocore::Class;

const MESH: &[wgpu::VertexAttribute] =
    &wgpu::vertex_attr_array![0 => Sint16x2, 1 => Uint16x2, 2 => Snorm8x4, 3 => Sint16x2];

/// Buildings. Translucent ones are drawn twice, first only into the depth:
/// otherwise walls would shine through each other.
pub(super) struct Solid {
    pub(super) depth: wgpu::RenderPipeline,
    pub(super) color: wgpu::RenderPipeline,
}

impl Maker<'_> {
    pub(super) fn meshes(&self) -> Solid {
        let buffer = Some((size_of::<MeshVertex>(), false, &MESH[..3]));
        self.solid("vs_mesh", "fs_mesh", buffer)
    }

    /// Every building stands on the terrain of group 1.
    pub(super) fn raised_meshes(&self) -> Solid {
        let buffer = Some((size_of::<MeshVertex>(), false, MESH));
        self.solid("vs_raised", "fs_mesh", buffer)
    }

    fn solid(&self, vs: &str, fs: &str, buffer: VertexInput) -> Solid {
        Solid {
            depth: self.masked(vs, fs, buffer, true, wgpu::ColorWrites::empty()),
            color: self.make(vs, fs, buffer, true),
        }
    }
}

impl Renderer {
    pub(super) fn meshes(
        &self,
        pass: &mut wgpu::RenderPass,
        f: &Frame,
        solid: &Solid,
        group: &wgpu::BindGroup,
        shown: &dyn Fn(Placement) -> bool,
        raised: bool,
    ) {
        let clear = |c| f.look.class_alpha(c) < 1.0;
        if f.growth > 0.0
            && (f.look.alpha(Group::Buildings) < 1.0
                || clear(Class::BUILDING)
                || clear(Class::BUILDING_PART))
        {
            self.mesh_pass(pass, f, &solid.depth, group, shown, raised);
        }
        self.mesh_pass(pass, f, &solid.color, group, shown, raised);
    }

    pub(super) fn mesh_pass(
        &self,
        pass: &mut wgpu::RenderPass,
        f: &Frame,
        pipeline: &wgpu::RenderPipeline,
        group: &wgpu::BindGroup,
        shown: &dyn Fn(Placement) -> bool,
        raised: bool,
    ) {
        pass.set_pipeline(pipeline);
        for (i, (piece, tile)) in f.pieces.iter().enumerate() {
            let Some((v, idx, n)) = &tile.mesh else {
                continue;
            };
            if !shown(piece.place) {
                continue;
            }
            if raised {
                let floor = f.relief.as_ref().and_then(|r| r.floors.get(i)?.tile);
                let textures = floor.map_or(&self.shading().nothing, |t| &t.group);
                pass.set_bind_group(1, textures, &[]);
            }
            pass.set_bind_group(0, group, &[i as u32 * self.draw_stride]);
            pass.set_vertex_buffer(0, v.slice(..));
            pass.set_index_buffer(idx.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..*n, 0, 0..1);
        }
    }
}
