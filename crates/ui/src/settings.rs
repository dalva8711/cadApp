//! The Settings window's content (design-system.md section 10.12; task 2.34): one page,
//! "Appearance" (the accessible name of the group; there is no visible heading, as the window is
//! already titled "Settings"), with a Theme row (a segmented control: System, Light, Dark) and a
//! read-only Units row ("Millimeters"). A help line under the Theme label says what System means.
//!
//! **Why not gpui-component's `setting` pages.** They bring a sidebar with a search field, their
//! own theme keys and no accessibility roles, which is more than one page needs and not our
//! design system. This view is built from our own rows, the segmented control and tokens only.
//!
//! **Controlled.** The view shows the choice it was given ([`SettingsView::set_look`]) and
//! reports a pick as [`SettingsEvent::Theme`]. It also shows the pick at once (the owner then
//! confirms it through `set_look`), so the thumb never lags behind the click. It never touches
//! the settings store or the theme itself; the owner does (`cad-app`).
//!
//! **Layout.** A fixed [`WINDOW_WIDTH`] by [`WINDOW_HEIGHT`] page on `surface.window`: a card on
//! `surface.raised` at `space.6` from the edges with one row per setting (label left, control
//! right, a hairline between); the Theme row is taller for its help line. Always opaque: a
//! Settings window has no sidebar to blur.
//!
//! **Accessibility.** The page is a group named "Appearance"; the Theme control is a radio
//! group named "Theme"; the help line is a label; the Units row reads "Units, Millimeters".

use gpui::{
    App, Context, EventEmitter, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window, div, prelude::FluentBuilder as _, px,
};

use crate::segmented::{Segment, SegmentedControl};
use crate::theme::{Colors, TypeStyle as _};
use crate::tokens;

/// Width of the Settings window's content, in points.
pub const WINDOW_WIDTH: f32 = 480.0;
/// Height of the Settings window's content, in points: [`NATURAL_HEIGHT`] rounded up to the 4 pt
/// grid (a test keeps the two in step).
pub const WINDOW_HEIGHT: f32 = 164.0;
/// The page's height from its layout: padding, the card (two rows and at most 1 pt of
/// hairline), padding.
pub const NATURAL_HEIGHT: f32 =
    tokens::SPACE_6 + THEME_ROW_HEIGHT + 1.0 + ROW_HEIGHT + tokens::SPACE_6;
/// Height of the Theme row: its label, `space.0.5`, its help line, and `space.3` above and below.
pub const THEME_ROW_HEIGHT: f32 =
    tokens::TYPE_BODY.line + tokens::SPACE_0_5 + tokens::TYPE_FOOTNOTE.line + 2.0 * tokens::SPACE_3;
/// Height of a one-line settings row: a regular control plus `space.3` above and below.
pub const ROW_HEIGHT: f32 = tokens::SIZE_CONTROL_REGULAR + 2.0 * tokens::SPACE_3;

/// The accessible name of the page's group (there is no visible title).
pub const PAGE_TITLE: &str = "Appearance";
/// The Theme row's label (and the radio group's accessible name).
pub const THEME_LABEL: &str = "Theme";
/// The Units row's label.
pub const UNITS_LABEL: &str = "Units";
/// The Units row's value: millimeters is the only unit (ADR 0009), shown read-only.
pub const UNITS_VALUE: &str = "Millimeters";
/// What the Theme row's System choice means, shown under its label.
pub const THEME_HELP: &str = "System follows your Mac.";

/// Debug selectors of the page's parts (tests measure them).
pub const SELECTOR_CARD: &str = "settings-card";
/// Debug selector of the Theme row.
pub const SELECTOR_THEME_ROW: &str = "settings-row-theme";
/// Debug selector of the Units row.
pub const SELECTOR_UNITS_ROW: &str = "settings-row-units";
/// Debug selector of the Theme row's help line.
pub const SELECTOR_THEME_HELP: &str = "settings-theme-help";

/// The appearance the user chose. `cad-app` maps it to its own preference type.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeChoice {
    /// Follow the Mac's appearance.
    #[default]
    System,
    /// Always light.
    Light,
    /// Always dark.
    Dark,
}

impl ThemeChoice {
    /// The choices in segment order.
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    /// The segment's label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }

    /// The segment index of this choice.
    #[must_use]
    pub fn index(self) -> usize {
        match self {
            Self::System => 0,
            Self::Light => 1,
            Self::Dark => 2,
        }
    }

    /// The choice at segment `index`, or `None` past the end.
    #[must_use]
    pub fn from_index(index: usize) -> Option<Self> {
        Self::ALL.get(index).copied()
    }
}

/// What the Settings view reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsEvent {
    /// The user picked a theme (by click or arrow key). Emitted once per change.
    Theme(ThemeChoice),
}

/// The Settings page.
pub struct SettingsView {
    colors: Colors,
    theme: ThemeChoice,
    /// The page itself: it holds focus when the window opens, so Tab has a place to start from.
    focus: FocusHandle,
}

impl EventEmitter<SettingsEvent> for SettingsView {}

impl SettingsView {
    /// A page in `colors` with `theme` chosen.
    #[must_use]
    pub fn new(colors: Colors, theme: ThemeChoice, cx: &mut Context<Self>) -> Self {
        Self {
            colors,
            theme,
            focus: cx.focus_handle(),
        }
    }

    /// The page's own focus handle. Focus it when the window opens (not a control), so the first
    /// Tab reaches the Theme control.
    #[must_use]
    pub fn page_focus(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// The theme the page shows as chosen.
    #[must_use]
    pub fn theme(&self) -> ThemeChoice {
        self.theme
    }

    /// The colours the page is drawn in.
    #[must_use]
    pub fn colors(&self) -> &Colors {
        &self.colors
    }

    /// Shows `theme` as chosen, in `colors`. Cheap when nothing changed.
    pub fn set_look(&mut self, theme: ThemeChoice, colors: Colors, cx: &mut Context<Self>) {
        if self.theme != theme || self.colors != colors {
            self.theme = theme;
            self.colors = colors;
            cx.notify();
        }
    }

    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(choice) = ThemeChoice::from_index(index) else {
            return;
        };
        if choice == self.theme {
            return;
        }
        self.theme = choice;
        cx.emit(SettingsEvent::Theme(choice));
        cx.notify();
    }
}

impl Render for SettingsView {
    #[allow(clippy::too_many_lines)]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.colors;
        let hairline = px(1.0 / window.scale_factor().max(1.0));
        let weak = cx.entity().downgrade();
        let control = SegmentedControl::new(
            "settings-theme",
            THEME_LABEL,
            ThemeChoice::ALL
                .iter()
                .map(|t| Segment::text(t.label()))
                .collect(),
            self.theme.index(),
            c,
        )
        .on_change(move |index, _: &mut Window, cx: &mut App| {
            let _ = weak.update(cx, |this, cx| this.choose(index, cx));
        });

        let row = |selector: &'static str, label: &'static str, help: Option<&'static str>| {
            div()
                .debug_selector(move || selector.to_owned())
                .flex()
                .items_center()
                .justify_between()
                .gap(px(tokens::SPACE_4))
                .h(px(if help.is_some() {
                    THEME_ROW_HEIGHT
                } else {
                    ROW_HEIGHT
                }))
                .px(px(tokens::SPACE_4))
                .child(
                    div()
                        .type_step(tokens::TYPE_BODY)
                        .line_height(px(tokens::TYPE_BODY.line))
                        // The control keeps its size; the label column gives way.
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(tokens::SPACE_0_5))
                        .text_color(c.text_primary)
                        .child(label)
                        .when_some(help, |d, help| {
                            d.child(
                                div()
                                    .id(SELECTOR_THEME_HELP)
                                    .debug_selector(|| SELECTOR_THEME_HELP.to_owned())
                                    .role(Role::Label)
                                    .aria_label(help)
                                    .type_step(tokens::TYPE_FOOTNOTE)
                                    .line_height(px(tokens::TYPE_FOOTNOTE.line))
                                    .text_color(c.text_secondary)
                                    .truncate()
                                    .child(help),
                            )
                        }),
                )
        };
        let theme_row = row(SELECTOR_THEME_ROW, THEME_LABEL, Some(THEME_HELP)).child(control);
        let units_row = row(SELECTOR_UNITS_ROW, UNITS_LABEL, None).child(
            div()
                .id("settings-units-value")
                .role(Role::Label)
                .aria_label(SharedString::from(format!("{UNITS_LABEL}, {UNITS_VALUE}")))
                .type_step(tokens::TYPE_BODY)
                .line_height(px(tokens::TYPE_BODY.line))
                .text_color(c.text_secondary)
                .child(UNITS_VALUE),
        );
        let divider = div()
            .h(hairline)
            .mx(px(tokens::SPACE_4))
            .bg(c.border_hairline);

        div()
            .id("settings-page")
            .track_focus(&self.focus)
            // Without gpui-component's `Root` (a Settings window has no text field, so its
            // window-wide Copy handler would only mislead the Edit menu) Tab is ours.
            .on_key_down(|event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let k = &event.keystroke;
                if k.key == "tab"
                    && !(k.modifiers.platform || k.modifiers.alt || k.modifiers.control)
                {
                    if k.modifiers.shift {
                        window.focus_prev(cx);
                    } else {
                        window.focus_next(cx);
                    }
                    cx.stop_propagation();
                }
            })
            .role(Role::Group)
            .aria_label(PAGE_TITLE)
            .size_full()
            .flex()
            .flex_col()
            .p(px(tokens::SPACE_6))
            .bg(c.surface_window)
            .font_family(".SystemUIFont")
            .type_step(tokens::TYPE_BODY)
            .text_color(c.text_primary)
            .child(
                div()
                    .debug_selector(|| SELECTOR_CARD.to_owned())
                    .flex()
                    .flex_col()
                    .rounded(px(tokens::RADIUS_CARD))
                    .bg(c.surface_raised)
                    .child(theme_row)
                    .child(divider)
                    .child(units_row),
            )
    }
}
