//! The static command table (ADR 0008 "Phase 2 seed IDs") and the GPUI actions behind it.
//!
//! The rows and bindings here must match ADR 0008's seed table and `design-system.md` §13; the
//! invariant tests in `commands::tests` check the code side, and the committed ID snapshot
//! (`crates/app/tests/command_ids.txt`) guards against renames.

use cad_ui::widgets::{self, Glyph};
use gpui::{Action, OsAction};

use super::{
    Availability, Binding, BindingSource, Category, CommandId, CommandKind, CommandSpec,
    KeyContext, LATER_VERSION, NEEDS_TEXT_FIELD,
};
use crate::app_state::AppState;

// One unit action per command (internal names; never persisted or shown). The six text-edit
// commands (`edit.undo`, `edit.redo`, `edit.cut`, `edit.copy`, `edit.paste`, `edit.select_all`)
// use gpui-component's own `input::*` actions instead (ADR 0008).
gpui::actions!(
    cad,
    [
        CommandPalette,
        Settings,
        ThemeSystem,
        ThemeLight,
        ThemeDark,
        About,
        KeyboardShortcuts,
        ToggleSidebar,
        ToggleInspector,
        ToggleTimeline,
        ZoomToFit,
        FocusNextRegion,
        FocusPrevRegion,
        NewSketch,
        Extrude,
        Revolve,
        Fillet,
        ExportStl,
        Export3mf,
    ]
);

/// IDs of removed commands. They stay reserved forever so they can't be reused with a different
/// meaning (ADR 0008).
pub const RETIRED: &[&str] = &[];

fn act<A: Action + Default>() -> Box<dyn Action> {
    Box::new(A::default())
}

fn enabled(_: &AppState) -> Availability {
    Availability::Enabled
}

fn later(_: &AppState) -> Availability {
    Availability::Disabled(LATER_VERSION)
}

/// The six commands backed by gpui-component's text-input actions: a focused text input's own
/// handler takes them, so they are enabled exactly while one has focus. Otherwise undo and redo
/// go to the document (Phase 5) and cut, copy, paste and select all to model-level editing (a
/// later phase).
fn text_input_only(state: &AppState) -> Availability {
    if state.text_input_focused {
        Availability::Enabled
    } else {
        Availability::Disabled(NEEDS_TEXT_FIELD)
    }
}

const fn bind(keys: &'static str, context: KeyContext) -> Binding {
    Binding {
        keys,
        context,
        source: BindingSource::Registry,
    }
}

/// A binding gpui-base's text input already installs in the `Input` context. Recorded, not bound.
const fn input_bind(keys: &'static str) -> Binding {
    Binding {
        keys,
        context: KeyContext::Input,
        source: BindingSource::ProvidedByInput,
    }
}

/// A row with the common defaults; fields that differ are set at the call site.
const fn row(
    id: &'static str,
    title: &'static str,
    category: Category,
    kind: CommandKind,
    action: fn() -> Box<dyn Action>,
) -> CommandSpec {
    CommandSpec {
        id: CommandId::new(id),
        aliases: &[],
        title,
        category,
        submenu: None,
        keywords: &[],
        default_binding: None,
        os_action: None,
        icon: None,
        availability: enabled,
        kind,
        action,
    }
}

const APPEARANCE: Option<&str> = Some("Appearance");

/// Every registered command, in menu order within each category.
pub static COMMANDS: &[CommandSpec] = &[
    // App (global listeners; bindings have no key context). The palette sits in View (task 2.31).
    CommandSpec {
        keywords: &["about", "version"],
        ..row(
            "app.about",
            "About cadApp",
            Category::App,
            CommandKind::Ui,
            act::<About>,
        )
    },
    CommandSpec {
        keywords: &["preferences", "options"],
        default_binding: Some(bind("cmd-,", KeyContext::Global)),
        ..row(
            "app.settings",
            "Settings…",
            Category::App,
            CommandKind::Ui,
            act::<Settings>,
        )
    },
    CommandSpec {
        icon: Some(Glyph::CommandPalette),
        keywords: &["commands", "search", "run"],
        default_binding: Some(bind("cmd-k", KeyContext::Global)),
        ..row(
            "app.command_palette",
            "Command palette",
            Category::View,
            CommandKind::Ui,
            act::<CommandPalette>,
        )
    },
    // Help. Opens the command palette, which lists every command with its shortcut (task 2.30).
    CommandSpec {
        keywords: &["keys", "hotkeys", "bindings", "keyboard"],
        ..row(
            "app.keyboard_shortcuts",
            "Keyboard shortcuts",
            Category::Help,
            CommandKind::Ui,
            act::<KeyboardShortcuts>,
        )
    },
    // Edit.
    CommandSpec {
        default_binding: Some(bind("cmd-z", KeyContext::Workspace)),
        os_action: Some(OsAction::Undo),
        availability: text_input_only,
        ..row(
            "edit.undo",
            "Undo",
            Category::Edit,
            CommandKind::Doc,
            act::<widgets::Undo>,
        )
    },
    CommandSpec {
        default_binding: Some(bind("cmd-shift-z", KeyContext::Workspace)),
        os_action: Some(OsAction::Redo),
        availability: text_input_only,
        ..row(
            "edit.redo",
            "Redo",
            Category::Edit,
            CommandKind::Doc,
            act::<widgets::Redo>,
        )
    },
    CommandSpec {
        default_binding: Some(input_bind("cmd-x")),
        availability: text_input_only,
        os_action: Some(OsAction::Cut),
        ..row(
            "edit.cut",
            "Cut",
            Category::Edit,
            CommandKind::Ui,
            act::<widgets::Cut>,
        )
    },
    // Edit > Copy stays enabled in the main window even with no text field focused: gpui-base's
    // `Root` (around every window) registers a window-wide `Copy` handler that copies selected
    // static text, so menu validation finds a handler. With nothing selected it does nothing.
    CommandSpec {
        default_binding: Some(input_bind("cmd-c")),
        availability: text_input_only,
        os_action: Some(OsAction::Copy),
        ..row(
            "edit.copy",
            "Copy",
            Category::Edit,
            CommandKind::Ui,
            act::<widgets::Copy>,
        )
    },
    CommandSpec {
        default_binding: Some(input_bind("cmd-v")),
        availability: text_input_only,
        os_action: Some(OsAction::Paste),
        ..row(
            "edit.paste",
            "Paste",
            Category::Edit,
            CommandKind::Ui,
            act::<widgets::Paste>,
        )
    },
    CommandSpec {
        default_binding: Some(input_bind("cmd-a")),
        availability: text_input_only,
        os_action: Some(OsAction::SelectAll),
        ..row(
            "edit.select_all",
            "Select all",
            Category::Edit,
            CommandKind::Ui,
            act::<widgets::SelectAll>,
        )
    },
    // View.
    CommandSpec {
        icon: Some(Glyph::SidebarToggle),
        keywords: &["panel", "history", "bodies", "show", "hide"],
        default_binding: Some(bind("ctrl-cmd-s", KeyContext::Workspace)),
        ..row(
            "view.toggle_sidebar",
            "Toggle sidebar",
            Category::View,
            CommandKind::Ui,
            act::<ToggleSidebar>,
        )
    },
    CommandSpec {
        icon: Some(Glyph::InspectorToggle),
        keywords: &["panel", "properties", "show", "hide"],
        default_binding: Some(bind("cmd-alt-i", KeyContext::Workspace)),
        ..row(
            "view.toggle_inspector",
            "Toggle inspector",
            Category::View,
            CommandKind::Ui,
            act::<ToggleInspector>,
        )
    },
    CommandSpec {
        keywords: &["panel", "history", "show", "hide"],
        ..row(
            "view.toggle_timeline",
            "Toggle timeline",
            Category::View,
            CommandKind::Ui,
            act::<ToggleTimeline>,
        )
    },
    CommandSpec {
        keywords: &["camera", "frame", "fit", "view all"],
        // Workspace, not Viewport: Zoom to fit works wherever focus is in the main window
        // (sidebar, inspector, toolbar), and the workspace routes it to the viewport. No text
        // input binds cmd-0, so typing is unaffected (task 2.31, ADR 0008 note).
        default_binding: Some(bind("cmd-0", KeyContext::Workspace)),
        ..row(
            "view.zoom_to_fit",
            "Zoom to fit",
            Category::View,
            CommandKind::Ui,
            act::<ZoomToFit>,
        )
    },
    // View > Appearance (global listeners; also in the palette and the Settings window).
    CommandSpec {
        submenu: APPEARANCE,
        keywords: &["theme", "appearance", "automatic", "system"],
        icon: Some(Glyph::System),
        ..row(
            "app.theme_system",
            "Match system",
            Category::View,
            CommandKind::Ui,
            act::<ThemeSystem>,
        )
    },
    CommandSpec {
        submenu: APPEARANCE,
        keywords: &["theme", "appearance", "light mode"],
        icon: Some(Glyph::Light),
        ..row(
            "app.theme_light",
            "Light",
            Category::View,
            CommandKind::Ui,
            act::<ThemeLight>,
        )
    },
    CommandSpec {
        submenu: APPEARANCE,
        keywords: &["theme", "appearance", "dark mode"],
        icon: Some(Glyph::Dark),
        ..row(
            "app.theme_dark",
            "Dark",
            Category::View,
            CommandKind::Ui,
            act::<ThemeDark>,
        )
    },
    // Window.
    CommandSpec {
        keywords: &["focus", "panel", "region"],
        default_binding: Some(bind("f6", KeyContext::Workspace)),
        ..row(
            "window.focus_next_region",
            "Focus next region",
            Category::Window,
            CommandKind::Ui,
            act::<FocusNextRegion>,
        )
    },
    CommandSpec {
        keywords: &["focus", "panel", "region"],
        default_binding: Some(bind("shift-f6", KeyContext::Workspace)),
        ..row(
            "window.focus_prev_region",
            "Focus previous region",
            Category::Window,
            CommandKind::Ui,
            act::<FocusPrevRegion>,
        )
    },
    // Modeling (palette only, disabled until their phases).
    CommandSpec {
        keywords: &["draw", "2d", "profile"],
        icon: Some(Glyph::Sketch),
        availability: later,
        ..row(
            "sketch.new",
            "New sketch",
            Category::None,
            CommandKind::Doc,
            act::<NewSketch>,
        )
    },
    CommandSpec {
        keywords: &["pull", "extend", "solid"],
        icon: Some(Glyph::Extrude),
        availability: later,
        ..row(
            "feature.extrude",
            "Extrude",
            Category::None,
            CommandKind::Doc,
            act::<Extrude>,
        )
    },
    CommandSpec {
        icon: Some(Glyph::Revolve),
        keywords: &["rotate", "lathe", "solid"],
        availability: later,
        ..row(
            "feature.revolve",
            "Revolve",
            Category::None,
            CommandKind::Doc,
            act::<Revolve>,
        )
    },
    CommandSpec {
        icon: Some(Glyph::Fillet),
        keywords: &["round", "edge", "radius"],
        availability: later,
        ..row(
            "feature.fillet",
            "Fillet",
            Category::None,
            CommandKind::Doc,
            act::<Fillet>,
        )
    },
    CommandSpec {
        icon: Some(Glyph::Export),
        keywords: &["export", "save", "mesh", "print", "slicer"],
        availability: later,
        ..row(
            "export.stl",
            "Export as STL…",
            Category::None,
            CommandKind::Doc,
            act::<ExportStl>,
        )
    },
    CommandSpec {
        keywords: &["export", "save", "print", "slicer"],
        availability: later,
        ..row(
            "export.3mf",
            "Export as 3MF…",
            Category::None,
            CommandKind::Doc,
            act::<Export3mf>,
        )
    },
];
