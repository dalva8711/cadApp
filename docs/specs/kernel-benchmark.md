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
