# docs/

This folder is the project's memory. Any markdown file that helps track **what has been done**, **what was decided**, or **how something is specified** belongs here. Agents and humans should read it before starting work and update it after finishing work.

## Index

| File | Purpose |
|---|---|
| [PLAN.md](PLAN.md) | The phased build plan, the source of truth for what comes next |
| [DESIGN_BRIEF.md](DESIGN_BRIEF.md) | Product and design decisions from the planning session |
| [PROGRESS.md](PROGRESS.md) | Running log of completed work, one entry per finished task. The Phase 1 summary is at the top. |
| [decisions/](decisions/) | Architecture Decision Records (ADRs), one per major technical choice. Start from `TEMPLATE.md`. |
| [decisions/0001-workspace-layout.md](decisions/0001-workspace-layout.md) | ADR 0001: Cargo workspace layout and crate layering (Accepted, amended 2026-12-14 in tasks 1.21 and 2.2: `cad-ui` crate and placement rows) |
| [decisions/0002-ui-framework.md](decisions/0002-ui-framework.md) | ADR 0002: UI framework is GPUI with gpui-component, and the viewport is a `CAMetalLayer` (Accepted 2026-12-14; amended in task 2.2: wrapper is `cad_ui::widgets`) |
| [decisions/0003-geometry-kernel.md](decisions/0003-geometry-kernel.md) | ADR 0003: geometry kernel is OCCT via cadrum 0.9.3 (Accepted 2026-12-14) |
| [decisions/0004-sketch-solver.md](decisions/0004-sketch-solver.md) | ADR 0004: sketch solver is a custom Levenberg–Marquardt solver, with ezpz as the oracle (Accepted 2026-12-14) |
| [decisions/0005-project-file-format.md](decisions/0005-project-file-format.md) | ADR 0005: project file is a zip with JSON, persistent IDs, and migrations (Accepted 2026-12-14) |
| [decisions/0006-project-license.md](decisions/0006-project-license.md) | ADR 0006: project license is MIT OR Apache-2.0 (Accepted 2026-12-14; amended in task 2.5: icon licenses and new placement rows, `deny.toml` unchanged) |
| [decisions/0007-ui-layer-structure.md](decisions/0007-ui-layer-structure.md) | ADR 0007: the `cad-ui` crate (tokens, theme, `widgets` seam, components, view models), depending on no `cad-*` crate (Accepted 2026-12-14) |
| [decisions/0008-command-system.md](decisions/0008-command-system.md) | ADR 0008: one command registry with stable `CommandId`s driving menus, shortcuts, palette and tooltips; the AI uses `cad_doc::Operation`, not UI actions (Accepted 2026-12-14) |
| [decisions/0009-app-identity-and-settings.md](decisions/0009-app-identity-and-settings.md) | ADR 0009: bundle ID `io.github.dalva8711.cad`, `settings.json` in Application Support, reserved Keychain service (Accepted 2026-12-14) |
| [decisions/0010-ui-verification.md](decisions/0010-ui-verification.md) | ADR 0010: UI verification: `render_to_image` goldens, accessibility-tree tests, pinned `macos-26` CI, `REQUIRE_GPU`, SELFTEST and cold-start gates (Accepted 2026-12-14) |
| [specs/](specs/README.md) | Detailed specs for subsystems, written before they're built. The index of specs and evidence is in `specs/README.md`. |
| [specs/design-system.md](specs/design-system.md) | The design system every UI change follows: tokens, both themes, components, motion, accessibility, and the review checklist |
| [specs/file-format.md](specs/file-format.md) | Spec for the `.cad` project file: layout, encoding, versioning, and migrations (Draft, Phase 1 task 1.18) |
| [specs/ui-spike-results.md](specs/ui-spike-results.md) | Evidence for ADR 0002: the GPUI viewport check, measurements, and scoring |
| [specs/ui-spike/](specs/ui-spike/) | UI spike detail: `gpui.md`, `iced.md`, `slint.md`, and `design-scoring.md` (blind design scoring) |
| [specs/kernel-benchmark.md](specs/kernel-benchmark.md) | Evidence for ADR 0003: the kernel method, cases K1–K11, results, and scores |
| [specs/sketch-solver-benchmark.md](specs/sketch-solver-benchmark.md) | Evidence for ADR 0004: the solver survey, cases S1–S5, and results |
| [specs/measurement-review.md](specs/measurement-review.md) | Code review of the spike measurement code (tasks 1.10 and 1.17) |
| [specs/adr-review.md](specs/adr-review.md) | ADR consistency review for ADRs 0001–0006 (task 1.20, APPROVE), plus the follow-up checklist and the deferred list |
| [specs/reviews/](specs/reviews/) | Code and UI reviews: `1.21-1.22.md`, `1.24-ui.md`, `phase-1.md` (the phase review, task 1.27), and `phase-2-ui.md` (the Phase 2 design review) |
| [specs/screenshots/](specs/screenshots/) | Hello cube screenshots, light and dark (`hello-cube-light.png`, `hello-cube-dark.png`) |
| [perf-log.md](perf-log.md) | Performance measurements over time, kept by `performance-auditor`. **Created 2026-12-14** (Phase 1 task 1.26, baseline at commit `1b5847a`). |
| [phase-plans/](phase-plans/) | Detailed plan for each phase, **required and approved by the user before the phase starts**. Start from `TEMPLATE.md`. Phase 1 is in [phase-1.md](phase-plans/phase-1.md). |
| [phase-plans/phase-2.md](phase-plans/phase-2.md) | Phase 2 plan (design system and app shell). Approved 2026-12-14; its status line says where it stands. |
| [phase-plans/phase-2-ui-input.md](phase-plans/phase-2-ui-input.md) | Phase 2 planning input from the ui-designer: spec outline, component build order, verification, risks |
| [phase-plans/phase-2-arch-input.md](phase-plans/phase-2-arch-input.md) | Phase 2 planning input from the rust-architect: `cad-ui` crate, command registry, settings, testing, ADRs 0007–0010 |
| [phase-plans/phase-2-lib-facts.md](phase-plans/phase-2-lib-facts.md) | Library facts for gpui-pre 0.3.16 and gpui-component 0.13.0, checked against the pinned sources |
| [../spikes/README.md](../spikes/README.md) | Throwaway Phase 1 prototypes (`spikes/`), their purpose, the run commands, and the version census. Deleted after Phase 2. |
| [../scripts/](../scripts/) | Helper scripts: `fetch-occt.sh` (sha256-verified OCCT fetch), `test-fetch-occt.sh` (its offline self-test), and `perf-baseline.sh` (the performance baseline) |
| [../BUILDING.md](../BUILDING.md) | How to build the app from a clean checkout, including the OCCT fetch step |
| [../THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md) | Licenses and notices for each third-party crate, following ADR 0006 |
| [../CLAUDE.md](../CLAUDE.md) | Rules for Claude: the read-first list, the plan-before-each-phase rule, the task workflow, and the engineering rules |
| [../.claude/agents/](../.claude/agents/) | The 10 project agents |

## Conventions

- **Update after every task.** When a task in `PLAN.md` is done, check it off and add a short entry to `PROGRESS.md`.
- **Record decisions.** Any choice that would be expensive to reverse, such as a UI framework, geometry kernel, or file format, gets an ADR in `decisions/NNNN-title.md` with the sections Context, Options, Decision, and Consequences.
- **Write specs before building.** Before a big subsystem is built, write its spec in `specs/`, then build against it.
- **Keep files short and linked.** Prefer several focused files over one huge file, and link them from this index.
