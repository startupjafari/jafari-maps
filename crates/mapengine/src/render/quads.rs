//! Labels, signs and marks: quads with a sprite, a box or an arc.

use super::pipe::Maker;
use super::{Frame, Renderer};
use crate::labels::Quad;
use crate::text::{ATLAS, Atlas};

pub(super) fn atlas(device: &wgpu::Device) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("atlas"),
        size: wgpu::Extent3d {
            width: ATLAS[0],
            height: ATLAS[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

pub(super) fn pipeline(maker: &Maker) -> wgpu::RenderPipeline {
    maker.make(
        "vs_quad",
        "fs_quad",
        Some((
            size_of::<Quad>(),
            true,
            &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x2, 2 => Uint16x4, 3 => Unorm8x4, 4 => Unorm8x4, 5 => Float32x3],
        )),
        false,
    )
}

impl Renderer {
    pub fn update_atlas(&self, atlas: &mut Atlas) {
        for (r, data) in atlas.pending.drain(..) {
            self.gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.atlas,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: r[0],
                        y: r[1],
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(r[2]),
                    rows_per_image: Some(r[3]),
                },
                wgpu::Extent3d {
                    width: r[2],
                    height: r[3],
                    depth_or_array_layers: 1,
                },
            );
        }
        atlas.restarted = false;
    }

    /// Uploads all quads of a frame, the lowest first; their number.
    pub(super) fn write_quads(&mut self, f: &Frame) -> u32 {
        let q = f.quads;
        let m = f.marks;
        let parts: [&[Quad]; 6] = [
            &m.points, &q.plates, &q.halos, &q.glyphs, &m.signs, &m.groups,
        ];
        let all: Vec<Quad> = parts.concat();
        self.quads.write(
            &self.gpu.device,
            &self.gpu.queue,
            bytemuck::cast_slice(&all),
        );
        all.len() as u32
    }

    pub(super) fn draw_quads(&self, pass: &mut wgpu::RenderPass, count: u32) {
        if count > 0 {
            pass.set_bind_group(0, &self.gpu.group, &[0]);
            pass.set_pipeline(&self.quad);
            pass.set_vertex_buffer(0, self.quads.buffer.slice(..));
            pass.draw(0..6, 0..count);
        }
    }
}
