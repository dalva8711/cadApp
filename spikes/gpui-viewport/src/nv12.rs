//! Mechanism (a): wgpu renders into IOSurface-backed NV12 planes that GPUI's `surface()`
//! element samples directly (zero CPU copy). GPUI 0.3.0's Metal renderer only accepts
//! `kCVPixelFormatType_420YpCbCr8BiPlanarFullRange` CVPixelBuffers, so we render RGBA
//! then run a GPU pass that converts to Y (full res) + CbCr (half res, 4:2:0).

use crate::renderer::CubeRenderer;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_core_foundation::{CFBoolean, CFDictionary, CFRetained, CFString, CFType};
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferCreate, CVPixelBufferGetIOSurface,
    kCVPixelBufferIOSurfacePropertiesKey, kCVPixelBufferMetalCompatibilityKey,
    kCVPixelFormatType_420YpCbCr8BiPlanarFullRange, kCVReturnSuccess,
};
use objc2_metal::{
    MTLDevice, MTLPixelFormat, MTLTexture, MTLTextureDescriptor, MTLTextureType, MTLTextureUsage,
};
use std::ptr::NonNull;
use wgpu::hal::api::Metal;

const RING: usize = 3;

const CONVERT: &str = r#"
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

fn fetch(pos: vec4<f32>, target_size: vec2<f32>) -> vec3<f32> {
    // Sampling at the target pixel centre; for the half-res chroma target the bilinear
    // sampler lands between 4 source texels and averages them (2x2 box filter).
    let uv = pos.xy / target_size;
    return to_srgb(textureSampleLevel(src, samp, uv, 0.0).rgb);
}

@fragment
fn fs_y(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let c = fetch(pos, vec2<f32>(textureDimensions(src)));
    // BT.601 full range, matching GPUI's surface_fragment matrix.
    let y = dot(c, vec3<f32>(0.299, 0.587, 0.114));
    return vec4<f32>(y, 0.0, 0.0, 1.0);
}

@fragment
fn fs_c(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let c = fetch(pos, vec2<f32>(textureDimensions(src)) * 0.5);
    let cb = dot(c, vec3<f32>(-0.168736, -0.331264, 0.5)) + 0.5;
    let cr = dot(c, vec3<f32>(0.5, -0.418688, -0.081312)) + 0.5;
    return vec4<f32>(cb, cr, 0.0, 1.0);
}
"#;

pub struct Nv12Target {
    pub pixel_buffer: CFRetained<CVPixelBuffer>,
    y_view: wgpu::TextureView,
    c_view: wgpu::TextureView,
}

pub struct Nv12Path {
    w: u32,
    h: u32,
    rgba_view: Option<wgpu::TextureView>,
    bind_group: Option<wgpu::BindGroup>,
    bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    pipe_y: wgpu::RenderPipeline,
    pipe_c: wgpu::RenderPipeline,
    ring: Vec<Nv12Target>,
    next: usize,
    pub reallocations: u32,
}

/// Wraps one plane of the IOSurface as a wgpu render target, without copying.
fn plane_texture(
    device: &wgpu::Device,
    raw_device: &ProtocolObject<dyn MTLDevice>,
    surface: &objc2_io_surface::IOSurfaceRef,
    plane: usize,
    w: u32,
    h: u32,
    mtl_format: MTLPixelFormat,
    format: wgpu::TextureFormat,
) -> wgpu::Texture {
    // SAFETY: plain Metal descriptor creation with valid, non-zero sizes.
    let desc = unsafe {
        MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
            mtl_format, w as usize, h as usize, false,
        )
    };
    desc.setUsage(MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead);
    let raw: Retained<ProtocolObject<dyn MTLTexture>> = raw_device
        .newTextureWithDescriptor_iosurface_plane(&desc, surface, plane)
        .expect("newTextureWithDescriptor:iosurface:plane: failed");
    // SAFETY: `raw` was created from wgpu's own MTLDevice with exactly this format/size/usage,
    // which is what texture_from_raw + create_texture_from_hal require.
    unsafe {
        let hal = wgpu::hal::metal::Device::texture_from_raw(
            raw,
            format,
            MTLTextureType::Type2D,
            1,
            1,
            wgpu::hal::CopyExtent { width: w, height: h, depth: 1 },
            None,
        );
        device.create_texture_from_hal::<Metal>(
            hal,
            &wgpu::TextureDescriptor {
                label: Some("nv12 plane"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
            wgpu::TextureUses::UNINITIALIZED,
            false,
        )
    }
}

fn create_target(device: &wgpu::Device, w: u32, h: u32) -> Nv12Target {
    let empty = CFDictionary::<CFString, CFType>::empty();
    // SAFETY: reading immutable CoreVideo constant CFStrings.
    let (k_io, k_mtl) = unsafe { (kCVPixelBufferIOSurfacePropertiesKey, kCVPixelBufferMetalCompatibilityKey) };
    let attrs = CFDictionary::<CFString, CFType>::from_slices(
        &[k_io, k_mtl],
        &[empty.as_ref(), CFBoolean::new(true).as_ref()],
    );
    let mut out: *mut CVPixelBuffer = std::ptr::null_mut();
    // SAFETY: `out` is a valid writable pointer; the attributes dictionary is a valid CFDictionary.
    let status = unsafe {
        CVPixelBufferCreate(
            None,
            w as usize,
            h as usize,
            kCVPixelFormatType_420YpCbCr8BiPlanarFullRange,
            Some(attrs.as_opaque()),
            NonNull::from(&mut out),
        )
    };
    assert_eq!(status, kCVReturnSuccess, "CVPixelBufferCreate failed");
    // SAFETY: a successful Create returns a +1 retained, non-null buffer.
    let pixel_buffer = unsafe { CFRetained::from_raw(NonNull::new(out).unwrap()) };
    let surface = CVPixelBufferGetIOSurface(Some(&pixel_buffer)).expect("pixel buffer has no IOSurface");
    // SAFETY: as_hal only borrows the Metal device; we don't outlive the borrow.
    let hal_device = unsafe { device.as_hal::<Metal>() }.expect("not the Metal backend");
    let raw_device = hal_device.raw_device().clone();
    drop(hal_device);
    let y = plane_texture(device, &raw_device, &surface, 0, w, h, MTLPixelFormat::R8Unorm, wgpu::TextureFormat::R8Unorm);
    let c = plane_texture(device, &raw_device, &surface, 1, w / 2, h / 2, MTLPixelFormat::RG8Unorm, wgpu::TextureFormat::Rg8Unorm);
    Nv12Target {
        pixel_buffer,
        y_view: y.create_view(&Default::default()),
        c_view: c.create_view(&Default::default()),
    }
}

impl Nv12Path {
    pub const RGBA_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

    pub fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nv12 convert"),
            source: wgpu::ShaderSource::Wgsl(CONVERT.into()),
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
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
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let mk = |fs: &str, format: wgpu::TextureFormat| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fs),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipe_y = mk("fs_y", wgpu::TextureFormat::R8Unorm);
        let pipe_c = mk("fs_c", wgpu::TextureFormat::Rg8Unorm);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self { w: 0, h: 0, rgba_view: None, bind_group: None, bgl, sampler, pipe_y, pipe_c, ring: Vec::new(), next: 0, reallocations: 0 }
    }

    /// Renders a frame and returns the CVPixelBuffer to hand to GPUI.
    /// Blocks until the GPU finished (so GPUI never samples a half-written surface).
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        cube: &mut CubeRenderer,
        w: u32,
        h: u32,
        t: f32,
        yaw: f32,
        pitch: f32,
        clear: wgpu::Color,
    ) -> CFRetained<CVPixelBuffer> {
        // NV12 needs even dimensions.
        let (w, h) = (w.max(2) & !1, h.max(2) & !1);
        if (w, h) != (self.w, self.h) {
            self.w = w;
            self.h = h;
            self.reallocations += 1;
            let rgba = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("rgba offscreen"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: Self::RGBA_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let view = rgba.create_view(&Default::default());
            self.bind_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                ],
            }));
            self.rgba_view = Some(view);
            self.ring = (0..RING).map(|_| create_target(device, w, h)).collect();
        }
        let target = &self.ring[self.next];
        self.next = (self.next + 1) % RING;
        let mut enc = device.create_command_encoder(&Default::default());
        cube.encode(device, queue, &mut enc, self.rgba_view.as_ref().unwrap(), w, h, t, yaw, pitch, clear);
        for (view, pipe) in [(&target.y_view, &self.pipe_y), (&target.c_view, &self.pipe_c)] {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("nv12"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, self.bind_group.as_ref().unwrap(), &[]);
            pass.draw(0..3, 0..1);
        }
        let idx = queue.submit([enc.finish()]);
        // GPUI renders on its own MTLCommandQueue; Metal does not order work across queues,
        // so wait for our submission before GPUI samples the IOSurface.
        device
            .poll(wgpu::PollType::Wait { submission_index: idx, timeout: None })
            .expect("poll");
        target.pixel_buffer.clone()
    }
}

/// Verification only (DUMP env var, run once): CPU-reads an NV12 buffer back, converts it
/// with GPUI's own BT.601 matrix, and writes a PPM. Not part of the per-frame path.
pub fn dump_ppm(pb: &CVPixelBuffer, path: &str) {
    use objc2_core_video::*;
    // SAFETY: lock/unlock bracket all reads of the plane base addresses; reads stay within
    // height * bytes_per_row of each plane.
    unsafe {
        CVPixelBufferLockBaseAddress(pb, CVPixelBufferLockFlags::ReadOnly);
        let w = CVPixelBufferGetWidth(pb);
        let h = CVPixelBufferGetHeight(pb);
        let y = CVPixelBufferGetBaseAddressOfPlane(pb, 0) as *const u8;
        let c = CVPixelBufferGetBaseAddressOfPlane(pb, 1) as *const u8;
        let ys = CVPixelBufferGetBytesPerRowOfPlane(pb, 0);
        let cs = CVPixelBufferGetBytesPerRowOfPlane(pb, 1);
        let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
        for row in 0..h {
            for col in 0..w {
                let yy = *y.add(row * ys + col) as f32 / 255.0;
                let cb = *c.add((row / 2) * cs + (col / 2) * 2) as f32 / 255.0 - 0.5;
                let cr = *c.add((row / 2) * cs + (col / 2) * 2 + 1) as f32 / 255.0 - 0.5;
                let r = yy + 1.402 * cr;
                let g = yy - 0.3441 * cb - 0.7141 * cr;
                let b = yy + 1.772 * cb;
                for v in [r, g, b] {
                    out.push((v.clamp(0.0, 1.0) * 255.0).round() as u8);
                }
            }
        }
        CVPixelBufferUnlockBaseAddress(pb, CVPixelBufferLockFlags::ReadOnly);
        std::fs::write(path, out).expect("write ppm");
    }
}
