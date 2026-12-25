//! Building blocks of the renderer: buffers that grow, pipelines, bind groups.

pub(super) const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;

pub(super) type VertexInput<'a> = Option<(usize, bool, &'a [wgpu::VertexAttribute])>;

pub(super) const GRID: VertexInput = Some((8, false, &wgpu::vertex_attr_array![0 => Sint16x4]));

/// A buffer that grows and is rewritten every frame.
pub(super) struct Stream {
    pub(super) buffer: wgpu::Buffer,
    pub(super) usage: wgpu::BufferUsages,
}

impl Stream {
    pub(super) fn new(device: &wgpu::Device, usage: wgpu::BufferUsages, size: u64) -> Self {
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
    pub(super) fn write(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        data: &[u8],
    ) -> bool {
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

/// Makes pipelines that differ only in their entry points.
pub(super) struct Maker<'a> {
    pub(super) device: &'a wgpu::Device,
    pub(super) shader: &'a wgpu::ShaderModule,
    pub(super) format: wgpu::TextureFormat,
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

    pub(super) fn masked(
        &self,
        vs: &str,
        fs: &str,
        buffer: VertexInput,
        solid: bool,
        write_mask: wgpu::ColorWrites,
    ) -> wgpu::RenderPipeline {
        let layout = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("map"),
                bind_group_layouts: self.layouts,
                immediate_size: 0,
            });
        let buffers = buffer.map(|(stride, instanced, attributes)| wgpu::VertexBufferLayout {
            array_stride: stride as u64,
            step_mode: if instanced {
                wgpu::VertexStepMode::Instance
            } else {
                wgpu::VertexStepMode::Vertex
            },
            attributes,
        });
        let buffers: &[Option<wgpu::VertexBufferLayout>] =
            if buffers.is_some() { &[buffers] } else { &[] };
        self.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(vs),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: self.shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers,
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: self.depth.then(|| wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(solid),
                    depth_compare: Some(if solid {
                        wgpu::CompareFunction::LessEqual
                    } else {
                        wgpu::CompareFunction::Always
                    }),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: self.samples,
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: self.shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: self.format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
    }
}

pub(super) fn texture_layout(
    device: &wgpu::Device,
    entries: &[(bool, bool)],
) -> wgpu::BindGroupLayout {
    let entries: Vec<_> = entries
        .iter()
        .enumerate()
        .map(|(i, &(filterable, array))| wgpu::BindGroupLayoutEntry {
            binding: i as u32,
            visibility: if filterable {
                wgpu::ShaderStages::FRAGMENT
            } else {
                wgpu::ShaderStages::VERTEX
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

pub(super) fn view_group(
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
