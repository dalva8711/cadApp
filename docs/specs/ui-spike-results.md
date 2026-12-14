# UI spike results (Spike A → ADR 0002)

Evidence for choosing the UI framework, gathered in Phase 1 (`docs/phase-plans/phase-1.md`, Spike A). Each section is one task's result.

## 1.3 GPUI viewport embedding (risk gate)

**Verdict: PASS.** GPUI 0.3.0 can host a wgpu viewport GPU-side with no per-frame CPU readback, at 60 fps, which is the display's refresh cap. The recommended mechanism is **(b) `NativeView` + `CAMetalLayer`**. Mechanism (a) also works but has quality costs, listed below.

Caveat: this environment had no Screen Recording or Accessibility permission. That means two things could not be checked automatically: (1) a screenshot of the composited window, and (2) synthetic orbit drags. Both need a one-minute manual check before ADR 0002. Run `MODE=native cargo run --release` in `spikes/gpui-viewport`, look at the window, and drag over the viewport. The log prints `drags=N` every 2 s. Real mouse events did reach GPUI during the runs (`root_mouse_events` > 0), but CGEvent injection was blocked.

### Setup
| Item | Value |
|---|---|
| Spike | `spikes/gpui-viewport/` (`MODE=surface` or `native`, `CUBES=N`, `RUN_SECS=S`, `THEME=dark`, `DUMP=path.ppm`) |
| Versions | `gpui` 0.3.0, `gpui_platform` 0.3.0 (features `runtime_shaders`, `font-kit`), `wgpu` 31.0.1 (Metal), `objc2-metal` 0.3.2, `objc2-core-video` 0.3.2, rustc 1.100.1 |
| Machine | Apple M4, built-in Liquid Retina display (2880×1864, 60 Hz), macOS 27.2.1 |
| Window | 1440×900 pt. The viewport is 920×827 pt, which is **1840×1654 px** at 2×. It sits between a 240 pt sidebar, a 280 pt inspector, and a 44 pt toolbar. |
| Scene | One lit, depth-tested cube with 4× MSAA (12 triangles). A stress variant uses `CUBES=34`: a 34³ instanced grid of **471,648 triangles**. |
| wgpu version | `cargo tree -i wgpu` shows a **single wgpu 31.0.1**. GPUI pulls no wgpu on macOS (`gpui_renderer_wgpu` is only used on Linux and Windows), so GPUI imposes **no wgpu pin**. |

### What GPUI 0.3.0 actually exposes (verified in source, not docs)
- `gpui::surface(CFRetained<CVPixelBuffer>)` and `Window::paint_surface`. The Metal renderer (`gpui_platform_apple/src/metal_renderer.rs::draw_surfaces`) makes Metal textures from the buffer through a `CVMetalTextureCache`, so it reads the pixels zero-copy. However, it **only accepts `kCVPixelFormatType_420YpCbCr8BiPlanarFullRange` (NV12)** and errors on anything else (`anyhow::ensure!`). The shader converts with a fixed BT.601 full-range matrix. This path exists for Zed's screen-share video. It doesn't accept RGBA or BGRA.
- `gpui::NativeView` (`gpui/src/window/native_view.rs`, plus the `native_view` example) hosts an `NSView` inside GPUI layout. The view is composited **beneath** GPUI content, so GPUI elements painted later cover it. GPUI owns the view's frame and visibility. Mouse routing follows GPUI hit-testing: an element in front that calls `.occlude()` keeps all mouse input in GPUI. macOS only.
- There is no API for handing GPUI a raw `MTLTexture`, and no wgpu interop.

### Mechanisms tried
| | (a) IOSurface NV12 → `gpui::surface()` | (b) `NativeView` hosting a `CAMetalLayer` |
|---|---|---|
| How | wgpu renders RGBA (sRGB) → a GPU pass converts it to Y (R8, full res) and CbCr (RG8, half res), written straight into the planes of a 3-buffer ring of IOSurface-backed `CVPixelBuffer`s. Each plane is a Metal texture from `newTextureWithDescriptor:iosurface:plane:`, wrapped in wgpu through `hal::metal::Device::texture_from_raw` + `create_texture_from_hal`. GPUI samples the buffer. | A layer-hosting `NSView` with a `CAMetalLayer`, passed to `NativeView::new`. wgpu creates its surface with `SurfaceTargetUnsafe::CoreAnimationLayer`, then reconfigures to the element's device-pixel bounds (captured with a `canvas`) and presents directly. A transparent `.occlude()` div over it takes the input. |
| Works? | Yes. A one-off CPU dump of the NV12 buffer (verification only, `DUMP=`) shows the correctly lit, depth-tested cube. GPUI logged no errors. | Yes. The layer frame is 920×827 pt with a 1840×1654 drawable, it isn't hidden, and it's attached to GPUI's view tree. No errors. |
| Per-frame copy | No CPU copy. There is one **extra GPU pass**, the RGBA → NV12 conversion, and GPUI samples once more to composite. | **None**. wgpu presents its own drawable and the OS compositor combines the layers. |
| CPU readback | None | None |
| fps, 1 cube | 60.1 (p50 16.67 ms, p95 16.72, p99 16.91) | 60.1 (p50 16.66, p95 16.95, p99 17.04) |
| fps, 471k tris | 59.8 (p50 16.67, p95 17.62, p99 18.72) | 59.9 (p50 16.67, p95 17.15, p99 17.62) |
| wgpu call on the UI thread | 1 cube: p50 1.46 ms. 471k tris: p50 6.19 ms. This includes a **blocking wait for the GPU**. | 1 cube: p50 0.70 ms. 471k tris: p50 1.35 ms, p95 15.9 ms. The p95 is blocking on the next drawable (vsync back-pressure). |
| Resize (scripted 1440×900 → 1100×700 → back) | Correct, with 3 reallocations of the NV12 ring. The size must be even. | Correct, with 3 `surface.configure` calls. GPUI's docs warn the native view can lag its element by 1–2 frames during a move or resize, and that gap is filled with `NativeView::set_background`. |
| Image quality | **Lossy**: 4:2:0 chroma subsampling (colored 1 px edges and selection highlights bleed at half resolution), 8-bit BT.601 YCbCr quantization, and **no alpha**. | Full quality: BGRA8 sRGB at native resolution, with any format or colorspace wgpu supports (EDR is possible later). |
| Glue code | About 310 lines (`src/nv12.rs` without the dump helper), plus 2 `unsafe` interop blocks | About 50 lines in `src/main.rs`: view and layer creation, surface creation, configure and present |
| Input | A plain GPUI element, so standard GPUI hit-testing applies | Handled by the `.occlude()` overlay div. Drags over the sidebars don't reach it. Automated injection was blocked here (see the caveat). |

(c) CPU readback was not needed.

No wgpu validation errors appeared in any run (`InstanceFlags::VALIDATION` was on, with an uncaptured-error handler).

### Gotchas
1. **The default GPUI build needs Xcode's Metal Toolchain**, a separate download (`xcodebuild -downloadComponent MetalToolchain`). Without it, `gpui_platform_apple`'s build script fails. The spike uses the `runtime_shaders` feature instead, which compiles the shaders at startup and costs some cold start. Decide per CI runner and measure in 1.12.
2. `gpui_platform` defaults don't include `font-kit`. Enable it explicitly on macOS.
3. Path (a): NV12 only, so you need a conversion pass, even sizes, and a BT.601 full-range match. Metal doesn't order work across GPUI's command queue and ours, so the spike **blocks on `device.poll(Wait)`** every frame. A real implementation would use an `MTLSharedEvent` or fence, or publish the buffer from the previous frame (one frame of latency).
4. Path (b): rendering inside GPUI's `render()` on the main thread means `get_current_texture()` can block for up to a vsync. The real app should drive the viewport from its own render thread or display link, and only request GPUI frames when the UI changes.
5. Path (b): the native view always draws beneath GPUI content and is treated as opaque. GPUI overlays (view cube, tooltips, popovers) work on top, but GPUI opacity and transforms don't apply to the viewport. It's **macOS only** in 0.3.0 (`NativeView::new` errors elsewhere), which is fine for cadApp's macOS target.
6. Path (b): the view's frame is updated through AppKit's compositor, not in the same transaction as GPUI's frame, so live resize can show a 1–2 frame gap filled with the background color.
7. The fps figures are capped by the 60 Hz display (Fifo). Headroom comes from the UI-thread cost above: path (b) leaves more than 14 ms per frame free with 471k triangles.

### Recommendation for 1.11c and ADR 0002
Use **(b) `NativeView` + `CAMetalLayer`**: zero copies, full quality, about 50 lines of glue, and no wgpu version coupling. Keep (a) only as a fallback if `NativeView` regresses. GPUI stays in the bake-off (task 1.11c can proceed).

### Drag verification (closed in 1.11c)
The open item above (`drag_events=0`, because CGEvent injection to the HID tap needs the Accessibility permission) is **closed: drags over the native viewport work.** The 1.11c spike (`spikes/ui/gpui`, `SELFTEST=1`) creates real `NSEvent`s in-process (`mouseEventWithType:…` with `LeftMouseDown` → 15× `LeftMouseDragged` → `LeftMouseUp`) and delivers them through `-[NSApplication sendEvent:]`, the same path the run loop uses for hardware events, so AppKit hit-testing runs against the `NSView` that hosts the `CAMetalLayer`. Result: the drag reached the GPUI `.occlude()` overlay with `drag_events 0→15`, and the cube orbited (yaw 0→1.20 rad, pitch 0→0.36 rad). **The native `NSView` did not swallow the events.** A control drag over the sidebar left yaw unchanged, so there was no leak. This was verified on gpui-pre 0.3.16 (the snapshot that gpui-component 0.13.0 requires), whose `NativeView` documents the same occlusion-based routing as gpui 0.3.0. Details are in `docs/specs/ui-spike/gpui.md`.
