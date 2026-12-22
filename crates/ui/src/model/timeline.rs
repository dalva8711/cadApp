//! The feature timeline view model (`TimelineModel`) and its events.

use super::{ItemIcon, RowKey, RowState};

/// One step (feature) on the timeline.
#[derive(Clone, Debug, PartialEq)]
pub struct TimelineStep {
    /// Opaque key assigned by `cad-app`.
    pub key: RowKey,
    /// User-visible name (used for the tooltip and accessibility label).
    pub label: String,
    /// Semantic icon.
    pub icon: ItemIcon,
    /// Health of the step.
    pub state: RowState,
}

impl TimelineStep {
    /// A step in the `Ok` state.
    #[must_use]
    pub fn new(key: impl Into<RowKey>, label: impl Into<String>, icon: ItemIcon) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            icon,
            state: RowState::Ok,
        }
    }

    /// Returns the step with `state` replaced.
    #[must_use]
    pub fn with_state(mut self, state: RowState) -> Self {
        self.state = state;
        self
    }
}

/// The timeline: ordered steps plus the rollback cursor.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TimelineModel {
    /// Steps in build order.
    pub steps: Vec<TimelineStep>,
    /// The rollback bar position: the number of steps that are applied, `0..=steps.len()`.
    /// `steps.len()` means "at the end" (nothing rolled back).
    pub cursor: usize,
}

impl TimelineModel {
    /// The empty timeline.
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// A timeline with the cursor at the end.
    #[must_use]
    pub fn at_end(steps: Vec<TimelineStep>) -> Self {
        let cursor = steps.len();
        Self { steps, cursor }
    }

    /// The cursor clamped to `0..=steps.len()`, so a stale model can't index out of range.
    #[must_use]
    pub fn clamped_cursor(&self) -> usize {
        self.cursor.min(self.steps.len())
    }

    /// Whether the step at `index` is past the rollback bar (shown dimmed).
    #[must_use]
    pub fn is_rolled_back(&self, index: usize) -> bool {
        index >= self.clamped_cursor()
    }

    /// The accessible name of the step at `index`: its label and its state in words, such as
    /// `"Fillet 1, failed to build"` or `"Hole 1, made by Claude, rolled back"`. Empty for an
    /// index out of range.
    #[must_use]
    pub fn accessibility_label(&self, index: usize) -> String {
        let Some(step) = self.steps.get(index) else {
            return String::new();
        };
        let mut out = step.label.clone();
        if let Some(state) = step.state.spoken() {
            out.push_str(", ");
            out.push_str(state);
        }
        if self.is_rolled_back(index) {
            out.push_str(", rolled back");
        }
        out
    }
}

/// Events the timeline emits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimelineEvent {
    /// The rollback bar was moved to a new position (`0..=steps.len()`).
    Seek {
        /// The new cursor.
        cursor: usize,
    },
    /// A step was dragged to a new index.
    Reorder {
        /// The dragged step.
        key: RowKey,
        /// Its new index in `steps` after the move.
        to_index: usize,
    },
    /// A step was suppressed or unsuppressed.
    Suppress {
        /// The step.
        key: RowKey,
        /// The requested state.
        suppressed: bool,
    },
}
