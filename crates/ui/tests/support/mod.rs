//! Shared test support for `cad-ui` (task 2.15, ADR 0010). Dev-only: it lives under `tests/`, so
//! it is never part of the library and `gpui`'s `test-support` feature never reaches a normal build.
//!
//! - `golden`: `assert_golden` (headless capture, both themes, masked viewport, `UPDATE_GOLDENS=1`).
//! - `a11y`: `assert_a11y`, `assert_no_unlabeled`, `tab_order` over the logical accessibility tree.
//! - `states`: forced hover/pressed/focus/disabled through a debug override (no real pointer).
//! - `fixture`: a small view with fixed hard-coded colours, used by the harness self-tests.
#![allow(
    dead_code,
    clippy::missing_panics_doc,
    clippy::must_use_candidate,
    clippy::unreadable_literal,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::doc_markdown,
    clippy::collapsible_if,
    clippy::manual_unwrap_or_default,
    clippy::unnecessary_debug_formatting
)]

pub mod a11y;
pub mod fixture;
pub mod golden;
pub mod states;
pub mod toolbar_fx;

/// Colour scheme a golden is rendered in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    /// Light theme.
    Light,
    /// Dark theme.
    Dark,
}

impl Scheme {
    /// Both schemes, in the order goldens are produced.
    pub const BOTH: [Scheme; 2] = [Scheme::Light, Scheme::Dark];

    /// File-name suffix.
    pub fn suffix(self) -> &'static str {
        match self {
            Scheme::Light => "light",
            Scheme::Dark => "dark",
        }
    }
}
