//! cadApp's UI layer (ADR 0007): design tokens, the theme mapping, the `widgets` seam over
//! gpui-component, and (from Phase 2 on) the reusable components and their view models.
//!
//! Depends on no `cad-*` crate and makes no `AppKit` calls: platform facts (appearance, Reduce
//! Transparency, Reduce Motion) are queried by `cad-app` and passed in as plain values.

pub mod debug_states;
pub mod inspector;
pub mod menu;
pub mod model;
pub mod motion;
pub mod number_field;
pub mod palette;
pub mod popover;
pub mod segmented;
pub mod settings;
pub mod shell;
pub mod switch;
pub mod theme;
pub mod timeline;
pub mod toast;
pub mod tokens;
pub mod toolbar;
pub mod tree;
pub mod widgets;

pub use theme::is_dark;
pub use widgets::Root;

/// Name of this crate, used for startup diagnostics.
pub const NAME: &str = env!("CARGO_PKG_NAME");
