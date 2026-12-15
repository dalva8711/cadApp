# Phase 2 UI input memo (ui-designer advisory to planner)

Date: 2026-12-14. Advisory only; not the phase plan. Inputs: PLAN.md Phase 2, ADR 0002, reviews 1.24-ui and phase-1, `crates/app/src/{workspace.rs,ui/theme.rs,ui/widgets.rs,viewport.rs}`.

Starting point: `ui/theme.rs` holds 11 placeholder tokens as raw hex; `ui/widgets.rs` is the only file that imports gpui-component (keep that rule). gpui-component 0.13 already ships: sidebar, toolbar, title_bar, popover, tooltip, notification, command, setting, menu, native_menu, input (NumberInput), dock, resizable, tab, tree, list, empty, skeleton, kbd, switch, radio, slider, dialog, sheet.

## 1. Outline of `docs/specs/design-system.md`
1. Principles (north star, one accent, few borders, 150-250 ms ease-out).
2. Token architecture, two layers:
   - Primitives (private, never used by screens): `gray.0..12`, `blue.*` etc., per appearance.
   - Semantic tokens (the only thing UI code reads), named `group.role[.state]`:
     - `surface.window | sidebar | toolbar | inspector | viewport | overlay | raised | input`
     - `text.primary | secondary | tertiary | disabled | on-accent | link`
     - `border.hairline | strong | focus`
     - `accent.default | hover | pressed | subtle` (tint for selection)
     - `control.fill | hover | pressed | selected | disabled`
     - `status.success | warning | danger | info` (+ `.subtle` fills)
     - `viewport.bg | grid | model.base | edge | sel | hover | plate`
   - Rust: one `Tokens` struct per appearance in `ui/tokens.rs`, plus a generated or hand-kept table in the spec; a test asserts the spec table and the code agree (name + both values).
3. Light/dark: each token has an explicit light and dark value (system-color-like, sRGB hex or OKLCH source, documented), plus a third resolved set "increased contrast" is deferred (note as future). Theme = System | Light | Dark, system is the default; follows `window.appearance()` live.
4. Typography: SF Pro via system font, a strict scale (proposed: caption 11, footnote 12, body 13, subhead 13 semibold, title3 15, title2 17, title1 22, mono-numeric 12 tabular). Each step = size, line height, weight, tracking. Only named steps allowed; no `text_size(px(..))` literals outside `tokens.rs`. Tabular figures for all numeric fields.
5. Spacing (4 pt grid: 2,4,8,12,16,24,32), control heights (mini 20 / small 24 / regular 28 / large 32), hit target minimum 28 pt, toolbar 52 pt, sidebar default 240 pt (min 200, max 360), inspector 280 pt.
6. Radius (continuous/squircle where GPUI allows, else note the fallback): control 6, field 6, card 10, popover 12, window-level 10; shadows (elevation 1/2/3 as layered soft shadows, per appearance).
7. Materials: `surface.sidebar` / `surface.toolbar` defined as {tint, alpha, blur-source}. Vibrancy policy in section 4 (risk). Always have an opaque-step fallback that already looks correct.
8. Motion: durations (fast 120, base 180, slow 250 ms), curves (ease-out standard, ease-in-out for panel resize), what animates (hover fade, selection thumb slide, popover/toast in/out, panel collapse) and what must not; reduce-motion rule (respect macOS setting; auto-orbit and thumb slide become instant).
9. Iconography: pick one set (see below), 16 pt default, 1.5 pt stroke, grid, naming `icon.<verb|noun>`, tooltip + a11y label required for every icon-only control.
10. State matrix: every control defines default, hover, pressed, focus (keyboard ring, `border.focus`, 2 pt, 2 pt offset), selected, disabled, plus loading/error where relevant. Table per component; "missing state" is a review blocker.
11. Components catalog (anatomy, tokens used, states, keyboard behavior, a11y role + label rule).
12. Layout: window regions, min window size (propose 960x600), collapse rules, focus order (toolbar, sidebar, viewport, inspector, timeline).
13. Accessibility: AA contrast table (generated), focus order, VoiceOver label rules, keyboard map.
14. Empty/error/loading state patterns; copy tone (plain words for a CAD beginner).
15. Review checklist (what ui-designer checks), plus changelog.

Icon set recommendation: keep Lucide (already shipped via gpui-kit-assets, MIT/ISC, consistent 24 grid, 1.5-2 pt stroke) rendered at 16 pt, custom SVGs only for CAD-specific glyphs (extrude, sketch, fillet, chamfer). SF Symbols can't be redistributed outside Apple platforms and aren't loadable as SVG through GPUI; do not plan on them. Note the stroke-weight mismatch with SF and tune stroke to 1.5.

## 2. Component build order and reuse
Order (each step lands with tokens + states + a11y + goldens before the next):
0. Tokens, type scale, motion, icon wrapper, state helper (`ui/tokens.rs`, `ui/style.rs`). Prerequisite for all.
1. Window shell: title bar integration, resizable regions (left sidebar / viewport / right inspector / bottom timeline), min size, collapse. Reuse `resizable`, `title_bar`; custom layout glue.
2. Toolbar + button + segmented control + tooltip (fixes review items 1, 3, 6). Reuse `button`, `toolbar`, `tooltip`; segmented control custom (thin wrapper over radio-group semantics; gpui-component's tab/ButtonGroup style does not match the macOS thumb).
3. Sidebar (history + bodies tree). Reuse `sidebar`, `tree`, `list`, `empty`; custom row styling, section headers, material.
4. Inspector panel + numeric field with units and scrubbing. Reuse `input`/NumberInput as the text-edit core; custom: unit parsing/formatting (mm, deg, expressions later), scrub-drag on the label (cursor hide, shift = fine, option = coarse), tabular figures, clamp/invalid state, undo-able commit. Highest custom effort and highest value; give it its own task and a pure-Rust model with unit tests.
5. Popover + menu + context menu. Reuse `popover`, `menu`; restyle.
6. Toast / notifications. Reuse `notification`; restyle, add live-region announcement (`live_region` exists).
7. Command palette (cmd-K). Reuse `command`; custom: command registry (single source of truth shared by menus, shortcuts, palette; Phase 8 AI tools can reuse it), fuzzy ranking, shortcut display with `kbd`.
8. Native menus and shortcuts: `native_menu` / GPUI `Menu` for the macOS menu bar (App, File, Edit, View, Window, Help), standard roles (Quit, Hide, Services, Window), shortcuts from the same registry; trackpad gestures (pinch, two-finger scroll) routed in `viewport.rs` input overlay (hand off camera math to graphics-engineer).
9. Settings window (Appearance: System/Light/Dark, units, default printer later). Reuse `setting` page components; separate window with standard cmd-comma; restyle.
10. App icon: `.icns` from a 1024 master (squircle, light/dark variant not required on macOS 26 beyond the standard icon), bundle via `cargo-bundle` or a small script producing `.app` with Info.plist; verify in CI by checking the bundle contains the icon and the plist keys.
11. Bottom timeline (placeholder strip, reuses list/tab); real content arrives Phase 4+.

Cross-cutting, done alongside: empty and error states, reduce motion, focus ring, hover/pressed states.

## 3. Carry-over mapping and verification without manual checks
Verification toolkit (all headless or in-process, in `SELFTEST`-style or `cargo test`):
- Contrast test: unit test over the token table, computing WCAG ratio for every declared text/surface pair in both themes (>= 4.5 body, >= 3.0 large text and UI glyphs/focus ring). Fails the build.
- Token-lint test: grep-style test that fails on `rgb(`/`rgba(`/`hsla(`/`px(` font-size literals and `text_size(` outside `ui/tokens.rs`/`ui/style.rs`.
- Spec-sync test: tokens in code == tokens in the spec table.
- Golden images: render the shell to PNG in-process (existing selftest window capture path, or offscreen GPUI render) for light and dark at 2 sizes (min and 1440x900), plus component gallery screens per state (hover/pressed/focus/disabled forced via a debug state override, not real pointer). Compare with a perceptual tolerance (per-pixel threshold + max differing %), baselines committed under `docs/specs/screenshots/golden/`. The viewport region is masked (box auto-orbit) or the orbit is frozen via a test hook.
- Accessibility-tree test: walk the AccessKit/NSAccessibility tree in-process (`accessibilityChildren` on the window's contentView, as SELFTEST can do) and assert roles, names, selected/checked state, focus order, and that every icon-only control has a non-empty label.
- Synthetic input: in-process `NSEvent` delivery (already proven for drags in 1.11c) and GPUI test-context `simulate_*` for keyboard: Tab order, arrow keys in segmented control and tree, Escape closes popover, cmd-K opens palette and Enter runs a command, scrub drag changes a field, typing "12.5" commits, menu key equivalents fire the registered command.
- Blind-look re-score: rerun the 1.13 blind rubric on golden images with a fresh reviewer (ui-designer in a clean context, or the user-free equivalent: score from images only). Target >= 4.0; if < 3.5, reopen ADR 0002 (trigger is written in the ADR).
- Perf: cold start < 1 s (existing perf harness), idle 0 percent, fps unchanged, checked in CI-able selftest.

| Carry-over item | Task | Acceptance (automated) |
|---|---|---|
| Replace hard-coded values with tokens | T0 tokens | token-lint test passes; theme.rs raw hex only in primitives |
| One icon set/size, 28 pt targets, tooltips + labels (review 1, 6) | T2 toolbar/segmented | a11y-tree test: all icon buttons labelled; golden: icons same size; hit-rect >= 28 asserted via layout bounds |
| Sidebar material + distinct viewport token (2) | T0 + T3 | contrast/delta test: sidebar vs viewport token luminance delta >= threshold in dark; golden both themes |
| Selected tool accent + all states (3) | T2 | state gallery goldens (hover/pressed/focus/disabled/selected) both themes; contrast >= 3:1 for selected glyph |
| Viewport tokens, edge lines (4) | T0 tokens; edges owned by graphics-engineer (Phase 3) | tokens exist and feed `cad-render` Theme; edge pass explicitly deferred, noted in plan |
| Title spacing, real doc name, type scale (5, 7) | T1 shell | golden; type-lint test; title bound to document name state |
| Chip as `surface.overlay` w/ shadow (8) | T0/T1 | golden both themes |
| WCAG AA for 11 pt secondary text | T0 | contrast test (11 pt counts as small text: 4.5:1). Note `text_tertiary` currently equals secondary in light; define distinct values that pass |
| Focus order toolbar, sidebar, viewport, inspector | T1 | synthetic Tab test asserts order |
| VoiceOver pass | each component | a11y-tree test per component; plus a gate that no `Unlabeled` nodes exist in the whole tree |
| Live-resize layer lag | R1 spike (see risks) | in-process resize sequence via `setFrame` over N steps, capture per-step: assert layer bounds == view bounds within 2 frames and no frame has a clear-hole color (sample pixels vs `viewport.bg`) |
| Viewport bg follows system theme switch | T1 | selftest toggles appearance via `NSApp.appearance` override and asserts NativeView background and renderer clear color change in the same frame budget; goldens |
| Empty/error states (empty browser, failed build) | T3 + toast | goldens + a11y labels; error text copy reviewed for plain language |
| Reduce-motion for auto-orbit | T1/T0 motion | read `NSWorkspace.accessibilityDisplayShouldReduceMotion` (override via test hook); selftest asserts orbit frames 0 when on |
| Min window width | T1 | resize-to-min golden: no overlap, asserted by non-intersecting element bounds in layout test |
| Theme manual override + settings window | T9 | synthetic: set Dark in settings, assert tokens + persisted pref reload; System follows appearance change |
| Menus, shortcuts, gestures | T8 | menu-tree test: every command appears in the registry, no duplicate key equivalents; synthetic keystrokes fire commands; pinch/scroll events change camera |
| App icon | T10 | bundle test: icns has all sizes, plist keys present |
| Cold start < 1 s | all | perf harness, per-task budget (no task adds > 30 ms) |

## 4. Risks and early de-risking
Schedule these spikes first (R1-R3 in week one of the phase, time-boxed to 1 day each, before component work):
- R1 Vibrancy/materials: GPUI draws its own window content; true NSVisualEffectView behind a GPUI region is not provided by gpui-component. Options: (a) GPUI window `WindowBackgroundAppearance::Blurred` (whole-window blur) with translucent tokens only on sidebar/toolbar and opaque panes elsewhere; (b) a `NativeView` hosting an `NSVisualEffectView` placed behind the sidebar (we already host NativeView for the viewport). Spike both, pick (a) if it looks right, since (b) risks z-order and hit-testing. Fallback: opaque `surface.sidebar` step that already passes the blind look. Do not block the phase on real vibrancy; acceptance is "reads as a material" in goldens. Capturing goldens: blur depends on what is behind the window, so goldens must use a fixed backdrop or the opaque fallback; call this out in the spec.
- R2 Live-resize CAMetalLayer lag: measure with synthetic frame sequence (see table); mitigation already in ADR (matching background, apply Resize on main thread if off-thread reconfigure glitches, `presentsWithTransaction` / `allowsNextDrawableTimeout` options). Decide before the shell layout is final.
- R3 Accessibility tree under GPUI 0.3.16: AccessKit support is partial (roles for custom `div`s via `aria_label`/role; no equivalent of full control semantics like slider value, selected, expanded). Spike: build a gallery of one of each planned component and dump the tree; list gaps (numeric field value/range, segmented selected state, command palette list, toast live region). For gaps, prefer using gpui-component's own accessible primitives; where impossible, file them as known limits with a fallback (labels carry state text, e.g. "Light, selected"). Do not upgrade to gpui-component 1.0 unless the a11y tree test passes on it (ADR gate); keep the exact pin otherwise.
- R4 gpui-component restyling cost: its default theme is shadcn-like, not macOS. Mitigate by keeping the single `widgets.rs` facade, mapping our tokens onto its `Theme` colors in one place, and only forking a component when the restyle needs structural change (segmented control, numeric field). Budget a fork-vs-wrap decision per component in its task.
- R5 Golden-image flakiness (fonts, GPU, scale): fix scale to 2x, fixed fonts, perceptual tolerance, mask the viewport, run on CI macOS runner too and record baselines per runner OS version; keep goldens few (shell x2 themes x2 sizes, state gallery x2 themes).
- R6 No-permissions environment: the spike noted no Screen Recording permission; prefer in-process rendering/capture (GPUI/Metal readback or `cacheDisplayInRect`) so the tests do not need OS permission prompts.
- R7 Churn: lockstep pin; any bump is its own PR gated by selftest + a11y-tree + goldens.
- R8 Scope: numeric field and command palette are the biggest; keep settings to Appearance only and defer printer/units to Phase 6.

## 5. Open questions for the user (max 4)
1. Window look: translucent "frosted" sidebar like Finder/Notes, even if on some machines it falls back to a plain soft-gray panel? Recommended: yes, try real blur, fall back to a plain panel automatically.
2. Units for your printer work: show millimeters only for now (simple), with inches as a later setting? Recommended: millimeters only in Phase 2.
3. Default theme: follow the Mac's light/dark setting (with a switch in Settings)? Recommended: yes.
4. App name and icon: is "cadApp" a placeholder, and may I design a simple icon (rounded square, a clean cube in the accent color) for now? Recommended: yes, placeholder icon now, name changeable later.

## Suggested exit-check additions
Blind look >= 4.0 on goldens; zero unlabeled a11y nodes; contrast test green; cold start < 1 s; ui-designer sign-off checklist in the spec has no blockers.
