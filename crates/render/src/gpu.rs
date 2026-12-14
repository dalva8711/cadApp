//! GPU instance, adapter, device and queue creation, plus a tiny blocking executor.

use crate::error::RenderError;
use std::future::Future;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

/// Counts and forwards wgpu validation errors, which would otherwise only be printed.
pub(crate) type ErrorSink = Arc<dyn Fn(String) + Send + Sync>;

/// The wgpu objects every renderer needs.
pub(crate) struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl Gpu {
    /// Create a high-performance device. Validation is on in debug builds and off in release
    /// builds unless `WGPU_VALIDATION=1`; `WGPU_VALIDATION=0` always turns it off. Uncaptured
    /// errors go to `on_error`.
    pub fn new(on_error: ErrorSink) -> Result<Self, RenderError> {
        let validate = match std::env::var("WGPU_VALIDATION").as_deref() {
            Ok("1") => true,
            Ok("0") => false,
            _ => cfg!(debug_assertions),
        };
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::METAL,
            flags: if validate {
                wgpu::InstanceFlags::VALIDATION
            } else {
                wgpu::InstanceFlags::empty()
            },
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .map_err(|e| RenderError::NoAdapter(e.to_string()))?;
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("cad-render device"),
            ..Default::default()
        }))
        .map_err(|e| RenderError::Device(e.to_string()))?;
        device.on_uncaptured_error(Arc::new(move |e| on_error(e.to_string())));
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
        })
    }
}

struct ThreadWaker(Thread);

impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

/// Block the current thread until `fut` completes. wgpu's Metal futures resolve immediately, so
/// this rarely parks.
pub(crate) fn block_on<F: Future>(fut: F) -> F::Output {
    let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut fut = std::pin::pin!(fut);
    loop {
        if let Poll::Ready(v) = fut.as_mut().poll(&mut cx) {
            return v;
        }
        thread::park();
    }
}
