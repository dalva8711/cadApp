# Progress Log

Newest entries go at the top. Each entry has the date, the phase and task, a one-line summary of what was done, and links to any new docs or ADRs.

---

## 2026-12-14: Phase 1, task 1.1 (CI housekeeping)
- Phase 0 CI went green on GitHub (run 49197402239).
- Bumped `actions/checkout` from v4 to v7 (Node 24 runtime) to clear the Node 20 deprecation warning.
- Phase 1 plan approved by the user. The license stays MIT OR Apache-2.0 unless a dependency forces GPL.

## 2026-12-13: Phase 0 complete (Setup)
- **Agents:** 10 agents in `.claude/agents/`: planner, rust-architect, geometry-engineer, graphics-engineer, ui-designer, ai-integration-engineer, code-reviewer, test-engineer, performance-auditor, and docs-keeper.
- **Docs:** added `decisions/` (with a template and [ADR 0001: workspace layout](decisions/0001-workspace-layout.md)), `specs/`, and `phase-plans/` (with a template and [phase-0.md](phase-plans/phase-0.md)).
- **Workspace:** ran `git init` on `main`, and created a Cargo workspace with six crates (`cad-app`, `cad-render`, `cad-ai`, `cad-doc`, `cad-sketch`, `cad-kernel`) on edition 2024, with pedantic clippy lints, `rustfmt.toml`, `clippy.toml`, and a release profile (thin LTO, strip).
- **CI:** `.github/workflows/ci.yml` runs fmt, clippy, and tests on macOS. It hasn't run yet because there's no GitHub remote.
- **Verified locally:** `cargo build`, `cargo clippy -D warnings`, `cargo test` (5 tests), and `cargo fmt --check` all pass with zero warnings. `cargo run -p cad-app` prints the version line.
- **Rule added:** `CLAUDE.md` requires thinking the phase through, a planner-written `phase-plans/phase-N.md`, verified library docs, questions to the user, and user approval **before any phase starts**.
- **Next:** plan Phase 1 (technical spikes) under the new rule.

## 2026-12-13: Planning session
- Gathered design preferences (see [DESIGN_BRIEF.md](DESIGN_BRIEF.md)).
- Created `docs/` with README, PLAN, DESIGN_BRIEF, and PROGRESS.
- **Next:** start Phase 0 (Setup) in [PLAN.md](PLAN.md).
