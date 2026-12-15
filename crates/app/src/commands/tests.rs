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
                "Appearance > Match System, Light, Dark",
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
        ("Help", vec![]),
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
                    assert_eq!(
                        a,
                        Availability::Disabled(LATER_VERSION),
                        "`{}` in {name}",
                        c.id
                    );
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
        ("Match system", "Match System"),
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
