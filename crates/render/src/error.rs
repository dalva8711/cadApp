//! Typed errors for `cad-render`.

/// Everything that can go wrong creating or driving a renderer.
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    /// No suitable GPU adapter exists (for example on a headless CI machine).
    #[error("no GPU adapter available: {0}")]
    NoAdapter(String),
    /// The adapter refused to create a device.
    #[error("GPU device request failed: {0}")]
    Device(String),
    /// The native layer could not be turned into a wgpu surface.
    #[error("surface creation failed: {0}")]
    Surface(String),
    /// A mesh broke an invariant the renderer relies on, so it was not uploaded.
    #[error("invalid mesh: {0}")]
    InvalidMesh(String),
    /// A requested render-target size is zero or exceeds the device limit.
    #[error("invalid render size {width}x{height}")]
    InvalidSize {
        /// Requested width in pixels.
        width: u32,
        /// Requested height in pixels.
        height: u32,
    },
    /// Reading rendered pixels back from the GPU failed.
    #[error("GPU readback failed: {0}")]
    Readback(String),
    /// The render thread could not be started or has stopped.
    #[error("render thread: {0}")]
    Thread(String),
}
