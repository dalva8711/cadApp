# 0007: UI layer structure (the `cad-ui` crate)

- **Status:** Accepted (2026-12-14)
- **Date:** 2026-12-14
- **Phase:** 2 (task 2.2)
- **Amends:** [ADR 0001](0001-workspace-layout.md) (crate table, dependency diagram, placement rows) and [ADR 0002](0002-ui-framework.md) (the wrapper module is now `cad_ui::widgets`)
- **Inputs:** [phase-2-arch-input.md](../phase-plans/phase-2-arch-input.md) §1 and §2.4, [phase-2.md](../phase-plans/phase-2.md), [reviews/phase-1.md](../specs/reviews/phase-1.md) (N4, N7)

## Context
Phase 2 builds the design system and about ten reusable components (toolbar, sidebar tree, inspector rows, segmented control, `NumberField`, popover, toasts, palette, timeline strip, settings page). Phase 8 adds a chat panel. Today all UI code sits in `cad-app` under `src/ui/`, next to the window glue, the viewport host and the kernel.

Three problems follow from that:
- **Slow, heavy UI tests.** `cad-app` links `cad-kernel` and so OCCT (about 22 MB). Every component golden or accessibility test would build and link OCCT.
- **The ADR 0002 seam leaks.** "Screens never import `gpui_component`" is a convention inside one crate. The Phase 1 review (N4) found it bypassed twice. A gpui-component upgrade, which ADR 0002 expects to be frequent, would then touch every screen.
- **Coupling to the document.** If components read `cad-doc` types directly, every Phase 5 change to the document model would ripple into the UI goldens, and the panels couldn't be built before the document exists.

Constraints: crate layering is fixed by ADR 0001 (no upward edges); GPUI types must not reach `cad-render`, `cad-doc`, `cad-kernel`, `cad-sketch` or `cad-ai`; and no new third-party crate should be needed.

## Options considered
1. **Keep a `ui/` module tree inside `cad-app`.** No new crate. But tests still link OCCT, the seam stays a convention, and `cad-app` keeps growing as the one crate that relinks on every edit.
2. **A `cad-ui` library crate under `cad-app` (chosen).** Tests link only the GPUI stack. The seam is enforced by a dependency rule that CI can check with `cargo tree -i`. Cost: one more crate (about 2 s of clean-build overhead) and a little public-API discipline.
3. **Two crates: a GPUI-free `cad-tokens` plus `cad-ui`.** Would let `cad-render` read tokens directly. Rejected for now: `cad-app` can convert tokens into `cad_render::Theme` without a `render → ui` edge, so the extra crate buys nothing yet. Revisit if a lower crate ever needs tokens.

## Decision
**Add `cad-ui` (`crates/ui`, lib). It owns the design system, the theme mapping, the only import of gpui-component, and every reusable component. It depends on no `cad-*` crate. `cad-app` keeps composition, platform glue, state and wiring.**

### What lives where
| `cad-ui` (new) | `cad-app` (stays) |
|---|---|
| `tokens`: pure data (colors, type steps, spacing, radii, motion, materials) for both appearances. No GPUI type in the token definitions, so they can be converted to any consumer type | `main`, window creation, menus (`set_menus`), the settings window, `Root` setup |
| `theme`: maps tokens onto GPUI styles and gpui-component's `Theme` in one place; `is_dark(appearance)` | the command registry contents, handlers and keymap (ADR 0008) |
| `widgets`: the ADR 0002 wrapper seam. **The only module in the workspace that imports `gpui_component`, `gpui_base` or `gpui_kit_assets`.** It re-exports what screens need (for example `Root`) | `AppState`, the `Selection` entity, settings persistence (ADR 0009) |
| components: toolbar, sidebar tree, inspector rows, segmented control, `NumberField`, popover, menu, toast, command palette view, timeline strip, settings page | the viewport host (`NativeView`, `CAMetalLayer`), SELFTEST, perf probes |
| view-model and event types the components render and emit (below) | fixtures (Phase 2) and the `cad-doc` → view-model adapters (Phase 5+) |
| the asset source (Lucide from gpui-kit-assets plus our own SVG glyphs) | the `cad_ui::tokens` → `cad_render::Theme` conversion (fixes N7) |
| component goldens, accessibility-tree and token tests (ADR 0010) | platform queries (Reduce transparency, Reduce motion, appearance), passed into `cad-ui` as plain values |

`cad-ui` has no `objc2*` dependency. Anything that asks AppKit a question lives in `cad-app` and is handed to `cad-ui` as a value (for example `Material::Translucent | Opaque`, `reduce_motion: bool`).

### Dependency rules
```
app → {ui, render, ai, doc}
```
- `cad-ui` depends on **no `cad-*` crate**. It's a sibling of `cad-render`, not above or below it.
- No other crate may depend on `cad-ui`, except `cad-app`.
- `cad-app` may depend on `gpui` and `gpui_platform` (window, menus, actions, `NativeView`), but **never on `gpui-component`, `gpui-base` or `gpui-kit-assets`**. Those are `cad-ui` only.
- `cad-ui` takes `gpui` as a normal dependency. `cad-ui` and `cad-app` may both take `gpui` (and `gpui_platform` where needed) with the `test-support` feature as **dev-dependencies only** (ADR 0010); `cad-app` needs them for its accessibility-tree and command-registry tests.

### The view-model and event boundary
Components never see `cad-doc` types. They render plain view models and emit plain events. `cad-app` builds the models and turns events into actions.

- `TreeModel { rows: Vec<TreeRow { key, depth, label, icon, state, expanded }> }`, with `state: Ok | Suppressed | Error(String) | AiMade`
- `InspectorModel { sections: Vec<Section { title, rows: Vec<PropRow { key, label, value, read_only }> }> }`, with `value: PropValue::Length(f64 /* mm */) | Angle(f64 /* deg */) | Bool | Choice | Text`
- `TimelineModel { steps, cursor }`
- Events: `TreeEvent::{Select, Toggle, Rename, Reorder}`, `InspectorEvent::Commit { key, value }`, `TimelineEvent::{Seek, Reorder, Suppress}`

Rules:
- **Keys are opaque.** Row keys are a `cad-ui` newtype over a string or integer that `cad-app` assigns. In Phase 5 the adapters map them to `cad-doc` references; `cad-ui` never interprets them.
- **Lengths are millimeters, always.** `PropValue::Length` holds mm. The display unit is a formatting concern (millimeters only, per the user's answer to question 3).
- **The look-ahead variants ship now:** `AiMade` and `Error` row states, and `PropValue::Length`. Phases 5, 6 and 8 need them, and adding a variant later would churn the goldens.
- **Phase 5 binding** lives in `cad-app/src/bind/{tree,inspector,timeline}.rs` as pure functions: `project(&Document, &Selection) -> Model` and `on_event(Event) -> Option<Operation>` (ADR 0008). They're unit-testable without GPUI. No component changes.
- The Phase 6 specs panel is an inspector section built from the same `PropRow` type. The Phase 8 chat panel is a set of new components in `cad-ui` with its own view model.

### Placement rows (ADR 0001 amended)
| Third-party crate | Allowed in | Change |
|---|---|---|
| `gpui` (`gpui-pre =0.3.16`) | `cad-ui`, `cad-app` | was `cad-app` only |
| `gpui_platform` (`gpui-pre-platform =0.3.16`) | `cad-app`; with `test-support` (and `gpui` with `test-support`) as dev-dependencies of `cad-ui` and `cad-app` only | was `cad-app` only |
| `gpui-component`, `gpui-base`, `gpui-kit-assets` (`=0.13.0`) | **`cad-ui` only** | was `cad-app` only |
| `serde` (with `derive`), `serde_json` | add `cad-app` (settings, ADR 0009) | was `cad-doc` and `cad-ai` (Phase 7). Both are already in `Cargo.lock` through GPUI, so not a new crate, but they aren't in `[workspace.dependencies]` yet: task 2.33 adds them there |
| `objc2-foundation` (`0.3.2`) | `cad-app` only (macOS target table) | new row. It's already linked through gpui-base and `objc2-app-kit`, so no new crate. Used for the Application Support path (ADR 0009) |
| `thiserror` | any crate | was "any library crate". `cad-app` may use it for module-level typed errors that tests match on (for example `SettingsError`); `anyhow` stays `cad-app` only |
| `image` (`0.25`, `default-features = false`, `png`) | dev-dependency of `cad-ui` only | new row. Already in `Cargo.lock` through `gpui-pre` (0.25.10), so no new crate. Golden PNG I/O (ADR 0010) |

The `cargo tree --invert` CI checks gain one: `cargo tree -i gpui-component` lists only `cad-ui` (task 2.38).

### Migration (task 2.12)
Create `crates/ui`, move `crates/app/src/ui/{theme,widgets}.rs` into it, replace every `gpui_component` path in `cad-app` with a `cad_ui::widgets` re-export, and drop `gpui-component`, `gpui-base` and `gpui-kit-assets` from `crates/app/Cargo.toml`.

As built (task 2.12): `cad_ui::{tokens, theme, widgets}`, with `cad_ui::Root` and `cad_ui::is_dark` re-exported at the crate root. `theme` reaches gpui-component's `Theme`, `ThemeMode` and `ActiveTheme` through a crate-private `widgets::component` re-export, so `widgets` stays the only module that names `gpui_component`. `Tokens` still holds `gpui::Hsla` values until task 2.13 makes `tokens` pure data. The `cad_render::Theme` selection (`viewport_theme`, `viewport_background`) moved from the old `ui/theme.rs` into `cad-app`'s `viewport.rs`, because `cad-ui` may not depend on `cad-render`. ADR 0001 needed no further change.

### As built (task 2.16)
- The view models live in `cad_ui::model` (`tree`, `inspector`, `timeline`, `toast`), with no GPUI type in them. `RowKey` is an `Arc<str>` newtype; `RowState` and `ItemIcon` are shared by tree rows and timeline steps. `TreeRow` also carries `selected` (projected from the `Selection`, which is why the Phase 5 adapters take `&Selection`) and `expanded: Option<bool>` (`None` for a leaf). `TreeRow::accessibility_label` builds the `"Bodies, collapsed, level 2"` fallback label from a11y-gaps.md. `PropValue::Choice` is `{ options, selected }`. `TimelineModel::cursor` counts applied steps (`0..=steps.len()`).
- **Fixtures moved to `cad-ui`** (`cad_ui::model::fixtures::Fixture::{Empty, Typical, Error}`), amending the "fixtures (Phase 2)" row of the table above: `cad-ui`'s own golden tests need them and may not depend on `cad-app`. `cad-app` uses the same builders for the Phase 2 shell. The Phase 5 `cad-doc` adapters stay in `cad-app`.
- `cad-app` has `selection.rs` (pure `SelectionSet` plus the `Selection` entity, which emits one `SelectionChanged` per call that changes the items and a separate `HoverChanged`) and `app_state.rs` (`AppState` with a `SettingsHandle` placeholder until task 2.33, `ActiveTool`, `PanelLayout`, the `Selection` entity, a `DocPlaceholder`, and a bounded `ToastQueue` behind `AppState::notify`).

### As built (task 2.24)
- `cad_ui::model::number` holds the GPUI-free `NumberField` model: `parse_number`, `format_number`, `format_with_unit`, `accessible_value` ("40 millimeters"), `NumberKind::{Length, Angle}`, and `NumberFieldModel` with the edit lifecycle (`begin_edit`, `set_text`, `commit` on Return, `commit_or_revert` on blur, `revert` on Escape), arrow steps (`step_by`) and scrubbing (`begin_scrub`, `scrub_by`, `end_scrub`, `cancel_scrub`). A change comes out as a `NumberCommit { value, previous, clamp }`, which the 2.25 view turns into one `InspectorEvent::Commit`; out-of-range input is clamped and carries a `ClampHint` for the warning hint. Errors are the typed `NumberParseError`.
- A decimal comma is accepted (`12,5` = 12.5); thousands separators, exponents, `inf`/`nan` and expressions are not. Input over 128 bytes is rejected before scanning. `proptest` is a dev-dependency of `cad-ui` (already allowed for any crate by ADR 0001).
- Review fixes: magnitudes over 1,000,000 mm or 3600 degrees are rejected (`TooLarge`), and a field without limits is bounded by them (`NumberKind::sanity_limits`). A stored value outside the limits is never clamped by a scrub or step away from the range; a move back lands on the near bound. Blur returns `CommitOutcome::{Committed, Unchanged, Reverted(error)}` so the view can flash `message_for(error)`. `º` (U+00BA) is a degree alias, and `-0` parses as `0`.
- Follow-up: once there is a locale setting, read the decimal separator from the macOS locale (`NSLocale`, in `cad-app`, passed in as a value) and format with it, instead of always accepting both and always showing `.`.
- For 2.26: the spec's **mixed** state (several selected items with different values) is not in this model. The inspector should show an empty field with a "Mixed" placeholder and build a `NumberFieldModel` only once the user types or scrubs, or 2.26 adds a `mixed` flag here.

### As built (task 2.25)
- **Fork versus wrap: wrap.** `cad_ui::number_field::NumberField` is our own GPUI view over `NumberFieldModel`. Only the text engine is `gpui-component`'s single-line `InputState` (caret, selection, IME, undo, copy and paste), used bare through two new seam functions in `widgets`: `new_input_state` and `text_core` (no frame, border, fill, padding or ring). The frame, label, unit, scrub gesture, error state and accessibility node are ours, drawn from tokens. Why not fork the stock `NumberInput`: it has no label on its inner field, no unit and no scrub, and a fork would copy its stepper chrome to change none of the editing behavior we rely on; wrapping stays upgradeable with the pins. `widgets` also gained `actions` (the engine's `MoveUp`, `MoveDown`, `SelectUp`, `SelectDown`, `Escape`, taken in the capture phase for stepping and revert), `live_region` (the message under the field) and re-exports `InputState` and `InputEvent`.
- API: `NumberField::new(id, label, model, colors, window, cx)` is an entity that emits `NumberFieldEvent::{Preview(f64), Commit(NumberCommit)}`; `NumberFieldEvent::to_inspector(key, kind)` builds the `InspectorEvent`. **`InspectorEvent::Preview { key, value }` was added** (non-committing, sent for each live value of a scrub; a cancelled scrub or one that ends where it began sends a `Preview` with the stored value so a previewing consumer can restore; consumers that do not preview ignore it). Commit rules: Return, blur, an arrow step, the end of a scrub; exactly one `Commit` per user action.
- Keys: Tab selects all and a click places the caret (macOS behavior); Escape reverts and, when there is nothing to revert, is passed on (a surrounding popover still closes); Up and Down step with Shift 0.1x and Option 10x (the engine binds plain and Shift arrows to actions, so they are taken in the capture phase, and Option arrows through `on_key_down`). Blur on invalid text reverts and shows the reason for 3 s (`HINT_HOLD`, `status.warning`); Return on invalid text keeps the text and shows the invalid state (`status.danger` outline and message). Messages are live regions: a transient hint floats under the field (no layout shift), the invalid message stays in flow. The engine's `AddCursorAbove` and `AddCursorBelow` (Cmd-Option arrows on macOS) are captured and swallowed so they do nothing; Shift-Option arrows reach `on_key_down` as a 1x step.
- Accessibility: one `SpinButton` named by the label with `aria_value("40 millimeters")`, numeric value, min, max and step from `effective_limits()`, and Increment and Decrement actions (wired, not drivable in the headless harness: SELFTEST owes the native check); the inner text field carries the same name.
- **Scrub cursor.** GPUI 0.3.16 has no public way to hide the pointer (`hide_cursor_until_mouse_moves` is on the private platform trait and un-hides on any mouse move; there is no pointer lock). `cad-ui` therefore offers a `PointerVisibility` hook (`number_field::install_pointer_visibility`) and `cad-app` installs `native::set_pointer_hidden` (`NSCursor` hide and unhide, never nested, restored when a scrub ends, is cancelled or the field is dropped). Without the hook, and under test, the pointer shows the left-right resize cursor during the drag. The drag is measured from window pointer positions, so it stops at the screen edge (Option gives 10x).
- Tabular figures: `theme::TNUM` (`LazyLock<FontFeatures>`) and `TypeStyle::tabular()`.
- The view takes its `Colors` as a value like the other components; the owner calls `set_colors` on a theme change.

### As built (task 2.26)
- `cad_ui::inspector::InspectorPanel` (an entity) renders an `InspectorModel` and emits `InspectorEvent`; `Switch` and `SegmentedControl::fill` were added. **`InspectorEvent::PreviewEnd { key }` was added** and replaces the "restoring `Preview` with the stored value" of 2.25: a preview now ends explicitly (a `Commit` also ends it), never by comparing floats. `NumberFieldEvent::PreviewEnd` is its source; a scrub that returns to its start sends it too.
- A consumer shows previews in the viewport only and keeps the stored values in the model it passes to the panel. `InspectorPanel::set_model` settles a field it is about to drop or rebuild (`NumberField::settle`: typed valid text becomes one `Commit`, a scrub is cancelled) because GPUI delivers blur after the frame; it sends `PreviewEnd` for a row with a pending preview. A rebuild that changes the kind commits nothing.
- `cad-app`'s `InspectorState` validates commits (kind, finiteness, limits, options, read-only) and `set_preview` checks the kind.

## Consequences
**Easier:**
- Component tests build and link without OCCT, so they're fast and runnable on any Mac.
- A gpui-component upgrade touches one crate. The seam is checked by CI, not by memory.
- Panels can be built and golden-tested now, from fixtures, and bound to the document in Phase 5 without component changes.
- The Phase 8 chat panel has a home.

**Harder:**
- One more crate, and `cad-ui`'s public API has to stay small and documented (`missing_docs` is on).
- Some things now need a hop through `cad-app` (platform queries, the viewport theme), because `cad-ui` has no AppKit and no `cad-render`.
- `cad-app` still relinks OCCT on every UI edit (18.6 s incremental in Phase 1). Re-measured in task 2.41.

**Committed to:** `cad-ui` depends on no `cad-*` crate; only `cad-ui` imports gpui-component; components take view models and emit events; lengths are mm in view models.

## Revisit if
- A crate below `cad-app` needs design tokens (split a GPUI-free `cad-tokens` crate out of `cad-ui`).
- `cad-ui` needs a `cad-*` type. That's a sign the type belongs in a view model, or that a small shared crate is needed; amend ADR 0001 first.
- Incremental builds of `cad-app` after a UI edit exceed 30 s (consider moving more of the shell into `cad-ui`, or splitting the kernel link behind a dynamic boundary in dev builds).
