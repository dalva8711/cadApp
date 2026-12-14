# Kernel benchmark (Phase 1, Spike B)

Evidence for ADR 0003 (geometry kernel). The method and cases K1–K11 are defined in task 1.5 (the next section). Build-gate and per-kernel results follow it, and the weighted scores and hard gates are in "Scoring and gates (task 1.10)" at the end.

## Method and cases (task 1.5)

### Harness
`spikes/kernel-bench/common` (crate `kernel-bench-common`, standalone, with no kernel dependency) contains all the measurement code. Adapters only build solids, tessellate them, and read face and edge counts. Everything below is in millimeters.

| Item | What it does |
|---|---|
| `Mesh { positions: Vec<[f64;3]>, indices: Vec<[u32;3]> }` | Triangles wound counter-clockwise when seen from outside. `Mesh::append` concatenates per-face meshes. |
| `weld(&Mesh, tol)` | Merges vertices within `tol` (Euclidean distance, hash grid, greedy, deterministic) and drops triangles that collapse. **Always weld before the watertight check**: B-rep tessellators emit one mesh per face, so vertices on shared edges are duplicated. |
| `signed_volume(&Mesh)` | Divergence theorem `Σ p0·(p1×p2)/6`, with a Kahan-compensated sum. Taken relative to the first vertex, so parts far from the origin don't lose precision. Exact for a closed, consistently oriented mesh, and positive when its triangles face outward. |
| `watertight(&Mesh) → WatertightReport` | Edge census by index: `edges`, `boundary_edges` (1 use), `non_manifold_edges` (3 or more uses), `inconsistent_edges` (2 uses in the same direction), `degenerate_triangles`, `invalid_triangles`. `is_watertight()` means every undirected edge is used by exactly 2 triangles in opposite directions, and there are no degenerate or invalid triangles. |
| `bbox(&Mesh) → Option<Aabb>`, `surface_area` | Plain geometry. Non-finite positions are ignored. |
| `check_mesh(&Mesh) → MeshCheck` | Welds at `WELD_TOL_MM`, then computes volume, area, the census and the bbox. |
| `Row::from_mesh(kernel, case, &check)` | Fills `volume`, `expected_volume`, `rel_err`, `watertight`, `triangles` and `bbox`. The status is `pass` if the mesh is watertight and `rel_err ≤ 1e-3`; otherwise it is `fail` with a reason. |
| `analytic::*` | Closed-form expected volumes (below). `expected_volume(case)` and `expected_faces(case)` look them up by case id. |
| `time_median(n, f)` | The median wall time in ms over `n` runs (at least 1), plus the output of the last run. |
| `run_case(kernel, case, f)` | Runs `f` under `catch_unwind`. A panic becomes `status = "panic"`, with the panic message as the reason. |
| `run_case_isolated(kernel, case)` | Runs the case in a child copy of the adapter binary (`<exe> --kbench-child <case>`). An **abort, segfault or uncaught C++ exception** becomes `status = "panic"`, with a reason like `process died: killed by signal 6`. The adapter's `main` must start with `if let Some(c) = child_case() { emit_child_row(&run_case(..)); return; }`. |
| `write_results(kernel, &rows)` | Writes `spikes/kernel-bench/results/<kernel>.jsonl`, replacing the file. |

Harness tests (`cd spikes/kernel-bench/common && cargo test`, 41 tests):
- A hand-built 40×30×20 cube (exact volume 24,000, watertight, 18 edges) and a regular tetrahedron (volume 8/3).
- A cube with one deleted triangle (3 boundary edges, not watertight) and a flipped triangle (3 inconsistent edges).
- A duplicated triangle (non-manifold), bad indices and NaN positions (no panic), and welding of per-face and jittered cubes.
- Every analytic formula checked against an independent method: limits, slice or radial Simpson integration, shoelace profiles, wall decomposition, or Pappus.
- Panic capture in-process and abort capture through a subprocess.
- `proptest` invariants (volume > 0 and exact, closed manifold, bbox contains every vertex) on random boxes and n-gon prisms far from the origin.

### Tolerances
| Constant | Value | Use |
|---|---|---|
| `VOLUME_REL_TOL` | **1e-3** | `|V_mesh − V_analytic| / V_analytic` for `pass`. |
| `CHORDAL_TOL_MM` | **0.01 mm** | Every adapter must request this tessellation sag. Use `ANGULAR_TOL_RAD = 0.1` if the kernel also needs an angular tolerance. At 0.01 mm, K1's faceting deficit is about 4e-4 relative, inside the 1e-3 tolerance. |
| `DETERMINISM_REL_TOL` | **1e-9** | K10: the relative difference between two runs, for both `volume` and `brep_volume`. |
| `WELD_TOL_MM` | 1e-5 mm | Weld distance before the watertight check: well below the chordal tolerance and well above f64 noise at this scale. A crack wider than this is a real defect and is reported as boundary edges. |

`volume` is always the **mesh** volume (kernel-agnostic, and it is what gets printed). If the kernel has a mass-properties API, adapters also record `brep_volume`. Floats are never compared with `==`.

### Geometry conventions
- The base box is `[0,40]×[0,30]×[0,20]` (a×b×c, with x×y×z), and its corner is at the origin. "Top" means z = 20.
- Fillets are constant-radius rolling-ball fillets. Chamfers are symmetric (equal distance).
- Each case is built with **the kernel's normal modeling ops** (primitive, boolean, fillet, shell, revolve). Building the answer some other way (for example, extruding a pre-rounded profile for K1) is recorded as a `fail` with a note.

### Cases
"Faces" is the nominal B-rep face count. Kernels that split periodic surfaces at seams may legitimately report more. Record the kernel's own count and note any seam splits.

| Id | Construction (exact) | Expected volume (mm³) | Faces | Check |
|---|---|---|---|---|
| K1 | Base box, fillet all 12 edges, r = 3 | `(a−2r)(b−2r)(c−2r) + 2r[(a−2r)(b−2r)+(b−2r)(c−2r)+(a−2r)(c−2r)] + πr²[(a−2r)+(b−2r)+(c−2r)] + 4/3·πr³` = **23,340.849375** (OCCT measured this exactly in 1.4) | 26 | Volume and watertight |
| K2 | Base box minus a cylinder R = 5, axis along z through (20, 15), extending beyond both faces (z from −1 to 21) | `abc − πR²c` = **22,429.203673** | 7 | Volume and watertight |
| K3 | K2, then fillet the circular edge where the hole meets the top face, r = 1 (convex edge, removes material) | `V(K2) − 2π(R + r − x̄)·r²(1 − π/4)`, with `x̄ = r / (6(1 − π/4))` (Pappus: x̄ is the distance from the fillet axis to the spandrel's centroid) = **22,422.160572** | 8 | Volume, watertight, **and the fillet-presence rule** (faces ≥ 8; see "K3 fillet-presence rule" below) |
| K4 | Base box, remove the top face, shell inward with t = 2 | `abc − (a−2t)(b−2t)(c−t)` = **7,152** | 11 | Volume and watertight |
| K5 | Base box, chamfer the 4 edges parallel to z, d = 2 | `abc − 4·(d²/2)·c` = **23,840** | 10 | Volume and watertight |
| K6a | Rectangle x ∈ [5, 10], z ∈ [0, 20] in the xz-plane, revolved 360° about z | `π(r₂²−r₁²)h` = **4,712.388980** | 4 | Volume and watertight |
| K6b | The same rectangle, revolved 90° (from +x toward +y) | a quarter of K6a = **1,178.097245** | 6 | Volume and watertight |
| K7 | Base box minus 5 through-holes, Ø4 (R = 2), along z, centered at (x, 15) with x = 6, 13, 20, 27, 34 (pitch 7). Use the kernel's pattern op if it has one; otherwise, five booleans. | `abc − 5πR²c` = **22,743.362939** | 11 | Volume and watertight. Note whether a native pattern was used. |
| K8a | **L-bracket.** Profile in the xz-plane: (0,0), (40,0), (40,5), (5,5), (5,30), (0,30) (a horizontal leg 40 long, a vertical leg 30 tall, t = 5), extruded 20 along y. Fillet the convex outer heel edge (x=0, z=0) at r = 8, the concave inner edge (x=5, z=5) at r = 3 (concentric with the heel, giving a constant-thickness bend), and both convex edges at the free end of the horizontal leg (x=40, z=0 and z=5) at r = 2. | `w·[325 − 8²(1−π/4) + 3²(1−π/4) − 2·2²(1−π/4)]` = **6,229.601686**. Bounds: 5,060 < V < 6,680. | 12 | Volume, watertight and faces |
| K8b | **Vertex blend.** Base box: fillet only the 3 edges that meet at the corner (0,0,0), r = 3, which gives a spherical corner patch | `abc − r²(1−π/4)(a+b+c−3r) − r³(1−π/6)` = **23,830.692428**. Bounds: K1 < V < abc. | 10 | Volume, watertight and faces |
| K9a/b | STEP round trip: export K1 (K9a) and K3 (K9b) to `results/step/<kernel>-K1.step` and `-K3.step`, then reimport them | as K1 and K3 | as K1 and K3 | Volume within 1e-3, watertight, and the face count is unchanged from the source case. If the STEP import fails, the status is `error`. |
| K9c/d | Import the **other** kernel's `results/step/<other>-K1.step` (K9c) and `-K3.step` (K9d) | as K1 and K3 | as K1 and K3 | The same checks. Record the source kernel in `notes`. |
| K10 | Run K1–K8b twice in one process and record each as `K10:<case>` | — | — | `pass` only if both runs succeed and agree on `volume` and `brep_volume` (rel ≤ 1e-9, `tol::deterministic`), and on the face and edge counts |
| K11a | Base box, fillet all 12 edges with r = 15 (more than c/2 = 10, so it can't be done) | — | — | The desired outcome is `none` or `error`. A returned solid is a `fail`. |
| K11b | Coplanar union: base box ∪ `[20,60]×[0,30]×[0,20]` (four pairs of coplanar faces) | 60·30·20 = **36,000** | 6 (after merging coplanar faces; note it if the kernel leaves them split) | A correct watertight solid **or** `none`/`error` is acceptable. A wrong solid is a `fail`. |
| K11c | Coplanar difference: base box − `[10,30]×[10,30]×[10,20]` (the notch shares the top and back faces) | 24,000 − 4,000 = **20,000** | 10 | The same as K11b |

**Hard fail:** `status = "panic"` on **any** case. K1, K2, K4 and K11 must succeed (the gates in the phase plan). K11 and all cases on FFI kernels (OCCT) must run through `run_case_isolated`, so that an abort is recorded instead of killing the run. Pure-Rust adapters may use `run_case`.

**Success per case, for scoring:** K1–K9 and K10 succeed on `pass`. K11a succeeds on `none` or `error`. K11b and K11c succeed on `pass`, `none` or `error`.

### K3 fillet-presence rule (added in task 1.10)
**Problem (found by the truck/monstertruck agent in task 1.7).** The 1e-3 volume tolerance can't tell a filleted K3 from an unfilleted K2. The fillet removes only `V(K2) − V(K3)` = 22,429.203673 − 22,422.160572 = **7.043 mm³**, which is 7.043 / 22,422.16 = **3.1e-4** relative, well inside `VOLUME_REL_TOL` = 1e-3. A kernel that returns K2 unchanged and reports success therefore passes the volume and watertight checks. monstertruck does exactly that: `fillet_edges` returns `Ok`, adds no blend face, and its mesh volume (22,431.982) has rel_err 4.4e-4 against the K3 value.

**Rule.** K3 (and K9b, K9d, and `K10:K3`, which inherit its checks) also requires **face count ≥ 8**, i.e. a fillet face is present. Because kernels that split periodic faces at seams already report 8 faces for an unfilleted K2 (truck and monstertruck split the hole wall in 2), the rule is applied in the general form: **K3's face count must be ≥ 8 and strictly greater than the same kernel's own K2 face count** (at least one new face). An adapter may instead check directly that one blend face was added per selected edge, as the monstertruck adapter does.

| Kernel | K2 faces | K3 faces | Rule result |
|---|---|---|---|
| OCCT (cadrum) | 7 | **8** (the `occt-cadrum.jsonl` K3 row: `faces: 8`, `expected_faces: 8`; K9b and `K10:K3` also 8) | **pass**: 8 ≥ 8 and 8 > 7. OCCT's K3 status stands. |
| monstertruck | 8 (K2 was not run on its own; the unfilleted solid its K3 returned *is* K2, and has 8 faces because the hole wall is split in 2) | 8 | **fail**: no new face. Already recorded as `fail` by the adapter's blend-face check. |
| truck | 8 | — (not produced) | not applicable (`error`) |

### K9c/K9d for OCCT are permanently `error` (task 1.10)
OCCT's K9c/K9d import the **other** kernel's K1 and K3 STEP files. Neither pure-Rust kernel can produce a valid one: truck's K1 panics and its K3 is unsupported (and truck-stepio can't write fillet surfaces anyway); monstertruck's K1 panics and its K3 is not a valid K3, so it was deliberately not exported. `results/step/` therefore contains only `occt-cadrum-K1.step`, `occt-cadrum-K3.step` and `truck-K2.step`. OCCT's K9c and K9d stay `error` **permanently**. This is not an OCCT failure, so they are **excluded** from OCCT's correctness score. (truck's and monstertruck's K9c/K9d, which import OCCT's files, are valid measurements and are scored.)

### Also recorded per row or per kernel
- **Per row:** `op_ms_median`, the median of 5 runs of the modeling operation(s) only, excluding tessellation; `tess_ms`, one tessellation at 0.01 mm; and `triangles`, the count before welding.
- **Per kernel** (one `notes` entry on the kernel's K1 row, and in the results section here): whether face and edge **provenance** is available (generated, modified and deleted history), the release binary size delta, the clean build time locally and on CI, the CI cache behavior, and the number of contributor setup steps.

### Row format (JSON Lines)
Each adapter writes **`spikes/kernel-bench/results/<kernel>.jsonl`**, one row per case id, with `<kernel>` set to `truck`, `monstertruck` or `occt-cadrum`. Every key is always present, and `null` means not measured or not applicable.

```json
{"kernel":"truck","case":"K1","status":"pass","reason":null,
 "volume":23331.2,"brep_volume":null,"expected_volume":23340.84937505542,"rel_err":4.1e-4,
 "watertight":true,"watertight_report":{"edges":54321,"boundary_edges":0,"non_manifold_edges":0,
   "inconsistent_edges":0,"degenerate_triangles":0,"invalid_triangles":0},
 "faces":26,"expected_faces":26,"edges":48,"op_ms_median":12.3,"tess_ms":8.1,"triangles":36214,
 "bbox":{"min":[0,0,0],"max":[40,30,20]},"notes":["fillet via simple_fillet"]}
```
(The numbers in this example are illustrative, not measured.)

| Field | Type | Meaning |
|---|---|---|
| `kernel`, `case` | string | Adapter name and case id (`K1`…`K11c`, or `K10:<case>`) |
| `status` | `pass` \| `fail` \| `none` \| `error` \| `panic` | The raw outcome: checks met / a result that failed a check / the kernel returned `None` / a typed error (also used for not implemented) / a panic or abort |
| `reason` | string? | Error text or the check that failed |
| `volume`, `brep_volume`, `expected_volume`, `rel_err` | number? | mm³. `rel_err` compares `volume` with `expected_volume`. |
| `watertight`, `watertight_report` | bool?, object? | After welding at 1e-5 mm |
| `faces`, `expected_faces`, `edges` | int? | B-rep topology counts |
| `op_ms_median`, `tess_ms` | number? | ms |
| `triangles` | int? | Tessellation size before welding |
| `bbox` | object? | `{min:[x,y,z], max:[x,y,z]}`, in mm |
| `notes` | string[] | Seam splits, workarounds, provenance, STEP source |

## 1.4 OCCT build smoke test (risk gate)

Measured 2026-12-14 on an Apple M4 (local) and GitHub `macos-latest` (CI). Spike code: `spikes/occt-smoke/{opencascade,cadrum}`. Each test builds a 40×30×20 mm box, fillets all 12 edges with r = 3, computes the volume, and exports STEP.

| | `opencascade` 0.3.0 (opencascade-rs) | `cadrum` 0.9.3 |
|---|---|---|
| License (wrapper / OCCT) | LGPL-2.1 / LGPL-2.1 + exception | MIT / LGPL-2.1 + exception |
| OCCT version | 7.8.1, **compiled from source** | 8.0.2, **prebuilt static library downloaded at build time** (a `source` feature builds from official OCCT sources instead) |
| Toolchain needs | C++ compiler plus **CMake**. CMake 4.x needs `CMAKE_POLICY_VERSION_MINIMUM=3.5` (set in `.cargo/config.toml`). CMake was installed locally with Homebrew for this spike. | Network access at build time; no CMake (unless built with `source`) |
| Clean build, local release | 445 s (2,616 CPU-s, 1.3 GB build tree) | 20.7 s |
| Incremental build, local | 0.4 s | 2.8 s |
| CI, uncached | **1,688 s (28.1 min)**, just under the 30 min gate | 90 s |
| CI, cached | 9 s | 40 s |
| Binary size delta (stripped, against a 343 KB hello world) | +19.2 MB | +18.9 MB |
| Filleted box volume | 23,340.849375 mm³, **relative error 0.0** (through `opencascade-sys`, since the high-level API has no volume function) | 23,340.849375 mm³, **relative error 0.0**, locally and on CI |
| STEP export | Works (about 63.5 KB) | Works (about 63.5 KB) |
| Impossible fillet (r = 50) | **Aborts the process.** `libc++abi: terminating due to uncaught exception of type StdFail_NotDone` (exit 134) from the high-level `Shape::fillet`. Surviving requires going down to `opencascade-sys` with manual `IsDone()` checks. | **Typed error** `Err(Fillet("radius=50 does not fit…"))`, and the process keeps running |

### Verdict
- **cadrum: viable, and passes the gate.** It builds fast, returns typed errors, and its volume is exact.
  - **Supply-chain note:** by default its build script downloads the prebuilt OCCT from the wrapper author's GitHub releases (`github.com/lzpel/cadrum/releases`) **without checksum verification**.
  - ADR 0003 must choose between three mitigations: build with the `source` feature from official `Open-Cascade-SAS/OCCT` tags (needs CMake and gives OCCT-scale build times), pin the release and verify its hash, or vendor the release.
- **opencascade (opencascade-rs): fails the K11 crash-safety gate as shipped.** Its high-level API lets C++ exceptions abort the process. It also passes the build-time gate only barely, at 28.1 of 30 min uncached, and has no volume API. It's kept only as a fallback reference. Tasks 1.8–1.9 use **cadrum** as the OCCT adapter.
- Both add about 19 MB stripped. That fits the ~50 MB download target, but it uses a large share of it.

## truck results (tasks 1.6–1.7)

Measured 2026-12-13 on an Apple M4 (10 cores, macOS, rustc 1.100.1). The adapters are `spikes/kernel-bench/truck` (bin `kernel-bench-truck`) and `spikes/kernel-bench/monstertruck` (bin `kernel-bench-monstertruck`). Their rows are in `results/truck.jsonl` and `results/monstertruck.jsonl`. Run `cargo run --release` in either directory. `cargo run --release -- K2 K7` runs a subset without writing the jsonl.

**CPU contention:** other agents were building and benchmarking at the same time, with load averages of 5–22 on 10 cores. truck's boolean timings swing by about 2× between runs (for example, K2 ran in 4.8–10.3 s). Use the timings for order of magnitude only.

### Versions
- **truck:** pinned to GitHub `ricosjp/truck` master @ `f635820` (2026-12-14), not crates.io.
  - The newest crates.io releases (`truck-modeling` 0.6.0 and `truck-shapeops` 0.4.0, both from **2024-09-20**) contain **no fillet code at all**.
  - Master carries the same version numbers (`truck-modeling` 0.6.0, `truck-shapeops` 0.4.0, `truck-meshalgo` 0.4.0, `truck-stepio` 0.3.0, `truck-topology` 0.6.0, `truck-geometry` 0.5.0), plus the unreleased `truck_shapeops::fillet`.
  - The fillet module's own docs say: "Fillets can be applied to a single edge whose end vertices are each adjacent to exactly three faces. Continuous edges are currently unsupported." The multi-edge prototype in it is commented out.
  - License: Apache-2.0.
- **monstertruck:** 0.4.3 from crates.io (2026-11-23), Apache-2.0, a fork of truck by `virtualritz`. Features used: `modeling`, `meshing`, `solid` (booleans, fillet, healing) and `step`.

### Adapter contract as implemented
- Every row runs in a child process through `run_case_isolated`, with the child hook as the first statement of `main`.
- `op_ms` is the median of 5 builds and excludes tessellation. For K9 it is a single STEP import.
- Tessellation is `MeshableShape::triangulation(0.01)` (truck's tolerance is a distance tolerance; there is no separate angular one). STEP imports use `robust_triangulation(0.01)`, as truck's own `step-to-mesh` example does. The mesh then goes through `check_mesh` and `Row::from_mesh`.
- A face that truck fails to tessellate (a `None` surface) is counted, and any such face is a `fail`.
- `brep_volume` is always `null`: **neither kernel has a B-rep mass-properties API**. truck-meshalgo's `CalcVolume` only works on meshes.
- Faces come from `face_iter().count()`. Edges are the unique `edge.id()` values.
- Edges are selected by geometry: the two end points and the parametric midpoint must lie on the target line or circle within 1e-6 mm.
- Booleans use `truck_shapeops::and`/`or` with tolerance 0.01 mm. **Difference is `and(a, &b_inverted)`, where `b_inverted` comes from `Solid::not()`**, as truck's own `punched_cube` test does (verified in the source). At tolerance 0.05 mm, K2 took 5.1 s instead of 10.3 s and gave an identical result.
- Every truck fillet is one `fillet_with_side(face0, face1, edge, side0, side1, r, 1e-3)` call per edge, spliced into the shell the same way truck's `fillet_cube` test does it. The shell is then re-validated with `Solid::try_new`.
- monstertruck fillets use **one** high-level `fillet_edges(&mut shell, &edges, FilletOptions::constant(r))` call. K5 uses the same call with `FilletProfile::Chamfer`.

**Workarounds and construction choices** (none of them builds the answer another way):
1. **Fillet geometry types.** `truck_modeling::{Curve, Surface}` can't hold fillet output (PCurve, IntersectionCurve and `ApproxFilletSurface`). So the adapter defines its own `FCurve`/`FSurface` enums (`src/fgeom.rs`, copied from truck's fillet test) and maps the modeled solid into them with `Solid::mapped`. **Every truck user who wants fillets has to do this.**
2. **Inverted faces.** `fillet_with_side` panics with "This wire is not closed" (in `create_new_side`'s `!orientation()` branch) whenever a side face has `orientation() == false`. `tsweep` and extrusions produce exactly those faces.
   - Boxes are therefore built with `primitive::cuboid`.
   - Before filleting, any face with `orientation() == false` is rewritten as the identical face: oriented boundary wires, inverted surface, and `orientation = true`. The edges, vertices, point set and normals are all unchanged.
   - Without this, K8a panics. Set `KBENCH_TRUCK_NO_NORMALIZE` to reproduce.
3. **Orientation.** truck's sweeps don't fix orientation. A K6 profile whose normal points against the revolution direction silently gives an **inside-out solid** (volume −4,711.7). The profiles were ordered so that their normals follow the sweep. OCCT normalizes this automatically.
4. **Periodic faces.** Full revolutions need `division ≥ 2`, so every periodic face is split in two. For example, K6a has 8 faces where 4 are nominal, and the K2 hole wall has 2 faces.

### truck results (task 1.6)
The final run took 1 min 54 s at a load average of 2.4–3.0. `op ms` is the median of 5 runs. "—" means not produced.

| Case | Status | Mesh volume (mm³) | rel_err | Watertight | Faces (nominal) | Edges | op ms | tess ms | Triangles | Reason / notes |
|---|---|---|---|---|---|---|---|---|---|---|
| K1 | **panic** | — | — | — | — | — | — | — | — | `Option::unwrap()` on `None` in `truck-geometry/.../rbf_surface/algo.rs:955`. The 4 disjoint x-edges fillet fine; the first edge that meets an existing fillet (y-edge x=0 z=0) panics. |
| K2 | pass | 22,431.966 | 1.2e-4 | yes | 8 (7) | 18 | 4,793 | 32.0 | 4,336 | `and(box, cyl.not())`. The hole wall is split into 2 faces. **4.8 s for one boolean** (5.1 s at tol 0.05, 10.3 s in a busier earlier run). |
| K3 | error | — | — | — | — | — | 4,791 | — | — | The K2 boolean works, but each top-hole arc has the same half-cylinder at both ends (a closed loop), and truck supports neither continuous edges nor closed loops. With a 3-way split the K2 boolean itself returns `None`; with a 4-way split `fillet_with_side` **panics** (`intersection_curve.rs:246`). |
| K4 | error | — | — | — | — | — | — | — | — | Unsupported: no solid shell, hollow or thicken op. truck-geometry master has only an `Offset` surface decorator. |
| K5 | error | — | — | — | — | — | — | — | — | Unsupported: no 3D edge chamfer. The unreleased `truck-drafting` crate only chamfers 2D wire corners, which would be an alternative construction. |
| K6a | pass | 4,711.663 | 1.5e-4 | yes | 8 (4) | 16 | <0.1 | 0.9 | 704 | `rsweep(face, Rad(2π), division 2)`: every face is split in 2 |
| K6b | pass | 1,178.097 | 2.4e-7 | yes | 6 (6) | 12 | <0.1 | 0.5 | 196 | `rsweep(face, π/2, 1)` |
| K7 | **none** | — | — | — | — | — | 1,066 | — | — | The **first** Ø4 hole's `and` returns `None`. No native pattern. Probing (`X:` diagnostic cases): one through-hole succeeds only for R = 5; R = 2, 3, 4, 4.5 and 6 all fail, at any position and for both box constructions. |
| K8a | pass | 6,228.416 | 1.9e-4 | yes | 12 (12) | 30 | 7.9 | 70.5 | 6,364 | 4 sequential `fillet_with_side` calls (r = 8, 3, 2, 2). Within bounds. Needs the inverted-face normalization; without it, this panics. |
| K8b | **panic** | — | — | — | — | — | — | — | — | The same `rbf_surface/algo.rs:955` unwrap, on the 2nd of the 3 corner edges. truck can't build a vertex blend. |
| K9a | error | — | — | — | — | — | — | — | — | Source K1 is not produced (it panics) |
| K9b | error | — | — | — | — | — | — | — | — | Source K3 is not produced. Even if it were, truck-stepio has no STEP writer for `ApproxFilletSurface`. Informational: **truck's own round trip of the unfilleted K2 fails** (`results/step/truck-K2.step`: "Lookup failed for #175 …", then `Solid::extract` → `NotClosedWire`). |
| K9c | error | — | — | — | — | — | — | — | — | Importing `occt-cadrum-K1.step` fails: `Solid::extract` → `NotClosedWire` |
| K9d | error | — | — | — | — | — | — | — | — | Importing `occt-cadrum-K3.step` fails: `Solid::extract` → `SameVertex` |
| K10 | 4 pass, 2 panic, 3 error, 1 none | — | — | — | — | — | — | — | — | Every case truck produces (K2, K6a, K6b, K8a) is **bit-identical** across two runs (relative difference 0.0, same face and edge counts). K10:K1 and K10:K8b panic. The rest inherit their source error. |
| K11a | none (desired) | — | — | — | — | — | 1.3 | — | — | The first r = 15 edge succeeds (r < 20 fits), and the second returns `None` |
| K11b | none (acceptable) | — | — | — | — | — | 0.5 | — | — | `or` returns `None`. Coplanar or tangent faces aren't supported (crate docs). |
| K11c | none (acceptable) | — | — | — | — | — | 0.4 | — | — | `and` returns `None` |

**truck score:**
- K1–K8b: **4/10 pass** (K2, K6a, K6b, K8a). **K1 and K8b panic** (a hard fail).
- K9: 0/4. K10: 4/4 of the produced cases are deterministic.
- K11: 3/3 succeed.
- **Gates: it fails.** K1 panics and K4 is unsupported. K2 and K11 pass.

### monstertruck results (task 1.7, about 1 h of the 2 h cap)
Run only on what truck fails, plus K11 (`results/monstertruck.jsonl`, 18 rows, 8 s).

| Case | Status | Mesh volume (mm³) | rel_err | Watertight | Faces (nominal) | Edges | op ms | tess ms | Triangles | Reason / notes |
|---|---|---|---|---|---|---|---|---|---|---|
| K1 | **panic** | — | — | — | — | — | — | — | — | `fillet_edges(12 edges, r = 3)` panics with "out of bounds access" |
| K3 | **fail** | 22,431.982 | 4.4e-4 | yes | 8 (8) | 18 | 51.4 | 6.4 | 4,386 | `fillet_edges` **returns `Ok` but fillets nothing**. Internally "cut face0 by bezier" fails and the chain is rolled back silently. The volume equals K2's; see the spec issue below. |
| K4 | error | — | — | — | — | — | — | — | — | Unsupported: no shell or offset op either. `OffsetSurface` and `surface_offset` exist only as geometry. |
| K5 | **pass** | 23,840.000 | 0 | yes | 10 (10) | 24 | 5.3 | 0.4 | 28 | **Native chamfer:** `fillet_edges` with `FilletProfile::Chamfer`, r = d = 2 |
| K7 | **pass** | 22,745.608 | 9.9e-5 | yes | 16 (11) | 42 | 971 | 25.2 | 46,224 | 5 sequential `monstertruck_solid::difference` calls. The 5 hole walls are each split in 2. No native pattern. |
| K8b | **fail** | 23,961.313 | 5.5e-3 | yes | 7 (10) | 15 | 1.8 | 4.5 | 3,982 | `Ok`, but only 1 of the 3 corner edges was filleted. V = abc − r²(1−π/4)·20 exactly. |
| K9a | error | — | — | — | — | — | — | — | — | Source K1 panics |
| K9b | error | — | — | — | — | — | — | — | — | The source K3 isn't valid, so it was deliberately **not exported**. The OCCT adapter imports `monstertruck-*.step` as a fallback, and an unfilleted file there would mislead it. |
| K9c | **pass** | 23,339.641 | 5.2e-5 | yes | 26 (26) | 48 | 5.4 (import) | 5.9 | 35,324 | Imports **OCCT's** K1 correctly |
| K9d | error | — | — | — | — | — | — | — | — | OCCT's K3: `extract` fails with "Two same vertices cannot construct an edge" |
| K10 | 2 pass, 2 fail, 1 panic | — | — | — | — | — | — | — | — | Bit-identical across two runs (relative difference 0.0) for K3, K5, K7 and K8b. The fails and the panic are inherited from the source cases. |
| K11a | error (desired) | — | — | — | — | — | <0.1 | — | — | Typed `FilletError::DegenerateEdge` ("Edge too short for fillet radius") |
| K11b | error (acceptable) | — | — | — | — | — | 0.6 | — | — | Typed `ShapeOpsError`: "invalid output shell for `or`" |
| K11c | error (acceptable) | — | — | — | — | — | 0.5 | — | — | Typed `ShapeOpsError` (the same message, for `and`) |

**monstertruck outcome:**
- **Rescued:** K5, K7 and the K9c import.
- **Not rescued:**
  - K1 (panic)
  - K3 and K8b (silent wrong results)
  - K4 (unsupported)
  - K9a, K9b and K9d
- K11: 3/3 succeed, all with typed errors.
- truck plus monstertruck together still fail the K1 and K4 gates.

### Provenance and history (for Phase 5 topological naming)
These findings come from reading the truck master source (`truck-topology`, `truck-shapeops`, `truck-modeling`) and the monstertruck 0.4.3 source (`-topology`, `-solid`, `-fillet`, `-modeling`).

**Neither kernel has any face or edge provenance.**
- There is no generated, modified or deleted history, and no builder object that records it, for booleans, fillets or sweeps.
- `FaceID`/`EdgeID`/`VertexID` are `ID::new(Arc::as_ptr(..))`, which is **the address of the geometry's `Arc`**. They are unique within a process, but they aren't stable across runs, across `Solid::mapped`, or across any operation.
- Measured probe (note on truck's K1 row): after K2's boolean, **0 of 8** result faces keep an input `FaceID`.
- A Phase 5 naming scheme on truck or monstertruck would need its own history layer. That means matching faces geometrically before and after every op. The OCCT section below has `Modified()` history, though only partially.

### Build time and binary size
- **Clean release build, local**, measured with a fresh `CARGO_TARGET_DIR` and dependencies already downloaded:

  | Kernel | Wall time | CPU time | Load average |
  |---|---|---|---|
  | truck | **24.0 s** | 138 CPU-s | about 20 |
  | monstertruck | **25.8 s** | 152 CPU-s | about 20 |

  Both are pure Rust: no C++, CMake or prebuilt downloads. truck at master is a **git dependency**, so a clean CI build also clones the truck repository. A crates.io release with the fillet module doesn't exist. CI wasn't measured. Given the pure-Rust build of about 140 CPU-s, an uncached `macos-latest` build should be comfortably under the gates, but this is unverified.
- **Binary size, stripped release** (`strip`), against `spikes/hello`, which is 342,920 B:

  | Binary | Size | Delta against hello |
  |---|---|---|
  | `kernel-bench-truck` | 4,061,656 B | **+3.7 MB** |
  | `kernel-bench-monstertruck` | 4,875,584 B | **+4.5 MB** |

  These include the harness and `serde_json`. The harness-only `isolation-probe` is 445,848 B, so the kernels alone add about **+3.6 MB** (truck) and **+4.4 MB** (monstertruck). That's a fifth of OCCT's +19 MB.
- **Contributor setup:** none beyond `cargo`, plus network access to GitHub for the truck git dependency.

### API ergonomics, error types and maintenance (qualitative)
**truck**
- *Errors.* Failures are `Option` (`and`/`or`/`fillet_with_side` → `None`) with no reason attached, and many paths **panic**. The panics seen here:
  - `Option::unwrap()` in `rbf_surface/algo.rs:955` (K1, K8b)
  - `intersection_curve.rs:246` (K3 with a 4-way cylinder split)
  - "This wire is not closed" (`Face::new` in the fillet)
  - `rsweep` panics on a bad division
  - `triangulation` panics on a tolerance below `TOLERANCE`

  `Solid::extract` and `try_new` return a typed `truck_topology::errors::Error`. In an app, every truck call would have to sit behind `catch_unwind`.
- *Booleans.* They're scale- and radius-sensitive. A box minus one through-hole succeeds for R = 5 but returns `None` for R = 2, 3, 4, 4.5 and 6 (any position, either box construction, tolerance 0.001–0.05). truck's own `punched_cube` test geometry, scaled ×20 with r = 0.1, panics. Coplanar unions and differences return `None` (the docs say tangent faces aren't supported). They're also slow: about 5–10 s for one hole at 0.01 mm under load. Both points match the crate doc: "transversal intersections only … performance optimization … remains a future task".
- *Fillets.* The released crates have none. On master, filleting is a low-level, one-edge-at-a-time API: the caller finds the two faces and the two side faces, splices the results into the shell, and supplies its own geometry enums. Edges meeting at a corner, closed loops and chains don't work.
- *Missing ops.* No shell or offset solid, no chamfer, no pattern, no mass properties.
- *STEP.* It can't write fillet surfaces (`ApproxFilletSurface` has no `StepSurface` impl). It fails to re-import its own export of the unfilleted K2 (`Lookup failed for #175 …`, then `NotClosedWire`). It rejects OCCT's K1 (`NotClosedWire`) and K3 (`SameVertex`).
- *Maintenance.* The last crates.io release was 2024-09-20. Master is active (100+ commits since March 2026, though mostly dependency upgrades and fixes, with the fillet module last touched in May 2026). Bus factor ≈ 1: `ytanimura` has 2,613 of the commits, out of 16 contributors.

**monstertruck**
- *Errors.* Booleans return `Result<Solid, ShapeOpsError>` and fillets `Result<(), FilletError>` (thiserror, with variants such as `DegenerateEdge` and `NonManifoldEdge`). That's a real improvement on truck.
- *Ops.* It has a high-level `fillet_edges` (multi-edge, chained and closed-wire), chamfer and ridge profiles, variable radius, and a healing crate.
- **But `fillet_edges` fails silently.** When a chain fails internally, it rolls back and still returns `Ok(())`. The `MT_FILLET_DEBUG=1` output for K3 shows "cut face0 by bezier" failing. K3 came back unfilleted, and K8b came back with 1 of 3 edges filleted. K1 panics ("out of bounds access").
  - The adapter now checks that one blend face is added per selected edge. Without that check, K3 would have **passed**: the volume difference between K2 and K3 is only 3.1e-4, which is inside the spec's 1e-3 tolerance (see the spec issue below).
- *Missing ops.* No shell or offset op either.
- *Maintenance.* It's one person's fork (`virtualritz`, 189 commits on top of truck's history), with 45 stars and 2,361 total downloads. It's released regularly (0.4.1–0.4.3, Sep–Nov 2026).

**Spec issue found (for whoever owns the method):** K3's volume check can't tell a filleted K3 from an unfilleted K2. The difference is 7.04 mm³, a relative 3.1e-4, below `VOLUME_REL_TOL` = 1e-3. Adapters should also require the face count to rise, or the B-rep to contain a blend face. The truck adapter can't hit this case (it fillets explicitly, edge by edge). The monstertruck adapter checks it. **Resolved in task 1.10:** see "K3 fillet-presence rule" in the method section.

### Verdict (input to ADR 0003)
- **truck fails the hard gates.** K1 and K8b panic, K4 is unsupported, K7 returns `None`, and STEP is unusable both ways.
- monstertruck rescues K5 (native chamfer), K7 and the cross-import of OCCT's K1 (K9c). It still fails K1 (panic), K4 (unsupported), K3 and K8b (`fillet_edges` returns `Ok` with edges silently skipped) and K9d.
- **Neither kernel has provenance or mass properties.** Both are small (+3.6 to +4.4 MB) and fast to build, which is their only clear advantage over OCCT.

## OCCT (cadrum) results (tasks 1.8–1.9)

Measured 2026-12-13 on an Apple M4 (10 cores, macOS, rustc 1.100.1). The adapter is `spikes/kernel-bench/occt` (bin `kbench-occt`), and its rows are in `results/occt-cadrum.jsonl`. Run `cargo run --release` in that directory; it takes about 1 s for all 27 rows.

**Versions:** `cadrum` 0.9.3 (MIT, cxx bridge), pinned with `=0.9.3` and `default-features = false`. It uses OCCT **8.0.2**, from the prebuilt static tarball `occt-8_0_2_rev0-aarch64_apple_darwin` (by default) or built from source.

**CPU contention:** other agents were building at the same time. The load average was 5–75 on 10 cores, and the recorded run was at about 75. In an earlier run at load ≈ 5, every op and tessellation time was roughly 0.5–0.7× the figures below. Use the timings for order of magnitude only.

### Adapter contract as implemented
- Every row runs in a child process through `run_case_isolated`, with the child hook as the first statement of `main`.
- `op_ms` is the median of 5 builds and excludes tessellation. For K9 it is the median of 5 STEP imports.
- Tessellation is `Solid::mesh` with linear deflection 0.01 mm (absolute) and angular 0.1 rad, which is `BRepMesh_IncrementalMesh`. The mesh then goes through `check_mesh` and `Row::from_mesh`.
- `brep_volume` comes from `BRepGProp::VolumeProperties` (`Solid::volume`). Faces and edges come from `iter_face()` and `iter_edge()`, which count unique TopoDS sub-shapes.
- Edges and faces are selected by geometry, with a 1e-6 mm tolerance on positions.

### Results

| Case | Status | Mesh volume (mm³) | rel_err | brep_volume (mm³) | Faces (nominal) | Edges | op ms | tess ms | Triangles | How it's built / notes |
|---|---|---|---|---|---|---|---|---|---|---|
| K1 | pass | 23,339.838 | 4.3e-5 | 23,340.849375 (exact) | 26 (26) | 56 | 2.7 | 21.1 | 9,460 | `fillet_edges(3, all)`: one `BRepFilletAPI_MakeFillet` |
| K2 | pass | 22,429.855 | 2.9e-5 | 22,429.203673 | 7 (7) | 15 | 1.1 | 2.5 | 520 | `(&box - &cyl).build()` (`BOPAlgo_CellsBuilder`). The cylinder keeps its seam edge but isn't split into 2 faces. |
| K3 | pass | 22,422.804 | 2.9e-5 | 22,422.160572 | 8 (8) | 17 | 1.3 | 36.0 | 8,584 | K2, then `fillet_edges(1, [the closed circular edge at z = 20])` |
| K4 | pass | 7,152.000 | 0 | 7,152 | 11 (11) | 24 | 1.4 | 0.7 | 28 | `shell(-2, [top])`: `BRepOffsetAPI_MakeThickSolid` (a negative thickness means inward) |
| K5 | pass | 23,840.000 | 0 | 23,840 | 10 (10) | 24 | 2.2 | 0.6 | 28 | `chamfer_edges(2, 4 vertical edges)`: `BRepFilletAPI_MakeChamfer` |
| K6a | pass | 4,710.436 | 4.1e-4 | 4,712.388980 | 4 (4) | 6 | 0.3 | 7.3 | 1,008 | `Edge::polygon` rectangle, then `Solid::revolve(.., Z, 2π)` (`BRepPrimAPI_MakeRevol`) |
| K6b | pass | 1,177.624 | 4.0e-4 | 1,178.097245 | 6 (6) | 12 | 0.2 | 1.4 | 260 | The same profile, revolved π/2 |
| K7 | pass | 22,743.884 | 2.3e-5 | 22,743.362939 | 11 (11) | 27 | 3.5 | 13.8 | 2,552 | **No native pattern op.** It's one n-ary boolean expression, `box − c1 − … − c5`, evaluated in a single CellsBuilder pass. OCCT has no B-rep pattern feature either. |
| K8a | pass | 6,229.204 | 6.4e-5 | 6,229.601686 | 12 (12) | 30 | 9.3 | 2.4 | 532 | `Solid::extrude` of the L profile, then **3 `fillet_edges` calls** (r = 8, 3, and 2 on both end edges). cadrum takes one radius per call; OCCT's `MakeFillet::Add(R, E)` could take per-edge radii in one builder. Within bounds. |
| K8b | pass | 23,830.438 | 1.1e-5 | 23,830.692428 | 10 (10) | 22 | 1.7 | 4.4 | 1,385 | `fillet_edges(3, the 3 corner edges)`. The vertex blend is built correctly and the volume is within bounds. |
| K9a | pass | 23,339.838 | 4.3e-5 | 23,340.849375 | 26 (= source) | 56 | 7.7 (import) | 40.6 | 9,460 | `results/step/occt-cadrum-K1.step` (63,508 B, AP214). The brep_volume differs from the source solid by 2e-15. |
| K9b | pass | 22,422.804 | 2.9e-5 | 22,422.160572 | 8 (= source) | 17 | 5.1 (import) | 44.7 | 8,584 | `results/step/occt-cadrum-K3.step` (21,657 B) |
| K9c | error (permanent, not scored) | — | — | — | — | — | — | — | — | **No source file will ever exist:** neither truck nor monstertruck can produce a valid K1 (both panic). See "K9c/K9d for OCCT are permanently `error`" in the method section. The code looks for `truck-*.step`, then `monstertruck-*.step`, and compares faces with the source kernel's own count from its jsonl. |
| K9d | error (permanent, not scored) | — | — | — | — | — | — | — | — | The same, for K3 (truck: unsupported; monstertruck: not a valid K3, not exported) |
| K10 | **10/10 pass** | — | — | — | — | — | — | — | — | K1–K8b, each run twice in one process. Relative differences in `volume` and `brep_volume` were exactly **0.0** in every case, and faces, edges and triangle counts were identical. |
| K11a | error (desired) | — | — | — | — | — | 9.6 | — | — | `Err(Fillet("radius=15 does not fit … BRepFilletAPI_MakeFillet did not complete"))`. The process survives. |
| K11b | pass | 36,000.000 | 0 | 36,000 | **14** (6) | 28 | 2.4 | 0.8 | 28 | The union is correct and watertight, but the coplanar faces stay split (14 faces). `Solid::clean()` (`ShapeUpgrade_UnifySameDomain`) reduces it to 6. |
| K11c | pass | 20,000.000 | 0 | 19,999.999999999996 | 10 (10) | 24 | 1.7 | 1.0 | 28 | The boolean itself merges the coplanar faces |

**Score:** K1–K8b 10/10 pass. K9a and K9b pass; K9c and K9d are permanently `error` because no other kernel can export a valid K1 or K3 (not scored against OCCT). K10 is 10/10. All three K11 cases succeed. **No case panicked or aborted.**

The B-rep volumes are analytically exact (relative error ≤ 1e-15) in every case. Every mesh volume error comes from faceting at 0.01 mm chordal tolerance, and the worst is K6a at 4.1e-4.

The gate cases K1, K2, K4 and K11 all succeed.

### Provenance (task 1.9)
These findings come from reading `cadrum-0.9.3/src/ffi.cpp` and `src/occt/solid.rs`, and were measured on K1 and K3 (see the notes on those rows).

**Exposed:** `Solid::iter_history()` returns face-level `[post_face_id, src_face_id]` pairs.
- It covers the ops that take a solid as input: boolean (`BOPAlgo_CellsBuilder`), fillet, chamfer, shell (`MakeThickSolid`), offset, and clean (`UnifySameDomain`).
- The pairs are built in `relay_from_builder` from the builder's **`Modified()`** lists, plus identity pairs for faces passed through unchanged.
- Measured results:
  - **K1 fillet:** 6 pairs, all Modified. **20 of 26 result faces have no source**, because the fillet faces are *Generated* from edges and aren't reported.
  - **Box − cylinder (K2):** 7 pairs (6 from box faces, 1 from the cylinder). All 7 result faces are covered, and no ids are foreign.
  - **K2 → K3 fillet:** 7 pairs (5 unchanged, 2 modified). The one generated fillet face isn't reported.

**Not exposed:**
- `Generated()` (edge → face) is missing. That covers fillet and chamfer faces, the shell's inner walls, and prism or revolve side faces generated from profile edges.
- There's **no edge or vertex history** at all.
- Deletion is never stated directly. A source face that has no image has to be read as deleted.
- Extrude, revolve, sweep, loft and the primitives have **empty** history. `MakePrism` and `MakeRevol` expose `FirstShape`, `LastShape` and `Generated` in OCCT, but cadrum doesn't pass them through.
- IDs are **TShape pointers**. They're process-local and not persistent.
- History covers only the most recent op, so the caller has to chain it.
- `Clone`, `scale` and `mirror` drop the history.

**Cost to add:**
- The cxx bridge is crate-private (`mod ffi` in `occt/mod.rs`, and `Solid::inner()` is `pub(crate)`). cadrum's `Cargo.toml` has no `links` key, so it exports no OCCT include or lib paths.
- A second bridge crate in cadApp can't reach the `TopoDS` handles. A BRep round trip loses TShape identity, so it's no workaround.
- **The realistic route is a vendored fork or patch of cadrum.** The C++ is small, because `relay_from_builder` is already generic over the relation type:
  - add `Generated(edge)` and `Generated(vertex)` relays
  - add the same template over `TopAbs_EDGE` for edge history
  - add `Generated`, `FirstShape` and `LastShape` for prism and revolve
  - widen the Rust side to `(kind, relation, post, src)` tuples
- Estimate: **about 1–2 days** for fillet, chamfer, boolean, shell, prism and revolve, plus tests.
- Persistent naming on top of this (stable ids across rebuilds) is Phase 5 work for any kernel. OCCT's `BRepTools_History` and `TNaming` are proven building blocks for it.

### Supply chain
**Prebuilt (default):**
- `build.rs` downloads `https://github.com/lzpel/cadrum/releases/download/occt-8_0_2_rev0/occt-8_0_2_rev0-<target>.tar.xz` over `minreq` (rustls, which pulls `aws-lc-sys` into the build) and extracts it into the target dir. **It doesn't verify a checksum.**
- The GitHub release (published 2026-12-02) lists a per-asset digest: `sha256:953d8087ee14c8cdcd3c4ddc07efcd89bfede85ea3250a2300e35190249a3ef0` for aarch64-apple-darwin, 17.75 MB.
- **Pinning works, verified here:**
  1. Download the tarball once.
  2. Check its sha256 against a value committed to the repo (it matched the GitHub digest).
  3. Build with `CADRUM_PREBUILT_URL=file:///…/occt.tar.xz`, a supported env var with a `file://` scheme. The build log confirmed it used the local file, and the result was correct (K1 volume exact).
- Alternatively, `OCCT_ROOT` can point at a pre-extracted tree.
- Both can be scripted in CI (`curl`, then `shasum -c`, then the env var). Hosting the tarball ourselves (vendoring) uses the same mechanism.

**`source` feature:**
- A **timed clean build succeeded: 2,371 s (39.5 min) wall, 3,354 CPU-s user plus 475 s sys, 683 MB peak RSS, and a 1.7 GB target dir.** That was at load average 5–30 on 10 cores, with other builds running alongside.
- It needs CMake (4.5.1 worked without `CMAKE_POLICY_VERSION_MINIMUM`) and a C++ toolchain.
- The result was correct (K1 volume 23,340.849375).
- It downloads `github.com/Open-Cascade-SAS/OCCT/archive/refs/tags/V8_0_2.tar.gz`, **also without a checksum**. `CADRUM_SOURCE_URL=file://…` allows the same pin-and-verify approach.
- **It isn't vanilla OCCT.** `build.rs` applies 3 bundled patches (`patches/pr1..3.patch`, fixes to sweep and pipe-shell) and stubs 26 files in total. Those are OSD file, process and signal sources, `Standard_StackTrace`, and XCAF visual-material files. It also disables `OCC_CONVERT_SIGNALS`.
- The prebuilt tarball is presumably built the same way, but we can't verify that because the release build isn't reproducible from the crate alone.
- A source build is a once-per-cache cost (the tree lives in the target dir), so it would need CI caching of about 0.5 GB of OCCT output.

### Build time and size
- **Clean release build of the adapter (prebuilt OCCT, including download):** 51.6 s wall (74.7 CPU-s user) at load average about 23–30. An earlier run took 74.5 s while the source build ran in parallel. The 1.4 smoke test measured 20.7 s on a quiet machine.
- **Incremental build** (touching `main.rs`): 15.1 s under load. Most of that is linking against the 19 static OCCT toolkits.
- **Target dir:** 538 MB.
- **Stripped binary sizes:**

  | Binary | Stripped size | Delta against `spikes/hello` (342,920 B) |
  |---|---|---|
  | `kbench-occt` (this adapter: fillet, chamfer, shell, revolve, extrude, booleans, STEP read and write, mesh, plus serde) | 22,649,128 B | **+22.3 MB** |
  | Smoke program (fillet and volume only), prebuilt OCCT | 12,154,664 B | +11.8 MB |
  | Smoke program (fillet and volume only), `source` OCCT | 12,123,752 B | +11.8 MB |

  The source and prebuilt builds are the same size, so the build path doesn't affect size.
- Size grows with the OCCT ops used, from about +12 MB for fillet only to about +22 MB for the full benchmark op set. STEP (TKDESTEP and TKXSBase) accounts for most of the difference.

### Qualitative: API, error handling, maintenance
**API:**
- The API is compact and idiomatic:
  - `Solid::cube`, `cylinder`, `extrude`, `revolve`, `shell`, `fillet_edges`, `chamfer_edges`
  - boolean expressions with `&a - &b` and `.build()`
  - `read_step` and `write_step` over `io::Read` and `io::Write`
  - `mesh(Tessellation { deflection_linear, deflection_angular, relative_linear })`
- Edges and faces are handles with stable `id()`s, and they're selected with plain iterator filters. All 11 constructions took about 300 lines with no workarounds.
- **Gaps relevant to cadApp:**
  - one radius or distance per fillet or chamfer call (no per-edge or variable radius, and no asymmetric chamfer)
  - no draft, no pattern, and no explicit face, edge or vertex history beyond face Modified
  - no direct access to the TopoDS shapes
  - `iter_edge()` and `iter_face()` order is OCCT's explorer order, which is deterministic but undocumented

**Error handling:**
- Fallible ops return `Result<_, cadrum::Error>`, a typed enum (Fillet, Chamfer, Shell, Boolean, Revolve, Io, …) that carries OCCT's message.
- Degenerate-input probes (`kbench-occt --probe`, not scored):

  | Input | Result |
  |---|---|
  | Fillet r = 0 or r < 0 | `Err` |
  | Zero-length line | `Err` |
  | Revolve angle 0 | `Err` |
  | Disjoint intersection | `Err(NotOne(0))` |
  | Garbage STEP file | `Err(Io)` |
  | `Solid::cylinder(0.0, …)` | **Silently returns a zero-volume solid** |
  | `Solid::cube(p, p)` | **Aborts the process** (SIGABRT, uncaught `Standard_DomainError`) |

- The last two happen because the primitive constructors and `mesh_shape` are declared without `Result` in the cxx bridge, so a C++ exception becomes `std::terminate`. `scale`, `mirror` and `rotate` `panic!` on OCCT failure, and `align_*` uses `expect`.
- cadApp would therefore need two things: validate inputs before calling the infallible constructors, and keep OCCT calls that come from user or AI input behind process isolation or a patched bridge. (Patching means making these functions return `Result`, a few lines in `ffi.rs` and `ffi.cpp`.)

**Maintenance:**
- cadrum is a single-author crate (lzpel). Its docs and comments are partly in Japanese, and it releases often (0.9.x, with OCCT 8.0.2 tracked within weeks).
- It owns a patched OCCT build and a prebuilt-binary pipeline, which concentrates risk in one maintainer.
- The MIT wrapper is about 2.5k lines of C++ (`ffi.cpp`) plus about 2k lines of Rust. That's small enough to **vendor and fork** if upstream stalls, and a fork is needed for provenance anyway.
- Determinism is excellent: K10 differences were bit-identical (0.0).
- OCCT robustness was flawless on every case. That includes the vertex blend (K8b), the coplanar booleans (K11b and K11c), and a STEP round trip with B-rep volume preserved to 2e-15.

## Scoring and gates (task 1.10)

Scored 2026-12-13 by rust-architect from the rows in `results/*.jsonl` and the measurements above. Decision: [ADR 0003](../decisions/0003-geometry-kernel.md).

### Scoring rules
- Each criterion is scored **0–5** (half points allowed). **Points = score × weight / 5**, so the maximum is 100.
- **Robustness** has a formula, because it is 30% of the total. The scored set is the 13 cases K1, K2, K3, K4, K5, K6a, K6b, K7, K8a, K8b, K11a, K11b and K11c, with success as defined in "Success per case" (and the K3 fillet-presence rule).
  - base = 5 × successes / 13, rounded to the nearest 0.5;
  - **−0.5 per case that panics or aborts** (a hard fail; in an app, every call would need `catch_unwind` or a child process);
  - **−0.5 per case that returns success with a wrong result** (silent `Ok`). This is worse than `None` for Phase 8, where an AI agent can't see that the geometry is wrong.
- **monstertruck** only ran the cases truck failed. For cases it did not run (K2, K6a, K6b, K8a), it is credited with **truck's result**, since it is a fork with the same boolean and sweep code (its own `difference` passed K7's five holes, so K2 is very likely to pass). This assumption only helps monstertruck.
- **opencascade-rs** (the `opencascade` 0.3.0 crate) is scored **for reference only**, from the 1.4 smoke test. It never ran K2–K11. Its geometry results are **inferred** from OCCT's (same kernel, 7.8.1 instead of 8.0.2) and marked "(inf.)". It was already eliminated in 1.4 by the abort on an impossible fillet.
- Timings were taken under heavy CPU contention (see each section). They are used for order of magnitude only, which is all the performance score needs: the gaps are 100–1,000×.

### Weighted scores
Each cell is **score → points**.

| Criterion (weight) | truck | monstertruck | **OCCT via cadrum** | opencascade-rs (reference only) |
|---|---|---|---|---|
| Robustness (30) | 1.5 → **9** | 2.0 → **12** | 5.0 → **30** | 3.0 → **18** (inf.) |
| Correctness (15) | 2.0 → **6** | 2.0 → **6** | 5.0 → **15** | 4.0 → **12** (inf.) |
| Coverage and Phase 5 path (15) | 1.0 → **3** | 1.5 → **4.5** | 4.0 → **12** | 3.0 → **9** (desk) |
| Build friction (10) | 4.5 → **9** | 5.0 → **10** | 4.0 → **8** | 1.0 → **2** |
| API and maintenance (10) | 1.0 → **2** | 2.0 → **4** | 3.0 → **6** | 1.5 → **3** |
| Performance (10) | 1.0 → **2** | 2.5 → **5** | 5.0 → **10** | 5.0 → **10** (inf.) |
| Binary size (5) | 5.0 → **5** | 4.5 → **4.5** | 2.0 → **2** | 2.0 → **2** |
| License (5) | 5.0 → **5** | 5.0 → **5** | 3.5 → **3.5** | 3.0 → **3** |
| **Total (100)** | **41** | **51** | **86.5** | **59** |

**Arithmetic** (points = score × weight / 5):
- **truck:** 1.5×6 + 2×3 + 1×3 + 4.5×2 + 1×2 + 1×2 + 5×1 + 5×1 = 9 + 6 + 3 + 9 + 2 + 2 + 5 + 5 = **41**
- **monstertruck:** 2×6 + 2×3 + 1.5×3 + 5×2 + 2×2 + 2.5×2 + 4.5×1 + 5×1 = 12 + 6 + 4.5 + 10 + 4 + 5 + 4.5 + 5 = **51**
- **OCCT via cadrum:** 5×6 + 5×3 + 4×3 + 4×2 + 3×2 + 5×2 + 2×1 + 3.5×1 = 30 + 15 + 12 + 8 + 6 + 10 + 2 + 3.5 = **86.5**
- **opencascade-rs:** 3×6 + 4×3 + 3×3 + 1×2 + 1.5×2 + 5×2 + 2×1 + 3×1 = 18 + 12 + 9 + 2 + 3 + 10 + 2 + 3 = **59**

**Robustness arithmetic** (13 scored cases):

| | Successes | Base 5 × s/13 | Rounded | Panics / aborts | Silent wrong `Ok` | Score |
|---|---|---|---|---|---|---|
| truck | 7: K2, K6a, K6b, K8a, K11a–c | 2.69 | 2.5 | 2 (K1, K8b): −1.0 | 0 | **1.5** |
| monstertruck | 9: K2*, K5, K6a*, K6b*, K7, K8a*, K11a–c (* = truck's result) | 3.46 | 3.5 | 1 (K1): −0.5 | 2 (K3, K8b): −1.0 | **2.0** |
| OCCT via cadrum | 13: all | 5.00 | 5.0 | 0 | 0 | **5.0** |
| opencascade-rs | 12 (inf.): all but the impossible fillet | 4.62 | 4.5 | the impossible fillet aborts: −1.5 (see note) | 0 | **3.0** |

Note on opencascade-rs: the abort is −1.5 rather than −0.5 because it is the high-level API's **general** failure mode (`StdFail_NotDone` escapes as `std::terminate`), not one case: any OCCT failure through that API kills the process.

### Rationale per criterion
| Criterion | truck | monstertruck | OCCT via cadrum | opencascade-rs |
|---|---|---|---|---|
| Correctness | Every produced case is within tolerance and watertight, and K10 is bit-identical (4/4). But STEP is 0/4, including truck's own round trip of the unfilleted K2. No B-rep mass properties. Sweeps can silently produce inside-out solids (K6 orientation). | Produced volumes are correct and K10 is bit-identical, and K9c imports OCCT's K1 correctly. But K9a/b/d fail, there are no B-rep mass properties, and two results are wrong while reporting success (already counted in robustness, so not deducted twice here). | All 10 modeling cases watertight with mesh error ≤ 4.1e-4 (K6a, pure faceting) and **B-rep volumes exact to ≤ 1e-15**. K9a/b pass with the B-rep volume preserved to 2e-15. K10 10/10 bit-identical. K9c/d are excluded (see the method section). | K1 volume exact and STEP export works (1.4). Nothing else measured. Same kernel, so 4 rather than 5. |
| Coverage and Phase 5 path | Fillet only on unreleased master, one edge at a time, no corners or closed loops. No shell, chamfer, draft, pattern, mass properties or provenance. STEP can't write fillets. | Multi-edge `fillet_edges`, chamfer and variable radius exist, but are unreliable (silent skips). No shell, draft or provenance. | Fillet (including the vertex blend), chamfer, shell, booleans, revolve, extrude, STEP read and write, and B-rep mass properties all work. Face-level `Modified` history exists. **Missing in cadrum** (all present in OCCT): `Generated`, edge and vertex history, draft, per-edge or variable radius. Adding history is estimated at 1–2 days in a fork. | The whole of OCCT is reachable through `opencascade-sys`, but the high-level API is thin (no volume function). Provenance not examined. |
| Build friction | Pure Rust, 24.0 s clean, but a **git dependency on master** (no crates.io release has fillets). CI not measured. | Pure Rust, 25.8 s clean, from crates.io. CI not measured. | 20.7 s clean locally (51.6 s under load), **CI 90 s uncached and 40 s cached**. Needs network access (or a pinned local tarball) and a C++ compiler for the cxx bridge; no CMake. Incremental builds are link-bound (2.8–15 s); the target dir is 538 MB. | 445 s locally, **28.1 min on CI uncached** (just under the gate), needs CMake. |
| API and maintenance | `Option` with no reason, many panic paths, a low-level fillet API that needs caller-defined geometry enums. No release since 2024-09-20. Bus factor ≈ 1. | Typed `thiserror` errors and a high-level API, but `fillet_edges` returns `Ok` when it skipped edges. One person's fork, 45 stars, 2,361 downloads. | Compact, idiomatic API with a typed `cadrum::Error`. But the primitive constructors and `mesh_shape` are infallible in the cxx bridge (`Solid::cube(p, p)` **aborts**, `Solid::cylinder(0.0, …)` silently returns a zero-volume solid), and `scale`, `mirror` and `rotate` `panic!`. Single maintainer, frequent releases, small enough (about 4.5k lines) to fork. | The high-level API aborts on OCCT exceptions, and it has no volume function. |
| Performance | One boolean takes **4.8–10 s** (K2) and K7's first hole returns `None` after about 1 s. Not interactive. | Booleans about 190 ms each (K7: 971 ms for 5); fillets 2–51 ms. Usable but slow. | Every op **0.2–9.6 ms** and tessellation 0.6–45 ms at 0.01 mm, under a load average of about 75. | Same kernel (inferred). |
| Binary size | +3.6 MB | +4.4 MB | **+22.3 MB** for the full benchmark op set (+11.8 MB fillet only), about 45% of the ~50 MB download target | +19.2 MB for fillet and STEP (1.4) |
| License | Apache-2.0: notices only | Apache-2.0: notices only | MIT wrapper; OCCT is **LGPL-2.1 with the Open CASCADE exception**, statically linked. Obligations: allow relinking (met by publishing our source), provide the (patched) OCCT source, and give attribution and notices. See ADR 0003. | Both the wrapper and OCCT are LGPL-2.1, so there are two LGPL components to comply with. |

### Sensitivity
- OCCT's lead over the next candidate (monstertruck) is **35.5 points**. Giving monstertruck a perfect 5 on both robustness and coverage would bring it to 51 − 12 + 30 − 4.5 + 15 = **79.5**, still below 86.5.
- Zeroing OCCT's binary-size, license and API scores together costs it 2 + 3.5 + 6 = 11.5 points, leaving **75**, still well ahead.
- The result does not depend on the timings (taken under contention), on the monstertruck inheritance assumption, or on the opencascade-rs inferences.

### Hard gates
| Gate | truck | monstertruck | OCCT via cadrum | opencascade-rs (reference) |
|---|---|---|---|---|
| K1 passes | **FAIL** (panic) | **FAIL** (panic) | PASS (rel_err 4.3e-5, 26 faces) | PASS (1.4 smoke: volume exact) |
| K2 passes | PASS (1.2e-4) | not run; presumed PASS (truck's result, and its own `difference` passed K7) | PASS (2.9e-5) | not measured |
| K4 passes | **FAIL** (no shell op) | **FAIL** (no shell op) | PASS (rel_err 0) | not measured |
| K11 (a, b, c) succeed with no panic or abort | PASS (3/3 `none`) | PASS (3/3 typed `error`) | PASS (typed `error`; 2 correct solids). K11b leaves the coplanar faces split (14 faces instead of 6) until `Solid::clean()` is called. | **FAIL** (impossible fillet aborts, exit 134) |
| CI clean build < 30 min, uncached (`macos-latest`) | not measured; expected PASS (pure Rust, about 140 CPU-s locally) | not measured; expected PASS (about 150 CPU-s) | **PASS: 90 s** (1.4 smoke spike, same `cadrum` and prebuilt OCCT). The `source` feature took **39.5 min locally**, which would very likely fail this gate, so it is not the CI path. | PASS, barely: 28.1 min |
| CI build < 5 min, cached | not measured; expected PASS | not measured; expected PASS | **PASS: 40 s** | PASS: 9 s |
| Binary size keeps the ~50 MB download realistic | PASS (+3.6 MB) | PASS (+4.4 MB) | **PASS with a note:** +22.3 MB stripped for the full op set, about 45% of the budget. Recorded as a risk in ADR 0003. | PASS with a note (+19.2 MB) |
| **All gates** | **FAIL** (K1, K4) | **FAIL** (K1, K4) | **PASS** (size noted) | **FAIL** (K11) |

**Result:** OCCT via cadrum is the only candidate that passes every hard gate, and it also has the highest weighted score (86.5 of 100). ADR 0003 adopts it, with the supply-chain, crash-safety, provenance and isolation conditions recorded there.
