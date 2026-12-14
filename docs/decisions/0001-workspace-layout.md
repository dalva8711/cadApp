# 0001: Cargo workspace layout

- **Status:** Accepted. Amended 2026-12-14 (task 1.21): third-party placement table and declaration convention ([`adr-review.md`](../specs/adr-review.md) S3, N4), and revisit triggers.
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
| `cad-render` (`crates/render`) | lib | wgpu viewport rendering, camera, and picking |
| `cad-ai` (`crates/ai`) | lib | Claude agent, tool schemas, and API client |
| `cad-doc` (`crates/doc`) | lib | Document model, feature history, parameters, undo, and file I/O |
| `cad-sketch` (`crates/sketch`) | lib | 2D sketch entities and the constraint solver |
| `cad-kernel` (`crates/kernel`) | lib | Geometry kernel wrapper, solids, tessellation, and mass properties |

Dependencies flow one way only: `app → {render, ai, doc}` (plus `app → kernel` for the Phase 1 hello cube, until `cad-doc` owns geometry building), `ai → doc`, `render → kernel`, and `doc → {kernel, sketch}`. `kernel` and `sketch` never depend on UI, rendering, or AI code.

Shared settings (edition, lints, and versions) live in the root `Cargo.toml` through `[workspace.package]` and `[workspace.lints]`.

### Third-party dependency convention (amended in task 1.21)
**Every external crate is declared once, with its version and features, in the root `[workspace.dependencies]`.** Each crate that uses it opts in with `name.workspace = true`. Declaring a crate in the workspace table does not make it available everywhere: *which* crate may use it is fixed by the table below, and enforced by code review plus the `cargo tree --invert` CI checks (task 1.25). This replaces ADR 0003's wording ("declared once, in `crates/kernel/Cargo.toml`"); the version and features it states are unchanged.

| Third-party crate | Allowed in | Why | ADR |
|---|---|---|---|
| `cadrum` (`=0.9.3`, no default features) | `cad-kernel` only | OCCT stays behind a cadApp-owned API; no cadrum, `cxx` or `glam` type in any public signature | 0003 |
| `wgpu` (31.x; `std`, `metal`, `wgsl`) | `cad-render` only | The renderer owns the device and surface. `cad-app` doesn't need it: it hands `cad-render` a layer handle | 0002 |
| `gpui` (`gpui-pre =0.3.16`), `gpui_platform` (`gpui-pre-platform =0.3.16`, `runtime_shaders`), `gpui-component`, `gpui-base`, `gpui-kit-assets` (`=0.13.0`) | `cad-app` only | UI types never leave the shell; `cad-render` must contain no `gpui*` crate | 0002 |
| `objc2`, `objc2-app-kit`, `objc2-quartz-core` | `cad-app` only (macOS target table) | The `NSView` + `CAMetalLayer` glue lives in the shell | 0002 |
| `bytemuck` (1.x) | `cad-render` only | Safe casts of vertex and uniform data into GPU buffers | 0002 |
| `objc2-core-foundation` (0.3) | `cad-app` only (macOS target table) | Core Foundation types for the `CAMetalLayer` glue | 0002 |
| `libc` (0.2) | `cad-app` only | Low-level OS calls in the viewport glue and self-test | 0002 |
| `thiserror` | any library crate | Typed errors (CLAUDE.md) | — |
| `anyhow` | `cad-app` only | Library crates use typed errors | — |
| `proptest` | dev-dependency of any crate | Property tests (ADR 0003, condition 2) | 0003 |
| `faer` (Phase 4) | `cad-sketch` only | Solver linear algebra | 0004 |
| `serde`, `serde_json`, `zip` (Phase 7) | `cad-doc` (and `cad-ai` for `serde`) | File format | 0005 |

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
