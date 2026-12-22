# Phase 2 UI sign-off (task 2.42, UI half)

- **Reviewer:** ui-designer. **Date:** 2026-12-22. **Reviewed:** `main` at `f070aa4`.
- **Against:** `docs/specs/design-system.md` section 15.
- **Method:** code in `crates/ui` and `crates/app`, a selection of the goldens in `docs/specs/screenshots/golden` (both themes for the shell, palette and number field; one theme for most other components), `cargo test -p cad-ui` (359 passed) and `cargo test -p cad-app` (161 passed). The app was not launched, so no SELFTEST run, no VoiceOver listening, no blurred-window capture.

## Verdict: CHANGES REQUESTED

Two blockers (B1, B2), both small fixes. Items 4 and 9 also fail; section 15 makes a failed item a blocker unless noted, and I grade them should-fix (S3, S4) because the small targets are mostly sizes the spec itself sets and no Phase 2 operation is meant to be slow enough to need a loading state. The latest styling pass is otherwise approved in both themes.

**Separate exit check, not covered by this verdict:** the blind look score is **3.5 against a target of 4.0: not met** (`docs/specs/ui-spike/design-scoring.md` section 7.1). The user decides what follows. An APPROVE from this checklist would not change that.

## Checklist

| # | Item | Result | Evidence |
|---|---|---|---|
| 1 | Tokens only; both themes correct | **Pass** | `token_lint_finds_no_literals_in_shipping_code`, the `spec_sync_*` tests (`crates/ui/tests/tokens.rs`); shell, inspector, number_field and palette goldens in light and dark. The lint covers colour, font size, radius and duration forms; easing is a gap (S5). |
| 2 | Contrast pairs | **Pass** | `contrast_every_declared_pair_meets_wcag_in_both_themes`, `contrast_pair_table_is_in_sync_with_the_spec`. The styling pass adds no pair outside the table (danger and primary text on `surface.raised` are under `ALL_SURFACES`). |
| 3 | All section 9 states, focus and disabled included; golden for each | **Fail** | B1: the timeline toggle has no focus ring. No golden for: the timeline toggle (any state), switch pressed, a focused read-only number field, the toolbar, viewport and inspector region rings (S7). |
| 4 | 28 pt targets, 4 pt rhythm, alignment | **Fail** | Toolbar passes (`every_hit_rectangle_is_at_least_28_pt`), segments too (`crates/ui/tests/segmented.rs:679`). Under 28: switch 38x22 (`switch.rs:34-36`), tree rows 24 (`tree.rs:58`), disclosure chevron 16x16 (`tree.rs:66`, `429-430`). Findings S3, N1, N2. |
| 5 | Keyboard reachable, ordered, Escape and Return, no trap | **Pass** | `tab_order_is_toolbar_sidebar_viewport_inspector_timeline`, `tab_order_skips_collapsed_panels` (`crates/ui/tests/shell.rs`), `escape_and_cmd_k_close_the_palette_and_restore_focus`, `focus_keys_do_not_leave_the_open_palette` (`crates/app/src/commands/tests.rs`). Spec keys that are missing are in S6. **Unverified:** that tabbing to a field below the fold scrolls the inspector to it. |
| 6 | VoiceOver role, name, value and state; units; no unlabelled nodes | **Fail** | B2. Names pass headless (`every_row_has_an_accessible_name`, `accessibility_roles_names_and_states`). **Unverified:** the real `NSAccessibility` walk (SELFTEST, not run here) and how VoiceOver speaks a focused field, including its unit. |
| 7 | Motion 120 to 250 ms ease-out; Reduce Motion | **Pass, with findings** | `motion_is_within_the_spec_range_and_ordered`, `reduce_motion_makes_every_motion_token_instant`. What animates is in range and eases out. Animations the spec asks for and the app lacks are in S5. |
| 8a | Opaque fallback looks finished | **Pass** | Shell goldens use the opaque twins; sidebar and toolbar read as finished surfaces in both themes. |
| 8b | Live switch with Reduce Transparency; blurred look | **Unverified** | Code path `workspace.rs` `refresh_material`; SELFTEST check at `selftest.rs:618` was not re-run. No blurred capture was reviewed. |
| 9 | Empty, error and loading states, plain copy | **Fail** | Empty passes (`shell/empty-1440x900-*`, palette "No commands match", timeline). Error passes (`shell/error-1440x900-*`, `toast/*`, `inspector/error-*`). No loading state exists anywhere in `crates/ui` or `crates/app` (S4). |
| 10 | Advanced options one click deeper | **Pass** | Phase 2 shows no advanced options (`inspector/fixture-light.png`). The disclosure itself is not built (design-system.md 10.6, "Not yet"), so it must be before the first advanced row. |
| 11 | Native feel: menus, cmd-comma, traffic lights | **Unverified** | cmd-comma passes (`crates/app/src/settings_window.rs:365`); traffic lights are configured (`crates/app/src/main.rs:100`). The native menu bar, traffic lights and full screen were not observed, and no golden shows them. |
| 12 | Cold start within the per-task budget (30 ms) | **Unverified** | No per-task figures to check. The phase total is up: 218.8 ms against 115.5 ms, about 80 ms of it Phase 2 on a like-for-like rebuild (`docs/perf-log.md`, 2026-12-22). Under both limits (1 s, 231 ms local) but with 2 to 5 % margin, and already listed for the user to accept (`phase-2.md`, open decisions). |

## Latest styling pass

| Change | Judgment |
|---|---|
| Failure card | Approved. Clear in both themes, glyph plus words, aligned with the field edges, wraps cleanly; works without properties (`a_failed_feature_without_properties_still_says_why`). Nit N3. |
| Read-only numbers without a box | Visual approved: facts no longer look editable, and labels and units stay aligned. Still in the Tab order. The box was the only cue that was read-only, and nothing replaces it for VoiceOver (B2). |
| Row spacing | Approved. Facts read as a tight list, editable rows keep room for the hint (`rows_leave_room_for_the_hint`). Nit N1. |
| Toolbar divider after the sidebar toggle | Approved. 24 pt on each side, matching the divider before Export, in both themes. |
| Palette with 8 whole rows | No cut row, but yes, it now lacks a scroll hint (S1). |

## Blockers

**B1. The timeline toggle has no visible keyboard focus.**
- Where: `crates/ui/src/shell.rs:704-745` (`timeline-toggle`). It tracks `focus.timeline_header` but draws no ring; gpui-component's ring is off (`crates/ui/src/theme.rs:89`) and the region ring shows only when the region's own handle is focused. It is a Tab stop ("Button:Hide timeline"), and collapsing the timeline can move focus onto it (`crates/app/src/workspace.rs:974`).
- Fix: draw a ring when `ring_visible(&focus.timeline_header, "timeline-toggle", ..)` (inset, as `focus_ring`, because the strip touches the window edge), add the `control.pressed` wash it also lacks, and add a focus golden in both themes.

**B2. VoiceOver is not told that a number field is read-only.**
- Where: `crates/ui/src/number_field.rs:885-920`. A read-only field is still a `SpinButton` with `Increment` and `Decrement` actions and no description. The focused inner input gets `.readonly(true)` (`widgets.rs:300`), but gpui-base 0.13.0 `InputAccessibility` carries no read-only flag. Width, Depth and Height in the shipped inspector are affected. A disabled field has the same gap.
- Fix: for read-only or disabled fields, name the input and the frame "Width, read-only" (or "dimmed"), set the description to "Read-only" as `Switch` does (`switch.rs:236`), and do not register the two actions. Add an a11y-tree test.

## Should-fix

**S1. The palette gives no sign that it scrolls.** `crates/ui/src/palette.rs:583-588`; `palette/results-*.png` look like a complete list of 8 commands. The rows below, which include the modeling commands, are undiscoverable without trying. Fix: keep the 8 whole rows and draw a thin, always-visible scroll thumb in the list's right inset, sized from the `ScrollHandle` offset and maximum, only when the list overflows. Add a golden scrolled partway.

**S2. Segment labels nearly touch at the minimum inspector width.** `shell/typical-960x600-open-*.png`: "Symmetric" and "Two sides" read as one phrase. Fix: keep at least `space.2` between labels (ellipsis on the longer one, with a tooltip), or stack or use the menu when three labels do not fit.

**S3. Targets under 28 pt.** Fix: give the switch a 28 pt tall hit box around the 22 pt track; widen the chevron's hit area to the row height; record 24 pt tree rows as an exception in design-system.md section 4, which now contradicts 10.5 and 10.8.

**S4. No loading state.** No Phase 2 operation is meant to take over 300 ms, so no user should meet the gap now (not measured for slow machines). Fix: record the deferral in design-system.md section 12 and make the spinner and skeleton a task before the first slow operation (Phase 4). Related copy: "3D viewport unavailable: {why}" (`crates/app/src/viewport.rs:433`) shows a raw error string and is not in the copy table; say what happened and what to do, and log `why`.

**S5. Motion does not match the spec.** No bezier solver exists: `ease_out` is a cubic copied into `segmented.rs:611`, `switch.rs:278`, `palette.rs:708`, `toast.rs:511`, `number_field.rs:1052` (and inline in `popover.rs:64`), so `EASE_OUT` and `EASE_IN_OUT` in `tokens.rs:387-389` are unused. Panel collapse is instant (`motion.slow` unused), and the hover fade and chevron rotation are still owed. Fix: one shared easing in `motion.rs`; build the missing three or amend section 7.

**S6. Spec keys and controls that are not built.** Sidebar Return, Space, Delete and type-ahead (10.5 says they arrive with 2.28; `tree.rs:146-161` handles only Shift-F10 and navigation); tooltips on keyboard focus (10.9; GPUI's `.tooltip` is hover only, so keyboard users see unlabelled toolbar icons); toolbar undo/redo and the "More" menu (10.2). Fix: build the focus tooltip; move the rest to the phase that brings the document and say so in the spec.

**S7. Missing goldens** (item 3): switch pressed, focused read-only field, remaining region rings. The timeline toggle's is part of B1.

## Nits

- **N1.** Around the inspector's section divider there is visibly more space above (about 25 pt) than below (12 pt). Drop the last row's reserve before a divider only if the hint still has room. `inspector.rs` section `.when(i > 0, ..)`.
- **N2.** The failure card's glyph sits about 4 pt right of the label column. Acceptable for a card; `space.2` leading padding would line it up.
- **N3.** The card gives the reason but not the outcome or next step. Consider a `body.emphasis` first line, "Couldn't build Fillet 1".
- **N4.** At 960 pt the scrolled timeline cuts its first chip at the edge with no fade (`shell/typical-960x600-open-*.png`).

## To get APPROVE

Fix B1 and B2 with their tests and goldens, then re-check items 3 and 6. Items 4 and 9 can close with S3 and S4 recorded or fixed. Items 8b, 11 and 12 need a live run or the user's decision; they stay unverified here.
