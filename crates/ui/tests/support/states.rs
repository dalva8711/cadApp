//! Forced visual states: the override itself lives in the library
//! (`cad_ui::debug_states`) so real widgets can honour it; tests install it with `force`.
#[allow(unused_imports)] // Each test binary uses a subset.
pub use cad_ui::debug_states::{VisualState, force, forced};
