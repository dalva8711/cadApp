# Phase 2: verified library facts (2026-12-14)

Context7 has no docs indexed for the pinned versions (gpui-pre =0.3.16, gpui-component =0.13.0). It served 0.3.4 and latest instead. These facts were checked against the crate sources in `~/.cargo/registry` that `Cargo.lock` resolves to.

## gpui-pre 0.3.16
- `App::set_menus(impl IntoIterator<Item = Menu>)` sets the native menu bar. Menu items dispatch GPUI actions. `on_validate_app_menu_command` greys out items whose action is unavailable (`cx.is_action_available`).
- `App::bind_keys([KeyBinding::new("cmd-z", Action, Some("Context"))])` sets keyboard shortcuts scoped by key context.
- `WindowBackgroundAppearance::Blurred` is backed on macOS by an `NSVisualEffectView` subclass (`gpui-pre-macos-0.3.16/src/window.rs:280`). The docs say "not always supported", so treat it as a risk to de-risk early.
- Accessibility: `src/_accessibility.rs` exists and is referenced from element.rs, window.rs, view.rs and `app/test_context.rs`. The accessibility-tree test (ADR 0002) is likely possible through the test context. Confirm in the first spike task.

## gpui-component 0.13.0 (modules present in src/)
Reusable for Phase 2: `sidebar`, `command` (palette), `notification` (toasts), `popover`, `input` (check whether a number input exists), `setting` (settings page), `native_menu`, `title_bar`, `toolbar`, `dock`, `resizable`, `tree`, `menu`, `tooltip`, `kbd`, `switch`, `slider`, `select`, `tab`, `empty`, `theme`, `icon`, `live_region`, `inspector`, `status_bar`, `window_border`.
- Theme: `Theme::update(cx, |theme| { ... })` edits the global theme and refreshes every window. `ThemeMode::{Light, Dark}` with `is_dark()` (API from latest docs; verify it against 0.13.0).

## Upgrade note
gpui-component 1.0.0 exists, but it depends on `gpui =0.3.0`, not `gpui-pre`. Upgrading would mean switching GPUI crates. Keep the =0.13.0 / =0.3.16 pins for Phase 2, following ADR 0002's upgrade policy.
