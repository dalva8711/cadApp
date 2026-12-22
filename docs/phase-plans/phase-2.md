# Phase 2: Design system and app shell (detailed plan)

- **Status:** Approved by user (2026-12-14). In progress.
- **Date:** 2026-12-14
- **Source:** `docs/PLAN.md` § Phase 2
- **Inputs:** [phase-2-ui-input.md](phase-2-ui-input.md) (ui-designer), [phase-2-arch-input.md](phase-2-arch-input.md) (rust-architect), [phase-2-lib-facts.md](phase-2-lib-facts.md) (library facts checked against the pinned sources), [ADR 0001](../decisions/0001-workspace-layout.md), [ADR 0002](../decisions/0002-ui-framework.md), [reviews/1.24-ui.md](../specs/reviews/1.24-ui.md), [reviews/phase-1.md](../specs/reviews/phase-1.md)

## Questions for the user (answer before starting)
Each question has a recommended default. "Use the defaults" is a fine answer.

1. **Sidebar look.** Should the left sidebar be see-through and "frosted" like Finder and Notes? On some Macs, or with "Reduce transparency" turned on, it would fall back to a plain soft-gray panel automatically.
   *Default: yes, frosted, with the automatic plain fallback.*
2. **Highlight color.** Should selected buttons and highlights use the accent color chosen in your Mac's System Settings, or one fixed cadApp color?
   *Default: follow your Mac's accent color, as Apple's own apps do.*
3. **Units.** Should cadApp show millimeters only for now, with inches possibly added later as a setting?
   *Default: millimeters only. Slicers and 3D printing work in mm.*
4. **Name and icon.** OK to keep the working name "cadApp" and a simple placeholder icon (a rounded square with a clean cube) until closer to release?
   *Default: yes. The name is decided before packaging (Phase 10). The internal app ID chosen now won't need to change.*

### Answers (user, 2026-12-14)
1. Sidebar: **frosted**, with the automatic plain-gray fallback (default).
2. Highlight color: **one fixed cadApp accent color** (not the default). The accent is a design-system token with a light value and a dark value. There is no Accent setting, and the contrast test checks only the fixed accent. Tasks 2.13, 2.14 and 2.34 follow this.
3. Units: **millimeters only** (default).
4. Name and icon: **keep "cadApp" and a placeholder cube icon** until near release (default).

Already decided in `PLAN.md`, so not asked again: the theme follows the Mac's light/dark setting, with an override in Settings.

## Goal and exit check
Make the app feel like a polished Mac app before it can model anything. Every check is automated. No step depends on someone looking at the screen by hand.

**Exit check (measurable):**
- [ ] **ui-designer sign-off against the spec.** `docs/specs/reviews/phase-2-ui.md` says APPROVE, with every item in the review checklist of `docs/specs/design-system.md` passing and no blockers.
- [x] **Not met, accepted by the user (2026-12-22): 3.5, scored again at the end of Phase 3.** Blind look re-score of at least 4.0, using the 1.13 rubric, done by a ui-designer in a clean context working only from the images. A score below 3.5 reopens ADR 0002, as its "Revisit if" section says.
- [ ] **Both themes correct:**
  - shell and component-gallery goldens pass in light and dark
  - the WCAG contrast test passes for every text/surface pair in both themes
  - SELFTEST shows that a live system theme switch changes the shell, the `NativeView` background and the renderer clear color
  - zero unlabeled nodes in the accessibility tree
- [ ] **Cold start under 1 s.** Measured on the bundled `.app` from launch to the first frame that shows both the shell and the first viewport frame. The CI median of 3 runs must be under 1000 ms (hard fail). The local median is logged in `perf-log.md` and must stay under 2× the Phase 1 baseline (about 230 ms).
- [ ] **PLAN.md scope delivered:**
  - `specs/design-system.md`
  - toolbar, sidebar, inspector, segmented control, numeric field with units and scrubbing, popover, toasts, ⌘K palette
  - the four-region layout
  - theme follows the system, with an override in a Settings window
  - native menus and shortcuts, trackpad gestures, and an app icon in a `.app` bundle
- [ ] **CI green on `main`:** fmt, clippy, tests, licenses, goldens, SELFTEST (on the bundled app, with `REQUIRE_GPU=1`) and the cold-start gate.

## Approach

**Decisions first, then risky spikes, then build.**
1. Four ADRs and the design-system spec come first, because every later task builds against them.
2. Four time-boxed spikes then retire the unknowns before any component work:
   - golden-image capture
   - the accessibility tree
   - live-resize lag
   - window blur
3. Components then land in the ui-designer's build order. Each one ships with its tokens, all states, accessibility labels and goldens before the next one starts.

**Key design choices** (details in the input memos):
- **A new `cad-ui` crate** (ADR 0007).
  - It holds the tokens, the theme mapping, the `widgets` seam (the only importer of `gpui-component`) and the components.
  - It depends on no `cad-*` crate. Components render plain view models (`TreeModel`, `InspectorModel`, `TimelineModel`) and emit plain events.
  - `cad-app` keeps the window, menus, `AppState`, settings, viewport glue and fixtures, and converts tokens into `cad_render::Theme` (this fixes N7).
  - Why a crate rather than a folder: component tests then build without OCCT, the seam is enforced by CI (this fixes N4), and the Phase 8 chat panel has a home.
- **One command registry** (ADR 0008).
  - Stable, namespaced `CommandId`s, each turned into a GPUI action. The menu bar, keybindings, tooltips and the ⌘K palette are all generated from this one table.
  - `Doc` commands are registered but disabled until Phase 5.
  - The Phase 8 AI calls `cad_doc::Operation`s, not UI actions.
- **App identity and settings** (ADR 0009).
  - A neutral bundle ID, so it survives a rename.
  - `settings.json` lives in Application Support, with a schema version, preserved unknown keys, atomic writes, and a corrupt-file fallback.
  - The Keychain service name for Phase 8 is reserved now.
- **UI verification** (ADR 0010).
  - Goldens use `VisualTestAppContext::capture_screenshot` (`render_to_image`), which needs no Screen Recording permission. The `test-support` feature is a dev-dependency only.
  - Accessibility tests use `Window::debug_a11y_tree_json()`, plus a real `NSAccessibility` walk in SELFTEST.
  - The CI runner image is pinned, and CI-generated goldens are canonical. Tolerance: per-channel delta ≤ 2, and ≤ 0.1 % of pixels differ.
  - `REQUIRE_GPU=1` and the cold-start gate are CI requirements.
- **Vibrancy (reconciling the two memos).**
  - Task 2.11 is a cheap 2-hour upfront check: whole-window `WindowBackgroundAppearance::Blurred`, translucent `surface.sidebar` and `surface.toolbar` tokens, opaque panes elsewhere, and an opaque fallback step (also used when macOS "Reduce transparency" is on, and for goldens).
  - The 1-day spike that hosts an `NSVisualEffectView` in a `NativeView` behind the sidebar (2.40) runs **only if** the blind re-score is below 4.0 and the sidebar material is named as a cause.
  - This matches the architect's cost concern and still gives the ui-designer early evidence.
- **No GPUI-stack upgrade in Phase 2.** gpui-pre 0.3.16 is still the latest, and gpui-component 1.0 is still on `gpui =0.3.0` without AccessKit. Upstream is re-checked once, at the phase review.
- **Reuse before building.** Toolbar, tree, popover, menu, notification, command, setting and tooltip are wrapped from gpui-component. Only two components are custom:
  - the segmented control (the macOS thumb doesn't match gpui-component's tabs)
  - `NumberField` (it needs units, scrubbing and an accessible value)
  - Each component task records whether it wraps or forks.

**Specs and ADRs that must exist before component code (tasks 2.2–2.7):** ADR 0007 plus the amendments to ADR 0001 and 0002; ADR 0008; ADR 0009; ADR 0010 plus the amendment to ADR 0006; `docs/specs/design-system.md`.

**Phase-wide rules:**
- **Commits.** One commit per task, prefixed with the task number (`2.13: tokens`), pushed after each task.
- **Startup budget.** No task may add more than 30 ms to cold start. `scripts/perf-baseline.sh` runs in each UI task's test step.
- **Look-ahead.** View models include `AiMade` and `Error` row states and `PropValue::Length` in mm now, because Phases 5, 6 and 8 need them and adding a variant later would churn the goldens.

## Risks
| Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|
| Window blur doesn't read as a sidebar material, or behaves differently across machines | Medium | Medium | 2.11 upfront check; opaque fallback that already looks right; conditional 2.40 spike; goldens always use the opaque step |
| The accessibility tree in GPUI 0.3.16 lacks control semantics (slider value, selected, expanded) | Medium | High (ADR 0002 revisit trigger) | 2.9 gallery spike lists the gaps before component work; prefer gpui-component's accessible primitives; fall back to labels that carry state ("Light, selected"); a local `[patch]`, not a framework change, if a fork is ever unavoidable |
| `CAMetalLayer` lags or shows gaps during live resize; `contentsScale` goes stale (N3) | Medium | Medium | 2.10 synthetic resize spike before the shell layout is final; ADR 0002 mitigations (matching background, main-thread resize, `presentsWithTransaction`) |
| Golden images are flaky (fonts, AA, OS version, GPU) | Medium | Medium | Pinned runner image, CI goldens canonical, perceptual tolerance, fixed 2× scale and clock, viewport masked, few goldens; local OS mismatch only warns |
| `render_to_image` captures only GPUI's scene, not the `NativeView` viewport | Certain | Low | The viewport keeps its own offscreen goldens; the blind-score images composite the offscreen viewport render into the viewport rectangle (2.39) |
| Restyling gpui-component to look like macOS costs more than expected | Medium | Medium | Tokens are mapped onto its `Theme` in one place; a fork-vs-wrap decision per component; the segmented control, `NumberField` and the sidebar tree are custom (the tree since task 2.9, for accessibility) |
| Scope creep in `NumberField` (expressions) and the palette (fuzzy search, recents) | Medium | Medium | Expressions are out of scope (Phase 4/5); the palette has simple fuzzy ranking only; Settings is limited to Appearance |
| CI time and macOS runner capacity grow with goldens, SELFTEST and the bundle | Medium | Low | `cad-ui` tests don't link OCCT; cached builds; one SELFTEST run; record the CI time in 2.41 |
| Cold start regresses (fonts, icons, second window, settings I/O) | Low | High (exit check) | Per-task 30 ms budget; settings read is small, synchronous and bounded; the settings window is created lazily; async viewport readiness (N2) is held in reserve |
| `test-support` leaks into the release binary | Low | Medium | Dev-dependency feature only; CI checks `cargo tree -e features -p cad-app` in release (2.38) |
| A corrupt `settings.json` crashes the app | Low | High | Typed load with a fallback to defaults, rename to `.bad`, a toast, and a fuzz-style test (2.33) |
| GPUI-stack churn mid-phase | Low | High | Exact pins; no upgrade in Phase 2; any bump is its own PR, gated by SELFTEST, the accessibility test and the goldens |

## Out of scope
- **Modeling:** sketching, features, picking, and real document binding. Panels are fed by fixtures only, and `Doc` commands are disabled with "Available in a later version".
- **Viewport rendering work** (Phase 3): edge lines and silhouettes (1.24-ui item 4, rendering part), view cube, standard views, grid, build plate. Phase 2 adds viewport color tokens and trackpad orbit/zoom only.
- **Inches or other units** (unless the user answers question 3 otherwise), and expressions in numeric fields.
- **Settings beyond Appearance:** theme and a read-only "Units: Millimeters" placeholder. Printer profiles are Phase 6, and the API key is Phase 8.
- **Real timeline content:** a placeholder strip only.
- **An increased-contrast theme:** noted as future work in the spec.
- **A keymap editor:** shortcuts come from the registry only.
- **Distribution:** signing, notarization, DMG and auto-update (Phase 10). Windows and Linux.
- **Onboarding and localization.**
- **Upgrading gpui-pre or gpui-component.**
- **Deleting `spikes/`.** That happens after Phase 2 is done, per `spikes/README.md`.

## Tasks
Ordered by dependency, with risky work first. Each task takes about half a day or less, except where a time-box says otherwise. Every implementation task follows the CLAUDE.md workflow: implementer → test-engineer → code-reviewer (plus ui-designer for UI) → docs-keeper. UI acceptance always includes goldens in both themes and an accessibility-tree assertion.

### A. Housekeeping
- [x] **2.1 Phase 1 doc hygiene** (owner: docs-keeper). Done 2026-12-14, see [PROGRESS.md](../PROGRESS.md).
  - Fix the stale "CI-green pending" text at `PLAN.md:67`, `PROGRESS.md:26` (exit-check row) and `PROGRESS.md:32` ("Cached CI time not recorded"). CI went green at run 49359100555, and `BUILDING.md` already records the cached times (2 min 9 s and 2 min 32 s).
  - Confirm that no `CACHED_TIME` placeholder remains in `BUILDING.md`.
  - Tick the checkboxes for items 1–24 in [adr-review.md §6](../specs/adr-review.md) after checking each one against [reviews/1.21-1.22.md](../specs/reviews/1.21-1.22.md) and the code. Leave any item that can't be verified unticked, with a note.
  - Acceptance: `grep -n "pending\|CACHED_TIME" docs/PLAN.md docs/PROGRESS.md BUILDING.md` finds no stale Phase 1 CI text, and items 1–24 are ticked or annotated.

### B. Decisions and spec (before any component code)
- [x] **2.2 ADR 0007: UI layer structure, plus amendments to ADR 0001 and 0002** (owner: rust-architect)
  - Covers:
    - the `cad-ui` crate and the `app → ui` edge
    - "`cad-ui` depends on no `cad-*` crate"
    - the view-model and event boundary
    - placement rows: the gpui-component, gpui-base and gpui-kit-assets crates go in `cad-ui` only; `cad-app` keeps `gpui` and `gpui_platform`; `serde` and `serde_json` are added to `cad-app` for settings; a PNG crate goes in as a dev-dependency if 2.8 needs one
    - ADR 0002 updated to say `cad_ui::widgets`
  - Acceptance: the ADR is Accepted after code-reviewer review, and the ADR 0001 tables and diagram match it.
- [x] **2.3 ADR 0008: command system** (owner: rust-architect; consult ai-integration-engineer)
  - Covers:
    - `CommandId` format `^[a-z]+(\.[a-z0-9_]+)+$` (digits allowed after the namespace, so `export.3mf` is valid; widened in the ADR 0008 review), with IDs treated as public API (deprecate by alias, never rename)
    - `CommandSpec` fields
    - registry → GPUI actions, menus, keybindings, palette and tooltips
    - the `Ui` and `Doc` kinds, with availability predicates
    - "the AI uses `cad_doc::Operation`, not UI actions"
    - the narrow allowlist trait for `Ui` commands, decided in Phase 8
  - Acceptance: Accepted, with the invariant-test list written into the ADR.
- [x] **2.4 ADR 0009: app identity and settings storage** (owner: rust-architect)
  - Covers:
    - a neutral bundle ID that is independent of the product name
    - `~/Library/Application Support/<bundle-id>/settings.json` (path resolved through `objc2-foundation`, with no new crate)
    - `schema_version`, preserved unknown keys, atomic write plus `fsync` plus rename, and a ~500 ms debounce
    - the corrupt-file policy (defaults, `.bad` rename, toast)
    - the `CADAPP_CONFIG_DIR` test override
    - the reserved Keychain service `<bundle-id>.claude-api`
    - "no secrets in settings"
  - Acceptance: Accepted, and the bundle ID is written down.
- [x] **2.5 ADR 0010: UI verification, plus an amendment to ADR 0006** (owner: rust-architect, with test-engineer)
  - Covers:
    - goldens via `render_to_image`, with `test-support` as a dev-dependency only
    - the pinned CI runner image, CI goldens canonical, `UPDATE_GOLDENS=1`, the tolerances, and diff artifacts
    - accessibility-tree tests (logical and `NSAccessibility`)
    - `REQUIRE_GPU=1`
    - the cold-start CI gate (median of 3, under 1000 ms) and the redefined `FIRST_PRESENT_MS`
    - the SELFTEST CI contract
  - ADR 0006 gets the license of the CAD icon set (Lucide is ISC/MIT, plus our own SVGs) and the rows for any new crates.
  - Acceptance: Accepted, and the `cargo deny` license list is unchanged or updated.
- [x] **2.6 design-system.md, part 1: foundations** (owner: ui-designer)
  - Sections 1–9 of the ui-designer memo:
    - principles
    - two-layer tokens (private primitives; semantic `group.role[.state]`), each with a light and a dark value, in a machine-readable table
    - type scale (named steps only, tabular figures)
    - 4 pt spacing grid, control heights, hit targets of at least 28 pt, panel sizes
    - radii and shadows
    - materials, with the opaque fallback and the "Reduce transparency" rule
    - motion (120/180/250 ms) and the reduce-motion rule
    - Lucide at 16 pt with its native 2-unit stroke on the 24 grid, plus custom CAD glyphs on the same grid and stroke (changed in the design-system review from a tuned 1.5 stroke: tuning would mean rewriting every SVG, and the native stroke matches the rest of the set)
  - Acceptance: the token table parses (2.14 will test it); rust-architect confirms every item can be built at the pins.
- [x] **2.7 design-system.md, part 2: components, layout, accessibility, review checklist** (owner: ui-designer)
  - Sections 10–15:
    - a state matrix per component (a missing state is a review blocker)
    - the component catalog (anatomy, tokens, keyboard behavior, accessibility role and label rule)
    - layout: four regions, a minimum window of 960×600, collapse rules, and focus order toolbar → sidebar → viewport → inspector → timeline
    - accessibility rules
    - empty, error and loading patterns, with plain-language copy for beginners
    - the review checklist and a changelog
  - Acceptance: every PLAN.md Phase 2 component has a catalog entry, and the checklist is what 2.42 signs against.

### C. De-risk spikes (time-boxed; each ends in a written finding in the phase plan or ADR)
- [x] **2.8 Spike: golden capture** (owner: test-engineer; time-box 4 h)
  - Depends on: 2.5
  - Render a small GPUI view with `VisualTestAppContext` at 2× in both themes, capture it with `capture_screenshot`, compare it with the tolerance, and run it twice for determinism.
  - Confirm the main-thread harness: `MacPlatform::new` requires the main thread, so the golden tests run in a `[[test]] harness = false` target whose `main` creates one platform on the main thread and runs the cases serially. Also check whether `HeadlessAppContext` + `current_headless_renderer` works off the main thread under the normal harness; if it does and is stable, it may become the default (ADR 0010 §2).
  - Acceptance: the capture is byte-stable across two runs on the M4 and on CI, or the measured noise is recorded and the ADR 0010 tolerance adjusted. The chosen capture context and harness shape are recorded. Findings are added to ADR 0010.
- [x] **2.9 Spike: accessibility-tree gallery** (owner: ui-designer, with test-engineer; time-box 4 h)
  - Depends on: 2.5
  - Build a gallery with one of each planned primitive: button, radio group, tree, `NumberInput`, command list, notification, switch. Dump `debug_a11y_tree_json()`, walk `accessibilityChildren` in SELFTEST, and list the gaps (numeric value and range, segmented selected state, expanded state, live region).
  - Acceptance: a gap table with a chosen fallback for each gap, in `docs/specs/ui-spike/a11y-gaps.md`. Any gap with no fallback is escalated as the ADR 0002 revisit trigger before 2.12 starts.
- [x] **2.10 Spike: live-resize lag and stale `contentsScale` (N3)** (owner: graphics-engineer; time-box 4 h)
  - A SELFTEST step resizes the window through `setFrame` over 30 steps. At each step, the renderer reports its drawable size.
  - A test hook simulates a change of backing scale.
  - Acceptance:
    - the drawable size matches view bounds × scale within 2 frames at every step
    - no frame is presented at a stale size
    - `contentsScale` updates on a scale change
    - the chosen mitigation is recorded in ADR 0002's verification section
- [x] **2.11 Check: window blur plus translucent tokens** (owner: ui-designer; time-box 2 h)
  - Enable `WindowBackgroundAppearance::Blurred` and apply translucent `surface.sidebar` and `surface.toolbar` over it, with opaque panes elsewhere.
  - Acceptance:
    - SELFTEST asserts that the window has an `NSVisualEffectView` in its view hierarchy
    - SELFTEST asserts that the opaque fallback is used when `accessibilityDisplayShouldReduceTransparency` is true (forced by a test hook)
    - a written go/no-go for real blur (skipped if the user answers "plain" to question 1)
    - the conditional 2.40 stays parked unless 2.39 triggers it

### D. Foundations
- [x] **2.12 `cad-ui` crate and the widgets seam (N4)** (owner: rust-architect)
  - Depends on: 2.2, 2.9
  - Create `crates/ui`. Move `ui/theme.rs` and `ui/widgets.rs` into it. Re-export `Root` and add `is_dark(appearance)`.
  - Acceptance:
    - no `gpui_component` import outside `cad-ui`
    - `cargo tree -i gpui-component` lists only `cad-ui` (and the CI step is added in 2.38)
    - SELFTEST still passes
    - the three cargo gates are green
- [x] **2.13 Tokens and theme mapping (N7)** (owner: ui-designer)
  - Depends on: 2.6, 2.12
  - `cad_ui::tokens` is pure data for both appearances. `theme` maps the tokens onto gpui-component's `Theme` in one place. `cad-app` builds `cad_render::Theme` from `viewport.*` tokens. The accent is one fixed cadApp color token, with light and dark values (question 2).
  - Fixes the carry-over items for tokens, `surface.sidebar` versus `surface.viewport` (item 2), `surface.overlay` for the chip (item 8), and the WCAG AA check for 11 pt secondary and tertiary text.
  - Acceptance: no raw color in `cad-app`, and `cad_render::Theme::{LIGHT, DARK}` are no longer used by the shell.
- [x] **2.14 Token test suite** (owner: test-engineer)
  - Depends on: 2.13
  - Tests:
    - WCAG contrast for every declared text/surface pair in both themes (≥ 4.5:1 body and 11 pt; ≥ 3:1 for large text, glyphs and the focus ring)
    - every token is defined in both themes
    - spacing is on the 4 pt grid
    - the luminance difference between the sidebar and the viewport in dark is at least a set threshold
    - spec sync: the tokens in the code equal the table in `design-system.md`
    - token lint: no `rgb(`, `rgba(`, `hsla(` or `text_size(`, and no font-size `px(` literal, outside the `cad_ui` `tokens` and `theme` modules (ADR 0007)
  - Acceptance: all of these run in `cargo test --workspace`, and each fails when a mutation is injected (proved once, then reverted).
- [x] **2.15 Golden and accessibility test harness** (owner: test-engineer)
  - Depends on: 2.8, 2.9, 2.12
  - In `cad-ui` tests:
    - `assert_golden(name)`: both themes, fixed size, scale and clock, viewport masked, `UPDATE_GOLDENS=1`, a diff PNG on failure, and a warning when the OS differs locally
    - `assert_a11y(...)`: role, name, state
    - `assert_no_unlabeled()`
    - `tab_order()` through `simulate_keystrokes`
    - forced visual states (hover, pressed, focus, disabled), set by a debug override rather than a real pointer
  - Goldens live under `docs/specs/screenshots/golden/`.
  - Acceptance: the harness self-tests pass, and an injected 1 px color change fails the golden.
- [x] **2.16 `AppState`, `Selection` and view models with fixtures** (owner: rust-architect)
  - Depends on: 2.12
  - `Entity<AppState>`: settings handle, active tool, panel layout, `Selection` entity, a `doc` placeholder, and a toast queue.
  - `Selection`: `set`, `toggle` and `clear` emit a single `SelectionChanged`; hover is separate.
  - `TreeModel` and `TreeRow` (states `Ok`, `Suppressed`, `Error(msg)`, `AiMade`), `InspectorModel` and `PropRow` (`PropValue::Length` in mm, `Angle`, `Bool`, `Choice`, `Text`), `TimelineModel`, and their events.
  - Fixture builders: empty, typical (about 10 rows) and an error case.
  - Acceptance: pure unit tests of selection semantics and the fixture shapes; no GPUI needed for the models.
- [x] **2.17 Command registry core** (owner: rust-architect)
  - Depends on: 2.3, 2.16
  - A static `CommandSpec` table in `cad-app`, with GPUI actions generated from it, `KeyBinding`s from `default_binding`, and availability over `&AppState`. Seed it with the Phase 2 `Ui` commands (theme, panels, palette, settings, zoom to fit, and so on) and the disabled `Doc` commands.
  - Acceptance: the ADR 0008 invariant tests pass (unique IDs matching the pattern, no duplicate binding per context, every command titled, every menu and palette reference resolves), and `bindings_for_action` returns each default binding.

### E. Shell
- [x] **2.18 Window shell layout** (owner: ui-designer). SELFTEST passed on the first version; the review fixes still owe a SELFTEST run (screen locked, see below).
  - Review notes (2.17): set `AppState::text_input_focused` when focus enters or leaves a text input (the Doc-undo exception relies on it). Wire the window listeners for `view.*`, `window.*` and `edit.undo`/`edit.redo`. Add a test that moving focus into and out of a text input toggles the flag.
  - Review notes (2.13): move the remaining `px()` size, radius and font-size literals in `workspace.rs` and `viewport.rs` onto tokens.
  - Depends on: 2.10, 2.13, 2.15, 2.16
  - Title bar integration with the real document name ("Untitled"), a 16 pt gap after the traffic lights, and a semibold title step (items 5 and 7).
  - Resizable left sidebar (default 240, range 200–360), center viewport, right inspector (280), and bottom timeline region. Collapse rules. Minimum window 960×600.
  - The viewport's `NativeView` host gets a focus handle and `.key_context("Viewport")`, so it is a Tab stop and `Viewport`-context bindings (`view.zoom_to_fit`, cmd-0) work when it has focus (ADR 0008).
  - F6 / shift-F6 move focus between regions (`window.focus_next_region`, `window.focus_prev_region`).
  - Acceptance:
    - goldens at 960×600 and 1440×900 in both themes
    - a layout test asserts that no element bounds overlap at the minimum size
    - the synthetic Tab order is toolbar → sidebar → viewport → inspector → timeline
    - the title is bound to `AppState`
    - SELFTEST passes
- [x] **2.19 Live theme switch and reduce motion** (owner: graphics-engineer). The SELFTEST steps are written but not yet run (screen locked).
  - Depends on: 2.13, 2.18
  - SELFTEST overrides `NSApp.appearance` and asserts that, within one frame budget, the shell tokens, the `NativeView` background and the renderer clear color all switch.
  - The reduce-motion setting (forced by a test hook) stops the auto-orbit.
  - Acceptance: both SELFTEST assertions pass, and with reduce motion on, the orbit frame count is 0.
- [x] **2.20 Viewport hardening (N1, N5, N9)** (owner: graphics-engineer). The idle-CPU SELFTEST is owed (screen locked).
  - N1: no hot poll while the window is occluded (clear `dirty` and re-arm on the next command, or back off).
  - N5: `saturating_add`.
  - N9: `SceneMeshes::validate` rejects index counts above `u32::MAX`.
  - Acceptance:
    - a unit test for the N9 rejection
    - a command-loop test (or a SELFTEST step) shows at most 15 wakeups per second while occluded during a theme change
    - idle CPU is still 0 % in SELFTEST
  - N2 (async readiness) is held in reserve and is done only if 2.41 shows startup at risk.

### F. Components (ui-designer build order; each lands with its tokens, states, accessibility and goldens)
- [x] **2.21 Toolbar, button, icon wrapper and tooltip** (owner: ui-designer). The SELFTEST checks are owed (screen locked). Deferred: the hover and pressed fade (must use `MotionExt`) and the "More" overflow menu (the band fits at 960 pt).
  - Review notes (2.15): in `tests/support/a11y.rs` `name()`, stop the recursion at nodes whose role is in `NAMED_ROLES`, so a wrapper can't borrow a nested button's label.
  - Depends on: 2.17, 2.18
  - Lucide at 16 pt for all icons, hit targets of at least 28 pt, grouping and a divider before Export, and tooltips that show the shortcut taken from the registry.
  - `control.selected` uses the accent tint, with hover, pressed, focus-ring and disabled states (carry-over items 1, 3 and 6).
  - Forced states: widgets call `cad_ui::debug_states::forced(cx, id)` (from 2.15).
  - Acceptance:
    - state-gallery goldens in both themes
    - a layout assertion that every hit rectangle is at least 28 pt
    - every icon button has a non-empty accessibility name
    - the selected glyph has at least 3:1 contrast
- [x] **2.22 Segmented control (custom)** (owner: ui-designer). The SELFTEST checks are owed (screen locked).
  - Depends on: 2.21
  - Radio-group semantics, a sliding thumb (instant under reduce motion), and arrow keys. Used for the System / Light / Dark switch, labelled "System", "Light" and "Dark" (item 1).
  - Acceptance:
    - goldens for every state
    - the accessibility tree shows the selected state, or the label fallback from 2.9
    - synthetic arrow keys change the selection and emit an event
- [x] **2.23 Sidebar: history and bodies tree** (owner: ui-designer). The SELFTEST checks are owed (screen locked). Owed: chevron rotation over `motion.base` (it swaps instantly now). For 2.41: the tree is cloned and projected at O(rows × selected) on every workspace render.
  - Review notes (2.16): count the `SelectionChanged` events emitted through the `Selection` entity in the keyboard-navigation test. `SelectMode::Extend` is available for shift-click and shift-arrow. Keep a separate anchor key in `SelectionSet` (set by Replace/Toggle, unchanged by Extend) so a repeated shift-click extends from the original anchor, as in Finder.
  - Depends on: 2.16, 2.21
  - Wrap the tree and list components. Section headers aligned to the row icons, the sidebar material or fallback, row states (Ok, Suppressed, Error, AI-made), keyboard navigation (arrows, expand and collapse), and an empty state ("No parts yet") (items 2 and 7, plus the empty-state carry-over).
  - Acceptance:
    - goldens for the typical, empty and error fixtures in both themes
    - the accessibility tree shows tree items with level and expanded state
    - synthetic arrows move the selection through the `Selection` entity
- [x] **2.24 `NumberField` model (pure Rust)** (owner: rust-architect)
  - Depends on: 2.16
  - Parse and format lengths (mm) and angles (deg) with an optional unit suffix, clamp to a range, report an invalid state, scrub math (shift is fine, option is coarse), and a commit or revert API. No expressions.
  - Acceptance:
    - unit tests, including "12.5", "12.5 mm", "12,5", whitespace, empty and out of range
    - a proptest shows that format → parse round-trips within 1e-9 mm and that arbitrary strings never panic
- [x] **2.25 `NumberField` view** (owner: ui-designer). Wraps gpui-component's single-line `InputState` (not a fork of `NumberInput`). Native a11y and pointer-hiding checks are in the SELFTEST owed list.
  - Review notes (2.16): add an `InspectorEvent::Preview` (non-committing) for scrub-drag if live preview needs it, and map `NumberLimits` to aria min, max and step.
  - Depends on: 2.22, 2.24
  - Our own component over the gpui-component input core: scrub-drag on the label with the cursor hidden, tabular figures, Enter or blur commits, Escape reverts, and an error state. Fork-vs-wrap is decided and noted here.
  - Acceptance:
    - goldens for the idle, focused, scrubbing and error states in both themes
    - the accessibility value reads as, for example, "40 millimeters"
    - a synthetic drag changes the value by the expected amount
    - typing "12.5" then Enter commits a single event

- [x] **2.26 Inspector panel** (owner: ui-designer). Live screenshots with `SIDEBAR_FIXTURE=typical` match the goldens. For 2.39, check that the inspector's right inset looks smaller than the left (the values and the switch sit about 12 pt from the window edge).
  - Depends on: 2.25
  - Renders `InspectorModel` sections using `NumberField`, a switch and a choice control, with an empty state that says "Select something to see its properties". The Phase 6 specs panel will reuse these rows.
  - Acceptance:
    - goldens for the fixture and the empty state in both themes
    - an `InspectorEvent::Commit` test
    - accessibility labels on every row
    - rows leave `space.1` plus one caption line free below each number field and don't clip it, because the field's transient hint floats there (2.25); a golden covers a row showing a hint
    - consumers of `InspectorEvent::Preview` clear a row's preview when the row goes away
- [x] **2.27 Timeline strip (placeholder)** (owner: ui-designer)
  - Depends on: 2.18
  - Renders `TimelineModel` steps with a cursor. There's no editing yet.
  - Acceptance: goldens in both themes, and an accessibility label and role on the strip.
- [x] **2.28 Popover, menu and context menu** (owner: ui-designer). Built as our own components instead of restyling gpui-component's (see design-system.md 10.9).
  - Depends on: 2.21
  - Restyle `popover` and `menu`, and add a context menu on sidebar rows driven by registry commands.
  - Acceptance:
    - goldens (open state, both themes)
    - Escape closes the popover and focus returns to its trigger (synthetic test)
    - menu items resolve to registered IDs
- [x] **2.29 Toasts** (owner: ui-designer). Our own component; stock `notification` was not used.
  - Review notes (2.16): when the queue is full, evict the oldest toast that is not on screen, and evict Info before Error.
  - Depends on: 2.16, 2.21
  - Restyle `notification` and feed it from `AppState::notify`, with info, success, warning and error kinds, an auto-dismiss timer, and a live-region announcement. A geometry-worker failure posts the "model build failed" error toast (error-state carry-over).
  - Acceptance:
    - goldens for each kind in both themes
    - an `advance_clock` test for auto-dismiss
    - the live region is present in the accessibility tree
    - an injected geometry error produces exactly one error toast, with no panic
- [x] **2.30 Command palette (⌘K)** (owner: ui-designer). We built our own palette instead of wrapping `command` (see the judgment calls). The SELFTEST palette steps pass on a live screen.
  - Depends on: 2.17, 2.21
  - Wrap `command`. Simple fuzzy ranking over titles and keywords, shortcuts shown with `kbd`, and disabled commands shown with their reason.
  - Acceptance:
    - synthetic ⌘K opens the palette; typing "dark" then Enter runs `app.theme_dark` (or whatever ID ADR 0008 fixes) and the theme changes
    - Escape closes it
    - goldens in both themes
    - the list has accessibility roles
- [x] **2.31 Native menu bar and shortcuts** (owner: rust-architect; ui-designer reviews). The SELFTEST menu walk passes on a live screen. The palette and settings effects are owed to 2.30 and 2.34.
  - Review notes (2.17): convert `commands::menu::menu_tree` to `gpui::Menu`. SELFTEST confirms ⌘X/⌘C/⌘V/⌘A in a focused text field. Never register a window handler for `edit.cut`, `edit.copy`, `edit.paste` or `edit.select_all`.
  - Depends on: 2.17
  - `set_menus` generated from the registry: App (About, Settings ⌘,, Hide, Quit), File, Edit (`OsAction` Undo, Redo, Cut, Copy, Paste, Select All), View (including an Appearance submenu with the three theme commands, `MenuItem::checked` on the current one), Window, Help. Menu validation greys out unavailable commands.
  - `view.zoom_to_fit` (cmd-0) is bound in the `Viewport` key context, so it depends on the viewport host's focus handle and `.key_context("Viewport")` from 2.18. `app.*` bindings have no key context (global), so they work in the Settings window.
  - Acceptance:
    - a unit test: every registry command with a menu category appears exactly once, and there are no duplicate key equivalents
    - SELFTEST walks the `NSMenu` tree and performs a safe subset (theme, palette, settings), asserting that the effects happen
- [x] **2.32 Trackpad and mouse gestures in the viewport** (owner: graphics-engineer). The SELFTEST gesture and leak steps pass on a live screen.
  - Depends on: 2.18
  - Pinch (`PinchEvent`) zooms, two-finger scroll orbits, shift plus scroll pans, and the mouse wheel zooms. All of it goes through sanitized camera commands. Camera math stays in `cad-render`.
  - Acceptance:
    - SELFTEST sends synthetic magnify and scroll events and the camera distance, yaw and pan change in the expected direction
    - NaN or infinite deltas are ignored (unit test)
    - no GPUI `notify` is triggered by gestures

### G. Settings
- [x] **2.33 Settings model and persistence** (owner: rust-architect). Window-frame restore is not wired yet: do it with 2.34.
  - Depends on: 2.4, 2.16
  - `Settings` holds `schema_version`, `theme`, `units` (mm only), panel layout, window frame and an `extra` map. Atomic, debounced writes.
  - Acceptance: unit tests in a temporary `CADAPP_CONFIG_DIR` cover:
    - a round trip
    - unknown keys preserved
    - corrupt, truncated or empty files fall back to defaults, rename the file to `.bad` and queue a toast
    - an unwritable directory gives a typed error and no panic
    - writes are atomic (no partial file after an interrupted write simulated through the temp-file path)
- [x] **2.34 Settings window** (owner: ui-designer)
  - Review notes (2.31):
    - The app quits when no document window remains (the main window in Phase 2), not when no window remains, so the Settings window must not count as a document window (`workspace::is_document_window`).
    - Re-run the 2.31 menu checks with the real Settings window as the key window:
      - `app.*` and native items are enabled; `view.*`, `window.*` and edit items are greyed.
      - ⌘, and the Settings… item open the window.
      - ⌘W closes it through `performClose:` (honouring any should-close handler).
    - Closing Settings must not quit the app.
  - Depends on: 2.22, 2.31, 2.33
  - A second window opened with ⌘, (created lazily) built from our own rows (gpui-component's `setting` pages were dropped; see design-system.md 10.12). Appearance has Theme (System, Light, Dark) as a segmented control, and a read-only "Units: Millimeters".
  - Acceptance:
    - goldens in both themes
    - a synthetic test: choosing Dark applies at once and persists
    - SELFTEST relaunch with the same `CADAPP_CONFIG_DIR` comes back in Dark
    - with System chosen, it follows an appearance change

### H. Packaging
- [x] **2.35 App icon** (owner: ui-designer)
  - Depends on: question 4
  - A 1024 master SVG or PNG (squircle with a cube in the accent color) and an `.iconset` with every size, built with `iconutil`. Its license is recorded under ADR 0006.
  - Acceptance: a script test checks that the `.icns` contains 16 through 1024 at @1x and @2x.
- [x] **2.36 Bundle script** (owner: rust-architect). SELFTEST from the bundle is owed (screen locked).
  - Depends on: 2.4, 2.35
  - `scripts/bundle.sh` (plain shell, no new crate) produces `target/release/cadApp.app` with the `Info.plist` keys: bundle ID from ADR 0009, name, version, `CFBundleIconFile`, `LSMinimumSystemVersion`, `NSHighResolutionCapable`.
  - Acceptance:
    - `scripts/test-bundle.sh` asserts the plist keys and the icon are present
    - SELFTEST passes when launched from the bundle

### I. Verification and CI
- [x] **2.37 SELFTEST shell suite and the real `NSAccessibility` walk (N6)** (owner: test-engineer)
  - Review notes (2.13): assert that `cx.theme().tokens.button_active` (and the other mapped fields) reach `Theme.tokens` after `Theme::update`, as a guard against gpui-component upgrades.
  - Depends on: 2.19, 2.29–2.34
  - Consolidate the SELFTEST steps:
    - the existing viewport checks
    - palette, menus, settings persistence, theme switch, gestures and resize
    - a whole-window `accessibilityChildren` walk with zero unlabeled controls
    - `finish()` called before `exit(0)`, with non-empty stats (N6)
  - Acceptance: `SELFTEST=1` on the bundled app prints PASS and exits 0, and any failed step exits non-zero with its name.
- [ ] **2.38 CI contract** (owner: rust-architect). Code reviewed and approved. Goldens come from CI and a mismatch there always fails. **Broken golden shown red:** run 51141974036 on a temporary branch (now deleted) failed only on `palette/results-light`, with 20301 pixels over tolerance, exactly the 201x101 box drawn on it. Open: a green run on `main`.
  - Depends on: 2.5, 2.12, 2.36, 2.37
  - Pin the runner image named in ADR 0010.
  - Steps:
    - goldens job with diff artifacts uploaded on failure
    - `REQUIRE_GPU=1` (no adapter fails the job)
    - bundle, then SELFTEST, with a timeout
    - cold-start gate (median of 3 under 1000 ms)
    - `cargo tree -i gpui-component` lists only `cad-ui`
    - `test-support` is absent from the release feature tree
  - Also fix N8: pass the `spikes.yml` inputs through `env:` and quote them.
  - Acceptance: CI green on `main`, and a deliberately broken golden turns it red (shown once on a branch).

### J. Close-out
- [x] **2.39 Blind look re-score** (owner: ui-designer, in a fresh context). Scored 3.4, then 3.5. The acceptance of 4.0 is not met; the user accepted 3.5 for Phase 2 (2026-12-22), with a new score at the end of Phase 3.
  - Depends on: 2.37
  - Score the 1.13 rubric from images only: the shell goldens, with the offscreen `cad-render` viewport composited into the viewport rectangle, at 1440×900 in both themes, plus the component gallery.
  - Acceptance: a score of at least 4.0 is recorded in `docs/specs/ui-spike/design-scoring.md`.
    - Between 3.5 and 4.0: run 2.40 (if the material is named as a cause) and one styling pass, then re-score once.
    - Still below 4.0: report to the user.
    - Below 3.5: reopen ADR 0002.
- [x] **Skipped by user decision (2026-12-22): 2.40 (Conditional) Per-region sidebar vibrancy and one styling pass** (owner: graphics-engineer for the `NSVisualEffectView` in a `NativeView`, ui-designer for styling; time-box 1 day)
  - Runs only if 2.39 triggers it. The second scorer named the opaque surfaces fifth, so the condition is arguably met. The score images always use the opaque fallback, so this can't change the score. The styling pass was done under 2.39.
  - Acceptance: no hit-testing or z-order regressions in SELFTEST, and the 2.39 re-score is rerun.
- [ ] **2.41 Performance audit** (owner: performance-auditor). Done locally, all targets met; the user accepted the numbers as the new baseline (2026-12-22). Open: the CI time and the CI cold-start median.
  - Depends on: 2.38
  - Measure cold start (median of 10, bundled), binary size, idle CPU, fps at 1440×900 in both themes, peak RSS, clean and incremental build times (with `cad-ui`), and the CI time.
  - Acceptance: a `perf-log.md` entry that meets the targets (cold start under 1 s and under 2× baseline, idle 0 %, 60 fps), or that blocks with a named regression.
- [ ] **2.42 Phase review and ui-designer sign-off** (owner: code-reviewer, plus ui-designer)
  - Depends on: 2.39, 2.41
  - code-reviewer reviews the phase diff, checks the ADRs (including 0007–0010) and the CI result, and re-checks upstream gpui-pre and gpui-component versions (no upgrade, only noted). ui-designer signs `docs/specs/reviews/phase-2-ui.md` against the design-system checklist.
  - Acceptance: both APPROVE, and every exit-check item has evidence.
- [ ] **2.43 Phase summary** (owner: docs-keeper)
  - Depends on: 2.42
  - The `PROGRESS.md` summary (including known gaps and Phase 3 carry-overs such as edge lines), Phase 2 marked done in `PLAN.md`, this plan's status set to Done, the `docs/README.md` index updated (ADRs 0007–0010, `design-system.md`, goldens, reviews), and the timing for retiring `spikes/` noted.
  - Acceptance: every exit-check box is ticked with links.

## Carry-over and nit mapping
| Item | Task |
|---|---|
| 1.24-ui #1: icon set and size, 28 pt targets, tooltips and labels | 2.21, 2.22 |
| #2: sidebar material, distinct viewport token | 2.11, 2.13, 2.14, 2.23 |
| #3: selected-tool accent and every state | 2.21 |
| #4: viewport tokens (edge lines go to Phase 3) | 2.13 |
| #5, #7: title spacing, real document name, type scale | 2.18, 2.23 |
| #6: toolbar grouping and tooltips with shortcuts | 2.21 |
| #8: chip as `surface.overlay` with a shadow | 2.13, 2.18 |
| Tokens instead of hard-coded values | 2.13, 2.14 |
| WCAG AA for 11 pt secondary text | 2.14 |
| Focus order | 2.18 |
| VoiceOver pass (in-process tree; no AX permission needed) | 2.9, 2.15, 2.37 |
| Live-resize lag; viewport background follows a theme switch | 2.10, 2.19 |
| Empty and error states | 2.23, 2.26, 2.29 |
| Reduce motion for the auto-orbit | 2.19 |
| Minimum window width | 2.18 |
| N1, N5, N9 | 2.20 |
| N2 (async readiness) | held in reserve (2.20, if 2.41 needs it) |
| N3 | 2.10 |
| N4 | 2.12 |
| N6 | 2.37, 2.38 |
| N7 | 2.13 |
| N8 | 2.38 |
| Deferred accessibility-tree test (adr-review) | 2.9, 2.15 |
| PLAN and PROGRESS stale lines, adr-review §6 items 1–24, BUILDING cached time | 2.1 |

**Estimated duration:** about 15–18 working days. After 2.12, tracks D–G can run partly in parallel: the pure-Rust tasks (2.16, 2.17, 2.24, 2.33) alongside the UI tasks.

## Judgment calls to report to the user at the end of the phase
The user was away, so these were decided with engineering judgment (see memory `autonomy-when-away`). Report every item at phase close (2.43).
- **Command IDs:** they may contain digits.
- **Shortcuts:** ctrl-cmd-S toggles the sidebar, cmd-alt-I toggles the inspector, and the timeline has no shortcut.
- **Visual details:** selected rows keep text.primary for the label and use the accent colour only for the glyph; corners are plain rounded corners, not squircles; Lucide icons keep their native stroke; dark-mode sidebar and toolbar alpha values were retuned.
- **Reduce Motion:** it also makes fades instant.
- **file.\* commands:** none are registered in Phase 2.
- **Testing:** golden images are captured headlessly by default, tolerance is 0.1 %, and a local macOS version mismatch only warns. UI fixtures live in cad-ui.
- **Bundle ID:** `io.github.dalva8711.cad`.
- **Edit menu:** Cut, Copy, Paste, Select All, Undo and Redo use gpui-component's input actions, and are enabled only while a text field has focus.
- **Inspector width range (2.18):** 240–400 pt (default 280). The plan named only the default.
- **2.18 layout details:** at 960 wide with both panels open, panels shrink only as far as needed (sidebar 240, inspector 240, viewport 480); spec §11 was changed to say so. The title sits at the leading edge (spec §10.1 said centred). Clicking the gaps between toolbar buttons no longer drags the window. Collapsing the timeline while focus is in its body moves focus to the viewport.
- **2.19 theme-switch budget:** "within one frame budget" is checked as follows. Shell tokens and the NativeView background must switch (1 s sanity limit only), and then the renderer's presented clear colour must follow within 100 ms. One 16 ms frame would be flaky with one Fifo vsync plus a 5 ms poll.
- **2.19 Reduce Motion scope:** it stops only the auto-orbit. User orbit and zoom to fit still move the camera. Durations for future components come from `cad_ui::motion` (`MotionExt`), which returns 0 under Reduce Motion; components must not use the raw `MOTION_*_MS` constants. SELFTEST forces Reduce Motion off at start so it passes on Macs that have it on.
- **2.19 had no ui-designer pass:** it changes no visuals, only how themes and motion settings are applied.
- **2.24 number entry:** "12,5" is read as 12.5 (decimal comma; one separator only, so "1,000" is 1 mm; the macOS locale separator is a later follow-up). No exponents, inf or nan. Text over 128 bytes is rejected. A recognised wrong unit ("in", "cm") gets its own message ("Use mm."). Out-of-range numbers clamp with a hint, and invalid text keeps the draft in an error state; on blur, invalid text reverts and the view is told. Committing unchanged text keeps the exact stored value. Sanity bounds are 1,000,000 mm and 3600°; beyond them input is an error even in fields with tighter limits. Scrubbing is 2 pt per step; Shift gives 0.1×, Option 10×, both 1×. Arrow steps are not snapped to a grid. Step and scrub results are rounded to 1e-6. Values from the document are never clamped on display, and a stored value outside its limits is never pushed further out or silently clamped by jitter. The default step is 1 mm or 1°. `º` (Option-0) is accepted as a degree sign.
- **2.21 toolbar:** icons are 16 pt everywhere, including the toolbar (the spec said 20 pt there; the plan's 16 pt won, and the spec and tokens were amended). The toolbar is one Tab stop with Left/Right roving focus that skips dimmed buttons and doesn't wrap. Clicking a toolbar button does not take keyboard focus (macOS behaviour), so viewport shortcuts keep working. Panel toggles show a selected tint while their panel is open. `text.disabled` was raised to #8A8A92 (light) and #7A7A84 (dark) so dimmed tools stay legible. The Phase 2 toolbar is mostly dimmed ("Available in a later version" tooltips), because modelling commands come later. Layout: sidebar toggle | Select, Sketch, Extrude, Revolve, Fillet | divider | Export … appearance control, Command palette, inspector toggle.
- **2.33 settings:** saved as JSON in Application Support (`io.github.dalva8711.cad`), or `CADAPP_CONFIG_DIR`; SELFTEST uses a per-process temp folder so it never touches real settings. Panels are stored as auto/open/closed (ADR 0009 said booleans; amended). A damaged file is set aside as `.bad` with a warning toast. A file from a newer version is loaded read-only with an info toast ("Your settings were saved by a newer version of cadApp. Changes you make now won't be saved."). A failed save shows one error toast ("cadApp couldn't save your settings. Changes will last until you quit."). The `THEME` env var overrides the saved theme for one run. Secret-looking keys are never stored. The window frame is modelled but not yet restored (2.34).
- **2.35 placeholder icon:** a light rounded-square tile with an isometric cube in the accent blue (#0A62D6 family). It's original work under the repo licence (ADR 0006). Plain rounded corners, not Apple's continuous squircle; the shadow is built from stacked shapes because the macOS SVG renderer ignores filters. The `.icns` is committed so bundling needs no rasterizer; the master SVG and `scripts/build-icon.sh` regenerate it. The app keeps the name "cadApp" until near release (question 4).
- **2.22 segmented control:** in the toolbar it is one roving-focus entry. Arrows inside change the selection, and at either end they hand focus to the neighbouring toolbar button (no wrap), so every button stays reachable. Icon segments show the label as a tooltip and accessible name. The dark thumb has no shadow (it looked darker than the track with one). Thumb-vs-track contrast is under 3:1 in both themes, so the selected label's contrast (at least 5.6:1) and the lift carry the selected state, as the spec records. A dimmed control draws its thumb at 60 %. The gap before the View group is `space.8`.
- **2.36 bundle:** `LSMinimumSystemVersion` is 11.0, read from the binary's own minimum (no doc stated one; tested only on macOS 27). The executable keeps its cargo name `cad-app`, while menus and the Dock show "cadApp". The licence texts are bundled now. Signing is ad hoc (no notarization until the release phase). OCCT is statically linked, so the bundle has no Frameworks folder.
- **2.23 sidebar tree:** one "Parts" header with Sketches and Bodies as folder rows (the spec said two headers); 24 pt rows with a 16 pt indent per level (the spec's 8 pt didn't read). The sidebar is one Tab stop: the cursor is the primary selected row, as in Finder, with no separate row focus ring. Shift-click selects the range from the anchor. Collapsing a folder that hides selected rows selects the folder and keeps everything else selected. The selection keeps its accent when the sidebar loses focus, because it is shared with the viewport and inspector. Error rows show a red warning triangle and read "failed to build" (never colour alone). AI-made rows show a grey sparkles glyph and read "made by Claude". Suppressed rows show a slashed eye; when selected they use text.secondary, because text.tertiary failed contrast on the selection (3.85:1 dark). Truncated labels get a full-name tooltip. The empty state reads "No parts yet". `SIDEBAR_FIXTURE=typical|error` loads a fixture (SELFTEST and demos) until documents exist.
- **2.25 number field:**
  - Built on gpui-component's text engine, with our own frame, label, unit, scrub and a11y (no fork).
  - Dragging the label scrubs at 2 pt per step, starting after 3 pt so a click stays a click. It hides the pointer, which stops at the screen edge because GPUI has no pointer lock; Option gives 10× steps.
  - Typing that is still open is committed, or reverted with a message, before a scrub starts.
  - Return on invalid text keeps it and shows a red error. Blur on invalid text reverts and shows an amber reason for 3 s, so nothing is lost silently.
  - Out-of-range values clamp with an amber "Maximum is …" hint. Hints float under the field so rows don't jump; the invalid message stays in the layout.
  - Tab selects the whole value, a click places the caret. Escape passes through when there's nothing to revert, so popovers still close.
  - Cmd-Option arrows do nothing.
  - The stepper chevrons are deferred on purpose.
- **2.32 gestures:**
  - Routing:
    - A two-finger trackpad scroll orbits, the same way a mouse drag does; the content follows the fingers under natural scrolling.
    - A notched mouse wheel zooms, and Shift with either one pans.
    - Pinch zooms.
  - **The wheel direction changed:** a positive (content-down) wheel delta now zooms in. The old code zoomed out.
  - Momentum after a swipe is accepted, because GPUI can't tell it apart from a live swipe, so the camera coasts.
  - A Magic Mouse or smooth-scrolling mouse reports precise deltas like a trackpad, so it orbits instead of zooming. A follow-up could add a heuristic or a setting.
  - Shift with a notched wheel pans sideways only.
  - All drag, scroll and pinch camera maths now lives in `cad_render::camera_command`.
- **2.31 menu bar:**
  - **Title Case:** menu titles use Title Case, as the HIG asks; the palette and the rest of the UI stay sentence case. This is a design-system exception.
  - **App menu:** About | Settings… | Services | Hide cadApp, Hide Others, Show All | Quit.
  - **View menu:** Command Palette ⌘K sits in View, not the app menu. The panel items read Show or Hide Sidebar, Inspector and Timeline, matching the state.
  - **⌘0 (Zoom to Fit):** works from any region of the main window. It is bound in the Workspace context, which changes the plan text that put it in Viewport; recorded in ADR 0008.
  - **Close Window:** File > Close Window ⌘W. The app quits when the document window closes.
  - **Native window items:** Hide, Quit, Close, Minimize and Zoom are native items outside the registry. Close, Minimize, Zoom and About run outside GPUI's borrow, because AppKit calls back into GPUI.
  - **Copy:** Edit > Copy is always enabled in the main window, because gpui-component's Root registers a Copy handler. It does nothing without a selection.
  - **Help:** the Help menu is registered as NSApp.helpMenu (search field) but has no items until 2.30 adds Keyboard Shortcuts.
  - **Menu rebuilds:** the menu bar is rebuilt only when its inputs change. That fixed a real bug: a theme chosen from the menu didn't apply, because the window was updated during the menu dispatch.
- **2.26 inspector:**
  - **Controls:** our own switch, because gpui-component's has no accessible name or toggled state. Choice rows put the label above a full-width segmented control.
  - **Hint space:** only number rows reserve 18 pt for the floating hint.
  - **Field look:** editable fields rest on a hairline border; read-only fields have no fill.
  - **Empty state:** "No selection" / "Select a feature to see its properties."
  - **Edits survive:** typed text is committed (or dropped with a reason if invalid) when the selection changes or the row goes away.
  - **Preview end:** a live scrub preview ends with an explicit `PreviewEnd` event.
  - **Owed (2.28 and later):** "Name" is read-only (renaming belongs to the tree), advanced sections have no disclosure yet, and long choices have no menu fallback.
- **2.30 command palette:**
  - **Own component, not the stock `command`:** gpui-component's `CommandState` uses its own theme keys and ranking, can't show a disabled command's reason, and has no a11y roles. Ours is the text engine plus our own list.
  - **Ranking:** whole text, then prefix, word start, substring and title-only subsequence. Titles beat keywords; ties keep registry order.
  - **Empty-query order:** View, Appearance, Window, Edit, App, then unbuilt commands. This stands in for "recent first", which needs a command history.
  - **Dimmed rows:** they show their reason and can't run. Edit commands say "Select a text field first".
  - **Search keywords:** shortcut text is part of each command's search keywords.
  - **Help:** Help > Keyboard Shortcuts (a new `app.keyboard_shortcuts` command) opens the palette as an interim shortcuts list.
  - **Focus and keys:**
    - Tab and F6 can't leave the open palette, and Escape restores focus (to the viewport if the old region was hidden).
    - ⌘K from another window brings the main window forward instead of closing the palette.
    - Workspace chords such as ⌃⌘S and ⌘0 still work while it's open, like menu key equivalents.
  - **Motion:** a fade and 4 pt rise on open, and an instant close.
- **2.27 timeline strip:** display only until Phase 5: chips take no clicks and are not Tab stops. The strip follows the rollback cursor when it moves, and otherwise leaves the user's scrolling alone. Rolled-back steps use `text.tertiary`, not the disabled colour, because they are information.
- **2.28 popover and menus:**
  - Our own components: gpui-component's use their own theme keys and can't explain a dimmed item.
  - Sidebar rows open a menu by right-click, control-click or Shift-F10. A row outside the selection is selected first, as in Finder. Panel toggles say "Show" or "Hide", as in the menu bar.
  - Rename, Delete and Suppress join when there is a document (Phase 5). No screen uses the popover yet.
  - A popover stays open while the user is in another app; a menu closes.
- **2.29 toasts:** at most three show at once. When the queue is full, an info toast is dropped before an error, and a new toast milder than everything waiting is not queued. No Phase 2 toast has an action.
- **2.34 Settings window:** fixed size, no minimize or zoom, one window at a time, opened on the main window's display. Its title bar follows the chosen theme. The main window's frame is remembered 300 ms after it settles, per display, and a zoomed frame is not remembered.
- **2.37 SELFTEST:** controls are found by name in the real accessibility tree and clicked where it says they are. AppKit can't synthesize a true right press or a window drag in-process, so those stay covered by the headless tests.
- **2.39 look score:** 3.4, then 3.5 after one styling pass; the target of 4.0 is **not met** (design-scoring.md §7). Both scorers put the empty viewport first, which is Phase 3 scope. Read-only numbers lost their box but can still be focused and copied. The theme switch stays in the toolbar.
- **2.42 design review, deferred:** writing the viewport's failure reason to a log a Finder launch keeps (Phase 3); the loading state (Phase 4); tooltips on keyboard focus, one shared easing, panel collapse, hover fade and chevron rotation (Phase 3); Sidebar Return, Space, Delete and type-ahead, toolbar undo/redo and the "More" menu (with the document); segment labels that are too tight at the narrowest inspector with three long labels (the labels are fixtures; settle it with the real ones in Phase 4); goldens for a focused read-only field and the toolbar and inspector rings, plus a real window capture of the viewport ring over the native view (Phase 3).
- **2.41 performance:** the +89 % cold start, +23 % binary and +50 % incremental build against Phase 1 were flagged in `perf-log.md`; the user accepted them as the new reference (2026-12-22). The 231 ms local cold-start limit is unchanged. All targets are met, but cold start is only 2 to 5 % under the 231 ms local limit. Rebuilt and alternated on the same day, it is 1.56x Phase 1, so part of the +89 % is the machine or the day. The cause of the slower incremental build was not measured.
- **2.38 CI:** `FIRST_PRESENT_MS` now means the shell and the viewport are both on screen, so it isn't comparable one to one with the Phase 1 number. The cold-start gate doesn't count the first launch, when macOS scans a new bundle.
- **2.42 upstream check (2026-12-22):** gpui-pre 0.3.16 is still the newest. gpui-component is at 1.1.0 (2026-12-21); we stay on 0.13.0. 1.0.0 was turned down because it has no macOS AccessKit adapter (`Cargo.toml`); whether 1.1.0 has one was not checked. Look at it when Phase 3 is planned.
- **Committed while the screen was locked:** the laptop lid was closed, so the GUI SELFTEST could not run. Tasks were committed after fmt, clippy, all tests, headless goldens and review passed, and are listed below so SELFTEST is re-run as soon as the screen is unlocked.

## SELFTEST runs owed (screen was locked)
On 2026-12-15 the screen was unlocked. The full SELFTEST passed from the debug build and from the signed bundle (`scripts/bundle.sh`). That clears the owed runs for 2.18 (review fixes), 2.19 (`live_theme_check`, `reduce_motion_check`), 2.20 (idle frames N->N) and 2.36 (first present 1.35 s in the bundle, including the first-launch scan). Live screenshots with `SIDEBAR_FIXTURE=error` in both themes match the tree goldens.
**Covered live by the 2.37 suite:** toolbar clicks, Return and Space on a focused button, and ⌘0 after a toolbar click (2.21); the appearance switch by mouse and arrows, and its radio group (2.22); tree clicks with Shift and Command, arrows, levels and expanded state (2.23); increment, decrement, value, minimum, maximum, and the pointer on release and Escape (2.25); switch click, Space and live scrub (2.26). Implemented, but only runs on a small display: the Zoom skip (2.31). The pointer check reads our own flag, not what macOS shows. `UPDATE_GOLDENS=1` always overwrites.

**Not covered live. Headless tests cover the logic where they can; nothing has checked these in the running app:**
- 2.21: tooltips; dragging the empty band; the toggles' on/off state in the native tree; Tab and arrows through the whole toolbar.
- 2.22: the thumb's slide, and its jump under Reduce Motion.
- 2.23: entering the tree by Tab; scroll-to-cursor; the error, AI-made, suppressed and truncation tooltips. Idle CPU was measured by the 2.41 audit instead (0 %).
- 2.25: the pointer when the window is deactivated; spoken VoiceOver announcements; a click placing the caret; Option-arrow steps; `tnum`.
- 2.26: a full Tab walk through the inspector.
- 2.28: a true right-click (SELFTEST uses Control-click, because AppKit can't synthesize the right press).
