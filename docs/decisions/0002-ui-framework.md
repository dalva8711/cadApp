# 0002: UI framework

- **Status:** Accepted (2026-12-14, after the task 1.20 review: [`docs/specs/adr-review.md`](../specs/adr-review.md)). Amended 2026-12-14 (task 2.2, [ADR 0007](0007-ui-layer-structure.md)): GPUI types now live in `cad-ui` and `cad-app`; gpui-component, gpui-base and gpui-kit-assets are `cad-ui` only; the wrapper module is `cad_ui::widgets`.
- **Date:** 2026-12-14
- **Phase:** 1 (task 1.14). Wired into `cad-app` and `cad-render` in tasks 1.21–1.25. The weaknesses below are fixed in Phase 2.
- **Evidence:** [`docs/specs/ui-spike-results.md`](../specs/ui-spike-results.md). Its sections are 1.3 (GPUI viewport), 1.12 (quiet-machine measurements), and **1.14 (weighted scores, gates, and sensitivity)**. Supporting evidence is in [`ui-spike/iced.md`](../specs/ui-spike/iced.md), [`ui-spike/slint.md`](../specs/ui-spike/slint.md), [`ui-spike/gpui.md`](../specs/ui-spike/gpui.md), and [`ui-spike/design-scoring.md`](../specs/ui-spike/design-scoring.md). The spike code is in `spikes/gpui-viewport/` and `spikes/ui/{iced,slint,gpui}/`.

## Context
cadApp's UI must deliver four things:
- **The look the user asked for: Apple-like, but not too minimal.** That means a visible grouped toolbar, an inspector, keyboard shortcuts for every tool, and a ⌘K palette, rather than tools buried in menus.
- **Speed is a core promise.** Cold start under 1 s, 60+ fps in the viewport, idle at about 0 % CPU, and a download under about 50 MB.
- **A wgpu viewport** inside the window, owned by `cad-render` (ADR 0001).
- **Free and open source.** The project stays `MIT OR Apache-2.0` unless a dependency forces otherwise (ADR 0006).

Accessibility (VoiceOver plus full keyboard use) is a 1.0 requirement. Phase 8 also adds a chat panel, and the AI's output must appear as ordinary, inspectable UI.

Spike A built the same 1440×900 mock screen in **iced 0.14**, **Slint 1.19.1**, and **GPUI** (gpui-pre 0.3.16 + gpui-component 0.13.0). That screen has a toolbar with 9–10 tools and a segmented control, a 10-item tree, 4 mm fields with scrub, light, dark, and system themes, shortcuts, a ⌘K palette, and a lit wgpu cube with orbit. Each candidate was scored against the 10-criterion rubric in `phase-1.md`. **All three passed every hard gate**, so the decision rests on the weighted scores.

## Options considered
Totals are out of 100. They come from `ui-spike-results.md` § 1.14.

1. **GPUI + gpui-component, scoring 72.84 (chosen).**
   - **Strengths:**
     - Text is native: CoreText, and it matches AppKit to within 1 px at 11 and 13 pt (5.0).
     - Accessibility is a real AccessKit → `NSAccessibility` tree: named buttons, radio groups, tree rows, and a toolbar role (3.5, the best of the three).
     - It has the fastest cold start, at 124 ms.
     - The viewport goes through `NativeView` + `CAMetalLayer` with **no copy, no blit, and no UI-redraw coupling**.
     - It imposes **no wgpu version** on macOS.
     - It's Apache-2.0.
   - **Weaknesses:**
     - The blind look score is the lowest, at 3.0. The gaps are all styling choices (§ Phase 2).
     - Churn is the worst of the three. `gpui-pre` is an unversioned Zed snapshot, pinned exactly by gpui-component, and both crates release weekly.
     - The viewport layer can lag 1–2 frames during live resize.
     - It's the largest binary, at 21.75 MB.
     - Clean builds are slower, at 104 s.
2. **Slint 1.19.1, scoring 69.23.**
   - **Strengths:** a 1.x line with good docs and tooling, and the richest declared accessibility semantics. It's quick to make polished.
   - **Weaknesses:**
     - wgpu is pinned to **30**, and only behind `unstable-wgpu-30`.
     - Skia redraws **the whole UI every viewport frame** on the UI thread.
     - Text tracking is about 10 % tight compared with SF.
     - No tree role, and custom controls can't take focus.
     - The license is GPLv3, or royalty-free with attribution. The royalty-free option isn't OSI.
3. **iced 0.14, scoring 68.25.**
   - **Strengths:** the best blind look (4.0), the cleanest viewport embedding (an in-frame `shader` widget with no `unsafe`), the smallest binary (9.44 MB), and MIT.
   - **Weaknesses:**
     - **No accessibility at all**: no AccessKit, and VoiceOver sees an empty window. That blocks an accessible 1.0.
     - Text renders about 10 % small.
     - wgpu is pinned to **27**.
     - Every 0.x release breaks the API.
     - We'd build and maintain every macOS widget ourselves.
4. **egui and Tauri.** Both were dropped in the phase plan. egui was the fallback, needed only if two candidates failed a gate (none did). Tauri would add a second rendering stack, which works against the cold-start goal.

**Sensitivity.** GPUI stays the winner when the look weight or the accessibility weight moves by ±5, and even when both move against it at once (look 30, accessibility 5: 72.34 against iced's 71.75). It also survives any single one-point adverse change to the four scores rust-architect assigned. It takes two such changes at once to flip it.

## Decision
**cadApp's UI is built on GPUI, through the `gpui-pre` 0.3.16 + `gpui-component` 0.13.0 stack, pinned exactly.** The viewport is a wgpu **31** `CAMetalLayer` hosted in a GPUI `NativeView`, rendered from a dedicated render thread. GPUI types stay in `cad-ui` and `cad-app` (ADR 0007; originally `cad-app` only). `cad-render` never depends on GPUI (ADR 0001).

### Crates and versions to pin
These were verified on 2026-12-14 with `cargo info` and the crates.io API. They are declared once in `[workspace.dependencies]` and used only by the crates named below.

```toml
# gpui: cad-ui and cad-app; gpui_platform: cad-app; gpui-component, gpui-base, gpui-kit-assets: cad-ui only
# (ADR 0007, amended in task 2.2). gpui-component 0.13.0 requires exactly this gpui-pre snapshot (zed@344bcda).
gpui            = { package = "gpui-pre",          version = "=0.3.16", default-features = false, features = ["font-kit"] }
gpui_platform   = { package = "gpui-pre-platform", version = "=0.3.16", default-features = false, features = ["font-kit", "runtime_shaders"] }
gpui-component  = { version = "=0.13.0" }
gpui-base       = { version = "=0.13.0" }   # Selectable trait
gpui-kit-assets = { version = "=0.13.0" }   # Lucide icons (placeholder; see Phase 2)

# cad-render (and cad-app's macOS glue, for the Metal layer). Committed major: 31.
wgpu = { version = "31.0.1", default-features = false, features = ["std", "metal", "wgsl"] }

# cad-app macOS glue only: NSView + CAMetalLayer creation.
objc2             = "0.6.5"
objc2-app-kit     = "0.3.2"
objc2-quartz-core = "0.3.2"
```

Notes on the pins:
- **Why exact pins (`=`):** `gpui-pre` has no semver contract, and gpui-component pins it exactly itself. Upgrading means moving all five GPUI-stack crates together, in one PR, after the `SELFTEST` and accessibility-tree checks pass (see Consequences).
- **`gpui-component` 1.0.0 is deliberately not adopted.** It was published on 2026-12-14, the day this ADR was written. It switched its default backend to the `gpui` 0.3.0 line (`gpui =0.3.0`). That line has **no macOS AccessKit adapter**: `gpui_platform_apple` 0.3.0 has no `accesskit_macos` dependency, while `gpui-pre-macos` 0.3.16 does. Adopting it today would trade our best accessibility result for a version number. Phase 2 re-evaluates it with the accessibility assertions below as the gate.
- **`runtime_shaders`** avoids depending on Xcode's separately downloaded Metal Toolchain on CI and on contributor machines. It costs some cold start: GPUI compiles its shaders at startup, and was still the fastest at 124 ms. Task 1.26 measures precompiled shaders on a machine that has the toolchain. Release builds switch to them only if they save at least 20 ms.
- **wgpu features:** `std`, `metal`, and `wgsl` for macOS. The Windows and Linux backends are added per target when those ports start.

### The wgpu version `cad-render` commits to: **wgpu 31.x**
- It's the latest release (31.0.1).
- GPUI doesn't pull wgpu on macOS, so the only wgpu in the macOS build is ours (`cargo tree -i wgpu` in the spike shows a single 31.0.1).
- The kernel mesh path (ADR 0003) hands `cad-render` plain CPU vertex and index data, so it can't conflict.
- `cad-render` may move to a newer wgpu major on its own schedule. That's a normal dependency upgrade, and it doesn't need this ADR to change, as long as GPUI still doesn't link wgpu on macOS.
- **Known future conflict:** on Linux and Windows, `gpui-pre-platform` 0.3.16 renders through `gpui-pre-wgpu`, which uses **wgpu 30**. `Cargo.lock` lists 30.0.2 for those targets, but macOS never compiles it. When a port starts, either GPUI will have moved to our major or we align with it then. That decision belongs to the port, not to Phase 2.

### Viewport integration mechanism
This is mechanism **(b)** from 1.3, verified again in 1.11c:
1. `cad-app` creates a layer-hosting `NSView` whose layer is a `CAMetalLayer` (`objc2-app-kit` and `objc2-quartz-core`). It wraps the view in `gpui::NativeView::new` and places it in the center column of the GPUI layout.
2. `cad-render` creates its wgpu surface from that layer with `SurfaceTargetUnsafe::CoreAnimationLayer`. **This is the only `unsafe` in the viewport path.** It lives in one function with a `// SAFETY:` comment: the layer is retained by the `NSView`, which outlives the surface because `cad-app` drops the renderer first.
3. GPUI owns the view's frame. A GPUI `canvas` reports the element's device-pixel bounds, and `cad-app` forwards them to the render thread as a resize message (below).
4. A transparent GPUI `.occlude()` div over the viewport receives all mouse and trackpad input. `cad-app` turns that input into camera and pick commands, so orbit drags never leak into the panels. The self-test verified this: `drag_events 0→15`, and a sidebar drag left the orbit unchanged.
5. GPUI overlays (view cube, chips, tooltips, popovers) are drawn above the native view by GPUI.
6. `NativeView::set_background` is set to the viewport's theme background. During live resize, the 1–2 frame gap shows a matching color instead of a hole.
7. **The fallback** is mechanism (a) from 1.3: an IOSurface NV12 buffer passed to `gpui::surface()`. It's kept only for a `NativeView` regression, because it's lossy (4:2:0 chroma) and needs a conversion pass.

`cad-render`'s public API takes a layer handle and plain messages. It exposes no GPUI type, and `cad-render` keeps no AppKit dependency beyond what wgpu itself needs. The `NSView` code lives in `cad-app`.

### Threading model for rendering
- **Main thread: GPUI.** It handles layout, painting the UI, input, focus, accessibility (AppKit requires the main thread), and the `NativeView` frame. GPUI is asked for a frame **only when the UI changes**. A spinning or orbiting viewport must not cause GPUI frames.
- **Render thread: one per viewport, owned by `cad-render`.** It owns the wgpu `Device`, `Queue`, `Surface`, pipelines, and GPU meshes. It runs a loop that blocks on a command channel (`std::sync::mpsc`; no new dependency) when idle. While a camera animation or drag is active, it renders each frame, using `PresentMode::Fifo` for vsync pacing. Its blocking `get_current_texture()` waits for vsync **here**, not on the UI thread. That fixes the spike's main-thread rendering (1.3, gotcha 4).
- **Messages from the main thread to the render thread:**
  - `Resize { width_px, height_px, scale }`, which triggers a reconfigure before the next frame
  - `Camera(..)`
  - `SetScene(Arc<SceneMeshes>)`
  - `Theme(..)`
  - `Pick { x, y, reply }`
  - `Shutdown`
- **Messages back:** pick results and frame statistics. They're posted to GPUI through its async executor, so the UI updates on the main thread.
- **Geometry work** (kernel rebuilds, tessellation, solver runs) happens on worker threads in `cad-doc`, never on the main or render thread. The finished `Arc` meshes are handed to the render thread, which uploads them.
- **Idle means zero frames:** no input and no animation means no render, which keeps idle CPU near 0 % (measured at 0.0–0.11 %).
- **To verify in Phase 2:**
  - Reconfiguring a `CAMetalLayer`-backed surface off the main thread during live resize must be glitch-free. If it isn't, `Resize` is applied on the main thread, with only acquire, render, and present kept on the render thread.
  - Live-resize lag must be at most 2 frames, filled by the background color.

#### Verification result: live resize and `contentsScale` (task 2.10, 2026-12-14)
Measured by the `SELFTEST` live-resize step: 30 `setFrame` steps up and down (wait for each step to converge), then a 30-step burst at 8 ms, sampled every 2 ms on the main thread against window content size minus the fixed panel offsets, times scale. It compares the layer's `drawableSize`, the renderer's presented size and the layer's `bounds x contentsScale`.
- **Criteria.** The meaningful check is the sampled one after each step settles (below). The render-thread counter is a guard: when nothing is dropped it is close to true by construction. Render-thread guard, at present time: the number of frames presented at a size different from the newest requested size must be 0 over the whole sweep. Secondary, sampled from the main thread: a newly seen frame whose size differs from the layer's pixel size must be 0 once a step has settled, and at most 1 per `setFrame` step (30) during the burst, because a frame in flight at `setFrame` is the documented residual. Each bad sample is printed.
- **`Resize` stays off the main thread; no `presentsWithTransaction`.** The layer bounds update synchronously inside `setFrame` (GPUI redraws in `windowDidResize`), and the drawable follows within 2 frames.
- **Mitigation adopted:**
  1. `ViewportSender::send(Resize)` publishes the newest requested size and a pending-resize counter on the UI thread, ahead of the channel. Just before `present`, the render thread discards a frame that is stale **and** has a `Resize` pending, and renders again (at most 2 drops in a row, then it presents and counts the frame as stale-presented). The decision is a pure function with unit tests. `ViewportSender` assumes a single `Resize` producer.
  2. The render thread publishes the presented size before it increments the frame counter (release/acquire).
  3. N3: the resize reporter, on the main thread during GPUI paint, calls `CAMetalLayer.setContentsScale` whenever the backing scale changes. `Viewport::debug_override_scale` (a no-op unless `SELFTEST=1`) drives the same path; the test then clears the override and checks that the real scale comes back.
- **Results, before the render-thread check (4 runs, sampled counter only):** worst lag 33-36 ms (2.0-2.2 frames), 1 of 4 runs over 2 frames; the sampled stale-size counter was 0 to 13, but part of that was a counter-ordering artefact fixed by item 2.
- **Results, after (7 consecutive runs with the window key):** worst lag 20.1-24.5 ms (1.2-1.5 frames); frames presented at a stale size 0 in all 7; sampled bad frames after settling 0, during the burst 0; final settle after the last step at most 8.4 ms; the scale test went 2.0 -> 1.0 -> 2.0 with drawable and layer size following. The renderer's "dropped and redrawn" count was 0 in all runs: on an idle machine the layer-size change and the `Resize` post happen in the same main-thread paint, before the render thread starts a frame, so the drop path is guarded by unit tests but not exercised by `SELFTEST`.
- **Environment caveat:** if the window is occluded or not key (display asleep, screen locked, or another app focused), GPUI stops redrawing and the sweep fails (see the task 2.9 occlusion finding in ADR 0010). `SELFTEST` re-activates the window for up to 5 s, then fails fast with a clear message. Run local `SELFTEST` under `caffeinate -u`. The first-review failures came from the old, overly strict sampled check, which has since been relaxed; they were not focus-related.
- **Known residual:** a frame handed to the compositor in the microseconds before the layer bounds change can still show for one vsync. Closing that needs `presentsWithTransaction`, which requires presenting on the main thread; not adopted because it would put vsync pacing back on the UI thread. Revisit only if a human sees flicker during a real drag. `SELFTEST` cannot reproduce a real (`inLiveResize`) mouse drag of the window edge.

### Fixing the weaknesses in Phase 2
These items go into the Phase 2 plan (`docs/phase-plans/phase-2.md`) as tasks with acceptance criteria. ui-designer owns `design-system.md`.

**Accessibility.** The score is 3.5 today. The gaps come from `design-scoring.md` § 4.
- Label the inner field node of every `NumberInput` (`accessibility_label` on the field itself, not only the parent group). Give values with units through `aria_value`: "40 millimeters", not "40.00".
- Make every custom control keyboard-reachable with a visible focus ring: toolbar buttons, tree rows, the segmented control, and the inspector rows. Use `tab_index` and `tab_stop`, in a logical order (toolbar → sidebar → viewport → inspector).
- Viewport keyboard control: arrow keys orbit, +/− zoom, and the view-cube faces are buttons with names.
- Make sure the tree uses the outline and tree-item roles with level and expanded state. gpui-pre exposes `aria_level` and `aria_expanded`; the spike already set them on 10 rows.
- **Verification item (the known gap).** No live VoiceOver pass was possible in Phase 1: this environment has no Accessibility permission (`AXIsProcessTrusted()` is false), and turning on VoiceOver would change the user's machine. Phase 2 makes this an **automated accessibility-tree test**. A `cad-app` integration test (macOS CI) launches the app with `SELFTEST`-style in-process harnessing and walks `accessibilityChildren` from the window's content view, which is the same tree VoiceOver queries and needs no AX permission. It **asserts** that:
  - every toolbar button, palette entry, and theme option has a non-empty name
  - every numeric field has its own label and a value that includes its unit
  - tree rows expose level and expanded state
  - the toolbar has the toolbar role
  - Tab traversal, driven by synthetic `NSEvent`s through `-[NSApplication sendEvent:]`, visits the controls in the expected order

  A human live VoiceOver pass is still required before 1.0, and it's a release-phase checklist item. *(How this is run, the logical `debug_a11y_tree_json()` layer plus this `NSAccessibility` walk in SELFTEST, is fixed in [ADR 0010](0010-ui-verification.md).)*

**Text.** The score is 5.0, and the job is to keep it.
- Keep `font-kit` on and use `.SystemUIFont`.
- Define the type scale (11, 12, 13, 15, 17 pt) as tokens, and **don't** add letter-spacing overrides: CoreText already applies SF's tracking.
- Add a golden-image text crop test at 11, 13, and 17 pt in both themes, against the 1.13 reference crops.

**The look.** The score is 3.0. These items come from `design-scoring.md` § 6, "GPUI".
- Group the toolbar with separators, and tint the selected tool with the accent color.
- Use proper CAD glyphs. The spike used generic Lucide icons, for example an upload arrow for Extrude. Commission or choose a permissively licensed set and record its license in `THIRD_PARTY_NOTICES.md`. *(Decided in task 2.5: Lucide (ISC, via gpui-kit-assets) for general icons, plus our own SVG CAD glyphs under the project license; see the ADR 0006 amendment.)*
- Add the ground grid, a contact shadow, and viewport chips (tool, projection, hints).
- Put every inspector row on one 4 pt rhythm. Use monochrome tree icons, with the accent only on selection.
- Make the panels translucent, so that the already-enabled `WindowBackgroundAppearance::Blurred` shows through as sidebar vibrancy.
- Restyle gpui-component's shadcn-flavored defaults through `Theme::update`, using our semantic tokens only (CLAUDE.md).
- Add motion: hover and selection transitions at 150–250 ms, using gpui-component's motion tokens.
- The ui-designer re-scores the result blind against the 1.13 screenshots. The Phase 2 target is at least 4.0.

**WCAG AA tertiary-text contrast token fix. This applies to every framework, so it's not a GPUI issue.** Section headers, units, and hint text measured 1.8–3.1:1 in all three spikes (`design-scoring.md` § 4.1). In `design-system.md`:
- Raise the tertiary text token to **at least 4.5:1** against every surface it sits on, in both themes.
- Use any lower-contrast token only for non-essential decoration.
- Add a unit test that computes the WCAG contrast ratio of every text-on-surface token pair, in both themes, and fails below 4.5:1 (3:1 for text at 18 pt and up, or 14 pt bold and up).

**Churn and size, which aren't rubric fixes but are tracked risks:**
- **Upgrade policy.** Move the five GPUI-stack crates together, at most once per phase unless a fix is needed. Each upgrade PR must pass `SELFTEST`, the accessibility-tree test, and the golden text crops.
- Keep **our own thin wrapper module**, `cad_ui::widgets` in the `cad-ui` crate (ADR 0007; originally `ui::widgets` in `cad-app`), between screens and gpui-component. It is the only module that imports `gpui_component`, and CI checks that `cad-ui` is gpui-component's only dependent. That way an upstream API break touches one module, not every screen.
- **Binary size.** Track the size in `docs/perf-log.md` from task 1.26. GPUI's 21.75 MB plus OCCT's +22.3 MB is about 44 MB uncompressed, against a ~50 MB *download* budget. Check which gpui-component dependencies are actually linked (for example `lsp-types`, `ropey`, `jiff`, `markdown`, `rust-i18n`) and disable any feature we don't need.

## Licenses and obligations of the dependencies this ADR adds
These were verified on 2026-12-14 with `cargo info` and the license files in the crates.io sources. The full GPUI spike dependency tree **passes `cargo deny check licenses`** with the project's `deny.toml` (ADR 0006).

| Component | Version | License | Where | Obligation |
|---|---|---|---|---|
| `gpui-pre`, `gpui-pre-platform`, `gpui-pre-macos`, `gpui-pre-apple` and the other `gpui-pre-*` crates | 0.3.16 | Apache-2.0 | `cad-app` and `cad-ui` (ADR 0007), runtime | Ship the Apache-2.0 license text and keep the copyright notices. The crates ship `LICENSE-APACHE` and no `NOTICE` file. Mark any files we modify, if we ever fork. |
| `gpui-component`, `gpui-base`, `gpui-component-macros` | 0.13.0 | Apache-2.0 | `cad-ui` (ADR 0007), runtime | Same as above. |
| `gpui-kit-assets` | 0.13.0 | Apache-2.0 (crate). The bundled **Lucide** icons are **ISC**, and the Feather-derived ones are **MIT** (`LICENSE-LUCIDE`). | `cad-ui` (ADR 0007), runtime | Keep the ISC and MIT copyright and permission notices in `THIRD_PARTY_NOTICES.md`. |
| `accesskit`, `accesskit_macos` | 0.25.2, 0.27.3 | MIT OR Apache-2.0 | `cad-app`, runtime | Keep the notices. |
| `wgpu` (and `wgpu-core`, `wgpu-hal`, `wgpu-types`, `naga`) | 31.0.1 | MIT OR Apache-2.0 | `cad-render`, runtime | Keep the notices. |
| `objc2`; `objc2-app-kit`, `objc2-quartz-core` | 0.6.5; 0.3.2 | MIT; Zlib OR Apache-2.0 OR MIT | `cad-app` macOS glue | Keep the notices. |
| Transitive: `option-ext` | 0.2.0 | **MPL-2.0** | `cad-app`, runtime (through `dirs-sys`) | File-level copyleft. Tell recipients where the source of the covered file is (crates.io), and publish any changes to it under MPL-2.0. We don't modify it. MPL-2.0 doesn't reach our files. |
| Transitive: `cbindgen` | 0.28.0 | MPL-2.0 | build script of `gpui-pre-apple` only, **not linked** | Nothing for the shipped app. |
| Transitive: `dwrote` | 0.11.5 | MPL-2.0 | Windows only, so not in the macOS build | Same as `option-ext`, when Windows ships. |
| Transitive: `enum-iterator`, `enum-iterator-derive` | 2.3.0, 1.5.0 | 0BSD | `cad-app`, runtime | None. |
| The other transitive crates | — | MIT, Apache-2.0, BSD, ISC, Zlib, Unicode-3.0, and similar permissive licenses | | Keep the notices. |

**None of these forces a change to the project license.** No GPL or AGPL crate appears. Slint's GPLv3 or royalty-free licensing would have added an attribution duty, but it doesn't apply, because Slint isn't chosen.

## Consequences
**Easier:**
- Native-quality text and a real VoiceOver tree from day one.
- A zero-copy viewport whose frame rate is decoupled from the UI, with no wgpu pin from the UI framework.
- Zed's daily production use gives us confidence in GPUI's rendering and input paths.
- gpui-component's Command palette, Dialog, NumberInput, and others shorten Phase 2.

**Harder:**
- We absorb weekly upstream churn in exact-pinned lockstep, behind our own wrapper module.
- The viewport mechanism is macOS-only (`NativeView::new` errors elsewhere in this snapshot), so the Windows and Linux ports need a different viewport host and must reconcile wgpu 30 versus our major.
- One `unsafe` surface-creation boundary to maintain.
- Clean builds are about 2.5× slower than iced's (104 s against 42 s).
- About 22 MB of the download budget goes to the UI stack.

**Committed to:**
- wgpu 31.x in `cad-render`
- the render-thread model above
- the Phase 2 accessibility, text, look, and contrast items above, including the automated accessibility-tree test as the substitute for the live VoiceOver pass until the release phase

### Risks
| Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|
| A gpui-pre or gpui-component upgrade breaks APIs, or drops the macOS AccessKit adapter, as 1.0.0 on the `gpui` 0.3.0 line does today | High | Med | Exact pins. Upgrade the stack together, behind the wrapper module, gated by `SELFTEST`, the accessibility-tree test, and the text crops. Stay on 0.13.0 / 0.3.16 until a newer stack passes. |
| `NativeView` regresses or is removed upstream | Low | High | Fallback (a), the IOSurface NV12 path, is proven in `spikes/gpui-viewport`. It's lossy but works. We could also carry a small patch, since the crates are Apache-2.0. |
| Live-resize lag or off-main-thread `CAMetalLayer` reconfiguration looks bad | Med | Low | Use a matching background color. Apply `Resize` on the main thread if needed. Measure in Phase 2. |
| The binary-size budget is exceeded once the kernel and UI are both linked | Med | Med | Track size in `perf-log.md` from task 1.26, trim gpui-component features, and measure the compressed download (the budget is for the download). |
| Zed changes priorities, or gpui-component (Longbridge) is abandoned | Low | High | Both are Apache-2.0, so we can fork. The wrapper module limits how much of our code depends on them. |
| The Metal Toolchain requirement creeps back in (for example, `runtime_shaders` is removed) | Low | Low | Install the toolchain on CI (`xcodebuild -downloadComponent MetalToolchain`) and record it in `BUILDING.md`. |

### Revisit if
- The Phase 2 blind look re-score stays below 3.5 after the styling items, or the accessibility-tree assertions can't be met without forking GPUI.
- Two consecutive stack upgrades each cost more than 2 days of migration, or no gpui-component release that supports the macOS AccessKit adapter appears for two phases.
- iced ships AccessKit on macOS, or Slint stabilizes its wgpu integration on our wgpu major. Either would remove that candidate's biggest penalty, so re-run the 1.14 table.
- The size budget can't be met in task 1.26 or the release phase.
- The Windows or Linux port starts. The viewport host and wgpu alignment need their own decision then.
