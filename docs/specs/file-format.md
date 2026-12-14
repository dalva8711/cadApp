# Spec: `.cad` project file format

- **Owner:** rust-architect
- **Status:** Draft (Phase 1, task 1.18). It's implemented in `cad-doc` in Phase 7.
- **Decision record:** [ADR 0005](../decisions/0005-project-file-format.md)
- **Reference prototype:** `spikes/file-format/` (16 tests, plus `cargo run --release` for the benchmark)

The keywords MUST, SHOULD, and MAY have their usual RFC 2119 meaning.

## 1. File layout
A `.cad` file is a standard zip archive (deflate or stored entries only).

```
part.cad
├── meta.json        REQUIRED  deflate  format tag and versions; read first
├── document.json    REQUIRED  deflate  the source of truth
├── thumbnail.png    SHOULD    stored   preview image (readers MUST tolerate its absence)
└── cache/mesh.bin   MAY       deflate  tessellation cache; never trusted
```

- Writers MUST write the entries in the order above, with a fixed timestamp of `1980-01-01 00:00:00` and Unix mode `0644`, so that the same document always produces the same bytes.
- Readers MUST read entries only by these exact names, and MUST ignore any other entry (newer versions MAY add entries under `cache/` or elsewhere).
- Readers MUST cap decompressed sizes: `meta.json` at 1 MiB, `document.json` at 512 MiB, `thumbnail.png` at 8 MiB, and `cache/mesh.bin` at 1 GiB.
- Writers MUST save atomically: write `<name>.cad.tmp` in the same directory, `fsync` it, then rename it over the target.

## 2. `meta.json`
| Key | Type | Required | Meaning |
|---|---|---|---|
| `format` | string | yes | Always `"cadapp"`. If this is missing or different, the file is "not a cadApp file". |
| `schema_version` | integer ≥ 1 | yes | The major version. It MUST equal `document.json`'s `schema_version`. |
| `schema_minor` | integer ≥ 0 | no (default 0) | The minor version within that major |
| `app_version` | string | yes | The cadApp version that wrote the file. It's informational only and MUST NOT gate loading. |
| *(other)* | any | no | Unknown keys MUST be preserved on re-save. |

```json
{
  "format": "cadapp",
  "schema_version": 2,
  "schema_minor": 0,
  "app_version": "0.1.0"
}
```

## 3. Loading algorithm
1. Open the zip. On failure, report `NotACadFile`.
2. Read `meta.json` and check `format`. If `schema_version` is **greater** than the supported major, refuse with `NewerMajor` (and include `app_version` in the message). Do this **before** reading `document.json`. If it's below the oldest supported major, report `TooOld`.
3. Parse `document.json` into an untyped JSON value. If its `schema_version` differs from `meta.json`'s, report `VersionMismatch`.
4. If its major is older than the current one, apply `migrate_vN_to_vN+1` steps in sequence, in memory. The file on disk is left unchanged.
5. Deserialize to the typed model, ignoring unknown keys but keeping them in `extra`, then **validate** (section 6).
6. Set `schema_minor` to the higher of the file's minor and the reader's own.
7. Read `thumbnail.png` and `cache/mesh.bin` if they're present. Any failure here MUST NOT fail the load (section 7).

## 4. `document.json` top-level shape (major 2)
The output is pretty-printed with a 2-space indent, UTF-8, and a trailing `\n`. Keys are written in the order listed in this spec, and unknown keys follow in sorted order. All lengths are in **mm** and angles are in **degrees**. Numbers MUST be finite.

| Key | Type | Meaning |
|---|---|---|
| `schema_version` | integer | The major version |
| `schema_minor` | integer | It's omitted when it's 0. |
| `units` | `"mm"` | Fixed in major 2 |
| `next_id` | integer | The next value of the ID counter. It only ever increases. |
| `parameters` | `Parameter[]` | `{id, name, expr}` |
| `sketches` | `Sketch[]` | `{id, name, plane, entities, constraints}` |
| `features` | `Feature[]` | The **ordered** history, where array order is rebuild order: `{id, name, suppressed?, op}` |

These are the sub-shapes. Fields marked `?` are omitted when they're false, empty, or 0.

- **`plane`** is either `{"type":"origin","plane":"xy"|"yz"|"zx"}` or `{"type":"face","face":FaceRef}`.
- **Entities** are tagged by `type`. They are `point {id,x,y,construction?}`, `line {id,start,end,construction?}`, and `circle {id,center,radius,construction?}`.
- **A constraint** is `{id, type, entities:[Id], value?:Expr}`. The `type` is one of `coincident`, `horizontal`, `vertical`, `distance`, `radius`, or `fixed`.
- **`op`** is tagged by `type`. An `extrude` is `{sketch, profile:[Id], distance:Expr, operation:"new"|"join"|"cut"}`. A `fillet` is `{edges:[EdgeRef], radius:Expr}`.
- **`Expr`** is a string expression over parameter names, such as `"60"` or `"thickness / 2"`.
- **`FaceRef`** is `{feature:Id, role:string, source?:Id}`.
- **`EdgeRef`** is `{faces:[FaceRef, FaceRef], occurrence?:int}`.

These shapes are the prototype's toy model. Phase 4 and 5 specs extend them (more entity, constraint, and feature types) under the versioning rules in section 5.

## 5. Versioning rules
- **Bump the major version** for anything an older reader could misread: a rename, a removal, a type or semantic change, **a new entity, constraint, or feature type**, or a unit change. Each bump MUST add `migrate_vN_to_vN+1` over untyped JSON, a fixture file for vN, and a test that compares the migrated fixture with the expected current JSON. Migrations are never removed.
- **Bump the minor version** only for additive fields that an older reader can safely ignore and carry along stale, without changing the rebuilt geometry.
- Every object in the model MUST accept and re-emit unknown keys (in Rust, a `#[serde(flatten)] extra: BTreeMap<String, Value>`). `deny_unknown_fields` is forbidden on model types.

## 6. IDs and references
- Every parameter, sketch, entity, constraint, and feature has an `id` that is:
  - **Opaque:** readers MUST NOT parse meaning out of it.
  - **Document-unique** across all kinds.
  - **Never reused** after deletion.
  - Made only of the characters `[A-Za-z0-9_]`.
- The current generator writes a kind prefix plus `next_id` (`p1`, `s6`, `e7`, `c20`, `f25`). Because IDs are opaque, the generator MAY change without a schema change.
- Faces and edges are **never** referenced by kernel index:
  - A face is identified by the feature that created it, its **role** in that feature, and optionally the **source** input it was generated from. For extrude, the roles are `start_cap`, `end_cap`, and `side` (where `source` is the sketch curve that was swept). For fillet, the role is `fillet`. The full role table lives in the Phase 5 `features.md` spec.
  - An edge is the intersection of two face references. `occurrence` (0-based) disambiguates when two faces meet along more than one edge.
- **Validation** (on every save and load) checks that:
  - IDs are unique and well-formed
  - every sketch and feature reference resolves
  - a feature's face and edge references point only to **earlier** features
  - all numbers are finite
- Resolving a reference against real geometry happens at rebuild (Phase 5). An unresolvable reference fails that feature with a recoverable error, and never fails the load.

## 7. `cache/mesh.bin`
The cache is an acceleration only. Everything is little-endian:

```
magic     8 bytes  "CADMESH\0"
version   u32      cache format version (1)
doc_hash  u64      hash of the exact document.json bytes (FNV-1a 64 in the prototype; BLAKE3 planned)
kid_len   u16      followed by kid_len bytes of UTF-8 kernel ID, e.g. "occt 8.0.2 / cadrum 0.9.3" (ADR 0003)
n_verts   u32
n_index   u32
positions n_verts × 3 × f32
indices   n_index × u32
```

The reader uses the cache only if the magic, version, document hash, and kernel ID all match, the remaining length is exact, every position is finite, and every index is less than `n_verts`. Otherwise it's discarded silently. It's always discarded after a migration.

## 8. Viewing diffs in git
```sh
# .gitattributes
*.cad diff=cadapp
# per machine
git config --global diff.cadapp.textconv 'sh -c '\''unzip -p "$0" meta.json document.json'\'''
git config --global diff.cadapp.cachetextconv true
```

## 9. Example `document.json`
This is the prototype's `sample_bracket()`, trimmed to a few items per list.

```json
{
  "schema_version": 2,
  "units": "mm",
  "next_id": 44,
  "parameters": [
    { "id": "p1", "name": "plate_w", "expr": "60" },
    { "id": "p3", "name": "thickness", "expr": "5" },
    { "id": "p5", "name": "edge_r", "expr": "thickness / 2" }
  ],
  "sketches": [
    {
      "id": "s6",
      "name": "Base plate",
      "plane": { "type": "origin", "plane": "xy" },
      "entities": [
        { "type": "point", "id": "e7", "x": 0.0, "y": 0.0 },
        { "type": "point", "id": "e8", "x": 60.0, "y": 0.0 },
        { "type": "line", "id": "e11", "start": "e7", "end": "e8" }
      ],
      "constraints": [
        { "id": "c20", "type": "distance", "entities": ["e7", "e8"], "value": "plate_w" }
      ]
    },
    {
      "id": "s27",
      "name": "Boss",
      "plane": { "type": "face", "face": { "feature": "f25", "role": "end_cap" } },
      "entities": [],
      "constraints": []
    }
  ],
  "features": [
    {
      "id": "f25",
      "name": "Extrude plate",
      "op": {
        "type": "extrude", "sketch": "s6",
        "profile": ["e11", "e12", "e13", "e14", "e23"],
        "distance": "thickness", "operation": "new"
      }
    },
    {
      "id": "f26",
      "name": "Round corners",
      "op": {
        "type": "fillet",
        "edges": [
          { "faces": [ { "feature": "f25", "role": "side", "source": "e11" },
                       { "feature": "f25", "role": "side", "source": "e12" } ] },
          { "faces": [ { "feature": "f25", "role": "side", "source": "e13" },
                       { "feature": "f25", "role": "end_cap" } ] }
        ],
        "radius": "edge_r"
      }
    }
  ]
}
```

The example is compacted for reading. Real files put one key or element per line, as `serde_json`'s pretty printer does. The real format's first shipped major is **1**. The prototype uses 2 only so that it can demonstrate the v1 → v2 migration.
