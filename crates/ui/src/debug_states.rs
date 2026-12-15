//! Debug override for forced visual states (hover, pressed, focus, disabled), so golden tests
//! render interaction states deterministically instead of moving a real pointer (ADR 0010).
//!
//! Real widgets call `cad_ui::debug_states::forced(cx, id)` while rendering and, when it returns
//! `Some(state)`, paint that state instead of reading the pointer or focus. When the override is
//! not installed (always, in a release build) the call is one failed `try_global` lookup.

use gpui::{App, Global};
use std::collections::HashMap;

/// A visual interaction state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisualState {
    /// Default.
    Rest,
    /// Pointer over.
    Hover,
    /// Pointer down.
    Pressed,
    /// Keyboard focus ring.
    Focus,
    /// Disabled.
    Disabled,
}

#[derive(Default)]
struct ForcedStates(HashMap<String, VisualState>);
impl Global for ForcedStates {}

/// The forced state for the element named `id`, if the override is installed and sets one.
/// No allocation: callers pass a static or already-owned id.
#[must_use]
pub fn forced(cx: &App, id: &str) -> Option<VisualState> {
    cx.try_global::<ForcedStates>()?.0.get(id).copied()
}

/// Forces the element named `id` to paint in `state`. Debug builds only (tests).
#[cfg(debug_assertions)]
pub fn force(cx: &mut App, id: &str, state: VisualState) {
    cx.default_global::<ForcedStates>()
        .0
        .insert(id.to_string(), state);
}
