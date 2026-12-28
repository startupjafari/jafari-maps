//! A headless map for tests, snapshots and measurements.
#![allow(dead_code)]

use geoformat::Container;
use mapengine::camera::{Padding, Viewport, World};
use mapengine::cover::Coverage;
use mapengine::engine::Engine;
use mapengine::render::Renderer;
use mapengine::wgpu;
use std::sync::OnceLock;

/// One for all the tests of a program: they run side by side, and the loader of
/// Vulkan crashes when one connection to a driver goes while another is in use.
static GRAPHICS: OnceLock<(wgpu::Instance, wgpu::Adapter)> = OnceLock::new();

fn graphics() -> (wgpu::Instance, wgpu::Adapter) {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
        .expect("a graphics adapter");
    (instance, adapter)
}

pub struct Bench {
    pub engine: Engine,
    device: wgpu::Device,
    queue: wgpu::Queue,
    texture: wgpu::Texture,
    size: [u32; 2],
    pub now: f64,
}

pub const KAZAKHSTAN: [f64; 4] = [46.4, 40.5, 87.4, 55.5];

impl Bench {
    /// `css` is the size in CSS pixels.
    pub fn new(css: [u32; 2], ratio: f64) -> Self {
        let [w, s, e, n] = KAZAKHSTAN;
        let data = Coverage {
            min: World::from_lnglat(w, n),
            max: World::from_lnglat(e, s),
            min_zoom: 0,
            max_zoom: 14,
        };
        Self::over(css, ratio, data)
    }

    /// With other bounds of the data.
    pub fn over(css: [u32; 2], ratio: f64, data: Coverage) -> Self {
        let size = css.map(|v| (f64::from(v) * ratio).round() as u32);
        let (_, adapter) = GRAPHICS.get_or_init(graphics);
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: Renderer::limits(adapter),
            ..Default::default()
        }))
        .expect("a device");
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let viewport = Viewport {
            width: f64::from(css[0]),
            height: f64::from(css[1]),
            ratio,
            padding: Padding::default(),
        };
        let renderer = Renderer::new(device.clone(), queue.clone(), format, 4);
        Self {
            engine: Engine::new(renderer, viewport, data),
            device,
            queue,
            texture,
            size,
            now: 0.0,
        }
    }

    pub fn pixels(&self) -> [u32; 2] {
        self.size
    }

    pub fn frame(&mut self, ms: f64) {
        self.now += ms;
        let view = self.texture.create_view(&Default::default());
        self.engine.frame(self.now, &view, self.size);
    }

    /// Loads what the view asks for and draws until nothing changes.
    pub fn settle(&mut self, tiles: &Container) {
        let blobs = tiles.blobs(geoformat::tile::BLOBS).expect("tiles");
        for _ in 0..200 {
            self.frame(100.0);
            for id in self.engine.wanted().to_vec() {
                match blobs.get(id.key()).expect("a readable tile") {
                    Some(b) => self.engine.tile_blob(id, b.to_vec()).expect("a valid tile"),
                    None => self.engine.tile_empty(id),
                }
            }
            if self.engine.idle() {
                return;
            }
        }
        panic!("the map never settles");
    }

    /// Like [`Bench::settle`], with a terrain file next to the tiles.
    pub fn settle_relief(&mut self, tiles: Option<&Container>, terrain: &Container) {
        let blobs = tiles.map(|t| t.blobs(geoformat::tile::BLOBS).expect("tiles"));
        let heights = terrain.blobs(geoformat::raster::BLOBS).expect("terrain");
        let e = |s: &mut Self| -> bool {
            s.frame(100.0);
            for id in s.engine.wanted().to_vec() {
                match blobs.as_ref().and_then(|b| b.get(id.key()).expect("read")) {
                    Some(b) => s.engine.tile_blob(id, b.to_vec()).expect("a valid tile"),
                    None => s.engine.tile_empty(id),
                }
            }
            for id in s.engine.terrain_wanted().to_vec() {
                match heights.get(id.key()).expect("read") {
                    Some(b) => s.engine.terrain_blob(id, b).expect("valid heights"),
                    None => s.engine.terrain_ready(id, None),
                }
            }
            for id in s.engine.contours_wanted().to_vec() {
                let z = s.engine.contour_source(id.z);
                let d = id.z - z;
                let from = geocore::TileId {
                    z,
                    x: id.x >> d,
                    y: id.y >> d,
                };
                let made = heights.get(from.key()).expect("read").map(|b| {
                    mapengine::contour::prepare_contours(id, z, b).expect("valid heights")
                });
                s.engine.contours_ready(id, made);
            }
            s.engine.idle()
        };
        for _ in 0..400 {
            if e(self) {
                return;
            }
        }
        panic!("the map never settles");
    }

    /// Waits for the GPU, so that its work is not measured as ours.
    pub fn finish(&self) {
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("poll");
    }

    pub fn picture(&self) -> Vec<u8> {
        let row = (self.size[0] * 4).next_multiple_of(256);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row * self.size[1]),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut e = self.device.create_command_encoder(&Default::default());
        e.copy_texture_to_buffer(
            self.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width: self.size[0],
                height: self.size[1],
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([e.finish()]);
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, |r| r.expect("mapping"));
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("poll");
        let data = buffer.slice(..).get_mapped_range().expect("mapped");
        data.chunks(row as usize)
            .flat_map(|r| r[..self.size[0] as usize * 4].to_vec())
            .collect()
    }
}

pub fn write_png(path: &std::path::Path, px: Vec<u8>, size: [u32; 2]) {
    let file = std::io::BufWriter::new(std::fs::File::create(path).expect("output file"));
    let mut e = png::Encoder::new(file, size[0], size[1]);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header()
        .and_then(|mut w| w.write_image_data(&px))
        .expect("PNG");
}

/// Tells the engine what a terrain file covers.
pub fn use_terrain(engine: &mut Engine, terrain: &Container) {
    let meta = terrain.section(*b"META").expect("META");
    let meta: serde_json::Value = serde_json::from_slice(&meta).expect("JSON");
    let at = |i: usize| meta["bbox"][i].as_f64().expect("bbox");
    engine.set_terrain(
        World::from_lnglat(at(0), at(3)),
        World::from_lnglat(at(2), at(1)),
        meta["max_zoom"].as_u64().expect("max_zoom") as u8,
    );
}
