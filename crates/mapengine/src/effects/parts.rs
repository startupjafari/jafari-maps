//! What the effects that draw data of the application share: places relative
//! to an anchor, copies of the flat world, heights of the ground.

use crate::camera::{Ground, View, World};
use crate::cover;
use crate::render::Gpu;
use crate::terrain::Terrain;
use bytemuck::Pod;
use geocore::TileId;
use std::f64::consts::TAU;
use std::marker::PhantomData;
use std::sync::Arc;

/// The flat world repeats itself; a wide window shows so many of them.
pub(super) const COPIES: usize = 6;

/// A part of an overlay under the pointer.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub overlay: String,
    pub index: u32,
    pub at: World,
    pub min: World,
    pub max: World,
}

/// An effect with several overlays of the application in it.
pub trait Layered: super::Effect {
    fn remove(&mut self, id: &str);
    fn is_empty(&self) -> bool;
    fn set_opacity(&mut self, id: &str, opacity: f32);
}

/// `text` after `above.wgsl`.
pub(super) fn shader(gpu: &Gpu, text: &str) -> wgpu::ShaderModule {
    gpu.shader(&whole(text))
}

fn whole(text: &str) -> String {
    format!("{}\n{text}", include_str!("../shaders/above.wgsl"))
}

/// Like [`World::from_lnglat`], but goes on towards the poles: the globe shows
/// what the flat map leaves out.
pub(super) fn world(lng: f64, lat: f64) -> World {
    let lat = lat.clamp(-89.9, 89.9).to_radians();
    World {
        x: lng / 360.0 + 0.5,
        y: 0.5 - (std::f64::consts::FRAC_PI_4 + lat / 2.0).tan().ln() / TAU,
    }
}

/// Uniforms of group 2, one entry for every copy of the world.
pub(super) struct Slots<T> {
    buffer: wgpu::Buffer,
    group: wgpu::BindGroup,
    stride: u32,
    used: u32,
    kind: PhantomData<T>,
}

impl<T: Pod> Slots<T> {
    /// With as many textures from binding 1 on.
    pub fn layout(gpu: &Gpu, textures: u32) -> wgpu::BindGroupLayout {
        let own = wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: true,
                min_binding_size: wgpu::BufferSize::new(size_of::<T>() as u64),
            },
            count: None,
        };
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let entries: Vec<_> = std::iter::once(own)
            .chain((1..=textures).map(texture))
            .collect();
        gpu.device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("own"),
                entries: &entries,
            })
    }

    pub fn new(gpu: &Gpu, layout: &wgpu::BindGroupLayout, textures: &[&wgpu::TextureView]) -> Self {
        let align = gpu.device.limits().min_uniform_buffer_offset_alignment;
        let stride = (size_of::<T>() as u32).next_multiple_of(align);
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("own"),
            size: u64::from(stride) * COPIES as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let own = wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer: &buffer,
                offset: 0,
                size: wgpu::BufferSize::new(size_of::<T>() as u64),
            }),
        };
        let textures = (1..).zip(textures).map(|(i, v)| wgpu::BindGroupEntry {
            binding: i,
            resource: wgpu::BindingResource::TextureView(v),
        });
        let entries: Vec<_> = std::iter::once(own).chain(textures).collect();
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("own"),
            layout,
            entries: &entries,
        });
        Self {
            buffer,
            group,
            stride,
            used: 0,
            kind: PhantomData,
        }
    }

    pub fn write(&mut self, gpu: &Gpu, all: impl Iterator<Item = T>) {
        self.used = 0;
        for v in all.take(COPIES) {
            let at = u64::from(self.used * self.stride);
            gpu.queue
                .write_buffer(&self.buffer, at, bytemuck::bytes_of(&v));
            self.used += 1;
        }
    }

    /// Calls `draw` once for every entry, with group 2 set.
    pub fn each(&self, pass: &mut wgpu::RenderPass, mut draw: impl FnMut(&mut wgpu::RenderPass)) {
        for i in 0..self.used {
            pass.set_bind_group(2, &self.group, &[i * self.stride]);
            draw(pass);
        }
    }

    pub fn bytes(&self) -> usize {
        self.buffer.size() as usize
    }
}

/// Where an anchor is in local pixels, for every copy of the world whose part
/// `across` (from the anchor, in worlds) may be on the screen.
pub(super) fn copies(view: &View, anchor: World, across: [f64; 2]) -> Vec<[f64; 2]> {
    let dx = anchor.x - view.camera.center.x;
    let y = (anchor.y - view.camera.center.y) * view.world_size;
    if view.globe >= 1.0 {
        // The globe has only one, whatever the longitude.
        return vec![[(dx - dx.round()) * view.world_size, y]];
    }
    let wide = cover::ground(view)
        .iter()
        .fold(0f64, |a, p| a.max(p[0].abs()));
    // What stands high leans out of the middle of the screen; on the way to
    // the globe more is seen than on the plane.
    let half = wide / view.world_size * (1.2 + view.globe) + 0.01;
    (-3..=3)
        .map(|k| dx + f64::from(k))
        .filter(|x| x + across[0] <= half && x + across[1] >= -half)
        .map(|x| [x * view.world_size, y])
        .take(COPIES)
        .collect()
}

/// Whether two views show the same.
pub(super) fn same(a: &View, b: &View) -> bool {
    let ground = |v: &View| {
        v.ground()
            .map(|g| (Arc::as_ptr(&g.tiles), g.base.to_bits()))
    };
    a.camera == b.camera
        && a.viewport == b.viewport
        && a.globe == b.globe
        && a.rise == b.rise
        && ground(a) == ground(b)
}

/// Whether the part `down` of the world may be on the screen.
pub(super) fn level(view: &View, down: [f64; 2]) -> bool {
    if view.globe > 0.0 {
        return true;
    }
    let reach = cover::ground(view).map(|p| view.camera.center.y + p[1] / view.world_size);
    let (lo, hi) = reach
        .iter()
        .fold((f64::MAX, f64::MIN), |a, y| (a.0.min(*y), a.1.max(*y)));
    let room = (hi - lo) * 0.3;
    down[0] <= hi + room && down[1] >= lo - room
}

/// So far from the anchor `f32` would show steps.
pub(super) fn stale(view: &View, anchor: World) -> bool {
    let [x, y] = view.local(anchor);
    x.hypot(y) > 1e6
}

type Tiles = Arc<Vec<(TileId, Arc<Terrain>)>>;

/// Remembers which tiles the heights were taken from.
#[derive(Default)]
pub(super) struct Floors {
    tiles: Option<Tiles>,
}

impl Floors {
    /// True when heights have to be asked again.
    pub fn changed(&mut self, view: &View) -> bool {
        let now = view.ground().map(|g: &Ground| &g.tiles);
        let same = match (&self.tiles, now) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.tiles = now.cloned();
        }
        !same
    }
}

/// Metres above the sea of the raised surface; 0 when the map is flat.
pub(super) fn floor(view: &View, w: World) -> f64 {
    match view.ground() {
        Some(g) if view.rise > 0.0 => view.height(view.local(w)) / view.rise + g.base,
        _ => 0.0,
    }
}

/// Buffers follow the size of the data down as well.
pub(super) fn fit(
    gpu: &Gpu,
    s: &mut Option<crate::render::Stream>,
    usage: wgpu::BufferUsages,
    data: &[u8],
) {
    if data.is_empty() {
        *s = None;
        return;
    }
    let size = data.len() as u64;
    if s.as_ref()
        .is_none_or(|s| s.buffer.size() < size || s.buffer.size() > size * 4)
    {
        *s = Some(crate::render::Stream::new(&gpu.device, usage, size));
    }
    if let Some(s) = s {
        s.write(&gpu.device, &gpu.queue, data);
    }
}

pub(super) fn sized(all: &[&Option<crate::render::Stream>]) -> usize {
    all.iter()
        .filter_map(|s| Some(s.as_ref()?.buffer.size() as usize))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use wgpu::naga::{front::wgsl, valid};

    #[test]
    fn the_shaders_are_valid() {
        for (name, text) in [
            ("flow", include_str!("../shaders/flow.wgsl")),
            ("flyers", include_str!("../shaders/flyers.wgsl")),
            ("heat", include_str!("../shaders/heat.wgsl")),
            ("hexes", include_str!("../shaders/hexes.wgsl")),
            ("moments", include_str!("../shaders/moments.wgsl")),
            ("solids", include_str!("../shaders/solids.wgsl")),
            ("wind", include_str!("../shaders/wind.wgsl")),
        ] {
            let source = crate::shaders::with_common(&whole(text));
            let module = wgsl::parse_str(&source)
                .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(&source)));
            valid::Validator::new(valid::ValidationFlags::all(), valid::Capabilities::empty())
                .validate(&module)
                .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(&source)));
        }
    }
}
