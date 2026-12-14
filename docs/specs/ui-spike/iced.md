# UI spike 1.11a: iced 0.14 mock screen

Spike: `spikes/ui/iced/` (standalone Cargo project). Screenshots: `spikes/ui/screenshots/iced-light.png`, `iced-dark.png`, and `iced-dark-palette.png` (the ⌘K palette open). All were taken from the release build with `spikes/ui/tools/shot.sh`, which captures the app window only.

**Verdict: passes every hard gate it can be tested on.** It holds 60 fps (vsync-capped), cold start is far below 1 s, both themes work and follow the system setting, and it is pinned to wgpu 27. The UI comes out close to Apple-like, but only because everything is hand-styled. **Accessibility is the weak point:** iced 0.14 has no AccessKit and no native accessibility, so VoiceOver gets nothing.

## Versions
| Item | Value |
|---|---|
| iced | 0.14.0 (`iced_widget` 0.14.2, `iced_winit` 0.14.1, `iced_wgpu` 0.14.0, `iced_selector` 0.14.0) |
| Features | `default-features = false`, plus `wgpu`, `crisp`, `web-colors`, `smol` (needed for `time::every`), `svg`, `advanced` (custom widget), `selector` (self-test widget lookup) |
| wgpu | **27.0.1**, the only copy in the tree (`cargo tree -i wgpu`) |
| winit | 0.30.13 |
| Text | cosmic-text 0.15.0, plus `cryoglyph` 0.1.0 (iced's glyphon fork) for GPU glyph atlases |
| Interop for the self-test only | objc2 0.6, objc2-app-kit 0.3, raw-window-handle 0.6 |
| Toolchain and machine | rustc 1.100.1, Apple M4, macOS 27.2, 2× Retina at 60 Hz |
| Release profile | `lto = "thin"`, `codegen-units = 1`, `strip = true` (the same as the workspace) |

## What was built (the mock screen spec)
| Spec item | Implementation | Status |
|---|---|---|
| 1440×900 window | `window::Settings`, with a macOS transparent, full-size-content titlebar so the toolbar merges with it (a unified-toolbar look) | done |
| Toolbar: 8+ tool buttons with icon and tooltip, plus a segmented control | 10 tools (Select V, Sketch S, Line L, Rectangle R, Circle C, Extrude E, Revolve Y, Fillet F, Hole H, Measure M), in groups with separators. Each has an SVG icon tinted by theme and a tooltip showing the name and shortcut. The Model/Sketch/Print segmented control is hand-built from buttons in a track. The toolbar also holds the theme segmented control and a ⌘K search button. | done |
| Left sidebar: 10-item tree | 10 history items with indentation, a disclosure chevron, an icon, and selection, plus a Bodies section | done (a static tree; iced has no tree widget) |
| Right inspector: 4 numeric mm fields, one with scrub | Width, Depth, Height, and Fillet radius as `text_input`s with an "mm" suffix and Enter to commit. Dragging the "Width ↔" label scrubs at 0.1 mm/pt. Below them are Properties (volume and weight, which update live) and a Printability card. | done |
| Light/dark following the system, plus an override | `system::theme()` at boot plus `system::theme_changes()` set the mode; an Auto/Light/Dark segmented control and `THEME=` override it | done |
| Shortcuts for 3+ tools, ⌘K palette | Single-letter shortcuts for all 10 tools. ⌘K toggles a palette with a filter field (focused on open), 7 commands with shortcut hints, Enter to run the first match, and Escape or a scrim click to close. | done |
| wgpu viewport with a rotating, lit cube with depth; orbit on drag | `shader` widget. 4× MSAA, Depth32F, a soft hemisphere, key, and fill light rig, 1 px edge lines, a fading ground grid, and a themed gradient background. Drag to orbit, with a grab cursor. Overlay chips use `stack!`. | done |

## Viewport mechanism and glue
- **Mechanism:** `iced::widget::shader` with a `shader::Program` (UI side: input handling and producing a primitive) and a `shader::Primitive` + `shader::Pipeline` (GPU side). iced hands us its own `wgpu::Device`, `Queue`, and `CommandEncoder`, plus the **frame's `TextureView`**. Rendering happens inside iced's frame, in the same submission, with **no copy to the CPU and no texture sharing across APIs**.
- `Primitive::draw(&mut RenderPass)` would render into iced's own pass, but that pass has **no depth attachment and no MSAA**. For depth plus MSAA we use `Primitive::render(encoder, target, clip_bounds)` instead. Pass 1 renders to our own 4× MSAA color and depth targets, sized to the widget's physical bounds, and resolves them. Pass 2 is a fullscreen-triangle blit into iced's frame, with the viewport set to the widget bounds and the scissor set to `clip_bounds`. That is **one extra GPU blit per frame** and no CPU work. Without MSAA you could render straight into `target` with your own depth texture and skip the blit.
- **Lines of code:** `src/cube.rs` is 652 lines after rustfmt, but most of that is ordinary wgpu (pipelines, mesh, WGSL) that any host needs. The iced-specific glue is about **200 lines**: the `Program` impl (~60, including orbit input), the `Primitive` impl (prepare and render, ~100), and the MSAA target and blit plumbing (~40). There is no `unsafe` and no platform code.
- The surface format comes from `Pipeline::new(.., format)`. With `web-colors` iced may pick a non-sRGB surface, so the shader encodes gamma itself when `!format.is_srgb()`.
- **Resize:** targets are reallocated in `prepare` when the widget's physical size changes. It's the same frame and the same encoder, so the viewport can't lag the UI (unlike GPUI's `NativeView`, which lags 1–2 frames). Interactive live resize was **not** scripted, because winit has no resize injection we could use. The code path is the per-frame size check.
- **Input isolation:** the `Program` captures the press, the drags, and the release (`Action::capture()`), so orbit drags don't leak into other widgets. The overlay chips sit above the shader in a `stack!` and don't take input.
- **Redraw model:** continuous redraw only while spinning (the `window::frames()` subscription). With `PAUSE=1` that subscription is dropped and iced redraws only on events.

## Self-test (`SELFTEST=1`)
Synthetic input is **in-process**: `NSEvent`s (mouse down, dragged, up, key down/up, and flagsChanged for ⌘) are built for our own window number and queued with `-[NSApplication postEvent:atStart:]`. That puts them on the same AppKit → winit → iced path that real input takes. The `NSView` pointer comes from `window::run(id, |w| w.window_handle())`. Target rectangles come from iced's own widget query, `widget::selector::find(id("viewport" | "scrub-0" | "tool-Revolve"))`, so the test doesn't depend on hard-coded layout coordinates.

Result in both the debug and release builds (exit code 0):
```
SELFTEST PASS (orbit dyaw=1.92rad; cmd+K palette; key e->Extrude; key l->Line; key f->Fillet; key m->Measure; key v->Select; scrub Width 40.00->46.00; toolbar click->Revolve)
```
Besides the required checks, it also confirms that Escape closes the palette and that a **click on a toolbar button** reaches iced despite the titlebar hack described under gotchas.

## Measurements (release build, **heavily contended CPU**: load average ~31 while Slint and GPUI agents were building)
| Metric | Value |
|---|---|
| fps, 1440×900 at 2× (viewport about 902×820 pt, which is about 1804×1640 px, with 4× MSAA) | **59.8 mean** over 12 s. Frame interval p50 16.66 ms, p95 17.12 ms (vsync-capped at 60 Hz). |
| `FIRST_PRESENT_MS`, 5 runs after a warm-up | 578, 199, 281, 836, 214 → **median 281 ms** |
| `FIRST_PRESENT_MS`, 10 runs (the 5 above plus 5 more) | 178, 181, 192, 199, 214, 269, 281, 312, 578, 836 → **median 241 ms** (best 165 ms in the warm-up run). The spread is contention noise; 1.12 should re-measure on an idle machine. |
| Stripped binary | **9.44 MB** (9,442,976 bytes; arm64; includes resvg for SVG and the objc2 self-test code) |
| Idle CPU (`PAUSE=1`, 20 × 1 s `ps` samples) | **0.27 %** mean, which confirms on-demand redraw |
| RSS when idle | 83 MB |
| wgpu validation | No errors. Debug builds run wgpu with validation, and uncaptured errors panic by default; none happened. |

`FIRST_PRESENT_MS` is stamped in `Primitive::render` for the first frame that contains the cube. iced submits and presents that same encoder immediately afterwards, in the same call stack (`iced_wgpu` `present`), so the stamp comes a fraction of a millisecond before the actual present.

## Theming
- iced's `Theme` is a palette with six colors plus an auto-derived "extended" palette. Built-in widget styles come from that, and they **do not look like macOS**: flat, heavy accent fills. To get the Apple look, **every widget has a style closure**, `.style(|theme, status| …)`, reading our own token struct (`Pal::light()` / `Pal::dark()`). That works fine and is fully typed, but the design system has to be built ourselves: segmented controls, sidebar rows, cards, tooltips, and the palette.
- The system theme is available as `iced::system::theme()` (a one-shot task) and `system::theme_changes()` (a subscription). If `Application::theme` returns `None`, iced follows the system theme. Switching is instant, because the whole view is re-evaluated.
- **No native materials.** There's no vibrancy or `NSVisualEffectView` blur behind the sidebar. `window::Settings::blur` exists, but it needs a transparent window and blurs the whole window. Shadows and rounded corners are available on containers and buttons.
- Motion: iced 0.14 has `animation` helpers in core, but nothing was animated in this time-box. Hover and pressed states change instantly.

## Text rendering
- cosmic-text (shaping with rustybuzz, plus swash rasterization) feeds a GPU glyph atlas (cryoglyph). The text is grayscale-antialiased with **no subpixel AA and no hinting**, which matches modern macOS (it dropped subpixel AA in 10.14).
- **The SF system font works** through `Font::with_name("System Font")`, the family name of `/System/Library/Fonts/SFNS.ttf` (found in the name table, not documented anywhere). It's a variable font, and `Weight::Medium` and `Weight::Semibold` render visibly heavier in the screenshots, so the wght axis is honored. Optical sizing (SF Text vs SF Display at 20 pt and up) and Apple's tracking tables are **not** applied the way AppKit applies them, so large text runs slightly loose. The 2× side-by-side crops with AppKit are for the ui-designer in 1.12.
- Symbol glyphs (⌘, ⇧, ↔, ³, ×) render through font fallback. **SF Symbols are not usable**, so icons are hand-drawn SVGs tinted through `svg::Style::color`.

## Accessibility (checked in the source)
- **iced 0.14 has no accessibility support.** Searching every `iced*` 0.14 crate in the registry finds no `accesskit` match, `cargo tree | grep accesskit` is empty, and winit 0.30 is built without an AccessKit adapter. VoiceOver sees an empty window: **toolbar buttons and numeric fields are not announced.** Whatever upstream AccessKit work exists, none of it has shipped in 0.14.
- **Keyboard focus:** only `text_input` and `text_editor` implement `operation::Focusable`. Buttons, the tree, and segmented controls can't take focus. Tab doesn't traverse anything by default; the app has to bind Tab to `widget::operation::focus_next()` itself, which this spike didn't do. Focus rings are hand-styled (the field border turns the accent color).
- IME goes through winit (`interpretKeyEvents`), so text input with IME works.

## Gotchas and pain points
1. **The press cursor is resolved per event batch.** In `shader::Program::update`, the `cursor` argument for `ButtonPressed` was the position *after* the whole batch, here the end of the drag, so the first orbit delta cancelled out the rest. Fix: track the position from `CursorMoved` events in widget state. Humans rarely batch a press and a long drag together, but fast trackpad flicks at low frame rates can, so the real viewport must do this.
2. **Mouse-area plus subscription scrubbing misses events.** The drag subscription only exists after the press message has been through `update`, so moves in the same batch are lost. The fix was a 130-line custom `Widget` (`src/scrub.rs`) that captures the drag itself. Custom widgets need the `advanced` feature and 8 trait methods, with tree/state plumbing.
3. **Depth and MSAA mean using `render`, not `draw`.** You need your own targets plus a blit into iced's frame. It's simple, but it isn't documented; I learned it by reading `iced_wgpu/src/lib.rs`.
4. **No unified toolbar.** winit only offers a transparent 28 pt titlebar, so the traffic lights sat above our 52 pt toolbar's centerline. The fix is AppKit surgery: resize `NSTitlebarContainerView` and move the buttons (`selftest::center_traffic_lights`), re-applied on every resize event. The self-test confirmed toolbar clicks still reach iced. It's a hack that could break on any macOS update.
5. `time::every` needs an executor feature (`smol` or `tokio`). The default `thread-pool` backend doesn't provide it.
6. `Program` for the shader can't see the app theme, so theme colors have to be passed in as fields when the view is rebuilt.
7. The default `iced` features pull in `tiny-skia`, x11, and wayland. Turning defaults off on macOS keeps the binary smaller, but it's easy to miss.
8. The whole view is rebuilt on every message. That's fine at this size, and at 60 fps spinning it costs nothing measurable. A large feature tree would need `lazy`.

## Assessment against the rubric
| Criterion (weight) | Assessment |
|---|---|
| Apple look with fast tool access (25) | **Good, but entirely hand-made.** The screenshots read as a calm macOS app: SF text, hairline borders, a single accent, segmented controls, a unified toolbar, and a ⌘K palette. Every tool is one click or one key away. It's missing vibrancy and materials, native-feeling animations, and real SF Symbols, and the stock widgets look nothing like macOS, so the whole design system would have to be built and maintained in-house. |
| Viewport embedding (20) | **Excellent.** It's a first-class `shader` widget on the same device and in the same frame, with zero CPU copies and one GPU blit (because of MSAA). It's about 200 lines of glue with no `unsafe`, holds 60 fps, can't lag on resize, and captures input properly. It's the cleanest embedding of the candidates mechanically, apart from the press-position gotcha. |
| Text rendering quality (10) | **Decent.** SF with real weights and grayscale AA, but no optical sizes or tracking tables, so it's close to AppKit without matching it. The ui-designer still needs to score the crops. |
| Accessibility (10) | **Poor.** No AccessKit or native accessibility in 0.14, VoiceOver gets nothing, and only text inputs can take focus. It would block an accessible 1.0 unless upstream ships AccessKit or we fork. |
| Docs, maturity, ecosystem (10) | **Medium.** An active project (System76 COSMIC depends on it) with frequent releases, but every 0.x minor has breaking API changes (0.12 → 0.13 → 0.14 each reshaped core APIs). The docs.rs reference is decent, the guides are thin, and the real documentation is the examples and the source. There's no tree view, menu bar, or native-style controls. The bus factor rests mostly on one maintainer. |
| Cold start (8) | **Excellent.** Median 241 ms over 10 runs (281 ms over the first 5) under heavy contention, about 4× under the 1 s gate. |
| Release binary size (5) | **Good.** 9.4 MB stripped with SVG support. |
| Idle CPU (5) | **Excellent.** 0.27 % with the cube paused; it redraws on demand. |
| wgpu alignment (5) | **Fair.** It forces wgpu **27**, four majors behind 31. iced bumps wgpu roughly once per iced release (a few months apart), so `cad-render` would trail upstream wgpu. The kernel mesh path is pure CPU data, so it doesn't conflict. |
| License (2) | **Excellent.** MIT; no obligations beyond attribution. |

**Overall:** strongest on embedding, performance, and footprint, and it can reach the Apple look with effort. The deciding risk is accessibility: there is none in 0.14. The ongoing cost is that we'd be building the macOS widget set ourselves.

## Running it
```sh
cd spikes/ui/iced
cargo run --release                               # follows the system theme
THEME=dark RUN_SECS=10 cargo run --release        # fps log every 2 s, then a SUMMARY line
PAUSE=1 cargo run --release                       # cube paused, for idle-CPU measurement
SELFTEST=1 cargo run --release                    # synthetic input; prints SELFTEST PASS/FAIL and exits 0 or 1
SHOW_PALETTE=1 cargo run --release                # opens with the ⌘K palette visible (screenshots)
TRACE_EVENTS=1 ...                                # prints every iced input event to stderr
```
