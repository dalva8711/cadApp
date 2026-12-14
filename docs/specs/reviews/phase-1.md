# Phase 1 review (task 1.27), including the code reviews of 1.23 and 1.24

- **Reviewer:** code-reviewer
- **Date:** 2026-12-14
- **Scope:**
  - `git diff 3181575..HEAD -- crates scripts .cargo .github Cargo.toml deny.toml`, with HEAD at 6eaa9b1.
  - The focus is 1.23 `cad-render` (9505187), 1.24 `cad-app` (85aada3), and 1.25 CI (ecffd96, plus an uncommitted `ci.yml` and `BUILDING.md` edit).
  - 1.21 and 1.22 were reviewed in [`1.21-1.22.md`](1.21-1.22.md). Since b28c371, the kernel has changed only by committing `isolated.proptest-regressions`, which resolves that review's N4.
  - The UI side of 1.24 is in [`1.24-ui.md`](1.24-ui.md) (APPROVE), so it isn't repeated here.
- **Verdict:** **APPROVE (code).** There are no blockers. **The Phase 1 exit check is not closed yet:** CI for the 1.23 and 1.24 code is still queued, and `docs/perf-log.md` doesn't exist. See section 4.

## 1. Commands run

| Command | Result |
|---|---|
| `cargo fmt --all --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo test --workspace` | **pass**: 50 tests and 2 doctests (`cad-render`: 22 unit tests and 5 offscreen GPU tests, run on a real adapter rather than skipped). The first run failed with `E0463 can't find crate foldhash` in the `cad_kernel` doctests, because `target/debug` was deleted mid-run by the parallel 1.26 clean-build measurement (afterwards only `target/release` existed). The re-run passed cleanly. **Note for 1.26:** my builds ran alongside its timings (load average about 27), so check them for contamination. |
| `cargo deny check licenses` | `licenses ok` |
| `SELFTEST=1 cargo run -p cad-app --release` | **`SELFTEST PASS`**: animates 120→151 frames; idle 153→153 frames; drag yaw 0.879→5.962 with 15 drag events; the side-panel drag doesn't orbit; dark and light both re-render; resize 2400×1698 → 1720×1296 matches the bounds; the pick hits triangle 11 at 82.9 mm; 0 validation errors |
| `THEME=light RUN_SECS=6` and `THEME=dark RUN_SECS=6` (release, 1440×900 window, 2× scale, viewport 2400×1698 px) | light: `fps_mean=60.0 p95=16.93 ms`; dark: `fps_mean=60.0 p95=17.08 ms`. Both are vsync-locked on a 60 Hz display. `FIRST_PRESENT_MS` was 431 and 130 warm, and 3391 on the first run straight after the relink (cold page cache, loaded machine). |
| `cargo tree -p cad-render -e normal` | no `gpui*` crate. The `objc2*` crates come only through wgpu's Metal HAL, which ADR 0002 allows. |
| `cargo tree -d -e normal --target aarch64-apple-darwin` | no duplicate wgpu. `cargo tree -i wgpu@31.0.1` lists only `cad-render`. |
| `gh run list` / `gh run view` | Run 49346705789 (ecffd96, 1.25) attempt 1 passed: **check passed in 9 min and licenses passed**. Attempt 2, plus runs 49350933627 (85aada3) and 49351132343 (7cd967e), are **queued** (macOS runner capacity). Run 49348012210 (b28c371) failed with "job was not acquired by Runner", which is infrastructure. Run 49346231187 (70404fd) failed in clippy because it predates the 1.25 OCCT fetch step. |

## 2. Focus areas

**`unsafe` and the SAFETY comments**
- Every `unsafe` block in `cad-render` and `cad-app` has a `// SAFETY:` comment:
  - `render/src/viewport.rs:176, 190, 331`
  - `app/src/viewport.rs:92, 114`
  - `app/src/perf.rs:15, 19`
  - `app/src/selftest.rs`, seven blocks, all on the main thread; test-mode only
- `unsafe_op_in_unsafe_fn = "deny"` is in force.

**ADR review S1 (`pub unsafe fn` surface constructor): done.**
- `ViewportHandle::spawn_on_metal_layer` is `pub unsafe fn`, with a `# Safety` section covering three things: the layer must be live, it must outlive the handle (drop or `shutdown` before releasing the view), and there must be one surface per layer (`render/src/viewport.rs:155-170`).
- The caller in `app/src/viewport.rs:111-114` carries the matching SAFETY comment.

**Drop order: correct.**
- `Viewport` declares `render` before `view` and `native`, and its explicit `Drop` (`app/src/viewport.rs:202-210`) drops `render` first. That joins the thread, which owns and drops the `wgpu::Surface`. Only then do `NativeView` and `MetalLayerView` go.
- The layer is retained directly by `MetalLayerView.layer`, so its lifetime doesn't depend on GPUI's retain of the `NSView`.
- When `start` fails, it drops `view` and `native` without ever having made a surface.

**Render-thread thread safety: correct.**
- `Gpu`, `Surface`, and `MeshRenderer` are created on the render thread and never leave it.
- Only `LayerPtr` crosses threads, through a justified `unsafe impl Send`.
- Shared state is in atomics (`Relaxed`, which is enough for monotonic counters and display-only angles). Events go through a `Send + Sync` callback.
- A panic on the render thread surfaces as `FrameStats::default()` on join, not as a cascade.
- Reconfiguring the `CAMetalLayer` off the main thread during live resize remains the Phase 2 verification item ADR 0002 already names.

**Render thread against ADR 0002: it conforms.**
- There's one thread per viewport, with an `mpsc` command channel carrying `Resize`, `Camera`, `SetScene(Arc<SceneMeshes>)`, `Theme`, `Pick{reply}`, and `Shutdown`.
- It presents with `PresentMode::Fifo`, and it blocks on `recv()` when idle. SELFTEST measured zero frames while idle, and zero frames after a drag ends.
- Geometry is built on a `cad-geometry` worker, and `Solid` (`!Send`) never crosses threads.
- Input listeners never call `cx.notify()`.

**`unwrap`, `expect`, and panics**
- No `unwrap`, `expect`, `panic!`, or `unreachable!` appears outside `#[cfg(test)]` and `tests/`.
- Paths reachable from input are sanitised:
  - camera deltas ignore NaN and infinities, and clamp pitch and distance
  - `SceneMeshes::validate` checks index bounds, lengths, and finiteness before upload
  - render sizes are checked against `max_texture_dimension_2d`
  - wgpu errors go to `on_uncaptured_error`, and `CurrentSurfaceTexture::Validation` is handled
- One reachable panic remains, from an env var only (S2).

**Layering: correct.**
- `app → kernel` is the amended ADR 0001 hello-cube edge, used only in `app/src/geometry.rs`.
- `render → kernel` is used only for `Mesh`.
- `cad-render` has no GPUI or AppKit type in its API.
- `cadrum` is reached only from `cad-kernel`, and CI enforces that.

**Test quality: good.**
- The offscreen tests check the following:
  - the center pixel is not the clear color, and the corners are the clear color, in both themes
  - there are at least 3 distinct face shades, which catches flat shading and depth fighting
  - two renders of the same inputs are byte-identical, and an orbit changes the image
  - light and dark differ
  - invalid meshes and sizes return typed errors
  - no validation errors occur
- They skip cleanly on `NoAdapter` or `Device`.
- The camera tests tie picking to projection (`pixel_ray_agrees_with_projection`), check that `frame_sphere` fits the sphere at aspect ratios from 0.5 to 2.4, and check NDC depth in 0..1, screen orientation, clamping, and ignoring NaN.
- The gap is N6: the threaded `ViewportHandle` is covered only by SELFTEST.

**ADR 0006 coverage of the new crates: partial.** See S1.

## 3. Findings

### Blockers
None.

### Should-fix

**S1. ADR 0006 and the notices omit new third-party crates.**
- **Where:** `docs/decisions/0006-project-license.md:38` and `THIRD_PARTY_NOTICES.md:33-42`. The rule is in `docs/decisions/0001-workspace-layout.md:41`: "Adding a third-party crate means adding a row here (with its license recorded in ADR 0006)".
- **Missing:**
  - `bytemuck` 1.25.2 and `bytemuck_derive` 1.12.1: Zlib OR Apache-2.0 OR MIT. Linked through `cad-render`.
  - `libc` 0.2.191: MIT OR Apache-2.0. Linked through `cad-app`.
- **Version gaps:**
  - `objc2-core-foundation` 0.3.2 (Zlib OR Apache-2.0 OR MIT) is covered only by the `objc2*` wildcard, and the version column says just "0.6.5 / 0.3.2".
  - The second `objc2` set pulled by `accesskit_macos` isn't mentioned: `objc2` 0.5.3, `objc2-app-kit` 0.2.2, and `objc2-foundation` 0.2.2, all MIT.
- **Fix:** add a row for `bytemuck`/`bytemuck_derive` and one for `libc` ("Keep the notices"). Widen the `objc2*` row's versions to include 0.5.3 and 0.2.x. Add `bytemuck` and `libc` to the permissive list in `THIRD_PARTY_NOTICES.md`. `cargo deny` already passes, so this is documentation only.

**S2. `RUN_SECS` can panic.**
- **Where:** `crates/app/src/workspace.rs:91-98`.
- **What's wrong:** `Duration::from_secs_f32(secs)` panics for a negative, NaN, infinite, or overflowing value. `"nan"`, `"inf"`, and `"-1"` all parse as `f32`, so `RUN_SECS=-1 cad-app` crashes. It's an env var, not user or AI input, but CLAUDE.md doesn't allow panics on input.
- **Fix:** `.and_then(|s| s.parse::<f32>().ok()).and_then(|s| Duration::try_from_secs_f32(s).ok())`, then pass the `Duration` to `timer`.

**S3. `CameraCommand::Set` and the public `Camera` fields skip the sanitising the module promises.**
- **Where:** `crates/render/src/camera.rs:4-5` (the doc says "no input can poison the matrices"), `:30-43`, and `crates/render/src/viewport.rs:471`.
- **What's wrong:** a `Camera` with a non-finite `distance` or `target`, `fov_y` equal to 0 or at least π, or `pitch = ±π/2` gives NaN or infinite matrices. `normalize` returns the zero vector, so the basis degenerates. That isn't a panic, but the viewport goes blank. Nothing reaches this today. It becomes reachable when saved views (Phase 3) or an AI "set view" tool (Phase 8) send `Set`.
- **Fix:** add `Camera::sanitized(self) -> Option<Self>`:
  - clamp `pitch` to ±`PITCH_LIMIT`, `distance` to `[MIN_DISTANCE, MAX_DISTANCE]`, and `fov_y` to about 1°–170°
  - reject a non-finite `target` or `scene_radius`
  - apply it in `Command::Camera(Set)`, ignoring `None`
  - add a test next to `non_finite_input_is_ignored`
  - alternatively, make the fields private now, before more callers appear

**S4. The "done" bookkeeping lags behind the code.**
- **Where:** `docs/PROGRESS.md` (the newest entry is task 1.1), `docs/phase-plans/phase-1.md:263-283` (1.21–1.25 unchecked), and `BUILDING.md` (uncommitted, with a literal `CACHED_TIME` placeholder). `.github/workflows/ci.yml` also has an uncommitted edit (the "Report Metal device" step).
- **What's wrong:** CLAUDE.md counts a task as done only when PROGRESS.md and the phase plan are updated.
- **Fix:** finish 1.25 by committing the `ci.yml` and `BUILDING.md` edits once the cached time is real. docs-keeper backfills PROGRESS.md for 1.2–1.27 and ticks 1.21–1.27 in 1.28.

### Nits

**N1. A hot poll is possible while occluded.** `crates/render/src/viewport.rs:531-533`
- **What's wrong:** on `Occluded` (and `Timeout`), `dirty` stays set and the thread sleeps 8 ms and retries. A theme change while the window is minimized would wake about 125×/s until the window is visible again, which works against idle near 0 % CPU. This depends on whether wgpu's Metal backend reports `Occluded`.
- **Fix:** when not animating, clear `dirty` and set a `needs_redraw_on_visible` flag that the next `Resize` or command re-arms. Or back off with `rx.recv_timeout(100 ms)`.

**N2. Startup and shutdown block the main thread.**
- **Startup:** `ViewportHandle::spawn_on_metal_layer` waits on `ready_rx.recv()` (`render/src/viewport.rs:202`) while the adapter, device, and pipeline are created. This is documented and startup-only, and the warm first present is 130–431 ms.
- **Shutdown:** `Viewport::drop` joins the render thread, which can take up to the drawable timeout of about 1 s if the thread is in `get_current_texture`.
- **Fix:** have 1.26 note the startup share. In Phase 2, consider async readiness: post `Ready` through the event sink and show the background until then.

**N3. `contentsScale` goes stale.** `crates/app/src/native.rs:25`, `crates/render/src/viewport.rs:426-430`
- **What's wrong:** `Command::Resize.scale` is ignored, and `contentsScale` is set only at creation. Moving the window between Retina and non-Retina displays leaves it stale.
- **Fix:** in `resize_reporter`, when the scale changes, call `layer.setContentsScale` on the main thread. This belongs with the Phase 2 live-resize item.

**N4. The `ui::widgets` wrapper is bypassed.**
- **Where:** `crates/app/src/workspace.rs:118` (`gpui_component::ThemeMode`) and `crates/app/src/main.rs:26` (`gpui_component::Root`).
- **What's wrong:** both import gpui-component directly, which contradicts `ui/widgets.rs:1-2` and ADR 0002's "Churn and size" rule.
- **Fix:** re-export them, as `widgets::Root` and a `widgets::is_dark(window.appearance())` helper.

**N5. Debug-build overflow.** `crates/app/src/viewport.rs:282`
- `drag_events += 1` on a `u32` overflows in debug after 4.29 × 10⁹ events. It's unrealistic, but the fix is free: use `saturating_add(1)`.

**N6. The threaded viewport isn't in CI.**
- **What's wrong:** idle-means-zero-frames, resize, and pick through `ViewportHandle` are verified only by SELFTEST, which neither `cargo test` nor CI runs. SELFTEST also ends with `process::exit`, so the shutdown and join path isn't exercised there; only the `RUN_SECS` path calls `finish()`.
- **Fix:**
  - Call `finish()` in SELFTEST before `exit(0)`, and assert that the returned stats are non-empty.
  - Add a CI SELFTEST step (macOS runners have a window server) in Phase 2.
  - Consider an `OffscreenRenderer`-backed unit test for the command loop, by abstracting the surface behind a trait.

**N7. The viewport colors don't come from the semantic tokens.**
- **Where:** `crates/render/src/theme.rs:3-4` versus `crates/app/src/ui/theme.rs:61-67`.
- **What's wrong:** the doc says the shell passes colors resolved from its tokens. In practice, the shell uses `cad_render::Theme::{LIGHT, DARK}` constants.
- **Fix:** in Phase 2 `design-system.md`, add `viewport.bg` and `model.base` tokens in `cad-app`, and build `Theme` from them. The UI review's item 4 says the same.

**N8. Expression injection in `spikes.yml`.** `.github/workflows/spikes.yml:43`
- **What's wrong:** `${{ inputs.bin }}` (and `inputs.spike` in `working-directory`) are interpolated straight into the script. The risk is low, since it's `workflow_dispatch` only and needs write access.
- **Fix:** pass them through `env:` and quote them (`"$BIN"`).

**N9. An oversized index count is clamped instead of rejected.** `crates/render/src/mesh_renderer.rs:188`
- **What's wrong:** `unwrap_or(u32::MAX)` silently clamps an index count above `u32::MAX`.
- **Fix:** reject it in `SceneMeshes::validate` instead ("too many indices"), so draw calls never disagree with the buffer.

**N10. Cold start needs a quiet-machine measurement.** The first run after a relink measured `FIRST_PRESENT_MS=3391`, at a load average of about 27; warm runs measured 130–431. 1.26 must measure on a quiet machine against the < 1 s target.

## 4. ADR review §6 checklist, items 25–46 (tasks 1.23–1.25)

| # | Item | Status | Evidence |
|---|---|---|---|
| 25 | One render thread per viewport, the six commands, Fifo, blocks when idle | done | `render/src/viewport.rs:64-91, 183-201, 391-420, 492`; SELFTEST idle 153→153 frames |
| 26 | `create_surface_unsafe` in one `unsafe` block with SAFETY; `pub unsafe fn` with `# Safety` (S1) | done | `render/src/viewport.rs:155-170, 328-337` |
| 27 | No GPUI or AppKit types; replies over a std channel or `Send` callback (N5) | done | `EventSink = Arc<dyn Fn + Send + Sync>`, `Pick{reply: Sender}`; `cargo tree -p cad-render` has no gpui |
| 28 | Offscreen target; skip cleanly without an adapter | done | `render/src/offscreen.rs`; `tests/offscreen.rs:16-25` |
| 29 | Upload `Mesh`, depth buffer, lighting, auto-rotating camera | done | `mesh_renderer.rs` (Depth32Float, 4× MSAA, hemispheric light, key light, fill light); `SPIN_RAD_PER_SEC` |
| 30 | `NSView` + `CAMetalLayer` → `NativeView`; canvas sends device-pixel `Resize` | done | `app/src/native.rs`, `app/src/viewport.rs:88-93, 173-199`; SELFTEST resize matches the bounds |
| 31 | `.occlude()` overlay; self-test both directions | done | `app/src/viewport.rs:240-247`; SELFTEST steps 3 and 4 |
| 32 | `NativeView::set_background` from the theme | done | `app/src/viewport.rs:119-123` |
| 33 | GPUI frames only when the UI changes | done (by inspection) | Input listeners never call `cx.notify()`. GPUI's repaint rate isn't measured; that goes to 1.26 idle CPU. |
| 34 | Shutdown order: `Shutdown`, then join, then release the view | done | `app/src/viewport.rs:26-32, 202-210`; `render/src/viewport.rs:268-283` |
| 35 | `ui::widgets` wrapper | done, with leaks | N4 |
| 36 | Light and dark follow the system; placeholder semantic tokens | done | `observe_window_appearance` in `workspace.rs:72-77`; `ui/theme.rs`; the 1.24 UI review |
| 37 | Geometry on a worker thread, handed over as an `Arc` mesh | done | `app/src/geometry.rs:15-25` |
| 38 | `fetch-occt.sh` before cargo in `ci.yml` and `spikes.yml` | done | `ci.yml:36-40`, `spikes.yml:29-30` |
| 39 | CI fails on "Downloading prebuilt OCCT from https" | done | `ci.yml:52-58` |
| 40 | `actions/cache` for OCCT keyed on `SHA256SUMS`, plus rust-cache | done | `ci.yml:25-35` |
| 41 | CI: `cargo tree --invert cadrum` lists only `cad-kernel` | done | `ci.yml:60-67` |
| 42 | Mirror | deferred, needs user approval | `fetch-occt.sh:81-92` fails clearly without `OCCT_MIRROR_URL` |
| 43 | Record the cached CI time; licenses job green | **open** | The uncached time is recorded (9 min 3 s, run 49346705789 attempt 1). The cached figure is still the `CACHED_TIME` placeholder in uncommitted `BUILDING.md` (S4). The licenses job is green. |
| 44 | `runtime_shaders` avoids the Metal Toolchain on CI | done (build) | Attempt 1 of run 49346705789 built and tested `cad-app` on `macos-latest` with no Metal Toolchain step |
| 45 | Optional `source` escape-hatch job | not done (optional) | None |
| 46 | `timeout-minutes` and a re-run policy | done | `ci.yml:11-19, 79` |

## 5. Phase 1 exit check

| Exit-check item | Status | Evidence |
|---|---|---|
| ADRs 0002, 0003, 0004, and 0005 written, `Accepted`, on `main`, citing evidence and license obligations | **met** | Status lines say "Accepted (2026-12-14 …)", per [`adr-review.md`](../adr-review.md) (APPROVE). ADR 0001 was amended in 1.21. |
| ADR 0006 accepted, and `Cargo.toml` `license` matches | **met**, with a doc gap | `Cargo.toml:9` is `MIT OR Apache-2.0`, matching 0006. `cargo deny check licenses` is ok. Rows for `bytemuck` and `libc` are missing (S1). |
| Hello cube: window, toolbar, wgpu viewport, kernel box, at least 60 fps at 1440×900, light and dark | **met** | SELFTEST PASS. Light: `fps_mean=60.0`, p95 16.93 ms. Dark: `fps_mean=60.0`, p95 17.08 ms. That's a 1440×900 window at 2×, a 2400×1698 px viewport, vsync-locked at 60 Hz. Screenshots: `docs/specs/screenshots/hello-cube-{light,dark}.png`. |
| CI green on `main` with the real kernel and UI dependencies (fmt, clippy, tests) | **partially met, pending** | Green at ecffd96 (run 49346705789 attempt 1: check and licenses pass). That commit already wires cadrum and the GPUI stack. **The 1.23 and 1.24 code is not yet CI-verified:** runs 49350933627 (85aada3) and 49351132343 (7cd967e), plus attempt 2 of 49346705789, are queued on macOS runner capacity, and no run exists yet for 6eaa9b1. The uncommitted `ci.yml` edit isn't on `main`. |
| `docs/perf-log.md` baseline (cold start, binary size, idle CPU, clean and CI build times) | **not met** | The file doesn't exist. 1.26 is in progress (`scripts/perf-baseline.sh` is untracked). |

**For task 1.28:** don't tick the CI box until a `check` job passes on a commit that contains 85aada3 or later. Don't tick the perf box until `docs/perf-log.md` is committed.

## 6. Verdict
**APPROVE (code)** for tasks 1.23, 1.24, and 1.25, and for the Phase 1 diff as a whole.
- There are no blockers.
- The `unsafe` boundary is the single documented `pub unsafe fn` that ADR review S1 asked for, and the drop order upholds it.
- The render thread matches ADR 0002, and the layering matches the amended ADR 0001.
- fmt, clippy, tests, cargo-deny, and SELFTEST all pass.

S1–S4 are small, and should land before or alongside 1.28. Phase 1 itself **can't be closed** until CI is green on the 1.23 and 1.24 code and `docs/perf-log.md` exists.

## Resolution (2026-12-14, main session)
- **S1 fixed:** ADR 0006 and `THIRD_PARTY_NOTICES.md` now list `bytemuck`/`bytemuck_derive`, `libc`, and the full `objc2` 0.5/0.6 and `objc2-*` 0.2/0.3 set.
- **S2 fixed:** `RUN_SECS` rejects NaN, infinities, values ≤ 0 and values over 86,400 s before calling `Duration::from_secs_f32` (`crates/app/src/workspace.rs`).
- **S3 fixed:** `CameraCommand::Set` applies the new `Camera::sanitized()` (non-finite fields fall back to defaults, and every range is clamped), with the test `sanitized_repairs_poisoned_camera`.
- **S4:** the docs-keeper handles this in task 1.28 (PROGRESS.md, the checkboxes, and the `BUILDING.md` CI-time placeholder).
