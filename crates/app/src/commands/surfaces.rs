//! Command references held by surfaces other than the generated menu bar and palette (ADR 0008:
//! "Toolbar and context menus reference commands by `CommandId` only").
//!
//! Each surface lists the IDs it shows; title, icon, tooltip shortcut and enabled state come from
//! the registry. Invariant 6 checks that every ID here resolves. The toolbar's groups and order
//! were finalized in task 2.21. The sidebar rows' context menus are in [`super::context_menu`],
//! with their own test of the same rule.

/// A named list of command references.
#[derive(Debug)]
pub struct Surface {
    /// For test messages.
    pub name: &'static str,
    /// The referenced IDs, in display order.
    pub ids: &'static [&'static str],
}

/// A run of related toolbar buttons.
#[derive(Debug)]
pub struct ToolbarGroup {
    /// Element id of the group.
    pub id: &'static str,
    /// Accessibility label of the group.
    pub label: &'static str,
    /// The Select mode (not a command) comes first in this group.
    pub select_first: bool,
    /// A divider is drawn before this group.
    pub divider_before: bool,
    /// The commands, in display order.
    pub ids: &'static [&'static str],
}

/// The toolbar's groups, leading side (section 10.2): the sidebar toggle, the modeling tools
/// (after the Select mode), then Export behind a divider.
pub const TOOLBAR_LEADING: &[ToolbarGroup] = &[
    ToolbarGroup {
        id: "group-panels",
        label: "Sidebar",
        select_first: false,
        divider_before: false,
        ids: &["view.toggle_sidebar"],
    },
    ToolbarGroup {
        id: "group-tools",
        label: "Modeling tools",
        select_first: true,
        divider_before: false,
        ids: &[
            "sketch.new",
            "feature.extrude",
            "feature.revolve",
            "feature.fillet",
        ],
    },
    ToolbarGroup {
        id: "group-export",
        label: "Export",
        select_first: false,
        divider_before: true,
        ids: &["export.stl"],
    },
];

/// The toolbar's groups, trailing side: the command palette and the inspector toggle.
pub const TOOLBAR_TRAILING: &[ToolbarGroup] = &[ToolbarGroup {
    id: "group-view",
    label: "View",
    select_first: false,
    divider_before: false,
    ids: &["app.command_palette", "view.toggle_inspector"],
}];

/// The appearance commands the theme control shows (task 2.22 replaces it with the segmented
/// control).
pub const TOOLBAR_THEME: &[&str] = &["app.theme_system", "app.theme_light", "app.theme_dark"];

/// Every command the toolbar shows (the groups above and the theme control), for invariant 6.
pub const TOOLBAR: Surface = Surface {
    name: "toolbar",
    ids: &[
        "view.toggle_sidebar",
        "sketch.new",
        "feature.extrude",
        "feature.revolve",
        "feature.fillet",
        "export.stl",
        "app.command_palette",
        "view.toggle_inspector",
        "app.theme_system",
        "app.theme_light",
        "app.theme_dark",
    ],
};

/// Every surface that references commands by ID. Context menus are checked separately.
pub const ALL: &[Surface] = &[TOOLBAR];

#[cfg(test)]
mod tests {
    use super::*;

    /// `TOOLBAR.ids` is exactly the groups plus the theme control, in order.
    #[test]
    fn toolbar_ids_are_the_groups_in_order() {
        let from_groups: Vec<&str> = TOOLBAR_LEADING
            .iter()
            .chain(TOOLBAR_TRAILING)
            .flat_map(|g| g.ids.iter().copied())
            .chain(TOOLBAR_THEME.iter().copied())
            .collect();
        assert_eq!(from_groups, TOOLBAR.ids);
    }
}
