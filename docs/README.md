# docs/

This folder is the project's memory. Any markdown file that helps track **what has been done**, **what was decided**, or **how something is specified** belongs here. Agents and humans should read it before starting work and update it after finishing work.

## Index

| File | Purpose |
|---|---|
| [PLAN.md](PLAN.md) | The phased build plan, the source of truth for what comes next |
| [DESIGN_BRIEF.md](DESIGN_BRIEF.md) | Product and design decisions from the planning session |
| [PROGRESS.md](PROGRESS.md) | Running log of completed work, one entry per finished task |
| [decisions/](decisions/) | Architecture Decision Records (ADRs), one per major technical choice. Start from `TEMPLATE.md`. |
| [specs/](specs/README.md) | Detailed specs for subsystems, written before they're built |
| [phase-plans/](phase-plans/) | Detailed plan for each phase, **required and approved by the user before the phase starts**. Start from `TEMPLATE.md`. |
| `perf-log.md` | Performance measurements over time, kept by `performance-auditor` (created at the end of Phase 1) |
| [../CLAUDE.md](../CLAUDE.md) | Rules for Claude: the read-first list, the plan-before-each-phase rule, the task workflow, and the engineering rules |
| [../.claude/agents/](../.claude/agents/) | The 10 project agents |

## Conventions

- **Update after every task.** When a task in `PLAN.md` is done, check it off and add a short entry to `PROGRESS.md`.
- **Record decisions.** Any choice that would be expensive to reverse, such as a UI framework, geometry kernel, or file format, gets an ADR in `decisions/NNNN-title.md` with the sections Context, Options, Decision, and Consequences.
- **Write specs before building.** Before a big subsystem is built, write its spec in `specs/`, then build against it.
- **Keep files short and linked.** Prefer several focused files over one huge file, and link them from this index.
