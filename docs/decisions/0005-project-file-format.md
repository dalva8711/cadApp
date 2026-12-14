# 0005: Project file format

- **Status:** Accepted (2026-12-14, after the task 1.20 review: [`docs/specs/adr-review.md`](../specs/adr-review.md))
- **Date:** 2026-12-13
- **Phase:** 1 (task 1.18; implemented in Phase 7, migrations hardened in the release phase)
- **Evidence:** [`docs/specs/file-format.md`](../specs/file-format.md) (the format spec) and the prototype in `spikes/file-format/` (16 tests; its numbers are under "Prototype numbers" below).

## Context
cadApp needs a native project format before Phase 5 (feature history) and Phase 7 (save and open) build on it. It's expensive to reverse: once users have files, every change needs a migration forever. The constraints are:

- **The source of truth is the parametric history**, not geometry. Parameters, sketches (entities and constraints), and the ordered feature list are what the user authored. Meshes and B-reps are derived.
- **Phase 5 topological naming.** Features such as fillets and sketches-on-face reference faces and edges of earlier features. Those references must survive rebuilds and parameter edits, so they can't be kernel face or edge indices.
- **Kernel-agnostic.** The kernel (ADR 0003) sits behind `cad-kernel` and might change. Nothing kernel-specific may be the source of truth in the file.
- **Phase 8 AI.** The agent reads and edits the same model through JSON tool calls, and refers to entities by the same IDs.
- **Diffable** in git, **forward and backward compatible**, and **fast to load** (the design brief's goal is instant open).
- Rust only, permissive licenses, and a small binary.

The prototype is in `spikes/file-format/`. The format spec is in `docs/specs/file-format.md`.

## Options considered
1. **Container**
   - **A zip with JSON entries (chosen).** It's the pattern used by 3MF, OOXML, and ODF. It holds text and binary blobs, so one file carries the source, a thumbnail, and a cache. It works with standard tools (`unzip -p`), and the deflate is fast. The cons are that the file isn't plain text in git (fixed by a textconv, below) and that a corrupted zip directory loses everything (mitigated by atomic saves).
   - **A bare JSON file.** It's the most diffable option, but it has nowhere to put a thumbnail or mesh cache except base64. It's large (about 1 MB for 1,000 features against 40–52 KB zipped), and Finder and Quick Look have no thumbnail.
   - **A directory bundle (a macOS package).** It's diffable per file, but it's awkward to email, attach, or upload to printers and forums, and it isn't cross-platform.
   - **SQLite.** It supports incremental saves, but it isn't diffable, the schema migrations are heavier, and it's overkill for documents of a few MB.
2. **Encoding**
   - **JSON via `serde_json` (chosen).** It's universal, the Phase 8 tool schemas are JSON (so the same serde types serve both), and every language and editor has tooling for it. It's the fastest to parse of the formats measured.
   - **RON.** It's nicer to read by hand and has enums and comments. In the prototype it was **4.5× slower to parse** (8.4 ms against 1.9 ms) and **35% larger** pretty-printed (1,351 KiB against 997 KiB). It isn't readable outside Rust, and it has known rough edges with `#[serde(flatten)]`, which unknown-field preservation depends on. (The flattened round trip did work in the prototype.) RON stays rejected unless JSON proves painful by hand.
   - **Binary formats (bincode, MessagePack, CBOR).** These are faster and smaller, but they aren't diffable, and preserving unknown fields is fragile. They're only suitable for the cache.
3. **Face and edge references**
   - **Kernel indices.** These break on any upstream change. This is the classic topological-naming problem, and the option is rejected.
   - **Geometric hints only** (for example a centroid and normal). These are fragile under parameter changes, but useful as a *tie-breaker* hint in a later minor version.
   - **Semantic persistent references (chosen):** `{feature, role, source}` for faces, and an edge as the pair of faces that bound it.

## Decision
A `.cad` file is a **zip** that holds a deterministic, pretty-printed **`document.json`** (the only source of truth) and a **`meta.json`**, plus an optional `thumbnail.png` and an optional, never-trusted `cache/mesh.bin`. It's versioned by an integer **major `schema_version`** with a chain of `migrate_vN_to_vN+1` steps over untyped JSON, plus a **`schema_minor`** for additive changes. Older majors are migrated, unknown fields from newer minors are preserved, and newer majors are refused. Faces and edges are referenced by **persistent semantic IDs**, never kernel indices.

### Container and encoding
| Entry | Required | Compression | Purpose |
|---|---|---|---|
| `meta.json` | yes | deflate | `format: "cadapp"`, `schema_version`, `schema_minor`, and `app_version`. It's tiny and read first, for version gating, recent-files lists, and Quick Look. |
| `document.json` | yes | deflate | The source of truth: parameters, sketches, the ordered feature history, and `next_id` |
| `thumbnail.png` | writers should include it, and readers must tolerate its absence | stored | Finder and Quick Look preview |
| `cache/mesh.bin` | no | deflate | Tessellation cache: an acceleration only, never trusted |

- **Encoding:** UTF-8 JSON, pretty-printed with 2-space indentation and a trailing newline. All lengths are in **millimetres** and angles are in degrees. `units: "mm"` is recorded so that a change would be a visible migration.
- **Numbers** are finite `f64`. `serde_json`'s `float_roundtrip` feature is enabled, so values come back **bit-exact** (tested, including `0.1+0.2`, subnormals, `-0.0`, and `f64::MAX`). Validation refuses NaN and infinity, because JSON would silently write `null`.
- **Dimensions are expressions** (`"thickness / 2"`), not resolved numbers. Resolved values are derived at rebuild.
- **Safety on load:** entries have decompressed-size caps (1 MiB for meta, 512 MiB for the document, 8 MiB for the thumbnail, and 1 GiB for the mesh), enforced with `Read::take` as well as the header size, so a zip bomb can't exhaust memory. Only fixed entry names are read, so there's no path traversal. Every failure is a typed `FormatError`, and nothing panics.
- **Atomic save:** the file is written to a sibling `*.cad.tmp`, then `fsync`ed and renamed over the target. Phase 7 adds autosave and crash recovery on top of this.

### Versioning and migration policy
- **The major `schema_version`** (an integer, currently `2` in the prototype; the real format will start at `1`) is bumped for any change an older reader could misinterpret: a rename, a removal, a semantic change, **a new feature or entity type** (an old app couldn't rebuild it), or a unit change.
- **The `schema_minor`** is bumped for additive, safely ignorable fields, such as optional metadata, colors, or geometric tie-break hints. An old app that ignores them still rebuilds the same geometry.
- **Backward compatibility (new app, old file):** each step `migrate_vN_to_vN+1(&mut serde_json::Value)` runs on untyped JSON, so old Rust types never need to exist. The whole chain runs in memory on load, and the file on disk is untouched until the user saves. Migrations are **never deleted**. Every release keeps a fixture for each historical major, and a test loads it and compares it against the expected current-version JSON. The prototype's v1→v2 step renames a field (`extrude.length` → `distance`), changes a type (numbers → expression strings), and **splits a parameter** (`plate: [60, 40]` → `plate_x` and `plate_y`, with a new ID from `next_id` and token-aware rewriting of `plate.x` and `plate.y` in every expression). A failed step returns `MigrateError { from, reason }`.
- **Forward compatibility (old app, newer minor):** every model struct has a `#[serde(flatten)] extra: BTreeMap<String, Value>`, so fields it doesn't know about load, survive edits, and save back. `schema_minor` is saved as the higher of the file's minor and the app's own. *Tested:* nine unknown fields at every nesting level, including `meta.json`, round trip byte-for-byte equal apart from the one deliberate edit.
- **Forward compatibility (old app, newer major):** the file is **refused** with a typed error before `document.json` is even parsed: *"this file uses project format version 3 (written by cadApp 9.9.9); this copy of cadApp reads up to version 2. Update cadApp to open it."* *Tested* with a `document.json` that isn't JSON at all.
- **Downgrade saving** ("save as an older version") isn't supported. If it's ever needed, it needs a reverse chain and an ADR.
- `meta.json` and `document.json` both carry the version: the document is self-describing for git, AI tools, and copy-paste, while the meta can be read cheaply without the document. If they disagree, that's a `VersionMismatch` error ("damaged file").
- `app_version` is informational only, and it never gates loading.

### Persistent IDs and the topological-naming hook (Phase 5)
- Every parameter, sketch, sketch entity, constraint, and feature has an **ID that is opaque, document-unique, and never reused**. The prototype makes IDs as `prefix + counter` from a persisted `next_id` (`p1`, `s6`, `e7`, `c20`, `f25`). Readers must not parse meaning out of an ID, so the generator can change (for example to random suffixes for git-merge friendliness) without a schema change. The allowed alphabet is `[A-Za-z0-9_]`.
- **Face reference:** `{ "feature": "f25", "role": "side", "source": "e11" }` means "the side face that feature f25 swept from sketch curve e11". The roles are defined per feature type (extrude has `start_cap`, `end_cap`, and `side`; fillet has `fillet`; the full list belongs in the Phase 5 `features.md` spec).
- **Edge reference:** `{ "faces": [FaceRef, FaceRef], "occurrence": 0 }` means the edge shared by two persistently named faces. `occurrence` disambiguates when the two faces meet more than once. It's omitted when it's 0.
- **Resolution is Phase 5's job.** At rebuild, `cad-doc` asks `cad-kernel` for each operation's **provenance** (which output faces came from which input curve or face, and in what role), and maps the persistent reference to the current kernel face. That provenance requirement is what the kernel rubric (ADR 0003) scores. If a reference can't be resolved, the feature fails with a recoverable error and is shown in the history; nothing crashes. Geometric hints (centroid and normal) can be added later as a minor-version tie-breaker, thanks to `extra`.
- Validation on save and load checks that IDs are unique, that sketch and feature references resolve, and that a feature only references **earlier** features (so history order is a valid rebuild order).
- The Phase 8 AI tools use exactly these IDs and these JSON shapes.

### Kernel-agnosticism
`document.json` contains no kernel types, B-rep, or tessellation. It holds only user intent: parameters, sketch geometry, constraints, and feature operations with semantic references. Switching kernels changes the rebuilt geometry within tolerance, but never the file. The mesh cache records the producing **kernel ID** and is discarded on a mismatch. A future `cache/brep.*` (for example a kernel-native B-rep for a faster open) would follow the same cache rules.

### Diffability
- The output is **byte-deterministic**: struct fields are written in declaration order, maps are `BTreeMap`s (unknown keys sorted; `serde_json`'s `preserve_order` feature stays **off**), zip timestamps are fixed to 1980-01-01, the entry order is fixed, and there's no save timestamp in the file. *Tested:* saving the same document twice gives identical bytes, and save → load → save is a fixed point.
- Stable IDs mean an edit diffs as a local change rather than renumbering.
- One downside is that `serde_json`'s pretty printer puts each array element on its own line, which makes the output long and vertical. A custom `Formatter` that keeps short scalar arrays on one line can come later without any format change.
- **`git diff` recipe** (verified in a scratch repo, which showed a one-line `"expr": "60"` → `"65"` diff):
  ```sh
  # .gitattributes (in the repo that stores .cad files)
  *.cad diff=cadapp
  # once per machine
  git config --global diff.cadapp.textconv 'sh -c '\''unzip -p "$0" meta.json document.json'\'''
  git config --global diff.cadapp.cachetextconv true
  ```
  Structural **merging** of `.cad` files is out of scope. Git treats them as binary for merges.

### Cache policy
`cache/mesh.bin` is **never trusted and always regenerable**. Its header holds a magic number, a cache-format version, a hash of the exact `document.json` bytes, and the kernel ID. It's used only if all of these match, the lengths are consistent, every vertex is finite, and every index is in range. Otherwise it's silently discarded (`CacheStatus::Discarded(reason)`), and the load still succeeds. It's always discarded after a migration. *Tested:* valid, other kernel, stale (document.json edited outside the app), truncated, garbage, an out-of-range index, and migrated. The prototype hashes with FNV-1a 64, which is stable across Rust versions. The real implementation should use **BLAKE3** (`blake3` 1.8.9, CC0-1.0 / Apache-2.0) or SHA-256. Writing the cache is optional, and Phase 7 decides whether it's worth it, because it multiplies file size by about 30 (see below).

### Prototype numbers
These were measured on an Apple M4 with a release build. Each figure is the median of 51 runs, repeated 3 times with ±3% spread. The synthetic document has **1,000 features** (100 extrudes and 900 fillets, each fillet with 2 persistent edge references), 100 sketches (each on the previous extrude's `end_cap`), 1,000 entities, 800 constraints, and 50 parameters.

| Measurement | Result |
|---|---|
| `document.json` (pretty) | 997 KiB (compact JSON would be 400 KiB) |
| `.cad` size | **40 KiB** with round coordinates, and **52 KiB** with full-precision solver-style coordinates |
| Save (validate, serialize, and zip) | **3.1 ms** (3.4 ms at full precision) |
| Load (unzip, parse to `Value`, migration check, typed parse, and validate) | **3.8 ms** (3.9 ms at full precision) |
| Parse breakdown | `Value` 2.3 ms; direct typed parse 1.9 ms; validate 0.5 ms |
| `read_meta` only | 1.5 µs |
| With a mesh cache of 201k triangles | 1.2 MiB file; 26 ms to save; 11 ms to load |
| RON (same model) | 1,351 KiB; 1.7 ms to serialize; 8.4 ms to parse |

Loading costs two passes (bytes → `Value` → typed) so that migrations can work on untyped JSON. That adds about 20%, and it's irrelevant at these sizes. If it ever matters, the loader can parse directly to typed when `schema_version == current`. File I/O and rebuild time dominate, not the format.

### Crate placement (consistent with ADR 0001)
The model types, serialization, migrations, validation, and the container all live in **`cad-doc`**, which gains `serde`, `serde_json` (`float_roundtrip`), `zip` (`default-features = false, features = ["deflate-flate2-zlib-rs"]`), and `thiserror`. The cache encodes the kernel-agnostic `Mesh` type from `cad-kernel` (`doc → kernel` is allowed). `cad-ai` reuses the same serde types through `ai → doc`. No crate gains an upward dependency. `cad-app` only calls `cad_doc::load` and `save` and wraps the errors with `anyhow`.

### Dependency licenses
| Crate | Version | License |
|---|---|---|
| `serde` / `serde_derive` | 1.0.230 | MIT OR Apache-2.0 |
| `serde_json` | 1.0.157 | MIT OR Apache-2.0 |
| `zip` | 9.9.0 | MIT |
| `flate2` | 1.1.11 | MIT OR Apache-2.0 |
| `zlib-rs` (the deflate backend) | 0.6.9 | Zlib |
| `crc32fast`, `indexmap`, `typed-path`, and the other transitive dependencies | — | MIT / Apache-2.0 / Unlicense / MIT-0 / Unicode-3.0 (all permissive) |
| `thiserror` | 2.0.21 | MIT OR Apache-2.0 |
| `blake3` (future cache hash) | 1.8.9 | CC0-1.0 OR Apache-2.0 (or Apache-2.0 WITH LLVM-exception) |
| `ron` (comparison only; not adopted) | 0.12.3 | MIT OR Apache-2.0 |

All of these are permissive, and none constrains ADR 0006. **Obligations:** keep each crate's copyright and license notice (collected in `THIRD_PARTY_NOTICES.md`); for the Zlib-licensed `zlib-rs`, also don't misrepresent its origin. Listing it in the notices is enough (ADR 0006). The `ron` and `blake3` rows create no obligation until they are linked. `zip`'s default features (AES, bzip2, zstd, lzma, xz, ppmd, and zopfli) are disabled to keep compile time and binary size down.

## Consequences
- **Easier:** git diffs of designs are readable; AI tools and files share one schema; kernel swaps don't touch files; old files keep opening (the migration chain and fixtures); and newer files fail politely.
- **Harder:** every schema change needs a deliberate major-or-minor decision. Majors need a migration step, a fixture, and an expected-output test, kept forever. Every new model struct must carry `extra` to keep forward compatibility (`deny_unknown_fields` is banned on model types). Persistent references depend on Phase 5 delivering per-operation provenance from the kernel.
- **Committed to:** JSON as the source of truth inside a zip; opaque never-reused IDs; semantic face and edge references; a cache that is never trusted; and output that is deterministic byte for byte.
- **Revisit if:** documents grow large enough that load exceeds about 100 ms (then consider a direct typed parse or compact JSON); git merging of `.cad` files becomes a requirement (then consider merge-friendly IDs and a merge driver); or Phase 5 finds `{feature, role, source}` insufficient for some feature type (then extend through a minor or major bump and update this ADR).
