# 0010: UI verification

- **Status:** Accepted (2026-12-14). Tasks 2.8 and 2.9 add their measured findings to the "Spike findings" section below.
- **Date:** 2026-12-14
- **Phase:** 2 (task 2.5, with test-engineer)
- **Inputs:** [phase-2-arch-input.md](../phase-plans/phase-2-arch-input.md) §3, [phase-2-ui-input.md](../phase-plans/phase-2-ui-input.md) (verification), [phase-2.md](../phase-plans/phase-2.md) exit check and tasks 2.8, 2.9, 2.15, 2.37, 2.38; [ADR 0002](0002-ui-framework.md) (accessibility-tree test, text crops, upgrade gate); [ADR 0007](0007-ui-layer-structure.md); `docs/perf-log.md` (Phase 1 cold-start baseline: median 115.5 ms)
- **Verified against the pinned sources** (`gpui-pre` 0.3.16, `gpui-pre-platform` 0.3.16, `accesskit_macos` 0.27.3 in `~/.cargo/registry`) and the last green CI run (49359100555). Details in "Verified facts" below.

## Context
The user has asked that nothing be verified by hand: every UI claim (the look in both themes, accessibility, theme switching, cold start) must be checked by an automated test. Phase 2 is the first phase with real UI, and every later UI task will be held to the same contract, so the contract has to be fixed now:
- how screenshots are captured and compared, and which machine's output is canonical
- how the accessibility tree is asserted (ADR 0002's committed replacement for a live VoiceOver pass until the release phase)
- what CI runs (SELFTEST, the GPU requirement, the cold-start gate) and on what image

Constraints: no Screen Recording or Accessibility permission on CI or on the developer machine; test-only code must not reach the release binary; no new crate unless needed; the macOS CI runner is a VM with a paravirtual Metal device.

## Verified facts (pinned sources)
- **Test contexts are behind `gpui`'s `test-support` feature** (`src/app.rs`: `#[cfg(any(test, feature = "test-support"))]`). `VisualTestAppContext` is additionally `target_os = "macos"`. `gpui_platform`'s `test-support` feature forwards to `gpui/test-support` and the macOS backend.
- **`VisualTestAppContext`** (`src/app/visual_test_context.rs`) runs the **real `MacPlatform`** with a deterministic `TestDispatcher` (seeded from `SEED`, default 0) and `advance_clock`. Its windows are placed off-screen. `capture_screenshot(window)` calls **`Window::render_to_image()`**, which renders the last frame's scene to a Metal texture and reads it back as an `image::RgbaImage`. It needs no Screen Recording permission. Both are `test-support` only. It also has `simulate_keystrokes`, `simulate_click`, `dispatch_action` and `wait_for_animations`.
  - **`VisualTestAppContext::new` uses a no-op asset source, so SVG icons render blank.** Goldens must use `with_asset_source(platform, assets)` with `cad-ui`'s real asset source.
  - **It needs a `MacPlatform`, and `MacPlatform::new` must run on the main thread** (`gpui-pre-macos` `src/platform.rs:220`: `main_thread_marker().expect("Mac platform not created on main thread")`). The default libtest harness runs tests on worker threads, so this context can't be used from ordinary `#[test]` functions.
- **`HeadlessAppContext::with_platform(text_system, assets, gpui_platform::current_headless_renderer)`** is a second capture path: `TestPlatform` plus a `MetalHeadlessRenderer` and a real text system, with no window server involved. Same `capture_screenshot` → `render_to_image`.
- **`Window::debug_a11y_tree_json()` is not feature-gated, but returns `None` until an accessibility tree has been built, and GPUI builds the tree only while accessibility is active** (a screen reader, or any accessibility client, is connected). Per-node provenance in the JSON exists only in debug builds.
  - In the **test platform** (`TestAppContext` / `VisualTestContext`), `VisualTestContext::simulate_accessibility_activation()` turns it on. `VisualTestAppContext` and `HeadlessAppContext` have no such method.
  - On the **real platform**, `accesskit_macos` activates lazily on the first `accessibilityChildren` call on the view. An in-process walk from SELFTEST therefore activates the tree itself; the first answer may be a placeholder until GPUI redraws, so the walk runs after one more frame.
- **`render_to_image` captures GPUI's scene only**, not the `NativeView` `CAMetalLayer` viewport. The viewport keeps its own offscreen goldens in `cad-render`.
- **`image` 0.25.10 (with `png`) is already in `Cargo.lock`** through `gpui-pre`, and `RgbaImage` is its type, so PNG I/O needs no new crate.
- **CI:** `macos-latest` currently resolves to **`macos-26-arm64`** (image version 20261207.0551.1), and it exposes a Metal device ("Apple Paravirtual device").

## Options considered
1. **Window-server screenshots (`CGWindowListCreateImage`, ScreenCaptureKit).** Composites the real viewport, but needs Screen Recording permission, which CI and the user's machine don't grant. Kept only for ui-designer review images outside CI.
2. **GPUI's own scene capture (`render_to_image`) through a test context (chosen).** No permission, deterministic clock, fixed size and scale. Misses the native viewport, which already has its own goldens.
3. **No pixel goldens; layout and token assertions only.** Cheap and stable, but can't catch a wrong color, a clipped label or a broken theme. Rejected as the only layer; kept as the fast layer.

## Decision
**UI is verified in five automated layers. Pixel goldens come from GPUI's `render_to_image` in `cad-ui` tests with `test-support` as a dev-dependency only. Accessibility is asserted on the logical tree (`debug_a11y_tree_json`) and on the real `NSAccessibility` tree (SELFTEST). CI is pinned to `macos-26`, its goldens are canonical, a missing GPU fails, and cold start is gated on the bundled app.**

### 1. Token and layout tests (every `cargo test`)
In `cad-ui`, no window: WCAG contrast of every declared text/surface pair in both themes (≥ 4.5:1, or ≥ 3:1 for large text, glyphs and the focus ring), every token defined in both themes, spacing on the 4 pt grid, the spec-sync test against `design-system.md`, and the token lint (task 2.14). Layout assertions (no overlap at 960×600, hit targets ≥ 28 pt) use element bounds, not pixels.

### 2. Pixel goldens (`cad-ui` integration tests)
- **Capture:** `VisualTestAppContext::with_asset_source` + `capture_screenshot` is the default.
- **Harness:** because the Mac platform must be created on the main thread, the golden tests live in a separate `[[test]]` target with `harness = false`. Its own `main` creates **one** platform on the main thread and runs the cases **serially**, reporting each case by name and exiting non-zero on any failure. `cargo test --workspace` still runs it.
- **Fallback, and possible default:** `HeadlessAppContext` + `current_headless_renderer` (no window server). If task 2.8 shows it doesn't need the main thread and is stable, it may become the default, which would allow ordinary `#[test]` functions. Use it also if `VisualTestAppContext` is flaky on CI (for example, window-server timing in the VM). The comparison and storage rules don't change.
- **Task 2.8 must confirm:** the main-thread harness works on the M4 and on CI, which context is chosen, and the measured noise.
- **Dependencies:** `gpui` and `gpui_platform` with `features = ["test-support"]` as **`[dev-dependencies]` of `cad-ui` and `cad-app`** (`cad-app` needs them for its accessibility-tree and command-registry tests), and `image` (`default-features = false, features = ["png"]`) as a dev-dependency of `cad-ui` only (ADR 0001 rows). With resolver 3, dev-dependency features never reach `cargo build --release -p cad-app`.
- **Determinism:** fixed window size, 2× scale, fixture data, motion settled through `advance_clock`, the **opaque material step** (blur depends on what's behind the window), `SEED` unset, and forced visual states (hover, pressed, focus, disabled) through a debug override, not a real pointer.
- **Storage:** `docs/specs/screenshots/golden/<group>/<name>-<light|dark>.png`, plus `golden/META.txt` recording the runner image, macOS version and GPU that produced them.
- **Canonical source:** goldens generated **on CI** are canonical. `UPDATE_GOLDENS=1` writes instead of comparing; a dedicated, manually triggered CI workflow regenerates them and uploads the PNGs, which are then committed in a reviewed PR.
- **Tolerance:** a pixel differs if any channel differs by more than **2** (of 255); a golden fails if more than **0.1 %** of pixels differ. Task 2.8 may tighten or loosen this once, with the measured noise written below.
- **On failure:** write `<name>.actual.png` and `<name>.diff.png` under `target/golden-diffs/`; CI uploads that folder as an artifact.
- **Locally:** if the macOS version differs from `META.txt`, mismatches are reported as warnings, not failures, so a different OS point release can't block local work.
- **Coverage per UI task:** each component's state gallery in both themes; the shell at 960×600 and 1440×900 in both themes; text crops at 11, 13 and 17 pt (ADR 0002). Keep goldens few; prefer token and layout tests for anything they can express.

### 3. Accessibility tree, logical (`cad-ui` and `cad-app` tests)
- Use the test platform (`TestAppContext` → `VisualTestContext`), call `simulate_accessibility_activation()`, draw a frame, then parse `debug_a11y_tree_json()`. A `None` after activation fails the test (it means the harness, not the UI, is broken).
- Assert roles, names and states per ADR 0002's list: every icon-only control has a non-empty name; the toolbar role; tree items with level and expanded state; numeric fields with their own label and a unit-bearing value ("40 millimeters"); selected state for the segmented control (or the label fallback chosen in task 2.9); the toast live region.
- `assert_no_unlabeled()` over the whole window, and Tab order with `simulate_keystrokes("tab")`: toolbar → sidebar → viewport → inspector → timeline.

### 4. Accessibility tree, real `NSAccessibility` (SELFTEST)
SELFTEST walks `accessibilityChildren` from the window's content view in-process (the same tree VoiceOver sees, with no AX permission), after one extra frame for activation, and asserts zero unlabeled controls and the toolbar, tree and field roles. This is the ADR 0002 verification item. A human VoiceOver pass stays a release-phase checklist item.

### 5. SELFTEST and CI contract
- **Runner:** the macOS job is pinned to **`runs-on: macos-26`** (not `macos-latest`; task 2.38 confirms the label resolves to the `macos-26-arm64` image seen in run 49359100555). Moving to a new image is its own PR that regenerates the goldens.
- **`REQUIRE_GPU=1`** is set on the macOS job. GPU tests (the `cad-render` offscreen tests, the goldens) **fail** instead of skipping when no adapter or Metal device is found. Without the variable (local, non-macOS), they keep skipping with a message.
- **SELFTEST** runs on the **bundled app** (`scripts/bundle.sh` → `target/release/cadApp.app`) with `SELFTEST=1 REQUIRE_GPU=1 CADAPP_CONFIG_DIR=<temp>` and a step timeout of 5 minutes. Each step is named; a failure prints `SELFTEST FAIL: <step>: <reason>` and exits non-zero; success prints `SELFTEST PASS` and exits 0. Stats are flushed (`finish()`) before exit and must be non-empty (N6). Steps: the existing viewport checks, palette, menu walk, settings persistence across a relaunch, theme switch, gestures, resize, reduce transparency and reduce motion hooks, and the `NSAccessibility` walk.
- **Cold-start gate:** `FIRST_PRESENT_MS` is redefined as the time from process start to **the first frame in which both the GPUI shell and the first viewport frame have been presented**. CI launches the bundled app 3 times; the **median must be under 1000 ms** (hard fail; CI is noisy). Locally, `scripts/perf-baseline.sh` logs every run to `perf-log.md`, and a median above **2× the Phase 1 baseline (231 ms)** blocks the task.
- **Feature and seam checks:**
  - `cargo tree -e features,normal -p cad-app --target aarch64-apple-darwin` must not contain `feature "test-support"` (checked today: 0 matches) (test code stays out of the release binary).
  - `cargo tree -i gpui-component` lists only `cad-ui` (ADR 0007).
- **Every UI task's acceptance** includes goldens in both themes and an accessibility-tree assertion (phase-2.md).

### Spike findings
*(Filled in by tasks 2.8 and 2.9: measured capture noise on the M4 and on CI, the chosen capture context and harness shape (main-thread `harness = false` target, or `HeadlessAppContext` under the normal harness), and the accessibility gap table in `docs/specs/ui-spike/a11y-gaps.md`.)*

## Consequences
**Easier:**
- Every UI claim has a test, and nobody has to look at a screen to accept a task.
- Component tests run without OCCT and without any OS permission.
- A GPUI-stack upgrade (ADR 0002) has a concrete gate: goldens, accessibility tree and SELFTEST.

**Harder:**
- Golden updates go through CI, which is slower than regenerating locally. Intended: one canonical source avoids font and anti-aliasing drift between machines.
- Goldens don't show the native viewport or real blur; the blind re-score (task 2.39) composites the offscreen viewport render into the shell image instead.
- macOS CI time grows (goldens, bundle, SELFTEST, three cold starts). Recorded in task 2.41.

**Committed to:** `render_to_image`-based goldens with `test-support` as a dev-dependency only; CI goldens canonical on a pinned `macos-26` runner with the stated tolerance; logical plus `NSAccessibility` accessibility tests; `REQUIRE_GPU=1`; the SELFTEST contract; and the cold-start gate.

## Revisit if
- Golden noise on CI exceeds the tolerance in more than 1 run in 20 after task 2.8's tuning (move to perceptual comparison, or fewer, smaller goldens).
- A GPUI upgrade removes or changes `VisualTestAppContext`, `HeadlessAppContext`, `render_to_image`, `debug_a11y_tree_json` or `simulate_accessibility_activation`.
- GitHub retires the `macos-26` image or drops the Metal device from it.
- The cold-start median on CI approaches 1000 ms for reasons unrelated to the app (move the gate to a relative check against a CI-measured baseline).
