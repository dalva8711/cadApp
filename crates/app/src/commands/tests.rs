//! ADR 0008 invariant tests (numbered as in the ADR), plus seed-table and keymap checks.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::{App, AppContext as _, Keystroke, Modifiers, TestAppContext};

use super::menu::menu_tree;
use super::registry::RETIRED;
use super::*;
use crate::app_state::{AppState, DocPlaceholder, SettingsHandle};

// ---------------------------------------------------------------------------------------------
// Helpers

/// `^[a-z]+(\.[a-z0-9_]+)+$` without a regex dependency.
fn well_formed(id: &str) -> bool {
    let mut parts = id.split('.');
    let Some(ns) = parts.next() else { return false };
    let rest: Vec<&str> = parts.collect();
    !ns.is_empty()
        && ns.bytes().all(|b| b.is_ascii_lowercase())
        && !rest.is_empty()
        && rest.iter().all(|s| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        })
}

/// A keystroke normalized for comparison (modifier order and spelling don't matter).
fn chord(keys: &'static str) -> (Modifiers, String) {
    let k = Keystroke::parse(keys).unwrap_or_else(|e| panic!("`{keys}` does not parse: {e}"));
    (k.modifiers, k.key)
}

/// Reserved macOS shortcuts: ⌘Q, ⌘H, ⌥⌘H, ⌘M, ⌘Tab, ⌘Space, ⌃⌘F, ⌘ backtick.
const RESERVED: &[&str] = &[
    "cmd-q",
    "cmd-h",
    "alt-cmd-h",
    "cmd-m",
    "cmd-tab",
    "cmd-space",
    "ctrl-cmd-f",
    "cmd-`",
];

/// Commands that own a reserved shortcut natively (none in Phase 2).
const NATIVE_OWNERS: &[(&str, &str)] = &[];

/// Whether a keystroke bound in both contexts could fire in the same place: `Global` applies
/// everywhere, and `Workspace` contains the viewport, sketch mode and text inputs.
fn contexts_overlap(a: KeyContext, b: KeyContext) -> bool {
    use KeyContext::{Global, Input, Sketch, Viewport, Workspace};
    a == b
        || a == Global
        || b == Global
        || matches!(
            (a, b),
            (Workspace, Viewport | Sketch | Input) | (Viewport | Sketch | Input, Workspace)
        )
}

#[test]
fn context_overlap_rules() {
    use KeyContext::{Global, Input, Sketch, Viewport, Workspace};
    for c in [Global, Workspace, Viewport, Sketch, Input] {
        assert!(contexts_overlap(Global, c) && contexts_overlap(c, Global));
        assert!(contexts_overlap(c, c));
    }
    assert!(contexts_overlap(Workspace, Viewport) && contexts_overlap(Input, Workspace));
    assert!(!contexts_overlap(Viewport, Input) && !contexts_overlap(Sketch, Viewport));
}

/// The six commands backed by gpui-component's text-input actions.
const INPUT_ROUTED: &[&str] = &[
    "edit.undo",
    "edit.redo",
    "edit.cut",
    "edit.copy",
    "edit.paste",
    "edit.select_all",
];

fn fixture_states(cx: &mut App) -> Vec<(&'static str, gpui::Entity<AppState>)> {
    let mk = |cx: &mut App| cx.new(|cx| AppState::new(SettingsHandle::default(), cx));
    let default = mk(cx);
    let text = mk(cx);
    text.update(cx, |s, _| s.text_input_focused = true);
    let hidden = mk(cx);
    hidden.update(cx, |s, _| {
        s.panels.sidebar = cad_ui::shell::PanelIntent::Closed;
        s.panels.inspector = cad_ui::shell::PanelIntent::Closed;
        s.panels.timeline = cad_ui::shell::PanelIntent::Closed;
    });
    let named = mk(cx);
    named.update(cx, |s, _| {
        s.doc = Some(DocPlaceholder {
            name: "Bracket".into(),
        });
    });
    vec![
        ("default", default),
        ("text input focused", text),
        ("panels hidden", hidden),
        ("named document", named),
    ]
}

fn recording_sink() -> (CommandSink, Rc<RefCell<Vec<CommandId>>>) {
    let log = Rc::new(RefCell::new(Vec::new()));
    let l = Rc::clone(&log);
    let sink: CommandSink = Rc::new(move |id, _cx| l.borrow_mut().push(id));
    (sink, log)
}

use super::global::CommandSink;

// ---------------------------------------------------------------------------------------------
// Invariants 1-11

/// Invariant 1: Every `id` is unique, matches the pattern, and its namespace is in the fixed list.
#[test]
fn inv01_ids_unique_well_formed_and_namespaced() {
    let mut seen = HashSet::new();
    for c in all() {
        let id = c.id.as_str();
        assert!(well_formed(id), "`{id}` does not match the ID pattern");
        assert!(
            NAMESPACES.contains(&c.id.namespace()),
            "`{id}` has a namespace outside the fixed list"
        );
        assert!(seen.insert(id), "duplicate command ID `{id}`");
    }
    assert!(well_formed("export.3mf") && well_formed("view.set_view_2d"));
    assert!(
        !well_formed("View.x")
            && !well_formed("view")
            && !well_formed("view.")
            && !well_formed("a1.b")
    );
}

/// Invariant 2: Aliases match the pattern, are unique, don't collide with live IDs; nothing live is retired.
#[test]
fn inv02_aliases_and_retired_ids() {
    let live: HashSet<&str> = all().iter().map(|c| c.id.as_str()).collect();
    let retired: HashSet<&str> = RETIRED.iter().copied().collect();
    assert_eq!(retired.len(), RETIRED.len(), "duplicate retired ID");
    let mut aliases = HashSet::new();
    for c in all() {
        assert!(
            !retired.contains(c.id.as_str()),
            "`{}` is live and retired",
            c.id
        );
        for &a in c.aliases {
            assert!(well_formed(a), "alias `{a}` does not match the ID pattern");
            assert!(aliases.insert(a), "duplicate alias `{a}`");
            assert!(!live.contains(a), "alias `{a}` collides with a live ID");
            assert!(!retired.contains(a), "alias `{a}` is retired");
        }
    }
    for &r in RETIRED {
        assert!(
            well_formed(r),
            "retired `{r}` does not match the ID pattern"
        );
    }
}

/// Invariant 3: The sorted list of live IDs, aliases and retired IDs equals the committed snapshot.
/// Changing `crates/app/tests/command_ids.txt` needs code-review sign-off.
#[test]
fn inv03_id_snapshot_matches_committed_file() {
    let mut rows: Vec<String> = Vec::new();
    for c in all() {
        rows.push(format!("{} live", c.id));
        for a in c.aliases {
            rows.push(format!("{a} alias-of {}", c.id));
        }
    }
    for r in RETIRED {
        rows.push(format!("{r} retired"));
    }
    rows.sort();
    let actual = rows.join("\n");
    let committed: String = include_str!("../../tests/command_ids.txt")
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(
        committed, actual,
        "command ID snapshot changed. IDs are public API: never remove or rename one without \
         moving it to `aliases` or `RETIRED`. If the change is intended, update \
         crates/app/tests/command_ids.txt (code-review sign-off required) to:\n{actual}\n"
    );
}

/// Invariant 4: No two commands share a binding in the same key context, and none takes a reserved macOS
/// shortcut. gpui-base's own `Input`-context bindings aren't ours and aren't counted.
#[test]
fn inv04_no_duplicate_bindings_per_context_and_no_reserved_shortcuts() {
    let reserved: Vec<_> = RESERVED.iter().map(|k| chord(k)).collect();
    let mut seen: Vec<(KeyContext, (Modifiers, String), CommandId)> = Vec::new();
    for c in all() {
        let Some(b) = c.default_binding else { continue };
        let ch = chord(b.keys);
        // gpui-base's own Input bindings aren't ours (ADR 0008 invariant 4).
        if b.source == BindingSource::Registry {
            if let Some((ctx, _, other)) = seen
                .iter()
                .find(|(ctx, k, _)| *k == ch && contexts_overlap(*ctx, b.context))
            {
                panic!(
                    "`{}` ({:?}) and `{other}` ({ctx:?}) share `{}`",
                    c.id, b.context, b.keys
                );
            }
            seen.push((b.context, ch.clone(), c.id));
        }
        let owns = NATIVE_OWNERS
            .iter()
            .any(|(id, k)| *id == c.id.as_str() && chord(k) == ch);
        assert!(
            owns || !reserved.contains(&ch),
            "`{}` takes the reserved macOS shortcut `{}`",
            c.id,
            b.keys
        );
    }
}

/// Invariant 5: Every command has a non-empty title without a trailing period or surrounding spaces.
#[test]
fn inv05_every_command_titled() {
    for c in all() {
        let t = c.title;
        assert!(!t.trim().is_empty(), "`{}` has no title", c.id);
        assert_eq!(t, t.trim(), "`{}` title has surrounding spaces", c.id);
        assert!(
            !t.ends_with('.') || t.ends_with("..."),
            "`{}` title ends with a period",
            c.id
        );
        assert!(!t.ends_with("..."), "`{}`: use `…`, not `...`", c.id);
    }
}

/// Invariant 6: Every ID referenced by a menu, toolbar, context menu or palette section resolves.
#[test]
fn inv06_every_reference_resolves() {
    for s in surfaces::ALL {
        for id in s.ids {
            match resolve(id) {
                Some(Resolved::Id(_)) => {}
                Some(Resolved::Alias(c)) => {
                    eprintln!("warning: {} references alias `{id}` of `{}`", s.name, c.id);
                }
                None => panic!("{} references unknown command `{id}`", s.name),
            }
        }
    }
    for m in menu_tree(|_| true) {
        for c in m.commands() {
            assert!(
                get(c.id.as_str()).is_some(),
                "menu item `{}` unresolved",
                c.id
            );
        }
    }
    assert!(
        resolve("file.save").is_none(),
        "file.* is not registered in Phase 2"
    );
}

/// Invariant 7: Every command with a menu category appears exactly once in the menu tree, and no two menu
/// items share a key equivalent.
#[test]
fn inv07_menu_tree_complete_and_key_equivalents_unique() {
    let tree = menu_tree(|_| true);
    assert_eq!(
        tree.iter().map(|m| m.category).collect::<Vec<_>>(),
        Category::MENU_ORDER.to_vec()
    );
    let mut count: HashMap<CommandId, usize> = HashMap::new();
    let mut keys: HashMap<(Modifiers, String), CommandId> = HashMap::new();
    for m in &tree {
        for c in m.commands() {
            assert_eq!(c.category, m.category, "`{}` in the wrong menu", c.id);
            *count.entry(c.id).or_default() += 1;
            if let Some(b) = c.default_binding
                && let Some(other) = keys.insert(chord(b.keys), c.id)
            {
                panic!("menu items `{}` and `{other}` share `{}`", c.id, b.keys);
            }
        }
    }
    for c in all() {
        let expected = usize::from(c.category != Category::None);
        assert_eq!(
            count.get(&c.id).copied().unwrap_or(0),
            expected,
            "`{}` should appear {expected} time(s) in the menu tree",
            c.id
        );
    }
    // The theme trio sits in View > Appearance.
    let view = tree.iter().find(|m| m.category == Category::View).unwrap();
    let appearance = view
        .items
        .iter()
        .find_map(|n| match n {
            menu::MenuNode::Submenu { title, items } if *title == "Appearance" => Some(items),
            _ => None,
        })
        .expect("View > Appearance submenu");
    let ids: Vec<_> = appearance.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(
        ids,
        ["app.theme_system", "app.theme_light", "app.theme_dark"]
    );
    // Hidden commands are left out; only native items, Services and separators remain, and a
    // menu never starts or ends with a separator or has two in a row.
    let none = menu_tree(|_| false);
    assert!(none.iter().all(|m| m.commands().next().is_none()));
    for m in tree.iter().chain(&none) {
        let seps: Vec<bool> = m
            .items
            .iter()
            .map(|n| matches!(n, menu::MenuNode::Separator))
            .collect();
        assert!(
            seps.first() != Some(&true) && seps.last() != Some(&true),
            "{:?}",
            m.category
        );
        assert!(!seps.windows(2).any(|w| w[0] && w[1]), "{:?}", m.category);
    }
}

/// The expected tree, as titles per menu (separators as "-"). Pins the order and grouping the
/// ui-designer reviewed (task 2.31).
#[test]
fn menu_tree_order_and_grouping() {
    let title = |n: &menu::MenuNode| match n {
        menu::MenuNode::Command(c) => menu::menu_title(c, None),
        menu::MenuNode::Submenu { title, items } => format!(
            "{title} > {}",
            items
                .iter()
                .map(|c| menu::menu_title(c, None))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        menu::MenuNode::Native(n) => n.title().to_owned(),
        menu::MenuNode::Services => menu::SERVICES_TITLE.to_owned(),
        menu::MenuNode::Separator => "-".to_owned(),
    };
    let got: Vec<(&str, Vec<String>)> = menu_tree(|_| true)
        .iter()
        .map(|m| (m.category.title(), m.items.iter().map(title).collect()))
        .collect();
    let want: Vec<(&str, Vec<&str>)> = vec![
        (
            "cadApp",
            vec![
                "About cadApp",
                "-",
                "Settings…",
                "-",
                "Services",
                "-",
                "Hide cadApp",
                "Hide Others",
                "Show All",
                "-",
                "Quit cadApp",
            ],
        ),
        ("File", vec!["Close Window"]),
        (
            "Edit",
            vec!["Undo", "Redo", "-", "Cut", "Copy", "Paste", "Select All"],
        ),
        (
            "View",
            vec![
                "Command Palette",
                "-",
                "Toggle Sidebar",
                "Toggle Inspector",
                "Toggle Timeline",
                "Zoom to Fit",
                "-",
                "Appearance > System, Light, Dark",
            ],
        ),
        (
            "Window",
            vec![
                "Minimize",
                "Zoom",
                "-",
                "Focus Next Region",
                "Focus Previous Region",
            ],
        ),
        ("Help", vec!["Keyboard Shortcuts"]),
    ];
    let got: Vec<(&str, Vec<&str>)> = got
        .iter()
        .map(|(t, v)| (*t, v.iter().map(String::as_str).collect()))
        .collect();
    assert_eq!(got, want);
}

/// Every native item appears exactly once, in its standard menu.
#[test]
fn native_items_each_appear_once() {
    use native_items::NativeItem;
    let tree = menu_tree(|_| true);
    for item in NativeItem::ALL {
        let homes: Vec<Category> = tree
            .iter()
            .filter(|m| m.natives().any(|n| n == item))
            .map(|m| m.category)
            .collect();
        let want = match item {
            NativeItem::HideApp
            | NativeItem::HideOthers
            | NativeItem::ShowAll
            | NativeItem::Quit => Category::App,
            NativeItem::CloseWindow => Category::File,
            NativeItem::Minimize | NativeItem::Zoom => Category::Window,
        };
        assert_eq!(homes, [want], "{item}");
        let count: usize = tree
            .iter()
            .map(|m| m.natives().filter(|n| *n == item).count())
            .sum();
        assert_eq!(count, 1, "{item}");
    }
}

/// Native shortcuts are context-free, so they must not collide with any registry binding in any
/// context, nor with each other.
#[test]
fn native_shortcuts_collide_with_nothing() {
    use native_items::NativeItem;
    let mut seen: HashMap<(Modifiers, String), String> = HashMap::new();
    for c in all() {
        if let Some(b) = c.default_binding {
            seen.insert(chord(b.keys), c.id.to_string());
        }
    }
    for item in NativeItem::ALL {
        let Some(keys) = item.keys() else { continue };
        if let Some(other) = seen.insert(chord(keys), item.to_string()) {
            panic!("{item} and `{other}` share `{keys}`");
        }
    }
}

fn install_all(cx: &mut App) -> Vec<keymap::BindingError> {
    let (sink, _) = recording_sink();
    cad_ui::widgets::init(cx);
    let mut errors = install(cx, &sink);
    let noop: Rc<dyn Fn()> = Rc::new(|| {});
    errors.extend(install_native_items(
        cx,
        &native_items::WindowOps {
            close: Rc::clone(&noop),
            minimize: Rc::clone(&noop),
            zoom: noop,
        },
    ));
    errors
}

/// Acceptance (task 2.31): with the real keymap (gpui-base's bindings, the registry's and the
/// native items'), the key equivalent GPUI gives each menu item is the registry's (or native)
/// default binding, items without one get none, and no two items share one. This is what
/// macOS shows and matches in the menu bar.
#[gpui::test]
fn menu_key_equivalents_match_the_registry_and_are_unique(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let errors = install_all(cx);
        assert!(errors.is_empty(), "{errors:?}");
        let keymap = cx.key_bindings();
        let keymap = keymap.borrow();
        let mut seen: HashMap<(Modifiers, String), String> = HashMap::new();
        let mut check =
            |name: String, action: Box<dyn gpui::Action>, want: Option<&'static str>| {
                let got = menu::key_equivalent(&keymap, action.as_ref())
                    .map(|k| (*k.modifiers(), k.key().to_owned()));
                assert_eq!(got, want.map(chord), "key equivalent of {name}");
                if let Some(k) = got
                    && let Some(other) = seen.insert(k, name.clone())
                {
                    panic!("menu items {name} and {other} share a key equivalent");
                }
            };
        for m in menu_tree(|_| true) {
            for c in m.commands() {
                check(
                    format!("`{}`", c.id),
                    (c.action)(),
                    c.default_binding.map(|b| b.keys),
                );
            }
            for n in m.natives() {
                check(n.to_string(), n.action(), n.keys());
            }
        }
    });
}

/// The `gpui::Menu` conversion: same shape as the model, the check mark only where asked, items
/// never built disabled (validation decides), and the Edit items keep their OS actions.
#[gpui::test]
fn gpui_menus_mirror_the_tree_and_check_only_the_current_theme(cx: &mut TestAppContext) {
    use gpui::OwnedMenuItem;
    fn walk(items: &[OwnedMenuItem], checked: &mut Vec<String>, os_actions: &mut usize) {
        for item in items {
            match item {
                OwnedMenuItem::Action {
                    name,
                    checked: c,
                    disabled,
                    os_action,
                    ..
                } => {
                    assert!(!disabled, "{name} built disabled");
                    if *c {
                        checked.push(name.clone());
                    }
                    *os_actions += usize::from(os_action.is_some());
                }
                OwnedMenuItem::Submenu(m) => walk(&m.items, checked, os_actions),
                OwnedMenuItem::Separator | OwnedMenuItem::SystemMenu(_) => {}
            }
        }
    }
    let tree = menu_tree(|_| true);
    let menus = menu::gpui_menus(
        &tree,
        |id| id.as_str() == "app.theme_dark",
        |id| (id.as_str() == "view.toggle_sidebar").then_some(true),
    );
    cx.update(|cx| cx.set_menus(menus));
    let owned = cx.update(|cx| cx.get_menus()).expect("menus were set");
    assert_eq!(owned.len(), tree.len());
    let mut checked = Vec::new();
    let mut os_actions = 0;
    for (m, model) in owned.iter().zip(&tree) {
        assert_eq!(m.name.as_ref(), model.category.title());
        assert_eq!(m.items.len(), model.items.len(), "{}", m.name);
        walk(&m.items, &mut checked, &mut os_actions);
    }
    assert_eq!(checked, ["Dark"]);
    let view = owned.iter().find(|m| m.name.as_ref() == "View").unwrap();
    let names: Vec<&str> = view
        .items
        .iter()
        .filter_map(|i| match i {
            OwnedMenuItem::Action { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        names,
        [
            "Command Palette",
            "Hide Sidebar",
            "Toggle Inspector",
            "Toggle Timeline",
            "Zoom to Fit"
        ],
        "Title Case, and the Show/Hide title where the panel state is known"
    );
    assert_eq!(os_actions, 6, "Undo, Redo, Cut, Copy, Paste and Select all");
}

/// Menu validation (task 2.31): `AppKit` asks `App::is_action_available` per item. In a window
/// with no workspace (the Settings window stand-in) only the global items are enabled: every
/// `app.*` command and every native item; view, window and edit items grey out.
#[gpui::test]
fn menu_validation_in_a_window_without_the_workspace(cx: &mut TestAppContext) {
    cx.update(|cx| {
        install_all(cx);
    });
    let other = cx.add_empty_window();
    other.update(|window, cx| {
        for m in menu_tree(|_| true) {
            for c in m.commands() {
                let action = (c.action)();
                assert_eq!(
                    window.is_action_available(action.as_ref(), cx),
                    c.is_global(),
                    "`{}`",
                    c.id
                );
            }
            for n in m.natives() {
                assert!(window.is_action_available(n.action().as_ref(), cx), "{n}");
            }
        }
    });
}

/// The native window items call the supplied operations (no `AppKit` in tests).
#[gpui::test]
fn native_window_items_reach_their_operations(cx: &mut TestAppContext) {
    let log: Rc<RefCell<Vec<&'static str>>> = Rc::default();
    let op = |name: &'static str| -> Rc<dyn Fn()> {
        let log = Rc::clone(&log);
        Rc::new(move || log.borrow_mut().push(name))
    };
    let ops = native_items::WindowOps {
        close: op("close"),
        minimize: op("minimize"),
        zoom: op("zoom"),
    };
    cx.update(|cx| {
        install_native_items(cx, &ops);
    });
    let w = cx.add_empty_window();
    for item in [
        native_items::NativeItem::CloseWindow,
        native_items::NativeItem::Minimize,
        native_items::NativeItem::Zoom,
    ] {
        w.update(|window, cx| window.dispatch_action(item.action(), cx));
    }
    w.run_until_parked();
    assert_eq!(*log.borrow(), ["close", "minimize", "zoom"]);
}

/// Invariant 8: In Phase 2 every `Doc` command is `Disabled` for every fixture state, except
/// `edit.undo` / `edit.redo` while a text input has focus. The other input-routed commands (cut,
/// copy, paste, select all) follow the same rule; every other `Ui` command is enabled.
#[gpui::test]
fn inv08_doc_commands_disabled_in_phase_2(cx: &mut TestAppContext) {
    cx.update(|cx| {
        for (name, state) in fixture_states(cx) {
            let s = state.read(cx);
            for c in all() {
                let a = (c.availability)(s);
                let input_routed = INPUT_ROUTED.contains(&c.id.as_str());
                let ui = c.kind == CommandKind::Ui && !input_routed;
                if ui || (input_routed && s.text_input_focused) {
                    assert_eq!(a, Availability::Enabled, "`{}` in {name}", c.id);
                } else {
                    let reason = if input_routed {
                        NEEDS_TEXT_FIELD
                    } else {
                        LATER_VERSION
                    };
                    assert_eq!(a, Availability::Disabled(reason), "`{}` in {name}", c.id);
                }
            }
        }
    });
}

/// Invariant 9: The `CommandId ↔ action` mapping is a bijection.
#[test]
fn inv09_command_action_bijection() {
    let mut by_type = HashMap::new();
    let mut names = HashSet::new();
    for c in all() {
        let action = (c.action)();
        assert!(
            by_type.insert(c.action_type(), c.id).is_none(),
            "two commands share the action type of `{}`",
            c.id
        );
        assert!(
            names.insert(action.name()),
            "duplicate action name {}",
            action.name()
        );
        let back = for_action(action.as_ref()).expect("action maps back");
        assert_eq!(back.id, c.id);
    }
    assert_eq!(by_type.len(), all().len());
    // The six text-edit commands use gpui-component's text-input actions.
    let pairs: [(&dyn gpui::Action, &str); 6] = [
        (&cad_ui::widgets::Undo, "edit.undo"),
        (&cad_ui::widgets::Redo, "edit.redo"),
        (&cad_ui::widgets::Cut, "edit.cut"),
        (&cad_ui::widgets::Copy, "edit.copy"),
        (&cad_ui::widgets::Paste, "edit.paste"),
        (&cad_ui::widgets::SelectAll, "edit.select_all"),
    ];
    for (action, id) in pairs {
        assert_eq!(for_action(action).map(|c| c.id.as_str()), Some(id));
    }
    assert_eq!(
        for_type(std::any::TypeId::of::<cad_ui::widgets::Cut>()).map(|c| c.id.as_str()),
        Some("edit.cut")
    );
}

/// Invariant 10: With GPUI: for every command with a default binding, `bindings_for_action` returns that
/// binding in its context; `ProvidedByInput` rows are checked against gpui-base's own `Input`-context bindings.
#[gpui::test]
fn inv10_bindings_for_action_returns_each_default_binding(cx: &mut TestAppContext) {
    let (sink, _) = recording_sink();
    cx.update(|cx| {
        cad_ui::widgets::init(cx);
        let errors = install(cx, &sink);
        assert!(errors.is_empty(), "{errors:?}");
    });
    let vcx = cx.add_empty_window();
    vcx.update(|window, _cx| {
        for c in all() {
            // For `ProvidedByInput` rows this checks that gpui-base really supplies the recorded
            // binding in `Input`; for registry rows, that ours is installed and wins.
            let Some(b) = c.default_binding else { continue };
            let ctx = match b.context.predicate() {
                Some(p) => gpui::KeyContext::parse(p).unwrap(),
                None => gpui::KeyContext::default(),
            };
            let action = (c.action)();
            let found = window.bindings_for_action_in_context(action.as_ref(), ctx);
            let typed = Keystroke::parse(b.keys).unwrap();
            let ours: Vec<_> = found
                .iter()
                .filter(|kb| kb.match_keystrokes(std::slice::from_ref(&typed)) == Some(false))
                .filter(|kb| {
                    kb.predicate().map(|p| p.to_string()) == b.context.predicate().map(String::from)
                })
                .collect();
            assert_eq!(
                ours.len(),
                1,
                "`{}`: expected `{}` in {:?}, found {} matching of {} total",
                c.id,
                b.keys,
                b.context,
                ours.len(),
                found.len()
            );
            // The registry binding is what a tooltip shows (highest precedence).
            let top = window
                .highest_precedence_binding_for_action_in_context(
                    action.as_ref(),
                    match b.context.predicate() {
                        Some(p) => gpui::KeyContext::parse(p).unwrap(),
                        None => gpui::KeyContext::default(),
                    },
                )
                .expect("a highest-precedence binding");
            assert_eq!(top.match_keystrokes(&[typed]), Some(false), "`{}`", c.id);
        }
    });
}

/// Invariant 11: Every `app.*` command is a global listener: with only a Settings-like window open (no
/// workspace listeners), dispatching it still runs it. Window commands don't run there.
#[gpui::test]
fn inv11_app_commands_are_global(cx: &mut TestAppContext) {
    let (sink, log) = recording_sink();
    cx.update(|cx| {
        install(cx, &sink);
    });
    let settings_window = cx.add_empty_window();
    for c in all() {
        log.borrow_mut().clear();
        let action = (c.action)();
        let available = settings_window.update(|window, cx| {
            let available = window.is_action_available(action.as_ref(), cx);
            window.dispatch_action(action.boxed_clone(), cx);
            available
        });
        settings_window.run_until_parked();
        if c.is_global() {
            assert!(available, "`{}` unavailable in the Settings window", c.id);
            assert_eq!(*log.borrow(), [c.id], "`{}` did not run", c.id);
        } else {
            assert!(log.borrow().is_empty(), "`{}` ran as a global", c.id);
        }
    }
    // Every app.* binding is global.
    for c in all().iter().filter(|c| c.is_global()) {
        if let Some(b) = c.default_binding {
            assert_eq!(b.context, KeyContext::Global, "`{}`", c.id);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Seed table: ADR 0008 and design-system.md §13 match the code.

/// One parsed row: (ids, binding keys per id or empty, context).
type SeedRow = (Vec<String>, Vec<String>, KeyContext);

fn backticked(cell: &str) -> Vec<String> {
    cell.split('`')
        .enumerate()
        .filter(|(i, _)| i % 2 == 1)
        .map(|(_, s)| s.to_owned())
        .collect()
}

fn parse_context(cell: &str) -> KeyContext {
    let cell = cell.trim();
    if cell.starts_with("none") {
        return KeyContext::Global;
    }
    match cell {
        "Workspace" => KeyContext::Workspace,
        "Viewport" => KeyContext::Viewport,
        "Sketch" => KeyContext::Sketch,
        "Input" => KeyContext::Input,
        other => panic!("unknown key context `{other}`"),
    }
}

/// Parses the markdown table that follows `header` (stopping at the first non-table line).
fn seed_rows(doc: &str, header: &str, binding_col: usize, context_col: usize) -> Vec<SeedRow> {
    let start = doc
        .find(header)
        .unwrap_or_else(|| panic!("`{header}` not found"));
    doc[start..]
        .lines()
        .skip(2)
        .take_while(|l| l.starts_with('|'))
        .map(|l| {
            let cells: Vec<&str> = l.trim_matches('|').split('|').collect();
            let ids = backticked(cells[0]);
            let keys: Vec<String> = backticked(cells[binding_col])
                .into_iter()
                .filter(|k| k.chars().next().is_some_and(|ch| !ch.is_ascii_uppercase()))
                .collect();
            (ids, keys, parse_context(cells[context_col]))
        })
        .collect()
}

fn check_seed_rows(source: &str, rows: &[SeedRow]) {
    let mut listed = HashSet::new();
    for (ids, keys, ctx) in rows {
        assert!(
            keys.is_empty() || keys.len() == ids.len(),
            "{source}: binding count mismatch for {ids:?}"
        );
        for (i, id) in ids.iter().enumerate() {
            let c = get(id).unwrap_or_else(|| panic!("{source} lists unregistered `{id}`"));
            listed.insert(c.id);
            let expected = keys.get(i).map(String::as_str);
            assert_eq!(
                c.default_binding.map(|b| b.keys),
                expected,
                "{source}: binding of `{id}`"
            );
            if c.default_binding.is_some() {
                assert_eq!(
                    c.default_binding.map(|b| b.context),
                    Some(*ctx),
                    "{source}: `{id}`"
                );
            }
        }
    }
    for c in all() {
        assert!(listed.contains(&c.id), "`{}` missing from {source}", c.id);
    }
}

#[test]
fn seed_table_matches_adr_0008_and_design_system() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/");
    let adr = std::fs::read_to_string(format!("{root}decisions/0008-command-system.md")).unwrap();
    let ds = std::fs::read_to_string(format!("{root}specs/design-system.md")).unwrap();
    let adr_rows = seed_rows(
        &adr,
        "| ID | Kind | Default binding | Key context | Where it appears |",
        2,
        3,
    );
    check_seed_rows("ADR 0008", &adr_rows);
    // The ADR's Kind column matches too.
    for line in adr[adr.find("| ID | Kind |").unwrap()..]
        .lines()
        .skip(2)
        .take_while(|l| l.starts_with('|'))
    {
        let cells: Vec<&str> = line.trim_matches('|').split('|').collect();
        let kind = if cells[1].trim().starts_with("Doc") {
            CommandKind::Doc
        } else {
            CommandKind::Ui
        };
        for id in backticked(cells[0]) {
            assert_eq!(
                get(&id).map(|c| c.kind),
                Some(kind),
                "ADR 0008 kind of `{id}`"
            );
        }
    }
    let ds_rows = seed_rows(&ds, "| CommandId | binding | key context |", 1, 2);
    check_seed_rows("design-system.md §13", &ds_rows);
}

// ---------------------------------------------------------------------------------------------
// Smaller checks

#[test]
fn every_default_binding_parses_without_gpui() {
    for c in all() {
        if let Some(b) = c.default_binding {
            assert!(Keystroke::parse(b.keys).is_ok(), "`{}`: `{}`", c.id, b.keys);
        }
    }
}

#[gpui::test]
fn key_bindings_build_one_per_default_binding(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let (bindings, errors) = keymap::key_bindings(cx);
        assert!(errors.is_empty(), "{errors:?}");
        let expected = all()
            .iter()
            .filter(|c| {
                c.default_binding
                    .is_some_and(|b| b.source == BindingSource::Registry)
            })
            .count();
        assert_eq!(
            expected,
            all().iter().filter(|c| c.default_binding.is_some()).count() - 4
        );
        assert_eq!(bindings.len(), expected);
    });
}

#[test]
fn resolve_finds_live_ids_and_rejects_unknown() {
    assert!(
        matches!(resolve("view.zoom_to_fit"), Some(Resolved::Id(c)) if c.id.as_str() == "view.zoom_to_fit")
    );
    assert!(resolve("view.nope").is_none());
    assert!(resolve("").is_none());
}

#[test]
fn os_actions_are_on_edit_commands_only() {
    for c in all() {
        assert_eq!(
            c.os_action.is_some(),
            matches!(
                c.id.as_str(),
                "edit.undo"
                    | "edit.redo"
                    | "edit.cut"
                    | "edit.copy"
                    | "edit.paste"
                    | "edit.select_all"
            ),
            "`{}`",
            c.id
        );
    }
}

/// gpui-component binds `cmd-alt-i` with no context (its developer inspector); `install` unbinds
/// it. If a gpui-component upgrade renames that action, the unbind silently stops working and the
/// inspector would swallow `view.toggle_inspector`. In the Workspace context the keys must resolve
/// to exactly one binding: the registry's.
#[gpui::test]
fn cmd_alt_i_resolves_only_to_view_toggle_inspector(cx: &mut TestAppContext) {
    let (sink, _) = recording_sink();
    cx.update(|cx| {
        cad_ui::widgets::init(cx);
        let errors = install(cx, &sink);
        assert!(errors.is_empty(), "{errors:?}");
        let Some(Resolved::Id(spec)) = resolve("view.toggle_inspector") else {
            panic!("view.toggle_inspector is not registered");
        };
        let want = (spec.action)().name();
        let keys = [Keystroke::parse("cmd-alt-i").unwrap()];
        let stack = [gpui::KeyContext::parse("Workspace").unwrap()];
        let (found, pending) = cx.key_bindings().borrow().bindings_for_input(&keys, &stack);
        assert!(!pending);
        let names: Vec<_> = found.iter().map(|b| b.action().name()).collect();
        assert_eq!(
            names,
            vec![want],
            "cmd-alt-i in Workspace resolves to {names:?}"
        );
    });
}

/// Task 2.21: toolbar tooltips read the live binding from the keymap, not from a hard-coded
/// string, and a command with no binding shows none.
#[gpui::test]
fn toolbar_shortcut_text_comes_from_the_live_keymap(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let sink: global::CommandSink = Rc::new(|_, _| {});
        install(cx, &sink);
        for id in surfaces::TOOLBAR_LEADING
            .iter()
            .chain(surfaces::TOOLBAR_TRAILING)
            .flat_map(|g| g.ids.iter())
        {
            let spec = get(id).expect("toolbar command");
            let shown = cad_ui::widgets::shortcut_for_action((spec.action)().as_ref(), cx);
            assert_eq!(
                shown.is_some(),
                spec.default_binding.is_some(),
                "`{id}`: tooltip shortcut {shown:?} vs binding {:?}",
                spec.default_binding
            );
        }
        let sidebar = get("view.toggle_sidebar").expect("sidebar command");
        let text = cad_ui::widgets::shortcut_for_action((sidebar.action)().as_ref(), cx)
            .expect("sidebar shortcut");
        assert_eq!(text.as_ref(), "⌃⌘S");
        let palette = get("app.command_palette").expect("palette command");
        let text = cad_ui::widgets::shortcut_for_action((palette.action)().as_ref(), cx)
            .expect("palette shortcut");
        assert_eq!(text.as_ref(), "⌘K");
    });
}

/// Task 2.21 (N4): a user binding added after the defaults is the shortcut the tooltip shows.
#[gpui::test]
fn a_later_user_binding_is_the_tooltip_shortcut(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let sink: global::CommandSink = Rc::new(|_, _| {});
        install(cx, &sink);
        let sidebar = get("view.toggle_sidebar").expect("sidebar command");
        let action = (sidebar.action)();
        assert_eq!(
            cad_ui::widgets::shortcut_for_action(action.as_ref(), cx)
                .expect("default")
                .as_ref(),
            "⌃⌘S"
        );
        cx.bind_keys([gpui::KeyBinding::new(
            "cmd-shift-j",
            super::registry::ToggleSidebar,
            Some("Workspace"),
        )]);
        assert_eq!(
            cad_ui::widgets::shortcut_for_action(action.as_ref(), cx)
                .expect("override")
                .as_ref(),
            "⇧⌘J"
        );
    });
}

#[test]
fn title_case_follows_the_hig() {
    use menu::title_case;
    for (from, to) in [
        ("Zoom to fit", "Zoom to Fit"),
        ("Select all", "Select All"),
        ("System", "System"),
        ("Focus previous region", "Focus Previous Region"),
        ("Command palette", "Command Palette"),
        ("About cadApp", "About cadApp"),
        ("Settings…", "Settings…"),
        ("Export as 3MF…", "Export as 3MF…"),
        ("Export as STL…", "Export as STL…"),
        ("Log in", "Log In"),
        ("to the end", "To the End"),
        ("Dark", "Dark"),
        ("", ""),
    ] {
        assert_eq!(title_case(from), to, "{from:?}");
    }
    // Every native title is already Title Case.
    for n in native_items::NativeItem::ALL {
        assert_eq!(title_case(n.title()), n.title(), "{n}");
    }
}

#[test]
fn panel_toggles_have_show_and_hide_titles() {
    for (id, panel) in [
        ("view.toggle_sidebar", "Sidebar"),
        ("view.toggle_inspector", "Inspector"),
        ("view.toggle_timeline", "Timeline"),
    ] {
        let c = get(id).unwrap();
        assert_eq!(menu::menu_title(c, Some(true)), format!("Hide {panel}"));
        assert_eq!(menu::menu_title(c, Some(false)), format!("Show {panel}"));
        assert_eq!(menu::menu_title(c, None), format!("Toggle {panel}"));
    }
    let zoom = get("view.zoom_to_fit").unwrap();
    assert_eq!(menu::menu_title(zoom, Some(true)), "Zoom to Fit");
    assert_eq!(menu::toggle_title(zoom.id, true), None);
}

/// A real workspace in a `Root`, with its viewport, app state and toast stack.
struct ToastWorkspace<'a> {
    vcx: &'a mut gpui::VisualTestContext,
    viewport: gpui::Entity<crate::viewport::Viewport>,
    app: gpui::Entity<crate::app_state::AppState>,
    stack: gpui::Entity<cad_ui::toast::ToastStack>,
    workspace: gpui::Entity<crate::workspace::Workspace>,
}

fn open_toast_workspace(cx: &mut TestAppContext) -> ToastWorkspace<'_> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    // A folder of its own, so no two tests (or runs) share settings.
    let dir = std::env::temp_dir().join(format!(
        "cadapp-toast-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    cx.update(|cx| {
        install_all(cx);
        crate::settings::app::install(&dir, cx);
    });
    let (root, vcx) = cx.add_window_view(|window, cx| {
        let ws = cx.new(|cx| crate::workspace::Workspace::new(window, cx));
        cad_ui::Root::new(ws, window, cx)
    });
    vcx.run_until_parked();
    let found = root
        .read_with(&*vcx, |root, cx| {
            let ws = root
                .view()
                .clone()
                .downcast::<crate::workspace::Workspace>()
                .ok()?;
            let r = ws.read(cx);
            Some((r.viewport.clone(), r.app.clone(), r.toast_stack(), ws))
        })
        .expect("workspace");
    ToastWorkspace {
        vcx,
        viewport: found.0,
        app: found.1,
        stack: found.2,
        workspace: found.3,
    }
}

fn error_toasts(o: &mut ToastWorkspace) -> usize {
    o.app.read_with(&*o.vcx, |a, _| {
        a.toasts()
            .iter()
            .filter(|(_, t)| t.kind == cad_ui::model::ToastKind::Error)
            .count()
    })
}

/// Acceptance (2.29): an injected geometry error, reported the way the worker reports it, reaches
/// the real workspace as exactly one error toast, which the stack then shows, announces and
/// removes.
#[gpui::test]
fn an_injected_geometry_error_shows_exactly_one_error_toast(cx: &mut TestAppContext) {
    let mut o = open_toast_workspace(cx);
    assert_eq!(error_toasts(&mut o), 0);
    let sink = o.viewport.read_with(&*o.vcx, |v, _| v.failure_sink());
    sink.unbounded_send(crate::geometry::GeometryFailure {
        reason: "injected".to_owned(),
    })
    .expect("listening");
    o.vcx.run_until_parked();
    assert_eq!(error_toasts(&mut o), 1, "exactly one error toast, no panic");
    assert_eq!(
        o.stack.read_with(&*o.vcx, |s, _| s.items().len()),
        1,
        "the stack re-synced with the queue"
    );
    o.vcx.simulate_accessibility_activation();
    o.vcx.run_until_parked();
    o.vcx.update(|w, _| w.refresh());
    o.vcx.run_until_parked();
    let tree = o
        .vcx
        .update(|w, _| w.debug_a11y_tree_json())
        .expect("a11y tree");
    assert!(
        tree.contains("Couldn't build your part."),
        "the toast is drawn and announced"
    );
    // The close button removes it, and the stack follows.
    let at = o
        .vcx
        .debug_bounds("toast-close-0")
        .expect("close button")
        .center();
    o.vcx.simulate_click(at, gpui::Modifiers::none());
    o.vcx.run_until_parked();
    assert_eq!(error_toasts(&mut o), 0);
    assert_eq!(o.stack.read_with(&*o.vcx, |s, _| s.items().len()), 0);
}

/// Review B1 (2.29): a card takes the pointer. A press or scroll on a toast never reaches the
/// viewport (no focus, no camera), a click on the close button leaves focus where it was, and a
/// click on the overlay's empty part still reaches the viewport.
#[gpui::test]
fn toasts_occlude_the_viewport_but_the_empty_overlay_does_not(cx: &mut TestAppContext) {
    use gpui::{Focusable as _, Modifiers, ScrollDelta, ScrollEvent, TouchPhase, point, px};
    let mut o = open_toast_workspace(cx);
    o.app.update(&mut *o.vcx, |a, cx| {
        a.notify(
            cad_ui::model::Toast::new(cad_ui::model::ToastKind::Error, "Couldn't build."),
            cx,
        );
        a.notify(
            cad_ui::model::Toast::new(cad_ui::model::ToastKind::Info, "Autosave is on."),
            cx,
        );
    });
    o.vcx.run_until_parked();
    // Focus is on the sidebar, not the viewport.
    let workspace = o.workspace.clone();
    let sidebar = workspace.read_with(&*o.vcx, |w, _| w.sidebar_focus());
    o.vcx.update(|w, cx| sidebar.focus(w, cx));
    let viewport_focused = |o: &mut ToastWorkspace| {
        let vp = o.viewport.clone();
        o.vcx
            .update(|w, cx| vp.read(cx).focus_handle(cx).is_focused(w))
    };
    assert!(!viewport_focused(&mut o));
    let counts = |o: &mut ToastWorkspace| {
        o.viewport
            .read_with(&*o.vcx, |v, _| (v.gesture_events(), v.drag_events()))
    };
    let before = counts(&mut o);

    // A point inside the first card, left of its close button.
    let close = o.vcx.debug_bounds("toast-close-0").expect("close button");
    let on_card = point(close.center().x - px(120.0), close.center().y);
    o.vcx.simulate_event(ScrollEvent {
        position: on_card,
        delta: ScrollDelta::Pixels(point(px(8.0), px(4.0))),
        touch_phase: TouchPhase::Moved,
        ..ScrollEvent::default()
    });
    o.vcx.simulate_click(on_card, Modifiers::none());
    o.vcx.run_until_parked();
    assert_eq!(counts(&mut o), before, "nothing reached the camera");
    assert!(
        !viewport_focused(&mut o),
        "a press on a card does not focus the viewport"
    );

    // The close button does not move focus either.
    o.vcx.simulate_click(close.center(), Modifiers::none());
    o.vcx.run_until_parked();
    assert_eq!(error_toasts(&mut o), 0, "it dismissed the error");
    assert!(!viewport_focused(&mut o), "focus stayed where it was");

    // The empty part of the overlay (the middle of the viewport) still reaches the viewport.
    let bounds = o.vcx.update(|w, _| w.bounds());
    let middle = point(bounds.size.width * 0.5, bounds.size.height * 0.4);
    o.vcx.simulate_event(ScrollEvent {
        position: middle,
        delta: ScrollDelta::Pixels(point(px(8.0), px(4.0))),
        touch_phase: TouchPhase::Moved,
        ..ScrollEvent::default()
    });
    o.vcx.simulate_click(middle, Modifiers::none());
    o.vcx.run_until_parked();
    assert!(counts(&mut o).0 > before.0, "the scroll reached the camera");
    assert!(viewport_focused(&mut o), "the click focused the viewport");
}

/// N7 (task 2.31 review): with the real workspace (inside `Root`, as in the app) and no text field
/// focused, Cut, Paste, Select all, Undo and Redo are unavailable to menu validation, Copy is
/// available (gpui-base's `Root` copies selected static text), and Zoom to fit is available
/// wherever focus is in the window.
#[gpui::test]
fn edit_and_view_validation_in_the_real_workspace(cx: &mut TestAppContext) {
    cx.update(|cx| {
        install_all(cx);
        crate::settings::app::install(&std::env::temp_dir().join("cadapp-menu-test"), cx);
    });
    let window = cx.add_window(|window, cx| {
        let ws = cx.new(|cx| crate::workspace::Workspace::new(window, cx));
        cad_ui::Root::new(ws, window, cx)
    });
    let vcx = &mut gpui::VisualTestContext::from_window(window.into(), cx);
    vcx.run_until_parked();
    vcx.update(|window, cx| {
        let available = |id: &str, window: &gpui::Window, cx: &App| {
            window.is_action_available((get(id).unwrap().action)().as_ref(), cx)
        };
        for id in [
            "edit.cut",
            "edit.paste",
            "edit.select_all",
            "edit.undo",
            "edit.redo",
        ] {
            assert!(
                !available(id, window, cx),
                "`{id}` available with no text field"
            );
        }
        assert!(available("edit.copy", window, cx), "Root's Copy");
        for id in [
            "view.zoom_to_fit",
            "view.toggle_sidebar",
            "app.command_palette",
            "window.focus_next_region",
        ] {
            assert!(
                available(id, window, cx),
                "`{id}` unavailable in the workspace"
            );
        }
    });
}

// ---------------------------------------------------------------------------------------------
// The command palette (task 2.30), in the real workspace

/// Installs the registry with the real sink, so `app.*` commands reach the workspace.
fn install_real(cx: &mut App) {
    cad_ui::widgets::init(cx);
    install(cx, &crate::workspace::app_command_sink());
    crate::settings::app::install(
        &std::env::temp_dir().join(format!("cadapp-palette-test-{}", std::process::id())),
        cx,
    );
}

struct Open<'a> {
    ws: gpui::Entity<crate::workspace::Workspace>,
    vcx: &'a mut gpui::VisualTestContext,
}

fn open_workspace(cx: &mut TestAppContext) -> Open<'_> {
    cx.update(install_real);
    let slot = Rc::new(RefCell::new(None));
    let out = Rc::clone(&slot);
    let window = cx.add_window(move |window, cx| {
        let ws = cx.new(|cx| crate::workspace::Workspace::new(window, cx));
        *out.borrow_mut() = Some(ws.clone());
        cad_ui::Root::new(ws, window, cx)
    });
    let vcx = gpui::VisualTestContext::from_window(window.into(), cx).into_mut();
    vcx.run_until_parked();
    let ws = slot.borrow_mut().take().expect("workspace");
    vcx.update(|window, cx| {
        window.activate_window();
        let _ = cx;
    });
    vcx.run_until_parked();
    Open { ws, vcx }
}

impl Open<'_> {
    fn palette_open(&self) -> bool {
        self.ws.read_with(&*self.vcx, |w, _| w.palette_open())
    }

    fn keys(&mut self, keys: &str) {
        self.vcx.simulate_keystrokes(keys);
        self.vcx.run_until_parked();
    }

    fn theme(&self) -> crate::settings::ThemePref {
        self.ws.read_with(&*self.vcx, |w, _| w.theme_pref())
    }

    fn last_command(&mut self) -> Option<&'static str> {
        self.vcx.update(|_, cx| {
            cx.try_global::<crate::workspace::AppCommandLog>()
                .and_then(|l| l.last)
                .map(CommandId::as_str)
        })
    }

    fn focused_region(&mut self) -> Option<cad_ui::shell::Region> {
        let ws = self.ws.clone();
        self.vcx
            .update(|window, cx| ws.read(cx).focused_region(window, cx))
    }

    fn visible(&self) -> Vec<String> {
        self.ws.read_with(&*self.vcx, |w, cx| {
            w.palette().map_or_else(Vec::new, |p| {
                p.read(cx)
                    .visible_ids()
                    .iter()
                    .map(ToString::to_string)
                    .collect()
            })
        })
    }
}

/// Acceptance (task 2.30): a synthetic cmd-K opens the palette; typing "dark" then Enter runs
/// `app.theme_dark`, and the theme changes; the palette is closed afterwards.
#[gpui::test]
fn cmd_k_then_dark_then_enter_switches_to_the_dark_theme(cx: &mut TestAppContext) {
    let mut o = open_workspace(cx);
    assert!(!o.palette_open());
    o.keys("cmd-k");
    assert!(o.palette_open(), "cmd-k opens the palette");
    o.vcx.simulate_input("dark");
    o.vcx.run_until_parked();
    assert_eq!(
        o.visible().first().map(String::as_str),
        Some("app.theme_dark")
    );
    o.keys("enter");
    assert!(!o.palette_open(), "running a command closes the palette");
    assert_eq!(o.last_command(), Some("app.theme_dark"));
    assert_eq!(o.theme(), crate::settings::ThemePref::Dark);
    assert!(o.ws.read_with(&*o.vcx, |w, _| w.is_dark()));
}

/// cmd-K toggles; Escape closes and focus goes back to the region that had it.
#[gpui::test]
fn escape_and_cmd_k_close_the_palette_and_restore_focus(cx: &mut TestAppContext) {
    let mut o = open_workspace(cx);
    let ws = o.ws.clone();
    o.vcx.update(|window, cx| {
        ws.update(cx, |w, cx| {
            w.focus_region(cad_ui::shell::Region::Sidebar, window, cx);
        });
    });
    o.vcx.run_until_parked();
    assert_eq!(o.focused_region(), Some(cad_ui::shell::Region::Sidebar));
    o.keys("cmd-k");
    assert!(o.palette_open());
    assert_eq!(o.focused_region(), None, "focus is in the palette's field");
    o.keys("escape");
    assert!(!o.palette_open());
    assert_eq!(
        o.focused_region(),
        Some(cad_ui::shell::Region::Sidebar),
        "focus returns to where it was"
    );
    // cmd-K toggles.
    o.keys("cmd-k");
    assert!(o.palette_open());
    o.keys("cmd-k");
    assert!(!o.palette_open());
    assert_eq!(o.focused_region(), Some(cad_ui::shell::Region::Sidebar));
}

/// Help > Keyboard Shortcuts opens the palette (and does not toggle it shut).
#[gpui::test]
fn keyboard_shortcuts_opens_the_palette(cx: &mut TestAppContext) {
    let mut o = open_workspace(cx);
    let action = || (get("app.keyboard_shortcuts").unwrap().action)();
    o.vcx
        .update(|window, cx| window.dispatch_action(action(), cx));
    o.vcx.run_until_parked();
    assert!(o.palette_open());
    o.vcx
        .update(|window, cx| window.dispatch_action(action(), cx));
    o.vcx.run_until_parked();
    assert!(
        o.palette_open(),
        "a second Keyboard Shortcuts keeps it open"
    );
    assert_eq!(o.last_command(), Some("app.keyboard_shortcuts"));
}

/// A view command run from the palette reaches the workspace's own listener (focus is restored
/// first, then the action is dispatched like a keystroke's).
#[gpui::test]
fn a_view_command_runs_from_the_palette(cx: &mut TestAppContext) {
    use cad_ui::shell::Panel;
    let mut o = open_workspace(cx);
    let sidebar_open = |o: &mut Open<'_>| {
        let ws = o.ws.clone();
        o.vcx
            .update(|window, cx| ws.read(cx).layout(window, cx).is_open(Panel::Sidebar))
    };
    assert!(sidebar_open(&mut o));
    o.keys("cmd-k");
    o.vcx.simulate_input("toggle sidebar");
    o.vcx.run_until_parked();
    assert_eq!(
        o.visible().first().map(String::as_str),
        Some("view.toggle_sidebar")
    );
    o.keys("enter");
    assert!(!o.palette_open());
    assert!(!sidebar_open(&mut o), "the sidebar closed");
}

/// A command that can't run is listed with its reason, never highlighted, and does nothing on
/// Enter. A global listener for its action proves it is never dispatched, even for a row that
/// went stale (the workspace checks availability again).
#[gpui::test]
fn a_disabled_command_cannot_run(cx: &mut TestAppContext) {
    let mut o = open_workspace(cx);
    let fired = Rc::new(std::cell::Cell::new(0_u32));
    let count = Rc::clone(&fired);
    o.vcx.update(|_, cx| {
        cx.on_action(move |_: &registry::Extrude, _| count.set(count.get() + 1));
    });
    // The listener is live: dispatching the action reaches it.
    o.vcx.update(|window, cx| {
        window.dispatch_action((get("feature.extrude").unwrap().action)(), cx);
    });
    o.vcx.run_until_parked();
    assert_eq!(fired.get(), 1, "the probe listener works");
    fired.set(0);

    o.keys("cmd-k");
    o.vcx.simulate_input("extrude");
    o.vcx.run_until_parked();
    assert_eq!(o.visible(), ["feature.extrude"]);
    o.keys("enter");
    assert!(
        o.palette_open(),
        "Enter on a dimmed row leaves the palette open"
    );
    assert_eq!(fired.get(), 0, "Enter on a dimmed row dispatched it");
    // The workspace's own check, for a row that went stale.
    let ws = o.ws.clone();
    o.vcx.update(|window, cx| {
        ws.update(cx, |w, cx| {
            w.run_palette_command("feature.extrude", window, cx);
        });
    });
    o.vcx.run_until_parked();
    assert!(!o.palette_open());
    assert_eq!(fired.get(), 0, "a stale row dispatched it");
}

/// F6 and Shift-F6 (region cycling), Tab and Shift-Tab do nothing while the palette is open: it
/// stays open with the search field focused.
#[gpui::test]
fn focus_keys_do_not_leave_the_open_palette(cx: &mut TestAppContext) {
    let mut o = open_workspace(cx);
    o.keys("cmd-k");
    for key in ["f6", "shift-f6", "tab", "shift-tab"] {
        o.keys(key);
        assert!(o.palette_open(), "{key} closed the palette");
        assert_eq!(o.focused_region(), None, "{key} moved focus to a region");
        let ws = o.ws.clone();
        let in_field = o.vcx.update(|window, cx| {
            let palette = ws.read(cx).palette().cloned();
            palette.is_some_and(|p| p.read(cx).input_focus(cx).is_focused(window))
        });
        assert!(in_field, "{key} took focus out of the search field");
    }
}

/// A panel toggled while the palette is open: if focus was on it, closing falls back to the
/// viewport instead of a region that is no longer drawn.
#[gpui::test]
fn closing_restores_to_the_viewport_when_the_old_region_went(cx: &mut TestAppContext) {
    use cad_ui::shell::Region;
    let mut o = open_workspace(cx);
    let ws = o.ws.clone();
    o.vcx.update(|window, cx| {
        ws.update(cx, |w, cx| w.focus_region(Region::Sidebar, window, cx));
    });
    o.vcx.run_until_parked();
    o.keys("cmd-k");
    o.keys("ctrl-cmd-s");
    assert!(o.palette_open(), "the shortcut doesn't close the palette");
    o.keys("escape");
    assert!(!o.palette_open());
    assert_eq!(o.focused_region(), Some(Region::Viewport));
}

/// cmd-K from another window (Settings) brings the main window forward with the palette open
/// and the field focused; it toggles shut only when the main window is the active one.
#[gpui::test]
fn cmd_k_from_another_window_does_not_close_the_palette(cx: &mut TestAppContext) {
    let mut o = open_workspace(cx);
    o.keys("cmd-k");
    assert!(o.palette_open());
    o.vcx.deactivate_window();
    let other = o.vcx.cx.add_empty_window();
    other.update(|window, cx| {
        window.dispatch_action((get("app.command_palette").unwrap().action)(), cx);
    });
    other.run_until_parked();
    assert!(
        o.palette_open(),
        "cmd-K from another window doesn't close the palette"
    );
    let ws = o.ws.clone();
    let active_in_field = o.vcx.update(|window, cx| {
        let palette = ws.read(cx).palette().cloned();
        window.is_window_active()
            && palette.is_some_and(|p| p.read(cx).input_focus(cx).is_focused(window))
    });
    assert!(
        active_in_field,
        "the main window is forward with the field focused"
    );
    // Now it is active, cmd-K toggles it shut.
    o.keys("cmd-k");
    assert!(!o.palette_open());
}

/// A click outside the panel closes it, and focus is restored.
#[gpui::test]
fn a_click_outside_closes_the_palette(cx: &mut TestAppContext) {
    let mut o = open_workspace(cx);
    o.keys("cmd-k");
    assert!(o.palette_open());
    o.vcx.simulate_click(
        gpui::point(gpui::px(8.0), gpui::px(700.0)),
        Modifiers::none(),
    );
    o.vcx.run_until_parked();
    assert!(!o.palette_open());
}

/// The rows come from the registry: every command except the two that only open the palette, in
/// the order of an empty query (what a beginner reaches for first), with the reason when disabled
/// and the live shortcut (which also finds the command).
#[gpui::test]
fn palette_rows_mirror_the_registry(cx: &mut TestAppContext) {
    cx.update(|cx| {
        install_real(cx);
        let state = cx.new(|cx| AppState::new(SettingsHandle::global(cx), cx));
        let items = palette::items(state.read(cx), cx);
        let got: Vec<&str> = items.iter().map(|i| i.id.as_ref()).collect();
        assert_eq!(
            got,
            [
                "view.toggle_sidebar",
                "view.toggle_inspector",
                "view.toggle_timeline",
                "view.zoom_to_fit",
                "app.theme_system",
                "app.theme_light",
                "app.theme_dark",
                "window.focus_next_region",
                "window.focus_prev_region",
                "edit.undo",
                "edit.redo",
                "edit.cut",
                "edit.copy",
                "edit.paste",
                "edit.select_all",
                "app.about",
                "app.settings",
                "sketch.new",
                "feature.extrude",
                "feature.revolve",
                "feature.fillet",
                "export.stl",
                "export.3mf",
            ]
        );
        let expected: HashSet<&str> = all()
            .iter()
            .map(|c| c.id.as_str())
            .filter(|id| !palette::LEFT_OUT.contains(id))
            .collect();
        assert_eq!(got.iter().copied().collect::<HashSet<_>>(), expected);
        let by_id = |id: &str| items.iter().find(|i| i.id == id).expect(id);
        assert_eq!(
            by_id("feature.extrude").unavailable.as_deref(),
            Some(LATER_VERSION)
        );
        assert_eq!(
            by_id("edit.cut").unavailable.as_deref(),
            Some(NEEDS_TEXT_FIELD),
            "a text-editing command needs a text field, not a later version"
        );
        assert_eq!(by_id("app.theme_dark").unavailable, None);
        assert_eq!(by_id("view.zoom_to_fit").shortcut.as_deref(), Some("⌘0"));
        assert!(
            by_id("view.zoom_to_fit")
                .keywords
                .iter()
                .any(|k| k.as_ref() == "⌘0"),
            "the shortcut is a search keyword"
        );
        assert_eq!(by_id("app.theme_dark").group, "Appearance");
        assert_eq!(by_id("sketch.new").group, "Model");
        assert_eq!(by_id("export.stl").group, "Export");
        // Titles stay sentence case in the palette.
        assert_eq!(by_id("view.zoom_to_fit").title, "Zoom to fit");
    });
}

/// Every command has a group label for the palette's trailing column.
#[test]
fn the_palette_group_covers_every_command() {
    for c in all() {
        assert!(!palette::group(c).is_empty(), "`{}`", c.id);
    }
}

// ---------------------------------------------------------------------------------------------
// Sidebar context menus (task 2.28)

/// Invariant 6 for context menus: every row kind's IDs resolve, and none is listed twice.
#[test]
fn every_context_menu_id_is_a_registered_command() {
    use cad_ui::model::ItemIcon as I;
    for icon in [
        I::Folder,
        I::Body,
        I::Sketch,
        I::Plane,
        I::Origin,
        I::Extrude,
        I::Revolve,
        I::Fillet,
        I::Chamfer,
        I::Hole,
        I::Boolean,
    ] {
        let ids: Vec<&str> = super::context_menu::groups(icon)
            .iter()
            .flat_map(|g| g.iter().copied())
            .collect();
        assert!(!ids.is_empty(), "{icon:?}");
        for (i, id) in ids.iter().enumerate() {
            assert!(get(id).is_some(), "{icon:?} references unknown `{id}`");
            assert!(!ids[..i].contains(id), "{icon:?} lists `{id}` twice");
        }
    }
}

/// A workspace whose sidebar shows the typical fixture, with the sidebar focused.
fn open_with_rows(cx: &mut TestAppContext) -> Open<'_> {
    let mut o = open_workspace(cx);
    let ws = o.ws.clone();
    o.vcx
        .simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(900.0)));
    o.vcx.update(|window, cx| {
        ws.update(cx, |w, cx| {
            w.app.update(cx, |a, cx| {
                a.sidebar = crate::sidebar::SidebarState::new(
                    cad_ui::model::fixtures::Fixture::Typical.tree(),
                );
                cx.notify();
            });
            w.focus_region(cad_ui::shell::Region::Sidebar, window, cx);
        });
    });
    o.keys("home");
    o
}

impl Open<'_> {
    fn menu_ids(&self) -> Option<Vec<String>> {
        self.ws.read_with(&*self.vcx, |w, cx| {
            Some(
                w.menu()?
                    .read(cx)
                    .entries()
                    .iter()
                    .map(|e| match e {
                        cad_ui::menu::MenuEntry::Item(i) => i.id.to_string(),
                        cad_ui::menu::MenuEntry::Separator => "-".to_owned(),
                    })
                    .collect(),
            )
        })
    }

    fn primary(&self) -> Option<String> {
        self.ws.read_with(&*self.vcx, |w, cx| {
            let selection = w.app.read(cx).selection.read(cx);
            let primary = selection.state().primary()?;
            Some(primary.row_key().as_str().to_owned())
        })
    }
}

#[gpui::test]
fn shift_f10_opens_the_primary_rows_menu_and_escape_returns_to_the_sidebar(
    cx: &mut TestAppContext,
) {
    let mut o = open_with_rows(cx);
    assert_eq!(o.primary().as_deref(), Some("origin"));
    o.keys("shift-f10");
    assert_eq!(
        o.menu_ids().expect("a menu"),
        [
            "sketch.new",
            "-",
            "view.zoom_to_fit",
            "view.toggle_inspector"
        ]
    );
    // Named for what it will do, like the menu bar.
    let last = o.ws.read_with(&*o.vcx, |w, cx| {
        let menu = w.menu()?.read(cx);
        Some(menu.entries().last()?.item()?.title.to_string())
    });
    assert_eq!(last.as_deref(), Some("Hide inspector"));
    // F6 and Tab can't leave it.
    o.keys("f6 tab");
    assert!(o.menu_ids().is_some());
    o.keys("escape");
    assert!(o.menu_ids().is_none());
    assert_eq!(o.focused_region(), Some(cad_ui::shell::Region::Sidebar));
}

/// A right-click on a row outside the selection selects it first; choosing runs the command.
#[gpui::test]
fn a_right_click_selects_the_row_and_its_menu_runs_a_command(cx: &mut TestAppContext) {
    let mut o = open_with_rows(cx);
    // The third row, "Sketch 1": the title band, the "Parts" header, then 24 pt rows.
    let y = cad_ui::tokens::TOOLBAR_HEIGHT
        + cad_ui::tokens::SPACE_2
        + cad_ui::tokens::SIZE_CONTROL_SMALL
        + 2.5 * cad_ui::tree::ROW_HEIGHT;
    let at = gpui::point(gpui::px(120.0), gpui::px(y));
    o.vcx
        .simulate_mouse_down(at, gpui::MouseButton::Right, gpui::Modifiers::none());
    o.vcx
        .simulate_mouse_up(at, gpui::MouseButton::Right, gpui::Modifiers::none());
    o.vcx.run_until_parked();
    assert_eq!(o.primary().as_deref(), Some("sketch-1"));
    let ids = o.menu_ids().expect("a menu");
    assert_eq!(ids[..2], ["feature.extrude", "feature.revolve"]);
    let inspector_open = |o: &mut Open<'_>| {
        let ws = o.ws.clone();
        o.vcx.update(|w, cx| {
            ws.read(cx)
                .layout(w, cx)
                .is_open(cad_ui::shell::Panel::Inspector)
        })
    };
    let before = inspector_open(&mut o);
    // End is "Toggle inspector"; the dimmed Extrude and Revolve are skipped.
    o.keys("end enter");
    assert!(o.menu_ids().is_none(), "choosing closes the menu");
    assert_ne!(inspector_open(&mut o), before, "and the command ran");
}

/// The palette replaces an open menu, and both give focus back to where it was.
#[gpui::test]
fn the_palette_closes_an_open_menu(cx: &mut TestAppContext) {
    let mut o = open_with_rows(cx);
    o.keys("shift-f10");
    assert!(o.menu_ids().is_some());
    o.keys("cmd-k");
    assert!(o.menu_ids().is_none());
    assert!(o.palette_open());
    o.keys("escape");
    assert_eq!(o.focused_region(), Some(cad_ui::shell::Region::Sidebar));
}

/// Hiding the sidebar closes its row menu, and focus goes to the viewport, not to a region that
/// is no longer drawn: commands keep working.
#[gpui::test]
fn hiding_the_sidebar_closes_its_menu_and_focus_moves_on(cx: &mut TestAppContext) {
    use cad_ui::shell::Region;
    let mut o = open_with_rows(cx);
    o.keys("shift-f10");
    o.keys("ctrl-cmd-s");
    assert!(o.menu_ids().is_none());
    assert_eq!(o.focused_region(), Some(Region::Viewport));
    o.keys("ctrl-cmd-s");
    let ws = o.ws.clone();
    let open = o.vcx.update(|w, cx| {
        ws.read(cx)
            .layout(w, cx)
            .is_open(cad_ui::shell::Panel::Sidebar)
    });
    assert!(open, "the shortcut still reaches the workspace");
}

/// Going to another window closes the menu, and focus is back on the sidebar.
#[gpui::test]
fn leaving_the_window_closes_the_row_menu(cx: &mut TestAppContext) {
    let mut o = open_with_rows(cx);
    o.keys("shift-f10");
    o.vcx.deactivate_window();
    o.vcx.run_until_parked();
    assert!(o.menu_ids().is_none());
    o.vcx.update(|w, _| w.activate_window());
    o.vcx.run_until_parked();
    assert_eq!(o.focused_region(), Some(cad_ui::shell::Region::Sidebar));
}

/// The primary row is scrolled out of sight: its menu still opens beside the sidebar.
#[gpui::test]
fn shift_f10_on_a_scrolled_away_row_keeps_the_menu_beside_the_sidebar(cx: &mut TestAppContext) {
    use cad_ui::model::{ItemIcon, TreeModel, TreeRow};
    let mut o = open_with_rows(cx);
    let ws = o.ws.clone();
    o.vcx.update(|_, cx| {
        ws.update(cx, |w, cx| {
            w.app.update(cx, |a, cx| {
                a.sidebar = crate::sidebar::SidebarState::new(TreeModel {
                    rows: (0..200)
                        .map(|i| {
                            TreeRow::leaf(format!("s-{i}"), 0, format!("S {i}"), ItemIcon::Sketch)
                        })
                        .collect(),
                    primary: None,
                });
                cx.notify();
            });
        });
    });
    o.vcx.run_until_parked();
    o.keys("home");
    assert_eq!(o.primary().as_deref(), Some("s-0"));
    o.vcx.simulate_event(gpui::ScrollEvent {
        position: gpui::point(gpui::px(120.0), gpui::px(400.0)),
        delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.0), gpui::px(-2000.0))),
        ..Default::default()
    });
    o.vcx.run_until_parked();
    o.keys("shift-f10");
    assert!(o.menu_ids().is_some());
    let top = o.vcx.debug_bounds("context-menu").expect("the menu").top();
    assert!(
        f32::from(top) >= cad_ui::tokens::TOOLBAR_HEIGHT,
        "the menu is over the title bar, at {top:?}"
    );
}

/// Every failed row, selected, hands its reason to the inspector; a healthy one hands none.
#[gpui::test]
fn selecting_a_failed_row_gives_the_inspector_its_reason(cx: &mut TestAppContext) {
    let o = open_with_rows(cx);
    let ws = o.ws.clone();
    let tree = cad_ui::model::fixtures::Fixture::Error.tree();
    let rows = tree.rows.clone();
    o.vcx.update(|_, cx| {
        ws.update(cx, |w, cx| {
            w.app.update(cx, |a, cx| {
                a.sidebar = crate::sidebar::SidebarState::new(tree);
                cx.notify();
            });
        });
    });
    o.vcx.run_until_parked();
    let mut failed = 0;
    for row in rows {
        o.vcx.update(|_, cx| {
            ws.update(cx, |w, cx| {
                let select = cad_ui::model::TreeEvent::Select {
                    key: row.key.clone(),
                    mode: cad_ui::model::SelectMode::Replace,
                };
                w.handle_tree_event(&select, cx);
            });
        });
        o.vcx.run_until_parked();
        let shown = o.vcx.read(|cx| ws.read(cx).inspector_problem(cx));
        let want = row.state.error_message().map(str::to_owned);
        failed += usize::from(want.is_some());
        assert_eq!(shown, want, "{:?}", row.key);
    }
    assert_eq!(failed, 2, "the fixture has two failed rows");
}
