//! The mesh pipeline: depth-tested, 4x MSAA, softly lit. Device-agnostic: it draws into whatever
//! texture view it is given, so the same code serves the window surface and offscreen tests.

use crate::camera::Camera;
use crate::error::RenderError;
use crate::scene::SceneMeshes;
use crate::theme::{Theme, srgb_to_linear};
use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

/// MSAA sample count. 4x is supported by every Metal GPU for the formats used here.
pub const SAMPLES: u32 = 4;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct Vertex {
    position: [f32; 3],
    normal: [f32; 3],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    view: [[f32; 4]; 4],
    base: [f32; 4],
    flags: [f32; 4],
}

struct GpuMesh {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_count: u32,
}

struct Targets {
    size: (u32, u32),
    msaa: wgpu::TextureView,
    depth: wgpu::TextureView,
}

/// What to draw into, and how to look at it.
pub struct Frame<'a> {
    /// A single-sample view of the color format given to [`MeshRenderer::new`].
    pub target: &'a wgpu::TextureView,
    /// Size of `target` in pixels.
    pub size: (u32, u32),
    /// The camera.
    pub camera: &'a Camera,
    /// The appearance.
    pub theme: &'a Theme,
}

/// Draws [`SceneMeshes`] with a [`Camera`] and a [`Theme`].
pub struct MeshRenderer {
    pipeline: wgpu::RenderPipeline,
    globals: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    color_format: wgpu::TextureFormat,
    targets: Option<Targets>,
    meshes: Vec<GpuMesh>,
    max_texture_dim: u32,
}

impl MeshRenderer {
    /// Build the pipeline for render targets of `color_format`.
    #[must_use]
    pub fn new(device: &wgpu::Device, color_format: wgpu::TextureFormat) -> Self {
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mesh layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mesh shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mesh pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3],
                })],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: SAMPLES,
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(color_format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            pipeline,
            globals,
            bind_group,
            color_format,
            targets: None,
            meshes: Vec::new(),
            max_texture_dim: device.limits().max_texture_dimension_2d,
        }
    }

    /// Replace the GPU meshes with `scene`. The previous buffers are dropped, so GPU memory stays
    /// bounded by the current scene.
    ///
    /// # Errors
    /// [`RenderError::InvalidMesh`] if the scene fails [`SceneMeshes::validate`]; the previous
    /// meshes are kept in that case.
    pub fn set_scene(
        &mut self,
        device: &wgpu::Device,
        scene: &SceneMeshes,
    ) -> Result<(), RenderError> {
        scene.validate()?;
        self.meshes = scene
            .bodies
            .iter()
            .filter(|m| !m.indices.is_empty())
            .map(|m| {
                let vertices: Vec<Vertex> = m
                    .positions
                    .iter()
                    .zip(&m.normals)
                    .map(|(&position, &normal)| Vertex { position, normal })
                    .collect();
                GpuMesh {
                    vertices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("mesh vertices"),
                        contents: bytemuck::cast_slice(&vertices),
                        usage: wgpu::BufferUsages::VERTEX,
                    }),
                    indices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("mesh indices"),
                        contents: bytemuck::cast_slice(&m.indices),
                        usage: wgpu::BufferUsages::INDEX,
                    }),
                    // `scene.validate()` above guarantees the index count fits in `u32`.
                    index_count: u32::try_from(m.indices.len()).unwrap_or(u32::MAX),
                }
            })
            .collect();
        Ok(())
    }

    /// Encode one frame into `frame.target`. The MSAA color and depth attachments are created on
    /// first use and again whenever the size changes.
    ///
    /// # Errors
    /// [`RenderError::InvalidSize`] if the size is zero or larger than the device supports.
    pub fn encode(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame<'_>,
    ) -> Result<(), RenderError> {
        let Frame {
            target,
            size: (width, height),
            camera,
            theme,
        } = *frame;
        if width == 0
            || height == 0
            || width > self.max_texture_dim
            || height > self.max_texture_dim
        {
            return Err(RenderError::InvalidSize { width, height });
        }
        self.ensure_targets(device, (width, height));
        #[allow(clippy::cast_precision_loss)]
        let aspect = width as f32 / height as f32;
        let material = if theme.dark {
            [0.50, 0.55, 0.64]
        } else {
            [0.62, 0.66, 0.74]
        }
        .map(|c: f32| srgb_to_linear(c));
        let globals = Globals {
            view_proj: camera.view_proj(aspect),
            view: camera.view(),
            base: [material[0], material[1], material[2], 1.0],
            flags: [if theme.dark { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
        };
        queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));
        let [r, g, b] = theme.clear_linear();
        let Some(targets) = self.targets.as_ref() else {
            return Err(RenderError::InvalidSize { width, height });
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mesh pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &targets.msaa,
                depth_slice: None,
                resolve_target: Some(target),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: f64::from(r),
                        g: f64::from(g),
                        b: f64::from(b),
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &targets.depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        for mesh in &self.meshes {
            pass.set_vertex_buffer(0, mesh.vertices.slice(..));
            pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..mesh.index_count, 0, 0..1);
        }
        Ok(())
    }

    fn ensure_targets(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        if self.targets.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let make = |format, label| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: SAMPLES,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        self.targets = Some(Targets {
            size,
            msaa: make(self.color_format, "msaa color"),
            depth: make(DEPTH_FORMAT, "depth"),
        });
    }
}
