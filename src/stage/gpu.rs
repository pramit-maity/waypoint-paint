use super::*;
use half::f16;
use pollster::block_on;
use wgpu::{self as w, util::DeviceExt};
const FORMAT: w::TextureFormat = w::TextureFormat::Rgba16Float;
const BACKENDS: w::Backends = w::Backends::VULKAN.union(w::Backends::DX12);
/// Reuse for successive frames. Textures returned by render_texture live on this device.
pub struct Gpu {
    device: w::Device,
    queue: w::Queue,
    info: w::AdapterInfo,
    layout: w::BindGroupLayout,
    pipelines: [w::RenderPipeline; 4],
    sampler: w::Sampler,
    nearest: w::Sampler,
}
fn score(t: w::DeviceType) -> u8 {
    match t {
        w::DeviceType::DiscreteGpu => 4,
        w::DeviceType::IntegratedGpu => 3,
        w::DeviceType::VirtualGpu => 2,
        w::DeviceType::Other => 1,
        _ => 0,
    }
}
fn checked<T>(device: &w::Device, work: impl FnOnce() -> T) -> Result<T> {
    for filter in [
        w::ErrorFilter::OutOfMemory,
        w::ErrorFilter::Internal,
        w::ErrorFilter::Validation,
    ] {
        device.push_error_scope(filter)
    }
    let output = work();
    let mut error = None;
    for _ in 0..3 {
        if let Some(e) = block_on(device.pop_error_scope()) {
            error = Some(e.to_string())
        }
    }
    if let Some(e) = error {
        Err(e)
    } else {
        Ok(output)
    }
}
impl Gpu {
    pub fn device(&self) -> &w::Device {
        &self.device
    }
    pub fn queue(&self) -> &w::Queue {
        &self.queue
    }
    pub fn info(&self) -> &w::AdapterInfo {
        &self.info
    }
    pub fn description(&self) -> String {
        format!(
            "{:?} / {} / {:?} / {}",
            self.info.backend, self.info.name, self.info.device_type, self.info.driver_info
        )
    }
    pub fn new(hardware_only: bool) -> Result<Self> {
        let instance = w::Instance::new(&w::InstanceDescriptor {
            backends: BACKENDS,
            ..Default::default()
        });
        let mut adapters = instance.enumerate_adapters(BACKENDS);
        adapters.sort_by_key(|a| std::cmp::Reverse(score(a.get_info().device_type)));
        let mut errors = vec![];
        for a in adapters {
            let info = a.get_info();
            if hardware_only && score(info.device_type) < 3 {
                errors.push(format!(
                    "{} ({:?}) rejected by hardware-only mode",
                    info.name, info.device_type
                ));
                continue;
            }
            match Self::init(a, info) {
                Ok(g) => return Ok(g),
                Err(e) => errors.push(e),
            }
        }
        Err(format!(
            "no suitable Vulkan/DX12 adapter. {}",
            errors.join(", ")
        ))
    }
    fn init(adapter: w::Adapter, info: w::AdapterInfo) -> Result<Self> {
        let (device, queue) = block_on(adapter.request_device(&w::DeviceDescriptor {
            required_limits: w::Limits::default().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .map_err(|e| e.to_string())?;
        let ir = program::build()?;
        let (layout, pipelines, sampler) = checked(&device, || {
            let shader = device.create_shader_module(w::ShaderModuleDescriptor {
                label: Some("paint"),
                source: w::ShaderSource::Naga(std::borrow::Cow::Owned(ir)),
            });
            let binding = |binding, ty| w::BindGroupLayoutEntry {
                binding,
                ty,
                visibility: w::ShaderStages::FRAGMENT,
                count: None,
            };
            let layout = device.create_bind_group_layout(&w::BindGroupLayoutDescriptor {
                label: None,
                entries: &[
                    binding(
                        0,
                        w::BindingType::Texture {
                            sample_type: w::TextureSampleType::Float { filterable: true },
                            view_dimension: w::TextureViewDimension::D2,
                            multisampled: false,
                        },
                    ),
                    binding(1, w::BindingType::Sampler(w::SamplerBindingType::Filtering)),
                ],
            });
            let pl = device.create_pipeline_layout(&w::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[&layout],
                push_constant_ranges: &[],
            });
            let sampler = device.create_sampler(&w::SamplerDescriptor {
                mag_filter: w::FilterMode::Linear,
                min_filter: w::FilterMode::Linear,
                ..Default::default()
            });
            let pipelines = std::array::from_fn(|i| {
                let blend = i & 1 != 0;
                device.create_render_pipeline(&w::RenderPipelineDescriptor{
 label:None,layout:Some(&pl),
 vertex:w::VertexState{module:&shader,entry_point:Some("vs"),compilation_options:Default::default(),buffers:&[
 w::VertexBufferLayout{array_stride:size_of::<Vertex>() as u64,step_mode:w::VertexStepMode::Vertex,attributes:&w::vertex_attr_array![0=>Float32x4,1=>Float32x4,2=>Float32x2,3=>Float32x4]},
 w::VertexBufferLayout{array_stride:size_of::<Params>() as u64,step_mode:w::VertexStepMode::Instance,attributes:&w::vertex_attr_array![4=>Float32x4,5=>Float32x4,6=>Float32x4,7=>Float32x4,8=>Float32x4,9=>Float32x4,10=>Float32x4]}
 ]},
 primitive:w::PrimitiveState{cull_mode:if i&2==0{Some(w::Face::Back)}else{None},..Default::default()},
 depth_stencil:Some(w::DepthStencilState{format:w::TextureFormat::Depth32Float,depth_write_enabled:!blend,depth_compare:w::CompareFunction::LessEqual,stencil:Default::default(),bias:Default::default()}),
 multisample:Default::default(),
 fragment:Some(w::FragmentState{module:&shader,entry_point:Some("fs"),compilation_options:Default::default(),targets:&[Some(w::ColorTargetState{format:FORMAT,blend:blend.then_some(w::BlendState::PREMULTIPLIED_ALPHA_BLENDING),write_mask:w::ColorWrites::ALL})]}),
 multiview:None,cache:None
 })
            });
            (layout, pipelines, sampler)
        })?;
        let nearest = device.create_sampler(&Default::default());
        Ok(Self {
            device,
            queue,
            info,
            layout,
            pipelines,
            sampler,
            nearest,
        })
    }
    fn texture(
        &self,
        width: u32,
        height: u32,
        format: w::TextureFormat,
        usage: w::TextureUsages,
    ) -> w::Texture {
        self.device.create_texture(&w::TextureDescriptor {
            label: None,
            size: w::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: w::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    }
    fn upload(&self, image: &Frame, nearest: bool) -> w::BindGroup {
        let tex = self.texture(
            image.width,
            image.height,
            FORMAT,
            w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::COPY_DST,
        );
        let bytes: Vec<_> = image
            .pixels
            .iter()
            .map(|p| p.to_array().map(|v| f16::from_f32(v).to_bits()))
            .collect();
        self.queue.write_texture(
            tex.as_image_copy(),
            bytemuck::cast_slice(&bytes),
            w::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(8 * image.width),
                rows_per_image: None,
            },
            tex.size(),
        );
        self.device.create_bind_group(&w::BindGroupDescriptor {
            label: None,
            layout: &self.layout,
            entries: &[
                w::BindGroupEntry {
                    binding: 0,
                    resource: w::BindingResource::TextureView(
                        &tex.create_view(&Default::default()),
                    ),
                },
                w::BindGroupEntry {
                    binding: 1,
                    resource: w::BindingResource::Sampler(if nearest {
                        &self.nearest
                    } else {
                        &self.sampler
                    }),
                },
            ],
        })
    }
    /// Offscreen premultiplied RGBA16Float. Check Prepared::uses_srgb_blending for the working space. Size is ss times the logical size.
    pub fn render_texture(&self, scene: &Prepared, ss: u32) -> Result<w::Texture> {
        let (w, h) = scene.size(ss)?;
        let max = self.device.limits().max_texture_dimension_2d;
        if w.max(h) > max || scene.textures.iter().any(|t| t.width.max(t.height) > max) {
            return fail("texture exceeds device limit");
        }
        checked(&self.device, || {
            let color = self.texture(
                w,
                h,
                FORMAT,
                w::TextureUsages::RENDER_ATTACHMENT
                    | w::TextureUsages::COPY_SRC
                    | w::TextureUsages::TEXTURE_BINDING,
            );
            let depth = self.texture(
                w,
                h,
                w::TextureFormat::Depth32Float,
                w::TextureUsages::RENDER_ATTACHMENT,
            );
            let mut encoder = self.device.create_command_encoder(&Default::default());
            let groups: Vec<_> = scene
                .textures
                .iter()
                .enumerate()
                .map(|(i, t)| self.upload(t, scene.nearest[i]))
                .collect();
            let mut v = Vec::with_capacity(scene.vertices);
            let mut i = Vec::with_capacity(scene.indices);
            let mut params = vec![];
            for d in &scene.draws {
                v.extend_from_slice(&d.v);
                i.extend_from_slice(&d.i);
                params.push(d.params)
            }
            let buffer = |usage, contents: &[u8]| {
                self.device
                    .create_buffer_init(&w::util::BufferInitDescriptor {
                        label: None,
                        usage,
                        contents,
                    })
            };
            let [r, g, b, a] = scene.clear.to_array().map(f64::from);
            {
                let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                    color_attachments: &[Some(w::RenderPassColorAttachment {
                        view: &color.create_view(&Default::default()),
                        depth_slice: None,
                        resolve_target: None,
                        ops: w::Operations {
                            load: w::LoadOp::Clear(w::Color { r, g, b, a }),
                            store: w::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(w::RenderPassDepthStencilAttachment {
                        view: &depth.create_view(&Default::default()),
                        depth_ops: Some(w::Operations {
                            load: w::LoadOp::Clear(1.),
                            store: w::StoreOp::Discard,
                        }),
                        stencil_ops: None,
                    }),
                    ..Default::default()
                });
                if !v.is_empty() {
                    let vb = buffer(w::BufferUsages::VERTEX, bytemuck::cast_slice(&v));
                    let ib = buffer(w::BufferUsages::INDEX, bytemuck::cast_slice(&i));
                    let pb = buffer(w::BufferUsages::VERTEX, bytemuck::cast_slice(&params));
                    pass.set_vertex_buffer(0, vb.slice(..));
                    pass.set_vertex_buffer(1, pb.slice(..));
                    pass.set_index_buffer(ib.slice(..), w::IndexFormat::Uint32);
                    let (mut off, mut base) = (0, 0);
                    for (id, d) in scene.draws.iter().enumerate() {
                        let j = id as u32;
                        let end = off + d.i.len() as u32;
                        pass.set_pipeline(&self.pipelines[d.blend as usize + 2 * d.two as usize]);
                        pass.set_bind_group(0, &groups[d.tex], &[]);
                        pass.draw_indexed(off..end, base, j..j + 1);
                        off = end;
                        base += d.v.len() as i32;
                    }
                }
            }
            self.queue.submit([encoder.finish()]);
            color
        })
    }
    pub fn readback(&self, tex: &w::Texture) -> Result<Frame> {
        let (width, height) = (tex.width(), tex.height());
        dimensions(width, height)?;
        if tex.format() != FORMAT
            || !tex.usage().contains(w::TextureUsages::COPY_SRC)
            || tex.depth_or_array_layers() != 1
            || tex.sample_count() != 1
        {
            return fail("need single-sample RGBA16Float texture with COPY_SRC");
        }
        let row = (width * 8).next_multiple_of(w::COPY_BYTES_PER_ROW_ALIGNMENT);
        let size = row as u64 * height as u64;
        let buf = checked(&self.device, || {
            let b = self.device.create_buffer(&w::BufferDescriptor {
                label: None,
                size,
                usage: w::BufferUsages::COPY_DST | w::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut encoder = self.device.create_command_encoder(&Default::default());
            encoder.copy_texture_to_buffer(
                tex.as_image_copy(),
                w::TexelCopyBufferInfo {
                    buffer: &b,
                    layout: w::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(row),
                        rows_per_image: None,
                    },
                },
                tex.size(),
            );
            self.queue.submit([encoder.finish()]);
            b
        })?;
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let slice = buf.slice(..);
        slice.map_async(w::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device
            .poll(w::PollType::Wait)
            .map_err(|e| e.to_string())?;
        rx.recv()
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let mut pixels = Vec::with_capacity((width * height) as usize);
        for line in slice.get_mapped_range().chunks_exact(row as usize) {
            for p in line[..(width * 8) as usize].as_chunks::<8>().0 {
                pixels.push(Vec4::from_array(std::array::from_fn(|j| {
                    f16::from_le_bytes([p[j * 2], p[j * 2 + 1]]).to_f32()
                })))
            }
        }
        buf.unmap();
        if pixels.iter().any(|p| !p.is_finite()) {
            return fail("non-finite GPU output");
        }
        Ok(Frame {
            width,
            height,
            pixels,
        })
    }
}
