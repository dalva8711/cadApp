# Kernel benchmark (Phase 1, Spike B)

Evidence for ADR 0003 (geometry kernel). The method and cases K1–K11 are defined in task 1.5 (the next section). Build-gate and per-kernel results follow it.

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
| K3 | K2, then fillet the circular edge where the hole meets the top face, r = 1 (convex edge, removes material) | `V(K2) − 2π(R + r − x̄)·r²(1 − π/4)`, with `x̄ = r / (6(1 − π/4))` (Pappus: x̄ is the distance from the fillet axis to the spandrel's centroid) = **22,422.160572** | 8 | Volume and watertight |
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
| K9c | error (pending) | — | — | — | — | — | — | — | — | **Cross-import pending:** `results/step/truck-K1.step` doesn't exist yet. Re-run the adapter once it does. The code already looks for `truck-*.step`, then `monstertruck-*.step`, and compares faces with the source kernel's own count from its jsonl. |
| K9d | error (pending) | — | — | — | — | — | — | — | — | The same, for `truck-K3.step` |
| K10 | **10/10 pass** | — | — | — | — | — | — | — | — | K1–K8b, each run twice in one process. Relative differences in `volume` and `brep_volume` were exactly **0.0** in every case, and faces, edges and triangle counts were identical. |
| K11a | error (desired) | — | — | — | — | — | 9.6 | — | — | `Err(Fillet("radius=15 does not fit … BRepFilletAPI_MakeFillet did not complete"))`. The process survives. |
| K11b | pass | 36,000.000 | 0 | 36,000 | **14** (6) | 28 | 2.4 | 0.8 | 28 | The union is correct and watertight, but the coplanar faces stay split (14 faces). `Solid::clean()` (`ShapeUpgrade_UnifySameDomain`) reduces it to 6. |
| K11c | pass | 20,000.000 | 0 | 19,999.999999999996 | 10 (10) | 24 | 1.7 | 1.0 | 28 | The boolean itself merges the coplanar faces |

**Score:** K1–K8b 10/10 pass. K9a and K9b pass; K9c and K9d are pending the truck export. K10 is 10/10. All three K11 cases succeed. **No case panicked or aborted.**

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
