//! Thin wrappers between the screens and `gpui-component` (ADR 0002, "Churn and size"; ADR 0007).
//! This is the only module in the workspace that names `gpui_component`, `gpui_base` or
//! `gpui_kit_assets`, so an upstream API break touches only this module.

use gpui::{
    Action, AnyView, App, IntoElement, ParentElement, SharedString, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_component::{Icon, kbd::Kbd, tooltip::Tooltip};
use gpui_kit_assets::IconName;

use crate::theme::{Colors, TypeStyle as _};
use crate::tokens;

/// The window root every window's content must sit under (it hosts the component library's
/// overlays, such as tooltips and popovers).
pub use gpui_component::Root;

/// The text-input edit actions. The command registry backs `edit.undo`, `edit.redo`, `edit.cut`,
/// `edit.copy`, `edit.paste` and `edit.select_all` with these types (ADR 0008), so a focused text
/// field's own handler takes them (and the menu item is enabled exactly then); the document's
/// handler (Phase 5) takes undo and redo otherwise.
pub use gpui_component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};

/// The single-line text input's state and events (the engine under `NumberField`, task 2.25).
/// Only the state type and its events cross the seam; the element is built by [`text_core`].
pub use gpui_component::input::{InputEvent, InputState};

/// The input engine's key actions that a field with its own meaning for those keys takes first
/// (the numeric field steps on Up and Down, and reverts on Escape).
pub mod actions {
    pub use gpui_base::actions::{SelectDown, SelectUp};
    pub use gpui_base::input::{AddCursorAbove, AddCursorBelow};
    pub use gpui_component::input::{Escape, MoveDown, MoveUp};
}

/// Component-library items the rest of `cad-ui` maps onto (for example `theme`), kept behind this
/// module so `gpui_component` is named in one place.
pub(crate) mod component {
    pub(crate) use gpui_component::{ActiveTheme, Theme, ThemeColor, ThemeMode};
}

gpui_kit_assets::icon_assets!(
    ExtraIcons,
    [
        MousePointer2,
        PencilLine,
        ArrowUpFromLine,
        Box,
        Sun,
        Moon,
        SunMoon,
        Folder,
        Layers,
        ChevronRight,
        ChevronDown,
        TriangleAlert,
        Sparkles,
        EyeOff,
        Axis3d,
        Combine,
        CircleDot,
        SquareDashed,
        TriangleRight,
        PanelLeft,
        PanelRight,
        Command,
        Rotate3d,
        SquareRoundCorner,
        Share,
        Info,
        CircleCheck,
        OctagonX,
        X
    ]
);

/// Icons the app uses, so screens don't name the asset crate either.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Glyph {
    /// The select tool (pointer).
    Select,
    /// The sketch tool.
    Sketch,
    /// The extrude feature.
    Extrude,
    /// A solid body.
    Body,
    /// The light appearance.
    Light,
    /// The dark appearance.
    Dark,
    /// Follow the system appearance.
    System,
    /// A grouping folder.
    Folder,
    /// A generic feature (a stack of layers).
    Layers,
    /// Disclosure arrow, collapsed.
    ChevronRight,
    /// Disclosure arrow, expanded.
    ChevronDown,
    /// A feature that failed to build (a warning triangle).
    Error,
    /// Made by the Claude agent (sparkles).
    AiMade,
    /// Suppressed: turned off by the user (an eye with a slash).
    Suppressed,
    /// The origin (three axes).
    Origin,
    /// A boolean (combine) feature.
    Boolean,
    /// A hole feature.
    Hole,
    /// A reference plane.
    Plane,
    /// A chamfer feature (a cut corner: a right triangle; Lucide has no closer icon).
    Chamfer,
    /// The sidebar toggle.
    SidebarToggle,
    /// The inspector toggle.
    InspectorToggle,
    /// The command palette.
    CommandPalette,
    /// The revolve feature.
    Revolve,
    /// The fillet feature.
    Fillet,
    /// Export to a file for the slicer.
    Export,
    /// A magnifying glass (search fields).
    Search,
    /// An information toast (a circled i).
    Info,
    /// A success toast (a circled check).
    Success,
    /// A warning toast (a warning triangle).
    Warning,
    /// A failure toast (an octagon with a cross; a different outline from the warning).
    Failure,
    /// Close or dismiss (a cross).
    Close,
}

impl Glyph {
    fn icon(self) -> IconName {
        match self {
            Self::Select => IconName::MousePointer2,
            Self::Sketch => IconName::PencilLine,
            Self::Extrude => IconName::ArrowUpFromLine,
            Self::Body => IconName::Box,
            Self::Light => IconName::Sun,
            Self::Dark => IconName::Moon,
            Self::System => IconName::SunMoon,
            Self::Folder => IconName::Folder,
            Self::Layers => IconName::Layers,
            Self::ChevronRight => IconName::ChevronRight,
            Self::ChevronDown => IconName::ChevronDown,
            Self::Error | Self::Warning => IconName::TriangleAlert,
            Self::AiMade => IconName::Sparkles,
            Self::Suppressed => IconName::EyeOff,
            Self::Origin => IconName::Axis3d,
            Self::Boolean => IconName::Combine,
            Self::Hole => IconName::CircleDot,
            Self::Plane => IconName::SquareDashed,
            Self::Chamfer => IconName::TriangleRight,
            Self::SidebarToggle => IconName::PanelLeft,
            Self::InspectorToggle => IconName::PanelRight,
            Self::CommandPalette => IconName::Command,
            Self::Revolve => IconName::Rotate3d,
            Self::Fillet => IconName::SquareRoundCorner,
            Self::Export => IconName::Share,
            Self::Search => IconName::Search,
            Self::Info => IconName::Info,
            Self::Success => IconName::CircleCheck,
            Self::Failure => IconName::OctagonX,
            Self::Close => IconName::X,
        }
    }
}

/// The asset source: the app's icon subset first, then the full set.
pub struct AppAssets;

impl gpui::AssetSource for AppAssets {
    fn load(&self, path: &str) -> gpui::Result<Option<std::borrow::Cow<'static, [u8]>>> {
        if let Some(bytes) = ExtraIcons.load(path)? {
            return Ok(Some(bytes));
        }
        gpui_kit_assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        let mut all = gpui_kit_assets::Assets.list(path)?;
        all.extend(ExtraIcons.list(path)?);
        all.sort();
        all.dedup();
        Ok(all)
    }
}

/// Initialise the component library. Call once at startup.
pub fn init(cx: &mut gpui::App) {
    gpui_component::init(cx);
    crate::palette::bind_keys(cx);
    crate::menu::bind_keys(cx);
}

/// The text of the live key binding of `action`, such as `⌃⌘S`, read from the app's keymap (so
/// a future user override shows correctly). `None` when the action has no binding. Several
/// keystrokes are separated by a space.
#[must_use]
pub fn shortcut_for_action(action: &dyn Action, cx: &App) -> Option<SharedString> {
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    // For display the last binding added takes precedence.
    let binding = keymap.bindings_for_action(action).next_back()?;
    let text = binding
        .keystrokes()
        .iter()
        .map(|k| Kbd::format(k.inner()))
        .collect::<Vec<_>>()
        .join(" ");
    (!text.is_empty()).then(|| SharedString::from(text))
}

/// A tooltip: the control's name, its shortcut (when it has one) at the trailing edge, and, for a
/// dimmed control, the reason on a second line.
pub fn tooltip(
    colors: Colors,
    label: SharedString,
    shortcut: Option<SharedString>,
    note: Option<SharedString>,
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    Tooltip::element(move |_, _| {
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_0_5))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_3))
                    .type_step(tokens::TYPE_FOOTNOTE)
                    .text_color(colors.text_primary)
                    .child(label.clone())
                    .when_some(shortcut.clone(), |d, keys| {
                        d.child(
                            div()
                                .type_step(tokens::TYPE_FOOTNOTE)
                                .text_color(colors.text_secondary)
                                .child(keys),
                        )
                    }),
            )
            .when_some(note.clone(), |d, note| {
                d.child(
                    div()
                        .type_step(tokens::TYPE_CAPTION)
                        .text_color(colors.text_secondary)
                        .child(note),
                )
            })
    })
    .build(window, cx)
}

/// A new single-line input state (text engine, caret, selection, undo) for a field of our own.
pub fn new_input_state(window: &mut Window, cx: &mut gpui::Context<InputState>) -> InputState {
    InputState::new(window, cx)
}

/// A new single-line input state that shows `placeholder` while empty (a search field).
pub fn new_search_state(
    placeholder: &'static str,
    window: &mut Window,
    cx: &mut gpui::Context<InputState>,
) -> InputState {
    InputState::new(window, cx).placeholder(placeholder)
}

/// The bare text element of an input: no frame, border, fill, padding or focus ring (the owner
/// draws those from tokens). `label` is its accessibility name; `read_only` keeps the caret and
/// copying but refuses edits. Style it like any element (color, type step, alignment).
#[must_use]
pub fn text_core(
    state: &gpui::Entity<InputState>,
    label: SharedString,
    read_only: bool,
    disabled: bool,
) -> impl gpui::Styled + IntoElement {
    gpui_component::input::Input::new(state)
        .appearance(false)
        .bordered(false)
        .focus_bordered(false)
        .aria_label(label)
        .readonly(read_only)
        .disabled(disabled)
        .p_0()
}

/// Text that is shown and announced by assistive technology whenever it changes (polite, or
/// assertive for an error that blocks the task). Give it a stable `id`.
#[must_use]
pub fn live_region(
    id: impl Into<gpui::ElementId>,
    text: impl Into<SharedString>,
    assertive: bool,
) -> impl gpui::Styled + IntoElement {
    let region = gpui_component::live_region::LiveRegion::new(id, text);
    if assertive {
        region.assertive()
    } else {
        region
    }
}

/// An icon element for tree rows and the like.
#[must_use]
pub fn glyph(glyph: Glyph, size: f32) -> impl IntoElement {
    div().child(Icon::new(glyph.icon()).size(px(size)))
}
