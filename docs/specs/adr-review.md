# ADR consistency review: ADRs 0001–0006 (Phase 1, task 1.20)

- **Reviewer:** code-reviewer
- **Date:** 2026-12-14
- **Scope:** ADRs 0001–0006 in `docs/decisions/`, their evidence docs (`ui-spike-results.md` and `ui-spike/`, `kernel-benchmark.md`, `sketch-solver-benchmark.md`, `file-format.md`, `measurement-review.md`), `deny.toml`, `LICENSE-*`, `THIRD_PARTY_NOTICES.md`, and the `licenses` job in `.github/workflows/ci.yml`.
- **Verdict:** **APPROVE.** There are no blockers. ADRs 0002–0006 are now `Accepted (2026-12-14)`. The should-fix items below don't change any decision, and each one is carried into the follow-up checklist.

## Commands run

| Command | Result |
|---|---|
| `cargo fmt --all --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo test --workspace` | pass (4 tests; the crates are still stubs) |
| `cargo deny check licenses` (workspace) | `licenses ok`. There is one expected warning: the `webpki-roots` exception is unmatched until cadrum lands. |
| `cargo deny --manifest-path spikes/<x>/Cargo.toml check licenses`, run with the root `deny.toml` on `ui/gpui`, `kernel-bench/occt`, `solver/custom`, `solver/ezpz`, and `file-format` | `licenses ok` on all five. This confirms ADR 0006's "Result today". |
| `cargo tree -i wgpu@31.0.1` / `-d` / `-d --target all` in `spikes/ui/gpui` | On the host (aarch64-apple-darwin) target there is a single wgpu 31.0.1. With `--target all`, both 30.0.2 and 31.0.1 appear, which is the Linux and Windows `gpui-pre-wgpu` path that ADR 0002 already calls out. |
| `gh run list --workflow ci.yml` | `licenses` passed on `main` in run 49335180780 (18 s). Two earlier `check` failures (runs 49333424658 and 49331252675) happened because no macOS arm64 runner was acquired within 15 min. That's an infrastructure problem, not the code. |
| Read `cadrum-0.9.3/build.rs` | Confirms ADR 0003's fail-closed design. `OCCT_ROOT` is used as-is when `find_occt_whitelist` succeeds. Otherwise the build fetches `CADRUM_PREBUILT_URL`, and a missing `file://` path makes the build script fail. `rerun-if-env-changed` is declared for `OCCT_ROOT`, `CADRUM_PREBUILT_URL`, and `CADRUM_SOURCE_URL`. A **relative** `OCCT_ROOT` resolves against the build script's cwd (the crate dir), so `relative = true` in `.cargo/config.toml` is mandatory. |

## 1. Cross-ADR consistency

| Check | Result |
|---|---|
| **Crate placement against ADR 0001** | **OK.** GPUI, `gpui-component`, and `objc2*` go only in `cad-app` (0002). wgpu goes in `cad-render` (0002). cadrum/OCCT goes only in `cad-kernel`, enforced by `cargo tree --invert cadrum` (0003 §3). `faer` and the solver go only in `cad-sketch`, which has no workspace dependencies (0004). `serde`, `serde_json`, and `zip` go in `cad-doc`; the cache uses `cad-kernel::Mesh` through `doc → kernel`, and `cad-ai` reuses the types through `ai → doc` (0005). No ADR adds an upward edge. The only open layering question is the drag path: 0004 routes it through `cad-doc` because 0001 has no `app → sketch` edge, and 0004 already says that adding that edge needs a 0001 amendment. |
| **wgpu version** | **OK.** 0002 commits to 31.x (31.0.1). 0003 says the mesh path is CPU data, so it can't conflict. 0006, `THIRD_PARTY_NOTICES.md`, and the phase plan's research inputs all say 31.0.1. The wgpu 30.0.2 that GPUI uses on Linux and Windows is recorded in 0002 as a known future conflict. See S5 for how that affects the 1.21 acceptance wording. |
| **License coverage (0006 against 0002–0005)** | **OK, with nits.** Every dependency named in 0002, 0003, and 0004 appears in 0006, either by name or under "other transitive crates". OCCT and the BSD and MPL notices in `faer` are tracked by hand, as both `deny.toml` and 0006 say. Three names have no license row: `anyhow` (0005 mentions it for `cad-app`), `proptest` (a `cad-kernel` dev-dependency, 0003), and `blake3` (listed in 0005 as a future dependency, but missing from 0006). See N3. |
| **Persistent IDs and provenance (0003 ↔ 0005)** | **OK.** 0005's `{feature, role, source}` face references need exactly what 0003's condition 4 fork adds: `Generated` for profile edge → side face, and `FirstShape`/`LastShape` for the `start_cap`/`end_cap` roles. 0003 hands these to `cad-doc` as a kernel-agnostic `OpHistory`, and states that naming across rebuilds is `cad-doc`'s job in Phase 5. Both ADRs treat edges as pairs of faces. One gap remains for Phase 5: a multi-edge fillet's faces can't be distinguished by `source` (N1). I also made a textual fix so that 0003 says its `FaceId`, `EdgeId`, and `VertexId` are process-local and never persisted. |
| **Diagnostics contract (0004) against Phase 8** | **Mostly OK.** Results carry document IDs (`c42`, matching 0005's ID scheme), blame is deterministic, failure is reported as data, and per-entity freedom is included. Two gaps: the meaning of "document order" was ambiguous, since IDs are opaque (fixed textually), and a non-converged solve that isn't a structural conflict gives the AI nothing per constraint to act on (S4). |

## 2. Evidence spot-checks (the numbers in each ADR against its evidence doc)

Every figure below matched its evidence doc. I found no wrong numbers.

| ADR | Figures checked | Source |
|---|---|---|
| 0002 | Totals 72.84 / 69.23 / 68.25; worst-case sensitivity 72.34 against 71.75; cold start 124 ms; 21.75 MB and 9.44 MB binaries; clean builds 104 s and 42 s; idle CPU 0.0–0.11 %; look 3.0, accessibility 3.5, text 5.0; wgpu pins 27, 30, and 31 | `ui-spike-results.md` §1.12 and §1.14 |
| 0003 | Scores 86.5 / 59 / 51 / 41; sensitivity 79.5 and 75; sha256 `953d80…3ef0` (17.75 MB); `source` build 39.5 min; CI 90 s uncached and 40 s cached; +22.3 MB and +11.8 MB; smoke binaries 12.15 MB and 12.12 MB; ops in 0.2–9.6 ms; truck at +3.6 MB and 24 s; opencascade-rs at 28.1 min; incremental build 2.8 s and 15 s; 538 MB target dir; cadrum at about 2.5k lines of C++ and 2k of Rust | `kernel-benchmark.md`, 1.4 and 1.8–1.10 |
| 0004 | Scores 86.0 and 79.5, and the ≈90.5 projection (30+18+20+10.5+12); a sensitivity lead of 6.5 = 14 − 6 − 1.5, and the fallback total 78; drag p95 4.41, 0.13, 0.25, and 0.04 ms; jumps 0.380, 0.284, 0.279, and 0.254 mm; scaling 187 and 859 ms against 3.0 and 2.4 ms; QR 33 ms, singular values 77 ms, SVD 129 ms; 37.5 s; 0.85 → 1.54 MB; load 64–71 | `sketch-solver-benchmark.md` |
| 0005 | 997 KiB and 1,351 KiB; 40 and 52 KiB; save 3.1 ms and load 3.8 ms; parse 2.3, 1.9, and 0.5 ms; RON parse 8.4 ms (4.5×); size caps | The prototype numbers in `file-format.md` §1 and the ADR's own prototype table |
| 0006 | cargo-deny result on the five spikes; versions copied from 0002–0005 | Re-run here (see Commands) |

Each decision follows from its evidence. 0002 picks the top weighted score after every candidate passed every gate. 0003 picks the only kernel that passed every gate, with the top score. 0004 picks the top score, conditional on the sparse port, which is a stated Phase 4 gate. 0005 follows from the prototype analysis. 0006 follows because nothing GPL or AGPL is linked.

## 3. Template completeness

| ADR | Status | Date | Context | Options | Decision | Consequences | Licenses | Revisit triggers |
|---|---|---|---|---|---|---|---|---|
| 0001 | yes | yes | yes | yes | yes | yes | n/a (no dependencies) | **no** (N4) |
| 0002 | yes | yes | yes | yes | yes | yes | yes | yes |
| 0003 | yes | yes | yes | yes | yes | yes | yes | yes |
| 0004 | yes | yes | yes | yes | yes | yes | yes | yes |
| 0005 | yes | yes | yes | yes | yes | yes | yes (obligations **added** in this review) | yes (inline, under Consequences) |
| 0006 | yes | yes | yes | yes | yes | yes | yes | yes |

## 4. Findings

### Blockers
None.

### Should-fix (none blocks acceptance; all are carried into the checklist)

**S1. A safe public function in `cad-render` would rely on the caller's drop order.** `docs/decisions/0002-ui-framework.md:95` and `:102`
- **What's wrong:** the `SAFETY` argument is that the layer is retained by the `NSView`, and that `cad-app` drops the renderer first. That invariant is upheld by a *different crate* (`cad-app`). If `cad-render` exposes a safe `pub fn` that takes a raw layer pointer, the API is unsound: safe code could pass a dangling pointer, or drop the view first.
- **Fix (task 1.23):** make the constructor `pub unsafe fn` with a `# Safety` section ("the layer must stay alive until the renderer is shut down and its thread joined"). `cad-app` then carries the `// SAFETY:` comment at the call site. This is still one `unsafe` boundary, as 0002 says. The alternative is a retained handle owned by the renderer, but that would pull `objc2` into `cad-render`, against 0002:102.

**S2. `deny.toml` allows LGPL-2.1 "for OCCT", but cargo-deny can never see OCCT.** `deny.toml:60-70`, `docs/decisions/0006-project-license.md:73`
- **What's wrong:** cadrum declares MIT, and both `deny.toml:10-14` and 0006 say that OCCT is invisible to cargo-deny. So the LGPL allow entries match no crate today. Their only effect is that a **new** LGPL crate (for example `opencascade-sys`, or `ferrocad_sketch_solver`) passes CI silently. That contradicts 0006's own rule ("any new LGPL crate needs an ADR entry first") and its consequence that CI catches such changes.
- **Fix (task 1.21):** remove `LGPL-2.1-only` and `LGPL-2.1-or-later` from `allow`. OCCT is still tracked by hand. If an LGPL crate is ever approved, add it as a per-crate `[[licenses.exceptions]]` entry, and update the "What this task adds" bullet in 0006. I didn't apply this, because it changes the policy as 0006 currently states it.

**S3. Dependency declaration conventions conflict.** `0002-ui-framework.md:60` (declared in `[workspace.dependencies]`) against `0003-geometry-kernel.md:33` (declared directly in `crates/kernel/Cargo.toml`)
- **Fix (task 1.21):** pick one convention. I recommend `[workspace.dependencies]` for every external crate, with placement enforced by the `cargo tree --invert` CI checks. Also add a third-party placement table to ADR 0001, which 0001's own rule ("Adding a crate requires updating this ADR") and task 1.21 call for.

**S4. Phase 8 feedback gap when a solve fails without a conflict.** `0004-sketch-solver.md:78` and `:99`
- **What's wrong:** `SolveReport` carries only `max_residual`. When LM stalls without a structural dependency (for example, from a poor start after a large AI edit), the AI gets no constraint ID to act on. Guarantee 6 covers only conflicts.
- **Fix (Phase 4 `sketching.md`, not the decision):** add the per-constraint residuals above tolerance (`Vec<(ConstraintId, f64)>`) to a non-converged report, or guarantee that `diagnose` runs whenever a solve fails to converge.

**S5. The acceptance wording for task 1.21 will misfire.** `docs/phase-plans/phase-1.md:265`
- **What's wrong:** "`cargo tree -d` shows a single wgpu" is true only for the macOS host target. `Cargo.lock` will also contain wgpu 30.0.2, through `gpui-pre-wgpu` on Linux and Windows, as verified in `spikes/ui/gpui`.
- **Fix:** check `cargo tree -d --target aarch64-apple-darwin` (no duplicate wgpu) and `cargo tree -i wgpu@31.0.1`, and note the expected 30.0.2 lock entry (ADR 0002, "Known future conflict").

**S6. (Fixed here.) Stale status lines and a missing obligations column.** 0003 and 0004 said the code-reviewer's measurement check was "still pending", but `measurement-review.md` closed it on 2026-12-13 with no blockers. ADR 0005 had no Evidence line and no obligations text, both of which the phase exit check requires.

### Nits

**N1. A multi-edge fillet's faces can't be distinguished by `{feature, role, source}`.** `0005-project-file-format.md:64`
- **What's wrong:** `source?: Id` can't name the input edge, because fillet edges are `EdgeRef`s, not IDs.
- **Fix (Phase 5 `features.md`):** define `source` for fillets, for example as an index into `edges` or as a nested `EdgeRef`. 0005's revisit trigger already covers this.

**N2. Angle units differ across the boundary.** 0005 stores degrees (`:46`), while 0003's validation uses radians, (0, 2π] (`0003-geometry-kernel.md:63`).
- **Fix:** document radians in the `cad-kernel` API (name the parameters `*_rad`), and convert only in `cad-doc`.

**N3. Three dependencies have no license row.** `anyhow` (`0005:107`, `cad-app`), `proptest` (`0003:66`, a dev-dependency), and `blake3` (0005, future) are missing from 0006.
- **Fix:** add each to 0006 and `THIRD_PARTY_NOTICES.md` when it's actually added. `anyhow` and `proptest` are MIT OR Apache-2.0; re-verify with `cargo info` at that point.

**N4. ADR 0001 has no revisit triggers, and doesn't say whether `cad-app` needs wgpu.** It predates the template. Also, 0002:70 lists wgpu for "cad-app's macOS glue", but 0002:95 says `cad-render` creates the surface.
- **Fix:** amend 0001 in task 1.21 with the placement table (S3). Leave wgpu out of `cad-app` unless the glue really needs it.

**N5. The "Messages back" channel needs a GPUI-free endpoint.** `0002:114`
- **Fix:** `cad-render` returns a std channel receiver, or accepts a `Send` callback. Posting to GPUI's executor belongs in `cad-app`, so `cad-render` stays GPUI-free.

**N6. The drag budget doesn't cover the thread hop.** 0002:115 puts solver runs on `cad-doc` worker threads, so a drag step also crosses threads.
- **Fix:** Phase 4 should measure end-to-end drag latency (input → solve → render), not only solver p95.

**N7. A spike side effect from the root config.** Cargo discovers `.cargo/config.toml` from the cwd upward, so the planned root config (`OCCT_ROOT` plus the sentinel URL) also applies to `spikes/kernel-bench/occt` and `spikes/occt-smoke/cadrum`.
- **Fix:** note this in `spikes/README.md`, and say that those spikes need `scripts/fetch-occt.sh` first.

**N8. macOS runners weren't acquired.** Two `check` runs failed on 2026-12-14 for that reason.
- **Fix (task 1.25):** set `timeout-minutes`, and record a re-run policy, so that infrastructure failures aren't read as red builds.

**N9. There's no root `README.md`.** 0003 and 0006 put the Open CASCADE notice in the README. This is a release-phase item, but the README must exist before the first binary ships.

**N10. (Fixed here.)** The `align_*` `expect` calls were missing from 0003's list of abort and panic paths.

**N11. (Fixed here.)** 0006 gave `enum-iterator-derive` the version 2.3.0; it's 1.5.0.

**N12. (Fixed here.)** The kernel-ID example in `file-format.md` §7 still said "truck 0.6.0".

## 5. Edits made in this review

All of these are textual. No decision was changed.

1. `docs/decisions/0002-ui-framework.md`: Status set to `Accepted (2026-12-14 …)`, with a link to this review.
2. `docs/decisions/0003-geometry-kernel.md`: Status set to `Accepted (2026-12-14 …)`. The "harness math still pending" text is replaced with a link to `measurement-review.md` (no blockers).
3. `docs/decisions/0003-geometry-kernel.md` §2: added "and the `align_*` helpers use `expect`", from the "Error handling" section of `kernel-benchmark.md`.
4. `docs/decisions/0003-geometry-kernel.md` §3: added that `FaceId`, `EdgeId`, and `VertexId` are process-local, per-rebuild handles that are never written to `document.json` (a cross-reference to ADR 0005).
5. `docs/decisions/0004-sketch-solver.md`: Status set to `Accepted (2026-12-14 …)`. The "timing and DOF test code still pending" text is replaced with a link to `measurement-review.md`.
6. `docs/decisions/0004-sketch-solver.md`, guarantee 2: "document order" is defined as the order of the sketch's `constraints` array in `document.json` (ADR 0005), never ID order.
7. `docs/decisions/0005-project-file-format.md`: Status set to `Accepted (2026-12-14 …)`, and an **Evidence** line added (`file-format.md` and the prototype).
8. `docs/decisions/0005-project-file-format.md`, "Dependency licenses": added an **Obligations** sentence (keep the notices; the Zlib origin clause for `zlib-rs`; no obligation for `ron` or `blake3` until they're linked), consistent with ADR 0006.
9. `docs/decisions/0006-project-license.md`: Status set to `Accepted (2026-12-14 …)`, citing the green CI `licenses` job (run 49335180780).
10. `docs/decisions/0006-project-license.md`: the `enum-iterator-derive` version is corrected to 1.5.0.
11. `docs/specs/file-format.md` §7: the kernel-ID example changed from "truck 0.6.0" to "occt 8.0.2 / cadrum 0.9.3".

## 6. Consolidated follow-up checklist for tasks 1.21–1.25

Items 1–24 were ticked in task 2.1 (docs-keeper). Each one was checked against [reviews/1.21-1.22.md](reviews/1.21-1.22.md), the manifests, and the code. Items 25–46 are unchanged.

Source references are given as ADR § or finding ID. Re-verify every version at the start of the task, as the phase plan requires.

### 1.21 Wire dependencies (rust-architect)
- [x] 1. Add `cadrum = { version = "=0.9.3", default-features = false }` to `cad-kernel` **only** (0003 Decision, §3).
- [x] 2. Add the five GPUI-stack crates, pinned exactly, to `cad-app` only: `gpui` = `gpui-pre =0.3.16` (no default features, `font-kit`), `gpui_platform` = `gpui-pre-platform =0.3.16` (no default features, `font-kit` and `runtime_shaders`), plus `gpui-component`, `gpui-base`, and `gpui-kit-assets`, each `=0.13.0` (0002, "Crates and versions").
- [x] 3. Add `wgpu = "31.0.1"` with `default-features = false` and features `std`, `metal`, and `wgsl` to `cad-render`. Keep it out of `cad-app` unless the glue needs it (0002; N4).
- [x] 4. Add `objc2 0.6.5`, `objc2-app-kit 0.3.2`, and `objc2-quartz-core 0.3.2` to `cad-app` only (0002).
- [x] 5. Choose one dependency-declaration convention, and add a third-party placement table to ADR 0001 (S3, N4).
- [x] 6. Commit `third_party/occt/SHA256SUMS` with the aarch64-apple-darwin digest `953d8087ee14c8cdcd3c4ddc07efcd89bfede85ea3250a2300e35190249a3ef0` (0003 §1).
- [x] 7. Write `scripts/fetch-occt.sh` (0003 §1 and §6). It must:
  - download `occt-8_0_2_rev0-<target>.tar.xz` from cadrum's release URL, falling back to our mirror
  - run `shasum -a 256 -c` against `SHA256SUMS`
  - **delete the file and exit non-zero on a mismatch**
  - extract to `third_party/occt/<release-name>/`
  - skip the download when that tree is already present for the pinned hash, and re-verify any cached tarball before extracting it
- [x] 8. Gitignore `third_party/occt/<release-name>/` and the downloaded tarball (0003 §1).
- [x] 9. Create `.cargo/config.toml` with an `[env]` table (0003 §1). It sets `OCCT_ROOT` with `relative = true`, which is mandatory because cadrum resolves a relative path against the crate dir. It also sets `CADRUM_PREBUILT_URL` to a non-existent `file://` sentinel whose name says to run `scripts/fetch-occt.sh` first.
- [x] 10. Verify the build fails closed: build without running the fetch script, and confirm the build script fails with the sentinel path and that no `Downloading prebuilt OCCT from https` line appears (0003 §1).
  - *Checked in task 2.1:* the review (`reviews/1.21-1.22.md`) records the fail-closed run and its output. Not re-run in 2.1. `crates/kernel/build.rs` (S1) also blocks an unverified tree.
- [x] 11. Add a `BUILDING.md` stub covering the Xcode command-line tools, the one-time `scripts/fetch-occt.sh`, and the fact that no Metal Toolchain is needed because of `runtime_shaders` (0002, 0003 Consequences). The relinking section comes in the release phase.
- [x] 12. Note in `spikes/README.md` that the root `.cargo/config.toml` also applies to the OCCT spikes (N7).
- [x] 13. In `deny.toml`, remove the LGPL allow entries (S2). Confirm the `webpki-roots` exception is now matched, and that `cargo deny check licenses` is green on the workspace.
- [x] 14. Acceptance check: `cargo tree -d --target aarch64-apple-darwin` shows no duplicate wgpu, and `cargo tree -i wgpu@31.0.1` shows only `cad-render` (and `cad-app`, if item 3 put it there). The wgpu 30.0.2 lock entry for non-macOS targets is expected (S5).
- [x] 15. Check placement: `cargo tree --invert cadrum` lists only `cad-kernel`, and `cargo tree -p cad-render` contains no `gpui*` crate (0003 §3, 0002).
- [x] 16. If any resolved version differs from what the ADRs say, update 0006 and `THIRD_PARTY_NOTICES.md`. Add `anyhow` if `cad-app` uses it (N3).

### 1.22 `cad-kernel` box and tessellation (geometry-engineer)
- [x] 17. The public API uses only cadApp-owned types (0003 §3):
  - an opaque `Solid` newtype
  - `Mesh { positions, normals, u32 indices }`
  - a `thiserror` `KernelError`, with OCCT's message carried as a `String`
  - no `pub use cadrum`, and no `cxx` or `glam` types in any signature
- [x] 18. `make_box` validates its inputs **before** FFI: every extent is finite, above a documented modeling minimum (at least 1e-7 mm), and below a documented maximum, and all three are positive. Anything else returns `KernelError::InvalidInput`. This matters because `Solid::cube(p, p)` aborts the process (0003 §2.1).
- [x] 19. `tessellate` validates `tol` (finite, positive, and above a documented floor), because `mesh_shape` is infallible across FFI and can abort (0003 §2.1).
- [x] 20. Post-check results: a solid with volume ≤ 0 or no faces is an error, never a value (0003 §2.2).
- [x] 21. Don't call cadrum's `scale`, `mirror`, `rotate`, or `align_*` (0003 §2.3).
- [x] 22. Write the tests (0003 §2.4):
  - watertight, and volume equal to `dx·dy·dz` within 1e-9 relative
  - NaN, ±∞, 0, −0, negative, subnormal, and huge inputs return `Err` without a panic, with abort-capable cases run in a child process (the `run_case_isolated` pattern)
  - add the `proptest` property test now; it becomes mandatory before the API grows past `make_box`
- [x] 23. Carry the measurement-review should-fixes into the real test harness: `brep_volume` preferred for correctness, and an abort after a row is emitted must count as a failure (`measurement-review.md` H1–H3).
- [x] 24. Document angle parameters in radians, with conversion done in `cad-doc` (N2). Nothing in the hello cube uses angles yet, so this sets the convention.

### 1.23 `cad-render` mesh viewport (graphics-engineer)
- [ ] 25. Use one render thread per viewport, owned by `cad-render` (0002, "Threading model"):
  - it owns `Device`, `Queue`, `Surface`, the pipelines, and the GPU meshes
  - commands arrive on a `std::sync::mpsc` channel: `Resize { width_px, height_px, scale }`, `Camera`, `SetScene(Arc<SceneMeshes>)`, `Theme`, `Pick { x, y, reply }`, and `Shutdown`
  - presentation uses `PresentMode::Fifo`
  - the thread blocks when idle, so no input and no animation means zero frames
- [ ] 26. Surface creation through `SurfaceTargetUnsafe::CoreAnimationLayer` is the single `unsafe` block, with a `// SAFETY:` comment. Expose it as a `pub unsafe fn` with a `# Safety` doc (0002 step 2; S1).
- [ ] 27. The public API exposes no GPUI or AppKit types: a layer handle and plain messages go in, and results come back over a std channel or a `Send` callback (0002:102; N5).
- [ ] 28. Support an offscreen target (no surface) for the center-pixel test, and skip the test cleanly when no adapter is available (1.23 acceptance).
- [ ] 29. Upload `cad-kernel::Mesh` and render it with a depth buffer and simple lighting. Use a fixed or auto-rotating camera (1.23).

### 1.24 `cad-app` hello cube (graphics-engineer and ui-designer)
- [ ] 30. Create a layer-hosting `NSView` with a `CAMetalLayer`, wrap it in `gpui::NativeView::new` in the center column, and have a GPUI `canvas` send device-pixel bounds as `Resize` messages (0002, "Viewport integration", steps 1 and 3).
- [ ] 31. Put a transparent `.occlude()` overlay over the viewport to take all of its input. Self-test that an orbit drag doesn't leak into the panels and that a panel drag doesn't orbit (0002 step 4).
- [ ] 32. Call `NativeView::set_background` with the theme's viewport background (0002 step 6).
- [ ] 33. Request GPUI frames only when the UI changes. Viewport animation must not cause GPUI frames (0002, "Threading model").
- [ ] 34. Shut down in this order: send `Shutdown`, join the render thread, then release the `NSView`. This upholds the item 26 `# Safety` contract (0002 step 2; S1).
- [ ] 35. Build a thin `ui::widgets` wrapper module between the screens and gpui-component from day one (0002, "Churn and size").
- [ ] 36. Light and dark themes follow the system, using placeholder semantic tokens until `design-system.md` exists in Phase 2 (CLAUDE.md; 1.24).
- [ ] 37. Run `make_box` and `tessellate` on a worker thread, never on the main or render thread, and hand the result over as an `Arc` mesh (0002, "Geometry work").

### 1.25 CI for the real stack (rust-architect)
- [x] 38. Every workflow that builds `cad-kernel` runs `scripts/fetch-occt.sh` before `cargo`. That includes the `check` job, and `spikes.yml` if it builds cadrum (0003 §1).
- [x] 39. Add a CI step that fails if the build log contains `Downloading prebuilt OCCT from https` (0003 §1).
- [x] 40. Cache `third_party/occt/<release-name>/` with `actions/cache`, keyed on `hashFiles('third_party/occt/SHA256SUMS')`, and keep `Swatinem/rust-cache` for the target dir (0003 §6).
- [x] 41. Add a CI check that `cargo tree --invert cadrum` lists only `cad-kernel` (0003 §3).
- [ ] 42. Mirror the verified tarball (same hash) on a release in our repository, and make the fetch script fall back to it (0003 §1, "Mirror"). **Mirror: deferred, needs user approval** (1.25): nothing is published; the script falls back only when `OCCT_MIRROR_URL` is set and otherwise fails with a clear message.
- [x] 43. Record the cached CI time, and keep the `licenses` job green (0003 §6; 1.25 acceptance).
- [x] 44. Confirm that `runtime_shaders` avoids the Metal Toolchain on `macos-latest`. If not, add `xcodebuild -downloadComponent MetalToolchain` (0002 Risks).
- [ ] 45. (Not done in 1.25; optional.) Optionally, add a `workflow_dispatch` job that exercises the `source` escape hatch with a sha256-verified `CADRUM_SOURCE_URL` (0003 §1, "Escape hatch").
- [x] 46. Set `timeout-minutes` and a re-run policy for macOS runner-acquisition failures (N8).

**Total: 46 checklist items** (1.21: 16, 1.22: 8, 1.23: 5, 1.24: 8, 1.25: 9).

### Deferred beyond 1.25 (listed so they aren't lost)
- **1.26:**
  - measure precompiled Metal shaders, and switch release builds to them only if they save at least 20 ms (0002)
  - track binary size and compressed download size in `perf-log.md` (0002, 0003 §5)
- **Phase 2:** the accessibility-tree test, text golden images, look items, the contrast token test, the live-resize and off-main-thread `CAMetalLayer` reconfiguration check, and the upgrade policy (0002).
- **Phase 4:** the sparse `faer` port and entry criteria E1–E12; per-constraint residuals in a non-converged report (S4); end-to-end drag latency (N6); a decision on the `app → sketch` edge (0004).
- **Phase 5:**
  - the cadrum fork with `Generated`, edge and vertex history, and `Result`-returning constructors, as an entry criterion (0003 §4)
  - the fillet `source` definition (N1)
  - a `cargo-fuzz` target (0003 §2.4)
  - an OCCT thread-safety test before parallel rebuilds (0003 Risks)
- **Phase 7:** the file format in `cad-doc`, with BLAKE3 for the cache hash (0005).
- **Phase 8:** process isolation for AI-driven kernel ops (0003 §2.5).
- **Release:**
  - `README.md` with the Open CASCADE notice (N9)
  - the full `THIRD_PARTY_NOTICES.md`, including the verbatim `faer` BSD notices and the Lucide ISC and MIT texts
  - `LICENSE_LGPL_21.txt` and `OCCT_LGPL_EXCEPTION.txt` in the `.app`
  - the OCCT `V8_0_2` source plus cadrum's patches attached to each release
  - the relink section of `BUILDING.md`
  - no App Store distribution without legal review (0003, 0006)

## 7. Verdict
**APPROVE.** ADRs 0002–0006 agree with each other and with ADR 0001's layering. Each one follows from its evidence doc, and every number I spot-checked matches its source. The license policy has been verified against every chosen stack. There are no blockers. The six should-fix items are either fixed here (S6) or assigned to specific tasks (S1, S2, S3, and S5 to tasks 1.21–1.23; S4 to Phase 4). ADRs 0002–0006 are set to `Accepted (2026-12-14)`.
