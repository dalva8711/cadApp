# Phase 2: architecture input (rust-architect)

- **Status:** Advisory input to the planner. This is not the phase plan, and it is not approved.
- **Date:** 2026-12-14
- **Read:** PLAN.md (Phases 2–10), ADR 0001, ADR 0002 (and 0005 for IDs), PROGRESS.md (Phase 1 summary), specs/reviews/phase-1.md, root `Cargo.toml`, `crates/app/src`.
- **Verified against the pinned sources** (`~/.cargo/registry`, gpui-pre 0.3.16 and gpui-component 0.13.0), not from memory:
  - `App::set_menus`, `MenuItem` + `OsAction` (Cut, Copy, Paste, SelectAll, Undo, Redo), and `set_dock_menu`
  - `actions!`, `Window::on_action`, `bindings_for_action`, and `dispatch_action`
  - `PinchEvent` (from macOS Magnify)
  - `Window::debug_a11y_tree_json()`
  - `VisualTestAppContext::capture_screenshot` → `Window::render_to_image()`. It renders to a Metal texture and needs no Screen Recording permission. It is behind the `test-support` feature.
  - `simulate_keystrokes` and `simulate_click`
  - gpui-component `command`, `setting`, `native_menu`, `tree`, `notification`, `dock`, and `resizable`
  - Window blur is a single `NSVisualEffectView` with material `UnderWindowBackground`
- `cargo search` (2026-12-14): gpui-pre is still 0.3.16. gpui-component 1.0.0 still pins `gpui =0.3.0` (the line without AccessKit). Nothing changed since ADR 0002.

## 1. Where the UI layer lives: add a `cad-ui` crate

**Recommendation:** create `crates/ui` (`cad-ui`, lib). It holds the design system and the reusable components. `cad-app` keeps the composition and the platform glue.

| `cad-ui` (new) | `cad-app` (stays) |
|---|---|
| `tokens` (pure data: colors, type, spacing, radii, motion; no GPUI types in the definitions) | `main`, window setup, menus (`set_menus`), the settings window |
| `theme` (maps tokens to GPUI and gpui-component `Theme::change`) | command registry contents and handlers, keymap |
| `widgets` (the ADR 0002 wrapper seam; the **only** module that imports `gpui_component`) | `AppState`, selection entity, settings persistence |
| components: toolbar, sidebar tree, inspector rows, segmented control, `NumberField` (units, scrub), popover, toast, palette view, timeline strip | viewport host (`NativeView`, `CAMetalLayer`), SELFTEST, perf |
| view-model structs the components render (see §2.4) | adapters: `cad-doc` → view models (Phase 5+) |
| golden-image and a11y-tree tests for components | |

**Why a crate and not `app/src/ui/`:**
- **Tests without OCCT.** `cad-app` links `cad-kernel` (OCCT, about 22 MB). Component golden and a11y tests in `cad-ui` link only the GPUI stack, so they build and link much faster and are runnable on any Mac.
- **Enforced seam.** ADR 0002's "screens never import `gpui_component`" was already bypassed twice (phase-1 review N4). As a crate, `cad-ui` re-exports what screens need. A CI `cargo tree -i gpui-component` check, like the existing cadrum check, keeps `cad-app` from depending on it directly. That makes the upgrade blast radius one crate.
- **Phase 8.** The chat panel is a set of new components. They belong next to the others, not in the shell.

**Layering.** `cad-ui` depends on **no `cad-*` crate**. It is a sibling of `cad-render` under `cad-app`:

```
app → {ui, render, ai, doc}
```

Everything else is unchanged.
- Tokens feed the viewport colors through `cad-app`: `cad-app` converts `ui::tokens` to `cad_render::Theme`. That fixes N7 without a `ui → render` edge.
- `cad-ui` must never depend on `cad-doc`. Its components take view models and emit events.

**ADR work.**
- Amend ADR 0001: add a crate row, add the `app → ui` edge, and change the `gpui*` placement rows from "`cad-app` only" to "`cad-ui`; `cad-app` only `gpui` + `gpui_platform`". gpui-component, gpui-base and gpui-kit-assets go to `cad-ui` only.
- Amend ADR 0002 so that `ui::widgets` reads `cad_ui::widgets`.
- This crate split is part of new ADR 0007 (§5).

**Cost:** one more crate (about 2 s of extra clean-build overhead). `cad-app` still relinks on every UI edit, which is acceptable at 18.6 s incremental. Re-measure in the perf pass.

## 2. App-state architecture to set up now

### 2.1 Command registry (one source for menus, shortcuts, ⌘K, and the AI)
- **`CommandId`:** a stable, namespaced string, for example `view.zoom_to_fit`, `app.toggle_theme`, `sketch.new`, `feature.extrude`. **Treat IDs as public API:** saved keymaps, analytics-free telemetry later, and AI tool mapping all depend on them. Never rename an ID. Deprecate it with an alias instead.
- **`CommandSpec` (static table in `cad-app`):**
  - `id`
  - `title`
  - `category` (menu placement)
  - `keywords` (palette search)
  - `default_binding` and a key `context`
  - `icon` (a `Glyph`)
  - `availability: fn(&AppState) -> Availability { Enabled | Disabled(reason) | Hidden }`
  - `kind: Ui | Doc`
- **Dispatch through GPUI actions.** Each command is a GPUI action (`actions!`), so native menus, keybindings and `bindings_for_action` work unchanged. The registry is the single table those are generated from:
  - `set_menus` is built from the registry's categories
  - the `KeyBinding`s from `default_binding`
  - the palette lists registry entries with live availability and the bound shortcut
- **Two kinds of command:**
  - `Ui` commands (theme, panels, palette, camera views) run in `cad-app`.
  - `Doc` commands produce a typed, serializable `cad_doc::Operation`, applied through **one** `Document::apply(op) -> Result<Change, DocError>` path that owns validation and undo. That path is Phase 5's, so in Phase 2 Doc commands are registered as disabled with "Available in a later version".
- **The AI (Phase 8)** calls the **same `cad_doc::Operation`s** through `cad-ai`'s tool schemas. It does **not** dispatch GPUI actions. That keeps `cad-ai` free of UI and keeps one validation path for user and AI input.
  - A small allowlist of `Ui` commands the agent may trigger (for example `view.set_standard_view` for self-check snapshots) is exposed by `cad-app` through a narrow trait. Phase 8 decides that allowlist.
- **Invariant tests (pure `cargo test`):**
  - IDs are unique and match `^[a-z]+(\.[a-z0-9_]+)+$` (widened in the ADR 0008 review so `export.3mf` is valid)
  - no two commands share a binding in the same context
  - every menu item and palette entry resolves to a registered ID
  - every command has a non-empty title (the accessibility name)

### 2.2 Selection model
- **Live state:** a GPUI `Entity<Selection>` in `cad-app` with `items: Vec<SelKey>` (ordered, with the primary item last), plus a separate `hover: Option<SelKey>`. Components observe it. Tree, viewport and inspector all read and write it only through methods (`set`, `toggle`, `clear`) that emit one `SelectionChanged` event.
- **Phase 2:** `SelKey` is an opaque app-side newtype over fixture row IDs.
- **Final shape:** the persistent reference type (`EntityRef`: feature, body, `FaceRef`, edge as a face pair; ADR 0005) belongs in **`cad-doc`**, because AI tools (`get_selection`) and undo ("restore selection") need it without the UI. Introduce it in Phase 3 (picking) or Phase 5 (provenance), not in Phase 2. Inventing doc IDs before provenance exists would be rework.
- Hover never goes through undo. Selection changes are not undo steps, but each undo step records the selection to restore.

### 2.3 Settings persistence
- **What:** a typed `Settings` struct:
  - `schema_version`
  - `theme: System | Light | Dark`
  - `accent` (see Q1)
  - units display (see Q2)
  - panel visibility and sizes
  - window frame
  - an `extra` map, to keep unknown keys (the same rule as ADR 0005)
- **Where:** `~/Library/Application Support/<bundle-id>/settings.json`.
  - Writes are atomic: write a temp file, `fsync`, then rename. They are debounced at about 500 ms.
  - If the file is corrupt, the app loads defaults, renames the bad file to `settings.json.bad`, and shows a toast. It never panics.
  - Chosen over `NSUserDefaults`: it is inspectable, diffable in tests (a temp dir via `CADAPP_CONFIG_DIR`), portable to the later Windows and Linux ports, and settable by a future AI tool through the same typed struct.
- **Secrets never go here.** The Phase 8 API key goes in the Keychain under service `<bundle-id>.claude-api`. Reserve that name now.
- **Dependencies:** this needs `serde` and `serde_json` in `cad-app`. That means an ADR 0001 placement-row change, because they are currently `cad-doc` and `cad-ai` only. For the directory, use `objc2-foundation`'s `NSFileManager URLsForDirectory` (already transitively present) or `dirs` (already in the lockfile through `dirs-sys`). Prefer `objc2-foundation`, since it adds no new crate.
- **The bundle ID must be fixed now** (see §5): the settings path, the Keychain service, the UTI for `.cad` (Phase 7), and Quick Look all hang off it. Use a neutral ID that doesn't depend on the final product name.

### 2.4 Binding the shell panels to `cad-doc` later without coupling now
- `cad-ui` components render **plain view models** and emit **plain events**:
  - `TreeModel { rows: Vec<TreeRow { key, depth, label, icon, state: Ok | Suppressed | Error(msg) | AiMade, expanded }> }`
  - `InspectorModel { sections: Vec<Section { title, rows: Vec<PropRow { key, label, value: PropValue::Length(mm) | Angle | Bool | Choice | Text, read_only }> }> }`
  - `TimelineModel { steps, cursor }`
  - Events: `TreeEvent::{Select, Toggle, Rename, Reorder}`, `InspectorEvent::Commit { key, value }`, `TimelineEvent::{Seek, Reorder, Suppress}`
- **Phase 2:** `cad-app` feeds them from fixture builders, which also drive the golden images.
- **Phase 5:** add `cad-app/src/bind/{tree,inspector,timeline}.rs`: pure `fn project(&Document, &Selection) -> Model` plus `fn on_event(Event) -> Option<Operation>`. These are unit-testable without GPUI. No component changes.
- Include `AiMade` and `Error` row states and `PropValue::Length` in mm (the display unit is a format concern) **now**. Phases 5, 6 and 8 need them, and adding a variant later ripples through goldens.
- **The Phase 6 specs panel** is an inspector section. Its rows come from the same `PropRow` type.

### 2.5 `AppState`
- **One `Entity<AppState>` per window:**
  - settings (an `Rc` of the loaded settings)
  - active tool
  - panel layout
  - the `Selection` entity
  - `doc: Option<Entity<DocSession>>` (a placeholder now)
- **The palette's availability predicates** take `&AppState`.
- **Toasts** are an app-level queue (`AppState::notify(Toast)`), so later phases (rebuild errors, AI cost) post through one API.

## 3. Testing without manual checks

| Layer | Where | What it asserts | Runs in |
|---|---|---|---|
| Token tests | `cad-ui` unit | WCAG contrast of every text-on-surface pair in both themes (≥ 4.5:1, or 3:1 for large text, per ADR 0002); every token is defined in both themes; spacing is on the 4 pt grid | every CI run |
| Registry invariants | `cad-app` unit | §2.1 list | every CI run |
| Component goldens | `cad-ui` integration tests, `VisualTestAppContext` + `capture_screenshot` (`render_to_image`), with `gpui`'s `test-support` enabled **as a dev-dependency feature only** | toolbar, tree, inspector, number field (idle, focused, scrubbing, error), palette, toast, settings page; both themes; text crops at 11, 13 and 17 pt (ADR 0002) | macOS CI |
| A11y tree, logical | `cad-ui` and `cad-app` tests via `Window::debug_a11y_tree_json()` | ADR 0002's list: names, roles (toolbar, tree, tree items with level and expanded state), unit-bearing values ("40 millimeters"); Tab order via `simulate_keystrokes("tab")` | macOS CI |
| A11y tree, real `NSAccessibility` | SELFTEST step | walks `accessibilityChildren` from the content view, the tree VoiceOver sees, with no AX permission | macOS CI |
| SELFTEST (shell) | `SELFTEST=1 cargo run -p cad-app --release`, as a new CI step with a timeout (closes N6) | the existing viewport checks, plus: ⌘K opens the palette; a palette command runs; every menu item's action resolves (`NSMenu` walk, `performActionForItemAtIndex:` on a safe subset); a theme override persists across relaunch (temp `CADAPP_CONFIG_DIR`); the settings window opens with ⌘, | macOS CI |
| Viewport pixels | the existing `cad-render` offscreen tests | unchanged; add tokens → `Theme` conversion | every CI run |
| Cold start | `FIRST_PRESENT_MS`, redefined as **the first frame where the shell and the first viewport frame are both presented** | CI: median of 3 runs **< 1000 ms** (a hard fail; CI is noisy). Locally, `perf-baseline.sh`: fail at more than 2× the baseline (about 230 ms), and log every run to `perf-log.md` | macOS CI and the phase-end audit |

**Caveats to plan for:**
- **`render_to_image` captures GPUI's scene only, not the `NativeView` `CAMetalLayer`.** Whole-window goldens show the viewport as its background color. That is fine, because the viewport has its own offscreen goldens. A true composite capture (`CGWindowListCreateImage` / ScreenCaptureKit) needs Screen Recording permission, so it stays out of CI. Use it only for ui-designer review screenshots.
- **Golden stability:**
  - Fonts and AA differ across macOS versions. Pin the CI runner image (for example `macos-15`, not `macos-latest`) and treat **CI-generated goldens as canonical**. `UPDATE_GOLDENS=1` writes them, and CI uploads diffs as artifacts.
  - Compare with a tolerance: per-channel delta ≤ 2, and ≤ 0.1 % of pixels differing.
  - Locally, run the same comparison but report mismatches as warnings when the OS version differs from the one the goldens were made on.
- **A missing GPU must fail, not skip, in CI.** Today GPU tests skip without an adapter. Add `REQUIRE_GPU=1` in CI so a runner with no Metal device turns red instead of silently passing.
- **Determinism:** goldens use `VisualTestAppContext`'s controllable clock (`advance_clock`) with motion settled, the fixed fixture data, and a fixed window size and scale.
- **Build time:** `test-support` pulls extra code into test builds only. With resolver 3, dev-dependency features don't reach the release binary. Verify that with `cargo tree -e features -p cad-app` in the release profile.

## 4. Dependency risks and upgrade policy

- **Policy (ADR 0002):**
  - Move all five GPUI-stack crates together, at most once per phase.
  - Each upgrade is gated on SELFTEST, the a11y-tree test, and the text crops.
  - **Phase 2 needs no upgrade:** upstream is unchanged since the ADR (gpui-pre 0.3.16 is the latest, and gpui-component 1.0.0 is still on `gpui =0.3.0` without AccessKit).
  - Recommend **no upgrade during Phase 2**. Re-check once at phase end, as a task.

| Phase 2 item | Supported at the pins? | Risk and fallback |
|---|---|---|
| Native menu bar, standard Edit items, ⌘, | Yes: `set_menus`, `OsAction` | Low. The Services and Window menus may need `objc2-app-kit` glue in `cad-app`, which is allowed. |
| Shortcuts and contexts | Yes: `actions!`, `KeyBinding`, key contexts | Low |
| ⌘K palette | gpui-component `command` | Low. Wrap it in `cad-ui` |
| Settings window | Second `open_window`, plus gpui-component `setting` | Low |
| Trackpad pinch and scroll | `PinchEvent`, `ScrollWheelEvent` | Low. Two-finger rotate isn't exposed: use scroll for orbit and pinch for zoom, which is what Fusion and Shapr3D do on a trackpad |
| Sidebar vibrancy | Only whole-window `UnderWindowBackground` blur | **Medium.** Default: translucent sidebar tokens over the existing window blur, with opaque surfaces elsewhere. The true `NSVisualEffectMaterial::Sidebar` per region would need our own `NSVisualEffectView` in a `NativeView` behind the sidebar. That's possible without a fork, but it's a 1-day spike with z-order unknowns. Do the spike only if the ui-designer blind score stays below 4.0. |
| Accessibility gaps (labels on `NumberInput`'s inner field, unit values, focus rings) | `tab_index`, `tab_stop`, and the a11y builders exist | Medium. If gpui-component's `NumberInput` can't label its inner node, write our own `NumberField` in `cad-ui` (we need scrub and units anyway). **No fork.** |
| App icon, `Info.plist`, bundle ID | Not GPUI: needs a `.app` bundle | Medium. `cargo run` has no icon. Add `scripts/bundle.sh` (plain shell plus `iconutil`, no new crate) producing `target/cadApp.app`. SELFTEST and the cold-start guard should run the **bundled** app, since that's the shipping path. |
| Live-resize glitches and stale `contentsScale` (N3) | Ours | Low. Planned ADR 0002 verification item |

**Forks:** none needed in Phase 2. ADR 0002's revisit trigger (a11y assertions impossible without a fork) is the only realistic one. If it fires, prefer a local `[patch]` of gpui-component (Apache-2.0) over changing frameworks.

## 5. ADRs needed in Phase 2

| ADR | Decision | Why it is expensive to reverse |
|---|---|---|
| **0007 UI layer structure** (+ amend 0001 and 0002) | the `cad-ui` crate, the placement rows, the view-model/event boundary, and "no `cad-*` dependency in `cad-ui`" | Every screen and phase builds on it |
| **0008 Command system** | stable namespaced `CommandId`s, the registry → actions/menus/keymap/palette, the `Ui` vs `Doc` kinds, and "the AI uses `cad_doc::Operation`, not UI actions" | IDs become user keymaps and AI tool names, and the single-path validation shapes Phases 5 and 8 |
| **0009 App identity and settings storage** | bundle ID, settings location and format, versioning, the corruption policy, and the reserved Keychain service name | Changing the bundle ID orphans settings, Keychain items and file associations |
| **0010 UI verification** (or a spec, if no new crate is added) | goldens through `render_to_image`, the pinned runner image, tolerances, `REQUIRE_GPU`, and the cold-start CI gate | It adds dev features and may add a PNG crate (`png` or `image`, which needs a placement row). It fixes the CI contract every later UI task must meet |
| **Amend 0006** | the CAD icon set's license (it replaces Lucide placeholders), plus `serde` and `png` rows if added | ADR 0006 and 0001 rule |

The design tokens and the component APIs belong in `specs/design-system.md` (ui-designer), not in ADRs.

## 6. Open questions for the user (each with a recommended default)

1. **Highlight color.** Should buttons and selections use the accent color you picked in your Mac's System Settings, or one fixed cadApp color?
   *Default: follow your Mac's accent color, as Apple's own apps do.*
2. **Units.** Should cadApp show millimeters only, or also offer inches in Settings?
   *Default: millimeters only for now. 3D printing and slicers work in mm, and inches can be added later without breaking anything.*
3. **Name and icon.** OK to keep the working name "cadApp" and a simple placeholder icon until closer to release?
   *Default: yes. The name is decided before packaging (Phase 10). The internal ID chosen now won't need to change.*
