//! Forced visual states: the override itself lives in the library
//! (`cad_ui::debug_states`) so real widgets can honour it; tests install it with `force`.
pub use cad_ui::debug_states::{VisualState, force, forced};
