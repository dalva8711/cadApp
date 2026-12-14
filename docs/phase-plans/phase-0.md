# Phase 0: Setup (detailed plan)

- **Status:** Done
- **Date:** 2026-12-13
- **Source:** `docs/PLAN.md` § Phase 0

## Goal and exit check
All 10 agents exist, `cargo build` and `cargo test` pass on the empty workspace, the CI workflow is defined, and `CLAUDE.md` and the docs structure are in place.

## Tasks
- [x] **0.1 Agents.** Ten agent definitions in `.claude/agents/`.
- [x] **0.2 Docs structure.** `docs/decisions/`, `docs/specs/`, `docs/phase-plans/`, templates, and ADR 0001.
- [x] **0.3 Workspace.** `git init`, `.gitignore`, a Cargo workspace with 6 crates, rustfmt and clippy config, and the CI workflow.
- [x] **0.4 CLAUDE.md.** Project rules, task workflow, and the rule to plan before every phase.
