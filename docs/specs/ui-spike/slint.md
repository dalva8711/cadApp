# UI spike 1.11b: Slint 1.19 mock screen

Spike: `spikes/ui/slint/` (standalone Cargo project with an empty `[workspace]` table). Screenshots: `spikes/ui/screenshots/slint-light.png`, `slint-dark.png`, and `slint-dark-palette.png` (the ⌘K palette open). All were taken from the release build with `spikes/ui/tools/shot.sh`, which captures the app window only. The light shot was taken while the window was unfocused, so its traffic lights are grey.

**Verdict: passes every hard gate it can be tested on.** It holds 60 fps (vsync-capped) with 0 wgpu validation errors. Median cold start is 265 ms, and idle CPU is 0.0 % when paused. Both themes work, follow the system setting, and can be overridden. The viewport is a zero-copy wgpu texture that Slint samples directly. **The main costs:**
- wgpu is pinned to **30** behind the `unstable-wgpu-30` feature.
- The release binary is **18.2 MB**, mostly from Skia.
- The UI is redrawn in full on every viewport frame.
- There are no native materials (blur or vibrancy).

Accessibility goes through AccessKit. The in-process accessibility tree was verified, but VoiceOver itself could not be checked here.

## Versions
| Item | Value |
|---|---|
| Slint | **1.19.1** (`slint`, `slint-build`, `i-slint-*` 1.19.1). Built with `default-features = false` plus these features: `std`, `compat-1-2`, `backend-winit`, `renderer-skia`, `accessibility`, `unstable-wgpu-30`, `unstable-winit-030` |
| Widget style | `cupertino`, set with `CompilerConfiguration::with_style("cupertino")` in `build.rs` |
| Renderer | Skia (`skia-bindings` / `skia-safe` 0.157.0, a prebuilt static library downloaded at build time) on **wgpu 30 → Metal** |
| wgpu | **30.0.2**, a single copy shared with Slint. Our own `wgpu = "=30.0.2"` dependency only adds the `wgsl` feature. |
| winit / AccessKit | winit 0.30.13, `accesskit` 0.25.2, `accesskit_winit` 0.34.3 |
| Self-test only (optional feature `a11y-probe`) | `i-slint-backend-testing` 1.19.1 (`ElementHandle`) |
| Toolchain and machine | rustc 1.100.1, Apple M4, macOS 27.2.1, 2× Retina at 60 Hz |
| Release profile | `lto = "thin"`, `codegen-units = 1`, `strip = true` |

## What was built (the mock screen spec)
| Spec item | Implementation | Status |
|---|---|---|
| 1440×900 window | `with_winit_window_attributes_hook` (needs `unstable-winit-030`) sets a transparent, full-size-content titlebar with the title hidden, so the toolbar merges with it (a unified-toolbar look) | done |
| Toolbar: 8+ tool buttons with icon and tooltip, plus a segmented control | 10 tools in 4 groups with separators: Select V, New sketch S, Line L, Rectangle R, Circle C, Extrude E, Revolve ⇧R, Fillet F, Hole H, Measure M. Each has a hand-made SVG icon (`colorize`d per theme) and the built-in `Tooltip` element showing the name and shortcut. The Model/Sketch/Print segmented control is custom, with an animated sliding thumb. The toolbar also has a ⌘K search button and an appearance button (System → Light → Dark). | done |
| Left sidebar: 10-item tree | 10 rows (Origin; Bodies ▸ Bracket, Boss; Sketches ▸ Base profile, Mounting holes, Extrude 1, Fillet 1, Hole 1), each with indentation, a disclosure chevron, an icon, a trailing detail, and hover and selection states | done (a static tree; Slint has no tree widget, and `AccessibleRole.tree` is "not provided yet") |
| Right inspector: 4 numeric mm fields, one with scrub | Width, Depth, Height, and Fillet radius as `TextInput` fields with an "mm" suffix, committed with Enter. Dragging the underlined "Width" label scrubs at 0.1 mm/pt with an ew-resize cursor. Below them are a cupertino `ComboBox` and `Switch`, plus a live Volume, Mass, and Bounding box | done |
| Light/dark following the system, plus an override | A `Theme` global of semantic tokens. `mode` 0/1/2 means System/Light/Dark. `THEME=light\|dark` forces a mode, the toolbar button and ⇧⌘D cycle it, and `Palette.color-scheme` is set so the cupertino widgets follow. | done |
| Shortcuts for 3+ tools, ⌘K palette | `KeyBinding { keys: @keys(...) }` inside a root `FocusScope`, giving 10 tool shortcuts plus ⌘K (`@keys(Control + K)`; Slint maps ⌘ to `Control` on macOS) and ⇧⌘D. The ⌘K palette is a scrim plus a card with a focused search field, 6 commands with shortcut hints, ↑/↓ selection, and Esc or a scrim click to close. | done (a stub) |
| wgpu viewport with a rotating, lit cube with depth; orbit on drag | 4× MSAA, Depth32F, a soft hemisphere, key, fill, and rim light rig, anti-aliased feature edges, a fading procedural ground grid with a contact shadow, and a themed gradient background. Drag to orbit (with a grabbing cursor); scroll to zoom. Overlay chips (projection, a hint, live fps) are ordinary Slint elements drawn on top of the texture. | done |

Extra environment variables: `PALETTE=1` opens the palette at start (used for screenshots), and `RESIZE=1` resizes the window on a script (1440×900 ↔ 1100×700 every 2.5 s).

## Viewport mechanism and glue
- **Choice: render into our own `wgpu::Texture` and import it with `slint::Image::try_from(wgpu::Texture)`.**
  - `BackendSelector::new().renderer_name("skia").require_wgpu_30(WGPUConfiguration::Automatic(settings))` makes Slint render through wgpu 30.
  - In `set_rendering_notifier` → `RenderingSetup`, `GraphicsAPI::WGPU30 { device, queue, .. }` gives us **Slint's own** device and queue. Our pipelines are built on them.
  - In `BeforeRendering`, we render the cube into a 4× MSAA target that **resolves straight into an `Rgba8Unorm` texture** (usage `RENDER_ATTACHMENT | TEXTURE_BINDING`), then `queue.submit`.
  - The texture is wrapped as a `slint::Image` **only when the viewport size changes** and set on an `in property <image>` that an `Image { image-fit: fill }` displays.
  - Skia then samples it while compositing the frame. Our submission goes onto the same queue first, so ordering is correct with no fences.
- **Per-frame copy: none.** There's no CPU readback and no blit we add. The only cost is the sample Slint performs when it composites the image, which is the same cost as any UI image. Both `i-slint-renderer-skia` (`import_texture` → a Skia image over the same `MTLTexture`) and femtovg-wgpu (`create_image_from_native_texture`) wrap the texture without copying (checked in the 1.19.1 source).
- **Why not the underlay:** with wgpu, `set_rendering_notifier` only passes `instance`, `device`, and `queue`. It doesn't pass the frame's surface texture or the command encoder, so we can't draw beneath the UI in Slint's frame. The "underlay" pattern from Slint's OpenGL examples doesn't carry over to wgpu, which makes texture import the only practical wgpu path.
- **Glue:** about **45 lines** of Slint-specific code:
  - backend selection (6 lines)
  - the `RenderingSetup` handler (8)
  - the `BeforeRendering` size check, import, render, and redraw request (~22)
  - `.slint` property, `Image`, and `TouchArea` declarations (~10)

  The rest of `src/renderer.rs` (337 lines) and `shader.wgsl` (120 lines) is ordinary wgpu code that any host needs. There's no `unsafe` in the glue. The only `unsafe` is `proc_pidinfo`, used to timestamp process start.
- **Formats:** `Image::try_from` accepts only `Rgba8Unorm` or `Rgba8UnormSrgb`. We use `Rgba8Unorm` and encode sRGB in the shader, which gives correct colors in both screenshots. We didn't test how Skia treats an `…Srgb` texture.
- **Resize:** targets are reallocated inside `BeforeRendering` from the viewport's logical size × `scale_factor()`, in the same frame the UI lays out, so the viewport can't lag the UI. With `RESIZE=1`, STATS shows `viewport=1816x1696` → `1136x1296` → `1816x1696` with 60 fps throughout and no errors. Interactive live resize by dragging the window edge wasn't tested, because no real input was available.
- **Input isolation:** a `TouchArea` over the image gets the pointer grab on press. The self-test shows that a drag starting on the sidebar and ending over the viewport doesn't orbit, and the overlay chips don't take input.
- **Redraw model:** the viewport renders only when Slint renders a frame. While spinning or dragging, it calls `window.request_redraw()` from `BeforeRendering`. With `PAUSE=1`, nothing redraws until input arrives. **Cost:** Skia on a GPU surface has **no partial rendering**. `use_partial_rendering()` is false in the 1.19.1 source, so every viewport frame also redraws the whole UI. The real app could render the viewport on its own thread (`Device` and `Queue` are `Send`) and swap double-buffered textures through the image property, but that path wasn't built.

## Self-test (`SELFTEST=1`)
Synthetic input is **in-process** through `slint::Window::dispatch_event(WindowEvent::…)`: `PointerMoved`, `PointerPressed`, `PointerReleased`, `KeyPressed`, and `KeyReleased`, including `Key::Control` and `Key::Shift` for modifiers. The events go through Slint's normal hit-testing, focus, and `KeyBinding` dispatch, but **skip the AppKit → winit translation**. Target coordinates come from `absolute-position` properties exported by the `.slint` file, not hard-coded numbers. The test starts 400 ms after the first presented frame.

Results from the release build with `--features a11y-probe`, run under both `THEME=light` and `THEME=dark` (exit code 0):
```
  ok orbit: yaw 0.650 -> -0.950, pitch 0.420 -> 0.900
  ok sidebar drag does not leak into the viewport
  ok Cmd+K opened the palette
  ok Escape closed the palette
  ok 10 tool shortcuts switched the active tool
  ok scrub: Width 40.00 mm -> 50.00 mm
  ok a11y tree: 6 buttons + 4 mm spinboxes labelled; AX default action works
SELFTEST PASS
```
- It also passes in the default release build without the probe, and in the debug build, which has wgpu validation on and logged 0 `WGPU_ERROR`s.
- On failure it prints `SELFTEST FAIL: <reason>` and exits 1. Any uncaptured wgpu error makes the exit code non-zero (2).

## Measurements
**Caveat: the CPU was heavily contended.** The iced and GPUI spikes were building and running at the same time, with a load average of **63** during these runs, so treat absolute cold-start and CPU numbers as pessimistic.

| Metric | Result | How |
|---|---|---|
| fps at 1440×900 (viewport 1816×1696 px) | **60.0** steady mean (vsync cap). Frame interval p50 16.67 ms, p95 16.9–17.7 ms. | `RUN_SECS` summary, skipping the first 60 frames. Several runs gave 59.3–60.0. |
| Our wgpu work per frame (UI thread) | p50 0.10–0.14 ms, p95 0.12–0.55 ms | timed around `Renderer::render` (encode plus submit) |
| CPU while animating at 60 fps | ~15 % of one core (0.31 s of CPU time in 2 s) | `ps -o time`. This includes the full Skia UI redraw every frame. |
| **Idle CPU** (`PAUSE=1`, 30 s) | **0.0 %** (0.00 s of CPU time in 30 s), 0 frames | `ps -o time` delta. An earlier run showed 0.57 % because our own fps chip toggled its text every 2 s. That was fixed. |
| **Cold start** (exec → first presented frame with the cube) | **Median 265 ms** over 5 runs (193, 246, 265, 272, 334 ms) after one warm-up run. The first run after a fresh build took 1.3–2.3 s (page cache and Metal shader cache). | `FIRST_PRESENT_MS` = now − kernel process start time (`proc_pidinfo` `pbi_start_tv*`), logged at `AfterRendering` of the first frame whose texture was rendered, which is just before Slint calls `present` |
| **Release binary, stripped** | **18.2 MB** (18,157,456 bytes). With the a11y probe it's 18.19 MB. | `ls -l target/release/slint-mock`. Most of the size is Skia. The femtovg-wgpu renderer should be much smaller but wasn't measured. |
| wgpu validation errors | **0** in every run (debug and release, both themes, resize, self-test) | `InstanceFlags::VALIDATION` plus `device.on_uncaptured_error` |

The task 1.12 protocol (10 cold-start runs, a 30 s idle mean on a quiet machine) should be re-run by the performance-auditor once the other spikes are idle.

## Theming
- A `Theme` global holds about 20 semantic tokens (backgrounds, hairline, three text levels, accent, accent-soft, hover and pressed, field, overlay, scrim, icon). Every component reads tokens, and the wgpu renderer gets the same dark flag (`app.get_dark()`) for the viewport gradient, grid, cube, and edge colors.
- **Following the system works** through the cupertino `Palette`, which tracks the OS appearance live.
- **The override has a gotcha.** Writing `Palette.color-scheme` (so the cupertino widgets follow the override) breaks its binding to the system value, and Slint 1.19 has **no public "system color scheme" getter** (winit's `set_color_scheme` is internal). We write `ColorScheme.unknown` for "System", which makes the cupertino palette fall back to the OS. We derive the system state from `Palette.background == #262626`, the cupertino dark background. That's a hack, though it works.
- Animations are declarative (`animate background { duration: 120ms }`, the sliding segmented thumb).
- There are **no window materials**. Slint has no backdrop blur or vibrancy, and there's no `NSVisualEffectView` integration, so the sidebars are flat tinted panels.

## Accessibility
- Slint's `accessibility` feature connects its accessibility tree to **AccessKit** (`accesskit_winit` 0.34 → the macOS adapter). Each custom component declares `accessible-role`, `accessible-label`, `accessible-description`, and `accessible-value`, plus actions:
  - Tool buttons: `button` with the name and shortcut, and a default action.
  - Numeric fields: `spinbox` with "40.00 millimeters", min, max, and step, plus increment, decrement, and set-value actions.
  - The segmented control: `tab-list` and `tab` with the selected state.
  - Tree rows: `list-item` with the selected state.
- **Verified in-process:** the `a11y-probe` self-test uses `i-slint-backend-testing::ElementHandle`, which reads the same accessible properties that AccessKit exports.
  - 6 toolbar buttons are found by label with role `Button`.
  - The 4 mm fields are found with role `Spinbox`, with values ending in "millimeters".
  - Calling a button's accessibility default action (what VoiceOver's "press" does) switches the tool.
- **Not verified: VoiceOver itself.** This environment has no Accessibility permission, so we couldn't query the AX tree from outside the process, and VoiceOver wasn't turned on, because that would change the user's machine. Task 1.13 should do the manual VoiceOver check: tab through the toolbar, then read and adjust a mm field.
- **Keyboard focus traversal (not tested):** `TextInput`s and cupertino widgets are focusable. The custom toolbar buttons, tree rows, and segmented control aren't, because we didn't wrap them in `FocusScope`s. That's fixable, but each custom control needs it.

## Text rendering
- Skia renders text with grayscale anti-aliasing, and fontique discovers fonts. With no `font-family` set, macOS gives **SF Pro**: the screenshots show correct SF Pro metrics at 11, 13, and 15 pt, and semibold and bold weights render properly.
- Text looks crisp at 2×, and kerning looks native. `letter-spacing` works.
- `⌘`, `⇧`, `×`, `³`, and `Ø` all render with font fallback.
- The 2× crop comparison against AppKit at 11, 13, and 17 pt is left for task 1.13.

## License (Slint 1.19.1: `GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0`)
cadApp is MIT OR Apache-2.0. These are the options and what each would oblige us to do:

| Option | What it obliges cadApp to do |
|---|---|
| **GPL-3.0-only** | Any distributed cadApp binary that links Slint is a combined work under **GPLv3**. Our source files can stay MIT/Apache-2.0, since both are GPLv3-compatible, but the shipped app must come with the complete corresponding source (all of cadApp plus dependencies) under GPLv3 terms, GPLv3 license notices, and no added restrictions. In effect, task 1.19 would have to move the project or app license to GPL-3.0-or-later or declare the binary GPLv3. **No App Store-style restrictions** that conflict with GPLv3 are allowed. |
| **Royalty-free Desktop, Mobile, and Web Applications License 2.0** | Free for desktop apps. Our code stays MIT/Apache. **Attribution required:** either (a) show the `AboutSlint` widget in an About dialog reachable from the top-level menu, or (b) display the "Made with Slint" badge on a public web page, ideally the download page. **Limits:** no embedded systems (not relevant here), no distributing Slint on its own, no app that **exposes Slint's APIs** (the AI agent exposes CAD operations, not Slint APIs, so this is fine but worth noting), and license notices must be kept. Downstream forks redistributing binaries would have to comply too, or choose the GPLv3 option. **This is not an OSI license**, so distributors that require OSI-only licenses (Debian, for example) would use the GPLv3 option. |
| **Slint Software License 3.0 (commercial)** | A paid agreement with SixtyFPS. No copyleft and no attribution beyond what the agreement says. It's unnecessary for a free open-source desktop app. |

**Recommendation if Slint wins:** use the Royalty-free 2.0 option with the AboutSlint widget in the About window, plus the badge on the README and download page. Record the attribution duty and the "no API exposure" clause in ADR 0002 and task 1.19.

## Gotchas
1. **wgpu 30 pin behind an unstable feature.** `unstable-wgpu-30` (and `-29`) "may be removed or changed in future minor releases". cadApp must use exactly the wgpu major that Slint links, and 1.19 offers 29 or 30, **not 31** (the latest). Every Slint upgrade can force a wgpu upgrade or a downgrade lag. 1.19.1 carries two wgpu majors at once behind version-named features (29 and 30), one behind the latest. We didn't check the longer history.
2. **There's no wgpu underlay.** The notifier gives device and queue but not the frame target, so texture import is the only practical wgpu mechanism (see above).
3. `Image::try_from(wgpu::Texture)` accepts only `Rgba8Unorm` or `Rgba8UnormSrgb`, and requires both `TEXTURE_BINDING` and `RENDER_ATTACHMENT`. No float or HDR formats.
4. The default `WGPUSettings::device_required_limits` is **`Limits::downlevel_webgl2_defaults()`**. A real renderer (storage buffers, large textures, picking buffers) must raise it through `WGPUSettings` or supply its own device with `WGPUConfiguration::Manual`.
5. Slint's wgpu dependency doesn't enable `wgsl`, so we add our own `wgpu = { version = "=30.0.2", default-features = false, features = ["wgsl"] }` for feature unification.
6. Skia on GPU surfaces does a **full-window redraw every frame**, so the viewport frame rate drives UI redraw cost (~15 % of a core here). A decoupled render thread with double-buffered textures is the mitigation.
7. Viewport rendering happens in `BeforeRendering` on the UI thread. A heavy 500k-triangle frame adds directly to UI frame time. Measuring this with 471k triangles was **not done** within the time-box.
8. The `Tooltip` element (lowered to a `PopupWindow`) needs `styled-text`, which means `@markdown("…")`, not a plain string.
9. `ElementHandle` (the testing and a11y probe) needs Slint debug info compiled in (`with_debug_info(true)`), so it sits behind a cargo feature.
10. There's no public API for the system color scheme once the palette is overridden (see Theming).
11. **Unified titlebar:** it needs `unstable-winit-030`. With a full-size content view, Slint content covers the titlebar strip, so window dragging by the toolbar would need `WinitWindowAccessor` + `drag_window()` on a background `TouchArea`. That wasn't implemented.
12. The cupertino `ComboBox` has a minimum width that overflows a 148 px column by a few points (visible at the inspector's right edge). Its blue chevron cap looks more iOS than macOS.
13. The `build.rs` style is fixed at compile time (`with_style("cupertino")`). Runtime style switching isn't possible, which is fine for us.
14. `KeyBinding` with plain letters doesn't fire while a `TextInput` has focus, because the input consumes the key first. That's the desired behavior for tool shortcuts.

## Assessment against the rubric (graphics-engineer and ui-designer self-assessment; blind scoring happens in 1.13)
| Criterion (weight) | Assessment |
|---|---|
| Apple look with fast tool access (25) | **Good.** The declarative `.slint` language made a polished, token-driven, animated screen quick to build: unified toolbar, sliding segmented control, tooltips with shortcuts, a hover-state tree, a scrub field, and a palette with a scrim and shadow. Ten tools are visible and one key away. Minuses: no vibrancy or blur materials, a cupertino ComboBox that reads iOS-ish, and the window can't be dragged by the toolbar yet. Estimate **4/5**. |
| Viewport embedding (20) | **Strong.** It shares Slint's device and queue, with zero copies and ~45 lines of glue. Resize happens in the same frame, input is isolated (verified), it holds 60 fps, and validation is clean. UI overlays on the viewport are trivial. Minuses: Rgba8-only import, rendering on the UI thread, a full UI redraw per frame, and the forced wgpu 30 pin. Estimate **4/5**. |
| Text rendering (10) | Skia renders SF Pro, so text looks native at 2×. A crop comparison is pending (1.13). Estimate **4/5**. |
| Accessibility (10) | AccessKit is built in with rich roles, values, and actions, verified in-process. VoiceOver is unverified here, and focus traversal of custom buttons needs work. Estimate **3.5/5** until VoiceOver is checked. |
| Docs, maturity, and ecosystem (10) | A company-backed (SixtyFPS) 1.x line with regular minor releases, good docs (Context7 coverage, docs.rs), a full std-widget set (including tables, date and time pickers, and tooltips), a live-preview and LSP tooling, and testing APIs. The wgpu and winit integrations are explicitly "unstable". Estimate **4/5**. |
| Cold start (8) | A 265 ms median under heavy contention, well under the 1 s gate. Estimate **5/5**. |
| Binary size (5) | **18.2 MB** stripped, mostly Skia. That's heavy compared with a ~50 MB download budget once the kernel is added. Femtovg-wgpu could cut it, with some text-quality trade-off. Estimate **2.5/5**. |
| Idle CPU (5) | 0.0 % when paused, with true on-demand redraw. Estimate **5/5**. |
| wgpu version alignment (5) | **Forced pin to wgpu 30** (not 31) behind an unstable feature that may change in minor releases. Estimate **2/5**. |
| License (2) | GPLv3, or royalty-free with attribution, or commercial. Usable for free OSS with the royalty-free license's attribution duty, but not OSI-pure. Estimate **3/5**. |

**Hard gates:**
- ≥ 60 fps: **pass** (vsync-capped)
- cold start < 1 s: **pass**
- both themes achievable: **pass**
- no unresolvable wgpu conflict: **pass**, but `cad-render` would have to target wgpu 30.x, and the kernel mesh path is wgpu-agnostic

Time spent was about 3.5 h of the 4 h time-box.

## Files
- `spikes/ui/slint/Cargo.toml`, `build.rs`
- `spikes/ui/slint/src/main.rs`: env contract, wgpu glue, stats, and self-test
- `spikes/ui/slint/src/renderer.rs`, `src/shader.wgsl`: the cube renderer
- `spikes/ui/slint/ui/app.slint`, `ui/icons/*.svg`: the mock screen
- Run it with `cd spikes/ui/slint && cargo run --release`. Run the self-test with `SELFTEST=1 cargo run --release --features a11y-probe`.
