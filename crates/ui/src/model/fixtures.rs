//! Fixture builders for the view models: the data behind the Phase 2 shell, the component
//! goldens (ADR 0010) and the model tests.
//!
//! Three cases, each available for the tree, inspector and timeline:
//! - [`Fixture::Empty`]: a new document (empty states).
//! - [`Fixture::Typical`]: a small part, about ten tree rows, covering every row state except
//!   `Error`, nesting, and a selected row.
//! - [`Fixture::Error`]: the same part with a failed fillet, a collapsed folder and the timeline
//!   rolled back.
//!
//! They live in `cad-ui` (not `cad-app`) so `cad-ui`'s own golden tests can use them without
//! depending on `cad-app` (ADR 0007, as amended by task 2.16).

use super::{
    InspectorModel, ItemIcon, NumberLimits, PropRow, PropValue, RowKey, RowState, Section,
    TimelineModel, TimelineStep, TreeModel, TreeRow,
};

/// The message on the failing extrude in [`Fixture::Error`], an error row that is not selected.
pub const EXTRUDE_ERROR: &str = "The sketch isn't closed.";

/// The message on the failing fillet in [`Fixture::Error`].
pub const FILLET_ERROR: &str = "The fillet radius (12 mm) is larger than the edge it rounds.";

/// Limits of a positive length such as an extrude distance, in mm.
pub const DISTANCE_LIMITS: NumberLimits = NumberLimits::new_unchecked(0.01, 1000.0, 0.1);
/// Limits of a draft or taper angle, in degrees.
pub const TAPER_LIMITS: NumberLimits = NumberLimits::new_unchecked(-89.0, 89.0, 0.5);
/// Limits of a fillet radius, in mm.
pub const RADIUS_LIMITS: NumberLimits = NumberLimits::new_unchecked(0.01, 100.0, 0.1);

/// Which fixture to build.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fixture {
    /// A new, empty document.
    Empty,
    /// A small, healthy part.
    Typical,
    /// The same part with a build error.
    Error,
}

impl Fixture {
    /// Every fixture, for golden loops.
    pub const ALL: [Self; 3] = [Self::Empty, Self::Typical, Self::Error];

    /// A short name for golden file names (`empty`, `typical`, `error`).
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Typical => "typical",
            Self::Error => "error",
        }
    }

    /// The sidebar tree.
    #[must_use]
    pub fn tree(self) -> TreeModel {
        match self {
            Self::Empty => TreeModel::empty(),
            Self::Typical => tree_typical(),
            Self::Error => tree_error(),
        }
    }

    /// The inspector.
    #[must_use]
    pub fn inspector(self) -> InspectorModel {
        match self {
            Self::Empty => InspectorModel::empty(),
            Self::Typical => inspector_typical(),
            Self::Error => inspector_error(),
        }
    }

    /// The timeline.
    #[must_use]
    pub fn timeline(self) -> TimelineModel {
        match self {
            Self::Empty => TimelineModel::empty(),
            Self::Typical => timeline_typical(),
            Self::Error => timeline_error(),
        }
    }
}

fn tree_typical() -> TreeModel {
    TreeModel {
        rows: vec![
            TreeRow::leaf("origin", 0, "Origin", ItemIcon::Origin),
            TreeRow::branch("sketches", 0, "Sketches", ItemIcon::Folder, true),
            TreeRow::leaf("sketch-1", 1, "Sketch 1", ItemIcon::Sketch),
            TreeRow::leaf("sketch-2", 1, "Sketch 2", ItemIcon::Sketch).with_state(RowState::AiMade),
            TreeRow::branch("bodies", 0, "Bodies", ItemIcon::Folder, true),
            TreeRow::branch("body-1", 1, "Bracket", ItemIcon::Body, true),
            TreeRow::leaf("extrude-1", 2, "Extrude 1", ItemIcon::Extrude).with_selected(true),
            TreeRow::leaf("fillet-1", 2, "Fillet 1", ItemIcon::Fillet),
            TreeRow::leaf("chamfer-1", 2, "Chamfer 1", ItemIcon::Chamfer)
                .with_state(RowState::Suppressed),
            TreeRow::leaf("hole-1", 2, "Hole 1", ItemIcon::Hole).with_state(RowState::AiMade),
        ],
        primary: Some(RowKey::from("extrude-1")),
    }
}

fn tree_error() -> TreeModel {
    let mut tree = tree_typical();
    tree.primary = Some(RowKey::from("fillet-1"));
    for row in &mut tree.rows {
        row.selected = false;
        match row.key.as_str() {
            "sketches" => row.expanded = Some(false),
            "extrude-1" => row.state = RowState::Error(EXTRUDE_ERROR.to_owned()),
            "fillet-1" => {
                row.state = RowState::Error(FILLET_ERROR.to_owned());
                row.selected = true;
            }
            _ => {}
        }
    }
    tree
}

fn choice(options: &[&str], selected: usize) -> PropValue {
    PropValue::Choice {
        options: options.iter().map(|s| (*s).to_owned()).collect(),
        selected,
    }
}

fn inspector_typical() -> InspectorModel {
    InspectorModel {
        problem: None,
        sections: vec![
            Section {
                title: "Extrude".to_owned(),
                rows: vec![
                    PropRow::new(
                        "extrude-1.name",
                        "Name",
                        PropValue::Text("Extrude 1".to_owned()),
                    ),
                    PropRow::new("extrude-1.distance", "Distance", PropValue::Length(20.0))
                        .with_limits(DISTANCE_LIMITS),
                    PropRow::new(
                        "extrude-1.direction",
                        "Direction",
                        choice(&["One side", "Symmetric", "Two sides"], 0),
                    ),
                    PropRow::new("extrude-1.taper", "Taper", PropValue::Angle(0.0))
                        .with_limits(TAPER_LIMITS),
                    PropRow::new("extrude-1.merge", "Merge with body", PropValue::Bool(true)),
                ],
            },
            Section {
                title: "Body".to_owned(),
                rows: vec![
                    PropRow::new("body-1.width", "Width", PropValue::Length(40.0)).read_only(),
                    PropRow::new("body-1.depth", "Depth", PropValue::Length(25.5)).read_only(),
                    PropRow::new("body-1.height", "Height", PropValue::Length(20.0)).read_only(),
                ],
            },
        ],
    }
}

fn inspector_error() -> InspectorModel {
    InspectorModel {
        problem: Some(FILLET_ERROR.to_owned()),
        sections: vec![Section {
            title: "Fillet".to_owned(),
            rows: vec![
                PropRow::new(
                    "fillet-1.name",
                    "Name",
                    PropValue::Text("Fillet 1".to_owned()),
                ),
                PropRow::new("fillet-1.radius", "Radius", PropValue::Length(12.0))
                    .with_limits(RADIUS_LIMITS),
                PropRow::new("fillet-1.tangent", "Tangent chain", PropValue::Bool(true)),
            ],
        }],
    }
}

fn timeline_steps() -> Vec<TimelineStep> {
    vec![
        TimelineStep::new("sketch-1", "Sketch 1", ItemIcon::Sketch),
        TimelineStep::new("extrude-1", "Extrude 1", ItemIcon::Extrude),
        TimelineStep::new("sketch-2", "Sketch 2", ItemIcon::Sketch).with_state(RowState::AiMade),
        TimelineStep::new("fillet-1", "Fillet 1", ItemIcon::Fillet),
        TimelineStep::new("chamfer-1", "Chamfer 1", ItemIcon::Chamfer)
            .with_state(RowState::Suppressed),
        TimelineStep::new("hole-1", "Hole 1", ItemIcon::Hole).with_state(RowState::AiMade),
    ]
}

fn timeline_typical() -> TimelineModel {
    TimelineModel::at_end(timeline_steps())
}

fn timeline_error() -> TimelineModel {
    let mut steps = timeline_steps();
    for step in &mut steps {
        match step.key.as_str() {
            "extrude-1" => step.state = RowState::Error(EXTRUDE_ERROR.to_owned()),
            "fillet-1" => step.state = RowState::Error(FILLET_ERROR.to_owned()),
            _ => {}
        }
    }
    // Rolled back to just after the failing fillet.
    TimelineModel { steps, cursor: 4 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{PropError, TreeModelError};

    #[test]
    fn every_fixture_tree_is_valid() {
        for f in Fixture::ALL {
            assert_eq!(f.tree().validate(), Ok(()), "{}", f.name());
        }
    }

    #[test]
    fn empty_fixtures_are_empty() {
        let f = Fixture::Empty;
        assert!(f.tree().is_empty());
        assert!(f.inspector().is_empty());
        assert_eq!(f.timeline().steps.len(), 0);
        assert_eq!(f.timeline().cursor, 0);
    }

    #[test]
    fn typical_tree_shape() {
        let tree = Fixture::Typical.tree();
        assert_eq!(tree.rows.len(), 10);
        let states: Vec<_> = tree.rows.iter().map(|r| &r.state).collect();
        assert!(states.contains(&&RowState::Ok));
        assert!(states.contains(&&RowState::Suppressed));
        assert!(states.contains(&&RowState::AiMade));
        assert!(!tree.rows.iter().any(|r| r.state.is_error()));
        assert_eq!(tree.rows.iter().filter(|r| r.selected).count(), 1);
        assert_eq!(tree.rows.iter().map(|r| r.depth).max(), Some(2));
        // Everything is expanded, so every row is visible.
        assert_eq!(tree.visible_rows().count(), 10);
    }

    #[test]
    fn error_tree_shape() {
        let tree = Fixture::Error.tree();
        let errors: Vec<_> = tree.rows.iter().filter(|r| r.state.is_error()).collect();
        assert_eq!(errors.len(), 2, "one selected and one unselected error row");
        assert_eq!(errors[0].key.as_str(), "extrude-1");
        assert_eq!(errors[0].state.error_message(), Some(EXTRUDE_ERROR));
        assert!(!errors[0].selected);
        assert_eq!(errors[1].key.as_str(), "fillet-1");
        assert_eq!(errors[1].state.error_message(), Some(FILLET_ERROR));
        assert!(errors[1].selected);
        // "Sketches" is collapsed, hiding its two children.
        assert_eq!(tree.visible_rows().count(), 8);
        let sketches = tree.row(&RowKey::from("sketches"));
        assert_eq!(
            sketches.map(TreeRow::accessibility_label).as_deref(),
            Some("Sketches, collapsed, level 1")
        );
    }

    #[test]
    fn inspector_fixture_shapes() {
        let typical = Fixture::Typical.inspector();
        assert_eq!(typical.sections.len(), 2);
        assert!(typical.rows().all(|r| r.value.is_valid()));
        let kinds = |m: &InspectorModel| {
            let mut k = [false; 5];
            for r in m.rows() {
                let i = match r.value {
                    PropValue::Length(_) => 0,
                    PropValue::Angle(_) => 1,
                    PropValue::Bool(_) => 2,
                    PropValue::Choice { .. } => 3,
                    PropValue::Text(_) => 4,
                };
                k[i] = true;
            }
            k
        };
        assert_eq!(
            kinds(&typical),
            [true; 5],
            "typical covers every PropValue variant"
        );
        assert!(typical.rows().any(|r| r.read_only));
        assert_eq!(
            typical
                .row(&RowKey::from("extrude-1.direction"))
                .and_then(|r| r.value.choice_label()),
            Some("One side")
        );
        let error = Fixture::Error.inspector();
        assert_eq!(
            error
                .row(&RowKey::from("fillet-1.radius"))
                .map(|r| &r.value),
            Some(&PropValue::Length(12.0))
        );
    }

    #[test]
    fn timeline_fixture_shapes() {
        let typical = Fixture::Typical.timeline();
        assert_eq!(typical.steps.len(), 6);
        assert_eq!(typical.cursor, typical.steps.len());
        assert!(!typical.is_rolled_back(5));

        let error = Fixture::Error.timeline();
        assert_eq!(error.cursor, 4);
        assert!(error.is_rolled_back(4));
        assert!(!error.is_rolled_back(3));
        assert_eq!(error.steps.iter().filter(|s| s.state.is_error()).count(), 2);
    }

    #[test]
    fn tree_and_timeline_keys_agree() {
        // Every timeline step names a tree row, so selection can be shared between panels.
        for f in Fixture::ALL {
            let tree = f.tree();
            for step in f.timeline().steps {
                assert!(
                    tree.row(&step.key).is_some(),
                    "{} step {}",
                    f.name(),
                    step.key
                );
            }
        }
    }

    #[test]
    fn validate_rejects_malformed_trees() {
        let bad_first = TreeModel {
            rows: vec![TreeRow::leaf("a", 1, "A", ItemIcon::Body)],
            ..TreeModel::default()
        };
        assert_eq!(
            bad_first.validate(),
            Err(TreeModelError::FirstRowNotTopLevel)
        );

        let jump = TreeModel {
            rows: vec![
                TreeRow::branch("a", 0, "A", ItemIcon::Folder, true),
                TreeRow::leaf("b", 2, "B", ItemIcon::Body),
            ],
            ..TreeModel::default()
        };
        assert_eq!(jump.validate(), Err(TreeModelError::DepthJump(1)));

        let dup = TreeModel {
            rows: vec![
                TreeRow::leaf("a", 0, "A", ItemIcon::Body),
                TreeRow::leaf("a", 0, "A again", ItemIcon::Body),
            ],
            ..TreeModel::default()
        };
        assert_eq!(
            dup.validate(),
            Err(TreeModelError::DuplicateKey(RowKey::from("a")))
        );

        let parent_leaf = TreeModel {
            rows: vec![
                TreeRow::leaf("a", 0, "A", ItemIcon::Folder),
                TreeRow::leaf("b", 1, "B", ItemIcon::Body),
            ],
            ..TreeModel::default()
        };
        assert_eq!(
            parent_leaf.validate(),
            Err(TreeModelError::ParentWithoutExpandedState(0))
        );
    }

    #[test]
    fn visible_rows_skip_nested_collapsed_subtrees() {
        let tree = TreeModel {
            rows: vec![
                TreeRow::branch("a", 0, "A", ItemIcon::Folder, true),
                TreeRow::branch("b", 1, "B", ItemIcon::Body, false),
                TreeRow::leaf("c", 2, "C", ItemIcon::Extrude),
                TreeRow::leaf("d", 1, "D", ItemIcon::Body),
                TreeRow::branch("e", 0, "E", ItemIcon::Folder, false),
                TreeRow::leaf("f", 1, "F", ItemIcon::Body),
            ],
            ..TreeModel::default()
        };
        let keys: Vec<_> = tree.visible_rows().map(|r| r.key.as_str()).collect();
        assert_eq!(keys, ["a", "b", "d", "e"]);
    }

    #[test]
    fn accessibility_labels_carry_state_and_level() {
        let typical = Fixture::Typical.tree();
        let label =
            |t: &TreeModel, k: &str| t.row(&RowKey::from(k)).map(TreeRow::accessibility_label);
        assert_eq!(
            label(&typical, "bodies").as_deref(),
            Some("Bodies, expanded, level 1")
        );
        assert_eq!(
            label(&typical, "extrude-1").as_deref(),
            Some("Extrude 1, level 3")
        );
        assert_eq!(
            label(&typical, "chamfer-1").as_deref(),
            Some("Chamfer 1, suppressed, level 3")
        );
        assert_eq!(
            label(&typical, "hole-1").as_deref(),
            Some("Hole 1, made by Claude, level 3")
        );
        assert_eq!(
            label(&typical, "sketch-2").as_deref(),
            Some("Sketch 2, made by Claude, level 2")
        );
        let error = Fixture::Error.tree();
        assert_eq!(
            label(&error, "fillet-1").as_deref(),
            Some("Fillet 1, failed to build, level 3")
        );
    }

    #[test]
    fn fixture_limits_are_valid_and_every_row_is_consistent() {
        for l in [DISTANCE_LIMITS, TAPER_LIMITS, RADIUS_LIMITS] {
            assert_eq!(NumberLimits::new(l.min(), l.max(), l.step()), Ok(l));
        }
        for f in Fixture::ALL {
            let inspector = f.inspector();
            for row in inspector.rows() {
                assert!(row.is_valid(), "{} row {}", f.name(), row.key);
            }
        }
        let typical = Fixture::Typical.inspector();
        let editable_numbers = typical
            .rows()
            .filter(|r| !r.read_only && r.value.number().is_some());
        for row in editable_numbers {
            assert!(
                row.limits.is_some(),
                "editable numeric row {} has limits",
                row.key
            );
        }
    }

    #[test]
    fn number_limits_reject_bad_input() {
        assert!(NumberLimits::new(1.0, 0.0, 0.1).is_err());
        assert!(NumberLimits::new(0.0, 1.0, 0.0).is_err());
        assert!(NumberLimits::new(0.0, 1.0, -1.0).is_err());
        assert!(NumberLimits::new(f64::NAN, 1.0, 0.1).is_err());
        assert!(NumberLimits::new(0.0, f64::INFINITY, 0.1).is_err());
        assert!(NumberLimits::new(2.0, 2.0, 0.1).is_ok());
        let l = RADIUS_LIMITS;
        assert!((l.clamp(500.0) - 100.0).abs() < 1e-12);
        assert!((l.clamp(f64::NAN) - 0.01).abs() < 1e-12);
        assert!(!l.contains(f64::NAN));
        assert_eq!(PropValue::length(f64::NAN), Err(PropError::NonFinite));
        assert_eq!(
            PropValue::angle(f64::NEG_INFINITY),
            Err(PropError::NonFinite)
        );
        assert_eq!(PropValue::length(3.5), Ok(PropValue::Length(3.5)));
        // Out-of-range values and limits on a non-numeric row are inconsistent.
        let out = PropRow::new("r", "R", PropValue::Length(200.0)).with_limits(RADIUS_LIMITS);
        assert!(!out.is_valid());
        let on_bool = PropRow::new("b", "B", PropValue::Bool(true)).with_limits(RADIUS_LIMITS);
        assert!(!on_bool.is_valid());
    }

    #[test]
    fn visible_range_follows_display_order() {
        let tree = Fixture::Error.tree();
        let k = RowKey::from;
        let keys = |v: Option<Vec<RowKey>>| {
            v.map(|v| v.iter().map(|k| k.as_str().to_owned()).collect::<Vec<_>>())
        };
        // Either direction gives display order.
        let expected = Some(vec![
            "fillet-1".to_owned(),
            "chamfer-1".to_owned(),
            "hole-1".to_owned(),
        ]);
        assert_eq!(
            keys(tree.visible_range(&k("fillet-1"), &k("hole-1"))),
            expected
        );
        assert_eq!(
            keys(tree.visible_range(&k("hole-1"), &k("fillet-1"))),
            expected
        );
        // "Sketches" is collapsed in the error fixture, so its children aren't reachable.
        assert_eq!(tree.visible_range(&k("sketch-1"), &k("hole-1")), None);
        assert_eq!(
            keys(tree.visible_range(&k("origin"), &k("origin"))),
            Some(vec!["origin".to_owned()])
        );
    }

    #[test]
    fn prop_value_validity() {
        assert!(!PropValue::Length(f64::NAN).is_valid());
        assert!(!PropValue::Angle(f64::INFINITY).is_valid());
        assert!(!choice(&["x"], 1).is_valid());
        assert_eq!(choice(&["x"], 1).choice_label(), None);
        assert!(PropValue::Text(String::new()).is_valid());
    }

    #[test]
    fn stale_timeline_cursor_is_clamped() {
        let t = TimelineModel {
            steps: timeline_steps(),
            cursor: 99,
        };
        assert_eq!(t.clamped_cursor(), 6);
    }
}
