//! The sidebar tree view model (`TreeModel`) and its events.
//!
//! Rows are stored **flattened in display order** (pre-order), each with a `depth`. This is the
//! shape the custom accessible tree needs (`docs/specs/ui-spike/a11y-gaps.md`): every row carries
//! its level and expanded state, and because `accesskit_macos` exposes neither natively, the
//! component puts them in the label ([`TreeRow::accessibility_label`]).

use std::collections::HashSet;

use super::{ItemIcon, RowKey, RowState};

/// One row of the tree.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeRow {
    /// Opaque key assigned by `cad-app`.
    pub key: RowKey,
    /// Nesting depth; 0 for top-level rows. The accessibility level is `depth + 1`.
    pub depth: u16,
    /// User-visible name.
    pub label: String,
    /// Semantic icon.
    pub icon: ItemIcon,
    /// Health of the item.
    pub state: RowState,
    /// `None` for a leaf; `Some(true | false)` for a row that can be expanded or collapsed.
    pub expanded: Option<bool>,
    /// Whether the row is in the current selection (projected from `cad-app`'s `Selection`).
    pub selected: bool,
}

impl TreeRow {
    /// A leaf row in the `Ok` state, not selected.
    #[must_use]
    pub fn leaf(
        key: impl Into<RowKey>,
        depth: u16,
        label: impl Into<String>,
        icon: ItemIcon,
    ) -> Self {
        Self {
            key: key.into(),
            depth,
            label: label.into(),
            icon,
            state: RowState::Ok,
            expanded: None,
            selected: false,
        }
    }

    /// An expandable row (folder or a feature with children) in the `Ok` state.
    #[must_use]
    pub fn branch(
        key: impl Into<RowKey>,
        depth: u16,
        label: impl Into<String>,
        icon: ItemIcon,
        expanded: bool,
    ) -> Self {
        Self {
            expanded: Some(expanded),
            ..Self::leaf(key, depth, label, icon)
        }
    }

    /// Returns the row with `state` replaced.
    #[must_use]
    pub fn with_state(mut self, state: RowState) -> Self {
        self.state = state;
        self
    }

    /// Returns the row with `selected` replaced.
    #[must_use]
    pub fn with_selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// The 1-based accessibility level (`aria_level`).
    #[must_use]
    pub fn level(&self) -> usize {
        usize::from(self.depth) + 1
    }

    /// The accessibility label with the state suffixes that `accesskit_macos` can't expose
    /// natively (a11y-gaps.md): the name, then the row state if it isn't `Ok`, then the
    /// expanded state for an expandable row, then the level. For example
    /// `"Bodies, collapsed, level 2"` or `"Fillet 1, failed to build, level 3"`. The error message
    /// itself is not in the label; it is the row's accessibility description.
    #[must_use]
    pub fn accessibility_label(&self) -> String {
        let mut out = self.label.clone();
        match self.state {
            RowState::Ok => {}
            RowState::Suppressed => out.push_str(", suppressed"),
            RowState::Error(_) => out.push_str(", failed to build"),
            RowState::AiMade => out.push_str(", made by Claude"),
        }
        match self.expanded {
            Some(true) => out.push_str(", expanded"),
            Some(false) => out.push_str(", collapsed"),
            None => {}
        }
        out.push_str(", level ");
        out.push_str(&self.level().to_string());
        out
    }
}

/// The whole tree, flattened in display order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TreeModel {
    /// Rows in pre-order. Invariants are checked by [`TreeModel::validate`].
    pub rows: Vec<TreeRow>,
    /// The primary selected row (the keyboard cursor): where arrow keys start from. Projected
    /// from `cad-app`'s selection like [`TreeRow::selected`]; `None` when nothing is selected.
    pub primary: Option<RowKey>,
}

/// A navigation key the tree understands (the component maps keystrokes to these).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavKey {
    /// Up arrow: the previous visible row.
    Up,
    /// Down arrow: the next visible row.
    Down,
    /// Left arrow: collapse, or move to the parent.
    Left,
    /// Right arrow: expand, or move to the first child.
    Right,
    /// Home: the first visible row.
    Home,
    /// End: the last visible row.
    End,
}

/// Why a [`TreeModel`] is malformed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TreeModelError {
    /// The first row is not at depth 0.
    #[error("the first row is not at depth 0")]
    FirstRowNotTopLevel,
    /// A row is more than one level deeper than the row before it (index of the row).
    #[error("row {0} is more than one level below its predecessor")]
    DepthJump(usize),
    /// Two rows share a key.
    #[error("duplicate row key {0}")]
    DuplicateKey(RowKey),
    /// A row has children but `expanded` is `None` (index of the row).
    #[error("row {0} has children but no expanded state")]
    ParentWithoutExpandedState(usize),
}

impl TreeModel {
    /// The empty tree (the sidebar shows its empty state).
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// Whether there are no rows.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Finds a row by key.
    #[must_use]
    pub fn row(&self, key: &RowKey) -> Option<&TreeRow> {
        self.rows.iter().find(|r| &r.key == key)
    }

    /// Whether the row at `index` has children (the next row is deeper).
    #[must_use]
    pub fn has_children(&self, index: usize) -> bool {
        match (
            self.rows.get(index),
            index.checked_add(1).and_then(|i| self.rows.get(i)),
        ) {
            (Some(row), Some(next)) => next.depth > row.depth,
            _ => false,
        }
    }

    /// Rows that are on screen: every row whose ancestors are all expanded, in display order.
    /// Keyboard navigation (arrow keys) walks this list.
    pub fn visible_rows(&self) -> impl Iterator<Item = &TreeRow> {
        // `hide_below`: while set, rows deeper than this depth are inside a collapsed ancestor.
        let mut hide_below: Option<u16> = None;
        self.rows.iter().filter(move |row| {
            if let Some(d) = hide_below {
                if row.depth > d {
                    return false;
                }
                hide_below = None;
            }
            if row.expanded == Some(false) {
                hide_below = Some(row.depth);
            }
            true
        })
    }

    /// The keys of the visible rows from `from` to `to`, inclusive, in display order whichever
    /// comes first. Used for [`SelectMode::Extend`]. `None` if either row is not visible.
    #[must_use]
    pub fn visible_range(&self, from: &RowKey, to: &RowKey) -> Option<Vec<RowKey>> {
        let visible: Vec<&TreeRow> = self.visible_rows().collect();
        let a = visible.iter().position(|r| &r.key == from)?;
        let b = visible.iter().position(|r| &r.key == to)?;
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        Some(
            visible
                .get(lo..=hi)?
                .iter()
                .map(|r| r.key.clone())
                .collect(),
        )
    }

    /// The event a navigation key produces, starting from the [`TreeModel::primary`] row (the
    /// keyboard cursor), or `None` when the key does nothing there.
    ///
    /// - Up, Down, Home and End select a visible row (`Replace`, or `Extend` with `extend`).
    ///   They don't wrap. With no cursor, Down and Home pick the first row and Up and End the
    ///   last.
    /// - Left collapses an expanded row, or else selects its parent. Right expands a collapsed
    ///   row, or else selects its first child. Neither extends a selection.
    #[must_use]
    pub fn nav_event(&self, key: NavKey, extend: bool) -> Option<TreeEvent> {
        let visible: Vec<&TreeRow> = self.visible_rows().collect();
        let cursor = self
            .primary
            .as_ref()
            .and_then(|p| visible.iter().position(|r| &r.key == p));
        let mode = if extend {
            SelectMode::Extend
        } else {
            SelectMode::Replace
        };
        let select = |target: usize, mode: SelectMode| {
            let row = visible.get(target)?;
            (cursor != Some(target)).then(|| TreeEvent::Select {
                key: row.key.clone(),
                mode,
            })
        };
        let last = visible.len().checked_sub(1)?;
        match key {
            NavKey::Home => select(0, mode),
            NavKey::End => select(last, mode),
            NavKey::Down => select(cursor.map_or(0, |c| (c + 1).min(last)), mode),
            NavKey::Up => select(cursor.map_or(last, |c| c.saturating_sub(1)), mode),
            NavKey::Left | NavKey::Right if extend => None,
            NavKey::Left => {
                let row = visible.get(cursor?)?;
                if row.expanded == Some(true) {
                    return Some(TreeEvent::Toggle {
                        key: row.key.clone(),
                        expanded: false,
                    });
                }
                let parent = visible
                    .get(..cursor?)?
                    .iter()
                    .rposition(|r| r.depth < row.depth)?;
                select(parent, SelectMode::Replace)
            }
            NavKey::Right => {
                let at = cursor?;
                let row = visible.get(at)?;
                match row.expanded {
                    Some(false) => Some(TreeEvent::Toggle {
                        key: row.key.clone(),
                        expanded: true,
                    }),
                    Some(true) => {
                        let next = visible.get(at + 1)?;
                        (next.depth > row.depth).then(|| TreeEvent::Select {
                            key: next.key.clone(),
                            mode: SelectMode::Replace,
                        })
                    }
                    None => None,
                }
            }
        }
    }

    /// The key of the parent of the row with `key` (the nearest earlier row that is shallower).
    #[must_use]
    pub fn parent_of(&self, key: &RowKey) -> Option<&RowKey> {
        let at = self.rows.iter().position(|r| &r.key == key)?;
        let depth = self.rows.get(at)?.depth;
        self.rows
            .get(..at)?
            .iter()
            .rev()
            .find(|r| r.depth < depth)
            .map(|r| &r.key)
    }

    /// Checks the structural invariants: the first row is top-level, depth grows by at most one
    /// per row, keys are unique, and every row with children has an expanded state.
    ///
    /// # Errors
    /// Returns the first violated invariant.
    pub fn validate(&self) -> Result<(), TreeModelError> {
        let mut seen = HashSet::with_capacity(self.rows.len());
        let mut prev_depth: Option<u16> = None;
        for (i, row) in self.rows.iter().enumerate() {
            match prev_depth {
                None if row.depth != 0 => return Err(TreeModelError::FirstRowNotTopLevel),
                Some(p) if row.depth > p.saturating_add(1) => {
                    return Err(TreeModelError::DepthJump(i));
                }
                _ => {}
            }
            if !seen.insert(&row.key) {
                return Err(TreeModelError::DuplicateKey(row.key.clone()));
            }
            if self.has_children(i) && row.expanded.is_none() {
                return Err(TreeModelError::ParentWithoutExpandedState(i));
            }
            prev_depth = Some(row.depth);
        }
        Ok(())
    }
}

/// How a click or key press changes the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectMode {
    /// Plain click or arrow key: select only this row.
    Replace,
    /// Command-click: add or remove this row.
    Toggle,
    /// Shift-click or shift-arrow: select the visible rows from the primary to this row
    /// (see [`TreeModel::visible_range`]).
    Extend,
}

/// Where a dragged row lands relative to the target row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropPosition {
    /// Just before the target, as its sibling.
    Before,
    /// Just after the target, as its sibling.
    After,
    /// As the target's last child.
    Inside,
}

/// Events the tree component emits. `cad-app` turns them into actions.
#[derive(Clone, Debug, PartialEq)]
pub enum TreeEvent {
    /// A row was clicked or reached with the keyboard.
    Select {
        /// The row.
        key: RowKey,
        /// Replace, toggle or extend.
        mode: SelectMode,
    },
    /// The disclosure triangle (or left/right arrow) was used.
    Toggle {
        /// The row.
        key: RowKey,
        /// The requested expanded state.
        expanded: bool,
    },
    /// The row was renamed inline.
    Rename {
        /// The row.
        key: RowKey,
        /// The new name, as typed (`cad-app` validates it).
        label: String,
    },
    /// The row was dragged to a new place.
    Reorder {
        /// The dragged row.
        key: RowKey,
        /// The row it was dropped on.
        target: RowKey,
        /// Where relative to `target`.
        position: DropPosition,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::fixtures::Fixture;

    fn at(tree: &mut TreeModel, key: &str) {
        tree.primary = Some(RowKey::from(key));
    }

    #[allow(clippy::unnecessary_wraps)] // compared against `Option` results
    fn select(key: &str, mode: SelectMode) -> Option<TreeEvent> {
        Some(TreeEvent::Select {
            key: RowKey::from(key),
            mode,
        })
    }

    #[allow(clippy::unnecessary_wraps)] // compared against `Option` results
    fn toggle(key: &str, expanded: bool) -> Option<TreeEvent> {
        Some(TreeEvent::Toggle {
            key: RowKey::from(key),
            expanded,
        })
    }

    #[test]
    fn up_and_down_walk_the_visible_rows_without_wrapping() {
        let mut tree = Fixture::Error.tree(); // "Sketches" is collapsed, so its children hide
        at(&mut tree, "origin");
        assert_eq!(
            tree.nav_event(NavKey::Down, false),
            select("sketches", SelectMode::Replace)
        );
        at(&mut tree, "sketches");
        assert_eq!(
            tree.nav_event(NavKey::Down, false),
            select("bodies", SelectMode::Replace),
            "the collapsed children are skipped"
        );
        assert_eq!(
            tree.nav_event(NavKey::Up, false),
            select("origin", SelectMode::Replace)
        );
        at(&mut tree, "origin");
        assert_eq!(
            tree.nav_event(NavKey::Up, false),
            None,
            "no wrap at the top"
        );
        at(&mut tree, "hole-1");
        assert_eq!(
            tree.nav_event(NavKey::Down, false),
            None,
            "no wrap at the end"
        );
    }

    #[test]
    fn shift_extends_and_home_end_jump() {
        let mut tree = Fixture::Typical.tree();
        at(&mut tree, "extrude-1");
        assert_eq!(
            tree.nav_event(NavKey::Down, true),
            select("fillet-1", SelectMode::Extend)
        );
        assert_eq!(
            tree.nav_event(NavKey::Home, false),
            select("origin", SelectMode::Replace)
        );
        assert_eq!(
            tree.nav_event(NavKey::End, true),
            select("hole-1", SelectMode::Extend)
        );
        at(&mut tree, "origin");
        assert_eq!(tree.nav_event(NavKey::Home, false), None, "already there");
    }

    #[test]
    fn with_no_cursor_down_starts_at_the_top_and_up_at_the_bottom() {
        let mut tree = Fixture::Typical.tree();
        tree.primary = None;
        assert_eq!(
            tree.nav_event(NavKey::Down, false),
            select("origin", SelectMode::Replace)
        );
        assert_eq!(
            tree.nav_event(NavKey::Up, false),
            select("hole-1", SelectMode::Replace)
        );
        assert_eq!(tree.nav_event(NavKey::Left, false), None);
        // A cursor on a hidden row counts as no cursor.
        let mut hidden = Fixture::Error.tree();
        at(&mut hidden, "sketch-1");
        assert_eq!(
            hidden.nav_event(NavKey::Down, false),
            select("origin", SelectMode::Replace)
        );
        assert_eq!(TreeModel::empty().nav_event(NavKey::Down, false), None);
    }

    #[test]
    fn left_collapses_then_goes_to_the_parent() {
        let mut tree = Fixture::Typical.tree();
        at(&mut tree, "body-1");
        assert_eq!(tree.nav_event(NavKey::Left, false), toggle("body-1", false));
        at(&mut tree, "extrude-1");
        assert_eq!(
            tree.nav_event(NavKey::Left, false),
            select("body-1", SelectMode::Replace),
            "a leaf goes to its parent"
        );
        at(&mut tree, "bodies");
        assert_eq!(tree.nav_event(NavKey::Left, false), toggle("bodies", false));
        at(&mut tree, "origin");
        assert_eq!(tree.nav_event(NavKey::Left, false), None, "top-level leaf");
        at(&mut tree, "extrude-1");
        assert_eq!(
            tree.nav_event(NavKey::Left, true),
            None,
            "shift-left is nothing"
        );
        at(&mut tree, "body-1");
        assert_eq!(
            tree.nav_event(NavKey::Right, true),
            None,
            "shift-right is nothing"
        );
    }

    #[test]
    fn right_expands_then_goes_to_the_first_child() {
        let mut tree = Fixture::Error.tree();
        at(&mut tree, "sketches");
        assert_eq!(
            tree.nav_event(NavKey::Right, false),
            toggle("sketches", true)
        );
        at(&mut tree, "bodies");
        assert_eq!(
            tree.nav_event(NavKey::Right, false),
            select("body-1", SelectMode::Replace)
        );
        at(&mut tree, "extrude-1");
        assert_eq!(tree.nav_event(NavKey::Right, false), None, "a leaf");
    }

    #[test]
    fn parent_of_finds_the_nearest_shallower_row() {
        let tree = Fixture::Typical.tree();
        let parent = |k: &str| tree.parent_of(&RowKey::from(k)).map(RowKey::as_str);
        assert_eq!(parent("extrude-1"), Some("body-1"));
        assert_eq!(parent("body-1"), Some("bodies"));
        assert_eq!(parent("sketch-2"), Some("sketches"));
        assert_eq!(parent("origin"), None);
        assert_eq!(parent("nope"), None);
    }
}
