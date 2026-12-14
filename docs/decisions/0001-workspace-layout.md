# 0001: Cargo workspace layout

- **Status:** Accepted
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

Dependencies flow one way only: `app → {render, ai, doc}`, `ai → doc`, `render → kernel`, and `doc → {kernel, sketch}`. `kernel` and `sketch` never depend on UI, rendering, or AI code.

Shared settings (edition, lints, and versions) live in the root `Cargo.toml` through `[workspace.package]` and `[workspace.lints]`.

## Consequences
- The geometry and solver code is testable in plain `cargo test` without a GPU.
- The kernel choice in Phase 1 is isolated inside `cad-kernel`.
- Adding a crate requires updating this ADR.
