//! Command references held by surfaces other than the generated menu bar and palette (ADR 0008:
//! "Toolbar and context menus reference commands by `CommandId` only").
//!
//! Each surface lists the IDs it shows; title, icon, tooltip shortcut and enabled state come from
//! the registry. Invariant 6 checks that every ID here resolves. Task 2.21 owns the toolbar's
//! final contents and order; Phase 2 has no context menus yet.

/// A named list of command references.
#[derive(Debug)]
pub struct Surface {
    /// For test messages.
    pub name: &'static str,
    /// The referenced IDs, in display order.
    pub ids: &'static [&'static str],
}

/// Toolbar command buttons (the Select tool is a mode, not a command). Seed from the Phase 1
/// toolbar; task 2.21 finalizes it.
pub const TOOLBAR: Surface = Surface {
    name: "toolbar",
    ids: &[
        "sketch.new",
        "feature.extrude",
        "app.theme_system",
        "app.theme_light",
        "app.theme_dark",
    ],
};

/// Every surface that references commands by ID. Add context menus and palette sections here.
pub const ALL: &[Surface] = &[TOOLBAR];
