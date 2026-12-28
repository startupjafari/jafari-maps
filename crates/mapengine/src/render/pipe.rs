//! Building blocks of the renderer: buffers that grow, pipelines, bind groups.

use crate::effects::Stage;
use crate::shaders;

/// Samples of the pictures that cover the raised surface.
pub(super) const SLICE_SAMPLES: u32 = 4;

pub const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;

pub(super) type VertexInput<'a> = Option<(usize, bool, &'a [wgpu::VertexAttribute])>;

pub(super) const GRID: VertexInput = Some((8, false, &wgpu::vertex_attr_array![0 => Sint16x4]));

/// A buffer that grows and is rewritten every frame.
pub struct Stream {
    pub buffer: wgpu::Buffer,
    usage: wgpu::BufferUsages,
}

impl Stream {
    pub fn new(device: &wgpu::Device, usage: wgpu::BufferUsages, size: u64) -> Self {
        let usage = usage | wgpu::BufferUsages::COPY_DST;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("stream"),
            size,
            usage,
            mapped_at_creation: false,
        });
        Self { buffer, usage }
    }

    /// True when the buffer was replaced by a larger one.
    pub fn write(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, data: &[u8]) -> bool {
        let need = data.len() as u64;
        let grow = need > self.buffer.size();
        if grow {
            *self = Self::new(device, self.usage, need.next_power_of_two());
        }
        if need > 0 {
            queue.write_buffer(&self.buffer, 0, data);
        }
        grow
    }
}

/// The device and what every pass shares. Effects get it when they are made
/// and before every frame.
pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    /// Of the picture, never an sRGB one.
    pub format: wgpu::TextureFormat,
    /// Of the main pass: 1 or 4.
    pub samples: u32,
    /// Group 0: see `common.wgsl`.
    pub layout: wgpu::BindGroupLayout,
    /// Of the main view. The slices have groups of their own.
    pub group: wgpu::BindGroup,
    pub(super) stride: u32,
    /// Fills group 1 of effects, which only the map itself uses.
    pub(super) empty: wgpu::BindGroupLayout,
    pub(crate) nothing: wgpu::BindGroup,
}

/// What a pipeline of an effect does with the depth of buildings and hills.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Depth {
    /// Covers everything drawn before.
    Ignore,
    /// Hides behind what is nearer.
    Test,
    /// ... and hides what is farther.
    Write,
}

/// A pipeline of an effect.
pub struct Paint<'a> {
    /// From [`Gpu::shader`].
    pub shader: &'a wgpu::ShaderModule,
    pub vs: &'a str,
    pub fs: &'a str,
    pub buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
    /// Group 2.
    pub own: Option<&'a wgpu::BindGroupLayout>,
    /// Where it is drawn: the slices have other targets than the screen.
    pub stage: Stage,
    pub depth: Depth,
    pub blend: wgpu::BlendState,
}

impl Gpu {
    /// A shader after everything of `common.wgsl`.
    pub fn shader(&self, text: &str) -> wgpu::ShaderModule {
        self.device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("effect"),
                source: wgpu::ShaderSource::Wgsl(shaders::with_common(text).into()),
            })
    }

    pub fn pipeline(&self, p: &Paint) -> wgpu::RenderPipeline {
        let layouts = [Some(&self.layout), Some(&self.empty), p.own];
        let slice = p.stage == Stage::Ground { slice: true };
        self.assemble(&Recipe {
            shader: p.shader,
            vs: p.vs,
            fs: p.fs,
            buffers: p.buffers,
            layouts: &layouts[..if p.own.is_some() { 3 } else { 2 }],
            samples: if slice { SLICE_SAMPLES } else { self.samples },
            depth: (!slice).then_some(p.depth),
            blend: p.blend,
            mask: wgpu::ColorWrites::ALL,
        })
    }

    /// Buildings into a map of heights, without colours. Group 1 is `None`
    /// where nothing of it is used.
    pub(crate) fn depth_pipeline(
        &self,
        shader: &wgpu::ShaderModule,
        vs: &str,
        layouts: &[Option<&wgpu::BindGroupLayout>],
        raised: bool,
    ) -> wgpu::RenderPipeline {
        let layouts: Vec<_> = layouts.iter().map(|l| l.or(Some(&self.empty))).collect();
        let layout = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(vs),
                bind_group_layouts: &layouts,
                immediate_size: 0,
            });
        self.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(vs),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[Some(super::solid::vertices(raised))],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: None,
                multiview_mask: None,
                cache: None,
            })
    }

    /// Over the ground of a slice, with the heights of group 1.
    pub(crate) fn drape_pipeline(
        &self,
        shader: &wgpu::ShaderModule,
        vs: &str,
        fs: &str,
        layouts: &[Option<&wgpu::BindGroupLayout>],
    ) -> wgpu::RenderPipeline {
        let maker = Maker {
            gpu: self,
            shader,
            samples: SLICE_SAMPLES,
            depth: false,
            layouts,
        };
        maker.make(vs, fs, GRID, false)
    }

    /// Offset of a piece of [`Frame::pieces`](super::Frame) in group 0.
    pub fn slot(&self, i: usize) -> [u32; 1] {
        [i as u32 * self.stride]
    }

    pub fn texture(&self, size: [u32; 2], format: wgpu::TextureFormat) -> wgpu::Texture {
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("texture"),
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
    }

    /// All texels here take four bytes.
    pub fn write(&self, texture: &wgpu::Texture, at: [usize; 2], size: [usize; 2], data: &[u8]) {
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: at[0] as u32,
                    y: at[1] as u32,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size[0] as u32 * 4),
                rows_per_image: Some(size[1] as u32),
            },
            wgpu::Extent3d {
                width: size[0] as u32,
                height: size[1] as u32,
                depth_or_array_layers: 1,
            },
        );
    }

    pub(super) fn assemble(&self, r: &Recipe) -> wgpu::RenderPipeline {
        let layouts: Vec<_> = r.layouts.iter().map(|l| l.or(Some(&self.empty))).collect();
        let layout = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("map"),
                bind_group_layouts: &layouts,
                immediate_size: 0,
            });
        self.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(r.vs),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: r.shader,
                    entry_point: Some(r.vs),
                    compilation_options: Default::default(),
                    buffers: r.buffers,
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: r.depth.map(|d| wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(d == Depth::Write),
                    depth_compare: Some(match d {
                        Depth::Ignore => wgpu::CompareFunction::Always,
                        _ => wgpu::CompareFunction::LessEqual,
                    }),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: r.samples,
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: r.shader,
                    entry_point: Some(r.fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: self.format,
                        blend: Some(r.blend),
                        write_mask: r.mask,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
    }
}

pub(super) struct Recipe<'a> {
    pub(super) shader: &'a wgpu::ShaderModule,
    pub(super) vs: &'a str,
    pub(super) fs: &'a str,
    pub(super) buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
    pub(super) layouts: &'a [Option<&'a wgpu::BindGroupLayout>],
    pub(super) samples: u32,
    /// `None` when the target has no depth.
    pub(super) depth: Option<Depth>,
    pub(super) blend: wgpu::BlendState,
    pub(super) mask: wgpu::ColorWrites,
}

/// Makes pipelines of the map that differ only in their entry points.
pub(super) struct Maker<'a> {
    pub(super) gpu: &'a Gpu,
    pub(super) shader: &'a wgpu::ShaderModule,
    pub(super) samples: u32,
    pub(super) depth: bool,
    pub(super) layouts: &'a [Option<&'a wgpu::BindGroupLayout>],
}

impl Maker<'_> {
    pub(super) fn make(
        &self,
        vs: &str,
        fs: &str,
        buffer: VertexInput,
        solid: bool,
    ) -> wgpu::RenderPipeline {
        self.masked(vs, fs, buffer, solid, wgpu::ColorWrites::ALL)
    }

    /// Its colours are added to those below.
    pub(super) fn adding(&self, vs: &str, fs: &str, buffer: VertexInput) -> wgpu::RenderPipeline {
        let part = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let blend = wgpu::BlendState {
            color: part,
            alpha: part,
        };
        self.build(vs, fs, buffer, Depth::Ignore, wgpu::ColorWrites::ALL, blend)
    }

    pub(super) fn masked(
        &self,
        vs: &str,
        fs: &str,
        buffer: VertexInput,
        solid: bool,
        mask: wgpu::ColorWrites,
    ) -> wgpu::RenderPipeline {
        let depth = if solid { Depth::Write } else { Depth::Ignore };
        self.build(
            vs,
            fs,
            buffer,
            depth,
            mask,
            wgpu::BlendState::ALPHA_BLENDING,
        )
    }

    fn build(
        &self,
        vs: &str,
        fs: &str,
        buffer: VertexInput,
        depth: Depth,
        mask: wgpu::ColorWrites,
        blend: wgpu::BlendState,
    ) -> wgpu::RenderPipeline {
        let buffers = buffer.map(|(stride, instanced, attributes)| wgpu::VertexBufferLayout {
            array_stride: stride as u64,
            step_mode: if instanced {
                wgpu::VertexStepMode::Instance
            } else {
                wgpu::VertexStepMode::Vertex
            },
            attributes,
        });
        let buffers: &[_] = if buffers.is_some() { &[buffers] } else { &[] };
        self.gpu.assemble(&Recipe {
            shader: self.shader,
            vs,
            fs,
            buffers,
            layouts: self.layouts,
            samples: self.samples,
            depth: self.depth.then_some(depth),
            blend,
            mask,
        })
    }
}

/// Textures from binding 0 on: (filterable, for fragments; otherwise for
/// vertices as well; an array).
pub fn texture_layout(device: &wgpu::Device, entries: &[(bool, bool)]) -> wgpu::BindGroupLayout {
    let entries: Vec<_> = entries
        .iter()
        .enumerate()
        .map(|(i, &(filterable, array))| wgpu::BindGroupLayoutEntry {
            binding: i as u32,
            visibility: if filterable {
                wgpu::ShaderStages::FRAGMENT
            } else {
                // The net of shadows reads them for every texel.
                wgpu::ShaderStages::VERTEX_FRAGMENT
            },
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable },
                view_dimension: if array {
                    wgpu::TextureViewDimension::D2Array
                } else {
                    wgpu::TextureViewDimension::D2
                },
                multisampled: false,
            },
            count: None,
        })
        .collect();
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("textures"),
        entries: &entries,
    })
}

pub fn view_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    views: &[&wgpu::TextureView],
) -> wgpu::BindGroup {
    let entries: Vec<_> = views
        .iter()
        .enumerate()
        .map(|(i, v)| wgpu::BindGroupEntry {
            binding: i as u32,
            resource: wgpu::BindingResource::TextureView(v),
        })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("textures"),
        layout,
        entries: &entries,
    })
}

pub(super) fn attachment<'a>(
    view: &'a wgpu::TextureView,
    resolve: Option<&'a wgpu::TextureView>,
    clear: wgpu::Color,
) -> wgpu::RenderPassColorAttachment<'a> {
    wgpu::RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: resolve,
        ops: wgpu::Operations {
            load: wgpu::LoadOp::Clear(clear),
            store: if resolve.is_some() {
                wgpu::StoreOp::Discard
            } else {
                wgpu::StoreOp::Store
            },
        },
    }
}
