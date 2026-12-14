# 0003: Geometry kernel

- **Status:** Accepted (2026-12-14, after the task 1.20 review: [`docs/specs/adr-review.md`](../specs/adr-review.md)). code-reviewer's check of the harness math, required by task 1.10, is done: [`measurement-review.md`](../specs/measurement-review.md) (no blockers).
- **Date:** 2026-12-13
- **Phase:** 1 (task 1.10). Wired into `cad-kernel` in tasks 1.21–1.22; the provenance work is a Phase 5 entry criterion.
- **Evidence:** [`docs/specs/kernel-benchmark.md`](../specs/kernel-benchmark.md) (Spike B, tasks 1.4–1.9; scores and gates in its "Scoring and gates (task 1.10)" section). Raw rows: `spikes/kernel-bench/results/*.jsonl`. Spike code: `spikes/kernel-bench/`, `spikes/occt-smoke/`.

## Context
cadApp needs a B-rep geometry kernel behind `cad-kernel` (ADR 0001). It must:

- **build real 3D-printing parts reliably:** fillets (including at corners and after booleans), chamfers, shells, booleans, revolves, and STEP import and export;
- **never crash** on input from the user or from AI tool calls (CLAUDE.md; Phase 8), and report failures as typed, recoverable errors;
- give **watertight meshes and accurate mass properties** (Phase 6 print-awareness);
- support **topological naming** in Phase 5: per-operation provenance (which result faces and edges came from which inputs), so that ADR 0005's persistent references can be resolved;
- be deterministic, fast enough for interactive rebuilds, and fit the ~50 MB download and < 30 min uncached CI build targets;
- have license obligations we can meet under the project's `MIT OR Apache-2.0` license. The user has said copyleft dependencies are acceptable if each ADR records what they oblige us to do.

The user asked for the decision to follow from research, with no bias toward pure Rust. Spike B ran 11 reference cases (K1–K11) through one kernel-agnostic harness that checks volume against closed-form values, watertightness, face counts, STEP round trips, determinism and failure behavior, with hard gates on K1, K2, K4, K11, CI build time and binary size.

## Options considered
Scores are from the benchmark's weighted rubric (0–5 per criterion, × weight / 5; maximum 100).

1. **truck** (`ricosjp/truck` master @ `f635820`; Apache-2.0). **Score 41. Fails the gates (K1, K4).** Pure Rust, small (+3.6 MB) and quick to build (24 s). But the crates.io releases (`truck-modeling` 0.6.0, `truck-shapeops` 0.4.0, last released 2024-09-20) have no fillets at all; master has a one-edge-at-a-time fillet that **panics** on K1 and on the K8b vertex blend. There is no shell or chamfer, booleans take 5–10 s and return `None` for most hole radii, STEP can't write fillets or round-trip its own K2, and there is no provenance or B-rep mass properties.
2. **monstertruck** 0.4.3 (fork of truck by `virtualritz`; Apache-2.0). **Score 51. Fails the gates (K1, K4).** It adds typed errors, a native chamfer, working booleans (K7) and a multi-edge `fillet_edges`. But that call **panics** on K1 and **returns `Ok` while silently skipping edges** on K3 and K8b. That is the worst failure mode for Phase 8, because an AI agent cannot see that the geometry is wrong. It has no shell op, no provenance, and one maintainer.
3. **OCCT via `opencascade` 0.3.0** (opencascade-rs; LGPL-2.1; OCCT 7.8.1 built from source). **Reference score 59. Fails the K11 gate.** The high-level API lets OCCT C++ exceptions escape, so an impossible fillet **aborts the process** (exit 134). It needs CMake and took 28.1 min uncached on CI, just under the 30 min gate.
4. **OCCT 8.0.2 via `cadrum` 0.9.3** (MIT wrapper, cxx bridge, statically linked headless OCCT). **Score 86.5. Passes every gate.** All 13 robustness cases succeed with no panic or abort; B-rep volumes are exact to ≤ 1e-15; K9a/b STEP round trips and K10 determinism (bit-identical) pass; every op runs in 0.2–9.6 ms. Its costs are binary size (+22.3 MB), a single-maintainer wrapper with a prebuilt-binary supply chain, infallible constructors that can abort on bad input, and partial provenance (face `Modified` only).
5. **Our own cxx bridge to OCCT** (desk option, not prototyped). It would give full control of history and error handling, but means writing and maintaining what cadrum already provides (about 2.5k lines of C++ and 2k lines of Rust) plus our own OCCT build pipeline. Forking cadrum (below) gets the same control for a fraction of the cost.
6. **Fornjot** was eliminated before the spike (its repository is archived).

**Sensitivity.** OCCT via cadrum leads monstertruck by 35.5 points. Giving monstertruck a perfect score on both robustness and coverage (79.5) would not overturn it, nor would zeroing cadrum's size, license and API scores together (75). The two pure-Rust kernels also fail hard gates outright, so the decision does not rest on the weights.

## Decision
**cadApp uses OCCT 8.0.2 through `cadrum` 0.9.3, confined to `cad-kernel` behind a cadApp-owned API.** The dependency is declared once, in the root `[workspace.dependencies]` (the convention set in ADR 0001, amended in task 1.21), and used only by `crates/kernel/Cargo.toml` (`cadrum.workspace = true`):

```toml
cadrum = { version = "=0.9.3", default-features = false }
```

(`default-features = false` drops the `png` feature and its `tiny-skia` dependency, which we don't need.) The decision carries six binding conditions: supply chain, crash safety, kernel isolation, provenance, binary size and CI caching. Each is described below.

### 1. Supply chain: pinned prebuilt tarball with a sha256 check
By default, cadrum's `build.rs` downloads a prebuilt static OCCT from the wrapper author's GitHub releases with **no checksum verification**. The alternative, the `source` feature, builds OCCT from the official `Open-Cascade-SAS/OCCT` tag (also unverified by default) and took **39.5 min** for a clean local build, which would very likely fail the 30-min uncached CI gate. We choose:

**Pin the prebuilt tarball `occt-8_0_2_rev0-<target>.tar.xz` by sha256, and never let `build.rs` reach the network.** For `aarch64-apple-darwin`, the pinned digest is `sha256:953d8087ee14c8cdcd3c4ddc07efcd89bfede85ea3250a2300e35190249a3ef0` (17.75 MB; it matched the GitHub release's own digest, and the pin-and-verify path was tested in tasks 1.8–1.9).

How this is enforced (implemented in tasks 1.21 and 1.25):
- **Committed hashes.** `third_party/occt/SHA256SUMS` lists the digest per target. It is the single source of truth, and it changes only together with the `cadrum` version in `Cargo.toml` and a note in this ADR.
- **One fetch script.** `scripts/fetch-occt.sh` downloads the tarball (from cadrum's release URL, or from our mirror; see below), runs `shasum -a 256 -c` against `SHA256SUMS`, **deletes the file and exits non-zero on a mismatch**, and extracts it to `third_party/occt/<release-name>/` (gitignored).
- **The build fails closed.** `.cargo/config.toml` sets, through `[env]`, `OCCT_ROOT` to that extracted directory (with `relative = true`). cadrum's `build.rs` uses `OCCT_ROOT` when it finds the OCCT headers, libraries and license files there, and then performs no download. It also sets `CADRUM_PREBUILT_URL` to a `file://` path that never exists and whose name says to run `scripts/fetch-occt.sh` first. A missing or incomplete `OCCT_ROOT` then makes cadrum's build script **fail**, with that path in its error output, instead of silently downloading an unverified tarball. (cadrum reads both variables and declares `rerun-if-env-changed` for them, verified in the 0.9.3 source.) Both are set with `force = true`, so a stray shell variable can't bypass them. **Implemented and verified in task 1.21:** with the tree missing, the build fails with `prebuilt fetch failed: read /nonexistent/run-scripts-fetch-occt.sh-first/…` and no `https` download line, even when `CADRUM_PREBUILT_URL` is set to an `https` URL in the shell. `scripts/test-fetch-occt.sh` checks that a wrong hash fails and deletes the file.
- **CI.** Every workflow that builds `cad-kernel` runs `scripts/fetch-occt.sh` before `cargo`, so the sha256 check runs on every CI build, cached or not. A CI step also fails if the build log contains `Downloading prebuilt OCCT from https`.
- **Mirror.** We attach the verified tarball (same hash) to a release in our own repository, so a deleted or replaced upstream asset cannot break or alter our builds. The fetch script tries the mirror if the upstream download fails. The hash check is what guarantees integrity, whichever URL is used. **Status: deferred, needs user approval** (publishing third-party binaries is an outward-facing action). Until then the script tries a mirror only when `OCCT_MIRROR_URL` is set, and otherwise fails with a clear message if upstream is unreachable.
- **Escape hatch.** The `source` feature with `CADRUM_SOURCE_URL=file://…` pointing at a sha256-verified OCCT `V8_0_2` source archive is documented as the fallback if the prebuilt pipeline disappears. A manual (`workflow_dispatch`) job can exercise it. It is not the CI path, because of its build time.
- **Limitation, accepted.** We verify that the tarball is the one we reviewed, not that it was built from the source cadrum claims: the prebuilt release isn't reproducible from the crate alone. The prebuilt and source builds produced identical results and essentially identical sizes (12.15 MB and 12.12 MB smoke binaries), which is consistent but not proof. Revisit if that trust is no longer acceptable (see "Revisit if").
- **Targets.** Only `aarch64-apple-darwin` is pinned now; Windows, Linux and Intel macOS are out of scope for Phase 1. Each new target adds its digest to `SHA256SUMS`.

### 2. Crash safety: validate every input before FFI
cadrum's fallible operations (booleans, fillets, chamfers, shells, revolves, STEP I/O) return a typed `cadrum::Error`, and the benchmark had no panic or abort. But some entry points are declared **without `Result`** in cadrum's cxx bridge, so an OCCT C++ exception there becomes `std::terminate`:
- the primitive constructors (`make_box`, `make_cylinder`, `make_sphere`, `make_cone`, `make_torus`, `make_half_space`), `deep_copy`, `transform_translate`, `mesh_shape`, and the mass-property and query functions;
- measured: **`Solid::cube(p, p)` aborts the process** (SIGABRT, uncaught `Standard_DomainError`), and **`Solid::cylinder(0.0, …)` silently returns a zero-volume solid**;
- in cadrum's Rust layer, `Solid::scale`, `mirror` and `rotate` (and the `Edge` equivalents, `Edge::clone` and `Edge::polygon`) `panic!` when OCCT fails, and the `align_*` helpers use `expect` (kernel-benchmark.md, "Error handling").

Therefore:
1. **Every public `cad-kernel` function validates all of its inputs before any cadrum call** and returns `Err(KernelError::InvalidInput { .. })` otherwise. At a minimum: every number is finite; lengths, radii, distances and thicknesses are above a minimum size (at least OCCT's `Precision::Confusion()`, 1e-7 mm, with a larger documented modeling minimum) and below a documented maximum; box extents are positive on all three axes; direction vectors are non-zero; angles are within (0, 2π]; tessellation tolerances are positive and above a floor; and point lists are non-degenerate (no coincident consecutive points).
2. **Results are post-checked** where OCCT can silently succeed with nonsense: a solid with volume ≤ 0 or no faces is an error, never a value.
3. `cad-kernel` **does not call** cadrum's panicking transforms (`scale`, `mirror`, `rotate`) until they are patched to return `Result` (part of the fork in condition 4), unless the call is wrapped so that a panic becomes a `KernelError` and the inputs are validated first.
4. **Tests are mandatory before `cad-kernel` grows past `make_box`:** a `proptest` property test over every public function, using arbitrary `f64`s including NaN, ±∞, 0, −0, negatives, subnormals and huge values, asserts "returns `Ok` with a valid solid, or a typed `Err`; never a panic or abort". Because an abort can't be caught in-process, these tests run each case in a child process, as the benchmark's `run_case_isolated` does. A `cargo-fuzz` target over the same API is added when the Phase 5 feature ops arrive.
5. **Process isolation** (running kernel operations in a helper process, such as an XPC service, so that an abort in an unvalidated path cannot take down the app and unsaved work) is **a Phase 8 consideration** for AI-driven operations. Phase 7's autosave limits the damage in the meantime. The benchmark's child-process harness shows the pattern is workable.

**Implemented in task 1.22** (`crates/kernel`): `make_box(dx, dy, dz) -> Result<Solid, KernelError>` and `tessellate(&Solid, chordal_tol_mm) -> Result<Mesh, KernelError>`, with `Mesh { positions: Vec<[f32; 3]>, normals: Vec<[f32; 3]>, indices: Vec<u32> }`, an opaque non-`Send` `Solid` (exact `volume_mm3()`, `face_count()`), and a `#[non_exhaustive]` `KernelError` (`InvalidInput { param, value, reason }`, `Kernel { op, message }`, `InvalidResult { op, reason }`). The documented limits are public constants: lengths in [`MIN_LENGTH_MM` = 1e-3, `MAX_LENGTH_MM` = 1e4] mm (the maximum keeps `f32` mesh positions at about 0.001 mm resolution), chordal tolerance in [1e-3, 10] mm, and a fixed angular deflection of 0.1 rad. Angles in this crate are radians in `*_rad` parameters; `cad-doc` converts from the file format's degrees. Tests: watertight edge census, signed mesh volume and B-rep volume against `dx·dy·dz` within 1e-9 relative, exact bounding box, outward normals, every invalid class rejected, and a `proptest` run both in-process and with each case in a child process. A child that crashes after printing its result counts as a failure, and a mutation check (validation disabled) confirmed the harness reports OCCT's SIGABRT (`Standard_DomainError`).

### 3. Kernel isolation: no cadrum or OCCT types outside `cad-kernel`
- `cadrum` appears only in `crates/kernel/Cargo.toml`. No other crate depends on it, directly or by re-export.
- `cad-kernel`'s public API uses **only cadApp-owned types**: an opaque `Solid` (a newtype whose cadrum field is private), `FaceId`, `EdgeId` and `VertexId` (process-local handles valid for one rebuild, like cadrum's TShape-pointer ids; they are never written to `document.json`, which stores only ADR 0005's persistent references), a kernel-agnostic `Mesh` (positions, normals, `u32` indices), an `OpHistory` type for provenance (condition 4), mass-property structs, and a `thiserror` `KernelError` whose variants are ours. OCCT's message is carried as a `String`, never as `cadrum::Error`.
- No `pub use cadrum`, and no public function signature that mentions a cadrum, `cxx` or `glam` type.
- Enforcement: code review, plus a CI check that `cargo tree --invert cadrum` lists only `cad-kernel`. ADR 0005 already requires that nothing kernel-specific reaches the file format.

This keeps the kernel replaceable (see "Revisit if") and keeps `cad-doc`, `cad-render` and `cad-ai` free of FFI concerns, consistent with ADR 0001's layering (`render → kernel`, `doc → kernel`).

### 4. Provenance: fork or extend cadrum for Phase 5 topological naming
Today cadrum exposes only face-level `Modified` pairs (`Solid::iter_history()`), with process-local TShape-pointer ids, for booleans, fillets, chamfers, shells, offsets and `clean`. It does not expose `Generated` (edge → fillet or chamfer face, profile edge → prism or revolve side face), edge or vertex history, explicit deletion, or the prism and revolve `FirstShape`/`LastShape`. The cxx bridge is crate-private, and a second bridge crate can't reach the `TopoDS` handles, so **the route is a cadApp-maintained fork of cadrum**:
- Extend `relay_from_builder` in `ffi.cpp` with `Generated()` relays for edges and vertices, the same template over `TopAbs_EDGE` and `TopAbs_VERTEX` for edge and vertex history, and `Generated`, `FirstShape` and `LastShape` for `MakePrism` and `MakeRevol`. Widen the Rust side to `(kind, relation, post, src)` tuples. **Estimate: 1–2 days**, plus tests.
- In the same fork, make the infallible constructors, `mesh_shape` and the transforms return `Result`. That is a few lines in `ffi.rs` and `ffi.cpp`, and it turns condition 2's aborts into typed errors at the source (validation stays as a second line of defense).
- The fork is pulled in with `[patch.crates-io]`, preferably vendored in-repo (`third_party/cadrum`), so it is reviewed with our code and is part of our published source. Its changes are offered upstream. The fork keeps cadrum's MIT notice.
- `cad-kernel` turns this into a kernel-agnostic `OpHistory` (generated, modified and deleted, for faces, edges and vertices, keyed by cadApp ids). **Persistent naming across rebuilds is `cad-doc`'s job (Phase 5)**: it resolves ADR 0005's `{feature, role, source}` face references, and edges as pairs of faces, against each rebuild's `OpHistory`. OCCT's `BRepTools_History` and `TNaming` are proven building blocks if more is needed.
- **The fork with history is a Phase 5 entry criterion.** Phase 5 starts with a short spec that defines `OpHistory` and the naming algorithm.

### 5. Binary size
The full benchmark op set (fillet, chamfer, shell, revolve, extrude, booleans, STEP read and write, mesh) adds **+22.3 MB** to a stripped release binary; fillet and volume alone add +11.8 MB, and the STEP toolkits are most of the difference. That is about 45% of the ~50 MB download target, leaving roughly 27 MB for the UI framework, wgpu and everything else. The prebuilt and `source` builds are the same size. Mitigations: the workspace release profile (thin LTO, strip) and the linker's dead-stripping; cadrum links only a fixed list of OCCT toolkits. Task 1.26 records the real app's size and compressed download size in `docs/perf-log.md`, and the kernel's share is tracked there from then on.

### 6. CI caching
- Cache the extracted OCCT directory (`third_party/occt/<release-name>/`) with `actions/cache`, **keyed on the hash of `third_party/occt/SHA256SUMS`**, and the Cargo target directory with `Swatinem/rust-cache`. The fetch script still re-verifies a cached tarball's hash before extracting, and skips the download when the extracted tree is already present for the pinned hash.
- Measured (1.4, `macos-latest`): **90 s uncached** (download included) and **40 s cached**. Both are far inside the gates (30 min and 5 min). The target directory is about 538 MB, well within GitHub's cache quota.
- Incremental builds are dominated by linking the 19 static OCCT toolkits (2.8 s on a quiet machine, 15 s under load). Since `cad-kernel` is a leaf crate, edits elsewhere relink but don't rebuild it. Task 1.25 records the real cached CI time.

## Licenses and obligations of the dependencies this ADR adds
Verified 2026-12-13 with `cargo info`, `cargo metadata` and `cargo tree -e normal` on the OCCT adapter, the cadrum 0.9.3 registry source (`Cargo.toml`, `build.rs`, `LICENSE`), and the license files shipped in the prebuilt tarball (`share/doc/opencascade/LICENSE_LGPL_21.txt` and `OCCT_LGPL_EXCEPTION.txt`).

| Component | Version | License | Linked how | What it obliges us to do |
|---|---|---|---|---|
| **Open CASCADE Technology** | 8.0.2, as patched by cadrum (3 patches to sweep and pipe-shell, 26 stubbed files, `OCC_CONVERT_SIGNALS` off) | **LGPL-2.1 with the Open CASCADE exception 1.0** | **Statically** linked into the `cad-app` binary | See "OCCT obligations" below. |
| `cadrum` | 0.9.3 (later our fork) | MIT | Static (Rust plus its C++ bridge) | Keep the copyright and permission notice. |
| `cxx`, `link-cplusplus`, `glam`, `hashbrown`, `indexmap`, `equivalent` | 1.0.206, 1.0.12, 0.34.3, … | MIT OR Apache-2.0 | Static | Keep the notices. |
| `foldhash` | 0.2.0 | Zlib | Static | Don't misrepresent its origin, and keep the notice in any source distribution. Listing it in the third-party notices is enough. |
| Build-only dependencies: `cxx-build`, `cc`, `tar`, `lzma-rust2`, `minreq` (ISC), `rustls`, `aws-lc-sys` (ISC AND Apache-2.0 AND MIT AND BSD-3-Clause, with alternatives) | — | Permissive | **Not linked** into the app; they run only in cadrum's build script | Nothing for the shipped app. With `OCCT_ROOT` set they don't fetch anything, but they are still compiled. |
| `libc++` | macOS system library | Apache-2.0 WITH LLVM-exception | Dynamically linked from the OS | Nothing. |

### OCCT obligations (LGPL-2.1 with the exception), for an `MIT OR Apache-2.0` app
LGPL-2.1 does **not** require cadApp itself to be LGPL or GPL: our own code stays `MIT OR Apache-2.0`, and ADR 0006 can keep that license. Distributing a binary that statically links OCCT does oblige us to:
1. **Allow relinking** (LGPL-2.1 §6). Users must be able to rebuild cadApp against a modified OCCT. Static linking means we must supply our source or object files for this. **We meet it by publishing our complete source** (cadApp is open source, with `Cargo.lock` pinning cadrum), plus `BUILDING.md` documenting how to build against a different OCCT (`OCCT_ROOT`, or the `source` feature with `CADRUM_SOURCE_URL`). Our terms must not forbid modifying the app for the user's own use or reverse engineering it to debug such modifications. MIT and Apache-2.0 don't.
2. **Provide the OCCT source we ship** (§6). Because cadrum patches OCCT, the corresponding source is upstream `V8_0_2` **plus cadrum's patches and stubs**. Each cadApp release links the exact upstream tag and the cadrum version's `patches/`, and attaches (or mirrors) that source next to the binaries. The prebuilt tarball's `OCCT-8_0_2/` directory already contains the patched files, kept there by cadrum for this reason.
3. **Attribution and notices.** The exception (which lets object code containing material from OCCT headers, such as inlined templates, be distributed under our own terms) requires a **prominent notice in the supporting documentation that cadApp uses Open CASCADE Technology**. We put it in the About window, the README and the third-party notices file, and ship `LICENSE_LGPL_21.txt` and `OCCT_LGPL_EXCEPTION.txt` inside the app bundle.
4. **Record this in ADR 0006** (task 1.19). `cargo deny` reads only cadrum's metadata (`MIT`) and can't see OCCT, so the OCCT entry must be written into the third-party notices and the license ADR by hand.

No dependency added here forces a change to the project license. One distribution channel may conflict: the **Mac App Store's** usage terms are widely considered incompatible with LGPL §6 and §10 ("no further restrictions"). Distributing through it would need legal review (see "Revisit if"). Direct download and Homebrew are unaffected.

## Consequences
- **Easier:**
  - The geometry Phases 4–6 need works today: multi-edge and corner fillets, chamfers, shells, booleans (including coplanar ones), revolves, STEP both ways, exact B-rep mass properties for Phase 6, and bit-identical determinism for Phase 5 rebuilds.
  - Failures are typed errors with OCCT's message, which Phase 8 can hand back to the AI agent.
  - The ops are fast enough (milliseconds) for interactive feature rebuilds.
  - OCCT is a 30-year-old, widely deployed kernel with a large body of documentation and prior art (FreeCAD, among others).
- **Harder:**
  - The app carries a C++ dependency through FFI, so a class of failures (aborts) can't be caught in Rust. Condition 2 mitigates this.
  - We take on a fork of a single-maintainer wrapper (condition 4) and an OCCT supply chain (condition 1) that we must keep pinned, verified and mirrored.
  - The kernel is about 45% of the binary-size budget, so the UI framework choice (ADR 0002) and later dependencies must fit in the rest.
  - Builds need a C++ compiler (Xcode command-line tools) and a one-time `scripts/fetch-occt.sh`. Incremental builds are link-bound.
  - LGPL compliance (source offer, notices, relinking documentation) is part of every release from now on.
- **Committed to:** cadrum `=0.9.3` (then our fork), OCCT 8.0.2, the sha256-pinned prebuilt tarball, validation before FFI with abort-safe property tests, a cadApp-owned `cad-kernel` API with no cadrum or OCCT types in it, and the provenance fork as a Phase 5 entry criterion.

### Risks
| Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|
| An unvalidated input reaches an infallible cadrum entry point and aborts the app | Med | High | Condition 2: validation, post-checks, abort-safe property tests, the `Result`-returning fork, autosave (Phase 7), and process isolation for AI operations (Phase 8). |
| cadrum stalls or its maintainer disappears (single author; docs partly in Japanese) | Med | Med | It is small enough (about 4.5k lines) to maintain ourselves, and we fork it anyway for provenance. Our mirror keeps the prebuilt tarball available. The `source` build path is documented. |
| The upstream prebuilt asset is replaced or tampered with | Low | High | The sha256 pin makes the build fail closed; the mirror supplies the reviewed tarball. |
| The prebuilt tarball differs from the source it claims (not reproducible) | Low | High | Accepted trust in the wrapper author, recorded here. A source build can be run manually to compare behavior. Revisit if the threat model changes. |
| The kernel's binary-size share grows as more OCCT toolkits are used | Med | Med | Track it in `docs/perf-log.md` from task 1.26. Link only the needed toolkits. Reconsider STEP if it doesn't earn its share (it is most of the difference between +11.8 and +22.3 MB). |
| The 1–2 day provenance estimate is low, or `Generated` data is insufficient for naming | Med | High | It is a Phase 5 entry criterion, so any overrun is found before feature work depends on it. The fallback is geometric matching (as truck would have needed everywhere) only for the gaps. |
| OCCT thread safety limits parallel rebuilds | Unknown (not tested) | Med | Rebuild serially at first. Test concurrent ops on independent shapes before parallelizing in Phase 5. |
| Mac App Store distribution conflicts with LGPL-2.1 | Low (not planned) | Med | Distribute by direct download and Homebrew; get legal review before any App Store plan. |
| CI or contributors bypass the pin and download unverified OCCT | Low | Med | The build fails closed via the sentinel `CADRUM_PREBUILT_URL`, and CI fails on the download log line. |

### Follow-ups
- **Mirror: deferred, needs user approval.** No cadApp release holds the OCCT tarball yet. Task 1.25 made the mirror opt-in (`OCCT_MIRROR_URL`) so its absence fails cleanly; publishing it waits for the user's go-ahead.
- **CI (task 1.25, done):** the `check` job caches the verified tree keyed on `SHA256SUMS`, runs `scripts/fetch-occt.sh` and `scripts/test-fetch-occt.sh` before `cargo`, fails on a `Downloading prebuilt OCCT from https` log line, and checks that only `cad-kernel` depends on cadrum. Times are in `BUILDING.md`.

### Revisit if
- A pure-Rust kernel (truck, monstertruck, or another) passes K1, K4 and K8b with no panics and no silent `Ok` results, and has face and edge provenance. Then re-run the benchmark, since it would remove the FFI, LGPL and supply-chain costs.
- cadrum goes 6 months without tracking an OCCT release or answering issues, or changes its license. Then take over the fork fully, or move to our own bridge (option 5).
- The upstream prebuilt pipeline disappears or its tarball hash changes without a version bump. Then switch to the mirror or to the source build and re-evaluate the CI time.
- The kernel's share of the shipped binary exceeds 25 MB stripped, or the download misses the ~50 MB target because of it.
- The provenance fork fails its Phase 5 entry criterion.
- Distribution through the Mac App Store is planned (LGPL conflict).
- A production crash is traced to an OCCT abort through a validated path. Then move kernel operations behind process isolation earlier than Phase 8.
