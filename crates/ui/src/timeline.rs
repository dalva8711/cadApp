//! The bottom timeline strip (design-system.md section 10.13; task 2.27): the features of a
//! [`TimelineModel`] in build order as chips, with a bar at the rollback cursor.
//!
//! It only displays: seeking, reordering and suppressing ([`crate::model::TimelineEvent`]) come
//! with the parametric history in Phase 5, so chips take no clicks and are not Tab stops. The
//! shell draws the region, its header and its collapsed form.
//!
//! **Accessibility.** `Role::List` with a name; every chip is a `ListItem` whose label says its
//! state in words ([`TimelineModel::accessibility_label`]). Like the sidebar tree, a state is
//! never colour alone: failed, AI-made and suppressed steps carry the tree's trailing glyphs, and
//! a rolled-back step sits after the bar.

use std::cell::Cell;

use gpui::{
    AnyElement, App, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};

use crate::model::{TimelineModel, TimelineStep};
use crate::theme::{Colors, TypeStyle as _};
use crate::tokens;
use crate::tree::{glyph_for, state_marker};
use crate::widgets;

/// Height of a step chip and of the rollback bar.
pub const CHIP_HEIGHT: f32 = tokens::SIZE_CONTROL_SMALL;
/// A longer label is cut with an ellipsis (its tooltip and accessible name are whole).
pub const LABEL_MAX_WIDTH: f32 = 160.0;

/// What the strip remembers between frames: its scroll position, and the cursor and length it
/// last scrolled to (so the user's own scrolling isn't undone on every frame).
#[derive(Default)]
struct StripView {
    scroll: ScrollHandle,
    scrolled_to: Cell<Option<(usize, usize)>>,
}

/// The timeline strip. Build it in `render` and hand it to the shell as the timeline content.
#[derive(IntoElement)]
pub struct Timeline {
    colors: Colors,
    model: TimelineModel,
}

impl Timeline {
    /// A strip showing `model`.
    #[must_use]
    pub fn new(colors: Colors, model: TimelineModel) -> Self {
        Self { colors, model }
    }
}

impl RenderOnce for Timeline {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { colors, model } = self;
        if model.steps.is_empty() {
            let text = "Features you add appear here.";
            return div()
                .id("timeline-empty")
                .role(Role::Label)
                .aria_label(text)
                .size_full()
                .px(px(tokens::SPACE_3))
                .type_step(tokens::TYPE_FOOTNOTE)
                .text_color(colors.text_tertiary)
                .child(text)
                .into_any_element();
        }
        let view = window.use_keyed_state(("cad-timeline-view", 0usize), cx, |_, _| {
            StripView::default()
        });
        let view = view.read(cx);
        let cursor = model.clamped_cursor();
        let position = (cursor, model.steps.len());
        if view.scrolled_to.get() != Some(position) {
            // The bar is the child at index `cursor`, between the steps around it.
            view.scroll.scroll_to_item(cursor);
            view.scrolled_to.set(Some(position));
        }
        let mut items: Vec<AnyElement> = model
            .steps
            .iter()
            .enumerate()
            .map(|(i, step)| chip(&colors, &model, i, step))
            .collect();
        items.insert(cursor, rollback_bar(&colors, cursor == model.steps.len()));
        div()
            .id("timeline-steps")
            .role(Role::List)
            .aria_label("Features")
            .size_full()
            .px(px(tokens::SPACE_3))
            .flex()
            .flex_row()
            .items_start()
            .gap(px(tokens::SPACE_1))
            .overflow_x_scroll()
            .track_scroll(&view.scroll)
            .children(items)
            .into_any_element()
    }
}

/// The cursor. At the end it carries trailing room, so scrolling to it leaves a margin.
fn rollback_bar(colors: &Colors, at_end: bool) -> AnyElement {
    div()
        .flex_none()
        .when(at_end, |d| d.pr(px(tokens::SPACE_3)))
        .child(
            div()
                .w(px(tokens::FOCUS_RING_WIDTH))
                .h(px(CHIP_HEIGHT))
                .rounded_full()
                .bg(colors.border_focus),
        )
        .into_any_element()
}

fn chip(colors: &Colors, model: &TimelineModel, index: usize, step: &TimelineStep) -> AnyElement {
    let rolled_back = model.is_rolled_back(index);
    let suppressed = matches!(step.state, crate::model::RowState::Suppressed);
    let (label_color, glyph_color) = if rolled_back {
        (colors.text_tertiary, colors.text_tertiary)
    } else if suppressed {
        (colors.text_secondary, colors.text_secondary)
    } else {
        (colors.text_primary, colors.text_secondary)
    };
    let marker = state_marker(colors, &step.state);
    let message = step.state.error_message().map(str::to_owned);
    let mut notes: Vec<String> = Vec::new();
    if let Some((_, _, text)) = marker {
        notes.push(message.clone().unwrap_or_else(|| text.to_owned()));
    }
    if rolled_back {
        notes.push("Rolled back".to_owned());
    }
    let note = (!notes.is_empty()).then(|| SharedString::from(notes.join(" · ")));
    let tip_label = SharedString::from(step.label.clone());
    let tip_colors = *colors;
    div()
        .id(SharedString::from(format!("step-{}", step.key)))
        .role(Role::ListItem)
        .debug_selector(move || format!("timeline-step-{index}"))
        .aria_label(SharedString::from(model.accessibility_label(index)))
        .when_some(message, StatefulInteractiveElement::aria_description)
        .flex_none()
        .h(px(CHIP_HEIGHT))
        .px(px(tokens::SPACE_2))
        .flex()
        .items_center()
        .gap(px(tokens::SPACE_1))
        .rounded(px(tokens::RADIUS_CONTROL))
        .bg(colors.control_fill)
        .type_step(tokens::TYPE_FOOTNOTE)
        .text_color(label_color)
        .tooltip(move |window, cx| {
            widgets::tooltip(
                tip_colors,
                tip_label.clone(),
                None,
                note.clone(),
                window,
                cx,
            )
        })
        .child(
            div()
                .flex_none()
                .text_color(glyph_color)
                .child(widgets::glyph(glyph_for(step.icon), tokens::ICON_SIZE)),
        )
        .child(
            div()
                .max_w(px(LABEL_MAX_WIDTH))
                .truncate()
                .child(SharedString::from(step.label.clone())),
        )
        .when_some(marker, |d, (glyph, color, _)| {
            d.child(
                div()
                    .flex_none()
                    .text_color(if rolled_back {
                        colors.text_disabled
                    } else {
                        color
                    })
                    .child(widgets::glyph(glyph, tokens::ICON_SIZE)),
            )
        })
        .into_any_element()
}
