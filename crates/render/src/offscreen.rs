//! Render to a texture and read the pixels back: golden-image tests, thumbnails, and any headless
//! use. There is no surface and no window.

use crate::camera::Camera;
use crate::error::RenderError;
use crate::gpu::Gpu;
use crate::mesh_renderer::{Frame, MeshRenderer};
use crate::scene::SceneMeshes;
use crate::theme::Theme;
use std::sync::{Arc, Mutex};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// A tightly packed RGBA8 (sRGB-encoded) image, origin top-left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes, row-major.
    pub rgba: Vec<u8>,
}

impl Image {
    /// The `[r, g, b, a]` of pixel `(x, y)`, or `None` outside the image.
    #[must_use]
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let i = (y as usize * self.width as usize + x as usize) * 4;
        self.rgba.get(i..i + 4)?.try_into().ok()
    }
}

/// A headless renderer.
pub struct OffscreenRenderer {
    gpu: Gpu,
    renderer: MeshRenderer,
    errors: Arc<Mutex<Vec<String>>>,
}

impl OffscreenRenderer {
    /// Create a device and pipeline.
    ///
    /// # Errors
    /// [`RenderError::NoAdapter`] when no GPU is available (callers such as tests should skip),
    /// or [`RenderError::Device`] if the device request fails.
    pub fn new() -> Result<Self, RenderError> {
        let errors = Arc::new(Mutex::new(Vec::new()));
        let sink = errors.clone();
        let gpu = Gpu::new(Arc::new(move |e| {
            if let Ok(mut v) = sink.lock() {
                v.push(e);
            }
        }))?;
        let renderer = MeshRenderer::new(&gpu.device, FORMAT);
        Ok(Self {
            gpu,
            renderer,
            errors,
        })
    }

    /// Name of the GPU in use.
    #[must_use]
    pub fn adapter_name(&self) -> String {
        self.gpu.adapter.get_info().name
    }

    /// Validation errors wgpu reported so far. Tests assert this is empty.
    #[must_use]
    pub fn validation_errors(&self) -> Vec<String> {
        self.errors
            .lock()
            .map_or_else(|_| Vec::new(), |v| v.clone())
    }

    /// Render `scene` and return the image.
    ///
    /// # Errors
    /// [`RenderError::InvalidMesh`], [`RenderError::InvalidSize`] or [`RenderError::Readback`].
    pub fn render(
        &mut self,
        scene: &SceneMeshes,
        camera: &Camera,
        theme: &Theme,
        width: u32,
        height: u32,
    ) -> Result<Image, RenderError> {
        let max = self.gpu.device.limits().max_texture_dimension_2d;
        if width == 0 || height == 0 || width > max || height > max {
            return Err(RenderError::InvalidSize { width, height });
        }
        self.renderer.set_scene(&self.gpu.device, scene)?;
        let device = &self.gpu.device;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen color"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        self.renderer.encode(
            device,
            &self.gpu.queue,
            &mut encoder,
            &Frame {
                target: &view,
                size: (width, height),
                camera,
                theme,
            },
        )?;
        let row_bytes = width * 4;
        let padded = row_bytes.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("offscreen readback"),
            size: u64::from(padded) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.gpu.queue.submit([encoder.finish()]);

        let (tx, rx) = std::sync::mpsc::channel();
        readback.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| RenderError::Readback(e.to_string()))?;
        rx.recv()
            .map_err(|e| RenderError::Readback(e.to_string()))?
            .map_err(|e| RenderError::Readback(e.to_string()))?;
        let mapped = readback
            .slice(..)
            .get_mapped_range()
            .map_err(|e| RenderError::Readback(e.to_string()))?;
        let mut rgba = Vec::with_capacity(row_bytes as usize * height as usize);
        for row in mapped.chunks_exact(padded as usize) {
            rgba.extend_from_slice(&row[..row_bytes as usize]);
        }
        drop(mapped);
        readback.unmap();
        Ok(Image {
            width,
            height,
            rgba,
        })
    }
}
