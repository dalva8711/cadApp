# Measurement-code review: Phase 1 spikes (kernel and solver)

- **Reviewer:** code-reviewer
- **Date:** 2026-12-13
- **Scope:** only the measurement and correctness-checking code, per phase-1.md "Spikes are throwaway" and tasks 1.10 and 1.17. Spike style is out of scope.
- **Inputs:**
  - `spikes/kernel-bench/common`
  - the adapters in `spikes/kernel-bench/{occt,truck,monstertruck}/src`
  - `spikes/kernel-bench/results/*.jsonl`
  - `spikes/solver/{common,custom,ezpz}`, `spikes/solver/cases`, `spikes/solver/results/*.json`

## Commands run

| Where | Command | Result |
|---|---|---|
| `spikes/kernel-bench/common` | `cargo test` | **41 passed**, 0 failed (analytic 12, isolated 5, mesh 13, props 3, row 8) |
| `spikes/solver/common` | `cargo test` and `cargo test --release` | **5 passed**, 0 failed |
| `spikes/solver/custom` | `cargo test` and `cargo test --release` | **9 passed**, 0 failed |
| A scratch copy of `spikes/solver` (to leave `results/` untouched) | `cargo run --release` in `custom/`, twice | Every gate passes again. Drag p95 was S2 0.26 / 0.28 ms and S3 0.060 / 0.063 ms, against the recorded 4.41 / 0.13 ms. Max jump was 0.380 / 0.284 mm, the same as recorded. |

`cargo fmt` and `clippy` weren't run, because spikes are exempt from the workspace lint and fmt gates (phase-1.md).

## Independent re-derivation of the analytic volumes

The base box is 40 × 30 × 20 (a × b × c). I derived each formula myself and computed it in Python, without using the harness code.

- **K1, the box with all edges filleted (r = 3).** I computed it two ways.
  - **Minkowski view:** the inner box is 34 × 24 × 14, plus six face slabs of thickness r, twelve quarter-cylinders and eight sphere octants:
    - inner box: 34·24·14 = 11,424
    - face slabs: 2r(816 + 336 + 476) = 9,768
    - quarter-cylinders: πr²(34 + 24 + 14) = 648π = 2,035.752
    - sphere octants: (4/3)πr³ = 36π = 113.097
    - **total: 23,340.849375**
  - **Removal view:** abc − r²(1−π/4)·4·(34+24+14) − 8·(r³ − πr³/6) = **23,340.849375**.
  - The two views agree, and they match `analytic::k1()`.
- **K3, Pappus.** The convex edge is in the (ρ, z) half-plane, with its corner at (R, c) and the fillet center at (R+r, c−r).
  - The spandrel is an r×r square minus a quarter disc, with area r²(1−π/4).
  - Its centroid, measured from the arc center, is ū = (r³/2 − r³/3) / (r²(1−π/4)) = r/(6(1−π/4)) = **0.776632** (for r = 1). That's the same quantity as the harness's x̄, "measured from the axis line".
  - So ρ̄ = 5 + 1 − 0.776632 = **5.223368**.
  - The removed volume is 2π·ρ̄·0.214602 = **7.043101**, so **K3 = 22,429.203673 − 7.043101 = 22,422.160572**.
  - A 2000² midpoint integration of 2πρ over the spandrel gives 7.04304, which agrees to 9e-6.
  - K3 differs from K2 by only **3.14e-4 relative**.
- **K4, shell.** The outer box minus an open-top cavity: x ∈ [2, 38], y ∈ [2, 28], z ∈ [2, 20], so 24,000 − 36·26·18 = **7,152**.
  - A wall decomposition gives the same: bottom 2,400 + long walls 2,880 + short walls 1,872 = 7,152.
  - An inward offset of a convex box stays a sharp box, so this formula is exact.
- **K8a, L-bracket.** The profile area is 40·5 + 5·25 = 325, which is 6,500 after extrusion by w = 20.
  - **Heel, r = 8 (convex):** removes 64(1−π/4) = 13.7345. I checked that the spandrel near (0,0) lies entirely inside the material: no spandrel point has both x > 5 and z > 5, since the maximum of (x−8)² + (z−8)² there is 18 < 64.
  - **Inner corner, r = 3 (concave, concentric at (8,8)):** adds 9(1−π/4) = 1.9314.
  - **The two end edges, r = 2:** remove 2·4(1−π/4) = 1.7168. Together they take up 4 of the 5 mm end face, so they fit.
  - **V = 20·311.48 = 6,229.601686.**
  - Faces: 6 side faces + 2 caps + 4 fillets = **12**.
- **K8b, vertex blend.** Near the corner, the material is {p : dist(p, [r,∞)³) ≤ r}.
  - Along each edge outside the corner cube, every unit of length loses r²(1−π/4).
  - Inside the corner cube [0,r]³, the material is a sphere octant, so the cube loses r³(1−π/6).
  - V = 24,000 − 9(1−π/4)·81 − 27(1−π/6) = **23,830.692428**.
  - Faces: 6 + 3 fillets + 1 spherical patch = 10.
  - **The corner term is only 5.4e-4 of V**, which is below the 1e-3 tolerance (see H2).
- **Others:**
  - K2 = 24,000 − 500π = 22,429.203673
  - K5 = 23,840
  - K6a = 1,500π = 4,712.388980, and K6b = 1,178.097245
  - K7 = 24,000 − 400π = 22,743.362939
  - K11b = 36,000
  - K11c = 20,000. The notch [10,30]×[10,30]×[10,20] touches the back and top faces, and the 10 faces are 6 original plus 4 notch walls.
  - All of these match `analytic.rs`.
- **Cross-check:** OCCT's exact B-rep volumes (`brep_volume` in `occt-cadrum.jsonl`) equal these closed forms to within 3e-16 relative for every case K1–K8b. That's an independent, kernel-side confirmation of the formulas, including Pappus for K3 and the vertex blend for K8b.

## Harness mechanics checked
- **`signed_volume`** (`mesh.rs:65`) computes Σ p0·(p1×p2)/6 relative to the first finite vertex. That's translation-invariant for closed meshes. Outward CCW winding gives a positive volume (checked against `box_mesh`'s bottom face). NaN propagates, so it fails the check.
- **`weld`** (`mesh.rs:151`):
  - It does a greedy snap to an earlier representative through a 27-cell hash grid of cell size `tol`, which is complete for Euclidean distance ≤ tol.
  - It drops collapsed triangles.
  - Out-of-range triangles stay out of range, because they're shifted to ≥ `reps.len()`.
- **`watertight`** (`mesh.rs:260`) passes only when every undirected edge is used exactly once in each direction, and there are no degenerate or invalid triangles. That's correct for "closed, edge-manifold, consistently oriented".
- **`Row::from_mesh`** (`row.rs:117`) fails on any of these: the mesh isn't watertight, rel_err > 1e-3, rel_err is NaN, or (when there's no expected value) the volume is ≤ 0. Inside-out meshes (rel_err ≈ 2), empty meshes (edges = 0) and NaN meshes all fail.
- **`run_case_isolated`** (`run.rs:90`):
  - A child that dies without emitting a row is recorded as `panic`, and so is a child that exits 0 without a row.
  - **Exception:** see H1.
- **`time_median`** times only the closure and returns the last output.

## Findings

### Kernel harness (`spikes/kernel-bench/common`)

**H1. should-fix: an abort after the row is emitted is recorded as the child's status, which can be `pass`.** `spikes/kernel-bench/common/src/run.rs:103-109`
- **What's wrong:**
  - If the child prints its `KBENCH_ROW` line and then aborts, the parent keeps the child's status and only adds a note.
  - Examples: an OCCT static destructor, an `atexit` handler, or a background thread calling `std::terminate`.
  - The spec says any abort is a hard fail, so a crash at teardown can be misrecorded as `pass`.
- **Current impact:** none. `grep "child exited"` finds 0 rows in all three jsonl files.
- **Fix:** in the `Some(Ok(mut row))` arm, set `row.status = Status::Panic` and put the exit description in `reason`, keeping the measured fields.
  - Add a probe mode `ok-then-abort` to `isolation_probe.rs`, plus a test.

**H2. should-fix: `VOLUME_REL_TOL` = 1e-3 can't verify several of the features the cases exist to test.** `spikes/kernel-bench/common/src/lib.rs:34`, `src/row.rs:117-145`
- **What's wrong:** the relative volume signal for each feature, in my numbers:
  - **K3's fillet:** 3.14e-4. An unfilleted K2 passes as K3.
  - **K8b's spherical corner:** 5.4e-4. A wrong vertex blend passes.
  - **One missing short (z) edge fillet on K1:** about 1.5e-3 (27.0 from the edge plus 7.7 from the two bicylinder corners, out of 23,341). Once the ≤ 4e-4 faceting deficit is subtracted, that's only marginally detectable.
- `from_mesh` delegates face-count checks to the adapters, and the adapters enforce them only for K8a and K8b (see A1).
- **Fix:**
  1. Fail fillet and chamfer cases (K1, K3, K5, K8a, K8b, K9) when `faces < expected_faces`. A surplus face count is allowed only for documented seam splits.
  2. When `brep_volume` is present, also require `rel_err(brep_volume, expected) ≤ 1e-6`. OCCT meets this at 1e-15, and it separates K3 from K2 by 3e-4.
  3. State in the spec that mesh volume alone doesn't validate K3 or the K8b vertex blend.

**H3. should-fix: the faceting error budget eats most of the tolerance on small radii.** `spikes/kernel-bench/common/src/lib.rs:34-36`
- **What's wrong:** an inscribed tessellation at exactly 0.01 mm sag, the spec limit, gives these one-sided volume deficits (my computation, using ceil-segment counts):
  - K6a: **8.6e-4**
  - K6b: **8.8e-4**
  - a solid r = 5 cylinder: 2.6e-3
  - a solid r = 2 cylinder: 6.4e-3
- So a correct kernel that tessellates exactly at the spec tolerance is within about 12% of failing K6, and would fail any future case built around a small convex cylinder.
  - OCCT passes K6 at 4.1e-4 only because its mesher is finer than the limit.
  - truck's K6b error of 2.4e-7 is probably cancellation between the inner and outer arcs, so K6 is insensitive to how coarse the tessellation is.
- **Current impact:** none. Every current pass or fail is unaffected.
- **Fix:**
  - Document the coupling.
  - For the correctness verdict, prefer `brep_volume` where it exists.
  - For mesh volume, either tighten the tessellation used for the volume check (for example to 0.002 mm), or use a sag-derived one-sided band.

**H4. nit: there's no timeout on the child process.** `spikes/kernel-bench/common/src/run.rs:91`
- **What's wrong:** a kernel that hangs blocks the whole run. The truck adapter notes a `sub_parameter_division` recursion that ran for minutes. This isn't misrecorded, but it isn't recorded at all.
- **Fix:** use `wait_timeout` or a watchdog thread, and record `status = error` with the reason "timeout".

**H5. nit: placement and orientation aren't checked.** `spikes/kernel-bench/common/src/row.rs:117`
- **What's wrong:** `from_mesh` ignores the bbox, so a solid with the right volume in the wrong place or orientation passes. Examples: K6b revolved toward −y, or the K2 hole off-center.
- I spot-checked every recorded bbox and all of them are correct.
- **Fix:** add `expected_bbox(case)` and fail on a mismatch greater than 1e-3 mm. K7's hole positions would need the hole centers checked instead.

**H6. nit: the edge census doesn't detect non-manifold vertices or multiple shells.** `spikes/kernel-bench/common/src/mesh.rs:260`
- **What's wrong:** two closed bodies touching at a vertex, or a stray internal shell, isn't detected.
- This doesn't affect volume correctness, but it matters for the Phase 6 printability checks.
- **Fix:** in `cad-kernel`, add a vertex-fan manifold check and a connected-component count.

### OCCT adapter (`spikes/kernel-bench/occt/src/main.rs`)
- Tessellation is 0.01 mm absolute and 0.1 rad (`main.rs:385-391`), which matches the spec. Every case runs through `run_case_isolated` (`main.rs:69`), and `op_ms` excludes tessellation (`main.rs:434`).

**A1. should-fix: K1, K3, K5 and the other non-K8 cases only note a face-count mismatch.** `main.rs:492-497`
- **What's wrong:** these cases record a note instead of a fail. So the code's K3 `pass` rests on volume alone, which can't tell K3 from K2 (H2).
- **The recorded K3 pass is still trustworthy:**
  - It has faces = 8 (K2 has 7, so the extra face is the torus fillet).
  - Its `brep_volume` is 22,422.160572, equal to K3 analytic with a relative error of 0. K2 would be off by 3.1e-4.
  - K9b preserves both.
- **Fix:** apply H2's face-count and `brep_volume` checks in `case_checks`.

**A2. should-fix (scoring): K9c and K9d are permanently "error (pending)".** `main.rs:584-606`, `results/occt-cadrum.jsonl`
- **What's wrong:** neither other kernel can ever produce the file these cases import.
  - truck can't write fillet surfaces, and its K1 panics.
  - monstertruck's K1 panics, and its K3 is deliberately not exported.
- So the cross-import can't run for OCCT. Scored as `error`, it would wrongly penalize OCCT.
- **Fix:** score K9c and K9d as N/A for OCCT in `kernel-benchmark.md`. Optionally, import `results/step/truck-K2.step` (which exists) as an informational substitute.

### truck adapter (`spikes/kernel-bench/truck/src/main.rs`)
- Tessellation is `triangulation(CHORDAL_TOL_MM)` (`main.rs:171-174`). Any face that fails to tessellate is a fail (`main.rs:582-584`). Every case is isolated (`main.rs:76`).
- All the non-passes are genuine kernel outcomes:
  - **panic:** K1 and K8b, in `rbf_surface/algo.rs:955`
  - **none:** the first boolean in K7
  - **unsupported:** K4 and K5, with no solid produced
  - **K3:** a closed-loop edge that truck can't fillet
- The passes:
  - K2 is a seam split (8 faces against 7 nominal) with rel_err 1.2e-4.
  - K6a has 8 faces (seam split) with rel_err 1.5e-4.
  - K6b has 6 faces.
  - K8a has 12 faces, which is enforced at `main.rs:588-594`, with rel_err 1.9e-4. Any missing K8a fillet would shift the volume by at least 2.8e-3, so it would be caught.
- K3's error is trustworthy: the K3/K2 ambiguity is irrelevant when no solid is produced.

**A3. nit: K10 drops two checks.** `main.rs:756-785`
- **What's wrong:** K10 drops the failed-face count (`let (mesh, _)`) and the K8 face checks. There's no current effect, because the K10 rows match their source rows.
- **Fix:** reuse `measure`.

### monstertruck adapter (`spikes/kernel-bench/monstertruck/src/main.rs`)
- Tessellation, isolation and timing are the same as truck.
- The blend-face check at `main.rs:211-218` (fewer added faces than selected edges means a fail) is what makes K3's **fail** correct. On volume alone, K3 would have **passed** with rel_err 4.4e-4.
- K8b fails on volume (5.5e-3) and on face count (7 against 10).
- The passes:
  - K5 has exact volume and 10 faces.
  - K7 has rel_err 9.9e-5. A missing hole would be off by 1.1e-2.
  - K9c has 26 faces, equal to OCCT's own count.
- A3 applies here too (`main.rs:490-520`): K10 skips the K8b face check, but K8b fails anyway.
- **Keep the blend-face check** in any production wrapper of this kernel.

### Solver benchmark (`spikes/solver`)
- **Timing methodology is sound.**
  - **Plain solves:** one untimed warm-up, then 20 timed solves, reporting the median.
  - **Drag:** 5 repetitions × 200 steps, pooled into n = 1,000. The p95 is nearest-rank, which is `s[949]` (`lib.rs:537`, checked by `stats_percentiles`).
  - **Timed region:** only the candidate's `solve` or `drag_step` call. That includes model build or compile and the layout conversion, and excludes the checker.
  - **Mouse-down:** `drag_begin` is excluded from the step times and reported separately. It has no access to the path, so it can't precompute anything path-specific.
  - **Warm-up:** there's no drag warm-up, which is conservative.
  - **Load:** the recorded runs were at load 30–80. My re-runs at load 4.5 gave p95 values 6–17× lower, so the recorded p95s are pessimistic and the gate verdicts are robust.
- **Convergence** is judged only by the solver-independent checker (`lib.rs:351`): max absolute residual < 1e-9 and all values finite. The candidate's own claim is recorded but not trusted.
- **DOF**, computed as n − rank(J) with SVD tolerance 1e-8·max(σmax, 1) (`custom/src/lib.rs:490-504`), is correct on every case. I checked it independently:
  - **S5:** 23 variables − 20 independent equations = 3.
  - **S4:** 16 − 16 = 0.
  - **S1:** 36 − 36 = 0.
  - **S3:** a four-bar linkage with a rigid triangle, so 1.
  - **S2:** 2. That's consistent with ezpz flagging exactly the 20 slot variables as under-constrained.
- **Redundant and conflicting detection:** ordered MGS at 1e-6 on normalized rows, then an independent-subset solve with an |r| < 1e-8 split. It's correct for S4 and repeats at the solved point.
- **The jump metric** excludes the dragged point's coincident group. Legitimate per-step motion is ≤ 0.266 mm on S2 (the path step) and 0.284 mm on S3 (analytic), and a branch flip moves points by several mm or more. So the 1 mm gate has margin on both sides.

**S1. should-fix: the drag gate booleans ignore per-step convergence and target tracking.** `spikes/solver/common/src/bench.rs:289-290`
- **What's wrong:** `pass_p95_gate` and `pass_stability_gate` don't look at `steps_failing_residual_gate` or `max_target_miss_mm`.
  - A candidate that returns `x_prev` unchanged would pass both gates, because it's fast and has zero jump.
  - This is observed in the data: `ezpz-default.json` S2 has **50 steps above the residual gate**, but both gates show `true`.
- **Current impact:** none on the chosen configurations, which have 0 failing steps.
- **Fix:** require `steps_failing_residual_gate == 0`, plus the target miss:
  - S2: ≤ 1e-6.
  - S3: ≤ 0.5 + 1e-6.

  That matches acceptance item E2 in `sketch-solver-benchmark.md`.

**S2. should-fix: the first drag step of every repetition measures the solve's landing offset, not stability.** `spikes/solver/common/src/bench.rs:235-249`, `cases/gen_cases.py` (`s2()`)
- **What's wrong:** S2's slot position is free, so the solved start depends on the perturbed `x0`.
  - The `x0` position of `SL.c` is **0.917 mm** from `path[0]`, while the largest path step is only 0.266 mm.
  - Step 0 therefore asks for a move unrelated to the path. Custom's max jump of 0.380 mm, which exceeds every path step, is most likely this.
  - A candidate whose solve lands the slot about 1 mm from `path[0]` would fail the stability gate spuriously.
- **Fix:** after `drag_begin`, do an untimed, unmeasured step to `path[0]`, or generate the path starting from the solved position. Then exclude step 0 from `max_jump`.

**S3. should-fix: the diagnostics score requires an exact set match.** `bench.rs:223-225`
- **What's wrong:** an exact match encodes the convention of blaming the last-added constraint. A solver that names a different member of the same dependency group would score as wrong, for example `k7` instead of `k_top60` for the conflict. Either answer is valid.
- **Current impact:** none. ezpz reports neither.
- **Fix:** state the user-order convention in the spec as a requirement. Or score "identifies a member of the group" separately from "matches the convention".

**S4. nit: the report doesn't record the build profile or machine load.** `bench.rs:133`
- **Fix:** add `cfg!(debug_assertions)` and `getloadavg` to `Report`. The doc currently records the load by hand.

**S5. nit: the checker accepts any geometric branch.** `spikes/solver/common/src/lib.rs:369-377`
- **What's wrong:**
  - It accepts either tangency side, uses unsigned distances, and doesn't check that arcs run CCW.
  - So the sweep's "converged" count includes off-branch solutions. S1 at ±2.5 mm has 50 converged but only 47 on the reference branch, for both candidates.
- **Fix:** report the on-reference count as the rubric number for S1 and S2.

**S6. nit: `max_jump` ignores circle radii.** `lib.rs:464`
- **What's wrong:** a radius flip wouldn't be counted as a jump.
- **Fix:** include the radius variables.

**S7. nit: the rank tolerance isn't scale-independent.** `custom/src/lib.rs:494-496`
- **What's wrong:** the tolerance is applied to unscaled rows that mix mm and rad. Angle rows scale like 1/L.
- This is fine at these sketch sizes.
- **Fix:** in `cad-sketch`, scale the rows (or use a column-pivoted QR with scaling) so the tolerance doesn't depend on part size.

**S8. nit: a multi-row constraint is classified as a whole.** `custom/src/lib.rs:516-543, 582`
- **What's wrong:** a coincident or fixed constraint is marked dependent if any one of its rows is dependent, and then both rows are deactivated. That can misclassify a partially dependent constraint.
- **Fix:** classify per row in `cad-sketch`.

**S9. nit: `drag_begin_ms` only keeps the last repetition.** `bench.rs:246`
- **Fix:** record the median.

## Verdicts

| Area | Verdict | Reason |
|---|---|---|
| Kernel harness (`common`) | **TRUSTWORTHY** | The volume, weld and census math and every analytic formula are independently verified, and OCCT's exact B-rep volumes agree to 1e-15. The weaknesses (H1–H3) don't change any recorded result. |
| OCCT adapter | **TRUSTWORTHY** | It uses the spec tessellation and runs every case isolated. Every pass is backed by an exact `brep_volume` and the nominal face count, including K3. K9c/d must be scored N/A (A2). |
| truck adapter | **TRUSTWORTHY** | Its fails are genuine (panics, `None`, unsupported). Its 4 passes are seam-explained, and K8a's face count is enforced. The K3 ambiguity doesn't apply because no solid is produced. |
| monstertruck adapter | **TRUSTWORTHY** | The blend-face check correctly turns a silent no-op fillet into K3 `fail`. The passes (K5, K7, K9c) are well clear of the tolerance limits. |
| Solver benchmark | **TRUSTWORTHY** | Timing, the independent checker, DOF and the jump metric are sound, and reproduce at lower load. Gate booleans should also require per-step convergence (S1) and a clean drag start (S2), but the chosen configurations pass those anyway. |

**Overall: no blockers.** ADR 0003 and ADR 0004 may rely on these measurements. Fix the should-fix items in the real `cad-kernel` and `cad-sketch` test harnesses (Phase 1 hello cube and Phase 4), and correct the K9c/d scoring before the weighted totals are final.
