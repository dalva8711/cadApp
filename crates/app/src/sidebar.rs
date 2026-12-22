//! The sidebar's state and the glue between the tree component and the [`Selection`] entity
//! (task 2.23).
//!
//! `cad-ui`'s `Tree` renders a `TreeModel` and emits `TreeEvent`s. This module owns what the
//! tree must not: the expanded flags and the selection. [`SidebarState::project`] builds the
//! model for a frame from the base tree plus the selection; [`plan`] turns an event into a
//! selection change and an expansion change (pure, so it is unit-tested without GPUI); and
//! [`SidebarState::apply`] performs them, each selection change going through the `Selection`
//! entity so it emits one `SelectionChanged` and the viewport and inspector hear about it.

use cad_ui::model::{RowKey, SelectMode, TreeEvent, TreeModel};
use gpui::{App, Entity};

use crate::selection::{SelKey, Selection, SelectionSet};

/// What an event does to the selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SelectionOp {
    /// Replace the selection.
    Set(Vec<SelKey>),
    /// Toggle one item.
    Toggle(SelKey),
    /// Select the range from the anchor to `target`.
    Extend {
        /// The visible rows in the range.
        range: Vec<SelKey>,
        /// The new primary.
        target: SelKey,
    },
}

/// What a tree event asks for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// The selection change, if any.
    pub selection: Option<SelectionOp>,
    /// The expanded state to set, if any.
    pub expand: Option<(RowKey, bool)>,
}

/// Decides what `event` does, given the tree as displayed and the selection.
///
/// - Select: `Replace` sets, `Toggle` toggles, `Extend` selects the visible rows from the anchor
///   (if it isn't visible, from the primary, else just the target) to the target.
/// - Toggle: sets the expanded state; an unknown row, a leaf or a row already in that state does
///   nothing. Collapsing a row removes its selected descendants from the selection and makes the
///   collapsed row the primary, keeping every other selected item, so the selection is never
///   invisible.
/// - Rename and Reorder arrive with a later task and do nothing yet.
#[must_use]
pub fn plan(event: &TreeEvent, tree: &TreeModel, selection: &SelectionSet) -> Plan {
    match event {
        TreeEvent::Select { key, mode } => {
            let target = SelKey::from(key.clone());
            let op = match mode {
                SelectMode::Replace => SelectionOp::Set(vec![target]),
                SelectMode::Toggle => SelectionOp::Toggle(target),
                SelectMode::Extend => {
                    // From the anchor; if that row isn't on screen (collapsed away), from the
                    // primary; failing that, just the target.
                    let range_from = |from: Option<&SelKey>| {
                        from.and_then(|f| tree.visible_range(f.row_key(), key))
                    };
                    let range = range_from(selection.anchor())
                        .or_else(|| range_from(selection.primary()))
                        .unwrap_or_else(|| vec![key.clone()])
                        .into_iter()
                        .map(SelKey::from)
                        .collect();
                    SelectionOp::Extend { range, target }
                }
            };
            Plan {
                selection: Some(op),
                expand: None,
            }
        }
        TreeEvent::Toggle { key, expanded } => {
            // An unknown row, a leaf, or a row already in that state: nothing to do.
            let Some(row) = tree
                .row(key)
                .filter(|r| r.expanded.is_some_and(|e| e != *expanded))
            else {
                return Plan::default();
            };
            let before: Vec<RowKey> = tree.visible_rows().map(|r| r.key.clone()).collect();
            let mut after = tree.clone();
            if let Some(r) = after.rows.iter_mut().find(|r| r.key == row.key) {
                r.expanded = Some(*expanded);
            }
            let now: Vec<RowKey> = after.visible_rows().map(|r| r.key.clone()).collect();
            // Only rows that were on screen and are now hidden (the collapsed row's
            // descendants) are dropped from the selection; other selected items stay.
            let hidden = |s: &SelKey| before.contains(s.row_key()) && !now.contains(s.row_key());
            let selection_change = selection.items().iter().any(hidden).then(|| {
                let mut keys: Vec<SelKey> = selection
                    .items()
                    .iter()
                    .filter(|s| !hidden(s) && s.row_key() != key)
                    .cloned()
                    .collect();
                // The collapsed row becomes the primary.
                keys.push(SelKey::from(key.clone()));
                SelectionOp::Set(keys)
            });
            Plan {
                selection: selection_change,
                expand: Some((key.clone(), *expanded)),
            }
        }
        TreeEvent::Rename { .. } | TreeEvent::Reorder { .. } => Plan::default(),
    }
}

/// The sidebar's base tree (rows and expanded flags; the app owns the flags).
#[derive(Clone, Debug, Default)]
pub struct SidebarState {
    tree: TreeModel,
}

impl SidebarState {
    /// A sidebar showing `tree`.
    #[must_use]
    pub fn new(tree: TreeModel) -> Self {
        Self { tree }
    }

    /// The rows the selection starts with: those the base tree marks as selected, the primary
    /// last.
    #[must_use]
    pub fn initial_selection(&self) -> Vec<SelKey> {
        let mut keys: Vec<SelKey> = self
            .tree
            .rows
            .iter()
            .filter(|r| r.selected)
            .map(|r| SelKey::from(r.key.clone()))
            .collect();
        if let Some(p) = &self.tree.primary {
            keys.retain(|k| k.row_key() != p);
            keys.push(SelKey::from(p.clone()));
        }
        keys
    }

    /// The row with this key.
    #[must_use]
    pub fn row(&self, key: &RowKey) -> Option<&cad_ui::model::TreeRow> {
        self.tree.rows.iter().find(|r| &r.key == key)
    }

    /// The model to draw: the base tree with the selection projected onto it.
    #[must_use]
    pub fn project(&self, selection: &SelectionSet) -> TreeModel {
        let mut model = self.tree.clone();
        for row in &mut model.rows {
            row.selected = selection.contains(&SelKey::from(row.key.clone()));
        }
        model.primary = selection.primary().map(|k| k.row_key().clone());
        model
    }

    /// Applies a tree event: updates the expanded flag and changes the selection through the
    /// entity. Returns whether the sidebar's own state changed (so the caller redraws).
    pub fn apply(
        &mut self,
        event: &TreeEvent,
        selection: &Entity<Selection>,
        cx: &mut App,
    ) -> bool {
        let current = selection.read(cx).state().clone();
        let shown = self.project(&current);
        let plan = plan(event, &shown, &current);
        let mut changed = false;
        if let Some((key, expanded)) = plan.expand
            && let Some(row) = self.tree.rows.iter_mut().find(|r| r.key == key)
        {
            changed = row.expanded != Some(expanded);
            row.expanded = Some(expanded);
        }
        match plan.selection {
            Some(SelectionOp::Set(keys)) => selection.update(cx, |s, cx| s.set(keys, cx)),
            Some(SelectionOp::Toggle(key)) => selection.update(cx, |s, cx| s.toggle(key, cx)),
            Some(SelectionOp::Extend { range, target }) => {
                selection.update(cx, |s, cx| s.extend(range, target, cx));
            }
            None => {}
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_ui::model::fixtures::Fixture;
    use std::cell::RefCell;
    use std::rc::Rc;

    use crate::selection::SelectionChanged;
    use cad_ui::model::{TreeEvent as E, TreeModel};
    use cad_ui::theme;
    use cad_ui::tokens::Material;
    use cad_ui::tree::Tree;
    use gpui::{
        AppContext as _, Context, FocusHandle, InteractiveElement as _, IntoElement,
        ParentElement as _, Render, Role, StatefulInteractiveElement as _, Styled as _,
        TestAppContext, Window, div, px, size,
    };

    fn k(s: &str) -> SelKey {
        SelKey::from(s)
    }

    fn select(key: &str, mode: SelectMode) -> E {
        E::Select {
            key: RowKey::from(key),
            mode,
        }
    }

    fn with_selection(keys: &[&str]) -> SelectionSet {
        let mut s = SelectionSet::default();
        s.set(keys.iter().map(|x| k(x)));
        s
    }

    #[test]
    fn plain_and_command_clicks_set_and_toggle() {
        let tree = Fixture::Typical.tree();
        let sel = with_selection(&["extrude-1"]);
        assert_eq!(
            plan(&select("origin", SelectMode::Replace), &tree, &sel).selection,
            Some(SelectionOp::Set(vec![k("origin")]))
        );
        assert_eq!(
            plan(&select("origin", SelectMode::Toggle), &tree, &sel).selection,
            Some(SelectionOp::Toggle(k("origin")))
        );
    }

    #[test]
    fn shift_click_extends_from_the_anchor_not_the_last_target() {
        let tree = Fixture::Typical.tree();
        // Anchor "bodies", then shift-click down to "bracket" and on to "fillet-1".
        let mut sel = with_selection(&["bodies"]);
        let p1 = plan(&select("body-1", SelectMode::Extend), &tree, &sel);
        let Some(SelectionOp::Extend { range, target }) = p1.selection else {
            panic!("extend");
        };
        sel.extend(range, target);
        assert_eq!(sel.anchor(), Some(&k("bodies")));
        let p2 = plan(&select("fillet-1", SelectMode::Extend), &tree, &sel);
        let Some(SelectionOp::Extend { range, .. }) = p2.selection else {
            panic!("extend");
        };
        let names: Vec<_> = range.iter().map(|x| x.row_key().as_str()).collect();
        assert_eq!(names, ["bodies", "body-1", "extrude-1", "fillet-1"]);
        // And back up above the anchor: the range flips around it.
        let p3 = plan(&select("sketch-2", SelectMode::Extend), &tree, &sel);
        let Some(SelectionOp::Extend { range, .. }) = p3.selection else {
            panic!("extend");
        };
        assert_eq!(
            range.first().map(|x| x.row_key().as_str()),
            Some("sketch-2")
        );
        assert_eq!(range.last().map(|x| x.row_key().as_str()), Some("bodies"));
    }

    #[test]
    fn collapsing_over_the_selection_selects_the_collapsed_row() {
        let tree = Fixture::Typical.tree();
        let sel = with_selection(&["extrude-1"]);
        let collapse = E::Toggle {
            key: RowKey::from("body-1"),
            expanded: false,
        };
        let p = plan(&collapse, &tree, &sel);
        assert_eq!(p.expand, Some((RowKey::from("body-1"), false)));
        assert_eq!(p.selection, Some(SelectionOp::Set(vec![k("body-1")])));
        // Collapsing something that hides nothing selected leaves the selection alone.
        let other = E::Toggle {
            key: RowKey::from("sketches"),
            expanded: false,
        };
        assert_eq!(plan(&other, &tree, &sel).selection, None);
        // Expanding never touches it.
        let open = E::Toggle {
            key: RowKey::from("body-1"),
            expanded: true,
        };
        assert_eq!(plan(&open, &tree, &sel).selection, None);
    }

    fn collapse(key: &str) -> E {
        E::Toggle {
            key: RowKey::from(key),
            expanded: false,
        }
    }

    #[test]
    fn collapse_keeps_unrelated_selected_rows_and_non_row_keys() {
        let tree = Fixture::Typical.tree();
        // "origin" is a visible row elsewhere, "ghost" isn't a row at all, "extrude-1" is a
        // descendant of "body-1".
        let sel = with_selection(&["origin", "ghost", "extrude-1"]);
        let p = plan(&collapse("body-1"), &tree, &sel);
        assert_eq!(
            p.selection,
            Some(SelectionOp::Set(vec![k("origin"), k("ghost"), k("body-1")])),
            "the hidden descendant goes, the rest stay, the collapsed row is primary"
        );
        // A selected collapsed row moves to the end instead of duplicating.
        let sel = with_selection(&["body-1", "extrude-1", "origin"]);
        let p = plan(&collapse("body-1"), &tree, &sel);
        assert_eq!(
            p.selection,
            Some(SelectionOp::Set(vec![k("origin"), k("body-1")]))
        );
    }

    #[test]
    fn collapse_with_nothing_hidden_or_nothing_to_do_changes_no_selection() {
        let tree = Fixture::Typical.tree();
        // A non-row key never counts as hidden.
        assert_eq!(
            plan(&collapse("body-1"), &tree, &with_selection(&["ghost"])).selection,
            None
        );
        // Already collapsed (Error fixture's "Sketches"), unknown row, and a leaf: no plan at all.
        let error = Fixture::Error.tree();
        let sel = with_selection(&["origin"]);
        assert_eq!(plan(&collapse("sketches"), &error, &sel), Plan::default());
        assert_eq!(plan(&collapse("nope"), &tree, &sel), Plan::default());
        assert_eq!(plan(&collapse("origin"), &tree, &sel), Plan::default());
        // Expanding an expanded row is a no-op too.
        let open = E::Toggle {
            key: RowKey::from("bodies"),
            expanded: true,
        };
        assert_eq!(plan(&open, &tree, &sel), Plan::default());
    }

    #[test]
    fn extend_falls_back_from_a_hidden_anchor_to_the_primary_then_the_target() {
        // Anchor "extrude-1" and primary "fillet-1" are hidden once "body-1" is collapsed.
        let mut tree = Fixture::Typical.tree();
        for row in &mut tree.rows {
            if row.key.as_str() == "body-1" {
                row.expanded = Some(false);
            }
        }
        let mut sel = with_selection(&["extrude-1"]);
        sel.extend([k("extrude-1"), k("fillet-1")], k("fillet-1"));
        assert_eq!(sel.anchor(), Some(&k("extrude-1")));
        let names = |p: Plan| match p.selection {
            Some(SelectionOp::Extend { range, .. }) => range
                .iter()
                .map(|x| x.row_key().as_str().to_owned())
                .collect::<Vec<_>>(),
            other => panic!("{other:?}"),
        };
        // Neither anchor nor primary is visible: just the target.
        assert_eq!(
            names(plan(&select("origin", SelectMode::Extend), &tree, &sel)),
            ["origin"]
        );
        // A visible primary with a hidden anchor: from the primary.
        let mut sel = with_selection(&["extrude-1"]);
        sel.extend([k("extrude-1"), k("origin")], k("origin"));
        assert_eq!(
            (sel.anchor(), sel.primary()),
            (Some(&k("extrude-1")), Some(&k("origin")))
        );
        assert_eq!(
            names(plan(&select("sketches", SelectMode::Extend), &tree, &sel)),
            ["origin", "sketches"]
        );
    }

    #[test]
    fn projection_marks_selected_rows_and_the_primary() {
        let state = SidebarState::new(Fixture::Typical.tree());
        let sel = with_selection(&["origin", "hole-1"]);
        let model = state.project(&sel);
        let on: Vec<_> = model
            .rows
            .iter()
            .filter(|r| r.selected)
            .map(|r| r.key.as_str())
            .collect();
        assert_eq!(on, ["origin", "hole-1"]);
        assert_eq!(model.primary, Some(RowKey::from("hole-1")));
        assert_eq!(state.project(&SelectionSet::default()).primary, None);
        assert_eq!(state.initial_selection(), [k("extrude-1")]);
    }

    /// A window that wires the tree to the real `Selection` entity the way `Workspace` does.
    struct SidebarFx {
        state: SidebarState,
        selection: Entity<Selection>,
        focus: FocusHandle,
    }

    use gpui::Entity;

    impl Render for SidebarFx {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let colors = theme::colors(false, Material::Opaque);
            let model = self.state.project(self.selection.read(cx).state());
            let weak = cx.weak_entity();
            let tree = Tree::new(colors, model, self.focus.clone(), move |event, _, cx| {
                let _ = weak.update(cx, |this, cx| {
                    let selection = this.selection.clone();
                    if this.state.apply(&event, &selection, cx) {
                        cx.notify();
                    }
                });
            });
            let keys = tree.key_handler();
            div()
                .id("fx")
                .role(Role::Region)
                .aria_label("Sidebar")
                .track_focus(&self.focus.clone().tab_stop(true))
                .on_key_down(move |e, w, cx| keys(e, w, cx))
                .size_full()
                .child(tree)
        }
    }

    /// Acceptance: synthetic arrows move the selection through the `Selection` entity, and each
    /// key that changes it emits exactly one `SelectionChanged` (a no-op key emits none).
    #[gpui::test]
    fn arrow_keys_move_the_selection_through_the_entity(cx: &mut TestAppContext) {
        let (view, vcx) = cx.add_window_view(|_, cx| {
            let selection = cx.new(|_| Selection::default());
            let state = SidebarState::new(Fixture::Typical.tree());
            selection.update(cx, |s, cx| s.set(state.initial_selection(), cx));
            // Rerender when the selection changes, as the workspace does.
            cx.observe(&selection, |_, _, cx| cx.notify()).detach();
            SidebarFx {
                state,
                selection,
                focus: cx.focus_handle(),
            }
        });
        vcx.simulate_resize(size(px(240.0), px(400.0)));
        vcx.run_until_parked();
        let (selection, focus) = view.read_with(vcx, |v, _| (v.selection.clone(), v.focus.clone()));
        let count = Rc::new(RefCell::new(0usize));
        let counter = Rc::clone(&count);
        let _sub = vcx.update(|_, cx| {
            cx.subscribe(&selection, move |_, _: &SelectionChanged, _| {
                *counter.borrow_mut() += 1;
            })
        });
        vcx.update(|w, cx| w.focus(&focus, cx));
        vcx.run_until_parked();
        let primary = |vcx: &mut gpui::VisualTestContext| {
            selection.read_with(vcx, |s, _| {
                s.state().primary().map(|k| k.row_key().as_str().to_owned())
            })
        };
        assert_eq!(primary(vcx).as_deref(), Some("extrude-1"));

        // (key, expected primary, expected total SelectionChanged events so far)
        let steps = [
            ("down", "fillet-1", 1),
            ("down", "chamfer-1", 2),
            ("up", "fillet-1", 3),
            ("left", "body-1", 4), // to the parent
            ("left", "body-1", 4), // collapses: the tree changes, the selection doesn't
            ("end", "body-1", 4),  // body-1 is now the last visible row: nothing to do
            ("home", "origin", 5),
            ("up", "origin", 5),    // top: nothing
            ("right", "origin", 5), // a leaf: nothing
            ("shift-down", "sketches", 6),
        ];
        for (key, want, events) in steps {
            vcx.simulate_keystrokes(key);
            vcx.run_until_parked();
            assert_eq!(primary(vcx).as_deref(), Some(want), "after {key}");
            assert_eq!(
                *count.borrow(),
                events,
                "SelectionChanged count after {key}"
            );
        }
        // Shift-down extended from the anchor "origin": origin and sketches are both selected.
        let sel = selection.read_with(vcx, |s, _| s.state().clone());
        assert_eq!(sel.len(), 2);
        assert_eq!(sel.anchor(), Some(&k("origin")));
        // Collapsing really happened: its children are gone from the model.
        let rows = view.read_with(vcx, |v, _| v.state.project(&SelectionSet::default()));
        assert_eq!(
            rows.rows
                .iter()
                .find(|r| r.key.as_str() == "body-1")
                .map(|r| r.expanded),
            Some(Some(false))
        );
    }

    #[test]
    fn empty_tree_has_no_initial_selection() {
        assert_eq!(
            SidebarState::new(TreeModel::empty())
                .initial_selection()
                .len(),
            0
        );
    }
}
