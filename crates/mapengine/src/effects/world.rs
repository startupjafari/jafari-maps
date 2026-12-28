//! The other world beside this one: a ball with its picture, where the engine
//! puts it. The place and the size are not true, the phase is.

use super::{Context, Effect, Pulse, Stage};
use crate::render::{Depth, Frame, Gpu, Paint};
use crate::worlds::M3;
use std::cell::OnceCell;

/// How the ball stands in a frame, CSS pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ball {
    pub at: [f64; 2],
    pub radius: f64,
    pub opacity: f64,
    /// See [`crate::worlds::Portrait`].
    pub axes: M3,
    pub sun: [f64; 3],
    /// Its radius as a part of the distance to the eye: less than half of it is
    /// seen from near.
    pub near: f64,
    /// 0: a day and a night, 1: an even light.
    pub even: f64,
    pub air: bool,
}

/// Of the light of its day. Without it a new Moon could not be found.
const NIGHT: f32 = 0.2;
/// Comes out so long when its picture arrives, ms.
const APPEAR: f32 = 300.0;

type Numbers = [[f32; 4]; 6];

pub struct Neighbour {
    ball: Option<Ball>,
    /// Width of the picture; 0 while there is none.
    side: u32,
    shown: f32,
    bytes: usize,
    shader: wgpu::ShaderModule,
    layout: wgpu::BindGroupLayout,
    own: wgpu::Buffer,
    group: Option<wgpu::BindGroup>,
    pipeline: OnceCell<wgpu::RenderPipeline>,
}

/// Half as wide and as high; the world goes on beside its left and right edge.
fn half(px: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h / 2 {
        for x in 0..w / 2 {
            for c in 0..4 {
                let at = |i, j| u32::from(px[((y * 2 + j) * w + x * 2 + i) * 4 + c]);
                out.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8);
            }
        }
    }
    out
}

impl Neighbour {
    pub fn new(gpu: &Gpu) -> Self {
        let entry = |binding, visibility, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty,
            count: None,
        };
        let layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("neighbour"),
                entries: &[
                    entry(
                        0,
                        wgpu::ShaderStages::VERTEX_FRAGMENT,
                        wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: wgpu::BufferSize::new(size_of::<Numbers>() as u64),
                        },
                    ),
                    entry(
                        1,
                        wgpu::ShaderStages::FRAGMENT,
                        wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                    ),
                    entry(
                        2,
                        wgpu::ShaderStages::FRAGMENT,
                        wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    ),
                ],
            });
        let own = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("neighbour"),
            size: size_of::<Numbers>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            ball: None,
            side: 0,
            shown: 0.0,
            bytes: 0,
            shader: gpu.shader(include_str!("../shaders/world.wgsl")),
            layout,
            own,
            group: None,
            pipeline: OnceCell::new(),
        }
    }

    /// `rgba` is a plate carrée, 0° in its middle, twice as wide as high. False:
    /// it is not, and nothing has changed.
    pub fn set_picture(&mut self, gpu: &Gpu, side: u32, rgba: &[u8]) -> bool {
        let (w, h) = (side as usize, side as usize / 2);
        if !(4..=4096).contains(&side) || !side.is_multiple_of(4) || rgba.len() != w * h * 4 {
            return false;
        }
        let levels = (h as u32).ilog2().min(7) + 1;
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("neighbour"),
            size: wgpu::Extent3d {
                width: side,
                height: side / 2,
                depth_or_array_layers: 1,
            },
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        self.bytes = 0;
        let (mut w, mut h) = (w, h);
        let mut level: std::borrow::Cow<[u8]> = rgba.into();
        for i in 0..levels {
            if i > 0 {
                level = half(&level, w, h).into();
                (w, h) = (w / 2, h / 2);
            }
            self.bytes += level.len();
            gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    mip_level: i,
                    ..texture.as_image_copy()
                },
                &level,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w as u32 * 4),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: w as u32,
                    height: h as u32,
                    depth_or_array_layers: 1,
                },
            );
        }
        let sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        self.group = Some(gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("neighbour"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.own.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(
                        &texture.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        }));
        self.side = side;
        true
    }

    /// `None`: out of sight.
    pub(crate) fn stand(&mut self, ball: Option<Ball>) {
        self.ball = ball;
    }

    /// Where it is and how much of it is seen, 0..=1.
    pub fn ball(&self) -> Option<(Ball, f64)> {
        let b = self.ball?;
        Some((b, b.opacity * f64::from(self.shown)))
    }

    fn drawn(&self) -> Option<Ball> {
        self.ball.filter(|b| self.side > 0 && b.opacity > 0.0)
    }

    fn numbers(&self, b: &Ball, ratio: f64) -> Numbers {
        let row = |v: [f64; 3], w: f64| [v[0], v[1], v[2], w].map(|v| v as f32);
        // Texels under a pixel in the middle of the ball.
        let texels = f64::from(self.side) / std::f64::consts::TAU / (b.radius * ratio);
        [
            [
                b.at[0],
                b.at[1],
                b.radius,
                b.opacity * f64::from(self.shown),
            ]
            .map(|v| v as f32),
            row(b.axes[0], 0.0),
            row(b.axes[1], 0.0),
            row(b.axes[2], b.near),
            row(b.sun, b.even),
            [
                texels.log2().max(0.0) as f32,
                NIGHT,
                f32::from(u8::from(b.air)),
                0.0,
            ],
        ]
    }
}

impl Effect for Neighbour {
    /// Over the stars and over a body at its true place.
    fn rank(&self) -> i32 {
        2
    }

    fn step(&mut self, c: &Context, ms: f32) -> Pulse {
        if self.drawn().is_none() || self.shown >= 1.0 {
            return Pulse::Still;
        }
        let step = if c.reduced_motion { 1.0 } else { ms / APPEAR };
        self.shown = (self.shown + step).min(1.0);
        Pulse::Busy
    }

    fn prepare(&mut self, gpu: &Gpu, _: &mut wgpu::CommandEncoder, f: &Frame) {
        let Some(b) = self.drawn() else { return };
        let n = self.numbers(&b, f.view.viewport.ratio);
        gpu.queue
            .write_buffer(&self.own, 0, bytemuck::cast_slice(&n));
        self.pipeline.get_or_init(|| {
            use wgpu::BlendFactor as By;
            let part = |src_factor, dst_factor| wgpu::BlendComponent {
                src_factor,
                dst_factor,
                operation: wgpu::BlendOperation::Add,
            };
            gpu.pipeline(&Paint {
                shader: &self.shader,
                vs: "vs_ball",
                fs: "fs_ball",
                buffers: &[],
                own: Some(&self.layout),
                stage: Stage::Sky,
                depth: Depth::Ignore,
                blend: wgpu::BlendState {
                    color: part(By::SrcAlpha, By::OneMinusSrcAlpha),
                    alpha: part(By::Zero, By::One),
                },
            })
        });
    }

    fn draw(&self, stage: Stage, pass: &mut wgpu::RenderPass, _: &Frame) {
        let (Stage::Sky, Some(p), Some(group), Some(_)) =
            (stage, self.pipeline.get(), &self.group, self.drawn())
        else {
            return;
        };
        pass.set_pipeline(p);
        pass.set_bind_group(2, group, &[]);
        pass.draw(0..6, 0..1);
    }

    fn bytes(&self) -> usize {
        self.bytes + size_of::<Numbers>()
    }
}
