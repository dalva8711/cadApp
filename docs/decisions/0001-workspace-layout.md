# 0001: Cargo workspace layout

- **Status:** Accepted. Amended 2026-12-14 (task 1.21): third-party placement table and declaration convention ([`adr-review.md`](../specs/adr-review.md) S3, N4), and revisit triggers. Amended again 2026-12-14 (task 2.2, [ADR 0007](0007-ui-layer-structure.md)): new `cad-ui` crate and the `app → ui` edge; GPUI-stack, `serde`, `objc2-foundation`, `thiserror` and `image` placement rows.
- **Date:** 2026-12-13
- **Phase:** 0

## Context
cadApp has clearly separable concerns: UI, rendering, geometry, sketch solving, the document and history model, and the AI agent. Separate crates keep compile times down, enforce boundaries, and let the geometry and solver code be tested without a GPU or a UI.

## Options considered
1. **A single crate with modules.** This is simple, but boundaries aren't enforced and incremental builds are slower as the code grows.
2. **A workspace of focused crates.** This has slightly more boilerplate, but gives enforced layering, parallel compilation, and isolated tests.

## Decision
Use a Cargo workspace under `crates/`:

| Crate | Kind | Responsibility |
|---|---|---|
| `cad-app` (`crates/app`) | bin | Window, UI shell, and wiring everything together |
| `cad-ui` (`crates/ui`) | lib | Design tokens, theme mapping, the `widgets` seam over gpui-component, reusable components, and their view models and events (ADR 0007). Depends on no `cad-*` crate |
| `cad-render` (`crates/render`) | lib | wgpu viewport rendering, camera, and picking |
| `cad-ai` (`crates/ai`) | lib | Claude agent, tool schemas, and API client |
| `cad-doc` (`crates/doc`) | lib | Document model, feature history, parameters, undo, and file I/O |
| `cad-sketch` (`crates/sketch`) | lib | 2D sketch entities and the constraint solver |
| `cad-kernel` (`crates/kernel`) | lib | Geometry kernel wrapper, solids, tessellation, and mass properties |

Dependencies flow one way only: `app → {ui, render, ai, doc}` (plus `app → kernel` for the Phase 1 hello cube, until `cad-doc` owns geometry building), `ai → doc`, `render → kernel`, and `doc → {kernel, sketch}`. `kernel` and `sketch` never depend on UI, rendering, or AI code. `ui` depends on no `cad-*` crate, and only `app` depends on `ui` (ADR 0007).

```
cad-app (bin)
  ├──▶ cad-ui        (depends on no cad-* crate)
  ├──▶ cad-render ──▶ cad-kernel
  ├──▶ cad-ai ──────▶ cad-doc
  ├──▶ cad-doc ─────▶ cad-kernel, cad-sketch
  └╌╌▶ cad-kernel    (Phase 1 hello cube only, until cad-doc builds geometry)
```

Shared settings (edition, lints, and versions) live in the root `Cargo.toml` through `[workspace.package]` and `[workspace.lints]`.

### Third-party dependency convention (amended in task 1.21)
**Every external crate is declared once, with its version and features, in the root `[workspace.dependencies]`.** Each crate that uses it opts in with `name.workspace = true`. Declaring a crate in the workspace table does not make it available everywhere: *which* crate may use it is fixed by the table below, and enforced by code review plus the `cargo tree --invert` CI checks (task 1.25). This replaces ADR 0003's wording ("declared once, in `crates/kernel/Cargo.toml`"); the version and features it states are unchanged.

| Third-party crate | Allowed in | Why | ADR |
|---|---|---|---|
| `cadrum` (`=0.9.3`, no default features) | `cad-kernel` only | OCCT stays behind a cadApp-owned API; no cadrum, `cxx` or `glam` type in any public signature | 0003 |
| `wgpu` (31.x; `std`, `metal`, `wgsl`) | `cad-render` only | The renderer owns the device and surface. `cad-app` doesn't need it: it hands `cad-render` a layer handle | 0002 |
| `gpui` (`gpui-pre =0.3.16`) | `cad-ui`, `cad-app` | UI types stay in the UI crates; `cad-render`, `cad-doc`, `cad-ai`, `cad-kernel` and `cad-sketch` must contain no `gpui*` crate | 0002, 0007 |
| `gpui_platform` (`gpui-pre-platform =0.3.16`, `runtime_shaders`) | `cad-app` (also as a `test-support` dev-dependency); dev-dependency of `cad-ui` (with `test-support`, ADR 0010) | Platform bootstrap belongs to the binary; tests need a platform and a headless renderer | 0002, 0007 |
| `gpui-component`, `gpui-base`, `gpui-kit-assets` (`=0.13.0`) | **`cad-ui` only** | The ADR 0002 wrapper seam (`cad_ui::widgets`); CI checks `cargo tree -i gpui-component` | 0002, 0007 |
| `gpui_apple` (`gpui-pre-apple =0.3.16`) | dev-dependency of `cad-ui` only | Text system for headless golden capture (task 2.8). Already in `Cargo.lock` through gpui-pre | 0010 |
| `test-support` feature of `gpui` / `gpui_platform` | dev-dependencies of `cad-ui` and `cad-app` only, never in a normal dependency | Test contexts for goldens, accessibility-tree and command-registry tests; keeps test code out of the release binary; CI checks the release feature tree | 0007, 0010 |
| `objc2`, `objc2-app-kit`, `objc2-quartz-core` | `cad-app` only (macOS target table) | The `NSView` + `CAMetalLayer` glue lives in the shell | 0002 |
| `bytemuck` (1.x) | `cad-render` only | Safe casts of vertex and uniform data into GPU buffers | 0002 |
| `objc2-core-foundation` (0.3) | `cad-app` only (macOS target table) | Core Foundation types for the `CAMetalLayer` glue | 0002 |
| `block2` (0.6) | `cad-app` only (macOS target table) | The `NSNotificationCenter` block in the Reduce Transparency observer. Already in `Cargo.lock` transitively, no new crate | 0002 |
| `futures` (0.3, no default features, `std`) | `cad-app` only | The mpsc wake-up channel from that observer to the UI. Already in `Cargo.lock` transitively, no new crate | 0002 |
| `objc2-foundation` (0.3.2) | `cad-app` only (macOS target table) | `NSFileManager` Application Support path for settings. Already linked through `gpui-base` and `objc2-app-kit`, so no new crate | 0009 |
| `libc` (0.2) | `cad-app` only | Low-level OS calls in the viewport glue and self-test | 0002 |
| `thiserror` | any crate | Typed errors (CLAUDE.md). In `cad-app` only for module-level errors that tests match on (for example `SettingsError`) | 0007 |
| `anyhow` | `cad-app` only | Library crates use typed errors | — |
| `proptest` | dev-dependency of any crate | Property tests (ADR 0003, condition 2) | 0003 |
| `faer` (Phase 4) | `cad-sketch` only | Solver linear algebra | 0004 |
| `serde`, `serde_json`, `zip` (Phase 7) | `cad-doc` (and `cad-ai` for `serde`) | File format | 0005 |
| `serde` (`derive`), `serde_json` | also `cad-app` | `settings.json` (no `zip`). Already in `Cargo.lock` through GPUI, so not a new crate; added to `[workspace.dependencies]` in task 2.33 | 0009 |
| `image` (0.25, no default features, `png`) | dev-dependency of `cad-ui` only | Golden PNG read/write. Already in `Cargo.lock` through `gpui-pre`, so no new crate | 0010 |
| `serde_json` | dev-dependency of `cad-ui` (also `cad-doc`, `cad-app` per the rows above) | Parses `debug_a11y_tree_json` in the accessibility test harness (task 2.15). Already in `Cargo.lock` through GPUI, so no new crate | 0010 |

Adding a third-party crate means adding a row here (with its license recorded in ADR 0006).

**Cross-platform note.** On macOS, the only wgpu in the build is `cad-render`'s 31.x (`cargo tree -d -e normal --target aarch64-apple-darwin` shows no duplicate). `Cargo.lock` also contains wgpu 30.0.2, pulled by `gpui-pre-platform` through `gpui-pre-wgpu` on Linux and Windows only. That's ADR 0002's "known future conflict", resolved when those ports start.

## Consequences
- The geometry and solver code is testable in plain `cargo test` without a GPU.
- The kernel choice in Phase 1 is isolated inside `cad-kernel`.
- Adding a crate requires updating this ADR. So does adding a third-party crate (the placement table).

## Revisit if
- A crate needs a dependency that points upward, or two crates need each other: split out a lower crate instead, and amend this ADR.
- Compile times show one crate dominating incremental builds (for example, `cad-app` relinking OCCT on every UI edit); consider splitting it.
- A Windows or Linux port starts, and GPUI's wgpu major differs from `cad-render`'s.
