//! View models and events for the `cad-ui` components (ADR 0007).
//!
//! Everything in this module is **plain data**: no GPUI type appears here, so the models can be
//! built, compared and unit-tested without a window or an app context. Components render these
//! models and emit the events defined next to them; `cad-app` builds the models (from fixtures in
//! Phase 2, from the document through `cad-app/src/bind/` adapters in Phase 5) and turns events
//! into actions.
//!
//! Rules from ADR 0007:
//! - **Keys are opaque.** [`RowKey`] is assigned by `cad-app`; `cad-ui` never interprets it.
//! - **Lengths are millimeters, always.** [`PropValue::Length`] holds mm; the display unit is a
//!   formatting concern.
//!
//! The `PartialEq` derives on the models are **structural, for tests**. They are not a change
//! detector: a model holding `NaN` never equals itself. Numeric constructors
//! ([`PropValue::length`], [`PropValue::angle`], [`NumberLimits::new`]) reject non-finite values.

pub mod fixtures;
pub mod inspector;
pub mod number;
pub mod timeline;
pub mod toast;
pub mod tree;

use std::fmt;
use std::sync::Arc;

pub use inspector::{
    InspectorEvent, InspectorModel, NumberLimits, PropError, PropRow, PropValue, Section,
};
pub use number::{
    Bound, ClampHint, CommitOutcome, NumberCommit, NumberFieldModel, NumberKind, NumberParseError,
    StepDirection, StepModifiers,
};
pub use timeline::{TimelineEvent, TimelineModel, TimelineStep};
pub use toast::{AUTO_DISMISS, MAX_VISIBLE, ShownToast, Toast, ToastId, ToastKind, ToastQueue};
pub use tree::{DropPosition, NavKey, SelectMode, TreeEvent, TreeModel, TreeModelError, TreeRow};

/// Opaque identifier of a row, step or property, assigned by `cad-app`.
///
/// Cheap to clone (a shared string). `cad-ui` only compares keys for equality and hands them
/// back in events; it never parses them.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RowKey(Arc<str>);

impl RowKey {
    /// Creates a key from any string.
    #[must_use]
    pub fn new(key: impl AsRef<str>) -> Self {
        Self(Arc::from(key.as_ref()))
    }

    /// The key as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for RowKey {
    fn from(key: &str) -> Self {
        Self::new(key)
    }
}

impl From<String> for RowKey {
    fn from(key: String) -> Self {
        Self(Arc::from(key))
    }
}

impl fmt::Debug for RowKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "RowKey({:?})", &*self.0)
    }
}

impl fmt::Display for RowKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Health of a tree row or timeline step.
///
/// The look-ahead variants (`Error`, `AiMade`) ship in Phase 2 so later phases don't churn the
/// goldens (ADR 0007).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum RowState {
    /// Built normally.
    #[default]
    Ok,
    /// Turned off by the user; shown dimmed.
    Suppressed,
    /// Failed to build; the message is user-facing and shown in a tooltip or the inspector.
    Error(String),
    /// Created by the Claude agent (Phase 8); shown with the AI badge.
    AiMade,
}

impl RowState {
    /// Whether this is the error state.
    #[must_use]
    pub fn is_error(&self) -> bool {
        matches!(self, Self::Error(_))
    }

    /// The error message, if this is the error state.
    #[must_use]
    pub fn error_message(&self) -> Option<&str> {
        match self {
            Self::Error(msg) => Some(msg),
            _ => None,
        }
    }

    /// The state in words for an accessible name; `None` for `Ok`. Shared by the tree and the
    /// timeline, so both say the same thing.
    #[must_use]
    pub fn spoken(&self) -> Option<&'static str> {
        match self {
            Self::Ok => None,
            Self::Suppressed => Some("suppressed"),
            Self::Error(_) => Some("failed to build"),
            Self::AiMade => Some("made by Claude"),
        }
    }
}

/// Semantic icon of a tree row or timeline step. The component maps it to a glyph (Lucide or
/// our own SVG); the model never names an asset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ItemIcon {
    /// A grouping folder ("Bodies", "Sketches").
    Folder,
    /// A solid body.
    Body,
    /// A 2D sketch.
    Sketch,
    /// A reference plane.
    Plane,
    /// The origin.
    Origin,
    /// An extrude feature.
    Extrude,
    /// A revolve feature.
    Revolve,
    /// A fillet feature.
    Fillet,
    /// A chamfer feature.
    Chamfer,
    /// A hole feature.
    Hole,
    /// A boolean (combine) feature.
    Boolean,
}
