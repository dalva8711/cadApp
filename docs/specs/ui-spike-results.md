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

## 1.12 Measurements (quiet machine)

Owner: performance-auditor. These numbers replace the contended figures in the per-candidate specs, which were taken at load averages of 23–63.
- **Script:** `spikes/ui/measure/measure.sh`. Raw numbers and logs: `spikes/ui/measure/results.md` and `spikes/ui/measure/raw/`.
- **Setup:** Apple M4, macOS 27.2.1, 60 Hz display at 2×, rustc 1.100.1. Release builds with thin LTO, cgu=1, and strip, the same profile as the workspace.
- **Method:** candidates were run one at a time, with a wait for a 1-minute load below 4 before each block. The load is listed per measurement as start → end.
- **When:** iced on 2026-12-13 at 21:41–21:44; Slint and GPUI on 2026-12-14 at 08:12–08:19. The gap is because the display slept and the screen locked, which stops rendering. The script now refuses to measure in that state.

### Comparison
| Metric | iced 0.14 | Slint 1.19.1 (Skia) | GPUI (gpui-pre 0.3.16) |
|---|---|---|---|
| Cold start, ext median / p90 (10 runs after 1 warm-up) | **162.7 / 169.3 ms** (load 3.73→2.99) | **181.4 / 187.2 ms** (load 2.33→2.79) | **123.6 / 141.6 ms** (load 2.60→2.21) |
| Cold start, app `FIRST_PRESENT_MS` median | 155.9 ms (from `main()`) | 181.2 ms (from exec) | 123.3 ms (from exec) |
| Stripped binary | 9,442,976 B = **9.44 MB** | 18,157,456 B = **18.16 MB** | 21,746,112 B = **21.75 MB** |
| Idle CPU, `PAUSE=1`, mean over 30 s | **0.00 %** (load 2.99→2.28) | **0.00 %** (load 2.79→2.43) | **0.11 %** (load 2.71→2.39) |
| fps at 1440×900, spinning, about 20 s: mean / p50 / p95 | **60.0** / 16.66 / 16.97 ms (load 2.28→2.17) | **60.0** / 16.65 / 17.26 ms (load 2.43→2.69) | **60.0** / 16.67 / 16.92 ms (load 2.39→1.96) |
| Peak RSS (`/usr/bin/time -l`, spin run) | 97.9 MiB (load 2.17) | 110.6 MiB (load 2.69) | 96.6 MiB (load 1.96) |
| `SELFTEST=1` | PASS (load 2.16) | PASS (load 2.69) | PASS (load 1.96) |
| Clean release build | 42.0 s (start load 3.82) | 54.0 s (start load 3.70; prebuilt Skia) | 104.0 s (start load 3.60) |

How to read the cold-start rows:
- "ext" is the wall time from spawn until the `FIRST_PRESENT_MS` line appears on stdout. It is the same clock for every candidate and includes exec.
- iced's own stamp starts at `main()`, so its app figure omits dyld time. The ext figure is the one used for scoring.
- fps is vsync-capped at 60 Hz for all three, so the fps row doesn't separate them.

### Scores on the measured criteria (0–5, then weighted)
Each number maps linearly to a 0–5 score, clamped to [0, 5]:
- **Cold start:** score = 5 × (1 − t_ext / 1000 ms). At the 1 s gate the score is 0.
- **Size:** score = 5 × (1 − MB / 50). 50 MB is the whole-app download budget.
- **Idle CPU:** score = 5.5 − %CPU. Anything at or below 0.5 % counts as 5, because that is the `ps` noise floor for true on-demand redraw.
- **Weighted points** = score / 5 × weight.

| Criterion (weight) | iced | Slint | GPUI |
|---|---|---|---|
| Cold start (8) | 162.7 ms → 4.19 → **6.70** | 181.4 ms → 4.09 → **6.55** | 123.6 ms → 4.38 → **7.01** |
| Size (5) | 9.44 MB → 4.06 → **4.06** | 18.16 MB → 3.18 → **3.18** | 21.75 MB → 2.83 → **2.83** |
| Idle CPU (5) | 0.00 % → 5.0 → **5.00** | 0.00 % → 5.0 → **5.00** | 0.11 % → 5.0 → **5.00** |
| **Subtotal (out of 18)** | **15.76** | **14.73** | **14.84** |

### Hard gates
| Gate | iced | Slint | GPUI |
|---|---|---|---|
| ≥ 60 fps at 1440×900 (vsync cap; ≥ 59.5 mean counts as at the cap) | PASS (60.0) | PASS (60.0) | PASS (60.0) |
| Cold start < 1 s (ext median) | PASS (163 ms) | PASS (181 ms) | PASS (124 ms) |

### Notes for ADR 0002
- On a quiet machine every candidate is 5–8× under the 1 s cold-start gate and idles at 0 %. The measured criteria separate the candidates by only about 1 point out of 18, so the qualitative criteria decide.
- GPUI starts fastest even though it compiles its Metal shaders at runtime (`runtime_shaders`).
- iced is smallest by 9–12 MB.
- **iced redraw caveat:** iced redraws the full window on every message. The spike's `RUN_SECS` 120 ms timer alone drove paused CPU to 2.74 %. In the real app, periodic subscriptions must be avoided or kept off the view path.
- Not measured here: fps headroom beyond 60 Hz, which the display caps. The 500k-triangle viewport target is covered for GPUI in 1.3.

## 1.14 Weighted scoring and decision

Owner: rust-architect · Date: 2026-12-14 · Feeds [ADR 0002](../decisions/0002-ui-framework.md).

### Inputs
- **Taken as given:**
  - the measured scores from 1.12 above (cold start, size, idle CPU)
  - the design scores from [`ui-spike/design-scoring.md`](ui-spike/design-scoring.md) (look plus tool access, scored blind; text; accessibility)
- **Scored here:** viewport embedding, docs and maturity, wgpu alignment, and license. The evidence is the three spike docs ([`iced.md`](ui-spike/iced.md), [`slint.md`](ui-spike/slint.md), [`gpui.md`](ui-spike/gpui.md)) and the 1.3 section above.
- **Re-verified on 2026-12-14** with `cargo info` and the crates.io API: crate versions, licenses, and release dates.
- **Scale:** each score is 0–5, in half steps. Points = score / 5 × weight.

### Rationale for the criteria scored here

**Viewport embedding (20).** All three hold 60 fps (vsync cap) with zero CPU copies and no wgpu validation errors, and all three passed a self-test showing that orbit drags don't leak into the panels. What separates them is how the viewport fits into the frame, how much it costs the UI thread, and how it handles resize.

| | Score | Why |
|---|---|---|
| **iced** | **4.5** | It's the cleanest mechanism. The first-class `shader` widget draws inside iced's own frame, on the same device and encoder. It has no `unsafe` and no platform code. Resize is reallocated in `prepare`, so the viewport can't lag the UI. **Minus:** depth plus MSAA needs our own targets and **one extra GPU blit** per frame, and the glue (~200 lines) is the largest of the three. We also hit the press-position batching gotcha. |
| **GPUI** | **4.0** | `NativeView` + `CAMetalLayer` has **no copy and no blit**: wgpu presents its own drawable and the OS compositor combines the layers. Glue is about 50–100 lines, there's full format freedom (EDR possible later), and 471k triangles leave more than 14 ms of headroom per frame. **Minus:** the layer **can lag the UI by 1–2 frames during live resize** (hidden by `set_background`). Surface creation is `unsafe` (`SurfaceTargetUnsafe::CoreAnimationLayer`). The spike renders on the main thread inside `render()`, so `get_current_texture()` can block up to a vsync, which means the real app **needs a dedicated render thread**. GPUI overlays can't apply opacity or transforms to the viewport, and the mechanism is macOS-only. |
| **Slint** | **3.5** | It imports a zero-copy texture through `Image::try_from(wgpu::Texture)` with about 45 lines of glue and no `unsafe`, and resize happens in the same frame. **Minus:** Skia on a GPU surface has no partial rendering, so **every viewport frame redraws the whole UI on the UI thread** (~15 % of a core while spinning). The viewport also renders in `BeforeRendering` on the UI thread, so a heavy frame adds straight to UI frame time, and the 471k-triangle case was not measured. Import is Rgba8 only (no float or HDR), device limits default to `downlevel_webgl2_defaults()`, and there's no underlay path for wgpu. |

**Docs and maturity (10).**

| | Score | Why |
|---|---|---|
| **Slint** | **3.5** | It's a 1.x line backed by a company (SixtyFPS), with regular minor releases, good docs, LSP and live-preview tooling, a full std-widget set, and testing APIs. **Minus:** the wgpu and winit integrations are behind `unstable-wgpu-30` and `unstable-winit-030`, which "may be removed or changed in future minor releases", so the part we depend on most is the part without the 1.x guarantee. |
| **iced** | **2.5** | Production users (System76 COSMIC) and frequent releases. **Minus:** it's 0.x and **every minor release breaks core APIs** (0.12 → 0.13 → 0.14). The guides are thin, so the real documentation is the examples and the source. There's no tree view, menu bar, or native-style controls, and the bus factor rests mostly on one maintainer. |
| **GPUI** | **2.0** | Zed ships it daily in production, and gpui-component has 60+ components (Command palette, NumberInput, Dialog, and others) and a docs site. **Minus:** the churn is the worst of the three. `gpui-pre` is a crates.io snapshot of a Zed commit with no semver contract. gpui-component **pins it exactly** (`=0.3.16`), so upgrades are lockstep. Both crates have released **weekly** for months: gpui-component went 0.8.1 → 0.13.0 between 2026-10-26 and 2026-12-07, then **1.0.0 on 2026-12-14**. That 1.0.0 release switched its default backend to the `gpui` 0.3.0 line, and the 0.3.0 line has **no macOS AccessKit adapter** (`gpui_platform_apple` 0.3.0 has no `accesskit_macos` dependency, while `gpui-pre-macos` 0.3.16 does). So the "stable" release would regress accessibility (see ADR 0002). The crates.io story is split (`gpui` vs `gpui-pre`), and the dependency tree is heavy: a clean build takes 104 s, against 42 s for iced. |

**wgpu alignment (5).** Our target is wgpu 31.x, the latest is 31.0.1, and the kernel mesh path is plain CPU data, so it can't conflict.

| | Score | Why |
|---|---|---|
| **GPUI** | **4.0** | On macOS GPUI renders through Metal directly and **imposes no wgpu version**: `cargo tree -i wgpu` shows only our 31.0.1. **Minus:** `gpui-pre-platform` uses wgpu **30** for its Linux and Windows renderer (`gpui-pre-wgpu`), so the later ports would carry two wgpu majors unless we align them then. (`Cargo.lock` already lists 30.0.2 for that target, but macOS never compiles it.) |
| **Slint** | **2.0** | It forces **wgpu 30**, one major behind, and only behind an unstable feature. We must use exactly the major that Slint links, so every Slint upgrade can force a wgpu move, or block one. |
| **iced** | **1.5** | It forces **wgpu 27**, four majors behind, and bumps wgpu about once per iced release, so `cad-render` would always trail upstream. |

**License (2).** Each license is judged by what it obliges cadApp (`MIT OR Apache-2.0`) to do.

| | Score | Why |
|---|---|---|
| **iced** | **5.0** | MIT. Keep the notices. |
| **GPUI** | **5.0** | Apache-2.0 (`gpui-pre*` 0.3.16 and `gpui-component`, `gpui-base`, `gpui-kit-assets` 0.13.0, verified with `cargo info`). Keep the notices. The Lucide icons are ISC. Its transitive tree passes our `deny.toml` (task 1.19). It brings in two MPL-2.0 crates (`option-ext` is linked; `cbindgen` is build-only) and one 0BSD crate, and none of them constrains our license. |
| **Slint** | **2.5** | `GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0`. To stay MIT/Apache we'd take the royalty-free option. That carries an attribution duty (the AboutSlint widget or a "Made with Slint" badge) and a "no exposing Slint's APIs" clause, and it **isn't OSI**, so OSI-only distributors (Debian, for example) would fall back to GPLv3 for the binary. |

### Weighted table
Points = score / 5 × weight. Measured scores are rounded to two decimals here. The totals are summed from unrounded values, which is why iced's points add up to 68.26 but its total is 68.25.

| Criterion | Weight | iced score → points | Slint score → points | GPUI score → points | Source |
|---|---|---|---|---|---|
| Look plus tool access | 25 | 4.0 → **20.00** | 3.5 → **17.50** | 3.0 → **15.00** | 1.13, blind |
| Viewport embedding | 20 | 4.5 → **18.00** | 3.5 → **14.00** | 4.0 → **16.00** | here |
| Text | 10 | 2.5 → **5.00** | 3.5 → **7.00** | 5.0 → **10.00** | 1.13 |
| Accessibility | 10 | 0.5 → **1.00** | 3.0 → **6.00** | 3.5 → **7.00** | 1.13 |
| Docs and maturity | 10 | 2.5 → **5.00** | 3.5 → **7.00** | 2.0 → **4.00** | here |
| Cold start | 8 | 4.19 → **6.70** | 4.09 → **6.55** | 4.38 → **7.01** | 1.12 |
| Size | 5 | 4.06 → **4.06** | 3.18 → **3.18** | 2.83 → **2.83** | 1.12 |
| Idle CPU | 5 | 5.0 → **5.00** | 5.0 → **5.00** | 5.0 → **5.00** | 1.12 |
| wgpu alignment | 5 | 1.5 → **1.50** | 2.0 → **2.00** | 4.0 → **4.00** | here |
| License | 2 | 5.0 → **2.00** | 2.5 → **1.00** | 5.0 → **2.00** | here |
| **Total** | **100** | **68.25** | **69.23** | **72.84** | |

The arithmetic for each total:
- **iced:** 20 + 18 + 5 + 1 + 5 + 6.70 + 4.06 + 5 + 1.5 + 2 = **68.25**
- **Slint:** 17.5 + 14 + 7 + 6 + 7 + 6.55 + 3.18 + 5 + 2 + 1 = **69.23**
- **GPUI:** 15 + 16 + 10 + 7 + 4 + 7.01 + 2.83 + 5 + 4 + 2 = **72.84**

**Ranking: GPUI 72.84 > Slint 69.23 > iced 68.25.** GPUI leads Slint by 3.61 points and iced by 4.59.

### Hard gates
Every candidate passes every gate, so none is eliminated.

| Gate | iced | Slint | GPUI |
|---|---|---|---|
| Viewport ≥ 60 fps at 1440×900 | PASS (60.0) | PASS (60.0) | PASS (60.0; 471k triangles also at 60, from 1.3) |
| Cold start < 1 s | PASS (163 ms) | PASS (181 ms) | PASS (124 ms) |
| Both themes achievable, following the system | PASS | PASS (the system-state readback is a hack, per `slint.md`) | PASS |
| No unresolvable wgpu conflict with the kernel mesh path | PASS (27; the mesh path is CPU data) | PASS (30) | PASS (31 on macOS; Linux and Windows would need 30 aligned later) |

### Sensitivity check
Each case moves the look or accessibility weight by ±5 and leaves the other weights unchanged, so the total weight becomes 95 or 105. A common scale factor doesn't change the ranking. The normalized totals (rescaled to 100) are in brackets.

| Case | iced | Slint | GPUI | Winner | GPUI margin |
|---|---|---|---|---|---|
| Base | 68.25 | 69.23 | **72.84** | GPUI | +3.61 |
| Look 30 | 72.25 [68.81] | 72.73 [69.27] | **75.84** [72.23] | GPUI | +3.11 |
| Look 20 | 64.25 [67.64] | 65.73 [69.19] | **69.84** [73.51] | GPUI | +4.11 |
| Accessibility 15 | 68.75 [65.48] | 72.23 [68.79] | **76.34** [72.70] | GPUI | +4.11 |
| Accessibility 5 | 67.75 [71.32] | 66.23 [69.72] | **69.34** [72.99] | GPUI | +1.59 (over iced) |
| Look 30 and accessibility 5 (the worst case for GPUI) | 71.75 | 69.73 | **72.34** | GPUI | +0.59 (over iced) |

**The winner doesn't change** in any single ±5 shift, or even with both adverse shifts at once. In the worst combined case GPUI's lead over iced shrinks to 0.59 points.

**Robustness to my own scores.** I scored four criteria myself: viewport, docs, wgpu, and license. Changing any one of GPUI's scores by one full point in the adverse direction doesn't flip the result. For example, viewport 4.0 → 3.5 costs 2 points, docs 2.0 → 1.0 costs 2, and wgpu 4.0 → 3.0 costs 1, and GPUI still leads Slint at 70.84 or better. It takes **two** adverse changes at once (for example, viewport 3.5 **and** docs 1.0 → 68.84) to put Slint ahead. Even then, Slint stays behind on two things that weigh heavily for this project: wgpu (pinned behind an unstable feature) and license (attribution, not OSI).

### Reading the result
- **The look gap is cheap to close, but the text and accessibility gaps aren't.** The look scores are close (3.0–4.0), and the ui-designer found every look gap to be a styling choice made inside the time-box, not a framework limit (`design-scoring.md` §5). Text and accessibility are framework properties. GPUI has native CoreText text (5.0) and a real AccessKit → `NSAccessibility` tree (3.5). iced has no accessibility at all, which blocks an accessible 1.0.
- **Speed is a core promise, and GPUI wins on it.** It has the fastest cold start, a viewport with no blit and no UI redraw coupling, and no wgpu pin. Its main costs are churn and size: about 21.75 MB, which with OCCT's +22.3 MB (ADR 0003) uses about 44 MB of the ~50 MB budget uncompressed. Both risks are mitigated and tracked in ADR 0002.
- **Decision: GPUI** (`gpui-pre` 0.3.16 + `gpui-component` 0.13.0), with `cad-render` on **wgpu 31**. See [ADR 0002](../decisions/0002-ui-framework.md).
