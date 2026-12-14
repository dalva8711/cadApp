# Phase 1: Technical spikes and key decisions (detailed plan)

- **Status:** Draft
- **Date:** 2026-12-13
- **Source:** `docs/PLAN.md` § Phase 1

## Questions for the user (answer before starting)
1. **Project license.** Our default is to keep **MIT OR Apache-2.0** and switch to **GPL-3.0-or-later** only if a chosen dependency requires it. For example, OCCT is LGPL, which works with a permissive app, while Slint's GPLv3 option would force GPL. Is that OK? (yes/no)

Assumptions you can override with a word: spike code is committed under `spikes/` for reproducibility and deleted once Phase 2 ends. Benchmarks run on the dev machine (Apple M4, macOS 27) and on GitHub `macos-latest`, which is free because the repo is public.

### Answers already collected (2026-12-13)
| # | Topic | Answer |
|---|---|---|
| 1 | License | cadApp is **free and open source**. Copyleft dependencies (GPL or LGPL) are acceptable, but every ADR must state each dependency's license and what it obliges us to do. The workspace currently declares `MIT OR Apache-2.0`, and some choices may force a change (task 1.19). |
| 2 | Geometry kernel | "Do some research; let research drive the decision." There's no bias toward pure Rust. The decision follows from a rigorous bake-off (tasks 1.4–1.10). |
| 3 | UI look | Apple-like, but **not too minimal**. Tools must be quick to reach: a visible toolbar, an inspector, and keyboard shortcuts, not tools buried in menus. This is a weighted criterion in the UI rubric. |

## Goal and exit check
Make the four expensive-to-reverse decisions with measured evidence, then prove they work together.

**Exit check (measurable):**
- [ ] **ADR 0002 (UI framework)**, **0003 (geometry kernel)**, **0004 (sketch solver)**, and **0005 (project file format)** are written, set to `Accepted`, and merged to `main`. Each one cites its evidence doc and states the license obligations of every dependency it adds.
- [ ] **ADR 0006 (project license)** is accepted, and `Cargo.toml` `license` matches it.
- [ ] **Hello cube:** `cargo run -p cad-app --release` opens a window in the chosen UI that has a toolbar and an embedded wgpu viewport. The viewport shows a box built by the chosen kernel, tessellated through `cad-kernel`, and drawn by `cad-render`. It runs at ≥ 60 fps at 1440×900 and supports light and dark themes.
- [ ] CI is green on `main` with the real kernel and UI dependencies. fmt, clippy `-D warnings`, and tests all pass.
- [ ] `docs/perf-log.md` exists with a baseline covering cold start, binary size, idle CPU, and clean and CI build times.

## Approach

### Principles
- **Evidence over opinion.** Every spike has a weighted rubric (scores 0–5 per criterion × weight), **hard gates** that eliminate a candidate outright, and a **time-box**. When a candidate runs out its time-box, it gets scored on what was achieved. A time-out counts as evidence.
- **Risky work first.** The tasks with the greatest power to eliminate candidates run first: GPUI viewport embedding, the OCCT build on macOS and CI, and wgpu version alignment. Their results can prune whole branches before we invest in mock screens.
- **Spikes are throwaway.** All spike code lives in `spikes/<name>/`, with each spike as its own Cargo project (each `Cargo.toml` has an empty `[workspace]` table, and the root `Cargo.toml` gets `exclude = ["spikes"]`). Spike dependencies never touch `crates/` or `Cargo.lock`. Spike code is exempt from the workspace lint and fmt gates and is **not** maintained. Code review for spikes covers only the **measurement and correctness-checking code**, because a wrong volume check or timer would corrupt the decision. Only the hello cube (tasks 1.21–1.25) goes into `crates/` under the full task workflow.
- **Verify facts first.** Every implementation task starts by checking the current API through Context7, docs.rs, or the crate repo. The versions listed under "Research inputs" were verified on 2026-12-13 but must be re-checked when a task starts.
- **Look ahead to later phases.** Each rubric includes criteria that matter later:
  - **Phase 5:** deterministic rebuilds, and topological naming, meaning whether we can track which faces and edges came from which input.
  - **Phase 6:** mass properties and watertight meshes.
  - **Phase 8:** typed and recoverable failures, and AI tool calls that can't crash the app.
- **Git.** Commit and push to `origin/main` **after each completed task** (the user wants git history to track progress). Use one commit per task with a message prefixed by the task number, for example `1.5: truck kernel benchmark`.

### Research inputs (verified 2026-12-13)
- **UI:**
  - `gpui` 0.3.0 (Apache-2.0) renders natively through Metal on macOS. `gpui-component` 0.13.0 (Apache-2.0) supplies the styled components.
  - `iced` 0.14.0 (MIT) has a `shader` widget whose `prepare` and `render` methods receive the wgpu `Device`, `Queue`, and `CommandEncoder`.
  - Slint 1.19.1 (GPLv3, royalty-free, or commercial) supports wgpu through `unstable-wgpu-30`, pinned to **wgpu 30**.
  - `egui` 0.38.0 is the fallback.
  - The latest `wgpu` is 31.0.1.
  - Tauri is **dropped**: a web UI with a native wgpu viewport adds a second rendering stack and works against the < 1 s cold start goal. egui is only built if two of the three main candidates fail a gate.
- **Kernel:**
  - **truck:** `truck-modeling` 0.6.0 and `truck-shapeops` 0.4.0 (Apache-2.0). Booleans, `simple_fillet`, and `fillet_with_side` all return `Option`. Meshes need `put_together_same_attrs` to come out closed.
  - **monstertruck** 0.4.3 (Apache-2.0) adds shape healing.
  - **OCCT** is LGPL-2.1 with an exception. It can be reached through `opencascade`/`opencascade-sys` 0.3.0 (LGPL-2.1) or `cadrum` 0.9.3 (MIT wrapper, static headless OCCT).
  - **Fornjot is eliminated** because its repo is archived.
- **Solver:** the candidates are a custom Newton or Levenberg–Marquardt solver, FreeCAD's planegcs (LGPL), and SolveSpace's `libslvs` (GPLv3). Any maintained Rust constraint-solver crate found by searching crates.io and GitHub also qualifies. **The engineer must verify that each one exists and is maintained**, and nothing may be planned around a remembered crate name.

### Spike A: UI framework → ADR 0002 (time-box: 3.5 days total)
**Mock screen** (identical in every candidate, 1440×900): a **toolbar** with at least 8 tool buttons (icon and tooltip) plus a segmented control; a **left sidebar** with a 10-item tree list; a **right inspector** with 4 numeric fields showing mm units, one of them with drag-to-scrub; a **light/dark toggle** that also follows the system setting; **keyboard shortcuts** for at least 3 tools plus ⌘K, which opens a stub palette; and a **center wgpu viewport** showing a rotating, lit cube with depth.

| Criterion | Weight | How it's measured |
|---|---|---|
| Apple look **with fast tool access** | 25 | The ui-designer scores light and dark screenshots against the design brief, covering typography, spacing, materials and blur, motion, and whether tools are visible and one click or key away. The scoring is blind: screenshots are labelled A, B, and C. |
| Viewport embedding | 20 | The mechanism used (shared texture, `shader` widget, or underlay), the lines of glue code, fps at 1440×900, resize behavior, any added latency or copies, and correct input handling (orbit drag doesn't leak into the UI) |
| Text rendering quality | 10 | Side-by-side 2× zoom crops at 11, 13, and 17 pt, compared with native AppKit text for hinting, weight, and kerning |
| Accessibility | 10 | Whether VoiceOver reads the toolbar buttons and numeric fields, whether there's full keyboard focus traversal, and whether it uses AccessKit or native accessibility. **Verify the actual state for each framework.** |
| Docs, maturity, and ecosystem | 10 | Release cadence, breaking-change history, docs quality, component coverage, and bus factor |
| Cold start | 8 | Median of 10 runs from `exec` to the first presented frame with the cube (a timestamp is logged on first present), on a release build after one warm-up run |
| Release binary size | 5 | Stripped, with thin LTO and the same profile as the workspace |
| Idle CPU | 5 | Mean `%CPU` over 30 s with the window focused and the cube **paused**. It should be close to 0, which tests whether the framework redraws on demand. |
| wgpu version alignment | 5 | Whether it can share our wgpu version (31.x) or forces a pin (Slint forces 30), and how quickly it has historically followed wgpu releases |
| License | 2 | The obligations it places on cadApp |

**Hard gates:** the embedded viewport reaches ≥ 60 fps; cold start is < 1 s; both themes are achievable; and there's no unresolvable wgpu version conflict with the kernel spike's mesh path.
Results go in `docs/specs/ui-spike-results.md`.

### Spike B: geometry kernel → ADR 0003 (time-box: 4 days total)
Use one **shared harness** (`spikes/kernel-bench/common`) that is kernel-agnostic. It takes a triangle mesh and computes the **signed volume** (divergence theorem), the **watertight/manifold** status (every edge shared by exactly 2 triangles with consistent orientation), and the bounding box. Each kernel adapter outputs one JSON row per case.

**Reference operations.** Base box `a×b×c = 40×30×20` mm unless noted. Volumes are checked against the analytic value with a relative tolerance of **1e-3**, at a tessellation chordal tolerance of 0.01 mm.

| # | Case | Analytic volume / check |
|---|---|---|
| K1 | Box with all 12 edges filleted, r = 3 | `(a-2r)(b-2r)(c-2r) + 2r[(a-2r)(b-2r)+(b-2r)(c-2r)+(a-2r)(c-2r)] + πr²[(a-2r)+(b-2r)+(c-2r)] + 4/3·πr³` |
| K2 | Through-hole: box minus a cylinder R = 5 along c | `abc − πR²c` |
| K3 | Fillet after boolean: K2, then fillet the top hole edge r = 1 | `V(K2) − 2π(R + r − x̄)·r²(1 − π/4)`, with `x̄ = r / (6(1 − π/4))` (Pappus) |
| K4 | Shell: top face removed, 2 mm walls | `abc − (a−2t)(b−2t)(c−t)` |
| K5 | Chamfer of the 4 edges parallel to c, d = 2 | `abc − 4·(d²/2)·c` |
| K6 | Revolve a rectangle r ∈ [5, 10], h = 20, through 360° and 90° | `π(r₂²−r₁²)h` and a quarter of that |
| K7 | Linear pattern: 5 × Ø4 through-holes | `abc − 5πR²c` |
| K8 | Fillet edges meeting at a vertex: an L-bracket with both convex edges and the concave inner edge filleted, plus 3 edges at one corner | No closed form: the result must be watertight, the volume must fall within analytic bounds, and the face count must be as expected |
| K9 | STEP round trip: export K1 and K3, reimport them, and also import the **other** kernel's STEP | Volume within 1e-3, and the face count is unchanged |
| K10 | Determinism: run K1–K8 twice | Identical volume (within 1e-9) and the same face and edge counts |
| K11 | Failure behavior: a degenerate fillet (r larger than the edge allows) and a coplanar boolean | Returns an error or `None`. **Any panic or abort is a hard fail** (OCCT exceptions must not cross FFI as an abort). |

Also record:
- the time per case (median of 5)
- the tessellation time and triangle count
- whether face and edge **provenance** is available (for example, OCCT `BRepTools_History` and the truck equivalent, which needs verifying), since topological naming is needed in Phase 5
- the release binary size delta of the adapter
- the clean build time locally and on CI
- CI cache behavior
- the number of build steps a new contributor must perform

| Criterion | Weight |
|---|---|
| Robustness (success rate on K1–K8 and K11) | 30 |
| Correctness (volume error, watertight meshes, K9 and K10) | 15 |
| Feature coverage and the path to Phase 5 (fillet variants, shell, draft, STEP, provenance and history) | 15 |
| Build friction on macOS and CI (clean build time, toolchain needs, caching) | 10 |
| API ergonomics and maintenance health (activity, bus factor, error types) | 10 |
| Performance (operation and tessellation time) | 10 |
| Binary size | 5 |
| License obligations | 5 |

**Hard gates:**
- K1, K2, K4, and K11 pass.
- It builds from clean on GitHub `macos-latest` in **< 30 min** uncached and **< 5 min** cached.
- The added binary size keeps the app download realistic against the ~50 MB target (note it if not).

Results go in **`docs/specs/kernel-benchmark.md`** (method, cases, raw table, scores). The ADR must follow from this table. If no candidate passes all gates, the ADR records the best option plus a mitigation plan, and we tell the user before continuing.

### Spike C: sketch solver → ADR 0004 (time-box: 2 days total)
Use shared test sketches in JSON so every candidate solves identical inputs:
- **S1:** a fully constrained bracket profile (lines, arcs, tangents, dimensions, DOF = 0)
- **S2:** a sketch with 60+ constraints
- **S3:** a drag path of 200 steps on a point in an under-constrained sketch
- **S4:** an over-constrained sketch (a redundant constraint and a conflicting one)
- **S5:** an under-constrained sketch with known DOF = 3

| Criterion | Weight | Measure |
|---|---|---|
| Correctness and robustness | 30 | Convergence rate on S1, S2, and S5 at a residual of 1e-9, with no NaNs |
| Drag performance and stability | 20 | **p95 < 8 ms per drag update** on S2 and S3 (hard gate), and no flips: non-dragged entities never jump more than 1 mm between steps |
| Diagnostics | 20 | Correct DOF count (S5), and whether it identifies the specific redundant or conflicting constraints (S4). This drives the Phase 4 blue/black display and Phase 8 AI feedback. |
| Integration cost | 15 | Lines of FFI, C++ toolchain needs, and `unsafe` surface |
| License and maintenance | 15 | planegcs is LGPL and libslvs is GPLv3, so record what each obliges us to do |

Results go in `docs/specs/sketch-solver-benchmark.md`.

### Spike D: file format → ADR 0005 (time-box: 0.5 day)
This is decided by analysis plus a tiny serde prototype. The proposed starting point, which the ADR may change:
- **Container:** a `.cad` zip holding `document.json` (the source of truth: feature history, parameters, sketches, and stable entity IDs), `meta.json` (`schema_version` and app version), an optional `cache/mesh.bin` (always regenerable, never trusted), and `thumbnail.png`.
- **JSON vs RON:** JSON is the default because it's universal, matches the Phase 8 tool schemas, and has the best tooling. RON stays as an alternative.
- **Diffability:** pretty-printed output with stable key order and stable IDs, plus a documented `git diff` textconv.
- **Versioning:** a `schema_version` integer with a chain of `migrate_vN_to_vN+1` steps, and a forward-compatibility policy (refuse newer major versions, preserve unknown fields).
- **Constraints:**
  - The format must store references to faces and edges through **persistent IDs**, not kernel indices. This is the topological naming hook for Phase 5.
  - The format must stay kernel-agnostic.

### Hello cube (after ADRs 0002–0005)
Build the real code in `crates/`, following ADR 0001 layering:
1. `cad-kernel` exposes `make_box` and `tessellate`, returning a kernel-agnostic `Mesh` type. The kernel's own types never leak out of `cad-kernel`.
2. `cad-render` draws a `Mesh` with wgpu.
3. `cad-app` hosts the chosen UI with a toolbar and the viewport.

## Risks
| Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|
| GPUI can't host our wgpu viewport cleanly, because it renders through Metal and has no documented external-texture path | High | High | Task 1.3 runs first with a 4 h time-box. Try in order: (a) wgpu Metal-backend texture shared through IOSurface into a GPUI surface, then (b) a CPU readback into an image as a correctness-only fallback. If only (b) works, GPUI fails the viewport gate. |
| OCCT build breaks or is very slow on macOS or CI (C++ toolchain, CMake, a 20–40 min build) | Med | High | Task 1.4 runs first. Try both `opencascade-sys` and `cadrum`, cache the build in CI (`rust-cache` plus a target-dir cache), and measure uncached CI time on a `workflow_dispatch` workflow. |
| wgpu version conflicts (Slint is pinned to wgpu 30; iced and GPUI may pin other versions) | High | Med | Record each framework's wgpu version in task 1.2. The hello cube adopts **the UI framework's wgpu version** for `cad-render`. `cargo tree -d` must show a single wgpu in the hello cube. |
| truck fillets or booleans return `None` on ordinary cases (K1, K3, K8) | Med | High | This is exactly what the benchmark measures. Also try monstertruck's healing (task 1.7). Failures are recorded as data, not worked around. |
| OCCT C++ exceptions abort the process through FFI | Med | High | Case K11. Each wrapper must catch exceptions at the boundary, and this is checked explicitly. Any abort fails the hard gate. |
| OCCT pushes the binary well beyond the ~50 MB download target | Med | Med | Measure the static and stripped size delta. Note whether OCCT modules can be trimmed (only the modeling, mesh, and STEP toolkits). |
| An LGPL or GPL dependency conflicts with our license | Low | Med | ADR 0006 is written after ADRs 0002–0004. The user has already accepted copyleft dependencies. |
| No maintained Rust solver crate exists, and the C++ solvers are heavy | Med | Low | The custom solver is always built (task 1.15), so we keep a fallback. |
| The spikes overrun their time-boxes | Med | Med | Hard time-boxes per task. A time-out gets scored as-is, and an overrun of more than 25% on any spike is reported to the user. |
| Topological naming is ignored now and becomes painful in Phase 5 | Med | High | Provenance is a kernel rubric criterion, and ADR 0005 requires persistent IDs. The full design comes in a Phase 5 spec. |

## Out of scope
- Real sketching UI, features, or the history timeline (Phases 4–5); the design system and real components (Phase 2); camera controls, picking, and edges (Phase 3).
- AI and Claude integration (Phase 8).
- Implementing save and open in the app. Phase 1 only produces the ADR and a prototype; the real implementation comes in Phase 7.
- Windows and Linux builds, signing, and packaging.
- Polishing spike code, and Tauri or web UI evaluation.

## Tasks
Owners come from `.claude/agents/`. Spike tasks follow a reduced workflow (implementer, then code-reviewer on the measurement code). Tasks in `crates/` follow the full CLAUDE.md workflow. **Commit and push after each completed task.** Tracks A–D can run in parallel once the risk gates (1.3 and 1.4) have reported.

### Setup
- [ ] **1.1 CI housekeeping** (owner: rust-architect, with docs-keeper for the doc updates)
  - Bump `actions/checkout@v4` to the current major version in `.github/workflows/ci.yml`. Verify the current version on the actions/checkout releases page, since Node 20 is deprecated.
  - Update `PLAN.md` (Phase 0 note) and `PROGRESS.md` to record that CI went green on 2026-12-14 (run 49197402239).
  - Acceptance: CI is green on the push, with no Node 20 deprecation warning in the run log.
- [ ] **1.2 Spikes scaffold and version census** (owner: rust-architect)
  - Create `spikes/README.md`, which states that the code is throwaway, lists each spike's purpose, and gives the run commands. Add `exclude = ["spikes"]` to the root `Cargo.toml`.
  - Add `.github/workflows/spikes.yml` (`workflow_dispatch` only) to build selected spikes on `macos-latest`.
  - Record each UI framework's wgpu version and each kernel wrapper's toolchain needs in `spikes/README.md`.
  - Acceptance: `cargo build --workspace` is unaffected, and a hello-world spike builds standalone.

### Risk gates first
- [ ] **1.3 GPUI viewport embedding** (owner: graphics-engineer; time-box: 4 h)
  - Get a wgpu-rendered rotating cube showing inside a GPUI window.
  - Acceptance: a written result in `docs/specs/ui-spike-results.md` covering the mechanism used, fps, whether there's a copy per frame, and pass or fail against the viewport gate.
- [ ] **1.4 OCCT build smoke test** (owner: geometry-engineer; time-box: 4 h)
  - Build a box-and-fillet example with `opencascade` 0.3.0 and with `cadrum` 0.9.3, locally and through `spikes.yml`.
  - Acceptance: clean and cached build times (local and CI), the required toolchain, and the binary size delta are recorded in `kernel-benchmark.md`, along with which wrappers are viable.

### Track B: kernel bake-off
- [ ] **1.5 Benchmark harness and spec** (owner: geometry-engineer; test-engineer reviews the checks)
  - Build `spikes/kernel-bench/common` (signed volume, watertightness check, JSON rows), and write the method and cases K1–K11 into `docs/specs/kernel-benchmark.md`.
  - Acceptance: the harness unit tests pass on a hand-built cube and tetrahedron (exact volume, watertight) and on a cube with a deleted triangle (not watertight).
- [ ] **1.6 truck adapter: K1–K6** (owner: geometry-engineer; time-box: 4 h)
  - Acceptance: one JSON row per case, with a pass, fail, or `None` reason.
- [ ] **1.7 truck adapter: K7–K11, plus monstertruck on any failed cases** (owner: geometry-engineer; time-box: 4 h, with monstertruck capped at 2 h)
  - Acceptance: the full truck results table is filled in, and monstertruck results are recorded for the cases truck failed.
- [ ] **1.8 OCCT adapter: K1–K6** (owner: geometry-engineer; time-box: 4 h)
  - Use the better wrapper from task 1.4.
  - Acceptance: one JSON row per case.
- [ ] **1.9 OCCT adapter: K7–K11, plus provenance** (owner: geometry-engineer; time-box: 4 h)
  - Acceptance: the full results table is filled in, including the cross-kernel STEP import in K9 and the provenance notes.
- [ ] **1.10 Kernel scoring and ADR 0003** (owner: rust-architect, with geometry-engineer)
  - Acceptance: `kernel-benchmark.md` has the raw tables, the weighted scores, and the gate results. ADR 0003 states the decision, the dependency licenses and their obligations, and what would make us revisit it. code-reviewer has checked the harness math.

### Track A: UI bake-off
- [ ] **1.11a iced viewport and mock screen** (owner: graphics-engineer for the viewport, ui-designer for the screen; time-box: 4 h)
  - Use the `shader` widget for the cube.
  - Acceptance: the mock screen spec is met, and light and dark screenshots are captured.
- [ ] **1.11b Slint viewport and mock screen** (owners and time-box as 1.11a)
  - Use `unstable-wgpu-30` with an underlay or `Image::try_from(wgpu::Texture)`.
  - Acceptance: as 1.11a.
- [ ] **1.11c GPUI and gpui-component mock screen** (owners and time-box as 1.11a)
  - Only if task 1.3 passed. If it failed, record GPUI as eliminated.
  - Acceptance: as 1.11a.
- [ ] **1.11d egui fallback** (owners as 1.11a; time-box: 3 h)
  - **Conditional:** only if two or more candidates fail a gate.
- [ ] **1.12 UI measurements** (owner: performance-auditor)
  - Measure cold start, binary size, idle CPU, and fps for every surviving candidate using the protocol above.
  - Acceptance: a numbers table in `ui-spike-results.md`, with scripts saved in `spikes/ui/measure/`.
- [ ] **1.13 Blind design scoring** (owner: ui-designer)
  - Score the look and tool access, text rendering, and accessibility (with a VoiceOver check) for each candidate.
  - Acceptance: scores with a short rationale per criterion and annotated screenshots.
- [ ] **1.14 UI scoring and ADR 0002** (owner: rust-architect)
  - Acceptance: the weighted totals and gates are in `ui-spike-results.md`. ADR 0002 records the decision, licenses and obligations, the **wgpu version we commit to**, and the conditions for revisiting it.

### Track C: sketch solver
- [ ] **1.15 Solver survey and custom LM prototype** (owner: geometry-engineer; time-box: 4 h)
  - Verify which Rust crates and C/C++ solvers exist, and record their license and maintenance status.
  - Build a custom Levenberg–Marquardt solver with DOF analysis through Jacobian rank (SVD) that solves S1–S5.
  - Acceptance: the survey table is written, and the custom solver results for S1–S5 are recorded in `sketch-solver-benchmark.md`.
- [ ] **1.16 Wrapped-solver prototype** (owner: geometry-engineer; time-box: 4 h)
  - Wrap planegcs, or libslvs if that's easier to build, plus the best Rust crate from the survey if one exists. Run them on S1–S5.
  - Acceptance: a results row for each candidate.
- [ ] **1.17 Solver scoring and ADR 0004** (owner: rust-architect, with geometry-engineer)
  - Acceptance: weighted scores, a p95 drag time below 8 ms for the chosen solver, and an ADR that includes licenses and obligations. code-reviewer has checked the timing and DOF test code.

### Track D: file format
- [ ] **1.18 File-format prototype and ADR 0005** (owner: rust-architect)
  - Build a serde prototype in `spikes/file-format`: a zip round trip, a v1→v2 migration test, a check that unknown fields are preserved, and the load time for a synthetic document with 1,000 features.
  - Acceptance: ADR 0005 covers the container, encoding, versioning and migration policy, persistent-ID references, and diffability, and the prototype numbers are quoted in it.

### Decisions wrap-up
- [ ] **1.19 License ADR 0006** (owner: rust-architect)
  - Depends on: 1.10, 1.14, 1.17
  - Choose the project license given the chosen dependencies (keep `MIT OR Apache-2.0` unless one forces GPL-3.0-or-later). Update `Cargo.toml` and add `LICENSE` files. Add `deny.toml` with a `cargo deny check licenses` step to CI.
  - Acceptance: the ADR is accepted, and the license check is green in CI.
- [ ] **1.20 ADR review** (owner: code-reviewer)
  - Depends on: 1.10, 1.14, 1.17, 1.18, 1.19
  - Check that ADRs 0002–0006 are consistent with each other and with ADR 0001. In particular, every chosen dependency must sit in the correct crate and none may point upward.
  - Acceptance: approved, and the ADRs are set to Accepted. Then commit and push.

### Hello cube (full workflow, in `crates/`)
- [ ] **1.21 Wire dependencies** (owner: rust-architect)
  - Depends on: 1.20
  - Add the kernel to `cad-kernel`, the pinned wgpu version to `cad-render`, and the UI framework to `cad-app`. Update ADR 0001 if needed.
  - Acceptance: `cargo tree -d` shows a single wgpu, and the build is green.
- [ ] **1.22 `cad-kernel` box and tessellation** (owner: geometry-engineer, then test-engineer)
  - Implement `make_box(dx, dy, dz) -> Result<Solid, KernelError>` and `tessellate(&Solid, tol) -> Result<Mesh, KernelError>`, with a kernel-agnostic `Mesh` type (positions, normals, `u32` indices).
  - Acceptance: tests show the mesh is watertight and the volume equals `dx·dy·dz` within 1e-9 relative, and that invalid sizes return an error without panicking.
- [ ] **1.23 `cad-render` mesh viewport** (owner: graphics-engineer, then test-engineer)
  - Build a `Mesh` upload, a depth buffer, simple lighting, and a fixed or auto-rotating camera.
  - Acceptance: an offscreen render test checks that the center pixel isn't the clear color. The test is skipped cleanly if no adapter is available.
- [ ] **1.24 `cad-app` hello cube** (owner: graphics-engineer for the viewport, ui-designer for the shell; then code-reviewer and ui-designer review)
  - Build the window with a toolbar stub and light/dark following the system, and show the box from 1.22 in the viewport from 1.23.
  - Acceptance: the exit-check hello-cube item passes (≥ 60 fps at 1440×900, both themes).
- [ ] **1.25 CI for the real stack** (owner: rust-architect)
  - Add CI caching for the kernel build if needed.
  - Acceptance: CI is green on `main` with fmt, clippy `-D warnings`, tests, and the license check, with the cached run time recorded.

### Close-out
- [ ] **1.26 Performance baseline** (owner: performance-auditor)
  - Create `docs/perf-log.md` with the hello cube's cold start (median of 10), release binary size, idle CPU, fps, and clean, incremental, and CI build times, measured against the design-brief targets.
- [ ] **1.27 Phase review** (owner: code-reviewer)
  - Review the whole phase diff in `crates/` and CI, and check the exit check.
  - Acceptance: approved.
- [ ] **1.28 Phase summary** (owner: docs-keeper)
  - Write the phase summary in `PROGRESS.md`, mark Phase 1 done in `PLAN.md`, set this plan's status to Done, and add the new ADRs and specs plus `perf-log.md` and `spikes/` to the `docs/README.md` index.
  - Acceptance: every exit-check box above is ticked with links to its evidence.

**Estimated duration:** about 9–11 working days. Tracks A, B, and C run in parallel after task 1.4; the hello cube and close-out take about 2 days.
