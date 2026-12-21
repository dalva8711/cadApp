# 0008: Command system

- **Status:** Accepted (2026-12-14)
- **Date:** 2026-12-14
- **Phase:** 2 (task 2.3)
- **Inputs:** [phase-2-arch-input.md](../phase-plans/phase-2-arch-input.md) §2.1, [phase-2.md](../phase-plans/phase-2.md) tasks 2.17, 2.21, 2.28, 2.30, 2.31; PLAN.md Phase 8 (tool use, single undo step); [ADR 0007](0007-ui-layer-structure.md)
- **Verified against the pinned sources** (`gpui-pre` 0.3.16, `~/.cargo/registry`): `actions!(namespace, [..])` (`src/action.rs`, names become `namespace::Name`), `#[action(deprecated_aliases = [..])]`, `App::bind_keys`, `KeyBinding` with a key context, `Window::bindings_for_action` / `bindings_for_action_in_context`, `App::set_menus`, `MenuItem::action` and `MenuItem::os_action` with `OsAction::{Cut, Copy, Paste, SelectAll, Undo, Redo}` (`src/platform/app_menu.rs`), menu validation through `App::is_action_available` (installed by `init_app_menus`; true only when a handler is on the focused dispatch path or global), `MenuItem::{checked, disabled}`, and `App::dispatch_action` / `Window::dispatch_action`.

## Context
Phase 2 adds four ways to run the same thing: the native menu bar, keyboard shortcuts, the ⌘K palette and toolbar buttons (whose tooltips show the shortcut). Later phases add context menus (Phase 2 rows, Phase 4 sketch), and Phase 8 lets Claude drive the app through tools. If each surface keeps its own list, titles, shortcuts and enabled states drift apart, and the AI gets a second, unvalidated way to change the model.

Constraints:
- **IDs leak out.** Command IDs end up in user keymaps (a future keymap editor), in AI tool mappings, and in tests. Renaming one breaks those.
- **One validation path.** User edits and AI edits must go through the same validation and undo (CLAUDE.md: nothing reachable from user or AI input may panic). PLAN.md Phase 8 also requires "the whole AI change as a single undo step".
- **Layering (ADR 0001).** `cad-ai` must not depend on UI crates, so it can't dispatch GPUI actions.
- **Phase 2 has no document.** Modeling commands must exist (so menus and the palette have their final shape) but can't run yet.

## Options considered
1. **Ad hoc GPUI actions per surface.** Simplest now. Menus, palette and tooltips each hard-code titles and bindings; nothing guarantees they agree; the AI would have to call UI actions. Rejected.
2. **One static registry in `cad-app`, each command backed by a GPUI action; modeling commands produce `cad_doc::Operation`s (chosen).** Every surface is generated from one table, GPUI's native menu and keymap machinery is used unchanged, and the AI shares the document's operation path, not the UI's.
3. **A data-driven registry (JSON or TOML loaded at start).** Flexible, but adds parsing to cold start, loses compile-time checks on handlers, and still needs Rust code per command. Rejected; the keymap editor (later) can override bindings on top of the static table.

## Decision
**cadApp has one static command registry in `cad-app`. Each command has a stable, namespaced `CommandId` that is public API. Menus, keybindings, the palette, toolbar tooltips and context menus are all generated from the registry and dispatch through GPUI actions. Commands are either `Ui` (run in `cad-app`) or `Doc` (produce a `cad_doc::Operation` applied through one `Document::apply` path). The Phase 8 AI uses `cad_doc::Operation`s through `cad-ai`'s tool schemas, never UI actions.**

### `CommandId`
- A `&'static str` newtype. Format: **`^[a-z]+(\.[a-z0-9_]+)+$`**, for example `view.zoom_to_fit`, `app.theme_dark`, `feature.extrude`, `export.3mf`. The namespace segment is letters only; later segments may contain digits, because real names do (`export.3mf`, and later things like `view.set_view_2d`). *(Widened in code review from the phase plan's `[a-z_]`, which would have rejected the seed ID `export.3mf`.)*
- The first segment is the namespace, from a fixed list: `app`, `file`, `edit`, `view`, `window`, `help`, `sketch`, `feature`, `export`, `ai`. Adding a namespace means amending this list.
- **IDs are public API. Never rename or reuse one.** To change an ID, add the new one and list the old one in the new command's `aliases`. Lookups by an alias resolve to the new command (and log once). A removed command's ID stays reserved in a `RETIRED` list so it can't be reused with a different meaning.
- The GPUI action type and its `namespace::Name` string are an **internal detail**. They're never persisted or shown, and may change on a GPUI upgrade (GPUI's own `deprecated_aliases` covers that if needed).

### `CommandSpec`
A static table (`&'static [CommandSpec]`) in `cad-app/src/commands/`:

| Field | Type | Purpose |
|---|---|---|
| `id` | `CommandId` | Stable ID |
| `aliases` | `&'static [&'static str]` | Old IDs that resolve to this command |
| `title` | `&'static str` | Menu, palette and tooltip text; also the accessibility name. Copy style is set by `design-system.md` |
| `category` | `Category` | Menu placement (`App`, `File`, `Edit`, `View`, `Window`, `Help`, or `None` for palette-only) and palette grouping |
| `submenu` | `Option<&'static str>` | Optional submenu inside the category (for example `"Appearance"` under View for the theme commands) |
| `keywords` | `&'static [&'static str]` | Extra palette search terms |
| `default_binding` | `Option<Binding { keys: &'static str, context: KeyContext, source: BindingSource }>` | GPUI keystroke syntax (`"cmd-k"`) plus the key context it applies in: `None` for global bindings (every `app.*` command, so they work in the Settings window too), or `Workspace`, `Viewport`, `Sketch`, or gpui-component's text-input context `Input` (`gpui-base` `input/base/state.rs:169`) |
| `os_action` | `Option<OsAction>` | Edit-menu items. In gpui-pre-macos 0.3.16 only `Cut`, `Copy`, `Paste` and `SelectAll` map to native selectors (`cut:`, `copy:`, `paste:`, `selectAll:`), so an AppKit first responder (for example a text field in an OS save panel) takes them first; otherwise the app delegate dispatches and validates the item's GPUI action like any other (`handle_menu_item`, `validateMenuItem:`). `Undo` and `Redo` always go through `handleGPUIMenuItem:`. Routing for all six is below |
| `icon` | `Option<Glyph>` | `cad_ui` icon for toolbar, palette and menus |
| `availability` | `fn(&AppState) -> Availability` | `Enabled`, `Disabled(reason: &'static str)`, or `Hidden` |
| `kind` | `Ui` or `Doc` | How it runs (below) |
| `action` | `fn() -> Box<dyn gpui::Action>` | Builds the GPUI action that dispatches this command |

### Generation and dispatch
- **Actions.** Each command is a GPUI unit action declared with `actions!(cad, [...])`, except the six text-edit commands `edit.undo`, `edit.redo`, `edit.cut`, `edit.copy`, `edit.paste` and `edit.select_all`, which use gpui-component's own `input::Undo`, `Redo`, `Cut`, `Copy`, `Paste` and `SelectAll` action types (re-exported from `gpui-component` `input/mod.rs:30,42,46`; `cad-app` reaches them through `cad_ui::widgets`). The registry maps `CommandId ↔ action TypeId` both ways.
- **Where handlers live.**
  - **`app.*` commands are global listeners** (`App::on_action`), so they stay available whatever window is key, including the Settings window (⌘, and ⌘K must work there too).
  - **`view.*`, `edit.*` and modeling commands are window listeners** registered on the main window's workspace root (or the focused panel, for context-specific commands), so they're available only while the main window is key. With the Settings window key they grey out, as in other Mac apps.
- **Keybindings.** `App::bind_keys` is called once at start with a `KeyBinding` per `default_binding`. Tooltips and the palette read the live binding back with `Window::bindings_for_action`, so a future user override shows correctly.
- **Menu bar.** `App::set_menus` is built from the registry, grouped by `category` in a fixed order (App, File, Edit, View, Window, Help). Items with an `os_action` use `MenuItem::os_action`. GPUI's menu validation (installed by `init_app_menus`) asks `App::is_action_available`, which is true only when a handler for the action is registered on the focused dispatch path or globally. So **handlers are registered (`on_action` during render) only while the command's availability is `Enabled`**; `Disabled` commands then grey out in the menu with no extra code, and a stray keystroke for a disabled command does nothing. `Hidden` commands are left out of the generated menus (`set_menus` is re-run when a `Hidden` state changes, which is rare). The three theme commands sit in a **View > Appearance** submenu with `MenuItem::checked` on the current choice; they're also in the palette and the Settings window. Standard items GPUI or AppKit provide (Hide, Hide Others, Quit, Services, Minimize, Zoom) stay native.
- **Palette.** Lists every registered command that isn't `Hidden`, with its title, keywords, icon, live shortcut, and, for `Disabled`, the reason ("Available in a later version"). Running a disabled entry does nothing and says why.
- **Toolbar and context menus** reference commands by `CommandId` only; their title, icon, tooltip shortcut and enabled state come from the registry.

### Two kinds of command
- **`Ui`**: changes app or view state only (theme, panels, palette, settings window, camera, zoom to fit). Runs in `cad-app`. Never an undo step.
- **`Doc`**: changes the document. The handler builds a typed, serializable `cad_doc::Operation` and calls the **single** `Document::apply(op) -> Result<Change, DocError>` path, which owns validation, undo, and selection-to-restore. That path is Phase 5's. **In Phase 2, every `Doc` command is registered with availability `Disabled("Available in a later version")`**, so menus and the palette already have their final shape.
- Undo grouping is Phase 5's design; the fixed requirements are in "Phase 5 and Phase 8 requirements" below.
- **Edit menu routing.**
  - `edit.cut`, `edit.copy`, `edit.paste`, `edit.select_all` are `Ui` commands with the matching `os_action`, backed by **gpui-component's `input::Cut`, `Copy`, `Paste` and `SelectAll` action types** (re-exported from `cad_ui::widgets`). gpui-base already binds `cmd-x`, `cmd-c`, `cmd-v` and `cmd-a` to them in the `Input` context, so the registry records those bindings (`BindingSource::ProvidedByInput`) but doesn't bind them again. The menu item is **enabled exactly when a focused input's handler is on the dispatch path** (GPUI validates it with `is_action_available`), and choosing it runs that handler. Availability over `AppState` mirrors this (`Enabled` only while `text_input_focused`). Model-level cut, copy and paste (bodies, sketch entities) are a later phase's decision and will reuse these IDs, with a handler on the workspace root for when no input has focus.
  - `edit.undo` and `edit.redo` are `Doc` commands with `os_action` `Undo`/`Redo`, routed through the dispatch path the same way, using **gpui-component's `input::Undo` and `input::Redo` action types** (re-exported from `cad_ui::widgets`):
    - **When a text input has focus**, the input's own handler (on its dispatch path, inside the workspace) takes the action, so the menu item is enabled and undoes the text edit.
    - **Otherwise** the document's handler on the workspace root takes it. That handler **isn't registered in Phase 2**, so the item is greyed out with no extra code. Phase 5 registers it (`Document::undo`/`redo`).
    - The `CommandId ↔ action` bijection still holds: each of the six `input::*` types maps to exactly one of these commands, and no other command uses them.

### The AI (Phase 8)
- `cad-ai`'s tool schemas map to **`cad_doc::Operation`s**, applied through the same `Document` path, with the same validation as user edits. Read-only tools (`get_model_specs`, `check_printability`) are query APIs on `&Document`, not operations or commands. `cad-ai` does **not** dispatch GPUI actions or `CommandId`s, and stays free of UI crates (ADR 0001).
- **A `CommandId` is not an AI tool name.** AI tool names are their own public API, defined in `docs/specs/ai-tools.md` (Phase 8).
- The few UI capabilities the agent may use (for example a viewport snapshot from a standard view for self-checking) go through a narrow trait **defined in `cad-ai`** and implemented by `cad-app` (so no edge points upward). It has **typed methods returning plain values**, for example `fn capture_snapshot(&self, view: StandardView) -> Result<PngBytes, SnapshotError>`, not `CommandId` strings and never GPUI types. Phase 8 decides the method list; it starts empty.
- Where a `Doc` command and an AI tool do the same thing, both build the same `Operation`. That's tested in Phase 8 (same operation in, same `Change` out).

### Phase 2 seed IDs (fixed by this ADR)
Bindings are in GPUI keystroke syntax. "none (global)" means a `KeyBinding` with context `None`. This table and the shortcut table in `design-system.md` §13 have the same rows and values.

| ID | Kind | Default binding | Key context | Where it appears |
|---|---|---|---|---|
| `app.command_palette` | Ui, global listener | `cmd-k` | none (global) | View menu (first, own group; moved from the App menu in task 2.31), palette |
| `app.settings` | Ui, global listener | `cmd-,` (native) | none (global) | App menu |
| `app.theme_system`, `app.theme_light`, `app.theme_dark` | Ui, global listener | none | none (global) | View > Appearance (checked), palette, Settings window |
| `app.about` | Ui, global listener | none | none (global) | App menu |
| `app.keyboard_shortcuts` | Ui, global listener | none | none (global) | Help menu, palette (task 2.30: opens the palette, which lists every command with its shortcut) |
| `view.toggle_sidebar` | Ui, main window | `ctrl-cmd-s` (HIG "Show/Hide Sidebar") | Workspace | View menu, palette |
| `view.toggle_inspector` | Ui, main window | `cmd-alt-i` | Workspace | View menu, palette |
| `view.toggle_timeline` | Ui, main window | none for now | Workspace | View menu, palette |
| `view.zoom_to_fit` | Ui, main window | `cmd-0` | Workspace | View menu, palette (context was Viewport until task 2.31) |
| `window.focus_next_region` | Ui, main window | `f6` | Workspace | Window menu, palette |
| `window.focus_prev_region` | Ui, main window | `shift-f6` | Workspace | Window menu, palette |
| `edit.undo` | Doc, `os_action` Undo; action `input::Undo` | `cmd-z` (native) | Workspace | Edit menu |
| `edit.redo` | Doc, `os_action` Redo; action `input::Redo` | `cmd-shift-z` (native) | Workspace | Edit menu |
| `edit.cut`, `edit.copy`, `edit.paste`, `edit.select_all` | Ui, `os_action` (native selectors) | `cmd-x`, `cmd-c`, `cmd-v`, `cmd-a` (native; bound by the text input, not the registry) | Input | Edit menu |
| `sketch.new`, `feature.extrude`, `feature.revolve`, `feature.fillet` | Doc, disabled ("Available in a later version") | none yet | Workspace | palette |
| `export.stl`, `export.3mf` | Doc, disabled ("Available in a later version") | none yet | Workspace | palette |

`file.new`, `file.open` and `file.save` are **not registered in Phase 2** (they arrive with the file format work in Phase 7) and aren't seed IDs.

The viewport's `NativeView` host has a focus handle and `.key_context("Viewport")`, so `Viewport` bindings work when it has focus (task 2.18). No seed command uses `Viewport` since task 2.31 moved `cmd-0` to `Workspace`. `gpui-base` also binds `cmd-z` / `cmd-shift-z` to `input::Undo` / `input::Redo`, and `cmd-x` / `cmd-c` / `cmd-v` / `cmd-a` to `input::Cut` / `Copy` / `Paste` / `SelectAll`, in the `Input` context on its own; those bindings aren't ours and don't count against invariant 4.

Task 2.17 may add more `Ui` commands under these rules; it may not change these IDs. `design-system.md` §13 holds the full shortcut table; where it and this table overlap, they must agree (the invariants below check the code).

### Invariant tests (pure `cargo test` in `cad-app`, no GPUI window unless noted)
1. Every `id` is unique and matches `^[a-z]+(\.[a-z0-9_]+)+$`, and its namespace is in the fixed list.
2. Every alias matches the same pattern, is unique, and collides with no live ID; no live ID or alias is in `RETIRED`.
3. **ID snapshot:** the sorted list of live IDs, aliases and retired IDs equals a committed file (`crates/app/tests/command_ids.txt`). Removing an ID without moving it to `aliases` or `RETIRED` fails. Changing the file needs code-review sign-off.
4. No two commands share a binding in the same key context, and no binding takes a reserved macOS shortcut (⌘Q, ⌘H, ⌥⌘H, ⌘M, ⌘Tab, ⌘Space, ⌃⌘F, ⌘`) except the command that owns it natively.
5. Every command has a non-empty title (the accessibility name) without a trailing period or a leading or trailing space.
6. Every `CommandId` referenced by a menu, toolbar, context menu or palette section resolves to a registered command (through an alias only with a warning).
7. Every registry command with a menu `category` appears exactly once in the generated menu tree, and no two menu items share a key equivalent (task 2.31).
8. In Phase 2, every `Doc` command's availability is `Disabled` for every fixture `AppState`, except `edit.undo`/`edit.redo` while a text input has focus.
9. The `CommandId ↔ action` mapping is a bijection: each action type maps to one command and back.
10. With a GPUI test context (task 2.17): for every command with a `default_binding`, `bindings_for_action` returns that binding in its context (for `edit.undo`/`edit.redo`, gpui-base's own `Input`-context bindings also appear and are ignored; for cut, copy, paste and select all, the recorded `Input` binding is gpui-base's, and the test checks it is present).
11. Every `app.*` command is registered as a global listener, and dispatching it with only the Settings window open still runs it (GPUI test context, task 2.17).

### Implementation notes (task 2.17)
Code: `crates/app/src/commands/` (`mod.rs` types and lookups, `registry.rs` table and actions, `keymap.rs`, `menu.rs`, `global.rs`, `surfaces.rs`, `tests.rs`). These are refinements, not changes to the decision:
- **Naming.** "none (global)" is the variant `KeyContext::Global` (mapped to a `KeyBinding` with no context), so it can't be confused with `Option::None`. Palette-only commands use `Category::None` as written above.
- **Text-input focus.** `AppState` gained `text_input_focused: bool` (set by the shell from task 2.18 on, with a focus in/out test). All six input-routed commands use the availability `text_input_only`: `Enabled` while it is true and `Disabled("Available in a later version")` otherwise. Invariant 8 checks this.
- **Bindings** are built with `KeyBinding::load` (fallible), not `KeyBinding::new` (panics on a parse error); a bad row is skipped and returned from `commands::install`, and a test asserts there are none. Rows with `BindingSource::ProvidedByInput` (cut, copy, paste, select all) are not bound. `install` runs once, after `cad_ui::widgets::init`; a global marker makes a second call a no-op (and a `debug_assert`).
- **Menu key equivalents (for task 2.31).** gpui-pre-macos 0.3.16 (`platform.rs:345-369`) picks a menu item's key equivalent as the **earliest** binding for its action whose predicate matches a hard-coded `Workspace > Pane > Editor` context (falling back to the first binding), not the highest-precedence one that tooltips show. Our `Workspace` and global bindings match that context; gpui-base's `Input` bindings don't, so cut, copy, paste and select all fall back to the first (gpui-base's) binding. Task 2.31 must check every generated menu item's key equivalent against `default_binding`, and must not add an earlier binding for a registry action in a matching context.
- **Lookups.** `CommandId` has a private field; only the registry constructs one (`CommandId::new` is crate-visible). `for_action` / `for_type` use a `TypeId → index` map built once, and each `app.*` global listener resolves its `CommandId` at registration, so dispatch doesn't allocate.
- **Invariant 6** checks `commands::surfaces::ALL` (seeded with the toolbar's current commands; task 2.21 owns its final contents) and the generated menu tree. **Invariant 7** runs now against the pure `commands::menu::menu_tree` model; task 2.31 converts that model into `gpui::Menu`s.
- **Invariant 10** uses `Window::bindings_for_action_in_context`, which doesn't depend on the rendered frame, and also checks that the registry binding is the highest-precedence one (what a tooltip shows). **Invariant 11** dispatches every command in a window with no workspace listeners (standing in for Settings): `app.*` commands reach the global `CommandSink` and nothing else does.
- **Extra check:** a test parses this ADR's seed table and `design-system.md` §13 and fails if either disagrees with the code (IDs, bindings, contexts, kinds).
- **Dev-only GPUI.** `cad-app` has `gpui` with `test-support` as a dev-dependency only; `cargo tree -e features -p cad-app --edges normal | grep test-support` is empty.

### Implementation notes (task 2.31)
Code: `crates/app/src/commands/menu.rs` (tree, titles, `gpui::Menu` conversion), `commands/native_items.rs`, `workspace.rs` (`sync_menus`, the sink, `is_document_window`), `native.rs` (About panel, key-window actions, Help menu), SELFTEST in `selftest/menus.rs`. These refine the decision; the two changes to the seed table are marked as such.
- **Native items.** `set_menus` replaces the whole main menu, so "stay native" means we add them: Hide cadApp (⌘H), Hide Others (⌥⌘H), Show All, Quit cadApp (⌘Q) in the App menu with the system Services submenu; Close Window (⌘W) in File; Minimize (⌘M) and Zoom in Window. They are **not registry commands**: no `CommandId`, not in the palette, never an AI capability. Each is a GPUI action with a global listener and a context-free binding (GPUI takes key equivalents from the keymap). Hide/Quit use GPUI's app calls; Close, Minimize and Zoom send `performClose:` / `performMiniaturize:` / `performZoom:` to whatever window is key (so ⌘W closes the About panel too, and closing goes through the close button's path, including should-close vetoes).
- **AppKit calls that call back into GPUI run outside the app borrow.** Action handlers run while GPUI holds the app borrow; `performClose:` (→ `windowShouldClose:` → GPUI's should-close handlers), `performZoom:` / `performMiniaturize:` (→ resize and move callbacks) and the About panel (→ key-window change) call back synchronously, and those callbacks' `try_borrow_mut` would fail: a veto would be skipped, a zoom could leave the viewport at a stale size. So they run in a spawned foreground task (`cx.spawn(async move |_| op()).detach()`), which AppKit runs from the main queue after the borrow ends. `cx.defer` is not enough (it still runs inside the borrow). Any future AppKit call from an action handler that can call back into GPUI must do the same.
- **Global commands must not update the dispatching window synchronously.** A menu or keystroke action runs while GPUI is updating the key window, so `WindowHandle::update` on that window fails. The `app.*` sink defers its window update (`cx.defer`) and logs a failure; found by the 2.31 SELFTEST (the theme menu items did nothing before).
- **Quit when no document window remains** (Phase 2: the main window), not when no window remains, so a Settings or About window left open doesn't keep a document-less app running. Revisit with documents (Phase 7).
- **Titles.** Menu-bar items are Title Case per the HIG; every other surface, the palette included, stays sentence case (design-system.md section 4). `commands::menu::title_case` derives the menu title from the registry title (only plain lowercase words change, so `cadApp` and `3MF` keep their spelling; articles, coordinating conjunctions and short prepositions stay lowercase unless first or last). Native items carry Title Case titles directly. The panel toggles show what they will do: Show/Hide Sidebar, Inspector, Timeline (`menu::toggle_title`); the palette keeps "Toggle sidebar" and so on.
- **Rebuilds.** GPUI fixes titles and check marks (`MenuItem::checked`) when it builds the `NSMenu`. The workspace keeps the inputs the bar was built from (theme, which panels are open, which commands are `Hidden`) and rebuilds the bar, deferred, from `render` when they change, so a resize that collapses a panel updates its title too. gpui-pre-macos never clears its per-item action list, so each rebuild keeps ~25 boxed unit actions (16 bytes each): negligible at this rate.
- **Layout.** App: About | Settings… | Services | Hide group | Quit. File: Close Window. Edit: Undo, Redo | Cut, Copy, Paste, Select All. View: Command Palette | Show/Hide Sidebar, Inspector, Timeline, Zoom to Fit | Appearance ▸ (Match System, Light, Dark; check mark on the current one). Window: Minimize, Zoom | Focus Next Region, Focus Previous Region, then the window list `AppKit` adds. Help: Keyboard Shortcuts (task 2.30) plus macOS's search field (the workspace registers it as `NSApp.helpMenu` after each rebuild; GPUI doesn't). macOS 27 adds its own Edit items (Writing Tools, AutoFill, Dictation, Emoji & Symbols); they are left alone.
- **Seed-table changes.** `app.command_palette` moves from the App menu to the top of View (HIG: the App menu holds app-level items only). `view.zoom_to_fit` (`cmd-0`) is bound in `Workspace`, not `Viewport`: Zoom to Fit works wherever focus is in the main window, and the workspace root routes it to the viewport. No text input binds `cmd-0`, so typing is unaffected; with the Settings window key it greys out like other view commands.
- **Validation facts.** `AppKit` autoenables every item through `validateMenuItem:` → `App::is_action_available` (focused dispatch path of the key window, else global listeners). **Copy stays enabled in the main window** even without a text field, because gpui-base's `Root` registers a window-wide `Copy` handler (it copies selected static text and does nothing otherwise); Cut, Paste, Select All, Undo and Redo grey out as designed. With another window key, `view.*`/`window.*` items grey out and `app.*` and native items stay enabled.
- **Key equivalents** follow the earliest-matching-binding rule noted under task 2.17; `commands::menu::key_equivalent` reproduces it and a test checks every item against its `default_binding` (or native shortcut) and for duplicates. Cut, Copy, Paste and Select All fall back to gpui-base's `Input` bindings (⌘X/⌘C/⌘V/⌘A).
- **About** shows the standard panel with the name and version passed explicitly, so `cargo run` shows "cadApp" too. (The bold menu-bar app name is the process name, `cad-app`, outside the bundle and "cadApp" inside it.)

## Phase 5 and Phase 8 requirements (from ai-integration-engineer)
These are requirements on Phase 5's `cad-doc` design, not Phase 2 work. Phase 5's plan must show how each is met.
1. **Transactions.** `Document::begin_transaction() -> Txn` with `apply(op)`, `commit()` and `rollback()`. A committed transaction is **one undo step**. `rollback()` restores the exact pre-transaction state, including the selection. A failed `apply` returns `Err` and leaves the transaction open, so the agent can retry. Cancelling an AI turn mid-stream must deliberately roll back or commit what's done so far; a transaction is never left dangling.
2. **Ownership and preview.** A `Txn` can be held across async awaits, or it has a single owner driven by message passing; Phase 5 picks one and says so. Phase 5 also states its preview model; the recommendation is a live, uncommitted transaction shown in the viewport with Accept and Reject. While an AI transaction is open, user edits are blocked or queued, never interleaved with it.
3. **Operation and results.**
   - `Operation` is serde-serializable, and a JSON Schema can be derived from it (`schemars`, which would need an ADR 0001 row and an ADR 0006 entry, or a hand-written mapping).
   - Entity references are stable IDs that survive undo; IDs from a rolled-back transaction are never reused.
   - `DocError` is typed, serializable and human-readable (the agent reads it).
   - `Change` carries the new entity IDs and a short summary.
   - Every change records its `origin: User | Ai { turn_id }`, so the timeline can tag AI-made steps.
4. **Queries and long work.** Read-only queries (`get_model_specs`, `check_printability`) are `&Document` query APIs, not operations or commands. Long operations and queries can run off the UI thread or can be cancelled.

## Consequences
**Easier:**
- Menus, shortcuts, palette, tooltips and context menus can't disagree; adding a command is one table row plus a handler.
- Phase 5 and Phase 8 share one validated, undoable operation path, and the AI never gets a back door through the UI.
- Keymap overrides (later) and AI tool names have a stable key to hang off.

**Harder:**
- IDs are forever: naming takes care, and the snapshot test adds friction to every ID change (intended).
- Two names per command (the `CommandId` and the internal GPUI action), kept in sync by the bijection test.
- `cad_doc::Operation` must be designed in Phase 5 with serialization, validation and transactions in mind, because both the UI and the AI depend on it.

## Revisit if
- A keymap editor or user keymap file is planned (decide the override format and conflict rules; IDs stay as they are).
- GPUI changes how menus or action names work in an upgrade such that the `actions!` mapping no longer holds.
- Phase 8 finds an AI capability that can't be expressed as an `Operation` or a read-only query (prefer extending `Operation` over adding a trait method).

### Implementation notes (task 2.30)
Code: `crates/ui/src/palette.rs` (the view) and `palette/rank.rs` (pure ranking) in `cad-ui`; `crates/app/src/commands/palette.rs` (rows from the registry); `workspace.rs` (`open_palette`, `close_palette`, `run_palette_command`, the sink).
- **Not the stock `command` component.** gpui-component 0.13 has one (`CommandState`, ~2,800 lines), but it uses its own theme keys and ranking, has no slot for a disabled command's reason and exposes no accessibility roles. The palette is the input engine (`widgets::text_core`, as the number field does) plus our own list, drawn from tokens.
- **Keyboard Shortcuts is the palette.** `app.keyboard_shortcuts` ("Keyboard shortcuts", Help menu, no binding, a global listener like the rest of `app.*`) opens the palette, which lists every command with its live shortcut. No separate shortcuts window: it would duplicate the registry. Unlike cmd-K it never toggles the palette shut.
- **Rows.** Every command that isn't `Hidden`, in usefulness order (View, Appearance, Window, Edit, App, unbuilt modeling commands; ties in registry order), except `app.command_palette` and `app.keyboard_shortcuts` (the first would only close and reopen the palette, the second only opens it). Title, keywords and icon come from the registry, the shortcut from the live keymap, and a `Disabled` reason is shown in place of the group (the text-editing commands say "Select a text field first", unbuilt ones "Available in a later version"), and the shortcut text is also a search keyword. A dimmed row is never highlighted and Return or a click on it does nothing; the workspace checks availability again when a row is chosen, so a stale row can't run.
- **Running.** The palette closes, focus goes back to where it was, then the command's action is dispatched with `window.defer` + `dispatch_action`: the same path a keystroke or the menu takes, so `app.*` reach the sink (which defers its own window update, see the 2.31 note) and `view.*` reach the workspace's listeners.
- **Ranking** (`cad_ui::palette::rank`, pure): whole text, prefix, word start, substring, then (titles only) subsequence; a title match outranks the same kind of keyword match; within a kind shorter text wins; ties keep registry order. A keyword match beats a loose title subsequence. Empty query: registry order. "Recent commands first" (design-system 10.11) is not built: there is no command history yet.
- **Accessibility.** `Dialog` "Command palette" holding a `TextInput` "Search commands" and a `ListBox` "Commands" of `ListBoxOption`s (`selected` on the highlighted one; the group and shortcut, or "Unavailable. reason", as description). GPUI reports an active descendant only below the focused node, and the focused field isn't an ancestor of the list, so a polite live region announces "N commands, <highlighted>" (or "No commands match") instead.
- **Keys.** Up, Down, Return and Escape are taken in the capture phase of the panel, so the text engine never sees them; Up and Down wrap and skip dimmed rows. Bindings run before key listeners, so Tab and Shift-Tab (bound by the window root to move focus) are taken by a deeper `CommandPalette`-context binding to a do-nothing action, and F6 and Shift-F6 are ignored by the region-cycling code while the palette is open. Closing restores focus to the remembered element, or to the viewport if its region was hidden meanwhile. cmd-K from another window brings the main window forward instead of closing the palette.
