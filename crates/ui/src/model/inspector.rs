//! The inspector view model (`InspectorModel`) and its events.
//!
//! The Phase 6 specs panel reuses [`PropRow`] for its section (ADR 0007).

use super::RowKey;

/// Why a numeric value or its limits were rejected.
#[derive(Clone, Copy, Debug, PartialEq, thiserror::Error)]
pub enum PropError {
    /// A length or angle was NaN or infinite.
    #[error("the value is not a finite number")]
    NonFinite,
    /// Limits that are non-finite, have `min > max`, or a step that isn't positive.
    #[error("invalid limits: min {min}, max {max}, step {step}")]
    InvalidLimits {
        /// Lower bound given.
        min: f64,
        /// Upper bound given.
        max: f64,
        /// Step given.
        step: f64,
    },
}

/// Range and step of a numeric row, in the row's unit (mm for lengths, degrees for angles).
/// `NumberField` (tasks 2.24 and 2.25) clamps to it and maps it to the accessibility
/// min, max and step. Always valid: finite, `min <= max`, `step > 0`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NumberLimits {
    min: f64,
    max: f64,
    step: f64,
}

impl NumberLimits {
    /// Creates limits.
    ///
    /// # Errors
    /// [`PropError::InvalidLimits`] if any value is non-finite, `min > max`, or `step <= 0`.
    pub fn new(min: f64, max: f64, step: f64) -> Result<Self, PropError> {
        let ok = min.is_finite() && max.is_finite() && step.is_finite() && min <= max && step > 0.0;
        if ok {
            Ok(Self { min, max, step })
        } else {
            Err(PropError::InvalidLimits { min, max, step })
        }
    }

    /// For compile-time fixture constants; every use is checked by a fixture test.
    pub(crate) const fn new_unchecked(min: f64, max: f64, step: f64) -> Self {
        Self { min, max, step }
    }

    /// Lower bound.
    #[must_use]
    pub fn min(&self) -> f64 {
        self.min
    }

    /// Upper bound.
    #[must_use]
    pub fn max(&self) -> f64 {
        self.max
    }

    /// Increment for arrow keys and the accessibility step.
    #[must_use]
    pub fn step(&self) -> f64 {
        self.step
    }

    /// Whether `value` is finite and within `min..=max`.
    #[must_use]
    pub fn contains(&self, value: f64) -> bool {
        value.is_finite() && (self.min..=self.max).contains(&value)
    }

    /// `value` clamped into `min..=max`; a NaN becomes `min`.
    #[must_use]
    pub fn clamp(&self, value: f64) -> f64 {
        if value.is_nan() {
            self.min
        } else {
            value.clamp(self.min, self.max)
        }
    }
}

/// The value of one property row.
///
/// `PartialEq` is structural and meant for tests; don't use it for change detection
/// (`NaN != NaN`). Prefer [`PropValue::length`] and [`PropValue::angle`], which reject
/// non-finite numbers.
#[derive(Clone, Debug, PartialEq)]
pub enum PropValue {
    /// A length in **millimeters** (always mm; the display unit is a formatting concern).
    Length(f64),
    /// An angle in degrees.
    Angle(f64),
    /// An on/off switch.
    Bool(bool),
    /// One of a fixed list of options.
    Choice {
        /// The user-visible options, in display order.
        options: Vec<String>,
        /// Index of the chosen option. A value outside `options` renders as no choice.
        selected: usize,
    },
    /// Free text.
    Text(String),
}

impl PropValue {
    /// A length in mm.
    ///
    /// # Errors
    /// [`PropError::NonFinite`] for NaN or infinity.
    pub fn length(mm: f64) -> Result<Self, PropError> {
        finite(mm).map(Self::Length)
    }

    /// An angle in degrees.
    ///
    /// # Errors
    /// [`PropError::NonFinite`] for NaN or infinity.
    pub fn angle(deg: f64) -> Result<Self, PropError> {
        finite(deg).map(Self::Angle)
    }

    /// The number held by a `Length` or `Angle`.
    #[must_use]
    pub fn number(&self) -> Option<f64> {
        match self {
            Self::Length(v) | Self::Angle(v) => Some(*v),
            _ => None,
        }
    }

    /// The chosen option's label, for a `Choice` whose index is in range.
    #[must_use]
    pub fn choice_label(&self) -> Option<&str> {
        match self {
            Self::Choice { options, selected } => options.get(*selected).map(String::as_str),
            _ => None,
        }
    }

    /// Whether the value is usable: numbers are finite and a choice index is in range.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        match self {
            Self::Length(v) | Self::Angle(v) => v.is_finite(),
            Self::Choice { options, selected } => *selected < options.len(),
            Self::Bool(_) | Self::Text(_) => true,
        }
    }
}

fn finite(v: f64) -> Result<f64, PropError> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(PropError::NonFinite)
    }
}

/// One row of the inspector. `PartialEq` is structural, for tests only (see [`PropValue`]).
#[derive(Clone, Debug, PartialEq)]
pub struct PropRow {
    /// Opaque key assigned by `cad-app`; returned in [`InspectorEvent::Commit`].
    pub key: RowKey,
    /// User-visible label.
    pub label: String,
    /// Current value.
    pub value: PropValue,
    /// Shown but not editable (for example, computed volume).
    pub read_only: bool,
    /// Range and step for a `Length` or `Angle` row; `None` means unbounded with the field's
    /// default step. Ignored (and reported by [`PropRow::is_valid`]) on other value kinds.
    pub limits: Option<NumberLimits>,
}

impl PropRow {
    /// An editable row.
    #[must_use]
    pub fn new(key: impl Into<RowKey>, label: impl Into<String>, value: PropValue) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            value,
            read_only: false,
            limits: None,
        }
    }

    /// Returns the row with numeric limits.
    #[must_use]
    pub fn with_limits(mut self, limits: NumberLimits) -> Self {
        self.limits = Some(limits);
        self
    }

    /// Whether the row is consistent: the value is valid, limits appear only on numeric rows,
    /// and a numeric value lies within its limits.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        if !self.value.is_valid() {
            return false;
        }
        match (self.limits, self.value.number()) {
            (None, _) => true,
            (Some(l), Some(v)) => l.contains(v),
            (Some(_), None) => false,
        }
    }

    /// Returns the row marked read-only.
    #[must_use]
    pub fn read_only(mut self) -> Self {
        self.read_only = true;
        self
    }
}

/// A titled group of rows. `PartialEq` is structural, for tests only.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    /// Section header.
    pub title: String,
    /// Rows in display order.
    pub rows: Vec<PropRow>,
}

/// The whole inspector. No sections means nothing is selected (the empty state reads "Select
/// something to see its properties"). `PartialEq` is structural, for tests only.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InspectorModel {
    /// Why the selected feature failed to build, in plain words; shown above the sections.
    pub problem: Option<String>,
    /// Sections in display order.
    pub sections: Vec<Section>,
}

impl InspectorModel {
    /// The empty inspector.
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// Whether there is nothing to show.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.problem.is_none() && self.sections.iter().all(|s| s.rows.is_empty())
    }

    /// All rows across sections, in display order.
    pub fn rows(&self) -> impl Iterator<Item = &PropRow> {
        self.sections.iter().flat_map(|s| s.rows.iter())
    }

    /// Finds a row by key.
    #[must_use]
    pub fn row(&self, key: &RowKey) -> Option<&PropRow> {
        self.rows().find(|r| &r.key == key)
    }
}

/// Events the inspector emits. `PartialEq` is structural, for tests only.
#[derive(Clone, Debug, PartialEq)]
pub enum InspectorEvent {
    /// The user committed a new value (Enter, blur, toggle or pick). One event per commit.
    Commit {
        /// The row.
        key: RowKey,
        /// The new value. `cad-app` validates it before applying.
        value: PropValue,
    },
    /// The user is still dragging a scrub: show `value` live (a viewport preview), but do not
    /// change the document or add an undo step. One [`InspectorEvent::Commit`] follows on
    /// release; if the drag is cancelled or returns to the start, an
    /// [`InspectorEvent::PreviewEnd`] follows instead. A `Commit` for the row also ends its
    /// preview. Consumers that do not preview can ignore it.
    Preview {
        /// The row.
        key: RowKey,
        /// The value to show now. Not validated and not stored.
        value: PropValue,
    },
    /// The preview of a row is over without a commit: stop showing it and show the stored value.
    /// Sent when a scrub is cancelled or ends where it began, when the row vanishes or is
    /// rebuilt mid-scrub (selection change, a new kind or limits), and when the row turns
    /// inert. This is explicit: a consumer never infers the end of a preview by comparing
    /// values.
    PreviewEnd {
        /// The row.
        key: RowKey,
    },
}
