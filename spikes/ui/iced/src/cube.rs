//! Center viewport: a lit, depth-tested, 4x MSAA cube rendered with our own wgpu
//! passes through iced's `shader` widget (`Primitive::render`).
//!
//! Flow per frame: MSAA color+depth pass into an offscreen texture sized to the
//! widget's physical bounds (resolved to a single-sample texture), then one
//! fullscreen-triangle blit into iced's frame, clipped to the widget.
use crate::metrics;
use crate::Message;
use glam::{Mat4, Vec3};
use iced::mouse;
use iced::wgpu;
use iced::widget::shader::{self, Viewport};
use iced::{Color, Point, Rectangle};

const MSAA: u32 = 4;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

// ---------------------------------------------------------------- Program (UI side)

pub struct CubeView {
    pub yaw: f32,
    pub pitch: f32,
    pub bg_top: Color,
    pub bg_bottom: Color,
    pub base: Color,
    pub edge: Color,
    pub grid: Color,
}

#[derive(Default)]
pub struct DragState {
    last: Option<Point>,
    /// Cursor position tracked from CursorMoved events. We cannot trust the
    /// `cursor` argument for ButtonPressed: iced resolves it once per event
    /// *batch*, so a fast press+drag batch reports the post-drag position.
    pos: Option<Point>,
}

impl shader::Program<Message> for CubeView {
    type State = DragState;
    type Primitive = CubePrimitive;

    fn update(
        &self,
        state: &mut DragState,
        event: &iced::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<shader::Action<Message>> {
        match event {
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let p = state.pos.or(cursor.position())?;
                if !bounds.contains(p) {
                    return None;
                }
                state.last = Some(p);
                Some(shader::Action::capture())
            }
            iced::Event::Mouse(mouse::Event::CursorMoved { position }) => {
                state.pos = Some(*position);
                let last = state.last?;
                state.last = Some(*position);
                Some(
                    shader::Action::publish(Message::Orbit(position.x - last.x, position.y - last.y))
                        .and_capture(),
                )
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                state.last.take().map(|_| shader::Action::capture())
            }
            _ => None,
        }
    }

    fn draw(&self, _state: &DragState, _cursor: mouse::Cursor, _bounds: Rectangle) -> CubePrimitive {
        CubePrimitive {
            yaw: self.yaw,
            pitch: self.pitch,
            bg_top: lin(self.bg_top),
            bg_bottom: lin(self.bg_bottom),
            base: lin(self.base),
            edge: lin(self.edge),
            grid: lin(self.grid),
        }
    }

    fn mouse_interaction(&self, state: &DragState, bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        if state.last.is_some() {
            mouse::Interaction::Grabbing
        } else if cursor.is_over(bounds) {
            mouse::Interaction::Grab
        } else {
            mouse::Interaction::default()
        }
    }
}

fn lin(c: Color) -> [f32; 4] {
    let f = |x: f32| if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) };
    [f(c.r), f(c.g), f(c.b), c.a]
}

// ---------------------------------------------------------------- Primitive (GPU side)

#[derive(Debug)]
pub struct CubePrimitive {
    yaw: f32,
    pitch: f32,
    bg_top: [f32; 4],
    bg_bottom: [f32; 4],
    base: [f32; 4],
    edge: [f32; 4],
    grid: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    view_proj: [[f32; 4]; 4],
    model: [[f32; 4]; 4],
    bg_top: [f32; 4],
    bg_bottom: [f32; 4],
    base: [f32; 4],
    edge: [f32; 4],
    grid: [f32; 4],
    eye: [f32; 4],
    /// x = 1.0 if the target is NOT sRGB (shader must encode gamma itself).
    flags: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    pos: [f32; 3],
    normal: [f32; 3],
}

struct Targets {
    size: (u32, u32),
    msaa: wgpu::TextureView,
    depth: wgpu::TextureView,
    resolve: wgpu::TextureView,
    blit_bind: wgpu::BindGroup,
}

pub struct CubePipeline {
    format: wgpu::TextureFormat,
    bg_pipe: wgpu::RenderPipeline,
    cube_pipe: wgpu::RenderPipeline,
    edge_pipe: wgpu::RenderPipeline,
    grid_pipe: wgpu::RenderPipeline,
    blit_pipe: wgpu::RenderPipeline,
    blit_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniforms: wgpu::Buffer,
    bind: wgpu::BindGroup,
    vbuf: wgpu::Buffer,
    ibuf: wgpu::Buffer,
    ebuf: wgpu::Buffer,
    gbuf: wgpu::Buffer,
    grid_count: u32,
    targets: Option<Targets>,
    /// Physical bounds of the widget, captured in `prepare`.
    bounds_px: Rectangle,
}

impl shader::Pipeline for CubePipeline {
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        use wgpu::util::DeviceExt;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("cube"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cube uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let ulayout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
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
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &ulayout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniforms.as_entire_binding() }],
        });
        let playout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&ulayout],
            push_constant_ranges: &[],
        });
        let vlayout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3],
        };
        let mk = |label: &str,
                  vs: &str,
                  fs: &str,
                  topo: wgpu::PrimitiveTopology,
                  buffers: &[wgpu::VertexBufferLayout],
                  depth_write: bool,
                  blend: Option<wgpu::BlendState>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&playout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: topo,
                    cull_mode: if topo == wgpu::PrimitiveTopology::TriangleList && depth_write {
                        Some(wgpu::Face::Back)
                    } else {
                        None
                    },
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: depth_write,
                    depth_compare: if depth_write {
                        wgpu::CompareFunction::Less
                    } else {
                        wgpu::CompareFunction::LessEqual
                    },
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState { count: MSAA, ..Default::default() },
                multiview: None,
                cache: None,
            })
        };
        let bg_pipe = mk("bg", "vs_bg", "fs_bg", wgpu::PrimitiveTopology::TriangleList, &[], false, None);
        let cube_pipe = mk("cube", "vs_cube", "fs_cube", wgpu::PrimitiveTopology::TriangleList, &[vlayout.clone()], true, None);
        let edge_pipe = mk("edge", "vs_cube", "fs_edge", wgpu::PrimitiveTopology::LineList, &[vlayout.clone()], false, None);
        let grid_pipe = mk(
            "grid",
            "vs_grid",
            "fs_grid",
            wgpu::PrimitiveTopology::LineList,
            &[vlayout],
            false,
            Some(wgpu::BlendState::ALPHA_BLENDING),
        );

        // Blit: single-sample, no depth, draws the resolved texture into iced's frame.
        let blit_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let blit_playout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&blit_layout],
            push_constant_ranges: &[],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("blit"),
            source: wgpu::ShaderSource::Wgsl(BLIT_SHADER.into()),
        });
        let blit_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("blit"),
            layout: Some(&blit_playout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_blit"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_blit"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor::default());

        let (verts, idx, edges) = cube_mesh();
        let vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("cube v"),
            contents: bytemuck::cast_slice(&verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("cube i"),
            contents: bytemuck::cast_slice(&idx),
            usage: wgpu::BufferUsages::INDEX,
        });
        let ebuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("cube e"),
            contents: bytemuck::cast_slice(&edges),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let grid = grid_mesh();
        let gbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("grid"),
            contents: bytemuck::cast_slice(&grid),
            usage: wgpu::BufferUsages::VERTEX,
        });

        Self {
            format,
            bg_pipe,
            cube_pipe,
            edge_pipe,
            grid_pipe,
            blit_pipe,
            blit_layout,
            sampler,
            uniforms,
            bind,
            vbuf,
            ibuf,
            ebuf,
            gbuf,
            grid_count: grid.len() as u32,
            targets: None,
            bounds_px: Rectangle::default(),
        }
    }
}

impl CubePipeline {
    fn ensure_targets(&mut self, device: &wgpu::Device, w: u32, h: u32) {
        if self.targets.as_ref().is_some_and(|t| t.size == (w, h)) {
            return;
        }
        let mk = |samples: u32, format: wgpu::TextureFormat, usage: wgpu::TextureUsages| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("cube target"),
                    size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let msaa = mk(MSAA, self.format, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let depth = mk(MSAA, DEPTH, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let resolve = mk(1, self.format, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING);
        let blit_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.blit_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&resolve) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        });
        self.targets = Some(Targets { size: (w, h), msaa, depth, resolve, blit_bind });
    }
}

impl shader::Primitive for CubePrimitive {
    type Pipeline = CubePipeline;

    fn prepare(
        &self,
        pipeline: &mut CubePipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        let s = viewport.scale_factor() as f32;
        let px = Rectangle { x: bounds.x * s, y: bounds.y * s, width: bounds.width * s, height: bounds.height * s };
        pipeline.bounds_px = px;
        let (w, h) = (px.width.round().max(1.0) as u32, px.height.round().max(1.0) as u32);
        pipeline.ensure_targets(device, w, h);

        let aspect = w as f32 / h as f32;
        let dist = 9.0;
        let eye = Vec3::new(
            dist * self.pitch.cos() * self.yaw.sin(),
            dist * self.pitch.sin(),
            dist * self.pitch.cos() * self.yaw.cos(),
        );
        let view = Mat4::look_at_rh(eye, Vec3::new(0.0, 0.35, 0.0), Vec3::Y);
        let proj = Mat4::perspective_rh(30f32.to_radians(), aspect, 0.1, 100.0);
        let model = Mat4::from_translation(Vec3::new(0.0, 0.6, 0.0)) * Mat4::from_scale(Vec3::new(1.2, 0.6, 0.8));
        let u = Uniforms {
            view_proj: (proj * view).to_cols_array_2d(),
            model: model.to_cols_array_2d(),
            bg_top: self.bg_top,
            bg_bottom: self.bg_bottom,
            base: self.base,
            edge: self.edge,
            grid: self.grid,
            eye: [eye.x, eye.y, eye.z, 1.0],
            flags: [if pipeline.format.is_srgb() { 0.0 } else { 1.0 }, 0.0, 0.0, 0.0],
        };
        queue.write_buffer(&pipeline.uniforms, 0, bytemuck::bytes_of(&u));
    }

    fn render(
        &self,
        pipeline: &CubePipeline,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clip_bounds: &Rectangle<u32>,
    ) {
        let Some(t) = pipeline.targets.as_ref() else { return };
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("cube msaa"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.msaa,
                    depth_slice: None,
                    resolve_target: Some(&t.resolve),
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Discard },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_bind_group(0, &pipeline.bind, &[]);
            pass.set_pipeline(&pipeline.bg_pipe);
            pass.draw(0..3, 0..1);
            pass.set_pipeline(&pipeline.grid_pipe);
            pass.set_vertex_buffer(0, pipeline.gbuf.slice(..));
            pass.draw(0..pipeline.grid_count, 0..1);
            pass.set_pipeline(&pipeline.cube_pipe);
            pass.set_vertex_buffer(0, pipeline.vbuf.slice(..));
            pass.set_index_buffer(pipeline.ibuf.slice(..), wgpu::IndexFormat::Uint16);
            pass.draw_indexed(0..36, 0, 0..1);
            pass.set_pipeline(&pipeline.edge_pipe);
            pass.set_vertex_buffer(0, pipeline.ebuf.slice(..));
            pass.draw(0..24, 0..1);
        }
        {
            let b = pipeline.bounds_px;
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("cube blit"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_viewport(b.x, b.y, b.width, b.height, 0.0, 1.0);
            pass.set_scissor_rect(clip_bounds.x, clip_bounds.y, clip_bounds.width, clip_bounds.height);
            pass.set_pipeline(&pipeline.blit_pipe);
            pass.set_bind_group(0, &t.blit_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        metrics::frame_encoded();
    }
}

fn cube_mesh() -> (Vec<Vertex>, Vec<u16>, Vec<Vertex>) {
    let faces: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
        ([1., 0., 0.], [0., 1., 0.], [0., 0., 1.]),
        ([-1., 0., 0.], [0., 1., 0.], [0., 0., -1.]),
        ([0., 1., 0.], [0., 0., 1.], [1., 0., 0.]),
        ([0., -1., 0.], [0., 0., -1.], [1., 0., 0.]),
        ([0., 0., 1.], [1., 0., 0.], [0., 1., 0.]),
        ([0., 0., -1.], [-1., 0., 0.], [0., 1., 0.]),
    ];
    let mut v = Vec::new();
    let mut i = Vec::new();
    for (n, a, b) in faces {
        let n3 = Vec3::from(n);
        let (a3, b3) = (Vec3::from(a), Vec3::from(b));
        // Ensure CCW winding seen from outside.
        let (a3, b3) = if a3.cross(b3).dot(n3) > 0.0 { (a3, b3) } else { (b3, a3) };
        let base = v.len() as u16;
        for (sa, sb) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
            let p = n3 + a3 * sa + b3 * sb;
            v.push(Vertex { pos: p.into(), normal: n });
        }
        i.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    let mut e = Vec::new();
    let c = |x: f32, y: f32, z: f32| Vertex { pos: [x * 1.003, y * 1.003, z * 1.003], normal: [0.; 3] };
    for a in [-1f32, 1.] {
        for b in [-1f32, 1.] {
            e.extend([c(-1., a, b), c(1., a, b), c(a, -1., b), c(a, 1., b), c(a, b, -1.), c(a, b, 1.)]);
        }
    }
    (v, i, e)
}

fn grid_mesh() -> Vec<Vertex> {
    let mut g = Vec::new();
    let n = 12;
    let step = 0.5;
    let ext = n as f32 * step;
    for k in -n..=n {
        let t = k as f32 * step;
        let major = if k == 0 { 2.0 } else if k % 4 == 0 { 1.0 } else { 0.0 };
        g.push(Vertex { pos: [t, 0.0, -ext], normal: [major, 0., 0.] });
        g.push(Vertex { pos: [t, 0.0, ext], normal: [major, 0., 0.] });
        g.push(Vertex { pos: [-ext, 0.0, t], normal: [major, 0., 0.] });
        g.push(Vertex { pos: [ext, 0.0, t], normal: [major, 0., 0.] });
    }
    g
}

const SHADER: &str = r#"
struct U {
    view_proj: mat4x4<f32>,
    model: mat4x4<f32>,
    bg_top: vec4<f32>,
    bg_bottom: vec4<f32>,
    base: vec4<f32>,
    edge: vec4<f32>,
    grid: vec4<f32>,
    eye: vec4<f32>,
    flags: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u: U;

fn encode(c: vec3<f32>) -> vec3<f32> {
    if (u.flags.x > 0.5) {
        let lo = c * 12.92;
        let hi = 1.055 * pow(max(c, vec3(0.0)), vec3(1.0 / 2.4)) - 0.055;
        return select(hi, lo, c <= vec3(0.0031308));
    }
    return c;
}

struct BgOut { @builtin(position) pos: vec4<f32>, @location(0) t: f32 };
@vertex fn vs_bg(@builtin(vertex_index) i: u32) -> BgOut {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var o: BgOut;
    o.pos = vec4<f32>(uv * 2.0 - 1.0, 1.0, 1.0);
    o.t = uv.y * 0.5;
    return o;
}
@fragment fn fs_bg(i: BgOut) -> @location(0) vec4<f32> {
    let t = clamp(i.t, 0.0, 1.0);
    return vec4<f32>(encode(mix(u.bg_bottom.rgb, u.bg_top.rgb, t)), 1.0);
}

struct VOut { @builtin(position) pos: vec4<f32>, @location(0) n: vec3<f32>, @location(1) w: vec3<f32> };
@vertex fn vs_cube(@location(0) p: vec3<f32>, @location(1) n: vec3<f32>) -> VOut {
    let wp = u.model * vec4<f32>(p, 1.0);
    var o: VOut;
    o.pos = u.view_proj * wp;
    o.n = normalize((u.model * vec4<f32>(n, 0.0)).xyz);
    o.w = wp.xyz;
    return o;
}
@fragment fn fs_cube(i: VOut) -> @location(0) vec4<f32> {
    let n = normalize(i.n);
    let v = normalize(u.eye.xyz - i.w);
    let key = normalize(vec3<f32>(0.45, 0.8, 0.55));
    let fill = normalize(vec3<f32>(-0.6, 0.25, -0.3));
    // Soft hemisphere ambient + wrapped key + gentle fill + subtle rim/spec.
    let hemi = mix(0.55, 1.0, n.y * 0.5 + 0.5);
    let kd = max((dot(n, key) + 0.25) / 1.25, 0.0);
    let fd = max(dot(n, fill), 0.0);
    let h = normalize(key + v);
    let spec = pow(max(dot(n, h), 0.0), 48.0) * 0.18;
    let rim = pow(1.0 - max(dot(n, v), 0.0), 3.0) * 0.12;
    let c = u.base.rgb * (0.38 * hemi + 0.62 * kd + 0.15 * fd) + vec3<f32>(spec + rim);
    return vec4<f32>(encode(c), 1.0);
}
@fragment fn fs_edge(i: VOut) -> @location(0) vec4<f32> {
    return vec4<f32>(encode(u.edge.rgb), 1.0);
}

struct GOut { @builtin(position) pos: vec4<f32>, @location(0) a: f32, @location(1) major: f32 };
@vertex fn vs_grid(@location(0) p: vec3<f32>, @location(1) n: vec3<f32>) -> GOut {
    var o: GOut;
    o.pos = u.view_proj * vec4<f32>(p, 1.0);
    let d = length(p.xz);
    o.a = clamp(1.15 - d / 6.0, 0.0, 1.0);
    o.major = n.x;
    return o;
}
@fragment fn fs_grid(i: GOut) -> @location(0) vec4<f32> {
    let k = select(select(0.55, 0.9, i.major > 0.5), 1.0, i.major > 1.5);
    return vec4<f32>(encode(u.grid.rgb), u.grid.a * k * i.a);
}

"#;

const BLIT_SHADER: &str = r#"
struct BOut { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs_blit(@builtin(vertex_index) i: u32) -> BOut {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var o: BOut;
    o.pos = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    o.uv = uv;
    return o;
}
@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var smp: sampler;
@fragment fn fs_blit(i: BOut) -> @location(0) vec4<f32> {
    return textureSample(tex, smp, i.uv);
}
"#;
