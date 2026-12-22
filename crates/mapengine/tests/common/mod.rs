//! A headless map for tests, snapshots and measurements.
#![allow(dead_code)]

use geoformat::Container;
use mapengine::camera::{Padding, Viewport, World};
use mapengine::cover::Coverage;
use mapengine::engine::Engine;
use mapengine::render::Renderer;
use mapengine::wgpu;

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
        let size = css.map(|v| (f64::from(v) * ratio).round() as u32);
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
            .expect("a graphics adapter");
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: Renderer::limits(&adapter),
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
        let [w, s, e, n] = KAZAKHSTAN;
        let data = Coverage {
            min: World::from_lnglat(w, n),
            max: World::from_lnglat(e, s),
            min_zoom: 0,
            max_zoom: 14,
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
