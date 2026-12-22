# Progress Log

Newest entries go at the top. Each entry has the date, the phase and task, a one-line summary of what was done, and links to any new docs or ADRs.

---

## 2026-12-22: Phase 2 blind look score 3.5 (target 4.0 not met), performance targets met
- **2.39:** scored 3.4 blind, one styling pass, then 3.5 by a fresh scorer (`specs/ui-spike/design-scoring.md` §7). The main cause is the empty viewport (Phase 3).
- **Styling pass:** the inspector says why a feature failed; read-only numbers have no box; even spacing; a toolbar divider; whole palette rows.
- **2.41:** cold start 219 ms, idle 0 %, 60 fps, 27.2 MB (`perf-log.md`).
- **2.37:** review fixes. SELFTEST proves the palette opens and closes, and quitting early is a failure.
- **2.42:** the design review asked for changes; its two blockers (no focus ring on the timeline toggle, read-only numbers not announced) and the small findings are fixed. Deferred items are under "Judgment calls" in the plan.
- **User decisions:** look score 3.5 accepted, with a new score at the end of Phase 3; 2.40 skipped; the performance numbers are the new baseline.
- **2.38:** pushed; the goldens now come from CI and a mismatch there always fails. SELFTEST was fixed for CI's small 1x display.
- A deliberately broken golden turned CI red (run 51141974036).
- **Open:** a green CI run; the rest of 2.42 (CI evidence); then 2.43.

## 2026-12-22: Phase 2 tasks 2.27, 2.28, 2.29 and 2.34 built and reviewed; 2.37 and 2.38 built
- **2.27 timeline strip:** `cad_ui::timeline::Timeline` shows the feature steps as chips with their state and the rollback bar.
- **2.28 popover and menus:** `cad_ui::popover::Popover` and `cad_ui::menu::ContextMenu`; sidebar rows have context menus made from registry commands (`cad-app/commands/context_menu.rs`).
- **2.29 toasts:** merged with the review fixes (28 pt buttons, errors never evicted by milder toasts, focus restored).
- **2.34 Settings window:** opens with ⌘, and applies Theme at once in both windows. The main window's frame is restored on launch.
- **2.37 SELFTEST:** `selftest/ax.rs` reads the real `NSAccessibility` tree, and `selftest/shell.rs` drives the toolbar, appearance switch, sidebar, row menu, inspector, toast and palette through it. No control is unlabeled in any of the six states it checks. Failures name their step, and a run that measured no frames fails.
- **2.38 CI contract, not run yet:** `ci.yml` is pinned to `macos-26` with `REQUIRE_GPU=1`, the bundled SELFTEST, `scripts/cold-start-gate.sh` and `scripts/check-seams.sh`; `goldens.yml` regenerates the goldens on the runner; `spikes.yml` inputs go through `env:` (N8). It needs a push to prove it.
- **Fixed along the way:**
  - The Settings title bar ignored the chosen theme.
  - A zoomed window overwrote the remembered frame.
  - `UPDATE_GOLDENS=1` kept stale goldens that were within the tolerance.
- **Checks:** fmt, clippy and 583 tests pass. SELFTEST passes on the debug build and the bundle.
- **Follow-ups:**
  - Toasts: a "Show last message" command; F6 to reach notifications; longer display for toasts with an action.
  - Sidebar rows: VoiceOver's show-menu action.
  - Timeline: keyboard scrolling (Phase 5).
  - Settings: opening on the right display after a one-step move is fixed in code but untested with two displays.

## 2026-12-20: Phase 2 task 2.30 done (command palette ⌘K)
- `cad_ui::palette::CommandPalette` is our own overlay: a search field built on the input engine, plus a list with icon, title, group, shortcut chip or the reason a row is unavailable. Ranking is pure (`palette/rank.rs`). Motion is a fade and rise; a11y covers Dialog, ListBox and options, plus a polite live region.
- `cad-app`:
  - `commands/palette.rs` builds the rows from the registry.
  - The workspace opens the palette from ⌘K, View > Command Palette or Help > Keyboard Shortcuts (a new `app.keyboard_shortcuts`), restores focus when it closes, re-checks availability, and runs commands through the same dispatch as the menus.
- Tests:
  - Ranking unit tests and proptests; 12+ palette interaction tests; 4 goldens in both themes.
  - Real-workspace tests: "dark" and Return switches the theme, F6 and Tab stay in the palette, the restore falls back to the viewport, ⌘K from another window, and disabled commands never run.
  - SELFTEST checks the menu item, a real ⌘K and the Help item. Mutation-checked.
- Reviews: code-reviewer and ui-designer approved after one fix round.
  - Blocker fixed: F6 left a stranded palette.
  - Also fixed: the Tab trap never worked; typed text was bold; Edit rows gave the wrong reason; About was the default row.

## 2026-12-15: Phase 2 task 2.26 done (inspector panel)
- `cad_ui::inspector::InspectorPanel` renders `InspectorModel` sections: number rows (keyed `NumberField` entities kept across renders, settled before they are dropped), a new `cad_ui::switch::Switch`, segmented choice rows (`.fill()`), static text rows ("Unavailable" for bad values), and the empty state. `RowFrame` is reusable for the Phase 6 specs panel.
- `InspectorEvent::PreviewEnd` makes the end of a preview explicit (ADR 0007 note).
- `cad-app/inspector.rs`: `InspectorState` validates commits (kind, finite, limits, read-only), holds the preview, and is driven by the primary selection with `SIDEBAR_FIXTURE`.
- Tests:
  - 25 in `crates/ui/tests/inspector.rs`, plus app unit and round-trip tests. They cover commits, typed text kept on a selection change, preview end on vanished and rebuilt rows, the switch by click and Space, choices, Tab order, a11y names, and hint bounds measured inside the reserve (which caught a 4 pt overflow). Mutation-checked.
- Goldens: `inspector/` (fixture, error, empty, hint, odd, switch) in both themes. The number_field and shell goldens were updated for the hairline field border and the new copy.
- Reviews: code-reviewer approved after two rounds (blocker fixed: typed text was lost when the row went away); ui-designer approved after one.
- Merged after 2.31 with no conflicts. All gates and the full SELFTEST pass on the merged tree; live screenshots in both themes look right.

## 2026-12-15: Phase 2 task 2.31 done (native menu bar and shortcuts)
- The menu bar is generated from the command registry (`commands::menu::menu_tree` → `gpui_menus`), with Title Case titles (`title_case`), dynamic Show/Hide titles, an Appearance check mark, and native items (Hide, Hide Others, Show All, Quit, Close Window, Minimize, Zoom). Help is registered as NSApp.helpMenu.
- Fixes:
  - The app-command sink defers its window update. A theme picked from the menu silently did nothing before; SELFTEST found it.
  - AppKit window operations run outside GPUI's borrow, so should-close vetoes and the Zoom resize work.
  - ⌘0 now works from any region.
  - The app quits only when the document window closes.
- Tests:
  - Menu order and grouping; native items appear once; key equivalents match the registry with no duplicates; validation in the real Workspace. Mutation-checked.
  - SELFTEST walks the live NSMenu tree, then checks the theme items, Zoom to Fit from the sidebar and the viewport, the Show/Hide title flip, Window > Zoom, About, the Edit items in a probe text window (real keystrokes), a should-close veto, and an exact clipboard restore. It passed 3 of 3 runs.
- Reviews: code-reviewer and ui-designer both approved after one round.
- Owed:
  - 2.30: the palette opens; a Keyboard Shortcuts item in Help.
  - 2.34: the Settings window effect, plus the notes in the plan.

## 2026-12-15: Phase 2 task 2.32 done (trackpad and mouse gestures)
- `cad_render::gesture::camera_command(Gesture, view_height)` is a pure mapping for drag, precise scroll, wheel and pinch. It ignores non-finite and zero input, clamps huge input, and is safe with a bad view height. The viewport's mouse drag goes through it as well.
- The viewport input layer handles `on_scroll` and `on_pinch` and sends camera commands without any GPUI notify; a render-count test checks this. The render thread publishes the camera distance and target.
- SELFTEST: `gesture_check` (pinch, wheel, orbit, shift-pan, NaN ignored) and `gesture_leak_check` (a scroll or pinch over the sidebar doesn't reach the camera), with a polling `wait_until` helper. Both pass on the live screen.
- Review: code-reviewer approved. Fixes: the drag maths moved to cad-render, a robust wait, the leak check, the docs, and the pinch clamp pinned in tests.

## 2026-12-15: Phase 2 task 2.25 done (NumberField view); owed SELFTEST runs cleared
- `cad_ui::number_field::NumberField` wraps `NumberFieldModel` in gpui-component's `InputState` (through the `widgets` seam).
  - Events: `Preview` while scrubbing and exactly one `Commit` per commit.
  - The SpinButton a11y node carries a value like "40 millimeters", min, max and step, and the error as its description.
  - Number style: `TypeStyle::tabular()` (tnum).
  - `cad-app` installs an NSCursor hide/unhide hook for the scrub.
- Tests: 33 in `crates/ui/tests/number_field.rs` covering commit, revert, blur, clamping, arrows and modifiers, scrubbing (threshold, cancel, deactivation, inert), a11y, the key context and hints. Mutation-checked.
- Goldens: `number_field/states-*` (11 states) in both themes.
- Reviews: code-reviewer approved after two fix rounds; ui-designer approved. The fixes covered the draft before a scrub, the drag threshold, deactivation, inert mid-gesture, non-shifting hints, the error description and the focus selection.
- The screen was unlocked, so the full SELFTEST ran and passed from the debug build and from the signed bundle. The owed 2.18, 2.19, 2.20 and 2.36 runs are cleared. The remaining owed checks need new steps (2.37).

## 2026-12-15: Phase 2 task 2.23 done (sidebar history and bodies tree)
- `cad_ui::tree::Tree` renders `TreeModel`: a header, rows with chevrons, scroll-to-cursor, hover and pressed states, row states (error triangle with "failed to build", AI-made sparkles, suppressed eye-off), tooltips (state and truncation), and the empty state.
- `TreeModel` keyboard navigation (`nav_event`, `parent_of`) is pure.
- `cad-app/sidebar.rs`: a pure `plan()` maps tree events to selection and expansion changes through the `Selection` entity. `SelectionSet` gains a Finder-style anchor.
- Tests: tree a11y (level, expanded, selected, active descendant, full names), mouse and keyboard, bubbling of other keys, `SelectionChanged` counts per key, the anchor and collapse rules, and two new contrast pairs for selected rows. All mutation-checked.
- Goldens: `tree/` (typical, empty, error, states, long labels, suppressed-selected) in both themes; all shell goldens recreated.
- Reviews: code-reviewer and ui-designer both approved after one round (blocker fixed: a selected suppressed label failed contrast; also the collapse rule and the anchor fallback).

## 2026-12-15: Phase 2 task 2.36 done (bundle script)
- `scripts/bundle.sh` builds the release binary and produces `target/release/cadApp.app`:
  - an Info.plist with the bundle ID read from `identity.rs`, the version from cargo metadata, the icon, `LSMinimumSystemVersion` from the binary, `NSHighResolutionCapable` and the category
  - the licence texts, an ad-hoc signature, and `plutil` and `codesign` verification
- `scripts/test-bundle.sh` checks every plist key, the arm64 executable, the icon, the signature, and that no non-system dylib is linked. It passes, and a negative test fails as expected.
- The bundle launches and renders (`RUN_SECS=2`, 120 fps). SELFTEST from the bundle is owed, because the screen was locked. `BUILDING.md` has an "App bundle" section. I reviewed the scripts. Built in an isolated worktree.

## 2026-12-15: Phase 2 task 2.22 done (segmented control)
- `cad_ui::segmented::SegmentedControl`, a general widget with icon or text segments, reused by Settings in 2.34. A11y: a RadioGroup with RadioButton children (selected, position in set). Arrows, Home and End select with one `on_change` per change, with no wrap and dimmed segments skipped. One Tab stop.
- The thumb slides over `motion.base` (instant under Reduce Motion), and an interrupted slide continues from where the thumb is drawn. In the toolbar the control is one `ToolbarNav` entry, with an edge hand-off to the neighbouring buttons.
- The toolbar's theme switch uses it, and `ButtonStyle` was removed from `ToolButton`.
- Tests: 25+ in `crates/ui/tests/segmented.rs` (keys, clicks, the owner declining, dimming with focus, an empty control, an out-of-range index, an interrupted slide, Reduce Motion, layout, a11y, contrast pairs) and a real-composition app test. Mutation-checked.
- Goldens: `segmented/states-{light,dark}`, plus regenerated toolbar and shell goldens.
- Reviews: ui-designer approved; code-reviewer approved after one round (fixed: focus stranded when dimming, the thumb flying in from off-screen, an interrupted slide jumping).

## 2026-12-15: Phase 2 task 2.35 done (app icon)
- `assets/icon/cadApp-icon.svg`: a hand-authored 1024 master (macOS icon grid, 824 pt body, accent-blue isometric cube on a light tile). `assets/icon/cadApp.icns` is generated and committed.
- `scripts/build-icon.sh` rasterizes every size straight from the vector (`scripts/rasterize-svg.swift`, AppKit, no installs) and runs `iconutil`. `scripts/test-icon.sh` checks 16–1024 at @1x and @2x (PASS).
- ADR 0006 records the icon licence. Reviewed by me: the 1024 and 16 px renders and both scripts. Built in an isolated worktree.

## 2026-12-15: Phase 2 task 2.33 done (settings model and persistence)
- `cad-app/settings/`: `Settings` (schema version, theme, units, panel layout, window frame, unknown keys kept), lenient per-field decoding, secret-key denial at any depth, and typed `SettingsError`.
- `SettingsStore`: atomic writes (per-process temp file at 0600, fsync, rename, folder fsync), a generation guard so an older snapshot never overwrites newer data, a lock-free dirty check, a 500 ms debounce on the GPUI clock, and flushes on quit and before the SELFTEST exit.
- A damaged file falls back to defaults, is set aside as `.bad`, and queues a toast. A newer schema loads read-only.
- Wired in: the theme preference and panel layout load at start and save on change. Notices become toasts through `AppState`. ADR 0009 is amended (task 2.33).
- 44 settings tests: round trip, unknown keys, 9 damaged-file cases, unwritable folder, interrupted write, debounce, versioning, secrets, and fuzzing with proptest. Mutation-checked.
- Built in an isolated worktree. code-reviewer approved, and the follow-ups were re-reviewed.

## 2026-12-15: Phase 2 task 2.21 done (toolbar, button, icon wrapper, tooltip)
- `cad_ui::toolbar::ToolButton`, our own element replacing gpui-component's `Button`: rest, hover, pressed, selected, keyboard focus and disabled states from tokens; forced debug states; 28 pt hit targets; 16 pt Lucide glyphs. Disabled buttons are not Tab stops and never fire, and show their reason in the tooltip.
- `ToolbarNav` roving focus (spec §10.2): one Tab stop, and Left/Right skip dimmed buttons. When the focused button is dimmed, the stop and focus pass to the next enabled one. A click moves the stop without taking keyboard focus.
- Tooltips show the shortcut read from the live keymap (cad-ui receives only text).
- `cad-app/toolbar.rs` builds the band from the command registry (`surfaces::ToolbarGroup`). Panel toggles expose their on/off state.
- The a11y `name()` helper no longer borrows labels from nested named nodes. `text.disabled` was raised for legibility. Toolbar icons are 16 pt (spec amended).
- Goldens: state gallery, band, focus band and tooltips in both themes; all shell goldens regenerated with the real toolbar. Tests: hit rects of at least 28 pt, a11y names and selected state, 3:1 selected-glyph contrast, the real-composition Tab and arrow order, dimming hand-over, click focus. All mutation-checked.
- Reviews: code-reviewer (blocker fixed: the app's buttons weren't in the roving focus) and ui-designer both approved after one round.

## 2026-12-15: Phase 2 task 2.24 done (NumberField model)
- `cad_ui::model::number`: parse and format lengths (mm) and angles (deg) with an optional unit, clamp hints, an invalid state with the spec's messages, a commit, revert and blur API (`CommitOutcome`), arrow steps, scrub math with modifiers, accessible values ("40 millimeters"), and sanity bounds for rows without limits. It is pure Rust with no GPUI.
- 37 unit tests and 4 proptests (round-trip within 1e-9 mm, arbitrary strings never panic, random operation sequences stay finite and in range, and arrow steps never move the wrong way). All mutation-checked.
- `proptest` is now a dev-dependency of cad-ui (it was already in the workspace). The ADR 0007 "as built" note covers the API, a follow-up on the locale decimal separator, and the Mixed-state hand-off to 2.26.
- Built in an isolated worktree alongside 2.21. code-reviewer approved after two rounds: a stored value outside its limits could be clamped by mouse jitter or by an arrow key while the field had focus.

## 2026-12-15: Phase 2 task 2.19 done (live theme switch and Reduce Motion)
- `cad-app/theme_follow.rs` resolves the theme in one place, from the preference and the macOS appearance to the shell tokens, the NativeView background and the renderer clear colour (all from `surface.viewport`).
- Reduce Motion follows macOS live (`accessibilityDisplayShouldReduceMotion` and the shared accessibility-options notification). It can be forced with `REDUCE_MOTION=1` or a SELFTEST hook. GPUI's `App::set_reduce_motion` is the single flag.
- Renderer: `MotionState` (shared by the render loop and its tests) stops the auto-orbit under Reduce Motion. The new `orbit_frames()` and `presented_theme()` read-backs let SELFTEST check this.
- `cad_ui::motion` (`MotionExt`) gives motion durations that drop to 0 under Reduce Motion.
- New SELFTEST steps: `live_theme_check` overrides `NSApp.appearance` and checks that the shell, the NativeView and the presented clear colour all follow. `reduce_motion_check` checks 0 orbit frames while on, that the orbit resumes when off, and that the setting follows the OS. They are written but not yet run, because the screen was locked.
- code-reviewer approved after one round (blocker fixed: SELFTEST would have failed on Macs with Reduce Motion on). The new tests were mutation-checked.

## 2026-12-15: Phase 2 task 2.20 done (viewport hardening: N1, N5, N9)
- The render part (N1: about 10 wakeups/s while occluded, with a command-loop test asserting at most 15; N9: index counts above `u32::MAX` rejected, with a unit test) landed in `f4f52f4`, approved by code-reviewer.
- N5: the viewport's `drag_events` and `zoom_to_fit_count` counters now use `saturating_add`. This one-line change had no separate review; it matches the `zoom_to_fit_count` fix that code-reviewer approved in 2.18.
- The idle-CPU SELFTEST is owed, because the screen was locked.

## 2026-12-15: Phase 2 task 2.18 done (window shell layout)
- `cad_ui::shell` lays out the title band, sidebar (240, range 200–360), viewport, inspector (280, range 240–400) and timeline, with collapse rules, resize handles (double-click resets) and a 960×600 minimum window. The viewport always keeps at least 480 pt.
- The title is bound to `AppState` ("Untitled"), semibold, 16 pt after the traffic lights (no gap reserved in full screen). Clicks on toolbar controls don't start a window move.
- The viewport host is a Tab stop with `.key_context("Viewport")`, so cmd-0 zooms to fit. F6 / shift-F6 cycle the regions. Tab order is toolbar → sidebar → viewport → inspector → timeline.
- `commands::install` is wired with a sink, and the panel toggles work. gpui-component's `cmd-alt-i` inspector binding is unbound, with a test that fails if the unbind stops working.
- `AppState::text_input_focused` follows focus, including an input created and focused in one update (re-checked after the frame; weak focus handle).
- Goldens at 960×600 (collapsed and open) and 1440×900 (typical, empty, error, focus rings) in both themes; a no-overlap tiling test; Tab-order, focus and keyboard-activation tests.
- Reviews: code-reviewer (one blocker fixed: regions stole focus from their children) and ui-designer both approved.
- SELFTEST passed before the review fixes. The fixes still owe a run, because the screen was locked (see "SELFTEST runs owed" in the phase plan).

## 2026-12-14: Phase 2 task 2.17 done (command registry core)
- `crates/app/src/commands/` holds a static `CommandSpec` table (24 seed IDs; `file.*` is not registered) and one GPUI action per command.
  - Key bindings are built with `KeyBinding::load`, which never panics.
  - Availability is computed over `AppState`.
  - `app.*` commands are global listeners feeding a `CommandSink`.
  - A plain menu-tree model is ready for 2.31.
  - The committed ID snapshot is `crates/app/tests/command_ids.txt`.
- The text-edit commands (undo, redo, cut, copy, paste, select all) use gpui-component's own input actions. Their menu items are enabled only while a text field is focused, and clicking them reaches the field.
- All 11 ADR 0008 invariants are tested, plus a check that the seed table matches ADR 0008 and design-system §13. They were mutation-checked.
- code-reviewer approved after one round. The fix: Edit-menu Cut, Copy, Paste and Select All would otherwise have stayed greyed out.

## 2026-12-14: Phase 2 task 2.14 done (token test suite)
- `crates/ui/tests/tokens.rs` has 17 tests:
  - WCAG contrast for every pair in spec §2.5, in both themes, with translucent surfaces composited over the stated backdrops in sRGB
  - spec sync in both directions for colours, accent, type, space, size, layout, radii, elevation, motion and ease
  - the 4 pt grid
  - sidebar and viewport distinct from each other
  - a token lint over `crates/*/src` that catches raw colours, colour struct literals, named colours, `rgb8` with literals and font-size literals
- Every test category was mutation-tested.
- Shell font sizes now use `TypeStep` via `TypeStyle`, and the printed ratios in spec §2.5 were refreshed to the computed values (checked two-sided, ±0.01).
- code-reviewer approved after one round.

## 2026-12-14: Phase 2 tasks 2.13, 2.15, 2.16 done
- **2.13 tokens and theme (N7):**
  - `cad_ui::tokens` is pure data: 41 colour tokens plus type, spacing, size, layout, radius, elevation, motion and easing.
  - `theme::apply_theme` maps every gpui-component field from the tokens in one place. That includes the button, switch, slider and tab fields, so the selected tool well now uses `control.pressed`.
  - The viewport clear colour comes from `surface.viewport`, and `cad-app` has no raw colours left.
  - Dark translucent sidebar and toolbar retuned to `#1E1F23EB` and `#232428EB`, so they match their opaque twins.
- **2.15 golden and accessibility harness:**
  - `cad-ui` tests capture headless goldens in both themes, with mask, tolerance, diff PNG and `UPDATE_GOLDENS` (guarded in CI).
  - OS-mismatch policy: locally a mismatch only warns; in CI it fails, except for the `runner: local` bootstrap until 2.38.
  - Also added: `assert_a11y`, `assert_no_unlabeled` and `tab_order`.
  - Forced visual states live in `cad_ui::debug_states` (debug builds only).
  - `test-support` stays out of release.
- **2.16 models:**
  - `cad_ui::model`: tree, inspector (with `NumberLimits`), timeline and toast models, and Empty, Typical and Error fixtures (the fixtures live in `cad-ui`; see ADR 0007, as built).
  - `cad-app`: `Selection` (primary last; set, toggle, extend and clear each emit once) and `AppState`.
- Reviews: all three approved by code-reviewer after one round of changes each. Workspace fmt, clippy and test are green, and SELFTEST passes.

## 2026-12-14: Phase 2 task 2.12 done (`cad-ui` crate, N4)
- New `crates/ui` (`cad-ui`) with `tokens`, `theme` and `widgets` modules. `gpui-component`, `gpui-base` and `gpui-kit-assets` are now `cad-ui`-only; `cargo tree -i gpui-component` lists only `cad-ui`.
- `cad-app` keeps the viewport-theme conversion, as ADR 0007 requires.
- Cold start is unchanged (median 137 ms vs 143 ms before, under load), and the binary grew by 17 KB.
- code-reviewer approved. Follow-up for 2.21/2.22: `tool_button` and `segment_button` should return `impl IntoElement` or a wrapper, not gpui-component's `Button`.

## 2026-12-14: Phase 2 task 2.11 done (window blur check): GO
- Blurred window background (`NSVisualEffectView`), translucent sidebar and toolbar tokens, and the opaque fallback driven by Reduce Transparency, with a live `NSWorkspace` notification observer.
- New SELFTEST step 5b checks, for forced on, forced off and following the OS:
  - the effect-view count
  - `isOpaque`
  - the theme background and token alpha
  - that the viewport keeps rendering
- Verdict: GO. It reads as a macOS sidebar, with no artefacts at the viewport edge. Follow-up for 2.13: the dark translucent sidebar comes out lighter than its opaque twin, so tune its alpha.
- Added `block2` and `futures` rows to ADR 0001 and 0006. Both were already in `Cargo.lock`.
- code-reviewer approved after one round.

## 2026-12-14: Phase 2 spikes 2.8–2.10 done
- **2.8 golden capture:**
  - `HeadlessAppContext` + `current_headless_renderer` is the default. It is byte-identical across runs, needs no window server, and pins scale at 2.0.
  - `VisualTestAppContext` gives identical pixels and is kept as the fallback.
  - [ADR 0010](decisions/0010-ui-verification.md) §2 is updated. The CI determinism check is deferred to 2.38.
- **2.9 accessibility gallery:**
  - Every gap has a fallback, so there is no ADR 0002 revisit. The table is in [a11y-gaps.md](specs/ui-spike/a11y-gaps.md).
  - Custom builds: `NumberField` (SpinButton with value, unit and range), the segmented control (RadioGroup) and the sidebar tree (expanded state and level carried in the label). Toasts announce through `LiveRegion`.
  - The native walk needs the display awake.
- **2.10 live resize / N3:**
  - Worst lag fell from 33–36 ms (2.0–2.2 frames) to 20–24 ms (1.2–1.5 frames). Zero frames were presented at a stale size.
  - `contentsScale` now follows backing-scale changes.
  - The renderer drops a stale frame only while a resize is pending, capped at 2 in a row.
  - SELFTEST fails fast if the window is not key or not visible. Run it locally under `caffeinate -u`.
  - Results are in [ADR 0002](decisions/0002-ui-framework.md).
- **Reviews:** code-reviewer approved 2.8 and 2.9 (spikes) and 2.10 after one round of changes. Gates pass, and SELFTEST passed 4/4 on the final code.

## 2026-12-14: Phase 2 tasks 2.2–2.7 done (ADRs 0007–0010, design-system spec)
- ADRs, all Accepted:
  - [0007](decisions/0007-ui-layer-structure.md): new `cad-ui` crate and view-model boundary
  - [0008](decisions/0008-command-system.md): one command registry for menus, shortcuts, ⌘K and tooltips, plus Phase 5 and 8 requirements for transactions, Operation serde/schema and the AI trait
  - [0009](decisions/0009-app-identity-and-settings.md): bundle ID `io.github.dalva8711.cad` and the settings file
  - [0010](decisions/0010-ui-verification.md): goldens, accessibility-tree tests, `REQUIRE_GPU` and the cold-start gate
- Amended ADRs 0001, 0002 and 0006.
- [design-system.md](specs/design-system.md):
  - 41 colour tokens, light and dark, with one fixed accent: `#0A62D6` light, `#2670E0` dark
  - every contrast pair is computed and passes
  - one shortcut table that matches ADR 0008
- Reviews:
  - rust-architect checked buildability at the pins
  - ai-integration-engineer reviewed ADR 0008
  - code-reviewer approved after 3 rounds
- Judgment calls while the user was away:
  - command IDs may contain digits, so `export.3mf` is valid
  - ctrl-cmd-S toggles the sidebar and cmd-alt-I the inspector
  - selected-row labels use `text.primary`, and the accent is for glyphs only
  - corners are plain rounded, with no squircle
  - Reduce Motion makes fades instant too
  - Lucide keeps its native stroke
  - `file.*` commands are not registered in Phase 2

## 2026-12-14: Phase 2 started; 2.1 done (Phase 1 doc hygiene)
- Fixed the stale CI-in-progress text in `PLAN.md` and `PROGRESS.md`. CI is green on `main` (run 49359100555). `BUILDING.md` has no placeholder left, and its cached times are recorded.
- Ticked [adr-review.md §6](specs/adr-review.md) items 1–24 after checking each against [reviews/1.21-1.22.md](specs/reviews/1.21-1.22.md), the manifests and the code. Item 10 (fail-closed build) rests on the review's recorded run and was not re-run.
- Not touched: `docs/decisions/*` and `docs/specs/design-system.md` (other agents editing). Not committed.
- **Files:** `docs/PLAN.md`, `docs/PROGRESS.md`, `docs/specs/adr-review.md`, `docs/phase-plans/phase-2.md`. `BUILDING.md` checked, unchanged.

---

## 2026-12-14: Phase 1 complete: summary (Technical spikes and key decisions)

**Status:** ✅ Done. Every exit-check item is met, including CI green on `main` at `04a7936` (run 49359100555, both the `check` and `licenses` jobs). See [phase-plans/phase-1.md](phase-plans/phase-1.md).

**Decisions** (all Accepted 2026-12-14 after the 1.20 ADR review, [adr-review.md](specs/adr-review.md), APPROVE):
- **UI: GPUI** with gpui-component, viewport through `NativeView` + `CAMetalLayer`, wgpu 31. [ADR 0002](decisions/0002-ui-framework.md)
- **Kernel: OCCT via cadrum 0.9.3**, with a sha256-pinned prebuilt OCCT and a fail-closed build. Only `cad-kernel` depends on it. [ADR 0003](decisions/0003-geometry-kernel.md)
- **Sketch solver: a custom Levenberg–Marquardt solver**, with ezpz as the oracle and fallback. The sparse `faer` port is deferred to Phase 4. [ADR 0004](decisions/0004-sketch-solver.md)
- **File format: zip with `meta.json`, `document.json` (source of truth), and an optional `cache/mesh.bin` that is never trusted.** Persistent IDs for faces and edges. [ADR 0005](decisions/0005-project-file-format.md), [file-format.md](specs/file-format.md)
- **License: MIT OR Apache-2.0**, with no copyleft dependency forcing a change. [ADR 0006](decisions/0006-project-license.md), [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md)

**Shipped:** the hello cube. `cargo run -p cad-app --release` opens a GPUI window with a toolbar stub and a wgpu viewport. The viewport shows a 40×30×20 mm box built by `cad-kernel` (OCCT) and drawn by `cad-render`. Light and dark follow the system. CI runs on the real stack (fmt, clippy, tests, cargo-deny licenses, and an OCCT fetch that is sha256-verified before cargo).

**Exit check:**
| Item | Result | Evidence |
|---|---|---|
| ADRs 0002–0005 Accepted and on `main` | Met | [decisions/](decisions/), [adr-review.md](specs/adr-review.md), [reviews/phase-1.md §5](specs/reviews/phase-1.md) |
| ADR 0006 Accepted, and `Cargo.toml` license matches | Met (S1 notices gap fixed in 1b5847a) | [ADR 0006](decisions/0006-project-license.md), `Cargo.toml` |
| Hello cube at ≥ 60 fps at 1440×900, both themes | Met. SELFTEST PASS. Light and dark each 60.0 fps mean, p95 about 17 ms, vsync-locked at 60 Hz | [reviews/phase-1.md §1](specs/reviews/phase-1.md), [screenshots/](specs/screenshots/), [1.24 UI review](specs/reviews/1.24-ui.md) (APPROVE) |
| CI green on `main` with the real stack | Met. Run 49359100555 on `main` passed the `check` and `licenses` jobs. Earlier: run 49346705789 on ecffd96 | [reviews/phase-1.md §1, §5](specs/reviews/phase-1.md), [BUILDING.md](../BUILDING.md) |
| `docs/perf-log.md` baseline | Met. Cold start median 115.5 ms, 22.06 MB stripped, idle 0.00%, 60 fps on re-check | [perf-log.md](perf-log.md) |

**Known gaps and deferred items:**
- **No live VoiceOver pass.** `AXIsProcessTrusted()` was false in this environment. Tab focus traversal is unverified. See [design-scoring.md](specs/ui-spike/design-scoring.md) and [gpui.md](specs/ui-spike/gpui.md).
- **OCCT mirror deferred** until the user approves publishing a third-party binary. The fetch script fails clearly without `OCCT_MIRROR_URL`. [ADR 0003 §1](decisions/0003-geometry-kernel.md), [adr-review.md](specs/adr-review.md) item 42.
- **CI times recorded.** Uncached `check` job: 9 min 3 s. Cached: 2 min 9 s and 2 min 32 s (runs 49350933627 and 49351896594). Both are in [BUILDING.md](../BUILDING.md).
- **Phase 2 UI carry-overs:** the 8 items and the carry list in [reviews/1.24-ui.md](specs/reviews/1.24-ui.md). They include tokens, one icon set, a vibrant sidebar, the accessibility pass, live-resize lag, and empty and error states.
- **Phase 4 entry criterion:** the sparse `faer` solver port and entry criteria E1–E12. Also the per-constraint residuals in non-converged reports and the `app → sketch` edge decision. [adr-review.md, "Deferred beyond 1.25"](specs/adr-review.md)
- **Phase 5 entry criterion:** the cadrum provenance fork, with `Generated`, edge and vertex history, and `Result`-returning constructors. [ADR 0003 §4](decisions/0003-geometry-kernel.md)
- **Other deferred items** from the same list: the Phase 2 accessibility-tree test, the Phase 5 fillet `source` definition and fuzz target, the Phase 7 BLAKE3 cache hash, the Phase 8 process isolation for kernel ops, and the release items (README and notices, LGPL texts, OCCT source attachments, and the `BUILDING.md` relink section).
- **Open nits from the phase review (N1–N9):** the occluded-window hot poll, the startup and shutdown blocking, the stale `contentsScale`, the `ui::widgets` bypass, the `drag_events` overflow, the threaded viewport not in CI (N6), the viewport colors not from tokens, the `spikes.yml` expression injection, and the index-count clamp. S1–S3 are fixed. N10 is addressed by the 1.26 baseline. [reviews/phase-1.md §3](specs/reviews/phase-1.md)
- **Doc hygiene:** the item checkboxes 1–24 in [adr-review.md §6](specs/adr-review.md) were ticked in task 2.1, after checking them against [reviews/1.21-1.22.md](specs/reviews/1.21-1.22.md) and the code. Item 10 (the fail-closed build) rests on the 1.21–1.22 review's recorded run and was not re-run in 2.1.

**Next:** Phase 2 (design system and app shell). Planning is required first, per CLAUDE.md: a planner-written `phase-plans/phase-2.md`, verified library docs, user questions, and user approval before any code.

---

## 2026-12-14: Phase 1, task 1.27 (phase review and fixes)
- Code review of the whole Phase 1 diff: **APPROVE (code)**, with no blockers. The exit check was left open for CI and the perf log. S1 through S3 were fixed in code and docs (`RUN_SECS` validation, `Camera::sanitized` on `Set`, and the license rows). S4 is this task's bookkeeping.
- **Files:** [specs/reviews/phase-1.md](specs/reviews/phase-1.md), `crates/app/src/workspace.rs`, `crates/render/src/camera.rs`, `crates/render/src/viewport.rs`, [decisions/0006-project-license.md](decisions/0006-project-license.md), [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md). Commit `1b5847a`.

## 2026-12-14: Phase 1, task 1.26 (performance baseline)
- Baseline on the hello cube, commit `1b5847a`, Apple M4, macOS 27.2.1. Cold start median 115.5 ms (target < 1 s). Stripped release binary 22.06 MB (target ~50 MB). Idle CPU 0.00% over 30 s. fps 58.6 mean on the first run and 60.0 on re-check (3 runs). Peak RSS 99.0 MB. Clean release build 103.9 s, incremental 18.6 s. SELFTEST PASS.
- The CI build time (5m21s) comes from a run that predates the real-stack CI, so it is not a hello-cube figure. It needs re-recording once CI is green.
- **Files:** [perf-log.md](perf-log.md), [scripts/perf-baseline.sh](../scripts/perf-baseline.sh). Commit `006aa05`.

## 2026-12-14: Phase 1, task 1.24 (hello cube app and UI review)
- `cad-app` hello cube: GPUI window with a toolbar stub, `NativeView` hosting the `CAMetalLayer` viewport, light and dark following the system, and a `SELFTEST` mode. Geometry is built on a worker thread. Screenshots committed.
- Added ADR 0001 placement rows for `bytemuck`, `objc2-core-foundation`, and `libc`, and kept the proptest regression seed.
- UI review (ui-designer): **APPROVE for Phase 1 scope**, with 8 Phase 2 carry-overs.
- **Files:** `crates/app/`, [specs/screenshots/hello-cube-light.png](specs/screenshots/hello-cube-light.png), [specs/screenshots/hello-cube-dark.png](specs/screenshots/hello-cube-dark.png), [specs/reviews/1.24-ui.md](specs/reviews/1.24-ui.md), [decisions/0001-workspace-layout.md](decisions/0001-workspace-layout.md). Commits `85aada3`, `7cd967e`, `6eaa9b1`.

## 2026-12-14: Phase 1, task 1.23 (cad-render mesh viewport)
- `cad-render`: mesh upload, depth buffer, 4× MSAA, simple hemispheric and key lighting, an orbit camera, and a render thread per viewport with an `mpsc` command channel. Offscreen GPU tests check the center pixel, the clear color, and that the two themes differ. No GPUI or AppKit type is in the public API.
- **Files:** `crates/render/`. Commit `9505187`. Related: [decisions/0002-ui-framework.md](decisions/0002-ui-framework.md).

## 2026-12-14: Phase 1, tasks 1.21, 1.22 (wire dependencies, cad-kernel box and tessellation)
- 1.21: wired the kernel, wgpu, and UI dependencies, with the OCCT fetch pinned by sha256 and a fail-closed cadrum build.
- 1.22: `cad-kernel` exposes `make_box` and `tessellate` behind a kernel-agnostic `Mesh`, with typed errors and tests for watertightness and volume.
- Review fixes: S1, a `build.rs` guard so an unverified OCCT can't be linked. S2, `Solid` is `!Send` and `!Sync`.
- **Files:** `crates/kernel/`, `Cargo.toml`, `scripts/fetch-occt.sh`, [specs/reviews/1.21-1.22.md](specs/reviews/1.21-1.22.md). Commits `78d8b09`, `70404fd`, `b28c371`. Related: [decisions/0003-geometry-kernel.md](decisions/0003-geometry-kernel.md).

## 2026-12-14: Phase 1, task 1.25 (CI for the real stack)
- CI now fetches OCCT with `scripts/fetch-occt.sh` before cargo, caches it, and fails if the build log shows a prebuilt download from an unpinned URL. It also checks `cargo tree --invert cadrum` and runs the licenses job. Uncached check time: 9 min 3 s.
- Not done: the cached time is unrecorded, the OCCT mirror is deferred pending user approval, and the optional `source` job was skipped.
- **Files:** `.github/workflows/ci.yml`, `.github/workflows/spikes.yml`, `scripts/fetch-occt.sh`, `scripts/test-fetch-occt.sh`, [specs/adr-review.md](specs/adr-review.md). Commit `ecffd96`.

## 2026-12-14: Phase 1, task 1.20 (ADR review)
- Reviewed ADRs 0001–0006 for consistency with each other and with the layering. **APPROVE.** ADRs 0002–0006 are set to Accepted. A 46-item follow-up checklist covers 1.21–1.25.
- **Files:** [specs/adr-review.md](specs/adr-review.md), [decisions/](decisions/). Commit `3413e5c`.

## 2026-12-14: Phase 1, tasks 1.14, 1.19 (ADR 0002 and ADR 0006)
- 1.14: ADR 0002 chooses GPUI (`gpui-pre` 0.3.16 and `gpui-component` 0.13.0), with wgpu 31 for the viewport.
- 1.19: ADR 0006 keeps MIT OR Apache-2.0. Added `LICENSE-MIT`, `LICENSE-APACHE`, `THIRD_PARTY_NOTICES.md`, `deny.toml`, and a `cargo deny check licenses` job in CI.
- **Files:** [decisions/0002-ui-framework.md](decisions/0002-ui-framework.md), [decisions/0006-project-license.md](decisions/0006-project-license.md), [specs/ui-spike-results.md](specs/ui-spike-results.md), `deny.toml`, `THIRD_PARTY_NOTICES.md`, `LICENSE-*`, `.github/workflows/ci.yml`. Commit `9389143`.

## 2026-12-14: Phase 1, task 1.12 (UI measurements)
- Measured every surviving UI candidate on a quiet machine. All pass the gates. GPUI has the fastest cold start and iced the smallest binary.
- **Files:** [specs/ui-spike-results.md](specs/ui-spike-results.md), `spikes/ui/measure/`. Commit `7be06b2`.

## 2026-12-14: Agents: model assignment
- Assigned opus, sonnet, or haiku to each agent by task difficulty. Commit `a6c1cfd`.

## 2026-12-13: Phase 1, task 1.10 and review of 1.10/1.17 measurement code
- 1.10: kernel scoring. OCCT via cadrum scored 86.5 and truck 41. ADR 0003 was first written as Proposed.
- Code review of the spike measurement code (1.10 and 1.17): no blockers.
- **Files:** [specs/kernel-benchmark.md](specs/kernel-benchmark.md), [specs/measurement-review.md](specs/measurement-review.md), [decisions/0003-geometry-kernel.md](decisions/0003-geometry-kernel.md). Commits `4072504`, `83a2b9a`.

## 2026-12-13: Phase 1, task 1.17 (sketch solver scoring)
- Scored the solver candidates and wrote ADR 0004 as Proposed: a custom LM solver with ezpz as the oracle and fallback.
- **Files:** [decisions/0004-sketch-solver.md](decisions/0004-sketch-solver.md), [specs/sketch-solver-benchmark.md](specs/sketch-solver-benchmark.md). Commit `8bbf745`.

## 2026-12-13: Phase 1, tasks 1.15, 1.16 (sketch solver spike)
- Built a custom Levenberg–Marquardt solver with DOF and redundancy analysis, and wrapped ezpz. Both pass the drag gate on S2 and S3.
- **Files:** `spikes/solver/`, [specs/sketch-solver-benchmark.md](specs/sketch-solver-benchmark.md). Commit `2d996cb`.

## 2026-12-13: Phase 1, task 1.13 (blind UI design scoring)
- Scored the look and tool access, text rendering, and accessibility. Look: iced > Slint > GPUI. Text and accessibility: GPUI > Slint > iced. The live VoiceOver session was not run.
- **Files:** [specs/ui-spike/design-scoring.md](specs/ui-spike/design-scoring.md). Commit `c9d879b`.

## 2026-12-13: Phase 1, tasks 1.11a, 1.11b, 1.11c, 1.11d (mock screens)
- Built a mock screen in iced (9.4 MB, 60 fps, no accessibility), in Slint (18 MB, 60 fps, AccessKit, wgpu 30 pin), and in GPUI with gpui-component (21.7 MB, AccessKit, drag verified). 1.11d (egui) was skipped because no candidate failed a hard gate.
- **Files:** `spikes/ui/`, [specs/ui-spike/iced.md](specs/ui-spike/iced.md), [specs/ui-spike/slint.md](specs/ui-spike/slint.md), [specs/ui-spike/gpui.md](specs/ui-spike/gpui.md). Commits `ab2c317`, `72de8c9`, `f07dcb9`.

## 2026-12-13: Phase 1, tasks 1.6–1.9 (kernel adapters)
- 1.6–1.7, truck and monstertruck: the adapters fail hard gates. K1 panics, and K4 is unsupported. No provenance.
- 1.8–1.9, OCCT via cadrum: K1–K11 all pass, with provenance findings and supply-chain findings.
- **Files:** `spikes/kernel-bench/{truck,monstertruck,occt}/`, [specs/kernel-benchmark.md](specs/kernel-benchmark.md). Commits `cae2aee`, `6b088fa`.

## 2026-12-13: Phase 1, task 1.18 (file-format prototype)
- Prototype of zip plus JSON, with a migration test, unknown-field preservation, and persistent IDs. ADR 0005 was first written as Proposed.
- **Files:** `spikes/file-format/`, [decisions/0005-project-file-format.md](decisions/0005-project-file-format.md), [specs/file-format.md](specs/file-format.md). Commit `5c92a24`.

## 2026-12-13: Phase 1, task 1.5 (kernel benchmark harness)
- Built the kernel-agnostic harness (signed volume, watertightness, JSON rows), and wrote the method and cases K1–K11. Harness tests pass on a cube and a tetrahedron, and on a cube with a deleted triangle.
- **Files:** `spikes/kernel-bench/common/`, [specs/kernel-benchmark.md](specs/kernel-benchmark.md). Commit `0eccf6e`.

## 2026-12-13: Phase 1, tasks 1.3, 1.4 (risk gates)
- 1.3: GPUI viewport embedding **passed** through `NativeView` + `CAMetalLayer` (wgpu 31, 60 fps, no per-frame copy).
- 1.4: OCCT smoke test. cadrum is viable. opencascade-rs aborts on C++ exceptions. Added a window screenshot tool.
- **Files:** `spikes/gpui-viewport/`, `spikes/occt-smoke/`, [specs/ui-spike-results.md](specs/ui-spike-results.md), [specs/kernel-benchmark.md](specs/kernel-benchmark.md), `spikes/ui/tools/shot.sh`. Commits `80326e5`, `c6cbbf3`, `f23bdd7`.

## 2026-12-13: Phase 1, task 1.2 (spikes scaffold and version census)
- `spikes/README.md` with the throwaway rules and the version census (wgpu per UI framework, toolchain needs per kernel). Root `Cargo.toml` excludes `spikes/`. Manual `spikes.yml` workflow (`workflow_dispatch` only).
- **Files:** [spikes/README.md](../spikes/README.md), `Cargo.toml`, `.github/workflows/spikes.yml`. Commit `56e90ce`.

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
