# cadApp: instructions for Claude

cadApp is a fast, Apple-like CAD app written in Rust for 3D printing. Users can model parts by hand (parametric sketch → features) or have a built-in Claude agent build them, then export STL or 3MF to a slicer.

## Always read first
1. `docs/README.md` (how the docs folder works)
2. `docs/PLAN.md` (the phased plan)
3. The top entries of `docs/PROGRESS.md` (where we left off)
4. The current phase plan in `docs/phase-plans/`, plus any relevant ADRs in `docs/decisions/` and specs in `docs/specs/`

## ⚠️ RULE: plan and think thoroughly before starting any phase
**No code for a new phase (Phase 1 onward) may be written until all of the following are done:**

1. **Think it through.** Re-read the phase in `PLAN.md`, the design brief, every ADR, and the previous phase's summary. Consider the approach, the alternatives, the risks, the unknowns, and how this phase affects later phases (especially the AI agent in Phase 8 and print-awareness in Phase 6).
2. **Use the `planner` agent** to produce `docs/phase-plans/phase-N.md` from `docs/phase-plans/TEMPLATE.md`: tasks with owners and acceptance criteria, risks, out-of-scope items, and the specs or ADRs that are needed first. Consult `rust-architect` (and `ui-designer` for UI phases) on the approach.
3. **Verify facts.** Check current library and API docs (Context7, or the `claude-api` skill for Claude) for every library the phase depends on. Don't plan around remembered APIs.
4. **Ask the user** the plan's open questions. Keep them simple and concise.
5. **Get approval.** Present a short summary of the phase plan and wait for the user's go-ahead. Then mark the phase plan "Approved by user" and start.

If the plan changes significantly mid-phase, update the phase plan and tell the user before continuing.

## Task workflow (every task)
`planner` (the task is in the phase plan) → **implementer** (`geometry-engineer`, `graphics-engineer`, `ui-designer`, `ai-integration-engineer`, or `rust-architect`) → `test-engineer` → `code-reviewer` (+ `ui-designer` for any UI change) → `docs-keeper`.

A task is **done** only when:
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` all pass
- code-reviewer has approved it (and ui-designer too, for UI changes)
- `docs/PROGRESS.md` and the phase plan are updated

At the end of each phase, run `performance-auditor`, verify the phase's exit check, and write the phase summary.

## Engineering rules
- Crate layering is fixed by ADR 0001. Never add a dependency that points "upward" (for example, `kernel` must not depend on `render`).
- Internal units are **millimeters**. Never compare floats with `==`; use explicit tolerances.
- No `unwrap()` or `expect()` on fallible paths outside tests. Library crates use typed errors (`thiserror`).
- Nothing reachable from user input or AI tool input may panic.
- Never log, store in plain text, or commit the user's Claude API key. It lives in the macOS Keychain.
- Every expensive-to-reverse decision gets an ADR in `docs/decisions/`.
- UI must follow `docs/specs/design-system.md`: semantic tokens only, and correct in both light and dark themes.

## Commands
```sh
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
cargo run -p cad-app
```
