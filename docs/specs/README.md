# Specs

Detailed specifications for subsystems. Write the spec **before** building the subsystem, and keep it updated when behavior changes.

| Spec | Owner agent | Written in |
|---|---|---|
| [design-system.md](design-system.md) | ui-designer | Phase 2 (Draft v1, tasks 2.6 and 2.7) |
| `viewport.md` | graphics-engineer | Phase 3 |
| `sketching.md` | geometry-engineer | Phase 4 |
| `features.md` | geometry-engineer | Phase 5 |
| `specs-panel.md` | geometry-engineer + ui-designer | Phase 6 |
| `file-format.md` | rust-architect | **Written in Phase 1** (task 1.18, Draft). Implemented in `cad-doc` in Phase 7. |
| `ai-tools.md` | ai-integration-engineer | Phase 8 |

## Phase 1 specs and evidence

These are the evidence documents behind the Phase 1 ADRs, plus the reviews. Each one is linked from [../PROGRESS.md](../PROGRESS.md).

| Doc | Purpose | Task |
|---|---|---|
| [file-format.md](file-format.md) | The `.cad` file layout, encoding, versioning, and migration policy (ADR 0005) | 1.18 |
| [ui-spike-results.md](ui-spike-results.md) | UI spike results: GPUI viewport check (1.3), measurements (1.12), scoring, and the ADR 0002 basis | 1.3, 1.12, 1.14 |
| [ui-spike/](ui-spike/) | Per-framework mock-screen notes (`gpui.md`, `iced.md`, `slint.md`) and `design-scoring.md` (blind scoring) | 1.11, 1.13 |
| [kernel-benchmark.md](kernel-benchmark.md) | Kernel method and cases K1–K11, raw tables, and scores (ADR 0003) | 1.4–1.10 |
| [sketch-solver-benchmark.md](sketch-solver-benchmark.md) | Solver survey, cases S1–S5, and results (ADR 0004) | 1.15–1.17 |
| [measurement-review.md](measurement-review.md) | Code review of the spike measurement and correctness code | 1.10, 1.17 |
| [adr-review.md](adr-review.md) | ADR consistency review for ADRs 0001–0006, the 46-item follow-up checklist, and the deferred list | 1.20 |
| [reviews/1.21-1.22.md](reviews/1.21-1.22.md) | Code review of the kernel wiring and box and tessellation | 1.21, 1.22 |
| [reviews/1.24-ui.md](reviews/1.24-ui.md) | UI review of the hello cube, with the Phase 2 carry-over list | 1.24 |
| [reviews/phase-1.md](reviews/phase-1.md) | Phase 1 review, including the exit-check table and the resolutions | 1.27 |
| [screenshots/](screenshots/) | Hello cube screenshots in light and dark | 1.24 |
