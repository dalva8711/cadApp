//! Minimal wgpu cube renderer (lit, depth-tested, 4x MSAA). Throwaway spike code.

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use wgpu::util::DeviceExt;

pub const SAMPLES: u32 = 4;
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct Vertex {
    pos: [f32; 3],
    normal: [f32; 3],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct Uniforms {
    view_proj: [[f32; 4]; 4],
    model: [[f32; 4]; 4],
    cube_scale: [f32; 4],
    bg_top: [f32; 4],
    bg_bottom: [f32; 4],
    edge: [f32; 4],
}

fn srgb_hex_to_linear(hex: u32) -> [f32; 4] {
    let f = |c: u32| {
        let c = c as f32 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    [f((hex >> 16) & 0xff), f((hex >> 8) & 0xff), f(hex & 0xff), 1.0]
}

const SHADER: &str = r#"
struct U { view_proj: mat4x4<f32>, model: mat4x4<f32>, cube_scale: vec4<f32>, bg_top: vec4<f32>, bg_bottom: vec4<f32>, edge: vec4<f32> };
@group(0) @binding(0) var<uniform> u: U;

struct VOut { @builtin(position) pos: vec4<f32>, @location(0) n: vec3<f32>, @location(1) lp: vec3<f32> };

@vertex
fn vs(@location(0) pos: vec3<f32>, @location(1) normal: vec3<f32>, @location(2) offset: vec3<f32>) -> VOut {
    var o: VOut;
    let world = u.model * vec4<f32>(pos * u.cube_scale.x + offset, 1.0);
    o.pos = u.view_proj * world;
    o.n = normalize((u.model * vec4<f32>(normal, 0.0)).xyz);
    o.lp = pos;
    return o;
}

@fragment
fn fs(i: VOut) -> @location(0) vec4<f32> {
    // Soft hemispheric ambient + key + fill (linear space): calm, no harsh speculars.
    let n = normalize(i.n);
    let base = vec3<f32>(0.58, 0.64, 0.74);
    let sky = vec3<f32>(0.95, 0.97, 1.0);
    let ground = vec3<f32>(0.38, 0.36, 0.35);
    let hemi = mix(ground, sky, n.y * 0.5 + 0.5);
    let key = max(dot(n, normalize(vec3<f32>(0.35, 0.8, 0.55))), 0.0);
    let fill = max(dot(n, normalize(vec3<f32>(-0.6, 0.15, 0.5))), 0.0);
    var c = base * (0.55 * hemi + 0.55 * key + 0.18 * fill);
    // Anti-aliased CAD edge lines: distance to the face border in object space.
    let a = abs(i.lp) * 2.0;
    var m = 0.0;
    var d = 1.0;
    if (a.x > 0.999) { d = min(1.0 - a.y, 1.0 - a.z); }
    else if (a.y > 0.999) { d = min(1.0 - a.x, 1.0 - a.z); }
    else { d = min(1.0 - a.x, 1.0 - a.y); }
    let w = fwidth(d) * 1.4;
    m = 1.0 - smoothstep(0.0, w, d);
    c = mix(c, u.edge.rgb, m * u.edge.a);
    return vec4<f32>(c, 1.0);
}

struct BOut { @builtin(position) pos: vec4<f32>, @location(0) t: f32 };

@vertex
fn bg_vs(@builtin(vertex_index) vi: u32) -> BOut {
    var o: BOut;
    let x = f32((vi << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(vi & 2u) * 2.0 - 1.0;
    o.pos = vec4<f32>(x, y, 1.0, 1.0);
    o.t = y * 0.5 + 0.5;
    return o;
}

@fragment
fn bg_fs(i: BOut) -> @location(0) vec4<f32> {
    return vec4<f32>(mix(u.bg_bottom.rgb, u.bg_top.rgb, i.t), 1.0);
}
"#;

pub struct CubeRenderer {
    pipeline: wgpu::RenderPipeline,
    bg_pipeline: wgpu::RenderPipeline,
    vbuf: wgpu::Buffer,
    ibuf: wgpu::Buffer,
    inst_buf: wgpu::Buffer,
    inst_count: u32,
    ubuf: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    color_format: wgpu::TextureFormat,
    targets: Option<(u32, u32, wgpu::TextureView, wgpu::TextureView)>, // (w, h, msaa, depth)
    grid_extent: f32,
    pub triangles: u64,
}

fn cube_mesh() -> (Vec<Vertex>, Vec<u16>) {
    let faces: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
        ([1., 0., 0.], [0., 1., 0.], [0., 0., 1.]),
        ([-1., 0., 0.], [0., 0., 1.], [0., 1., 0.]),
        ([0., 1., 0.], [0., 0., 1.], [1., 0., 0.]),
        ([0., -1., 0.], [1., 0., 0.], [0., 0., 1.]),
        ([0., 0., 1.], [1., 0., 0.], [0., 1., 0.]),
        ([0., 0., -1.], [0., 1., 0.], [1., 0., 0.]),
    ];
    let mut v = Vec::new();
    let mut idx = Vec::new();
    for (n, a, b) in faces {
        let n3 = Vec3::from(n);
        let a3 = Vec3::from(a);
        let b3 = Vec3::from(b);
        let base = v.len() as u16;
        for (sa, sb) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
            let p = (n3 + a3 * sa + b3 * sb) * 0.5;
            v.push(Vertex { pos: p.into(), normal: n });
        }
        idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    (v, idx)
}

impl CubeRenderer {
    /// `cubes_per_axis` = 1 renders one cube; N renders an N^3 instanced grid (12 tris each)
    /// to stress the viewport.
    pub fn new(device: &wgpu::Device, color_format: wgpu::TextureFormat, cubes_per_axis: u32) -> Self {
        let (verts, idx) = cube_mesh();
        let vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("cube vb"),
            contents: bytemuck::cast_slice(&verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("cube ib"),
            contents: bytemuck::cast_slice(&idx),
            usage: wgpu::BufferUsages::INDEX,
        });
        let n = cubes_per_axis.max(1);
        let mut offsets: Vec<[f32; 3]> = Vec::with_capacity((n * n * n) as usize);
        let spacing = 1.6;
        let half = (n as f32 - 1.0) * spacing * 0.5;
        for x in 0..n {
            for y in 0..n {
                for z in 0..n {
                    offsets.push([
                        x as f32 * spacing - half,
                        y as f32 * spacing - half,
                        z as f32 * spacing - half,
                    ]);
                }
            }
        }
        let inst_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("instances"),
            contents: bytemuck::cast_slice(&offsets),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let ubuf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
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
            label: None,
            layout: &bgl,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: ubuf.as_entire_binding() }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("cube"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("cube"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[
                    Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3],
                    }),
                    Some(wgpu::VertexBufferLayout {
                        array_stride: 12,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &wgpu::vertex_attr_array![2 => Float32x3],
                    }),
                ],
            },
            primitive: wgpu::PrimitiveState { cull_mode: Some(wgpu::Face::Back), ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(color_format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let bg_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("bg"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("bg_vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("bg_fs"),
                compilation_options: Default::default(),
                targets: &[Some(color_format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            pipeline,
            bg_pipeline,
            vbuf,
            ibuf,
            inst_buf,
            inst_count: offsets.len() as u32,
            ubuf,
            bind_group,
            color_format,
            targets: None,
            grid_extent: (half + 1.0).max(1.0),
            triangles: offsets.len() as u64 * 12,
        }
    }

    fn ensure_targets(&mut self, device: &wgpu::Device, w: u32, h: u32) {
        if matches!(self.targets, Some((tw, th, ..)) if tw == w && th == h) {
            return;
        }
        let mk = |format, label| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: SAMPLES,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                texture_binding_view_dimension: None,
                })
                .create_view(&Default::default())
        };
        self.targets = Some((w, h, mk(self.color_format, "msaa"), mk(DEPTH_FORMAT, "depth")));
    }

    /// Encodes one frame into `target` (resolve target, `w`x`h` device pixels).
    pub fn encode(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        w: u32,
        h: u32,
        spin: f32,
        yaw: f32,
        pitch: f32,
        bg_top: u32,
        bg_bottom: u32,
        dark: bool,
    ) {
        self.ensure_targets(device, w, h);
        let aspect = w as f32 / h.max(1) as f32;
        let dist = self.grid_extent * 6.2;
        let eye = Vec3::new(0.0, dist * 0.18, dist);
        let view = Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::Y);
        let proj = Mat4::perspective_rh(35f32.to_radians(), aspect, 0.05, dist * 4.0);
        let model = Mat4::from_rotation_x(0.42 + pitch) * Mat4::from_rotation_y(spin + yaw);
        let u = Uniforms {
            view_proj: (proj * view).to_cols_array_2d(),
            model: model.to_cols_array_2d(),
            cube_scale: [if self.inst_count == 1 { 1.2 } else { 1.0 }, 0., 0., 0.],
            bg_top: srgb_hex_to_linear(bg_top),
            bg_bottom: srgb_hex_to_linear(bg_bottom),
            edge: if dark { [0.02, 0.025, 0.035, 0.85] } else { [0.05, 0.06, 0.08, 0.75] },
        };
        let clear = wgpu::Color::BLACK;
        queue.write_buffer(&self.ubuf, 0, bytemuck::bytes_of(&u));
        let (_, _, msaa, depth) = self.targets.as_ref().unwrap();
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("cube pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: msaa,
                depth_slice: None,
                resolve_target: Some(target),
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(clear), store: wgpu::StoreOp::Discard },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_pipeline(&self.bg_pipeline);
        pass.draw(0..3, 0..1);
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, self.vbuf.slice(..));
        pass.set_vertex_buffer(1, self.inst_buf.slice(..));
        pass.set_index_buffer(self.ibuf.slice(..), wgpu::IndexFormat::Uint16);
        pass.draw_indexed(0..36, 0, 0..self.inst_count);
    }
}
