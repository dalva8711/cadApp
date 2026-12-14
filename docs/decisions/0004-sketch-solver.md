# 0004: Sketch constraint solver

- **Status:** Accepted (2026-12-14, after the task 1.20 review: [`docs/specs/adr-review.md`](../specs/adr-review.md)). code-reviewer's check of the spike's timing and DOF test code, required by task 1.17, is done: [`measurement-review.md`](../specs/measurement-review.md) (no blockers).
- **Date:** 2026-12-13
- **Phase:** 1 (task 1.17). Implemented before Phase 4 begins; see [Phase 4 entry criteria](../specs/sketch-solver-benchmark.md#scaling-plan--phase-4-entry-criteria).
- **Evidence:** [`docs/specs/sketch-solver-benchmark.md`](../specs/sketch-solver-benchmark.md) (Spike C, tasks 1.15–1.16). Spike code: `spikes/solver/`.

## Context
Phase 4 sketching needs a 2D geometric constraint solver that:

- converges reliably (residual < 1e-9, never NaN) on real profiles: lines, arcs, circles, tangents, dimensions;
- stays interactive while dragging: **p95 < 8 ms per drag update**, and geometry that is not being dragged never jumps more than 1 mm between steps;
- reports **structure**, not just a solution: the degrees of freedom (DOF), which geometry is still free (Phase 4 shows it in blue, fully constrained geometry in black or white), and *which* constraints are redundant or conflicting. Phase 8 relies on this so the AI agent can be told "constraint `c42` conflicts with `c7`, `c9`" and fix its own mistakes;
- never panics on input from the user or from AI tool calls (CLAUDE.md);
- fits ADR 0001 (it lives in `cad-sketch`, which may not depend on anything above it) and the project license (`MIT OR Apache-2.0` unless a dependency forces otherwise; copyleft is acceptable when its obligations are recorded).

Sketches in later phases will be bigger than the spike cases. A realistic Phase 4 part can easily reach 300+ variables, so the spike also measured scaling at 460 and 920 variables.

## Options considered
All scores are from the benchmark's weighted rubric (each criterion scored 0–5, multiplied by its weight / 5).

1. **Custom Levenberg–Marquardt (LM) solver with a dense `nalgebra` backend, as prototyped.** Analytic Jacobian, rank-based DOF, redundancy and conflict identification, and two-mode drag. **Score 86.0.** It passes every rubric gate, but dense normal equations are O(n³) per iteration: drag p95 is **187 ms at 460 variables and 859 ms at 920**, so it fails the 8 ms gate somewhere between 92 and 460 variables. Not viable as-is.
2. **Option 1, with the linear algebra moved to sparse `faer` (chosen).** It keeps option 1's formulation, diagnostics, and drag behavior, and swaps the O(n³) dense solve for a sparse Cholesky. `ezpz` already shows that this backend runs LM at **2.4 ms drag p95 at 920 variables**. The cost is that we own about 600–800 lines of numerics plus the port.
3. **`ezpz` 0.2.29 (KittyCAD, MIT) as the engine.** **Score 79.5.** It is the fastest today (drag p95 0.25 / 0.04 ms on S2 / S3, 2.4 ms at 920 variables), pure Rust, and has no `unsafe` of its own. But it reports **no DOF count and no redundant/conflict identification** (on S4 it lists all 8 constraints violated by the least-squares compromise and still says `converged: true`). Diagnostics are 20% of the rubric and drive Phases 4 and 8. Its constraint model also differs from ours: no endpoint tangency, cross-product angles that are ambiguous by 180°, and an extra radius variable per arc. In projected drags it lags the target by 1.8 mm because it has no soft-target mode. It is pre-1.0, and its stock `Config` is too loose for our 1e-9 gate (S1 37/50).
4. **Hybrid: the `ezpz` engine plus our own diagnostics layer** (desk estimate, not benchmarked: about **77**). We would still have to write the analytic Jacobian and all of the diagnostics, so the only saving is the LM loop itself, which is the cheap part. In exchange, the diagnostics would analyze a different equation system from the one being solved, so the two could disagree; we would maintain two formulations; and the drag lag and 180° angle ambiguity would remain. It is rejected as the primary design, but kept as the **fallback** if the sparse port fails (see the trait below).
5. **planegcs (FreeCAD, LGPL-2.1).** Mature, with QR-based redundancy and conflict detection. It has no C API and no Rust bindings, and it needs Eigen, Boost.Graph, and patched-out FreeCAD `Base` headers. An FFI shim would be an estimated 400–800 lines, all `unsafe` at the boundary. Under LGPL static linking we would have to let users relink. Not prototyped, because a maintained MIT Rust option exists. Desk scores: integration about 1–2/5, license about 2/5.
6. **libslvs (SolveSpace, GPL-3.0).** It would force all of cadApp to GPL-3.0-or-later (phase-1 decision 4 rules this out unless unavoidable), and the `slvs` Rust wrapper (0.6.0, last release 2023) no longer builds. Not prototyped.
7. **Young crates** (`arael-sketch-solver`, `acs-solver`, `laman`, `cadr-constraints`, and others). Most have a single maintainer, few downloads, or a license problem (`ferrocad_sketch_solver` is LGPL, `brepkit-sketch` is AGPL). Not evaluated further.

### Weighted scores
| Criterion (weight) | Custom LM (dense, measured) | ezpz (measured) | Custom LM + sparse faer (projection, to be confirmed by the Phase 4 entry criteria) |
|---|---|---|---|
| Correctness and robustness (30) | 5 → 30 | 5 → 30 | 5 → 30 |
| Drag performance and stability (20) | 3 → 12 | 4.5 → 18 | 4.5 → 18 |
| Diagnostics (20) | 5 → 20 | 1.5 → 6 | 5 → 20 |
| Integration cost (15) | 4 → 12 | 4.5 → 13.5 | 3.5 → 10.5 (faer's compile time) |
| License and maintenance (15) | 4 → 12 | 4 → 12 | 4 → 12 |
| **Total** | **86.0** | **79.5** | **≈ 90.5** |

**Sensitivity.** The custom solver's 6.5-point lead comes entirely from diagnostics (+14), offset by drag (−6) and integration (−1.5). If the sparse port failed and the custom drag score fell to 1 at realistic sizes, the custom solver would total 78 and lose to ezpz. **The decision is therefore conditional on the sparse port**, which is why the port is a hard Phase 4 entry criterion and why the engine sits behind a trait with ezpz as the fallback.

### Hard-gate results (p95 < 8 ms per drag update on S2 and S3; no jump > 1 mm)
Measured under heavy contention (load average 64–71 on 10 cores), so these are upper bounds. 1,000 timed steps per case.

| | Custom S2 | Custom S3 | ezpz S2 | ezpz S3 |
|---|---|---|---|---|
| Drag p95 | **4.41 ms, PASS** (1.21 ms at load ~11) | **0.13 ms, PASS** | **0.25 ms, PASS** | **0.04 ms, PASS** |
| Max jump of non-dragged points | 0.380 mm, PASS | 0.284 mm (the analytic optimum), PASS | 0.279 mm, PASS | 0.254 mm, PASS |
| Steps failing the 1e-9 residual check | 0 | 0 | 0 | 0 |

**Scaling (not a rubric gate, but decisive):** the dense custom solver's drag p95 is **187 ms at 460 variables and 859 ms at 920 variables (S2×10), failing the gate**. ezpz on sparse faer stays at **3.0 ms and 2.4 ms**. This is a property of the linear-algebra backend, not of the LM design, and it is the reason for condition 1 below.

## Decision
**cadApp builds its own sketch solver in `cad-sketch`**, based on the Spike C prototype: Levenberg–Marquardt with an analytic Jacobian, rank-based DOF analysis, identification of redundant and conflicting constraints, and two-mode drag. Four conditions apply:

1. **Sparse backend before Phase 4.** The LM step uses **`faer` sparse Cholesky** with a fill-reducing ordering. The symbolic factorization is computed once per sketch structure (and once per drag session) and reused across iterations and drag steps. Diagnostics use dense column-pivoted QR from `faer`, run per connected component, only after structural or dimension edits and never per drag step. `nalgebra` is **not** carried over: one linear-algebra crate is enough. **Acceptance (gates):** drag p95 < 8 ms and diagnosis < 50 ms on the 920-variable S2×10 case, plus the remaining criteria in the benchmark spec's [Phase 4 entry criteria](../specs/sketch-solver-benchmark.md#scaling-plan--phase-4-entry-criteria).
2. **`ezpz` is a test-only reference oracle**: a `[dev-dependencies]` entry of `cad-sketch`, pinned to `=0.2.29`, used for differential tests and fuzzing of solved results. It never enters the shipped binary.
3. **A cadApp-owned `SketchSolver` trait** separates the numeric engine from the rest of the crate, so `ezpz` (or another engine) could become a fallback engine without changing `cad-doc` or the UI. **Diagnostics are not part of the engine trait.** They always run on our own analytic Jacobian, so the diagnostics contract below does not depend on which engine solves.
4. **Tangency at a shared endpoint is formulated as "perpendicular at the shared endpoint"**: for a line meeting an arc at a coincident point D, the equation is `dir(line) · (D − center) = 0`; for two arcs meeting at D, it is `(D − c₁) × (D − c₂) = 0`. The `dist(center, line) = r` form is used **only** when there is no shared endpoint. Combined with the coincidence it is singular: the Jacobian loses rank exactly at the solution, and with it the solver converged 0/100 on S1 and S2 (finding F1). The constraint compiler detects the shared endpoint automatically. The user's document still stores a plain "tangent" constraint, so this formulation choice does not affect the file format (ADR 0005).

### Crate placement (ADR 0001)
- Everything lives in **`cad-sketch`**: entities, constraint compilation, the engine, diagnostics, and drag.
- Runtime dependencies: `faer` (`default-features = false`, features `std` and `sparse-linalg`; no `rayon`, `rand`, or `npy`) and `thiserror`. Dev dependency: `ezpz = "=0.2.29"`.
- **No upward dependencies.** `cad-sketch` depends on no other workspace crate, no UI, no rendering, no AI, and no `serde`. Its only workspace dependent is `cad-doc` (`doc → sketch`), which maps document IDs (ADR 0005) to solver handles and maps diagnostics back to them. Drag reaches the UI through a thin `cad-doc` pass-through, because ADR 0001 has no `app → sketch` edge. If Phase 4 finds that awkward, adding the edge is still a downward dependency, but it requires amending ADR 0001.
- Errors are typed with `thiserror` (`SolveError`). There is no `unwrap()` or `expect()` on fallible paths, and nothing reachable from user or AI input may panic: inputs that are not finite, dangling references, and degenerate geometry such as zero-length lines return errors or a non-converged report.

### Public trait shape (sketch, not final)
```rust
/// A numeric engine. Ours (faer LM) is the default; an ezpz adapter could implement it as a fallback.
pub trait SketchSolver: Send {
    fn solve(&mut self, sketch: &Sketch, state: &mut State) -> Result<SolveReport, SolveError>;
    fn drag_begin(&mut self, sketch: &Sketch, state: &State, point: PointId) -> Result<DragMode, SolveError>;
    fn drag_step(&mut self, sketch: &Sketch, state: &mut State, target: [f64; 2]) -> Result<SolveReport, SolveError>;
    fn drag_end(&mut self);
}
/// Engine-independent structural analysis on our analytic Jacobian.
pub fn diagnose(sketch: &Sketch, state: &State) -> Result<Diagnostics, SolveError>;
pub struct SolveReport { pub converged: bool, pub iterations: u32, pub max_residual: f64 }
```
`DragMode` is `Fix` (the point has two free DOF, so it is pinned to the cursor) or `Project` (minimize `|F|² + (0.01·|p − target|)²`, then polish the hard constraints), chosen by a rank test at `drag_begin` (finding F3).

### Diagnostics contract (relied on by Phase 4 and Phase 8)
```rust
pub struct Diagnostics {
    pub dof: u32,                                  // n − rank(J); rigid-body motions count
    pub entities: Vec<(EntityId, Freedom)>,        // Freedom::Fixed → black/white, Freedom::Free → blue
    pub redundant: Vec<Dependency>,                // dependent but consistent: safe to delete
    pub conflicting: Vec<Dependency>,              // dependent and inconsistent: must change or delete
    pub solve: SolveReport,                        // state of the independent-subset solve used to classify
}
pub struct Dependency { pub constraint: ConstraintId, pub depends_on: Vec<ConstraintId> }
```
Guarantees:
1. **IDs, never rows.** Results name `EntityId` and `ConstraintId` handles that `cad-doc` maps 1:1 to persistent document IDs (ADR 0005, for example `c42`). Equation rows, the extra variables used internally for arcs, and other internal indices never leak out.
2. **Deterministic, order-based blame.** Constraints are analyzed in document order: the order of the sketch's `constraints` array in `document.json` (ADR 0005), never ID order, because IDs are opaque. When constraints are dependent, the **later** one is reported, and `depends_on` lists the earlier constraints it depends on. On S4 the result is `k_par` redundant (`← k5, k6`) and `k_top60` conflicting (`← k1…k4, k7, k8, k9`). So the constraint the user or the AI just added is the one blamed, which is the right input for "delete this one" in Phase 4 and for a corrective tool result in Phase 8. The same sketch, state, and order always give identical output.
3. **Classification happens on the constraint manifold.** Dependent constraints are set aside, the independent subset is solved, and each dependent constraint is then classed as redundant (|r| < 1e-8 mm) or conflicting. This repeats until the classification is stable (finding F2). The tolerances (rank 1e-8 relative, dependency 1e-6 relative, residual 1e-8) are named constants in `cad-sketch` and covered by tests.
4. **Per-entity freedom.** An entity is `Fixed` when none of its variables has a component in the null space of J (within tolerance). Otherwise it is `Free`. **This is new relative to the spike**, which reported only a total DOF count, and it is a Phase 4 entry criterion. Sketches are anchored by the fixed origin and axes reference entities, so a fully defined profile reports DOF 0 and every entity `Fixed`.
5. **When it runs.** After structural edits (adding or removing an entity or constraint) and after dimension value changes (a value change can turn a redundant constraint into a conflicting one). Never per drag step. Budget: < 50 ms on S2×10; see the spec for single-component targets.
6. **Failure is data.** Non-convergence is reported in `solve` (with `converged: false` and the residual), never as a panic. A conflict always comes with at least one `Dependency`, so the UI and the AI always have something to act on.

## Licenses and obligations of the dependencies this ADR adds
Verified 2026-12-13 with `cargo info`, the crates.io API, `gh api`, the Codeberg API, and `cargo tree` on a scratch crate with exactly these features.

| Crate | Version | License | Where | What it obliges us to do |
|---|---|---|---|---|
| `faer` | 0.24.4 (released 2026-06-24; MSRV 1.84) | **MIT** in its metadata. The crate also ships notices for code it ported: `COPYING.LAPACK.BSD` (BSD-3-Clause), `COPYING.SUITE_SPARSE.AMD.BSD` and `COPYING.SUITE_SPARSE.COLAMD.BSD` (BSD-3-Clause, for the fill-reducing orderings), and `COPYING.EIGEN.MPL2` (**MPL-2.0**, for the divide-and-conquer SVD). | `cad-sketch`, runtime | MIT: keep the copyright and permission notice. BSD-3-Clause: reproduce the three copyright notices and the disclaimer in the app's third-party notices, and don't use the authors' names for endorsement. MPL-2.0 (file-level, weak copyleft): tell recipients where the source of the covered files is available (the unmodified `faer` 0.24.4 source on crates.io), and if we ever modify those files, publish our changes under MPL-2.0. MPL-2.0 does not reach our own files and is compatible with both `MIT OR Apache-2.0` and GPL-3.0. **`cargo deny` sees only "MIT"**, so ADR 0006 (task 1.19) must record these notices explicitly. |
| `faer`'s transitive dependencies (48 crates with these features, including `gemm`, `pulp`, `dyn-stack`, `equator`, `libm`, `raw-cpuid`, `sysctl`) | — | MIT; MIT OR Apache-2.0; Unlicense OR MIT; Zlib OR Apache-2.0 OR MIT; Unicode-3.0 (only in `unicode-ident`, a build-time proc-macro dependency) | `cad-sketch`, runtime | Keep their notices. All are permissive. (`sysctl` brings in `thiserror` 1.0.69 alongside our 2.x, which is a harmless duplicate.) |
| `thiserror` | 2.0.21 | MIT OR Apache-2.0 | `cad-sketch`, runtime | Keep the notice. |
| `ezpz` | 0.2.29 (released 2026-08-05; edition 2024; KittyCAD) | MIT | `cad-sketch`, **dev-dependency only** | **Nothing for the shipped app**, because it is not linked into the binary. Its crate archive contains no LICENSE file (the MIT text is in the `KittyCAD/ezpz` repository), so if it is ever promoted to a runtime fallback engine we must ship that notice. Its extra dependencies (`indexmap`, `libm`, `mutants`, `winnow`) are MIT or MIT OR Apache-2.0, and its `faer` dependency resolves to the same 0.24.4 we use. **Pin exactly:** the crates.io name `ezpz` first belonged to an unrelated project (0.0.1, 2024, a different publisher), and a bare `cargo info ezpz` still resolves to that crate. |
| `nalgebra` | 0.35.0 (released 2026-05-24; MSRV 1.89) | Apache-2.0 (as are `simba`, `approx`, and `nalgebra-macros`) | **Not adopted**: used only by the spike | Listed because the spike's dense backend used it. If it were ever added, Apache-2.0 would require shipping the license text, keeping notices, and marking any changes. It is compatible with `MIT OR Apache-2.0` and with GPL-3.0, but not with GPL-2.0-only. |

No dependency added here forces a change to the project license.

## Consequences
- **Easier:**
  - Phase 4 gets exact DOF, blue/black status per entity, and "this constraint is redundant or conflicts with these" from day one.
  - Phase 8 gets machine-readable over-constraint feedback that uses document IDs.
  - The solver is pure Rust with no FFI and no `unsafe` of our own, and it is testable with plain `cargo test`.
  - Because the formulation is ours, we can add the Phase 4 constraint kinds the spike didn't cover (symmetric, splines, construction geometry, offset) without waiting on an upstream crate.
- **Harder:**
  - We own the numerics: LM damping, tolerances, the sparse port, and rank decisions near degenerate geometry. Every new constraint kind needs an analytic Jacobian and a finite-difference test.
  - `faer` is a heavy compile: about 30–40 s of a clean release build (the ezpz bench took 37.5 s, mostly `faer`). It is a leaf crate under `cad-sketch`, so it builds in parallel with the rest of the workspace and doesn't affect incremental builds.
  - The binary grows by roughly 0.7 MB (0.85 → 1.54 MB in the bench binaries), which is acceptable against the ~50 MB target.
- **Committed to:** the `SketchSolver` engine trait, the diagnostics contract above (Phase 4 and Phase 8 build on it), endpoint-form tangency, and `faer` as the only linear-algebra crate in `cad-sketch`.

### Risks
| Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|
| The sparse port slips or misses the S2×10 targets | Low–Med | High | ezpz already shows the same stack reaching 2.4 ms. The port is time-boxed to 2 days. If it fails, an ezpz adapter implements `SketchSolver` and our diagnostics stay unchanged (option 4); this ADR is then amended. |
| Diagnosis on one large **connected** sketch exceeds 50 ms | Med | Med | S2×10 is 10 independent components, so per-component analysis passes it easily. A quick probe of `faer` dense factorizations at 660×920 measured column-pivoted QR at 33 ms, singular values at 77 ms, and SVD with vectors at 129 ms. So: use QR, not SVD; check a newly added constraint incrementally against the existing factorization; and run diagnostics off the drag path. A single-component case is added to the entry criteria. `faer` 0.24 has no sparse rank-revealing QR. |
| Rank decisions misclassify constraints near degenerate geometry (nearly parallel lines, tiny arcs) | Med | Med | Rows are normalized, the tolerances are named and tested, there are property tests, and differential tests run against ezpz. A misclassification produces a wrong blue/black color or a wrong blame, never a crash. |
| `faer` maintenance is concentrated in one maintainer (about 270 of the commits; 30 contributors; last release 2026-06-24, last commit 2026-10-22) | Low–Med | Med | Pin the version and keep all `faer` calls in one private `linalg` module (sparse Cholesky and dense column-pivoted QR only). ezpz/Zoo depends on it too. Fallbacks: `nalgebra-sparse` 0.12.0 (Apache-2.0, slower with no fill-reducing ordering), or vendoring the few routines we use. |
| `faer`'s embedded BSD-3 and MPL-2.0 notices are missed because `cargo deny` reads only the metadata | Med | Low | Record them in ADR 0006 and in the app's third-party notices (task 1.19). |
| A solution flips to a different valid branch after large jumps, such as AI parameter edits (3/50 S1 seeds at ±2.5 mm) | Med | Med | Small drag steps don't flip (0 flips measured). For large dimension changes, Phase 5 and Phase 8 should step the value in increments from a warm start and check orientations. |
| Timings were taken under contention | — | Low | Every gate passed anyway. The entry criteria re-measure on a quiet machine and on CI. |
| `ezpz` API churn (pre-1.0) breaks the oracle tests | Med | Low | It is dev-only and pinned exactly; upgrade it deliberately. |

### Revisit if
- The sparse port exceeds its 2-day time-box or misses an entry gate. Then switch the engine to ezpz behind the trait and supersede the engine part of this ADR.
- `ezpz` (or another maintained MIT or Apache crate) gains DOF counting plus redundant and conflict identification that matches ours on S4 and S5. Then reconsider owning the numerics.
- `faer` goes 12 months without a release, has an unresolved security issue, or changes license.
- Real Phase 4 sketches routinely exceed the drag or diagnosis budgets, or users or AI benchmarks hit classification errors.
- A future requirement (such as 3D sketches or assembly mates) goes beyond a planar LM formulation.
