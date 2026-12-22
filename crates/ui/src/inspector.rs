//! The inspector panel (design-system.md section 10.6; task 2.26): the sections and rows of an
//! [`InspectorModel`], drawn with [`NumberField`], [`Switch`] and [`SegmentedControl`], or the
//! empty state when nothing is selected.
//!
//! **Controlled.** The panel shows the model it was given ([`InspectorPanel::set_model`]) and
//! reports what the user did as [`InspectorEvent`]s (`Commit` for a typed value, a step, the end
//! of a scrub, a toggle or a pick; `Preview` while a scrub is under way). It changes nothing
//! itself: the owner validates, applies the commit and passes the next model, so a switch does
//! not flip until the owner says so.
//!
//! **Stateful fields.** A [`NumberField`] is an entity (typing, scrub and hint state), so the
//! panel keeps one per numeric row, keyed by the row's key, across frames. A new model updates the
//! values in place (`set_value` is deferred by the field while the user is typing), a theme change
//! reaches them through `set_colors`, and the entity of a row that disappears is dropped. A row
//! whose label, kind or limits change gets a new field.
//!
//! **Previews.** A scrub sends `Preview`s that the consumer shows without storing, and ends with a
//! `Commit` or an explicit `PreviewEnd`. If the row vanishes or is rebuilt mid-scrub (selection
//! change, new limits) the field is dropped before it can say so, so the panel sends the
//! `PreviewEnd` for it. A consumer shows a preview in the viewport only (the model it passes back
//! keeps the *stored* values) and clears it on `PreviewEnd` or `Commit`; it never infers the end
//! by comparing values.
//!
//! **Row spacing.** A [`RowFrame`] leaves [`ROW_RESERVE`] (`space.1` plus one `caption` line) free
//! under every row that can be edited. A number field's transient hint floats there (task 2.25),
//! and no ancestor clips it. Rows that can't be edited end with a [`FACT_GAP`] of `space.1`. The
//! same frames serve the Phase 6 specs panel.
//!
//! **Accessibility.** The panel is a group per section labelled with its header; every row's
//! control is named by the row label (`SpinButton`, `Switch`, `RadioGroup`), and a static value
//! reads "Label, value".
//!
//! **Not yet.** Disclosure for advanced sections (the model has no "advanced" flag), an editable
//! text row (a name is renamed in the tree, task 2.28) and a menu for choices with more than a few
//! options (task 2.28): choices are segmented controls, and text rows are static.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, InteractiveElement,
    IntoElement, ParentElement, Render, RenderOnce, Role, SharedString, StatefulInteractiveElement,
    Styled, Subscription, Window, div, prelude::FluentBuilder as _, px,
};

use crate::model::number::VALUE_EPSILON;
use crate::model::{
    InspectorEvent, InspectorModel, NumberFieldModel, NumberKind, NumberLimits, PropRow, PropValue,
    RowKey,
};
use crate::number_field::{NumberField, NumberFieldEvent};
use crate::segmented::{Segment, SegmentedControl};
use crate::shell::empty_state;
use crate::switch::Switch;
use crate::theme::{Colors, TypeStyle as _};
use crate::tokens;
use crate::widgets::Glyph;

/// The empty state's title (section 12).
pub const EMPTY_TITLE: &str = "No selection";
/// The empty state's help line (section 12, task 2.26).
pub const EMPTY_HELP: &str = "Select a feature to see its properties.";

/// Space left free below every number field row: `space.1` plus one `caption` line, where the
/// field's transient hint floats (task 2.25). Rows must not clip it.
pub const ROW_RESERVE: f32 = tokens::SPACE_1 + tokens::TYPE_CAPTION.line;

/// Free space under a row that can't be edited (static text, a read-only number). It has no hint
/// to make room for, and facts read better as a tight list: `space.1`.
pub const FACT_GAP: f32 = tokens::SPACE_1;

/// Widest an inline row's value may be (a static text value or a switch); the label keeps the
/// rest, which at the default panel width is about 40 % of the row (design-system.md 10.6).
pub const INLINE_VALUE_MAX_WIDTH: f32 = 144.0;

/// Inset of a row's label from the panel edge. A number field draws its label inside its 1 pt
/// border and `space.2` padding; other rows inset theirs the same, so every label lines up.
pub const LABEL_INSET: f32 = 1.0 + tokens::SPACE_2;

/// How a [`RowFrame`] lays out its control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowLayout {
    /// The control draws its own label (a number field).
    Field,
    /// Label on the left, control on the right (a switch, a static value).
    Inline,
    /// Label above, control below at the full width (a segmented choice).
    Stacked,
}

/// One row of a panel: its label (unless the control draws its own), its control and the free
/// space under it. Reused by the Phase 6 specs panel.
#[derive(IntoElement)]
pub struct RowFrame {
    id: SharedString,
    label: SharedString,
    colors: Colors,
    layout: RowLayout,
    control: AnyElement,
    gap: f32,
}

impl RowFrame {
    /// A row with `control` laid out as `layout`. `label` is drawn by the frame for `Inline` and
    /// `Stacked`; a `Field` control draws its own. `id` must be unique in the window.
    #[must_use]
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        colors: Colors,
        layout: RowLayout,
        control: impl IntoElement,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            colors,
            layout,
            control: control.into_any_element(),
            gap: ROW_RESERVE,
        }
    }

    /// Marks the row as one that can't be edited: less space under it ([`FACT_GAP`]).
    #[must_use]
    pub fn fact(mut self, fact: bool) -> Self {
        self.gap = if fact { FACT_GAP } else { ROW_RESERVE };
        self
    }
}

impl RenderOnce for RowFrame {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        // The label is one element that is its own ellipsis box (the ellipsis does not apply to
        // text nested in a flex container).
        let label = |height: f32| {
            div()
                .flex_1()
                .flex_shrink(1.0)
                .min_w_0()
                .ml(px(LABEL_INSET))
                .h(px(height))
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .line_height(px(height))
                .type_step(tokens::TYPE_BODY)
                .text_color(self.colors.text_secondary)
                .child(self.label.clone())
        };
        let selector = self.id.to_string();
        let row = div()
            .debug_selector(move || selector)
            .id(self.id.clone())
            .w_full();
        match self.layout {
            // A number field's hint floats in the space under it (task 2.25).
            RowLayout::Field => row.pb(px(self.gap)).child(self.control),
            RowLayout::Inline => row.pb(px(self.gap)).child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_2))
                    .h(px(tokens::SIZE_CONTROL_REGULAR))
                    .child(label(tokens::SIZE_CONTROL_REGULAR))
                    .child(
                        div()
                            .flex_none()
                            .max_w(px(INLINE_VALUE_MAX_WIDTH))
                            .child(self.control),
                    ),
            ),
            RowLayout::Stacked => row.pb(px(self.gap)).child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SPACE_1))
                    .child(div().flex().child(label(tokens::SIZE_CONTROL_SMALL)))
                    .child(div().flex().child(self.control)),
            ),
        }
    }
}

/// A numeric row's field and what it was built from.
struct NumberRow {
    field: Entity<NumberField>,
    kind: NumberKind,
    label: String,
    limits: Option<NumberLimits>,
    read_only: bool,
    _subscription: Subscription,
}

/// The inspector view. Create it with `cx.new`, give it a model with
/// [`set_model`](Self::set_model) whenever the model or the theme may have changed, subscribe to
/// [`InspectorEvent`], and put it in the shell's inspector region.
pub struct InspectorPanel {
    colors: Colors,
    model: InspectorModel,
    numbers: HashMap<RowKey, NumberRow>,
    /// Rows with a `Preview` that was not restored.
    previewing: HashSet<RowKey>,
}

impl EventEmitter<InspectorEvent> for InspectorPanel {}

impl InspectorPanel {
    /// An empty panel (the empty state) in `colors`.
    #[must_use]
    pub fn new(colors: Colors) -> Self {
        Self {
            colors,
            model: InspectorModel::empty(),
            numbers: HashMap::new(),
            previewing: HashSet::new(),
        }
    }

    /// The model on screen.
    #[must_use]
    pub fn model(&self) -> &InspectorModel {
        &self.model
    }

    /// The number field of row `key`, if the row is a numeric one on screen.
    #[must_use]
    pub fn number_field(&self, key: &RowKey) -> Option<&Entity<NumberField>> {
        self.numbers.get(key).map(|n| &n.field)
    }

    /// Whether a row's last `Preview` has not been ended.
    #[must_use]
    pub fn is_previewing(&self, key: &RowKey) -> bool {
        self.previewing.contains(key)
    }

    /// Shows `model` in `colors`. Cheap when nothing changed (NaN-aware). Fields of rows still
    /// present are updated in place.
    ///
    /// A field that goes away (its row vanished, or was rebuilt with another kind, label or
    /// limits) is first **settled** synchronously: GPUI delivers the input's blur after the
    /// frame, so typed text would otherwise be lost. Valid typed text becomes one `Commit` (not
    /// when the kind changed, as the number would mean something else); a scrub is cancelled; and
    /// a row with a pending preview gets an `InspectorEvent::PreviewEnd`.
    pub fn set_model(
        &mut self,
        model: InspectorModel,
        colors: Colors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if same_model(&model, &self.model) && colors == self.colors {
            return;
        }
        let colors_changed = colors != self.colors;
        self.colors = colors;

        // Retire fields that no longer fit their row.
        let stale: Vec<(RowKey, bool)> = self
            .numbers
            .iter()
            .filter_map(|(key, entry)| {
                let fits = model
                    .row(key)
                    .and_then(number_model)
                    .map(|m| (m.kind(), model.row(key)));
                match fits {
                    // Absent: commit what was typed. Still there but no longer a number (a
                    // text row, a bad value): the typed number means nothing now, so drop it.
                    None => Some((key.clone(), model.row(key).is_none())),
                    Some((kind, _)) if kind != entry.kind => Some((key.clone(), false)),
                    Some((_, Some(row)))
                        if entry.label != row.label || entry.limits != row.limits =>
                    {
                        Some((key.clone(), true))
                    }
                    Some(_) => None,
                }
            })
            .collect();
        for (key, keep_commit) in stale {
            if let Some(entry) = self.numbers.remove(&key) {
                self.retire(&key, &entry, keep_commit, window, cx);
            }
        }
        // A preview whose field is already gone (never delivered a field event) is ended too.
        let orphans: Vec<RowKey> = self
            .previewing
            .iter()
            .filter(|k| !self.numbers.contains_key(*k))
            .cloned()
            .collect();
        for key in orphans {
            self.previewing.remove(&key);
            cx.emit(InspectorEvent::PreviewEnd { key });
        }

        for row in model.rows() {
            let Some(field_model) = number_model(row) else {
                continue;
            };
            let kind = field_model.kind();
            if let Some(entry) = self.numbers.get_mut(&row.key) {
                let value = row.value.number();
                let read_only = row.read_only;
                let changed_read_only = entry.read_only != read_only;
                entry.read_only = read_only;
                entry.field.update(cx, |field, cx| {
                    if let Some(v) = value
                        && (field.value() - v).abs() > VALUE_EPSILON
                    {
                        field.set_value(v, window, cx);
                    }
                    if changed_read_only {
                        field.set_read_only(read_only, window, cx);
                    }
                    if colors_changed {
                        field.set_colors(colors, cx);
                    }
                });
                continue;
            }
            let id = field_id(&row.key);
            let label = row.label.clone();
            let field = cx.new(|cx| NumberField::new(id, label, field_model, colors, window, cx));
            if row.read_only {
                field.update(cx, |f, cx| f.set_read_only(true, window, cx));
            }
            let key = row.key.clone();
            let subscription =
                cx.subscribe(&field, move |this, _, event: &NumberFieldEvent, cx| {
                    this.on_field_event(&key, kind, event, cx);
                });
            self.numbers.insert(
                row.key.clone(),
                NumberRow {
                    field,
                    kind,
                    label: row.label.clone(),
                    limits: row.limits,
                    read_only: row.read_only,
                    _subscription: subscription,
                },
            );
        }
        self.model = model;
        cx.notify();
    }

    /// Settles a field that is about to be dropped and reports what it still owed.
    fn retire(
        &mut self,
        key: &RowKey,
        entry: &NumberRow,
        keep_commit: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let commit = entry.field.update(cx, |field, cx| field.settle(window, cx));
        if self.previewing.remove(key) {
            cx.emit(InspectorEvent::PreviewEnd { key: key.clone() });
        }
        if keep_commit
            && let Some(commit) = commit
            && let Ok(value) = entry.kind.prop_value(commit.value)
        {
            cx.emit(InspectorEvent::Commit {
                key: key.clone(),
                value,
            });
        }
    }

    /// A field spoke: track whether its row is previewing, and pass it on as an inspector event.
    fn on_field_event(
        &mut self,
        key: &RowKey,
        kind: NumberKind,
        event: &NumberFieldEvent,
        cx: &mut Context<Self>,
    ) {
        let Ok(out) = event.to_inspector(key, kind) else {
            return;
        };
        match event {
            NumberFieldEvent::Preview(_) => {
                self.previewing.insert(key.clone());
            }
            NumberFieldEvent::PreviewEnd | NumberFieldEvent::Commit(_) => {
                self.previewing.remove(key);
            }
        }
        cx.emit(out);
    }

    /// The handler a switch or choice calls: emits one `Commit`.
    fn commit_handler(cx: &mut Context<Self>) -> CommitFn {
        let weak = cx.weak_entity();
        Rc::new(move |key, value, cx| {
            let _ = weak.update(cx, |_, cx| cx.emit(InspectorEvent::Commit { key, value }));
        })
    }
}

/// Whether two models show the same thing. Unlike `==`, a NaN equals a NaN (values are
/// compared bit for bit), so a model with an unusable value does not look new every frame.
fn same_model(a: &InspectorModel, b: &InspectorModel) -> bool {
    let same_value = |x: &PropValue, y: &PropValue| match (x, y) {
        (PropValue::Length(p), PropValue::Length(q))
        | (PropValue::Angle(p), PropValue::Angle(q)) => p.to_bits() == q.to_bits(),
        _ => x == y,
    };
    a.problem == b.problem
        && a.sections.len() == b.sections.len()
        && a.sections.iter().zip(&b.sections).all(|(s, t)| {
            s.title == t.title
                && s.rows.len() == t.rows.len()
                && s.rows.iter().zip(&t.rows).all(|(r, q)| {
                    r.key == q.key
                        && r.label == q.label
                        && r.read_only == q.read_only
                        && r.limits == q.limits
                        && same_value(&r.value, &q.value)
                })
        })
}

/// The element id of the field of row `key`.
#[must_use]
pub fn field_id(key: &RowKey) -> String {
    format!("inspector-{}", key.as_str())
}

/// The field model of a numeric row, `None` for any other row or an unusable value.
fn number_model(row: &PropRow) -> Option<NumberFieldModel> {
    NumberFieldModel::for_value(&row.value, row.limits)
}

impl Render for InspectorPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.colors;
        if self.model.is_empty() {
            return empty_state(&c, Glyph::Select, EMPTY_TITLE, EMPTY_HELP).into_any_element();
        }
        let commit = Self::commit_handler(cx);
        let problem = self
            .model
            .problem
            .as_deref()
            .map(|message| problem_card(&c, message, window));
        let sections = self.model.sections.iter().enumerate().map(|(i, section)| {
            let header = div()
                .id(SharedString::from(format!("inspector-section-{i}-title")))
                .h(px(tokens::SIZE_CONTROL_REGULAR))
                .flex()
                .items_center()
                .pl(px(LABEL_INSET))
                .type_step(tokens::TYPE_BODY_EMPHASIS)
                .text_color(c.text_primary)
                .child(SharedString::from(section.title.clone()));
            let rows = section.rows.iter().map(|row| self.row(row, &commit));
            div()
                .id(SharedString::from(format!("inspector-section-{i}")))
                .role(Role::Group)
                .aria_label(SharedString::from(section.title.clone()))
                .flex()
                .flex_col()
                .when(i > 0, |d| {
                    d.mt(px(tokens::SPACE_1))
                        .pt(px(tokens::SPACE_3))
                        .border_t_1()
                        .border_color(c.border_hairline)
                })
                .child(header)
                .children(rows)
        });
        div()
            .id("inspector-panel")
            .size_full()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .p(px(tokens::SPACE_4))
                    .children(problem)
                    .children(sections),
            )
            .into_any_element()
    }
}

type CommitFn = Rc<dyn Fn(RowKey, PropValue, &mut App)>;

impl InspectorPanel {
    /// One row, by value kind.
    fn row(&self, row: &PropRow, commit: &CommitFn) -> AnyElement {
        let c = self.colors;
        let id = SharedString::from(format!("prop-{}", row.key.as_str()));
        let label = SharedString::from(row.label.clone());
        // A number: its field (an entity kept across frames).
        if let Some(entry) = self.numbers.get(&row.key) {
            return RowFrame::new(id, label, c, RowLayout::Field, entry.field.clone())
                .fact(entry.read_only)
                .into_any_element();
        }
        match &row.value {
            PropValue::Bool(on) => {
                let key = row.key.clone();
                let commit = Rc::clone(commit);
                let switch = Switch::new(field_id(&row.key), label.clone(), *on, c)
                    .disabled(row.read_only)
                    .on_change(move |next, _, cx| {
                        commit(key.clone(), PropValue::Bool(next), cx);
                    });
                RowFrame::new(id, label, c, RowLayout::Inline, switch).into_any_element()
            }
            PropValue::Choice { options, selected } if !options.is_empty() => {
                let key = row.key.clone();
                let commit = Rc::clone(commit);
                let all = options.clone();
                let segments = options.iter().map(Segment::text).collect();
                let control = SegmentedControl::new(
                    field_id(&row.key),
                    label.clone(),
                    segments,
                    *selected,
                    c,
                )
                .fill()
                .disabled(row.read_only)
                .on_change(move |i, _, cx| {
                    commit(
                        key.clone(),
                        PropValue::Choice {
                            options: all.clone(),
                            selected: i,
                        },
                        cx,
                    );
                });
                RowFrame::new(id, label, c, RowLayout::Stacked, control).into_any_element()
            }
            PropValue::Text(text) => static_value(id, label, &c, text.clone(), row.read_only),
            // A number that cannot be edited (a NaN from a bad rebuild) or a choice with no
            // options: say so, never panic.
            _ => static_value(id, label, &c, "Unavailable".to_owned(), true),
        }
    }
}

/// Why the selected feature failed, above its sections.
fn problem_card(c: &Colors, message: &str, window: &Window) -> AnyElement {
    div()
        .debug_selector(|| "inspector-problem".to_owned())
        .id("inspector-problem")
        .role(Role::Label)
        .aria_label(SharedString::from(format!("Failed to build. {message}")))
        .mb(px(tokens::SPACE_2))
        .p(px(tokens::SPACE_3))
        .flex()
        .items_start()
        .gap(px(tokens::SPACE_2))
        .rounded(px(tokens::RADIUS_CARD))
        .border(crate::popover::hairline(window))
        .border_color(c.status_danger)
        .bg(c.surface_raised)
        .child(
            div()
                .flex_none()
                .pt(px((tokens::TYPE_BODY.line - tokens::ICON_SIZE) / 2.0))
                .text_color(c.status_danger)
                .child(crate::widgets::glyph(Glyph::Error, tokens::ICON_SIZE)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .type_step(tokens::TYPE_BODY)
                .text_color(c.text_primary)
                .child(SharedString::from(message.to_owned())),
        )
        .into_any_element()
}

/// A row whose value is plain text. Read as "Label, value".
fn static_value(
    id: SharedString,
    label: SharedString,
    c: &Colors,
    text: String,
    muted: bool,
) -> AnyElement {
    let spoken = SharedString::from(format!("{label}, {text}"));
    let value = div()
        .id(SharedString::from(format!("{id}-value")))
        .role(Role::Label)
        .aria_label(spoken)
        // Ends where a number field's unit ends.
        .pr(px(LABEL_INSET))
        .overflow_hidden()
        .text_ellipsis()
        .whitespace_nowrap()
        .type_step(tokens::TYPE_BODY)
        .text_color(if muted {
            c.text_tertiary
        } else {
            c.text_primary
        })
        .child(SharedString::from(text));
    RowFrame::new(id, label, *c, RowLayout::Inline, value)
        .fact(true)
        .into_any_element()
}
