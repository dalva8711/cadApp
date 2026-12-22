//! The numeric field (design-system.md section 10.7; task 2.25): a label that scrubs, a value
//! you can type, and a unit. The view over [`NumberFieldModel`], which owns every rule (parsing,
//! clamping, step and scrub math, commit or revert); this module owns the pixels and the input.
//!
//! **Fork versus wrap (decided): wrap.** The text engine (caret, selection, IME, undo, copy and
//! paste) is `gpui-component`'s single-line `InputState`, used bare through [`widgets::text_core`];
//! the frame, label, unit, scrub gesture, error state and the accessibility node are ours, drawn
//! from tokens. We do not fork the stock `NumberInput`: it has no label slot on its inner field,
//! no unit and no scrub, and forking its stepper chrome would copy about 600 lines to change
//! none of the editing behavior we depend on. The engine stays upgradeable with the pins.
//!
//! Behavior:
//! - **Typing.** Tab selects the whole value and a click places the caret. Return commits (one [`NumberFieldEvent::Commit`]),
//!   Escape reverts (and, when there is nothing to revert, lets the key through so it still
//!   closes a surrounding popover). Blur commits valid text; invalid text is dropped and the
//!   reason is shown for a moment in `status.warning` ([`HINT_HOLD`]). Return on invalid text
//!   keeps the text and shows the invalid state (`status.danger` outline and message).
//! - **Keys.** Up and Down step by the row's step; Shift is 0.1x and Option 10x. Each step is a
//!   commit.
//! - **Scrub.** Dragging the label sideways changes the value live (2 pt per step; Shift 0.1x,
//!   Option 10x), sends [`NumberFieldEvent::Preview`] for each new value and one
//!   [`NumberFieldEvent::Commit`] on release. Escape cancels. A click on the label without a
//!   drag focuses the value. The pointer is hidden while scrubbing when the host installed a
//!   [`PointerVisibility`] hook (`cad-app` does, with `NSCursor`); without it the pointer shows
//!   the left-right resize cursor, because GPUI 0.3.16 offers no public way to hide it.
//! - **Accessibility.** One `SpinButton` named by the label with the spoken value ("40
//!   millimeters"), the numeric value, minimum, maximum and step from the limits, and Increment
//!   and Decrement actions; the inner text field carries the same name. Messages are live
//!   regions.
//!
//! Hover is instant (as on the segmented control); the message fades in for `motion.fast`.

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnimationExt as _, App, AppContext as _, Context, CursorStyle, Entity, EventEmitter,
    Focusable as _, Global, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement,
    Render, Role, SharedString, StatefulInteractiveElement, Styled, Subscription, Task, Window,
    canvas, div, prelude::FluentBuilder as _, px,
};

use crate::debug_states::{VisualState, forced};
use crate::model::number::{ClampHint, NumberCommit, format_number};
use crate::model::{
    CommitOutcome, InspectorEvent, NumberFieldModel, NumberKind, PropError, RowKey, StepDirection,
    StepModifiers,
};
use crate::motion::MotionExt as _;
use crate::theme::{Colors, TypeStyle as _};
use crate::tokens;
use crate::toolbar::button_focus_ring;
use crate::widgets::{self, InputEvent, InputState};

/// How long a warning hint (clamped, or invalid text dropped on blur) stays visible. Longer than
/// a toast needs to be read at a glance, short enough to be gone before the next edit.
pub const HINT_HOLD: Duration = Duration::from_millis(3000);

/// Width of the label's column, so a stack of fields lines its values up (the longest label in
/// the Phase 2 inspector is "Distance").
const LABEL_WIDTH: f32 = tokens::SPACE_6 * 3.0;

/// How far (window points) the pointer must travel from the press before a drag on the label
/// becomes a scrub. A smaller movement is a click, so a slightly unsteady click never changes
/// the value or discards typing.
pub const SCRUB_THRESHOLD: f32 = 3.0;

/// What a field tells its owner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NumberFieldEvent {
    /// A scrub is in progress and `0` is the value to show now. Not a commit: nothing is stored
    /// and there is no undo step. After a cancelled scrub, or one that ended where it began,
    /// a [`NumberFieldEvent::PreviewEnd`] follows, so a previewing consumer can restore.
    Preview(f64),
    /// The preview is over without a commit (the scrub was cancelled, ended where it began, or
    /// the field became inert): show the stored value again.
    PreviewEnd,
    /// One committed change (Return, blur, an arrow step, the end of a scrub, an accessibility
    /// increment). The value is finite and within the limits.
    Commit(NumberCommit),
}

impl NumberFieldEvent {
    /// The inspector event for row `key`.
    ///
    /// # Errors
    /// [`PropError::NonFinite`] for a NaN or infinite value.
    pub fn to_inspector(
        &self,
        key: &RowKey,
        kind: NumberKind,
    ) -> Result<InspectorEvent, PropError> {
        Ok(match self {
            Self::Preview(v) => InspectorEvent::Preview {
                key: key.clone(),
                value: kind.prop_value(*v)?,
            },
            Self::PreviewEnd => InspectorEvent::PreviewEnd { key: key.clone() },
            Self::Commit(c) => InspectorEvent::Commit {
                key: key.clone(),
                value: kind.prop_value(c.value)?,
            },
        })
    }
}

/// A host hook that shows or hides the mouse pointer (`true` hides). `cad-ui` makes no `AppKit`
/// calls, so `cad-app` installs this with `NSCursor`; the field calls it with `true` when a scrub
/// starts moving and with `false` when it ends, however it ends, including when the field is
/// dropped mid-scrub. Hiding must be balanced by the host (hide and unhide are counted in
/// `AppKit`): the field never calls it twice in a row with the same value.
#[derive(Clone)]
pub struct PointerVisibility(pub Rc<dyn Fn(bool)>);

impl Global for PointerVisibility {}

/// Installs the pointer hook (see [`PointerVisibility`]).
pub fn install_pointer_visibility(cx: &mut App, hide: impl Fn(bool) + 'static) {
    cx.set_global(PointerVisibility(Rc::new(hide)));
}

/// A message under the field and its tone.
#[derive(Clone, PartialEq)]
struct Message {
    text: SharedString,
    danger: bool,
}

/// A drag that started on the label.
struct Gesture {
    /// Where the press landed; the scrub starts once the pointer is `SCRUB_THRESHOLD` away.
    origin_x: f32,
    last_x: f32,
    /// The pointer went past the threshold: the value is being scrubbed.
    started: bool,
    /// Escape cancels the drag wherever focus is (the label never takes it), and so does the
    /// window losing activation. Dropped with the gesture.
    _escape: Subscription,
    _deactivated: Subscription,
}

/// The numeric field view. Create it with `cx.new(|cx| NumberField::new(..))`, subscribe to
/// [`NumberFieldEvent`], and render it as a child.
#[allow(clippy::struct_excessive_bools)]
pub struct NumberField {
    id: SharedString,
    label: SharedString,
    colors: Colors,
    model: NumberFieldModel,
    input: Entity<InputState>,
    disabled: bool,
    read_only: bool,
    gesture: Option<Gesture>,
    /// A `Preview` other than the stored value was sent, and the stored value was not restored.
    previewing: bool,
    pointer_hidden: bool,
    hint: Option<Message>,
    hint_generation: usize,
    hint_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<NumberFieldEvent> for NumberField {}

impl NumberField {
    /// A field named `label` (also its accessibility name) holding `model`. `id` must be unique
    /// in the window; it is also the key of the forced-state override.
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        model: NumberFieldModel,
        colors: Colors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| widgets::new_input_state(window, cx));
        let text = model.text();
        input.update(cx, |state, cx| state.set_value(text, window, cx));
        let subscriptions = vec![
            cx.subscribe_in(&input, window, Self::on_input_event),
            // A field removed mid-scrub must not leave the pointer hidden.
            cx.on_release(|this, cx| this.show_pointer(cx)),
        ];
        Self {
            id: id.into(),
            label: label.into(),
            colors,
            model,
            input,
            disabled: false,
            read_only: false,
            gesture: None,
            previewing: false,
            pointer_hidden: false,
            hint: None,
            hint_generation: 0,
            hint_task: None,
            _subscriptions: subscriptions,
        }
    }

    /// The model (value, limits, text, error), for reading.
    #[must_use]
    pub fn model(&self) -> &NumberFieldModel {
        &self.model
    }

    /// The value the field holds: the stored value, not the live scrub value.
    #[must_use]
    pub fn value(&self) -> f64 {
        self.model.value()
    }

    /// Replaces the stored value from the document (after an undo, or a rebuild). A text edit
    /// or scrub in progress is kept. A non-finite value is ignored.
    pub fn set_value(&mut self, value: f64, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.set_value(value).is_ok() {
            if !self.model.is_editing() && !self.model.is_scrubbing() {
                self.sync_input(window, cx);
            }
            cx.notify();
        }
    }

    /// Switches the semantic colors (a theme change).
    pub fn set_colors(&mut self, colors: Colors, cx: &mut Context<Self>) {
        self.colors = colors;
        cx.notify();
    }

    /// Dims the field: it cannot be focused, edited or scrubbed.
    pub fn set_disabled(&mut self, disabled: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.disabled = disabled;
        self.settle_inert(window, cx);
        cx.notify();
    }

    /// Shows the value without letting it be edited or scrubbed (it can still be focused and
    /// copied).
    pub fn set_read_only(&mut self, read_only: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.read_only = read_only;
        self.settle_inert(window, cx);
        cx.notify();
    }

    /// A field that just became inert drops what it was doing: a scrub is cancelled and typing
    /// is reverted (nothing is committed on the user's behalf).
    fn settle_inert(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_inert() {
            return;
        }
        self.cancel_scrub(window, cx);
        self.model.revert();
        self.hint = None;
        self.sync_input(window, cx);
    }

    /// Replaces the text as if the user typed it (clears the invalid state). For programmatic
    /// entry and tests; the text is committed by [`commit`](Self::commit).
    pub fn enter_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_inert() {
            return;
        }
        self.model.set_text(text);
        self.hint = None;
        let text = text.to_string();
        self.input
            .update(cx, |state, cx| state.set_value(text, window, cx));
        cx.notify();
    }

    /// Return: commits the text. One [`NumberFieldEvent::Commit`] if the value changed; the
    /// invalid state if the text is not a number.
    pub fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.model.commit() {
            Ok(Some(commit)) => self.committed(commit, cx),
            Ok(None) => {}
            Err(_) => {
                cx.notify();
                return;
            }
        }
        self.sync_input(window, cx);
        self.select_all(window, cx);
        cx.notify();
    }

    /// Up or Down: steps by the row's step times the modifier multiplier, as a commit.
    pub fn step(
        &mut self,
        direction: StepDirection,
        modifiers: StepModifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Not while a drag is in progress: the arrows would fight the live scrub value.
        if self.is_inert() || self.gesture.is_some() || self.model.is_scrubbing() {
            return;
        }
        if let Some(commit) = self.model.step_by(direction, modifiers) {
            self.committed(commit, cx);
        }
        self.sync_input(window, cx);
        self.select_all(window, cx);
        cx.notify();
    }

    /// Starts a gesture at horizontal position `x` (window points), as a press on the label
    /// does. Nothing changes until the pointer is [`SCRUB_THRESHOLD`] away; a release before
    /// that is a click.
    pub fn press_label(&mut self, x: f32, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_inert() {
            return;
        }
        let field = cx.weak_entity();
        let escape = cx.intercept_keystrokes(move |event, window, cx| {
            if event.keystroke.key == "escape" {
                let cancelled = field
                    .update(cx, |field, cx| field.cancel_scrub(window, cx))
                    .is_ok();
                if cancelled {
                    cx.stop_propagation();
                }
            }
        });
        // Switching to another window or app mid-drag ends it (the button release goes elsewhere).
        let deactivated = cx.observe_window_activation(window, |field, window, cx| {
            if !window.is_window_active() {
                field.cancel_scrub(window, cx);
            }
        });
        self.gesture = Some(Gesture {
            origin_x: x,
            last_x: x,
            started: false,
            _escape: escape,
            _deactivated: deactivated,
        });
        cx.notify();
    }

    /// Moves the gesture to horizontal position `x` with `modifiers` held, as the pointer does.
    /// Once past the threshold the drag scrubs the value live, measured from the press.
    pub fn drag_to(
        &mut self,
        x: f32,
        modifiers: StepModifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.gesture.is_none() {
            return;
        }
        if self.is_inert() {
            self.cancel_scrub(window, cx);
            return;
        }
        let Some(gesture) = &mut self.gesture else {
            return;
        };
        let begins = !gesture.started;
        if begins {
            if (x - gesture.origin_x).abs() < SCRUB_THRESHOLD {
                return;
            }
            gesture.started = true;
        }
        let dx = x - gesture.last_x;
        gesture.last_x = x;
        if begins {
            // Typing that is still open is settled first, so the scrub starts from the value
            // the user sees, and what they typed is neither lost nor merged into the drag. Any
            // hint on screen goes first, so the one this settle raises (a clamp, or why invalid
            // text was dropped) stays.
            self.hint = None;
            self.settle_draft(window, cx);
        }
        self.hide_pointer(cx);
        let before = self.model.shown_value();
        let live = self.model.scrub_by(f64::from(dx), modifiers);
        self.sync_input(window, cx);
        if (live - before).abs() > crate::model::number::VALUE_EPSILON {
            if (live - self.model.value()).abs() > crate::model::number::VALUE_EPSILON {
                self.previewing = true;
                cx.emit(NumberFieldEvent::Preview(live));
            } else if std::mem::take(&mut self.previewing) {
                // Back at the stored value: the preview is over (explicitly, not a `Preview`
                // that equals the stored value).
                cx.emit(NumberFieldEvent::PreviewEnd);
            }
        }
        cx.notify();
    }

    /// Commits or drops the open text edit, as blur does (one commit, or the reason flashed).
    fn settle_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.model.commit_or_revert() {
            CommitOutcome::Committed(commit) => self.committed(commit, cx),
            CommitOutcome::Unchanged => {}
            CommitOutcome::Reverted(error) => {
                let message = self.model.message_for(&error);
                self.flash(message.into(), cx);
            }
        }
        self.sync_input(window, cx);
    }

    /// Ends whatever the field was doing, synchronously and without emitting anything, for an
    /// owner that is about to drop or replace it (GPUI delivers the input's blur after the
    /// frame, when the field is already gone): a scrub is cancelled, the pointer is shown again,
    /// and typed text is committed if it is a valid number (returned, for the owner to report)
    /// or dropped. A pending preview is forgotten; the owner ends it itself.
    pub fn settle(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Option<NumberCommit> {
        self.gesture = None;
        self.show_pointer(cx);
        self.previewing = false;
        if self.model.is_scrubbing() {
            self.model.cancel_scrub();
        }
        if self.is_inert() {
            self.model.revert();
            return None;
        }
        match self.model.commit_or_revert() {
            CommitOutcome::Committed(commit) => Some(commit),
            CommitOutcome::Unchanged | CommitOutcome::Reverted(_) => None,
        }
    }

    /// Releases the gesture. After a drag: one commit if the value changed. Without a drag: a
    /// click, which focuses the value.
    pub fn release_label(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(gesture) = self.gesture.take() else {
            return;
        };
        self.show_pointer(cx);
        if self.is_inert() {
            self.model.cancel_scrub();
            self.restore_preview(cx);
            self.sync_input(window, cx);
        } else if gesture.started {
            match self.model.end_scrub() {
                Some(commit) => self.committed(commit, cx),
                None => self.restore_preview(cx),
            }
            self.sync_input(window, cx);
        } else {
            self.input.update(cx, |state, cx| state.focus(window, cx));
            self.select_all(window, cx);
        }
        cx.notify();
    }

    /// Escape during a scrub: drops it without a commit and shows the stored value again.
    pub fn cancel_scrub(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.gesture.take().is_none() {
            return;
        }
        self.show_pointer(cx);
        self.model.cancel_scrub();
        self.restore_preview(cx);
        self.sync_input(window, cx);
        cx.notify();
    }

    // -----------------------------------------------------------------------------------------

    /// Disabled or read-only: nothing may change.
    fn is_inert(&self) -> bool {
        self.disabled || self.read_only
    }

    /// Reports a commit, with the brief clamp hint if the value was limited.
    fn committed(&mut self, commit: NumberCommit, cx: &mut Context<Self>) {
        self.previewing = false;
        if let Some(clamp) = commit.clamp {
            self.flash(self.clamp_message(clamp), cx);
        }
        cx.emit(NumberFieldEvent::Commit(commit));
    }

    fn clamp_message(&self, clamp: ClampHint) -> SharedString {
        clamp.message(self.model.kind()).into()
    }

    /// After a scrub that did not commit: tell a previewing consumer to show the stored value.
    fn restore_preview(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.previewing) {
            cx.emit(NumberFieldEvent::PreviewEnd);
        }
    }

    /// Shows a `status.warning` message for [`HINT_HOLD`].
    fn flash(&mut self, text: SharedString, cx: &mut Context<Self>) {
        self.hint = Some(Message {
            text,
            danger: false,
        });
        self.hint_generation = self.hint_generation.wrapping_add(1);
        let generation = self.hint_generation;
        self.hint_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HINT_HOLD).await;
            this.update(cx, |field, cx| {
                if field.hint_generation == generation {
                    field.hint = None;
                    cx.notify();
                }
            })
            .ok();
        }));
        cx.notify();
    }

    /// Writes the model's text into the input (the draft is already there while typing).
    fn sync_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.model.text();
        if self.input.read(cx).value().as_ref() != text.as_str() {
            self.input
                .update(cx, |state, cx| state.set_value(text, window, cx));
        }
    }

    fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.input.read(cx).focus_handle(cx).is_focused(window) {
            self.input
                .update(cx, |state, cx| state.select_all(window, cx));
        }
    }

    fn hide_pointer(&mut self, cx: &App) {
        if !self.pointer_hidden
            && let Some(hook) = cx.try_global::<PointerVisibility>()
        {
            (hook.0)(true);
            self.pointer_hidden = true;
        }
    }

    fn show_pointer(&mut self, cx: &App) {
        if std::mem::take(&mut self.pointer_hidden)
            && let Some(hook) = cx.try_global::<PointerVisibility>()
        {
            (hook.0)(false);
        }
    }

    /// Whether Escape would undo something here.
    fn has_pending_change(&self) -> bool {
        self.model.is_scrubbing()
            || self.gesture.is_some()
            || self.model.is_invalid()
            || (self.model.is_editing()
                && self.model.text().trim() != format_number(self.model.value()))
    }

    fn on_input_event(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Focus => {
                if !self.model.is_scrubbing() && !self.is_inert() {
                    self.model.begin_edit();
                }
                // Tab selects the value so typing replaces it; a click places the caret (as in
                // macOS text fields).
                if window.last_input_was_keyboard() {
                    self.select_all(window, cx);
                }
                cx.notify();
            }
            InputEvent::Change => {
                if self.model.is_scrubbing() || self.is_inert() {
                    return;
                }
                let text = self.input.read(cx).value().to_string();
                // The engine also reports a change when Return is pressed, with the same text:
                // that is not an edit and must not clear the invalid state or a hint.
                if text == self.model.text() {
                    return;
                }
                self.model.set_text(text);
                self.hint = None;
                cx.notify();
            }
            InputEvent::PressEnter { .. } => self.commit(window, cx),
            InputEvent::Blur => self.blur(window, cx),
        }
    }

    /// Focus left the value: valid text is committed, invalid text is dropped and the reason is
    /// shown for [`HINT_HOLD`] (never silently). Called by the input's blur event.
    pub fn blur(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.is_scrubbing() {
            cx.notify();
            return;
        }
        if self.is_inert() {
            self.model.revert();
            self.sync_input(window, cx);
            cx.notify();
            return;
        }
        match self.model.commit_or_revert() {
            CommitOutcome::Committed(commit) => self.committed(commit, cx),
            CommitOutcome::Unchanged => {}
            CommitOutcome::Reverted(error) => {
                let message = self.model.message_for(&error);
                self.flash(message.into(), cx);
            }
        }
        self.sync_input(window, cx);
        cx.notify();
    }

    /// Escape in the text: revert if there is something to revert, else let it through.
    fn on_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.has_pending_change() {
            return false;
        }
        if self.model.is_scrubbing() || self.gesture.is_some() {
            self.cancel_scrub(window, cx);
        } else {
            self.model.revert();
            self.model.begin_edit();
            self.hint = None;
            self.sync_input(window, cx);
            self.select_all(window, cx);
            cx.notify();
        }
        true
    }

    /// The message to show under the field, if any: the invalid state first.
    fn message(&self) -> Option<(Message, bool)> {
        if self.model.is_invalid() {
            return Some((
                Message {
                    text: self.model.error_message().into(),
                    danger: true,
                },
                true,
            ));
        }
        self.hint.clone().map(|m| (m, false))
    }
}

/// How a field paints, from its state (pure, so it is unit-tested).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct FieldLook {
    /// The fill behind the label and value; `None` is the surface behind the field.
    pub fill: Option<Hsla>,
    /// The 1 px outline.
    pub border: Hsla,
    /// The label (scrub handle) color.
    pub label: Hsla,
    /// The value color.
    pub value: Hsla,
    /// The unit color.
    pub unit: Hsla,
    /// Whether the focus ring is drawn.
    pub ring: bool,
}

/// Inputs of [`field_look`].
#[derive(Clone, Copy, Default, Debug)]
#[allow(clippy::struct_excessive_bools)]
pub struct FieldState {
    /// Pointer over the field.
    pub hover: bool,
    /// The value has keyboard focus.
    pub focused: bool,
    /// A scrub is in progress.
    pub scrubbing: bool,
    /// The text could not be committed.
    pub invalid: bool,
    /// Dimmed and inert.
    pub disabled: bool,
    /// Shown but not editable.
    pub read_only: bool,
}

/// The look of a field in `state` (spec sections 9 and 10.7).
#[must_use]
pub fn field_look(c: &Colors, state: FieldState) -> FieldLook {
    if state.disabled {
        return FieldLook {
            fill: Some(c.control_disabled),
            border: c.border_hairline,
            label: c.text_disabled,
            value: c.text_disabled,
            unit: c.text_disabled,
            ring: false,
        };
    }
    // An editable field rests on `border.hairline` (its fill marks it as editable) and takes
    // `border.control` on hover and focus; read-only has no box until it is focused.
    let border = if state.invalid {
        c.status_danger
    } else if state.read_only && !state.focused {
        c.border_hairline.opacity(0.0)
    } else if state.read_only || !(state.hover || state.focused || state.scrubbing) {
        c.border_hairline
    } else {
        c.border_control
    };
    let fill = if state.read_only {
        None
    } else if state.hover && !state.focused && !state.scrubbing {
        Some(c.surface_input.blend(c.control_hover))
    } else {
        Some(c.surface_input)
    };
    FieldLook {
        fill,
        border,
        label: if state.scrubbing {
            c.accent_text
        } else {
            c.text_secondary
        },
        value: c.text_primary,
        unit: c.text_secondary,
        ring: state.focused,
    }
}

impl Render for NumberField {
    #[allow(clippy::too_many_lines)]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.colors;
        let forced_state = forced(cx, &self.id);
        let disabled = self.disabled || forced_state == Some(VisualState::Disabled);
        let focused = !disabled
            && (forced_state == Some(VisualState::Focus)
                || self.input.read(cx).focus_handle(cx).is_focused(window));
        let scrubbing = self.model.is_scrubbing();
        let look = field_look(
            &c,
            FieldState {
                hover: forced_state == Some(VisualState::Hover),
                focused,
                scrubbing,
                invalid: self.model.is_invalid(),
                disabled,
                read_only: self.read_only,
            },
        );
        let hover_fill = field_look(
            &c,
            FieldState {
                hover: true,
                ..FieldState::default()
            },
        )
        .fill;
        let live_hover = forced_state.is_none() && !disabled && !self.read_only;
        let limits = self.model.effective_limits();
        let shown = self.model.shown_value();
        let kind = self.model.kind();
        let view = cx.entity();
        let can_scrub = !disabled && !self.read_only;
        let id = self.id.clone();

        let label = div()
            .id(SharedString::from(format!("{id}-label")))
            .flex_none()
            .w(px(LABEL_WIDTH))
            .type_step(tokens::TYPE_BODY)
            .text_color(look.label)
            .overflow_hidden()
            .text_ellipsis()
            .whitespace_nowrap()
            .when(can_scrub, |d| {
                let press = view.clone();
                d.cursor(CursorStyle::ResizeLeftRight).on_mouse_down(
                    MouseButton::Left,
                    move |event, window, cx| {
                        // The label is a handle, not a focus target: keep the caret where it is.
                        window.prevent_default();
                        cx.stop_propagation();
                        let x = event.position.x.as_f32();
                        press.update(cx, |field, cx| field.press_label(x, window, cx));
                    },
                )
            })
            .child(self.label.clone());

        // Why the value can't be changed, for VoiceOver.
        let inert = if disabled {
            Some("dimmed")
        } else if self.read_only {
            Some("read-only")
        } else {
            None
        };
        let mut text = widgets::text_core(
            &self.input,
            // The focused element is this input, and it can't report being read-only itself.
            match inert {
                Some(why) => SharedString::from(format!("{}, {why}", self.label)),
                None => self.label.clone(),
            },
            self.read_only || scrubbing,
            disabled,
        );
        text = text
            .type_step(tokens::TYPE_MONO_NUMERIC)
            .tabular()
            .text_color(look.value)
            .text_right()
            .size_full();
        let value = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .child(text);

        let unit = div()
            .flex_none()
            .type_step(tokens::TYPE_CAPTION)
            .text_color(look.unit)
            .child(kind.symbol());

        // While a gesture is active, an invisible canvas listens to the pointer for the whole
        // window (the drag may leave the field) and sets the resize cursor as the fallback for a
        // pointer the host did not hide.
        let gesture_listeners = self.gesture.is_some().then(|| {
            let view = view.clone();
            canvas(
                |_, _, _| {},
                move |_, (), window, _| {
                    window.set_window_cursor_style(CursorStyle::ResizeLeftRight);
                    let moved = view.clone();
                    window.on_mouse_event(
                        move |event: &gpui::MouseMoveEvent, phase, window, cx| {
                            if !phase.capture() {
                                return;
                            }
                            let x = event.position.x.as_f32();
                            let modifiers = StepModifiers {
                                shift: event.modifiers.shift,
                                option: event.modifiers.alt,
                            };
                            let released = event.pressed_button != Some(MouseButton::Left);
                            moved.update(cx, |field, cx| {
                                if released {
                                    field.release_label(window, cx);
                                } else {
                                    field.drag_to(x, modifiers, window, cx);
                                }
                            });
                        },
                    );
                    let up = view.clone();
                    window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, window, cx| {
                        if phase.capture() && event.button == MouseButton::Left {
                            up.update(cx, |field, cx| field.release_label(window, cx));
                        }
                    });
                },
            )
            .absolute()
            .size_0()
        });

        let key_view = view.clone();
        let up_view = view.clone();
        let down_view = view.clone();
        let esc_view = view.clone();
        let inc_view = view.clone();
        let dec_view = view.clone();
        // The key that raised the action says which modifier is held: the input binds plain Up
        // and Down to `MoveUp` and `MoveDown` and Shift with them to `SelectUp` and `SelectDown`.
        // (Option with an arrow is unbound, so it comes through `on_key_down` below.)
        let step_key = |direction: StepDirection, modifiers: StepModifiers, view: Entity<Self>| {
            move |window: &mut Window, cx: &mut App| {
                view.update(cx, |field, cx| field.step(direction, modifiers, window, cx));
                cx.stop_propagation();
            }
        };
        let fine = StepModifiers {
            shift: true,
            option: false,
        };
        let step_up = step_key(StepDirection::Up, StepModifiers::NONE, up_view);
        let step_down = step_key(StepDirection::Down, StepModifiers::NONE, down_view);
        let step_up_select = step_key(StepDirection::Up, fine, view.clone());
        let step_down_select = step_key(StepDirection::Down, fine, view.clone());

        let frame = div()
            .id(id.clone())
            .role(Role::SpinButton)
            .aria_label(self.label.clone())
            .aria_value(self.model.accessible_value())
            .aria_numeric_value(shown)
            .aria_min_numeric_value(limits.min())
            .aria_max_numeric_value(limits.max())
            .aria_numeric_value_step(limits.step())
            .when_some(self.message(), |d, (m, _)| {
                // No aria_invalid in this GPUI: the description carries the problem.
                d.aria_description(if m.danger {
                    SharedString::from(format!("Invalid. {}", m.text))
                } else {
                    m.text
                })
            })
            .when(disabled, |d| d.aria_description("Dimmed"))
            .when(!disabled && self.read_only, |d| {
                d.aria_description("Read-only")
            })
            // Only a value that can change offers to change.
            .when(inert.is_none(), |d| {
                d.on_a11y_action(gpui::accesskit::Action::Increment, move |_, window, cx| {
                    inc_view.update(cx, |field, cx| {
                        field.step(StepDirection::Up, StepModifiers::NONE, window, cx);
                    });
                })
                .on_a11y_action(
                    gpui::accesskit::Action::Decrement,
                    move |_, window, cx| {
                        dec_view.update(cx, |field, cx| {
                            field.step(StepDirection::Down, StepModifiers::NONE, window, cx);
                        });
                    },
                )
            })
            .relative()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .w_full()
            .h(px(tokens::SIZE_CONTROL_REGULAR))
            .px(px(tokens::SPACE_2))
            .rounded(px(tokens::RADIUS_FIELD))
            .border_1()
            .border_color(look.border)
            .when_some(look.fill, Styled::bg)
            .when(live_hover, |d| {
                d.hover(|s| {
                    let s = s.border_color(c.border_control);
                    match hover_fill {
                        Some(fill) => s.bg(fill),
                        None => s,
                    }
                })
            })
            // Up and Down (and Shift or Option with them) step instead of moving a caret that a
            // single line does not have. The input engine binds these keys to actions, so they
            // are taken in the capture phase before it sees them.
            .capture_action(move |_: &widgets::actions::MoveUp, window, cx| {
                step_up(window, cx);
            })
            .capture_action(move |_: &widgets::actions::MoveDown, window, cx| {
                step_down(window, cx);
            })
            .capture_action(move |_: &widgets::actions::SelectUp, window, cx| {
                step_up_select(window, cx);
            })
            // Cmd-Option with an arrow adds a cursor in the engine, which a number has no use
            // for: swallow it so it does nothing. (Shift-Option arrows are not bound on macOS and
            // reach `on_key_down` below as a 1x step.)
            .capture_action(|_: &widgets::actions::AddCursorAbove, _, cx| cx.stop_propagation())
            .capture_action(|_: &widgets::actions::AddCursorBelow, _, cx| cx.stop_propagation())
            .capture_action(move |_: &widgets::actions::SelectDown, window, cx| {
                step_down_select(window, cx);
            })
            // Option with an arrow has no binding in the input, so it arrives as a key press.
            .on_key_down(move |event, window, cx| {
                let direction = match event.keystroke.key.as_str() {
                    "up" => StepDirection::Up,
                    "down" => StepDirection::Down,
                    _ => return,
                };
                let m = event.keystroke.modifiers;
                if m.platform || m.control {
                    return;
                }
                let modifiers = StepModifiers {
                    shift: m.shift,
                    option: m.alt,
                };
                key_view.update(cx, |field, cx| field.step(direction, modifiers, window, cx));
                cx.stop_propagation();
            })
            .on_action(move |_: &widgets::actions::Escape, window, cx| {
                let consumed = esc_view.update(cx, |field, cx| field.on_escape(window, cx));
                if !consumed {
                    cx.propagate();
                }
            })
            .child(label)
            .child(value)
            .child(unit)
            .children(gesture_listeners)
            .when(look.ring, |d| {
                d.child(button_focus_ring(&c, tokens::RADIUS_FIELD))
            });

        let message = self.message().map(|(message, assertive)| {
            let color = if message.danger {
                c.status_danger
            } else {
                c.status_warning
            };
            let region = widgets::live_region(
                SharedString::from(format!("{id}-message")),
                message.text,
                assertive,
            )
            .type_step(tokens::TYPE_CAPTION)
            .line_height(px(tokens::TYPE_CAPTION.line))
            .text_color(color);
            let fade = cx.motion_fast();
            let danger = message.danger;
            let selector = format!("{id}-hint");
            let holder = div()
                .debug_selector(move || selector)
                .id(SharedString::from(format!("{id}-message-holder")))
                .when(danger, |d| d.mt(px(tokens::SPACE_1)))
                // A transient hint floats under the field instead of pushing the rows below it
                // down and back up; the owner must leave `space.1` plus a caption line free
                // there and must not clip it. The invalid message stays in flow.
                .when(!danger, |d| {
                    d.absolute()
                        .left_0()
                        .w_full()
                        .top(px(tokens::SIZE_CONTROL_REGULAR + tokens::SPACE_1))
                })
                .child(region);
            if fade.is_zero() {
                holder.into_any_element()
            } else {
                holder
                    .with_animation(
                        gpui::ElementId::NamedInteger(
                            format!(
                                "{id}-message-fade-{}",
                                if danger { "danger" } else { "hint" }
                            )
                            .into(),
                            self.hint_generation as u64,
                        ),
                        gpui::Animation::new(fade).with_easing(ease_out),
                        Styled::opacity,
                    )
                    .into_any_element()
            }
        });

        div()
            .relative()
            .flex()
            .flex_col()
            .w_full()
            .child(frame)
            .children(message)
    }
}

/// `motion.fast` easing: ease-out (cubic).
fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use crate::theme;
    use crate::tokens::Material;

    fn colors(dark: bool) -> Colors {
        theme::colors(dark, Material::Opaque)
    }

    #[test]
    fn looks_follow_the_state_matrix() {
        for dark in [false, true] {
            let c = colors(dark);
            let rest = field_look(&c, FieldState::default());
            assert_eq!(rest.fill, Some(c.surface_input));
            assert_eq!(rest.border, c.border_hairline, "rest: hairline");
            assert_eq!(rest.label, c.text_secondary);
            assert_eq!(rest.value, c.text_primary);
            assert!(!rest.ring);

            let hover = field_look(
                &c,
                FieldState {
                    hover: true,
                    ..FieldState::default()
                },
            );
            assert_ne!(hover.fill, rest.fill, "hover washes the field");
            assert_eq!(hover.border, c.border_control, "hover: control outline");

            let focus = field_look(
                &c,
                FieldState {
                    focused: true,
                    hover: true,
                    ..FieldState::default()
                },
            );
            assert!(focus.ring);
            assert_eq!(focus.fill, rest.fill, "no hover wash while focused");

            let scrub = field_look(
                &c,
                FieldState {
                    scrubbing: true,
                    ..FieldState::default()
                },
            );
            assert_eq!(scrub.label, c.accent_text, "scrubbing: accent.text label");
            assert_eq!(scrub.value, c.text_primary);

            let bad = field_look(
                &c,
                FieldState {
                    invalid: true,
                    focused: true,
                    ..FieldState::default()
                },
            );
            assert_eq!(bad.border, c.status_danger, "invalid: danger outline");
            assert!(bad.ring, "the ring still shows focus");

            let off = field_look(
                &c,
                FieldState {
                    disabled: true,
                    focused: true,
                    invalid: true,
                    ..FieldState::default()
                },
            );
            assert_eq!(off.value, c.text_disabled);
            assert_eq!(off.fill, Some(c.control_disabled));
            assert!(!off.ring, "a dimmed field shows no ring");

            let ro = field_look(
                &c,
                FieldState {
                    read_only: true,
                    ..FieldState::default()
                },
            );
            assert_eq!(ro.fill, None);
            assert_eq!(ro.border, c.border_hairline.opacity(0.0), "no box at rest");
            let ro_focus = field_look(
                &c,
                FieldState {
                    read_only: true,
                    focused: true,
                    ..FieldState::default()
                },
            );
            assert_eq!(ro_focus.border, c.border_hairline);
            assert!(ro_focus.ring, "its value can be focused and copied");
        }
    }

    #[test]
    fn events_map_onto_inspector_events() {
        let key = RowKey::from("width");
        let commit = NumberCommit {
            value: 12.5,
            previous: 10.0,
            clamp: None,
        };
        assert_eq!(
            NumberFieldEvent::Commit(commit).to_inspector(&key, NumberKind::Length),
            Ok(InspectorEvent::Commit {
                key: key.clone(),
                value: crate::model::PropValue::length(12.5).expect("finite"),
            })
        );
        assert_eq!(
            NumberFieldEvent::Preview(30.0).to_inspector(&key, NumberKind::Angle),
            Ok(InspectorEvent::Preview {
                key: key.clone(),
                value: crate::model::PropValue::angle(30.0).expect("finite"),
            })
        );
        assert_eq!(
            NumberFieldEvent::PreviewEnd.to_inspector(&key, NumberKind::Length),
            Ok(InspectorEvent::PreviewEnd { key: key.clone() })
        );
        assert!(
            NumberFieldEvent::Preview(f64::NAN)
                .to_inspector(&key, NumberKind::Length)
                .is_err()
        );
    }
}
