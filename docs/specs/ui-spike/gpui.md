# UI spike 1.11c: GPUI + gpui-component mock screen

Spike: `spikes/ui/gpui/` (standalone Cargo project). Screenshots: `spikes/ui/screenshots/gpui-light.png` and `gpui-dark.png`. Date: 2026-12-13.

**Summary.** Every part of the mock screen works. `SELFTEST` passes in both debug and release builds. The 1.3 drag gap is closed: real `NSEvent` drags over the native viewport orbit the cube and don't leak into the panels. The viewport runs at 60 fps (display-capped), including with 471k triangles. Median cold start is 229 ms. Idle CPU is 0.0%. The stripped binary is 21.7 MB. VoiceOver sees a real AccessKit tree.

**Important deviation.** The spike uses **`gpui-pre` 0.3.16**, not `gpui` 0.3.0, because gpui-component 0.13.0 cannot be used with `gpui` 0.3.0. See Versions below.

## Versions
| Item | Value |
|---|---|
| GPUI | **`gpui-pre` 0.3.16**, a crates.io snapshot of Zed at `zed@344bcda`. It's imported as `gpui` with `package = "gpui-pre"`. |
| Platform | `gpui-pre-platform` 0.3.16 (`default-features = false`, features `font-kit` and `runtime_shaders`), which pulls `gpui-pre-macos` and `gpui-pre-apple` |
| Components | `gpui-component` 0.13.0, `gpui-base` 0.13.0 (needed for the `Selectable` trait), `gpui-kit-assets` 0.13.0 (Lucide icons) |
| Accessibility | `accesskit` 0.25.2 and `accesskit_macos` 0.27.3, pulled in by gpui-pre on macOS |
| wgpu | 31.0.1 (Metal) for our viewport. `cargo tree -i wgpu` on macOS shows only 31.0.1. See wgpu alignment below. |
| Toolchain and machine | rustc 1.100.1, Apple M4, 60 Hz Liquid Retina, macOS 27.2.1 |

**Why gpui-pre instead of gpui 0.3.0.** `gpui-component` 0.13.0 declares `gpui = { package = "gpui-pre", version = "=0.3.16" }` (exact pin), plus `gpui_macros = gpui-pre-macros =0.3.16`. gpui-pre is a separate crate from `gpui` 0.3.0, so their `App`, `Window`, `Element`, and other types don't unify. gpui-component therefore **cannot** be used with gpui 0.3.0: you get either plain gpui 0.3.0 or the gpui-pre stack. I chose the gpui-pre stack for three reasons:
- "GPUI + gpui-component" is the candidate being scored.
- gpui-pre is newer than 0.3.0 and carries the same `NativeView` API (`gpui-pre/src/window/native_view.rs`) that 1.3 validated.
- On macOS it adds **AccessKit**, which gpui 0.3.0 doesn't have and which matters for the accessibility criterion.

The 1.3 viewport code ported with no API changes. If ADR 0002 picks GPUI, the real dependency choice is the gpui-pre plus gpui-component stack, pinned exactly.

## What was built (1440×900)
- **Unified toolbar** (52 pt, transparent titlebar, inset traffic lights):
  - document title and "Edited" subtitle
  - **9 tool buttons**: gpui-component `Button`, ghost variant, Lucide icon, `selected` state, and `tooltip_with_action`, so the tooltip shows the name and the bound key
  - an Apple-style **segmented control** (Model / Sketch / Print), hand-built
  - a **Search ⌘K** pill
  - a 3-way **appearance override** (Match system / Light / Dark)
- **Left sidebar**: a 10-item tree (Bracket v3 › Origin, Sketches › 2 sketches, Bodies › Body 1, Features › Extrude 1, Fillet 1) with disclosure chevrons that work, an accent selection row, and hover.
- **Right inspector**:
  - feature header
  - **4 `NumberInput` fields with an `mm` suffix** (Width, Depth, Height, Fillet radius); **every label drags to scrub** (0.1 mm per pt, ↔ cursor)
  - a live Specifications block (bounding box, volume, PLA weight, printability)
- **Shortcuts**: V Select, S Sketch, E Extrude, R Revolve, F Fillet, C Chamfer, L Shell, H Hole, M Measure. They're bound with the context `"Workspace && !Input"`, so typing in a field doesn't switch tools. **⌘K** opens gpui-component's real `Command` palette in a `Dialog`: fuzzy search over the tools, with actions that dispatch.
- **Center**: the wgpu viewport with a rotating, lit, depth-tested cube. It has 4× MSAA, anti-aliased edge lines, a theme-matched gradient background, a GPUI "Perspective" badge composited over it, and a drag to orbit.
- **Themes** follow the system through `observe_window_appearance`. `THEME=light|dark` forces one, and the toolbar control overrides it. gpui-component's theme is retuned toward macOS through `Theme::update`: `.SystemUIFont` at 13 pt, system blue accent, separator colors, and radii.

Code size: `main.rs` 921 lines (UI), `viewport.rs` 338, `renderer.rs` 365, `selftest.rs` 371.

## Viewport mechanism and glue
This is mechanism **(b) from 1.3, unchanged**:
1. A layer-hosting `NSView` with a `CAMetalLayer` is passed to `gpui::NativeView::new`.
2. wgpu creates its surface with `SurfaceTargetUnsafe::CoreAnimationLayer`.
3. The surface is reconfigured to the element's device-pixel bounds, which a `canvas` captures.
4. A `.occlude()` GPUI div over the view takes the mouse.

There are zero copies and no readback, and wgpu presents its own drawable.

Glue is about **100 lines** in `viewport.rs`: about 25 for view, layer, and surface creation; about 35 for configure and present; and about 40 for the input overlay and bounds capture. GPU init, stats, and the renderer aren't counted.

Redraw is on demand. The viewport entity calls `window.request_animation_frame()` only while the cube spins or a drag is active. With `PAUSE=1` it draws only when something changes, which is where the 0.0% idle CPU comes from.

## Self-test (SELFTEST=1), including the 1.3 drag verification
**Method.** The test creates real `NSEvent`s in-process (`+[NSEvent mouseEventWithType:…]` and `keyEventWithType:…`) and delivers them with **`-[NSApplication sendEvent:]`**, the same entry point the run loop uses for hardware events. That means AppKit hit-testing and first-responder routing run for real, including against the native `NSView`. No Accessibility permission is needed, unlike CGEvent posting to the HID tap. If the window isn't key, the code falls back to `-[NSWindow sendEvent:]`; it was key in every run. Events are sent from a GPUI async task *between* updates, which avoids re-entering GPUI's `App` borrow.

Release-build output:
```
selftest: drag via NSApp.sendEvent: yaw 0.000->1.200 pitch 0.000->0.360 drag_events 0->15
selftest: sidebar drag did not orbit (yaw unchanged)
selftest: cmd-k via NSApp.sendEvent: dialog_open=true palette_opens=1
selftest: escape closed palette = true
selftest: all 9 tool shortcuts switched the active tool
selftest: scrub 'Width' 40.00 -> 50.00 (field shows "50.00")
SELFTEST PASS        (exit 0; also passes on the debug build)
```
- **1.3 drag gap: CLOSED.** A press and 15 drags over the native viewport reached the `.occlude()` overlay's handlers, and the cube orbited. **The hosting `NSView` doesn't swallow mouse events.** gpui-pre's container routes them by GPUI hit-testing, as its docs describe.
- **No leak.** A drag across the sidebar left the orbit unchanged. The reverse direction also holds: the overlay `occlude`s, so the panels never see viewport drags.
- The self-test exits non-zero with `SELFTEST FAIL: <reason>` if any check fails.

## Performance
CPU was heavily contended: the iced and Slint spikes were building and running at the same time, and the load average was 23 to 44 during the measurements. Treat the CPU numbers as upper bounds. Task 1.12 should re-measure on a quiet machine.

| Metric | Result |
|---|---|
| fps, 1 cube, 1440×900 (viewport 920×849 pt = 1840×1698 px) | **60.0** (p50 16.67 ms, p95 16.71, p99 16.73, max 17.13 over 10 s). This is capped by the 60 Hz display (Fifo). |
| fps, `CUBES=34` (471,648 triangles) | **60.0** (p50 16.67, p95 16.70, p99 16.72) |
| fps during the self-test (drags, palette, theme) | 59.5 mean, p95 18.5 ms, max 57 ms. The max is one hitch while the palette dialog first opened. |
| Cold start, `FIRST_PRESENT_MS` (from the kernel process start time via `proc_pidinfo`, so dyld is included) | **median 228.8 ms** over 5 runs after 1 warm-up (203, 244, 231, 229, 220). This *includes* `runtime_shaders`, which compiles GPUI's Metal shaders from source at startup. Even so, it's far under the 1 s gate. Precompiled shaders need Xcode's Metal Toolchain and weren't measured. |
| Idle CPU, `PAUSE=1`, focused | **0.0%** mean over 19 s (`top` samples at 1 s) |
| CPU while spinning at 60 fps | about 14% (contended machine) |
| Release binary (stripped, thin LTO, cgu=1; same profile as the workspace) | **21.7 MB** (21,746,112 bytes) |
| Release build time | 4 min 0 s clean on a contended machine (640 s CPU). The dependency tree is heavy: gpui-component pulls in lsp-types, ropey, jiff, markdown, rust-i18n, and others, even with tree-sitter off. |
| wgpu validation errors | none (`InstanceFlags::VALIDATION` on, with an uncaptured-error handler) |

`FIRST_PRESENT_MS` is logged right after `queue.present()` of the first frame. That's the moment the frame is queued to Core Animation, not a `presentedHandler` timestamp, so true on-glass time is up to one vsync later.

## Theming
- gpui-component ships light and dark `ThemeConfig`s. `Theme::change(mode)` swaps them, and `Theme::update` lets you override any token (fonts, colors, radii) and refreshes every window.
- System following comes from `cx.observe_window_appearance` plus `window.appearance()`. The override is just app state.
- The native viewport's clear and gradient colors and `NativeView::set_background` are switched in the same call. GPUI elements composited over the viewport, such as the badge, theme correctly.
- Both screenshots look right: all text is legible, selection and accent read clearly, and nothing is left in the wrong theme.
- Caveat: `WindowBackgroundAppearance::Blurred` is set, but with mostly opaque panels the vibrancy barely shows. Real sidebar translucency would need more transparent panel colors, and was left as a tuning item.

## Accessibility (verified, not assumed)
gpui-pre integrates **AccessKit with the native macOS adapter (`accesskit_macos`)**. Elements with an `id` plus a `role` become `NSAccessibility` nodes. The elements expose `.role()`, `.aria_label()`, `.aria_selected()`, `.aria_expanded()`, `.aria_level()`, `.aria_keyshortcuts()`, and `.aria_value()`. gpui-component components set roles and labels themselves (`Button::accessibility_label`, `NumberInput::accessibility_label`).

The self-test walks `accessibilityChildren` from the window's content view, which is the same tree VoiceOver queries:
```
A11Y nodes=52 buttons=21 labeled_buttons=21 text_fields=4 radio_buttons=3 tree_rows=10 toolbars=1
labeled buttons: Select, Sketch, Extrude, Revolve, Fillet, Chamfer, Shell, Hole, Measure, Command palette,
                 Match system, Light, Dark, and Decrement/Increment ×4
text fields: value "40.00"/"30.00"/"20.00"/"3.00", with the name ("Width", …) on the parent group (AXTitle)
```
- **What works.** Toolbar buttons are named; button names come through `AXTitle`. The 3 segmented options are radio buttons. All 10 tree items are exposed, and the toolbar is a toolbar. The numeric fields expose their values.
- **Gap.** The NumberInput's text field node itself has no `AXLabel`. Its name sits on the enclosing group, so VoiceOver likely reads "Width, group" and then "40.00, text field". That's fixable by labelling the inner field.
- **Not verified.** I didn't run a live VoiceOver session, and full Tab focus traversal is unverified. GPUI has `tab_stop`/`tab_index`, and gpui-component buttons take `tab_index`, but the custom tree rows and segmented control aren't focusable yet. Both are for 1.13.

Compared with gpui 0.3.0, which had no accessibility, this is a large step up.

## Text rendering
- Text is shaped and rasterized with **CoreText through font-kit** (the `font-kit` feature is required) into GPUI's own glyph atlas, then drawn by GPUI's Metal renderer.
- `.SystemUIFont` resolves to SF Pro, with the correct optical sizes at 11, 12, and 13 pt in the screenshots.
- Weights (Regular, Medium, Semibold), kerning, and the `⌘`, `×`, and `³` glyphs render correctly.
- Antialiasing is grayscale, which matches current macOS. GPUI exposes `TextRenderingMode::{PlatformDefault, Subpixel, Grayscale}`.
- At 2× it looks close to native AppKit. The formal 2× crop comparison at 11, 13, and 17 pt is task 1.13.

## Gotchas
1. **gpui-component pins `gpui-pre =0.3.16` exactly.** It's incompatible with `gpui` 0.3.0, and every gpui-component release will move this pin. Upgrades are lockstep, and gpui-pre is a moving Zed snapshot (`zed@<sha>`), not a semver-stable API.
2. You need `gpui-pre-platform` with `default-features = false` and `["font-kit", "runtime_shaders"]`. Without `font-kit`, glyphs don't render. Without `runtime_shaders`, the build needs Xcode's separately downloaded Metal Toolchain (as in 1.3).
3. gpui-kit-assets embeds only 101 "component" icons. App icons have to be selected with `icon_assets!(ExtraIcons, [...])` and chained in a custom `AssetSource`; otherwise they render blank.
4. `Selectable` (`.selected()`) lives in `gpui-base`, which you have to depend on directly.
5. Single-letter tool shortcuts need the context `"Workspace && !Input"`. Plain `"Workspace"` would steal letters from text fields, because GPUI evaluates bindings across the whole context stack.
6. The workspace view must hold focus (`track_focus` plus `focus`) for its key bindings to dispatch, because `Root` wraps it. After the palette closes, gpui-component restores focus.
7. Synthetic `NSEvent`s must be delivered outside a GPUI update (from an async task between updates). Calling `sendEvent:` inside a listener would re-borrow `App` and panic.
8. From 1.3, still true: the viewport renders on the main thread inside `render()`, the native view can lag a resize by 1 to 2 frames (hidden by `set_background`), and it's macOS-only.
9. NumberInput shows −/+ steppers by default (`.stepper(false)` hides them). gpui-component's default look is shadcn-like, so getting Apple-like results means retuning the theme and hand-building a few pieces: the segmented control, the tree, and the toolbar layout.
10. Screenshots of a non-key window show grey traffic lights. That's AppKit's inactive state, not a bug.

## Assessment against the rubric
| Criterion (weight) | Assessment |
|---|---|
| Apple look with fast tool access (25) | **Strong.** The unified toolbar, SF type, system colors, accent tree selection, and segmented control read as native macOS in both themes (see screenshots). Every tool is one click away and one key away, and tooltips show the shortcut. Weaker points: vibrancy is barely visible, and motion wasn't explored (gpui-component has motion tokens and dialog transitions). It took hand-tuning; the default look is shadcn-like. |
| Viewport embedding (20) | **Excellent.** Zero-copy `NativeView` + `CAMetalLayer` with about 100 lines of glue. 60 fps at 1 cube and at 471k triangles, with p95 16.7 ms. Resize is correct (1.3). Drag input is now verified end to end through AppKit, with no leak into the UI. Costs: rendering is on the main thread and macOS-only, and the native layer can trail a resize by 1 to 2 frames. |
| Text rendering (10) | **Very good.** CoreText-shaped, real SF with correct weights and kerning, grayscale AA like native. Awaiting the 1.13 crop comparison. |
| Accessibility (10) | **Good, and real.** AccessKit plus the native macOS adapter. Named buttons, radios, tree items, toolbar, and field values are all visible in the AX tree. Gaps: the inner field labels, and keyboard focus traversal for custom widgets is untested. A live VoiceOver pass is still needed (1.13). |
| Docs, maturity, ecosystem (10) | **Mixed.** Zed backs GPUI and ships it daily in production, and gpui-component (Longbridge) has 60+ components and a docs site. Context7 coverage is good. But it's pre-1.0 and the crates.io story is split (gpui 0.3.0 vs. gpui-pre snapshots). gpui-component pins an exact snapshot, and breaking changes are frequent. The bus factor is Zed's priorities. |
| Cold start (8) | **Excellent.** 229 ms median, including `runtime_shaders` compilation. |
| Binary size (5) | **OK.** 21.7 MB stripped. That's sizeable for a mock screen, and gpui-component's dependency tree is most of it, but it's well under the ~50 MB download target. |
| Idle CPU (5) | **Excellent.** 0.0%; it truly redraws on demand. |
| wgpu alignment (5) | **Best of the field on macOS.** GPUI renders with Metal directly and imposes no wgpu version, so we keep wgpu 31. Caveat: `gpui-pre-platform` uses wgpu **30** for its Linux, Windows, and web renderer (`gpui-pre-wgpu`). If cadApp later targets those, GPUI's renderer and ours could pull two wgpu versions, unless they're aligned then. |
| License (2) | Apache-2.0 for gpui-pre and gpui-component. Lucide icons are ISC/MIT. The obligation is attribution only. |

**Hard gates:** ≥ 60 fps: pass. Cold start under 1 s: pass (229 ms). Both themes: pass. No unresolvable wgpu conflict: pass on macOS, with the Linux and Windows note above.

**Biggest risk:** API churn and the exact-pin coupling between gpui-component and a Zed snapshot.

**Biggest strengths:** the best viewport embedding of the field (zero-copy, version-free), near-native text, real AccessKit accessibility, 0% idle CPU, and a fast cold start.
