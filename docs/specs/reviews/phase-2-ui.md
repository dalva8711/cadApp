# Phase 2 UI sign-off (task 2.42, UI half)

- **Reviewer:** ui-designer. **Date:** 2026-12-22.
- **Reviewed:** `main` at `f070aa4` (changes requested), then re-checked at `86d8207` ("2.42: fix the design review's blockers and small findings").
- **Against:** `docs/specs/design-system.md` section 15.
- **Method:** code and diff in `crates/ui` and `crates/app`, a selection of the goldens in `docs/specs/screenshots/golden`, and `cargo test -p cad-ui -p cad-app` (523 passed, 0 failed, at `86d8207`). The reviewer did not launch the app.
- **Reported by the coordinator, not reproduced here:** fmt and clippy clean, 591 workspace tests pass, and SELFTEST passes on the bundled app, including the live theme, Reduce Transparency and accessibility-tree checks. Nobody has listened to VoiceOver.

## Verdict: APPROVE

Both blockers are fixed and no blocker remains. The approval accepts the deferrals below and leaves the unverified items unverified; it does not pass them.

**Separate exit check, not covered by this verdict:** the blind look score is **3.5 against a target of 4.0: not met** (`docs/specs/ui-spike/design-scoring.md` section 7.1). The user decides what follows. This approval does not change that.

## Checklist

Section 15 makes a failed item a blocker unless noted. Where an item still fails or has a gap below, the grade and the reason are stated.

| # | Item | Result | Evidence |
|---|---|---|---|
| 1 | Tokens only; both themes correct | **Pass** | `token_lint_finds_no_literals_in_shipping_code`, the `spec_sync_*` tests (`crates/ui/tests/tokens.rs`); shell, inspector, number_field and palette goldens in light and dark. The palette thumb uses `border.control` and `space.*` tokens. |
| 2 | Contrast pairs; new pairs added to the table first | **Fail (record only), should-fix S8** | `contrast_every_declared_pair_meets_wcag_in_both_themes` passes. The new thumb pair, `border.control` on `surface.overlay`, is not in section 2.5. Computed here it meets 3:1 (3.61 light, 3.18 dark), so nothing on screen is wrong. |
| 3 | All section 9 states; golden for each | **Fail (goldens only), deferred** | B1 fixed: `shell/timeline-toggle-focus-960x600-*`. Switch pressed added: `inspector/switch-*`. Still no golden for a focused read-only field, the toolbar, viewport and inspector rings, or the timeline toggle's hover and pressed. No state is known to be missing on screen. |
| 4 | 28 pt targets, 4 pt rhythm, alignment | **Pass** | `every_hit_rectangle_is_at_least_28_pt`; switch now in a 28 pt tall target (`switch.rs`); tree rows and the 16 pt wide chevron are written exceptions in section 4, which this review accepts. |
| 5 | Keyboard | **Pass** | `tab_order_is_toolbar_sidebar_viewport_inspector_timeline`, `escape_and_cmd_k_close_the_palette_and_restore_focus`, `focus_keys_do_not_leave_the_open_palette`. Unbuilt spec keys are deferred (S6). **Unverified:** that tabbing to a field below the fold scrolls the inspector to it. |
| 6a | Role, name and state in the accessibility tree | **Pass** | B2 fixed: `an_inert_field_says_so_and_offers_no_steps`, `every_row_has_an_accessible_name`, `accessibility_roles_names_and_states`. The real `NSAccessibility` walk is in the reported SELFTEST. |
| 6b | What VoiceOver actually says, units included | **Unverified** | Nobody has listened. The focused element is the inner text input, named "Width, read-only" with a bare number; the unit is on the surrounding spin button. |
| 7 | Motion 120 to 250 ms ease-out; Reduce Motion | **Pass, with recorded gaps** | `motion_is_within_the_spec_range_and_ordered`, `reduce_motion_makes_every_motion_token_instant`. Section 7 now says what is not built. |
| 8a | Opaque fallback looks finished | **Pass** | Shell goldens use the opaque twins, both themes. |
| 8b | Live switch with Reduce Transparency; blurred look | **Unverified by this review** | The coordinator reports the SELFTEST switch check passes. No blurred capture was reviewed. |
| 9 | Empty, error and loading states, plain copy | **Pass for empty and error; loading deferred** | `shell/empty-*`, `shell/error-*`, `toast/*`. The viewport error now says what to do, and the reason is logged (`viewport.rs:140`). Section 12 records that loading is due before the first slow operation (Phase 4). |
| 10 | Advanced options one click deeper | **Pass** | Phase 2 shows none. The disclosure must be built before the first advanced row. |
| 11 | Native feel: menus, cmd-comma, traffic lights | **Unverified** | cmd-comma passes (`settings_window.rs` tests); traffic lights are configured (`main.rs:100`). Menu bar, traffic lights and full screen were not observed by this review. |
| 12 | Cold start within the per-task budget (30 ms) | **Unverified** | No per-task figures. The last audit (`docs/perf-log.md`, 2026-12-22) has 218.8 ms against 115.5 ms, under both limits, and awaiting the user's acceptance. It predates `86d8207`. |

## Findings from the first pass

| Id | Finding | Status |
|---|---|---|
| B1 | Timeline toggle had no focus ring | **Fixed.** Inset ring in both themes, pressed wash added. |
| B2 | VoiceOver not told a field is read-only | **Fixed.** Description "Read-only" or "Dimmed", input named to match, no step actions. |
| S1 | Palette gave no scroll hint | **Fixed.** Thumb visible in `palette/results-*`. No golden partly scrolled; `the_scroll_thumb_follows_the_list` covers the positions, which is enough. |
| S2 | Segment labels nearly touch at 240 pt | **Deferred**, Phase 4. Accepted: the labels are fixtures. |
| S3 | Targets under 28 pt | **Fixed or excepted** (item 4). |
| S4 | No loading state; raw viewport error | Copy **fixed**. Loading **deferred**, accepted. |
| S5 | Motion differs from the spec | **Deferred**, Phase 3. Accepted: what is missing is instant, not wrong. |
| S6 | Unbuilt keys and controls, keyboard-focus tooltips | **Deferred.** Accepted, with one reservation below. |
| S7 | Missing goldens | Partly **fixed**; rest **deferred** (item 3). |
| N1 to N4 | Divider spacing, card glyph inset, card headline, clipped timeline chip | Open. This report is their record. |

## Open should-fix

**S8. Record the scroll thumb's contrast pair.** Add `border.control` on `surface.overlay`, minimum 3.0, to the table in section 2.5 and to `pairs()` in `crates/ui/tests/tokens.rs`.

## On the deferrals

I accept all of them for Phase 2. Three points to carry forward:

- **Keyboard-focus tooltips** are the one I would not let slide. A sighted keyboard user sees unlabelled icons on the toolbar. Do them early in Phase 3.
- **The viewport focus ring** has never been seen over the native view, and its deferred golden would not show that. Check it in a real window capture when Phase 3 touches the viewport.
- **The spec still reads as built** in places: 10.9 says tooltips show on keyboard focus, 10.5 says Return, Space, Delete and type-ahead arrive with task 2.28, and 10.2 lists undo/redo and "More". The deferral is only in `phase-2.md`. Add a short "not yet" note to each, and name a phase for the deferred goldens.
