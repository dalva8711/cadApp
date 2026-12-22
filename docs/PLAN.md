# Build Plan

Working name: **cadApp** (to be renamed later). The product decisions behind this plan are in [DESIGN_BRIEF.md](DESIGN_BRIEF.md).

**How to use this file:** phases run in order. Each phase ends with an **exit check**, and a phase isn't done until every item in its check passes. Check tasks off as they finish and log them in [PROGRESS.md](PROGRESS.md).

> **Rule: plan before every phase.** Before any code is written for Phase 1 or later, think the phase through, write a detailed plan in `docs/phase-plans/phase-N.md` with the `planner` agent, verify library docs, ask the user any open questions, and get the user's approval. The full rule is in [`CLAUDE.md`](../CLAUDE.md).

| Phase | Status |
|---|---|
| 0: Setup | ✅ Done (2026-12-13) |
| 1: Spikes and decisions | ✅ Done (2026-12-14). Plan: [phase-1.md](phase-plans/phase-1.md) |
| 2: Design system and app shell | 🚧 In progress (plan approved 2026-12-14). Plan: [phase-2.md](phase-plans/phase-2.md) |
| 3–10 | Not started |

---

## Phase 0: Setup

The goal is to give the project the agents, conventions, and scaffolding it needs before any feature work starts.

### 0.1 Agents (`.claude/agents/`)
Create one agent definition file for each role below. Each file states the agent's responsibilities, which docs it must read first, what it must update when finished, and its definition of done.

| Agent | Role |
|---|---|
| **planner** | Breaks the next phase into small, ordered tasks. Keeps `PLAN.md` and `PROGRESS.md` accurate, and flags scope creep and risks. |
| **rust-architect** | Owns the crate layout, module boundaries, error handling, and dependency choices. Writes ADRs in `docs/decisions/`. |
| **geometry-engineer** | Handles CAD math: the B-rep kernel integration, sketch constraint solver, features, booleans, tessellation, and mass properties. |
| **graphics-engineer** | Owns the wgpu viewport, including camera, picking, edge and silhouette rendering, selection highlighting, and frame-time budgets. |
| **ui-designer** | Owns the Apple-like design system (tokens, components, motion, light and dark themes), reviews every UI change against it, and keeps `specs/design-system.md` current. |
| **ai-integration-engineer** | Integrates the Claude API, including the CAD tool schemas the agent calls, the agent loop, streaming, prompt design, and secure API key storage. |
| **code-reviewer** | Reviews every change for correctness, Rust idioms, `unsafe` use, error handling, test coverage, and adherence to the ADRs. Required before a task is marked done. |
| **test-engineer** | Writes unit tests, property tests for geometry (e.g. a volume must stay positive and a mesh must stay watertight), golden-image viewport tests, and end-to-end tests for AI tool calls. |
| **performance-auditor** | Tracks cold start time, binary size, memory use, and viewport fps against the targets, and blocks regressions. |
| **docs-keeper** | After each task, updates `PROGRESS.md`, the docs index, and specs, and makes sure decisions are written down. |

### 0.2 The docs folder as project memory
- `docs/` is the place for any markdown that tracks what's been done and what's been specified. Conventions are in [docs/README.md](README.md).
- Create `docs/decisions/` (ADRs) and `docs/specs/` (subsystem specs).
- Add a root `CLAUDE.md` that tells every agent to read `docs/README.md`, `PLAN.md`, and the latest `PROGRESS.md` entries before starting work.

### 0.3 Repository scaffolding
- Run `git init`, add a `.gitignore`, and set up a Cargo workspace with empty crates: `app` (UI shell), `kernel` (geometry), `sketch` (constraint solver), `render` (viewport), `doc` (document model, history, file I/O), and `ai` (Claude agent).
- Configure `rustfmt`, `clippy` (pedantic where reasonable), and CI on GitHub Actions to build, test, and lint on macOS.
- Write the task workflow into `CLAUDE.md`: **planner → implementer agent → test-engineer → code-reviewer (+ ui-designer for UI changes) → docs-keeper**.

**Exit check:** all agents exist, `cargo build` and `cargo test` pass on an empty workspace, CI is green, and `CLAUDE.md` and the docs structure are in place.

✅ **Done 2026-12-13.** CI went green on 2026-12-14 (run 49197402239). See [phase-plans/phase-0.md](phase-plans/phase-0.md).

---

## Phase 1: Technical spikes and key decisions

The goal is to make the few expensive-to-reverse decisions using evidence rather than guesses. Each spike is a small throwaway prototype, and each one ends in an ADR.

| Spike | Options to evaluate | What decides it |
|---|---|---|
| **UI framework** | GPUI, iced, Slint, egui with a heavy custom theme, or Tauri with a web UI as the fallback | Whether it can achieve the Apple-like look (blur, typography, smooth animation), plus startup time, binary size, and how well it embeds a wgpu viewport |
| **Geometry kernel** | OpenCascade via Rust bindings (mature but brings in a C++ dependency), truck (pure Rust), Fornjot (pure Rust, early) | Whether fillets, chamfers, shells, and booleans are robust, plus STEP support, build complexity, and binary size |
| **Sketch solver** | A custom Rust Newton/LM solver, or bindings to an existing solver such as FreeCAD's planegcs | Stability on 50+ constraints, degree-of-freedom reporting, and speed while dragging |
| **Project file format** | A zipped JSON or RON history plus a cached mesh | Readable diffs, forward compatibility, and load speed |

**Exit check:** four ADRs are merged, and a "hello cube" prototype runs in which the chosen UI shows a kernel-generated box in a wgpu viewport.

✅ **Done 2026-12-14.** ADRs 0002–0006 are Accepted. The hello cube passes SELFTEST and runs at 60 fps at 1440×900 in both themes. The perf baseline is in [perf-log.md](perf-log.md). The phase review (APPROVE) is in [specs/reviews/phase-1.md](specs/reviews/phase-1.md). CI is green on `main` (run 49359100555, `check` and `licenses` jobs). The known gaps and next steps are in the summary at the top of [PROGRESS.md](PROGRESS.md). See [phase-plans/phase-1.md](phase-plans/phase-1.md).

---

## Phase 2: Design system and app shell

The goal is an app that already feels like a polished Mac app before it can model anything.

- Write `specs/design-system.md`, covering color tokens for light and dark, an SF-style type scale, spacing, corner radii, materials (translucent sidebars), shadows, and motion curves.
- Build the core components: toolbar, sidebar, inspector panel, segmented controls, numeric fields with units and scrubbing, popovers, toasts, and a command palette (⌘K).
- Build the window layout: a left sidebar (feature history and bodies), the center viewport, a right inspector (properties and specs), and a bottom timeline.
- Add a theme that follows the system setting with a manual override, and a settings window.
- Make the app native-feeling on macOS, with standard menus and keyboard shortcuts, trackpad gestures, and a proper app icon.

**Exit check:** the ui-designer signs off against the spec, both themes look correct, and cold start is under 1 second.

---

## Phase 3: 3D viewport

- Build a wgpu renderer with smooth shading, crisp edge lines, silhouettes, and soft ambient occlusion or a matcap look.
- Add camera controls: orbit, pan, and zoom with trackpad and mouse, a view cube, standard views, zoom-to-fit, and perspective and orthographic modes.
- Add an infinite grid, origin axes and planes, and a build-plate overlay sized to the printer.
- Add selection and picking of faces, edges, vertices, and bodies, with hover and selected highlights.

**Exit check:** 60+ fps on a 500k-triangle model, and picking is accurate to the pixel. Also carried over from Phase 2 (user decision, 2026-12-22): the blind look score is taken again with the real viewport, against the same target of 4.0.

---

## Phase 4: Sketching

- Sketch on a plane or a planar face, with the camera auto-aligning to it.
- Tools: line, rectangle (corner and center), circle, arc, polygon, slot, spline, construction geometry, trim and extend, offset, and mirror.
- Constraints: coincident, horizontal and vertical, parallel and perpendicular, tangent, equal, symmetric, and fixed. Inferred constraints appear while drawing.
- Dimensions: linear, radial, and angular, editable inline and able to take expressions such as `width / 2`.
- Show constraint status visually: under-constrained geometry in blue and fully constrained geometry in black or white.

**Exit check:** you can draw and fully constrain a bracket profile without friction, and the solver stays stable while dragging.

---

## Phase 5: Solid features and parametric history

- Features: extrude (new, join, cut, or intersect, to a distance or up to a face), revolve, fillet, chamfer, shell, hole (simple, counterbore, countersink), linear and circular pattern, mirror, and draft.
- Build the history timeline: reorder, suppress, edit, and roll back features. Changing any dimension rebuilds the model downstream.
- Add named parameters, a user-defined variable table such as `wall = 2 mm`.
- Undo and redo for everything.
- Support multiple bodies in one part.
- Handle errors gracefully: a feature that fails to rebuild is shown in red with a clear explanation instead of crashing the app.

**Exit check:** a test suite of 20 reference parts (bracket, enclosure, gear, and so on) builds and rebuilds deterministically.

---

## Phase 6: Specifications and print-awareness

- The **specs panel**, which is always visible, shows the bounding box, volume, surface area, center of mass, face and edge counts, and the selected entity's measurements.
- A **measure tool** reports distance, angle, and radius between any picked entities.
- **Material and print estimates**: pick a material such as PLA, PETG, ABS, or TPU to see estimated weight, filament length, and a rough cost.
- **Printability checks**: watertight or manifold status, minimum wall thickness, overhang highlighting past a chosen angle, fit on the build plate, and very small features.
- **Printer profiles**: build volume and nozzle size for common printers.

**Exit check:** the numbers match a reference CAD tool within 0.1% on the reference parts.

---

## Phase 7: Files, import, and export

- Save and open the native project format, with autosave, crash recovery, and a recent-files list.
- **Export STL** (binary, with a resolution setting) and **export 3MF** (with units and color).
- **Open in slicer**: detect installed Bambu Studio, PrusaSlicer, or Cura and hand off the file in one click.
- Import STL as a reference mesh, and import and export STEP for sharing with other CAD tools.
- Show thumbnails in Finder via Quick Look.

**Exit check:** an exported 3MF opens cleanly in all three slicers at the correct scale.

---

## Phase 8: AI agent (Claude)

This is the headline feature. Write `specs/ai-tools.md` before building it.

- **API key settings**: paste a Claude API key, store it in the macOS Keychain (never in plain text), validate it, and choose a model, with the latest Claude models as the default.
- **Chat panel**: a docked, Apple-style chat with streaming responses, image attachments such as a sketch or photo of the part to copy, and suggested prompts.
- **Tool use**: expose the CAD operations from Phases 4–6 as Claude tools, for example `create_sketch`, `add_rectangle`, `add_constraint`, `extrude`, `fillet`, `set_parameter`, `get_model_specs`, and `check_printability`. Claude builds the part step by step.
- **Editable result**: each AI step lands in the history timeline, tagged as AI-made, and the user can edit, undo, or ask for revisions such as "make the walls thicker."
- **Self-checking**: the agent calls the specs and printability tools to verify its work, and optionally looks at viewport snapshots.
- **Safety and cost**: show token use and cost per request, offer a cancel button, and treat the whole AI change as a single undo step.

**Exit check:** for 15 benchmark prompts (e.g. "a phone stand at 60°" or "a box with a snap-fit lid for an 80×50×30 mm board"), the agent produces a valid, printable, editable model in at least 12.

---

## Phase 9: Polish and onboarding

- First-run onboarding: a short interactive tour and a "make your first part" tutorial.
- A template gallery with common printable starters.
- Micro-interactions and motion polish, empty states, and helpful error messages.
- Accessibility: VoiceOver labels, full keyboard navigation, and contrast checks in both themes.
- A performance pass covering cold start, memory use, and large models.

**Exit check:** a first-time user can make and export a simple part in under 5 minutes without help.

---

## Phase 10: Packaging and release

- A signed and notarized macOS `.dmg` and auto-update.
- Crash reporting (opt-in) and versioned file-format migrations.
- Windows and Linux builds.
- A simple website and README with screenshots.

**Exit check:** you can install it on a clean Mac, open it, model a part, and print it.

---

## Later ideas (not scheduled)
- Assemblies and joints
- Direct printer connection (Bambu, Prusa Connect, OctoPrint)
- Built-in slicer preview
- Text and emboss features, threads, and organic sculpting
- Sharing parts through a community gallery
