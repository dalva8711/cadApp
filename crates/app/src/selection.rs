//! The selection model (ADR 0007, Phase 2 architecture memo §2.2).
//!
//! - [`SelectionSet`] is the pure logic: an ordered list of keys with the **primary item last**,
//!   plus a separate hover. Unit-testable without GPUI.
//! - [`Selection`] is the thin GPUI entity around it. Tree, viewport and inspector change the
//!   selection only through [`Selection::set`], [`Selection::toggle`], [`Selection::extend`] and
//!   [`Selection::clear`],
//!   each of which emits **at most one** [`SelectionChanged`] (exactly one when the items change,
//!   none for a no-op). Hover is separate: [`Selection::set_hover`] emits [`HoverChanged`] only.
//!
//! Selection changes are not undo steps and hover never touches undo. The persistent reference
//! type (`EntityRef`) arrives in `cad-doc` in Phase 3 or 5; until then [`SelKey`] wraps the
//! fixture row keys.

use cad_ui::model::RowKey;
use gpui::{Context, EventEmitter};

/// Opaque app-side key of a selectable item. Phase 2: a fixture row key.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SelKey(RowKey);

impl SelKey {
    /// The view-model key this selection key maps to.
    #[must_use]
    pub fn row_key(&self) -> &RowKey {
        &self.0
    }
}

impl From<RowKey> for SelKey {
    fn from(key: RowKey) -> Self {
        Self(key)
    }
}

impl From<&str> for SelKey {
    fn from(key: &str) -> Self {
        Self(RowKey::from(key))
    }
}

/// Pure selection state. Every mutator returns whether the selected items changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SelectionSet {
    /// Selected items, unique, with the primary item last.
    items: Vec<SelKey>,
    /// Where a shift-extension starts: set by Replace and Toggle, unchanged by Extend, so a
    /// repeated shift-click extends from the original anchor (as in Finder).
    anchor: Option<SelKey>,
    /// The item under the pointer, independent of the selection.
    hover: Option<SelKey>,
}

impl SelectionSet {
    /// Selected items in order; the primary item is last.
    #[must_use]
    pub fn items(&self) -> &[SelKey] {
        &self.items
    }

    /// The primary (most recently added) item.
    #[must_use]
    pub fn primary(&self) -> Option<&SelKey> {
        self.items.last()
    }

    /// The anchor of shift-extension, if any.
    #[must_use]
    pub fn anchor(&self) -> Option<&SelKey> {
        self.anchor.as_ref()
    }

    /// Whether `key` is selected.
    #[must_use]
    pub fn contains(&self, key: &SelKey) -> bool {
        self.items.contains(key)
    }

    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "used by the viewport and inspector later")
    )]
    /// Whether nothing is selected.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "used by the viewport and inspector later")
    )]
    /// Number of selected items.
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "used by the viewport and inspector later")
    )]
    /// The hovered item.
    #[must_use]
    pub fn hover(&self) -> Option<&SelKey> {
        self.hover.as_ref()
    }

    /// Replaces the selection with `keys`, in order. Duplicates keep their **last** position, so
    /// the last key given is the primary. Returns whether the items changed.
    pub fn set(&mut self, keys: impl IntoIterator<Item = SelKey>) -> bool {
        let mut next: Vec<SelKey> = Vec::new();
        for key in keys {
            next.retain(|k| k != &key);
            next.push(key);
        }
        self.anchor = next.last().cloned();
        if next == self.items {
            return false;
        }
        self.items = next;
        true
    }

    /// Shift-click (`SelectMode::Extend`): selects `range` (the visible rows from the anchor to
    /// `target`, in any order) with `target` as the new primary. Returns whether the
    /// items changed.
    pub fn extend(&mut self, range: impl IntoIterator<Item = SelKey>, target: SelKey) -> bool {
        let anchor = self.anchor.clone().or_else(|| Some(target.clone()));
        let changed = self.set(range.into_iter().chain(std::iter::once(target)));
        self.anchor = anchor;
        changed
    }

    /// Adds `key` as the new primary if it isn't selected, or removes it if it is (the previous
    /// item then becomes primary). Always changes the items, so always returns `true`.
    pub fn toggle(&mut self, key: SelKey) -> bool {
        if let Some(pos) = self.items.iter().position(|k| k == &key) {
            self.items.remove(pos);
            // Removing the anchor hands it to the new primary.
            if self.anchor.as_ref() == Some(&key) {
                self.anchor = self.items.last().cloned();
            }
        } else {
            self.anchor = Some(key.clone());
            self.items.push(key);
        }
        true
    }

    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "used by the viewport and inspector later")
    )]
    /// Deselects everything; hover is untouched. Returns whether anything was selected.
    pub fn clear(&mut self) -> bool {
        if self.items.is_empty() {
            self.anchor = None;
            return false;
        }
        self.items.clear();
        self.anchor = None;
        true
    }

    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "used by the viewport and inspector later")
    )]
    /// Sets the hovered item. Returns whether it changed. Never touches the selected items.
    pub fn set_hover(&mut self, key: Option<SelKey>) -> bool {
        if self.hover == key {
            return false;
        }
        self.hover = key;
        true
    }
}

/// Emitted once per [`Selection`] call that changed the selected items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelectionChanged;

/// Emitted when the hovered item changes. Separate from [`SelectionChanged`] so observers of the
/// selection don't redo work on every pointer move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HoverChanged;

/// The GPUI selection entity: a [`SelectionSet`] that emits change events.
#[derive(Debug, Default)]
pub struct Selection {
    state: SelectionSet,
}

impl EventEmitter<SelectionChanged> for Selection {}
impl EventEmitter<HoverChanged> for Selection {}

impl Selection {
    /// The current state (read-only).
    #[must_use]
    pub fn state(&self) -> &SelectionSet {
        &self.state
    }

    /// Replaces the selection; see [`SelectionSet::set`].
    pub fn set(&mut self, keys: impl IntoIterator<Item = SelKey>, cx: &mut Context<Self>) {
        let changed = self.state.set(keys);
        Self::changed(changed, cx);
    }

    /// Extends to a range; see [`SelectionSet::extend`].
    pub fn extend(
        &mut self,
        range: impl IntoIterator<Item = SelKey>,
        target: SelKey,
        cx: &mut Context<Self>,
    ) {
        let changed = self.state.extend(range, target);
        Self::changed(changed, cx);
    }

    /// Toggles one item; see [`SelectionSet::toggle`].
    pub fn toggle(&mut self, key: SelKey, cx: &mut Context<Self>) {
        let changed = self.state.toggle(key);
        Self::changed(changed, cx);
    }

    #[expect(dead_code, reason = "used by the viewport and inspector later")]
    /// Deselects everything; see [`SelectionSet::clear`].
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        let changed = self.state.clear();
        Self::changed(changed, cx);
    }

    #[expect(dead_code, reason = "used by the viewport and inspector later")]
    /// Sets the hovered item; emits [`HoverChanged`] only.
    pub fn set_hover(&mut self, key: Option<SelKey>, cx: &mut Context<Self>) {
        if self.state.set_hover(key) {
            cx.emit(HoverChanged);
            cx.notify();
        }
    }

    fn changed(changed: bool, cx: &mut Context<Self>) {
        if changed {
            cx.emit(SelectionChanged);
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(set: &SelectionSet) -> Vec<&str> {
        set.items().iter().map(|k| k.row_key().as_str()).collect()
    }

    fn k(s: &str) -> SelKey {
        SelKey::from(s)
    }

    #[test]
    fn starts_empty() {
        let s = SelectionSet::default();
        assert!(s.is_empty());
        assert_eq!(s.primary(), None);
        assert_eq!(s.hover(), None);
    }

    #[test]
    fn set_replaces_and_primary_is_last() {
        let mut s = SelectionSet::default();
        assert!(s.set([k("a"), k("b"), k("c")]));
        assert_eq!(keys(&s), ["a", "b", "c"]);
        assert_eq!(s.primary(), Some(&k("c")));
        assert!(s.set([k("d")]));
        assert_eq!(keys(&s), ["d"]);
    }

    #[test]
    fn set_dedupes_keeping_last_position() {
        let mut s = SelectionSet::default();
        s.set([k("a"), k("b"), k("a")]);
        assert_eq!(keys(&s), ["b", "a"]);
        assert_eq!(s.primary(), Some(&k("a")));
    }

    #[test]
    fn set_to_same_items_is_a_no_op() {
        let mut s = SelectionSet::default();
        s.set([k("a"), k("b")]);
        assert!(!s.set([k("a"), k("b")]));
        // Same items in a different order changes the primary, so it is a change.
        assert!(s.set([k("b"), k("a")]));
        assert!(!SelectionSet::default().set([]));
    }

    #[test]
    fn toggle_adds_as_primary_and_removes() {
        let mut s = SelectionSet::default();
        assert!(s.toggle(k("a")));
        assert!(s.toggle(k("b")));
        assert_eq!(s.primary(), Some(&k("b")));
        assert!(s.toggle(k("b")));
        assert_eq!(keys(&s), ["a"]);
        assert_eq!(s.primary(), Some(&k("a")));
        assert!(s.toggle(k("a")));
        assert!(s.is_empty());
    }

    #[test]
    fn toggle_removing_a_middle_item_keeps_order() {
        let mut s = SelectionSet::default();
        s.set([k("a"), k("b"), k("c")]);
        s.toggle(k("b"));
        assert_eq!(keys(&s), ["a", "c"]);
        assert_eq!(s.primary(), Some(&k("c")));
    }

    #[test]
    fn clear_reports_change_only_when_non_empty() {
        let mut s = SelectionSet::default();
        assert!(!s.clear());
        s.set([k("a")]);
        assert!(s.clear());
        assert!(s.is_empty());
        assert!(!s.clear());
    }

    #[test]
    fn hover_is_independent_of_selection() {
        let mut s = SelectionSet::default();
        s.set([k("a")]);
        assert!(s.set_hover(Some(k("b"))));
        assert!(!s.set_hover(Some(k("b"))));
        assert_eq!(keys(&s), ["a"], "hover never changes the items");
        assert!(!s.contains(&k("b")));
        s.clear();
        assert_eq!(s.hover(), Some(&k("b")), "clear never changes hover");
        assert!(s.set_hover(None));
        assert_eq!(s.hover(), None);
    }

    #[test]
    fn extend_makes_the_target_primary() {
        let mut s = SelectionSet::default();
        s.set([k("b")]);
        // Range in display order, target above the old primary.
        assert!(s.extend([k("a"), k("b")], k("a")));
        assert_eq!(keys(&s), ["b", "a"]);
        assert_eq!(s.primary(), Some(&k("a")));
        assert!(!s.extend([k("a"), k("b")], k("a")), "same range is a no-op");
    }

    #[test]
    fn anchor_is_set_by_replace_and_toggle_and_kept_by_extend() {
        let mut s = SelectionSet::default();
        s.set([k("c")]);
        assert_eq!(s.anchor(), Some(&k("c")));
        // Shift-click d, then e, then b: each extends from c, not from the last target.
        s.extend([k("c"), k("d")], k("d"));
        assert_eq!(s.anchor(), Some(&k("c")));
        s.extend([k("c"), k("d"), k("e")], k("e"));
        assert_eq!(keys(&s), ["c", "d", "e"]);
        s.extend([k("b"), k("c")], k("b"));
        assert_eq!(keys(&s), ["c", "b"], "the range replaces the old one");
        assert_eq!(s.anchor(), Some(&k("c")));
        s.toggle(k("z"));
        assert_eq!(s.anchor(), Some(&k("z")));
        s.toggle(k("z"));
        assert_eq!(
            s.anchor(),
            Some(&k("b")),
            "removing the anchor passes it on"
        );
        s.clear();
        assert_eq!(s.anchor(), None);
        // Extending with no selection anchors at the target.
        s.extend([k("q")], k("q"));
        assert_eq!(s.anchor(), Some(&k("q")));
    }

    #[test]
    fn contains_and_len() {
        let mut s = SelectionSet::default();
        s.set([k("a"), k("b")]);
        assert_eq!(s.len(), 2);
        assert!(s.contains(&k("a")));
        assert!(!s.contains(&k("z")));
    }
}
