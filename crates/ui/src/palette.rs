//! The command palette (design-system.md section 10.11; task 2.30): a Spotlight-style overlay
//! with a search field over a ranked list of commands.
//!
//! **Built from the input engine plus our own list, not the stock `command` component.**
//! `gpui-component` 0.13 ships a `command` palette (`CommandState`, about 2,800 lines), but it
//! draws with its own theme keys, ranks its own way, has no slot for a disabled command's reason
//! and exposes no accessibility roles. We keep the part that is hard to get right (the text
//! engine: caret, selection, IME, paste) through [`widgets::text_core`], as the number field does,
//! and draw the rest from tokens. Ranking is the pure [`rank`] module.
//!
//! The palette knows nothing about the command registry: the owner hands it [`PaletteItem`]s
//! (title, keywords, group, glyph, shortcut text, and the reason a command can't run) and gets
//! a [`PaletteEvent`] back. It draws the scrim and the panel and closes nothing itself: the owner
//! removes it on [`PaletteEvent::Dismiss`] or [`PaletteEvent::Run`].
//!
//! - **Keys:** Up and Down move the highlight (skipping rows that can't run, wrapping at the
//!   ends), Return runs the highlighted row and Escape dismisses; these are taken in the capture
//!   phase, so the text engine never sees them. Tab and Shift-Tab are swallowed by a binding in
//!   the `CommandPalette` key context (`bind_keys`), because bindings run before key listeners.
//!   The owner must also stop its own region cycling (F6) while the palette is open.
//! - **Mouse:** moving over a row highlights it, a click runs it, a click on the scrim dismisses.
//!   A click on a dimmed row does nothing.
//! - **Empty query:** every command in the owner's order. **No match:** "No commands match".
//! - **Motion:** the overlay fades in and rises 4 pt over `motion.base` (instant under Reduce
//!   Motion). It closes without animation.
//! - **Accessibility:** a labelled `Dialog` holding the search field and a labelled `ListBox`
//!   of `ListBoxOption`s with the highlighted one `selected`, its group, shortcut or reason as
//!   the description. GPUI can only report an active descendant below the focused node, and the
//!   focused search field is not an ancestor of the list, so a polite live region says how many
//!   commands match and which one is highlighted instead (a11y-gaps.md).

pub mod rank;

gpui::actions!(
    cad_palette,
    [
        /// Tab or Shift-Tab pressed in the palette: does nothing, so focus stays.
        SwallowTab
    ]
);

/// The key context of the palette panel.
const CONTEXT: &str = "CommandPalette";

/// Binds Tab and Shift-Tab to a do-nothing action in the palette's key context. The window root
/// binds Tab to move focus, and bindings run before key listeners, so the only way to keep focus
/// in the palette is a deeper binding that takes the key first. Called by [`widgets::init`].
pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        gpui::KeyBinding::new("tab", SwallowTab, Some(CONTEXT)),
        gpui::KeyBinding::new("shift-tab", SwallowTab, Some(CONTEXT)),
    ]);
}

use gpui::{
    AnimationExt as _, App, AppContext as _, Bounds, Context, Entity, EventEmitter, FocusHandle,
    Focusable, InteractiveElement, IntoElement, MouseButton, ParentElement, Render, Role,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, canvas,
    div, fill, point, prelude::FluentBuilder as _, px, size,
};

use crate::motion::MotionExt as _;
use crate::theme::{self, Colors, TypeStyle as _};
use crate::tokens;
use crate::widgets::{self, Glyph, InputEvent, InputState};

/// Panel width (section 10.11).
pub const WIDTH: f32 = 560.0;
/// Gap between the top of the window and the panel.
pub const TOP: f32 = 80.0;
/// Height of a result row (`size.control.large`).
pub const ROW_HEIGHT: f32 = tokens::SIZE_CONTROL_LARGE;
/// Width of the scroll thumb.
pub const THUMB_WIDTH: f32 = tokens::SPACE_1;
/// The shortest the scroll thumb gets.
pub const THUMB_MIN: f32 = tokens::SPACE_6;

/// Top and height of the scroll thumb in a view `view` tall over `content`, scrolled down by
/// `scrolled`; `None` when everything fits.
#[must_use]
pub fn scroll_thumb(view: f32, content: f32, scrolled: f32) -> Option<(f32, f32)> {
    let hidden = content - view;
    if view <= 0.0 || hidden < 0.5 {
        return None;
    }
    let height = (view * view / content).max(THUMB_MIN).min(view);
    let t = (scrolled / hidden).clamp(0.0, 1.0);
    Some((t * (view - height), height))
}

/// The list shows this many whole rows before it scrolls.
pub const VISIBLE_ROWS: f32 = 8.0;
/// Width of the group column of a row that can run.
pub const GROUP_COLUMN: f32 = 88.0;
/// Width of the shortcut column (the widest chip, ⌃⌥⇧⌘ with a letter, fits).
pub const KEYS_COLUMN: f32 = 72.0;
/// The widest a dimmed row's reason may grow.
pub const REASON_MAX_WIDTH: f32 = 200.0;
/// How far the panel rises while it fades in.
pub const RISE: f32 = tokens::SPACE_1;
/// The search field's placeholder.
pub const PLACEHOLDER: &str = "Search commands";
/// Shown when nothing matches.
pub const EMPTY_TEXT: &str = "No commands match";
/// The accessible name of the dialog.
pub const DIALOG_LABEL: &str = "Command palette";
/// The accessible name of the search field.
pub const FIELD_LABEL: &str = "Search commands";
/// The accessible name of the list.
pub const LIST_LABEL: &str = "Commands";

/// One command row, as the owner describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteItem {
    /// Stable identifier, handed back in [`PaletteEvent::Run`].
    pub id: SharedString,
    /// The row text and its accessible name.
    pub title: SharedString,
    /// Extra search terms.
    pub keywords: Vec<SharedString>,
    /// A short category shown at the trailing edge ("Appearance", "View").
    pub group: SharedString,
    /// The row's icon.
    pub glyph: Option<Glyph>,
    /// The shortcut, already formatted ("⌘K").
    pub shortcut: Option<SharedString>,
    /// Why the command can't run now. A dimmed row shows this instead of its group.
    pub unavailable: Option<SharedString>,
}

impl PaletteItem {
    /// A row that can run.
    #[must_use]
    pub fn new(
        id: impl Into<SharedString>,
        title: impl Into<SharedString>,
        group: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            keywords: Vec::new(),
            group: group.into(),
            glyph: None,
            shortcut: None,
            unavailable: None,
        }
    }

    /// Whether the row can run.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.unavailable.is_none()
    }
}

/// What the palette tells its owner.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum PaletteEvent {
    /// The user chose the command with this ID.
    Run(SharedString),
    /// The user asked to close it (Escape, or a click outside).
    Dismiss,
}

/// A direction of travel through the rows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    /// Up.
    Prev,
    /// Down.
    Next,
}

/// The row a [`Step`] from `from` lands on: the neighbouring row that can run, wrapping at the
/// ends. With no highlight, Next lands on the first runnable row and Prev on the last. `None` if
/// no row can run. Pure.
#[must_use]
pub fn step(enabled: &[bool], from: Option<usize>, direction: Step) -> Option<usize> {
    let n = enabled.len();
    if n == 0 || !enabled.iter().any(|e| *e) {
        return None;
    }
    let start = match (from, direction) {
        (Some(i), _) if i < n => i,
        (_, Step::Next) => n - 1,
        (_, Step::Prev) => 0,
    };
    (1..=n)
        .map(|k| match direction {
            Step::Next => (start + k) % n,
            Step::Prev => (start + n - k % n) % n,
        })
        .find(|i| enabled.get(*i).copied().unwrap_or(false))
}

/// The row to highlight when the results change: the first one that can run.
#[must_use]
pub fn first_enabled(enabled: &[bool]) -> Option<usize> {
    enabled.iter().position(|e| *e)
}

/// What the live region says: how many commands match and which one is highlighted.
#[must_use]
pub fn announcement(count: usize, highlighted: Option<&str>) -> String {
    match (count, highlighted) {
        (0, _) => EMPTY_TEXT.to_owned(),
        (1, Some(t)) => format!("1 command, {t}"),
        (1, None) => "1 command".to_owned(),
        (n, Some(t)) => format!("{n} commands, {t}"),
        (n, None) => format!("{n} commands"),
    }
}

/// The palette view. Create it with `cx.new(|cx| CommandPalette::new(..))`, subscribe to
/// [`PaletteEvent`], and render it as the last child of the window's content.
pub struct CommandPalette {
    items: Vec<PaletteItem>,
    colors: Colors,
    input: Entity<InputState>,
    query: String,
    /// Indices into `items`, best first.
    results: Vec<usize>,
    /// The highlighted row (a position in `results`).
    selected: Option<usize>,
    scroll: ScrollHandle,
    scroll_to_selected: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<PaletteEvent> for CommandPalette {}

impl CommandPalette {
    /// A palette over `items` (in their natural order, which is also the order of ties).
    pub fn new(
        items: Vec<PaletteItem>,
        colors: Colors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| widgets::new_search_state(PLACEHOLDER, window, cx));
        let subscriptions = vec![cx.subscribe_in(&input, window, Self::on_input_event)];
        let mut this = Self {
            items,
            colors,
            input,
            query: String::new(),
            results: Vec::new(),
            selected: None,
            scroll: ScrollHandle::new(),
            scroll_to_selected: false,
            _subscriptions: subscriptions,
        };
        this.refilter();
        this
    }

    /// Puts the caret in the search field.
    pub fn focus_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |state, cx| state.focus(window, cx));
    }

    /// The search field's focus handle.
    #[must_use]
    pub fn input_focus(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }

    /// Switches the semantic colors (a theme change while the palette is open).
    pub fn set_colors(&mut self, colors: Colors, cx: &mut Context<Self>) {
        self.colors = colors;
        cx.notify();
    }

    /// Replaces what the palette lists, keeping the query (a command became available).
    pub fn set_items(&mut self, items: Vec<PaletteItem>, cx: &mut Context<Self>) {
        if self.items != items {
            self.items = items;
            self.refilter();
            cx.notify();
        }
    }

    /// Replaces the search text (the owner restoring a query, and tests).
    pub fn set_query(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |state, cx| state.set_value(text.to_owned(), window, cx));
        if self.query != text {
            text.clone_into(&mut self.query);
            self.refilter();
        }
        cx.notify();
    }

    /// The text in the search field.
    #[must_use]
    pub fn query(&self) -> &str {
        &self.query
    }

    /// The IDs of the rows shown, in order.
    #[must_use]
    pub fn visible_ids(&self) -> Vec<SharedString> {
        self.results
            .iter()
            .filter_map(|&i| self.items.get(i))
            .map(|item| item.id.clone())
            .collect()
    }

    /// The ID of the highlighted row.
    #[must_use]
    pub fn selected_id(&self) -> Option<SharedString> {
        self.selected_item().map(|item| item.id.clone())
    }

    fn selected_item(&self) -> Option<&PaletteItem> {
        self.selected
            .and_then(|p| self.results.get(p))
            .and_then(|&i| self.items.get(i))
    }

    fn enabled_flags(&self) -> Vec<bool> {
        self.results
            .iter()
            .map(|&i| self.items.get(i).is_some_and(PaletteItem::enabled))
            .collect()
    }

    /// Recomputes the results for the current query and highlights the first runnable one.
    fn refilter(&mut self) {
        let keywords: Vec<Vec<&str>> = self
            .items
            .iter()
            .map(|item| item.keywords.iter().map(SharedString::as_ref).collect())
            .collect();
        let entries: Vec<rank::Entry<'_>> = self
            .items
            .iter()
            .zip(&keywords)
            .map(|(item, kw)| rank::Entry {
                title: item.title.as_ref(),
                keywords: kw,
            })
            .collect();
        self.results = rank::rank(&self.query, &entries);
        self.selected = first_enabled(&self.enabled_flags());
        self.scroll_to_selected = true;
    }

    fn on_input_event(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(event, InputEvent::Change) {
            let text = self.input.read(cx).value().to_string();
            if text != self.query {
                self.query = text;
                self.refilter();
                cx.notify();
            }
        }
    }

    /// Moves the highlight one runnable row up or down.
    pub fn move_selection(&mut self, direction: Step, cx: &mut Context<Self>) {
        let next = step(&self.enabled_flags(), self.selected, direction);
        if next.is_some() && next != self.selected {
            self.selected = next;
            self.scroll_to_selected = true;
            cx.notify();
        }
    }

    /// Runs the highlighted row. Nothing happens if no row can run.
    pub fn run_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(item) = self.selected_item().filter(|i| i.enabled()) {
            let id = item.id.clone();
            cx.emit(PaletteEvent::Run(id));
        }
    }

    /// Runs the row at `position` in the results, if it can run.
    fn run_at(&mut self, position: usize, cx: &mut Context<Self>) {
        let item = self
            .results
            .get(position)
            .and_then(|&i| self.items.get(i))
            .filter(|i| i.enabled());
        if let Some(item) = item {
            let id = item.id.clone();
            self.selected = Some(position);
            cx.emit(PaletteEvent::Run(id));
        }
    }

    fn hover(&mut self, position: usize, cx: &mut Context<Self>) {
        let runnable = self
            .results
            .get(position)
            .and_then(|&i| self.items.get(i))
            .is_some_and(PaletteItem::enabled);
        if runnable && self.selected != Some(position) {
            self.selected = Some(position);
            cx.notify();
        }
    }

    /// Asks the owner to close the palette.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        cx.emit(PaletteEvent::Dismiss);
    }
}

impl Focusable for CommandPalette {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input_focus(cx)
    }
}

/// The keycap-style chip that holds a shortcut.
fn shortcut_chip(colors: &Colors, text: SharedString) -> impl IntoElement {
    div()
        .flex_none()
        .h(px(tokens::SIZE_CONTROL_MINI))
        .min_w(px(tokens::SIZE_CONTROL_MINI))
        .px(px(tokens::SPACE_2))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(tokens::RADIUS_CONTROL))
        .bg(colors.control_fill)
        .type_step(tokens::TYPE_FOOTNOTE)
        .text_color(colors.text_secondary)
        .child(text)
}

impl CommandPalette {
    fn row(
        &self,
        position: usize,
        item: &PaletteItem,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let c = self.colors;
        let selected = self.selected == Some(position);
        let enabled = item.enabled();
        let title_color = if enabled {
            c.text_primary
        } else {
            c.text_disabled
        };
        let description = match (&item.unavailable, &item.shortcut) {
            (Some(reason), _) => format!("Unavailable. {reason}"),
            (None, Some(keys)) => format!("{}, {keys}", item.group),
            (None, None) => item.group.to_string(),
        };
        div()
            .debug_selector(move || format!("palette-row-{position}"))
            .id(("palette-row", position))
            .role(Role::ListBoxOption)
            .aria_label(item.title.clone())
            .aria_description(SharedString::from(description))
            .aria_selected(selected)
            .flex_none()
            .h(px(ROW_HEIGHT))
            .px(px(tokens::SPACE_2))
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .rounded(px(tokens::RADIUS_CONTROL))
            .when(selected, |d| d.bg(c.accent_subtle))
            .when(enabled && !selected, |d| d.hover(|s| s.bg(c.control_hover)))
            .when(!enabled, gpui::Styled::cursor_default)
            .on_mouse_move(cx.listener(move |this, _, _, cx| this.hover(position, cx)))
            .on_click(cx.listener(move |this, _, _, cx| this.run_at(position, cx)))
            .child(
                div()
                    .flex_none()
                    .size(px(tokens::SPACE_4))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(if enabled {
                        c.text_secondary
                    } else {
                        c.text_disabled
                    })
                    .when_some(item.glyph, |d, g| {
                        d.child(widgets::glyph(g, tokens::SPACE_4))
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .type_step(tokens::TYPE_BODY)
                    .text_color(title_color)
                    .child(item.title.clone()),
            )
            .child(trailing(&c, item, enabled))
    }
}

/// The trailing columns of a row. A row that can run shows its group in a fixed-width column and
/// its shortcut in another, so both line up down the list; a dimmed row shows its reason against
/// the trailing edge instead.
fn trailing(c: &Colors, item: &PaletteItem, enabled: bool) -> impl IntoElement + use<> {
    let row = div()
        .flex_none()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(tokens::SPACE_2));
    match &item.unavailable {
        // `text.tertiary` is checked at 4.5:1 on `surface.overlay` (tokens test); capped so a
        // long title keeps its room.
        Some(reason) => row
            .max_w(px(REASON_MAX_WIDTH))
            .type_step(tokens::TYPE_CAPTION)
            .text_color(c.text_tertiary)
            .truncate()
            .child(reason.clone()),
        None => row
            .child(
                div()
                    .w(px(GROUP_COLUMN))
                    .flex()
                    .justify_end()
                    .type_step(tokens::TYPE_CAPTION)
                    .text_color(c.text_secondary)
                    .child(item.group.clone()),
            )
            .child(
                div()
                    .w(px(KEYS_COLUMN))
                    .flex()
                    .justify_end()
                    .when_some(item.shortcut.clone().filter(|_| enabled), |d, keys| {
                        d.child(shortcut_chip(c, keys))
                    }),
            ),
    }
}

impl Render for CommandPalette {
    #[allow(clippy::too_many_lines)]
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.colors;
        if self.scroll_to_selected {
            self.scroll_to_selected = false;
            if let Some(p) = self.selected {
                self.scroll.scroll_to_item(p);
            }
        }
        let rows: Vec<_> = self
            .results
            .iter()
            .enumerate()
            .filter_map(|(position, &i)| Some(self.row(position, self.items.get(i)?, cx)))
            .collect();
        let empty = rows.is_empty();
        let announced = announcement(
            self.results.len(),
            self.selected_item().map(|i| i.title.as_ref()),
        );

        let field = widgets::text_core(&self.input, FIELD_LABEL.into(), false, false)
            .type_step(tokens::TYPE_BODY)
            // The engine's own text style must not make typed text heavier than the placeholder.
            .font_weight(gpui::FontWeight::NORMAL)
            .text_color(c.text_primary)
            .w_full();
        let search = div()
            .flex_none()
            .h(px(tokens::SIZE_CONTROL_LARGE + tokens::SPACE_4))
            .px(px(tokens::SPACE_4))
            .flex()
            .items_center()
            // Icon, then the query at the same x as the row titles below (panel inset, row
            // inset, 16 pt icon, `space.2`).
            .gap(px(tokens::SPACE_2))
            .border_b_1()
            .border_color(c.border_hairline)
            .child(
                div()
                    .flex_none()
                    .text_color(c.text_secondary)
                    .child(widgets::glyph(Glyph::Search, tokens::SPACE_4)),
            )
            .child(div().flex_1().min_w_0().child(field));

        let list = div()
            .id("palette-list")
            .role(Role::ListBox)
            .aria_label(LIST_LABEL)
            .max_h(px(VISIBLE_ROWS * ROW_HEIGHT))
            // Inside, so the wheel also scrolls with the pointer over the thumb.
            .pr(px(tokens::SPACE_2))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .when(!empty, |d| d.children(rows));
        // The top and bottom insets are outside the scrolling area, so no part of the next row shows in it.
        // The thumb is painted after the list has settled its offset, so it is never a frame late.
        let scroll = self.scroll.clone();
        #[allow(clippy::cast_precision_loss)]
        let content = self.results.len() as f32 * ROW_HEIGHT;
        let thumb = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let scrolled = -f32::from(scroll.offset().y);
                let view = f32::from(bounds.size.height);
                if let Some((top, height)) = scroll_thumb(view, content, scrolled) {
                    let at = Bounds {
                        origin: point(bounds.left(), bounds.top() + px(top)),
                        size: size(bounds.size.width, px(height)),
                    };
                    window
                        .paint_quad(fill(at, c.border_control).corner_radii(px(THUMB_WIDTH / 2.0)));
                }
            },
        )
        .absolute()
        .top(px(tokens::SPACE_2))
        .bottom(px(tokens::SPACE_2))
        .right(px((tokens::SPACE_2 - THUMB_WIDTH) / 2.0))
        .w(px(THUMB_WIDTH));
        let list = div()
            .relative()
            .flex_none()
            .py(px(tokens::SPACE_2))
            .pl(px(tokens::SPACE_2))
            .child(list)
            .child(thumb);

        // The live region is always present so its changes are announced. It is the visible
        // empty-state text when nothing matches, and invisible otherwise.
        let live = widgets::live_region("palette-status", announced, false);
        let status = if empty {
            div()
                .flex_none()
                .py(px(tokens::SPACE_6))
                .flex()
                .justify_center()
                .type_step(tokens::TYPE_BODY)
                .text_color(c.text_secondary)
                .child(live)
                .into_any_element()
        } else {
            div()
                .absolute()
                .size_0()
                .overflow_hidden()
                .child(live)
                .into_any_element()
        };

        let weak = cx.weak_entity();
        let key_target = weak.clone();
        let panel = div()
            .debug_selector(|| "palette-panel".to_owned())
            .id("command-palette")
            .key_context(CONTEXT)
            .on_action(|_: &SwallowTab, _, _| {})
            .role(Role::Dialog)
            .aria_label(DIALOG_LABEL)
            .w(px(WIDTH))
            .max_w_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(c.surface_overlay)
            .border_1()
            .border_color(c.border_hairline)
            .rounded(px(tokens::RADIUS_POPOVER))
            .shadow(theme::shadows(&c, tokens::ELEVATION_3))
            // Clicks inside the panel never reach the scrim behind it.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .capture_key_down(move |event, _, cx| {
                let m = event.keystroke.modifiers;
                // Belt and braces only: an owner's F6 binding runs before this listener, so the
                // owner must stop its own region cycling while the palette is open (the
                // workspace does). This catches an F6 that no binding claimed.
                if event.keystroke.key == "f6" {
                    cx.stop_propagation();
                    return;
                }
                if m.platform || m.control || m.alt {
                    return;
                }
                let handled = key_target
                    .update(cx, |this, cx| match event.keystroke.key.as_str() {
                        "up" if !m.shift => {
                            this.move_selection(Step::Prev, cx);
                            true
                        }
                        "down" if !m.shift => {
                            this.move_selection(Step::Next, cx);
                            true
                        }
                        "enter" => {
                            this.run_selected(cx);
                            true
                        }
                        "escape" => {
                            this.dismiss(cx);
                            true
                        }
                        _ => false,
                    })
                    .unwrap_or(false);
                if handled {
                    cx.stop_propagation();
                }
            })
            .child(search)
            .child(list)
            .child(status);

        let scrim_target = weak;
        let overlay = div()
            .id("command-palette-scrim")
            .absolute()
            .inset_0()
            .occlude()
            .bg(c.surface_scrim)
            .flex()
            .flex_col()
            .items_center()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                let _ = scrim_target.update(cx, CommandPalette::dismiss);
            });

        let duration = cx.motion_base();
        if duration.is_zero() {
            overlay.pt(px(TOP)).child(panel).into_any_element()
        } else {
            overlay
                .pt(px(TOP))
                .child(panel)
                .with_animation(
                    "palette-in",
                    gpui::Animation::new(duration).with_easing(ease_out),
                    |d, t| d.opacity(t).pt(px(TOP + RISE * (1.0 - t))),
                )
                .into_any_element()
        }
    }
}

/// `motion.base` easing: ease-out (cubic).
fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn step_skips_dimmed_rows_and_wraps() {
        let flags = [true, false, true, true];
        assert_eq!(step(&flags, Some(0), Step::Next), Some(2));
        assert_eq!(step(&flags, Some(3), Step::Next), Some(0), "wraps");
        assert_eq!(step(&flags, Some(0), Step::Prev), Some(3), "wraps");
        assert_eq!(step(&flags, Some(2), Step::Prev), Some(0));
        assert_eq!(step(&flags, None, Step::Next), Some(0));
        assert_eq!(step(&flags, None, Step::Prev), Some(3));
        assert_eq!(step(&[false, false], Some(0), Step::Next), None);
        assert_eq!(step(&[], None, Step::Next), None);
        assert_eq!(step(&[true], Some(0), Step::Next), Some(0), "alone");
        assert_eq!(step(&flags, Some(99), Step::Next), Some(0), "stale index");
    }

    #[test]
    fn first_enabled_and_announcement() {
        assert_eq!(first_enabled(&[false, true, true]), Some(1));
        assert_eq!(first_enabled(&[false]), None);
        assert_eq!(announcement(0, None), "No commands match");
        assert_eq!(announcement(1, Some("Dark")), "1 command, Dark");
        assert_eq!(announcement(5, Some("Dark")), "5 commands, Dark");
        assert_eq!(announcement(5, None), "5 commands");
    }

    proptest! {
        #[test]
        fn step_always_lands_on_a_runnable_row(
            flags in proptest::collection::vec(any::<bool>(), 0..12),
            from in proptest::option::of(0usize..14),
            next in any::<bool>(),
        ) {
            let dir = if next { Step::Next } else { Step::Prev };
            let to = step(&flags, from, dir);
            match to {
                Some(i) => prop_assert!(flags[i]),
                None => prop_assert!(!flags.iter().any(|f| *f)),
            }
        }
    }
}
