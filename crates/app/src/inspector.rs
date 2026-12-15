//! The inspector's state and its glue to the selection (task 2.26).
//!
//! Phase 2 has no document, so the inspector shows a UI fixture: when the primary selected tree
//! row is a fixture feature (`extrude-1`, `body-1`, `fillet-1`) it shows the section of the
//! fixture whose row keys start with `"{row}."`. [`InspectorState`] owns what the user changed
//! (committed values) and the live preview of a scrub; it validates every commit before applying
//! it, because `cad-ui` does not (ADR 0007). Pure, so it is unit-tested without GPUI.

use std::collections::HashMap;

use cad_ui::model::{InspectorEvent, InspectorModel, PropRow, PropValue, RowKey};

/// Why a commit was refused.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum Rejected {
    /// No such row in the fixture.
    #[error("unknown row {0}")]
    UnknownRow(String),
    /// The row is read-only.
    #[error("row {0} is read-only")]
    ReadOnly(String),
    /// The value is not of the row's kind, is not finite, is out of range, or names no option.
    #[error("invalid value for row {0}")]
    Invalid(String),
}

/// The fixture inspector and the user's edits to it.
#[derive(Clone, Debug, Default)]
pub struct InspectorState {
    base: InspectorModel,
    /// Committed values by row key.
    values: HashMap<RowKey, PropValue>,
    /// A scrub's live value (shown, not stored).
    preview: Option<(RowKey, PropValue)>,
}

impl InspectorState {
    /// A state over the fixture model `base`.
    #[must_use]
    pub fn new(base: InspectorModel) -> Self {
        Self {
            base,
            values: HashMap::new(),
            preview: None,
        }
    }

    /// The model for the primary selected row `primary` (`None`: nothing selected): the fixture
    /// sections whose rows belong to it, with committed values applied. The preview is **not** applied: it is for the viewport, and
    /// the panel's model must keep the stored values (the panel restores a vanished row's preview from
    /// them).
    #[must_use]
    pub fn model_for(&self, primary: Option<&RowKey>) -> InspectorModel {
        let Some(primary) = primary else {
            return InspectorModel::empty();
        };
        let prefix = format!("{}.", primary.as_str());
        let mut model = InspectorModel::empty();
        for section in &self.base.sections {
            if !section
                .rows
                .first()
                .is_some_and(|r| r.key.as_str().starts_with(&prefix))
            {
                continue;
            }
            let mut section = section.clone();
            for row in &mut section.rows {
                if let Some(v) = self.values.get(&row.key) {
                    row.value = v.clone();
                }
            }
            model.sections.push(section);
        }
        model
    }

    fn base_row(&self, key: &RowKey) -> Option<&PropRow> {
        self.base.row(key)
    }

    /// The committed value of a row (the fixture's until the user changes it).
    #[must_use]
    #[cfg(test)]
    pub fn value(&self, key: &RowKey) -> Option<PropValue> {
        self.values
            .get(key)
            .cloned()
            .or_else(|| self.base_row(key).map(|r| r.value.clone()))
    }

    /// Applies a commit after validating it. A commit ends any preview of the row.
    ///
    /// # Errors
    /// [`Rejected`] if the row is unknown or read-only, or the value has the wrong kind, is not
    /// finite, is outside the row's limits, or is not one of its options. Nothing changes.
    pub fn commit(&mut self, key: &RowKey, value: PropValue) -> Result<(), Rejected> {
        let row = self
            .base_row(key)
            .ok_or_else(|| Rejected::UnknownRow(key.as_str().to_owned()))?;
        let bad = || Rejected::Invalid(key.as_str().to_owned());
        if row.read_only {
            return Err(Rejected::ReadOnly(key.as_str().to_owned()));
        }
        let ok = match (&row.value, &value) {
            (PropValue::Length(_), PropValue::Length(v))
            | (PropValue::Angle(_), PropValue::Angle(v)) => {
                v.is_finite() && row.limits.is_none_or(|l| l.contains(*v))
            }
            (PropValue::Bool(_), PropValue::Bool(_)) | (PropValue::Text(_), PropValue::Text(_)) => {
                true
            }
            (
                PropValue::Choice { options, .. },
                PropValue::Choice {
                    options: new,
                    selected,
                },
            ) => options == new && *selected < new.len(),
            _ => false,
        };
        if !ok {
            return Err(bad());
        }
        if self.preview.as_ref().is_some_and(|(k, _)| k == key) {
            self.preview = None;
        }
        self.values.insert(key.clone(), value);
        Ok(())
    }

    /// Records the live value of a scrub for `key` (not stored, no undo step; the viewport shows
    /// it). Ignored for an unknown row, a value of another kind than the row's, or a value that
    /// is not usable.
    pub fn set_preview(&mut self, key: &RowKey, value: PropValue) {
        let same_kind = self
            .base_row(key)
            .is_some_and(|r| std::mem::discriminant(&r.value) == std::mem::discriminant(&value));
        if same_kind && value.is_valid() {
            self.preview = Some((key.clone(), value));
        }
    }

    /// Drops the preview (the row went away, or the scrub was cancelled).
    pub fn clear_preview(&mut self) {
        self.preview = None;
    }

    /// The row being previewed, if any.
    #[must_use]
    pub fn previewing(&self) -> Option<&RowKey> {
        self.preview.as_ref().map(|(k, _)| k)
    }

    /// Handles an event from the panel. Returns whether anything changed.
    pub fn apply(&mut self, event: &InspectorEvent) -> bool {
        match event {
            InspectorEvent::Commit { key, value } => self.commit(key, value.clone()).is_ok(),
            InspectorEvent::Preview { key, value } => {
                self.set_preview(key, value.clone());
                self.previewing() == Some(key)
            }
            InspectorEvent::PreviewEnd { key } => {
                let ends = self.previewing() == Some(key);
                if ends {
                    self.clear_preview();
                }
                ends
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_ui::model::fixtures::Fixture;

    fn k(s: &str) -> RowKey {
        RowKey::from(s)
    }

    fn state() -> InspectorState {
        InspectorState::new(Fixture::Typical.inspector())
    }

    #[test]
    fn selection_picks_the_section() {
        let s = state();
        assert!(s.model_for(None).is_empty());
        assert!(s.model_for(Some(&k("origin"))).is_empty());
        let m = s.model_for(Some(&k("extrude-1")));
        assert_eq!(m.sections.len(), 1);
        assert_eq!(m.sections[0].title, "Extrude");
        let b = s.model_for(Some(&k("body-1")));
        assert_eq!(b.sections[0].title, "Body");
    }

    #[test]
    fn a_valid_commit_is_stored_and_shown() {
        let mut s = state();
        assert_eq!(
            s.commit(&k("extrude-1.distance"), PropValue::Length(12.5)),
            Ok(())
        );
        let m = s.model_for(Some(&k("extrude-1")));
        assert_eq!(
            m.row(&k("extrude-1.distance")).map(|r| r.value.clone()),
            Some(PropValue::Length(12.5))
        );
        assert_eq!(
            s.commit(&k("extrude-1.merge"), PropValue::Bool(false)),
            Ok(())
        );
    }

    #[test]
    fn bad_commits_are_refused_and_change_nothing() {
        let mut s = state();
        let before = s.model_for(Some(&k("extrude-1")));
        for (key, value) in [
            ("nope", PropValue::Length(1.0)),
            ("extrude-1.distance", PropValue::Length(f64::NAN)),
            ("extrude-1.distance", PropValue::Length(5000.0)),
            ("extrude-1.distance", PropValue::Angle(5.0)),
            ("extrude-1.distance", PropValue::Bool(true)),
            (
                "extrude-1.direction",
                PropValue::Choice {
                    options: vec!["x".to_owned()],
                    selected: 0,
                },
            ),
        ] {
            assert!(s.commit(&k(key), value).is_err(), "{key}");
        }
        assert_eq!(
            s.commit(&k("body-1.width"), PropValue::Length(1.0)),
            Err(Rejected::ReadOnly("body-1.width".to_owned()))
        );
        assert_eq!(s.model_for(Some(&k("extrude-1"))), before);
    }

    #[test]
    fn a_preview_shows_and_a_commit_or_restore_clears_it() {
        let mut s = state();
        // The panel's model keeps the stored value throughout.
        let shown = |s: &InspectorState| {
            s.model_for(Some(&k("extrude-1")))
                .row(&k("extrude-1.distance"))
                .map(|r| r.value.clone())
        };
        assert!(s.apply(&InspectorEvent::Preview {
            key: k("extrude-1.distance"),
            value: PropValue::Length(30.0),
        }));
        assert_eq!(shown(&s), Some(PropValue::Length(20.0)));
        assert_eq!(s.previewing(), Some(&k("extrude-1.distance")));
        // PreviewEnd for another row changes nothing; for this row it ends the preview. A
        // preview at the stored value is not an end (no inference by equality).
        assert!(!s.apply(&InspectorEvent::PreviewEnd {
            key: k("extrude-1.taper")
        }));
        assert_eq!(s.previewing(), Some(&k("extrude-1.distance")));
        s.apply(&InspectorEvent::Preview {
            key: k("extrude-1.distance"),
            value: PropValue::Length(20.0),
        });
        assert_eq!(s.previewing(), Some(&k("extrude-1.distance")));
        assert!(s.apply(&InspectorEvent::PreviewEnd {
            key: k("extrude-1.distance")
        }));
        assert_eq!(s.previewing(), None);
        // A commit ends a preview too, and what is stored is the commit.
        s.set_preview(&k("extrude-1.distance"), PropValue::Length(31.0));
        assert!(s.apply(&InspectorEvent::Commit {
            key: k("extrude-1.distance"),
            value: PropValue::Length(31.0),
        }));
        assert_eq!(s.previewing(), None);
        assert_eq!(shown(&s), Some(PropValue::Length(31.0)));
        // An unusable preview is ignored.
        s.set_preview(&k("extrude-1.distance"), PropValue::Length(f64::NAN));
        s.set_preview(&k("nope"), PropValue::Length(1.0));
        // Another kind than the row's (an angle for a length) is ignored too.
        s.set_preview(&k("extrude-1.distance"), PropValue::Angle(5.0));
        assert_eq!(s.previewing(), None);
    }

    #[test]
    fn a_preview_is_not_shown_once_its_row_is_not_selected() {
        let mut s = state();
        s.set_preview(&k("extrude-1.distance"), PropValue::Length(30.0));
        // The selection moved to the body: the preview belongs to a row that is gone, and
        // clearing it (as the workspace does on a selection change) leaves the stored value.
        assert!(
            s.model_for(Some(&k("body-1")))
                .row(&k("extrude-1.distance"))
                .is_none()
        );
        s.clear_preview();
        let m = s.model_for(Some(&k("extrude-1")));
        assert_eq!(
            m.row(&k("extrude-1.distance")).map(|r| r.value.clone()),
            Some(PropValue::Length(20.0))
        );
    }

    use cad_ui::inspector::InspectorPanel;
    use cad_ui::model::StepModifiers;
    use cad_ui::theme;
    use cad_ui::tokens::Material;
    use cad_ui::widgets;
    use gpui::{
        AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
        Subscription, TestAppContext, Window, div, px, size,
    };

    /// The workspace's wiring in miniature: the primary selection picks the model, the panel's
    /// events go through `InspectorState::apply`, and a selection change clears the preview.
    struct Fx {
        state: InspectorState,
        primary: Option<RowKey>,
        panel: Entity<InspectorPanel>,
        _sub: Subscription,
    }

    impl Fx {
        fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
            let colors = theme::colors(false, Material::Opaque);
            let model = self.state.model_for(self.primary.as_ref());
            self.panel
                .update(cx, |p, cx| p.set_model(model, colors, window, cx));
        }
    }

    impl Render for Fx {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.sync(window, cx);
            div().size_full().child(self.panel.clone())
        }
    }

    #[gpui::test]
    fn commits_round_trip_and_a_selection_change_ends_the_preview(cx: &mut TestAppContext) {
        cx.update(widgets::init);
        let (fx, vcx) = cx.add_window_view(|window, cx| {
            let panel = cx.new(|_| InspectorPanel::new(theme::colors(false, Material::Opaque)));
            let sub = cx.subscribe_in(&panel, window, |this: &mut Fx, _, e, _, cx| {
                if this.state.apply(e) {
                    cx.notify();
                }
            });
            Fx {
                state: state(),
                primary: Some(k("extrude-1")),
                panel,
                _sub: sub,
            }
        });
        vcx.simulate_resize(size(px(280.0), px(520.0)));
        vcx.run_until_parked();
        let field = fx
            .read_with(vcx, |f, cx| {
                f.panel
                    .read(cx)
                    .number_field(&k("extrude-1.distance"))
                    .cloned()
            })
            .expect("field");
        // A scrub previews: the state shows it, nothing is stored.
        vcx.update(|w, cx| {
            field.update(cx, |f, cx| {
                f.press_label(100.0, w, cx);
                f.drag_to(120.0, StepModifiers::NONE, w, cx);
            });
        });
        vcx.run_until_parked();
        assert_eq!(
            fx.read_with(vcx, |f, _| f.state.previewing().cloned()),
            Some(k("extrude-1.distance"))
        );
        // The selection moves away mid-scrub: the panel ends the preview (PreviewEnd); the stored
        // value stays.
        fx.update_in(vcx, |f, window, cx| {
            f.primary = None;
            f.sync(window, cx);
        });
        vcx.run_until_parked();
        assert_eq!(
            fx.read_with(vcx, |f, _| f.state.previewing().cloned()),
            None
        );
        assert_eq!(
            fx.read_with(vcx, |f, _| f.state.value(&k("extrude-1.distance"))),
            Some(PropValue::Length(20.0))
        );
        // Back on the feature: a typed value commits and the model shows it.
        fx.update_in(vcx, |f, window, cx| {
            f.primary = Some(k("extrude-1"));
            f.sync(window, cx);
        });
        vcx.run_until_parked();
        let field = fx
            .read_with(vcx, |f, cx| {
                f.panel
                    .read(cx)
                    .number_field(&k("extrude-1.distance"))
                    .cloned()
            })
            .expect("field");
        vcx.update(|w, cx| {
            field.update(cx, |f, cx| {
                f.enter_text("12.5", w, cx);
                f.commit(w, cx);
            });
        });
        vcx.run_until_parked();
        assert_eq!(
            fx.read_with(vcx, |f, _| f.state.value(&k("extrude-1.distance"))),
            Some(PropValue::Length(12.5))
        );
        // Typed but not committed text is committed when the selection moves away.
        let field = fx
            .read_with(vcx, |f, cx| {
                f.panel
                    .read(cx)
                    .number_field(&k("extrude-1.distance"))
                    .cloned()
            })
            .expect("field");
        vcx.update(|w, cx| {
            field.update(cx, |f, cx| f.enter_text("14", w, cx));
        });
        fx.update_in(vcx, |f, window, cx| {
            f.primary = None;
            f.sync(window, cx);
        });
        vcx.run_until_parked();
        assert_eq!(
            fx.read_with(vcx, |f, _| f.state.value(&k("extrude-1.distance"))),
            Some(PropValue::Length(14.0)),
            "the typed value landed in the state"
        );
        // An out-of-range commit that slips through (the field clamps, so force one) is refused.
        let refused = fx.update(vcx, |f, _| {
            f.state
                .commit(&k("extrude-1.distance"), PropValue::Length(1.0e9))
        });
        assert!(refused.is_err());
    }
}
