//! The `NumberField` model (task 2.24): parsing, formatting, clamping, scrub and step math, and
//! the commit-or-revert lifecycle of one numeric field. Pure Rust; the GPUI view (task 2.25)
//! drives it and turns a [`NumberCommit`] into an [`InspectorEvent::Commit`].
//!
//! Rules (design-system spec §10.7):
//! - Typing accepts a number with or without its unit: `12.5`, `12.5mm`, `12.5 mm`. Lengths are
//!   millimeters only; angles are degrees (`deg`, `°` or `º`). **No expressions**, no exponents,
//!   no `inf` or `nan`. A number beyond [`NumberKind::max_magnitude`] (1 km, or ten turns) is
//!   rejected as [`NumberParseError::TooLarge`]; a field without limits is also bounded by it.
//! - A **decimal comma** is accepted: `12,5` means 12.5. Thousands separators are never accepted,
//!   so a number may hold at most one `.` or `,`.
//! - Display shows up to 3 decimals with trailing zeros trimmed (`12.5`, `40`, `0.125`).
//! - Out-of-range values are **clamped**, and the commit carries a [`ClampHint`] for the brief
//!   `status.warning` hint. A stored value that is already outside the limits is left alone
//!   until the user moves it: a scrub or step away from the range does nothing, and one back
//!   toward it lands on the near bound (or inside the range). Text that isn't a number is
//!   **invalid**: the field keeps the text and shows [`NumberFieldModel::error_message`].
//! - Scrub: horizontal drag on the label; Shift is fine (0.1x), Option is coarse (10x). The
//!   value updates live and commits once on release (one undo step). Up/Down step the same way.
//! - Return or blur commits; Escape reverts.
//!
//! Every function here is total: no input string, delta or modifier combination panics, and no
//! committed value is ever NaN or infinite.
//!
//! [`InspectorEvent::Commit`]: super::InspectorEvent::Commit

use super::{NumberLimits, PropError, PropValue};

/// Longest input, in bytes, that [`parse_number`] looks at. Longer text is rejected with
/// [`NumberParseError::TooLong`] before any scanning, so pasting a huge string costs nothing.
pub const MAX_INPUT_BYTES: usize = 128;

/// Decimals shown by [`format_number`] (spec §10.7: "up to 3 decimals").
pub const DISPLAY_DECIMALS: usize = 3;

/// Points of horizontal drag per step while scrubbing.
pub const SCRUB_POINTS_PER_STEP: f64 = 2.0;

/// Tolerance for deciding whether a value changed, in the field's unit (mm or degrees).
pub const VALUE_EPSILON: f64 = 1e-9;

/// What a field holds: a length in millimeters or an angle in degrees.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NumberKind {
    /// A length, always in millimeters.
    Length,
    /// An angle, in degrees.
    Angle,
}

impl NumberKind {
    /// The unit suffix shown after the value: `mm` or `deg`.
    #[must_use]
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Length => "mm",
            Self::Angle => "deg",
        }
    }

    /// The spoken unit, singular or plural: `millimeter(s)` or `degree(s)`.
    #[must_use]
    pub fn spoken_unit(self, plural: bool) -> &'static str {
        match (self, plural) {
            (Self::Length, false) => "millimeter",
            (Self::Length, true) => "millimeters",
            (Self::Angle, false) => "degree",
            (Self::Angle, true) => "degrees",
        }
    }

    /// The step used when a row has no [`NumberLimits`]: 1 mm or 1 degree.
    #[must_use]
    pub fn default_step(self) -> f64 {
        1.0
    }

    /// The largest magnitude a field of this kind accepts: 1,000,000 mm (1 km) or 3600 degrees
    /// (ten turns). Parsing rejects anything larger, and a field without limits clamps to it.
    #[must_use]
    pub fn max_magnitude(self) -> f64 {
        match self {
            Self::Length => 1e6,
            Self::Angle => 3600.0,
        }
    }

    /// The limits used when a row has none: `±max_magnitude` with the default step.
    #[must_use]
    pub fn sanity_limits(self) -> NumberLimits {
        let m = self.max_magnitude();
        NumberLimits::new_unchecked(-m, m, self.default_step())
    }

    /// The kind of a `Length` or `Angle` value; `None` for other value kinds.
    #[must_use]
    pub fn of(value: &PropValue) -> Option<Self> {
        match value {
            PropValue::Length(_) => Some(Self::Length),
            PropValue::Angle(_) => Some(Self::Angle),
            _ => None,
        }
    }

    /// Wraps a number as a [`PropValue`] of this kind.
    ///
    /// # Errors
    /// [`PropError::NonFinite`] for NaN or infinity.
    pub fn prop_value(self, value: f64) -> Result<PropValue, PropError> {
        match self {
            Self::Length => PropValue::length(value),
            Self::Angle => PropValue::angle(value),
        }
    }

    fn accepts_unit(self, unit: &str) -> bool {
        let names: &[&str] = match self {
            Self::Length => &[
                "mm",
                "millimeter",
                "millimeters",
                "millimetre",
                "millimetres",
            ],
            // U+00BA (º, Option-0 on a US keyboard) is often typed for the degree sign.
            Self::Angle => &["deg", "°", "\u{ba}", "degree", "degrees"],
        };
        names.iter().any(|n| unit.eq_ignore_ascii_case(n))
    }
}

/// Units we recognize but don't accept in this field: reported as
/// [`NumberParseError::WrongUnit`] rather than "not a number", so the message can say which unit
/// to use.
const KNOWN_UNITS: &[&str] = &[
    "mm",
    "millimeter",
    "millimeters",
    "millimetre",
    "millimetres",
    "cm",
    "m",
    "um",
    "µm",
    "in",
    "inch",
    "inches",
    "\"",
    "ft",
    "'",
    "deg",
    "°",
    "\u{ba}",
    "degree",
    "degrees",
    "rad",
    "radian",
    "radians",
];

/// Why text could not be read as a number.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NumberParseError {
    /// Nothing but whitespace.
    #[error("the field is empty")]
    Empty,
    /// Longer than [`MAX_INPUT_BYTES`].
    #[error("the text is too long to be a number")]
    TooLong,
    /// Not a plain decimal number with an optional unit (expressions, letters, two separators).
    #[error("not a number")]
    NotANumber,
    /// A known unit that this field doesn't take, such as `in` in a length field.
    #[error("unit \"{found}\" isn't supported here; use {expected}")]
    WrongUnit {
        /// The unit as typed.
        found: String,
        /// The unit symbol the field takes (`mm` or `deg`).
        expected: &'static str,
    },
    /// Larger in magnitude than [`NumberKind::max_magnitude`].
    #[error("the number is too large")]
    TooLarge,
}

/// Parses a length (mm) or an angle (degrees), with an optional unit suffix.
///
/// Grammar, after trimming whitespace: an optional sign (`+`, `-` or the Unicode minus `−`),
/// digits with at most one decimal separator (`.` or `,`) and at least one digit, then optional
/// whitespace and an optional unit (case-insensitive). The value is **not** clamped to any row's
/// limits, but its magnitude must not exceed [`NumberKind::max_magnitude`]. `-0` reads as `0`.
///
/// # Errors
/// See [`NumberParseError`].
pub fn parse_number(input: &str, kind: NumberKind) -> Result<f64, NumberParseError> {
    if input.len() > MAX_INPUT_BYTES {
        return Err(NumberParseError::TooLong);
    }
    let s = input.trim();
    if s.is_empty() {
        return Err(NumberParseError::Empty);
    }

    // `ascii` holds a string `f64::from_str` accepts: `-?digits(.digits)?` in ASCII.
    let mut ascii = String::with_capacity(s.len());
    let mut chars = s.char_indices().peekable();
    if let Some(&(_, c)) = chars.peek() {
        match c {
            '-' | '\u{2212}' => {
                ascii.push('-');
                chars.next();
            }
            '+' => {
                chars.next();
            }
            _ => {}
        }
    }
    let mut digits = 0_usize;
    let mut separators = 0_usize;
    let mut rest_start = s.len();
    for (i, c) in chars {
        match c {
            '0'..='9' => {
                digits += 1;
                ascii.push(c);
            }
            '.' | ',' => {
                separators += 1;
                if separators > 1 {
                    return Err(NumberParseError::NotANumber);
                }
                ascii.push('.');
            }
            _ => {
                rest_start = i;
                break;
            }
        }
    }
    if digits == 0 {
        return Err(NumberParseError::NotANumber);
    }

    // `rest_start` came from `char_indices`, so it is a char boundary.
    let unit = s.get(rest_start..).unwrap_or_default().trim_start();
    if !unit.is_empty() && !kind.accepts_unit(unit) {
        return Err(
            if KNOWN_UNITS.iter().any(|u| unit.eq_ignore_ascii_case(u)) {
                NumberParseError::WrongUnit {
                    found: unit.to_owned(),
                    expected: kind.symbol(),
                }
            } else {
                NumberParseError::NotANumber
            },
        );
    }

    let value: f64 = ascii.parse().map_err(|_| NumberParseError::NotANumber)?;
    if value.is_finite() && value.abs() <= kind.max_magnitude() {
        // Adding +0.0 turns a -0.0 into 0.0.
        Ok(value + 0.0)
    } else {
        Err(NumberParseError::TooLarge)
    }
}

/// Formats a number for display: up to [`DISPLAY_DECIMALS`] decimals, trailing zeros and a
/// trailing point trimmed, and never `-0`. No unit (the view draws the unit separately).
/// Non-finite input formats as an empty string, which never parses.
#[must_use]
pub fn format_number(value: f64) -> String {
    if !value.is_finite() {
        return String::new();
    }
    let mut s = format!("{value:.DISPLAY_DECIMALS$}");
    if s.contains('.') {
        let trimmed = s.trim_end_matches('0').trim_end_matches('.').len();
        s.truncate(trimmed);
    }
    if s == "-0" {
        s.remove(0);
    }
    s
}

/// [`format_number`] followed by a space and the unit symbol: `12.5 mm`, `15 deg`.
#[must_use]
pub fn format_with_unit(value: f64, kind: NumberKind) -> String {
    format!("{} {}", format_number(value), kind.symbol())
}

/// The value as `VoiceOver` should speak it: `40 millimeters`, `1 millimeter`, `15 degrees`.
#[must_use]
pub fn accessible_value(value: f64, kind: NumberKind) -> String {
    let number = format_number(value);
    let plural = number != "1" && number != "-1";
    format!("{number} {}", kind.spoken_unit(plural))
}

/// Which bound a value was clamped to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bound {
    /// The lower bound.
    Min,
    /// The upper bound.
    Max,
}

/// A value was out of range and was clamped. Drives the brief `status.warning` hint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClampHint {
    /// Which bound was applied.
    pub bound: Bound,
    /// The value after clamping (the bound).
    pub applied: f64,
}

impl ClampHint {
    /// The hint text: "Minimum is 0.1 mm" or "Maximum is 500 mm".
    #[must_use]
    pub fn message(&self, kind: NumberKind) -> String {
        let which = match self.bound {
            Bound::Min => "Minimum",
            Bound::Max => "Maximum",
        };
        format!("{which} is {}", format_with_unit(self.applied, kind))
    }
}

/// Clamps `value` into `l` and says which bound was hit.
fn clamp(value: f64, l: NumberLimits) -> (f64, Option<ClampHint>) {
    if value < l.min() {
        let applied = l.min();
        (
            applied,
            Some(ClampHint {
                bound: Bound::Min,
                applied,
            }),
        )
    } else if value > l.max() {
        let applied = l.max();
        (
            applied,
            Some(ClampHint {
                bound: Bound::Max,
                applied,
            }),
        )
    } else {
        (value, None)
    }
}

/// Moves from `base` to `raw` for a scrub or a step. Like [`clamp`], except that when `base` is
/// already outside the limits, a move that doesn't come back toward the range returns `None`
/// (hold `base`), so a stored out-of-range value is never clamped by a move away from the range.
fn constrain(base: f64, raw: f64, l: NumberLimits) -> Option<(f64, Option<ClampHint>)> {
    let held = (raw < l.min() && base < l.min() && raw <= base)
        || (raw > l.max() && base > l.max() && raw >= base);
    if held { None } else { Some(clamp(raw, l)) }
}

/// Removes binary noise from step arithmetic (`0.1 + 0.2`) by rounding to a millionth of the
/// unit, far below the 3 displayed decimals. Values too large for that are returned as is.
fn tidy(value: f64) -> f64 {
    if value.abs() < 1e12 {
        // Adding +0.0 turns a -0.0 into 0.0.
        (value * 1e6).round() / 1e6 + 0.0
    } else {
        value
    }
}

/// Modifier keys held during a scrub or an arrow-key step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StepModifiers {
    /// Shift: fine, 0.1x.
    pub shift: bool,
    /// Option: coarse, 10x.
    pub option: bool,
}

impl StepModifiers {
    /// No modifiers.
    pub const NONE: Self = Self {
        shift: false,
        option: false,
    };

    /// The step multiplier: 0.1 with Shift, 10 with Option, 1 with neither or both.
    #[must_use]
    pub fn multiplier(self) -> f64 {
        match (self.shift, self.option) {
            (true, false) => 0.1,
            (false, true) => 10.0,
            _ => 1.0,
        }
    }
}

/// Direction of an arrow-key step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepDirection {
    /// Up arrow: increase.
    Up,
    /// Down arrow: decrease.
    Down,
}

/// A committed change: what the view turns into one [`InspectorEvent::Commit`].
///
/// [`InspectorEvent::Commit`]: super::InspectorEvent::Commit
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NumberCommit {
    /// The new value (finite, within the limits).
    pub value: f64,
    /// The value before the commit.
    pub previous: f64,
    /// Set when the entered or scrubbed value was out of range and was clamped.
    pub clamp: Option<ClampHint>,
}

/// What a blur did ([`NumberFieldModel::commit_or_revert`]).
#[derive(Clone, Debug, PartialEq)]
pub enum CommitOutcome {
    /// The value changed; emit one commit event.
    Committed(NumberCommit),
    /// Nothing to commit (not editing, or the same value).
    Unchanged,
    /// The text was not a valid number, so the edit was dropped. The view may flash
    /// [`NumberFieldModel::message_for`] this error.
    Reverted(NumberParseError),
}

#[derive(Clone, Debug)]
struct Draft {
    /// The text as the user is typing it.
    text: String,
    /// The text the edit started from; committing it unchanged keeps the exact value.
    original: String,
}

#[derive(Clone, Copy, Debug)]
struct Scrub {
    /// The value the current run of drag is measured from.
    base: f64,
    /// Drag since `base`, in points.
    accum: f64,
    /// The multiplier `accum` was measured with; a modifier change rebases.
    multiplier: f64,
    /// The live value.
    live: f64,
    /// Set while the live value sits on a bound because of clamping.
    clamp: Option<ClampHint>,
}

/// The state of one numeric field: its committed value, an optional text draft while the user
/// types, an optional scrub in progress, and the last commit error.
///
/// Lifecycle: [`begin_edit`](Self::begin_edit) → [`set_text`](Self::set_text) →
/// [`commit`](Self::commit) (Return) or [`commit_or_revert`](Self::commit_or_revert) (blur) or
/// [`revert`](Self::revert) (Escape). Scrubbing: [`begin_scrub`](Self::begin_scrub) →
/// [`scrub_by`](Self::scrub_by) … → [`end_scrub`](Self::end_scrub) (release) or
/// [`cancel_scrub`](Self::cancel_scrub) (Escape).
#[derive(Clone, Debug)]
pub struct NumberFieldModel {
    kind: NumberKind,
    limits: Option<NumberLimits>,
    value: f64,
    draft: Option<Draft>,
    scrub: Option<Scrub>,
    error: Option<NumberParseError>,
}

impl NumberFieldModel {
    /// A field holding `value` (mm or degrees). The value is kept as given, even if outside the
    /// limits: the field shows the document's truth and only clamps what the user enters.
    ///
    /// # Errors
    /// [`PropError::NonFinite`] for NaN or infinity.
    pub fn new(
        kind: NumberKind,
        value: f64,
        limits: Option<NumberLimits>,
    ) -> Result<Self, PropError> {
        if !value.is_finite() {
            return Err(PropError::NonFinite);
        }
        Ok(Self {
            kind,
            limits,
            value,
            draft: None,
            scrub: None,
            error: None,
        })
    }

    /// A field for a `Length` or `Angle` value with optional limits (for example from a
    /// [`PropRow`](super::PropRow)); `None` for other value kinds or a non-finite number.
    #[must_use]
    pub fn for_value(value: &PropValue, limits: Option<NumberLimits>) -> Option<Self> {
        let kind = NumberKind::of(value)?;
        Self::new(kind, value.number()?, limits).ok()
    }

    /// Length or angle.
    #[must_use]
    pub fn kind(&self) -> NumberKind {
        self.kind
    }

    /// The limits, if any (for the accessibility min, max and step).
    #[must_use]
    pub fn limits(&self) -> Option<NumberLimits> {
        self.limits
    }

    /// The limits that are applied: the row's, or [`NumberKind::sanity_limits`] when it has
    /// none. Also the accessibility min, max and step.
    #[must_use]
    pub fn effective_limits(&self) -> NumberLimits {
        self.limits.unwrap_or_else(|| self.kind.sanity_limits())
    }

    /// The step for arrows, scrubbing and the accessibility step: the limits' step, or
    /// [`NumberKind::default_step`].
    #[must_use]
    pub fn step(&self) -> f64 {
        self.effective_limits().step()
    }

    /// The committed value.
    #[must_use]
    pub fn value(&self) -> f64 {
        self.value
    }

    /// The value to show now: the live scrub value while scrubbing, else the committed value.
    #[must_use]
    pub fn shown_value(&self) -> f64 {
        self.scrub.map_or(self.value, |s| s.live)
    }

    /// Replaces the committed value from outside (the model was rebuilt). An edit or scrub in
    /// progress is kept; it commits against the new value.
    ///
    /// # Errors
    /// [`PropError::NonFinite`] for NaN or infinity; the old value is kept.
    pub fn set_value(&mut self, value: f64) -> Result<(), PropError> {
        if !value.is_finite() {
            return Err(PropError::NonFinite);
        }
        self.value = value;
        Ok(())
    }

    /// Whether a text edit is in progress.
    #[must_use]
    pub fn is_editing(&self) -> bool {
        self.draft.is_some()
    }

    /// Whether a scrub is in progress.
    #[must_use]
    pub fn is_scrubbing(&self) -> bool {
        self.scrub.is_some()
    }

    /// The text for the input: the draft while editing, else the formatted shown value. No unit.
    #[must_use]
    pub fn text(&self) -> String {
        match &self.draft {
            Some(d) => d.text.clone(),
            None => format_number(self.shown_value()),
        }
    }

    /// The error from the last failed [`commit`](Self::commit), cleared by any edit. When set,
    /// the view shows the invalid state with [`error_message`](Self::error_message).
    #[must_use]
    pub fn error(&self) -> Option<&NumberParseError> {
        self.error.as_ref()
    }

    /// Whether the field is in the invalid state.
    #[must_use]
    pub fn is_invalid(&self) -> bool {
        self.error.is_some()
    }

    /// The user-facing invalid message for the current error (or the generic one when there is
    /// none), for example "Enter a number between 0.1 and 500 mm".
    #[must_use]
    pub fn error_message(&self) -> String {
        match &self.error {
            Some(e) => self.message_for(e),
            None => self.range_message(self.limits),
        }
    }

    /// The user-facing message for `error`: the spec's range text, plus "Use mm." (or "Use
    /// deg.") for a wrong unit. For a [`CommitOutcome::Reverted`] flash.
    #[must_use]
    pub fn message_for(&self, error: &NumberParseError) -> String {
        match error {
            NumberParseError::WrongUnit { expected, .. } => {
                format!(
                    "{}. Use {expected}.",
                    self.range_message(self.message_limits())
                )
            }
            NumberParseError::TooLarge if self.limits.is_none() => {
                self.range_message(Some(self.kind.sanity_limits()))
            }
            _ => self.range_message(self.message_limits()),
        }
    }

    /// The range to name in messages: the row's limits narrowed to the sanity bound, since
    /// nothing beyond it parses. The row's limits as they are if the two don't overlap.
    fn message_limits(&self) -> Option<NumberLimits> {
        let l = self.limits?;
        let m = self.kind.max_magnitude();
        Some(NumberLimits::new(l.min().max(-m), l.max().min(m), l.step()).unwrap_or(l))
    }

    fn range_message(&self, limits: Option<NumberLimits>) -> String {
        let unit = self.kind.symbol();
        match limits {
            Some(l) => format!(
                "Enter a number between {} and {} {unit}",
                format_number(l.min()),
                format_number(l.max())
            ),
            None => format!("Enter a number in {unit}"),
        }
    }

    /// The accessibility value of the shown value, for example "40 millimeters".
    #[must_use]
    pub fn accessible_value(&self) -> String {
        accessible_value(self.shown_value(), self.kind)
    }

    /// Starts a text edit from the formatted committed value. Does nothing if already editing.
    /// Ends a scrub in progress by reverting it.
    pub fn begin_edit(&mut self) {
        self.cancel_scrub();
        if self.draft.is_none() {
            let text = format_number(self.value);
            self.draft = Some(Draft {
                original: text.clone(),
                text,
            });
        }
    }

    /// Replaces the draft text (starting an edit if needed) and clears the error.
    pub fn set_text(&mut self, text: impl Into<String>) {
        self.begin_edit();
        if let Some(d) = &mut self.draft {
            d.text = text.into();
        }
        self.error = None;
    }

    /// Parses the draft without committing: `Ok(clamped value, hint)` or the parse error. For
    /// live feedback while typing. `None` when not editing.
    #[must_use]
    pub fn validate_draft(&self) -> Option<Result<(f64, Option<ClampHint>), NumberParseError>> {
        let d = self.draft.as_ref()?;
        let limits = self.effective_limits();
        Some(parse_number(&d.text, self.kind).map(|v| clamp(v, limits)))
    }

    /// Return: commits the draft.
    ///
    /// - Not editing, or the text is unchanged from when the edit began: ends the edit and
    ///   returns `Ok(None)`. The exact value is kept even though only 3 decimals were shown.
    /// - Valid text: clamps it, ends the edit, and returns `Ok(Some(commit))` if the value
    ///   changed by more than [`VALUE_EPSILON`], else `Ok(None)`.
    ///
    /// # Errors
    /// The parse error, if the text is not a number. The draft is kept and the field enters the
    /// invalid state.
    pub fn commit(&mut self) -> Result<Option<NumberCommit>, NumberParseError> {
        let Some(d) = &self.draft else {
            return Ok(None);
        };
        if d.text.trim() == d.original {
            self.draft = None;
            self.error = None;
            return Ok(None);
        }
        let parsed = match parse_number(&d.text, self.kind) {
            Ok(v) => v,
            Err(e) => {
                self.error = Some(e.clone());
                return Err(e);
            }
        };
        self.draft = None;
        self.error = None;
        let (value, clamp) = clamp(parsed, self.effective_limits());
        Ok(self.apply(value, clamp))
    }

    /// Blur: commits if the draft is valid, otherwise reverts. Never leaves an edit open.
    pub fn commit_or_revert(&mut self) -> CommitOutcome {
        match self.commit() {
            Ok(Some(c)) => CommitOutcome::Committed(c),
            Ok(None) => CommitOutcome::Unchanged,
            Err(e) => {
                self.revert();
                CommitOutcome::Reverted(e)
            }
        }
    }

    /// Escape: drops the draft and any scrub, and clears the error. The committed value is
    /// unchanged.
    pub fn revert(&mut self) {
        self.draft = None;
        self.scrub = None;
        self.error = None;
    }

    /// Up/Down: steps by [`step`](Self::step) times the modifier multiplier, clamps, and commits
    /// at once. While editing, steps from the draft if it is valid (else from the committed
    /// value) and ends the edit. Returns the commit if the value changed. From a stored value
    /// outside the limits, a step away from the range does nothing and a step back lands on the
    /// near bound.
    pub fn step_by(
        &mut self,
        direction: StepDirection,
        modifiers: StepModifiers,
    ) -> Option<NumberCommit> {
        // An untouched draft is the stored value: step from it exactly, so an out-of-range
        // value isn't clamped by a step away from the range.
        let untouched = self
            .draft
            .as_ref()
            .is_none_or(|d| d.text.trim() == d.original);
        let base = match self.validate_draft() {
            Some(Ok((v, _))) if !untouched => v,
            _ => self.value,
        };
        self.revert();
        let delta = self.step() * modifiers.multiplier();
        let raw = match direction {
            StepDirection::Up => base + delta,
            StepDirection::Down => base - delta,
        };
        if !raw.is_finite() {
            return None;
        }
        let (value, clamp) = constrain(base, tidy(raw), self.effective_limits())?;
        self.apply(value, clamp)
    }

    /// Starts a scrub from the committed value. Drops any draft. Does nothing if already
    /// scrubbing.
    pub fn begin_scrub(&mut self) {
        if self.scrub.is_some() {
            return;
        }
        self.draft = None;
        self.error = None;
        self.scrub = Some(Scrub {
            base: self.value,
            accum: 0.0,
            multiplier: 1.0,
            live: self.value,
            clamp: None,
        });
    }

    /// Adds `dx` points of horizontal drag (right is positive) and returns the live value.
    /// Every [`SCRUB_POINTS_PER_STEP`] points move one step times the modifier multiplier; a
    /// modifier change applies from the current value on. The live value is clamped, and a drag
    /// back from a bound moves at once. Less than one step of drag changes nothing, and from a
    /// stored value outside the limits a drag away from the range holds it (see
    /// [`step_by`](Self::step_by)). Non-finite deltas are ignored. Starts a scrub if none is in
    /// progress.
    pub fn scrub_by(&mut self, dx: f64, modifiers: StepModifiers) -> f64 {
        self.begin_scrub();
        let limits = self.effective_limits();
        let step = limits.step();
        let Some(s) = &mut self.scrub else {
            return self.value;
        };
        let multiplier = modifiers.multiplier();
        if (multiplier - s.multiplier).abs() > f64::EPSILON {
            s.base = s.live;
            s.accum = 0.0;
            s.multiplier = multiplier;
        }
        let accum = s.accum + dx;
        if !accum.is_finite() {
            return s.live;
        }
        s.accum = accum;
        let steps = (accum / SCRUB_POINTS_PER_STEP).trunc();
        // `steps` is a whole number, so this means zero.
        if steps.abs() < 0.5 {
            // Less than one step from `base`: show `base` as is (never clamp it). A hint from
            // reaching a bound is kept, so jitter at the bound doesn't drop it.
            s.live = s.base;
            return s.live;
        }
        let raw = s.base + steps * step * multiplier;
        if !raw.is_finite() {
            return s.live;
        }
        if let Some((live, hint)) = constrain(s.base, tidy(raw), limits) {
            s.live = live;
            s.clamp = hint;
            if hint.is_some() {
                // Rebase on the bound so dragging back moves immediately.
                s.base = live;
                s.accum = 0.0;
            }
        } else {
            // Dragging further out from an out-of-range value: hold it, and forget the drag so
            // coming back moves at once.
            s.live = s.base;
            s.clamp = None;
            s.accum = 0.0;
        }
        s.live
    }

    /// Release: ends the scrub and commits the live value as one change, if it differs from the
    /// value at the start of the drag.
    pub fn end_scrub(&mut self) -> Option<NumberCommit> {
        let s = self.scrub.take()?;
        self.apply(s.live, s.clamp)
    }

    /// Escape during a scrub: ends it without committing. The committed value never moved, so the
    /// field shows it again.
    pub fn cancel_scrub(&mut self) {
        self.scrub = None;
    }

    /// Sets the committed value and reports the change, if any.
    fn apply(&mut self, value: f64, clamp: Option<ClampHint>) -> Option<NumberCommit> {
        let previous = self.value;
        if (value - previous).abs() <= VALUE_EPSILON {
            return None;
        }
        self.value = value;
        Some(NumberCommit {
            value,
            previous,
            clamp,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const TOL: f64 = 1e-9;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= TOL
    }

    fn mm(s: &str) -> Result<f64, NumberParseError> {
        parse_number(s, NumberKind::Length)
    }

    fn deg(s: &str) -> Result<f64, NumberParseError> {
        parse_number(s, NumberKind::Angle)
    }

    fn limits(min: f64, max: f64, step: f64) -> NumberLimits {
        match NumberLimits::new(min, max, step) {
            Ok(l) => l,
            Err(e) => panic!("bad test limits: {e}"),
        }
    }

    fn field(value: f64, lim: Option<NumberLimits>) -> NumberFieldModel {
        match NumberFieldModel::new(NumberKind::Length, value, lim) {
            Ok(f) => f,
            Err(e) => panic!("bad test field: {e}"),
        }
    }

    fn ok(r: Result<f64, NumberParseError>) -> f64 {
        match r {
            Ok(v) => v,
            Err(e) => panic!("expected a number, got {e:?}"),
        }
    }

    #[test]
    fn parses_plain_and_suffixed_lengths() {
        assert!(close(ok(mm("12.5")), 12.5));
        assert!(close(ok(mm("12.5 mm")), 12.5));
        assert!(close(ok(mm("12.5mm")), 12.5));
        assert!(close(ok(mm("12.5 MM")), 12.5));
        assert!(close(ok(mm("12.5 millimeters")), 12.5));
        assert!(close(ok(mm("40")), 40.0));
        assert!(close(ok(mm(".5")), 0.5));
        assert!(close(ok(mm("5.")), 5.0));
        assert!(close(ok(mm("+3")), 3.0));
        assert!(close(ok(mm("-3.25")), -3.25));
        assert!(close(ok(mm("\u{2212}3")), -3.0));
        assert!(close(ok(mm("007")), 7.0));
    }

    #[test]
    fn decimal_comma_is_a_decimal_point() {
        assert!(close(ok(mm("12,5")), 12.5));
        assert!(close(ok(mm("12,5 mm")), 12.5));
        assert!(close(ok(deg("7,25°")), 7.25));
        // Thousands separators are never accepted.
        assert_eq!(mm("1,000.5"), Err(NumberParseError::NotANumber));
        assert_eq!(mm("1.000,5"), Err(NumberParseError::NotANumber));
        assert_eq!(mm("1 000"), Err(NumberParseError::NotANumber));
    }

    #[test]
    fn whitespace_is_trimmed() {
        assert!(close(ok(mm("  12.5  ")), 12.5));
        assert!(close(ok(mm("\t12.5\n")), 12.5));
        assert!(close(ok(mm("\u{a0}12.5 \u{a0}mm\u{a0}")), 12.5));
        assert!(close(ok(mm("12.5   mm")), 12.5));
    }

    #[test]
    fn empty_and_blank_are_empty() {
        assert_eq!(mm(""), Err(NumberParseError::Empty));
        assert_eq!(mm("   "), Err(NumberParseError::Empty));
        assert_eq!(mm("\u{3000}"), Err(NumberParseError::Empty));
    }

    #[test]
    fn rejects_non_numbers_and_expressions() {
        for s in [
            "abc", "mm", ".", "-", "+", "-.", "1..2", "1.2.3", "1+2", "2*3", "1e3", "1E3", "inf",
            "NaN", "infinity", "0x10", "--1", "+-1", "12 mm mm", "12mmx", "１２", "12 m m", "(1)",
        ] {
            assert_eq!(mm(s), Err(NumberParseError::NotANumber), "{s:?}");
        }
    }

    #[test]
    fn wrong_units_are_named() {
        assert_eq!(
            mm("2 in"),
            Err(NumberParseError::WrongUnit {
                found: "in".into(),
                expected: "mm"
            })
        );
        assert_eq!(
            mm("15 deg"),
            Err(NumberParseError::WrongUnit {
                found: "deg".into(),
                expected: "mm"
            })
        );
        assert_eq!(
            deg("15 mm"),
            Err(NumberParseError::WrongUnit {
                found: "mm".into(),
                expected: "deg"
            })
        );
        assert!(close(ok(deg("15")), 15.0));
        assert!(close(ok(deg("15 deg")), 15.0));
        assert!(close(ok(deg("15°")), 15.0));
        assert!(close(ok(deg("15 Degrees")), 15.0));
    }

    #[test]
    fn long_and_huge_inputs_are_errors() {
        let long = "1".repeat(MAX_INPUT_BYTES + 1);
        assert_eq!(mm(&long), Err(NumberParseError::TooLong));
        let ten_mb = "9".repeat(10_000_000);
        assert_eq!(mm(&ten_mb), Err(NumberParseError::TooLong));
        // 128 nines fit the length limit but are far past the 1 km sanity bound.
        assert_eq!(
            mm(&"9".repeat(MAX_INPUT_BYTES)),
            Err(NumberParseError::TooLarge)
        );
    }

    #[test]
    fn formats_up_to_three_decimals() {
        assert_eq!(format_number(12.5), "12.5");
        assert_eq!(format_number(40.0), "40");
        assert_eq!(format_number(0.125), "0.125");
        assert_eq!(format_number(0.1234), "0.123");
        assert_eq!(format_number(0.0006), "0.001");
        assert_eq!(format_number(-0.0), "0");
        assert_eq!(format_number(-0.0001), "0");
        assert_eq!(format_number(-2.5), "-2.5");
        assert_eq!(format_number(f64::NAN), "");
        assert_eq!(format_number(f64::INFINITY), "");
        assert_eq!(format_with_unit(12.5, NumberKind::Length), "12.5 mm");
        assert_eq!(format_with_unit(15.0, NumberKind::Angle), "15 deg");
    }

    #[test]
    fn accessible_values_speak_the_unit() {
        assert_eq!(accessible_value(40.0, NumberKind::Length), "40 millimeters");
        assert_eq!(accessible_value(1.0, NumberKind::Length), "1 millimeter");
        assert_eq!(accessible_value(1.5, NumberKind::Length), "1.5 millimeters");
        assert_eq!(accessible_value(0.0, NumberKind::Length), "0 millimeters");
        assert_eq!(accessible_value(15.0, NumberKind::Angle), "15 degrees");
        assert_eq!(accessible_value(-1.0, NumberKind::Angle), "-1 degree");
        assert_eq!(field(40.0, None).accessible_value(), "40 millimeters");
    }

    #[test]
    fn out_of_range_clamps_with_a_hint() {
        let mut f = field(20.0, Some(limits(0.1, 500.0, 0.1)));
        f.set_text("600");
        let c = f.commit();
        let Ok(Some(c)) = c else {
            panic!("expected a commit, got {c:?}");
        };
        assert!(close(c.value, 500.0));
        assert!(close(c.previous, 20.0));
        let hint = c.clamp.unwrap_or_else(|| panic!("expected a clamp hint"));
        assert_eq!(hint.bound, Bound::Max);
        assert_eq!(hint.message(NumberKind::Length), "Maximum is 500 mm");
        assert!(close(f.value(), 500.0));

        f.set_text("0");
        let c = f.commit();
        let Ok(Some(c)) = c else {
            panic!("expected a commit, got {c:?}");
        };
        assert!(close(c.value, 0.1));
        assert_eq!(c.clamp.map(|h| h.bound), Some(Bound::Min));
        assert_eq!(
            c.clamp.map(|h| h.message(NumberKind::Length)).as_deref(),
            Some("Minimum is 0.1 mm")
        );

        f.set_text("250");
        let c = f.commit();
        let Ok(Some(c)) = c else {
            panic!("expected a commit, got {c:?}");
        };
        assert_eq!(c.clamp, None);
    }

    #[test]
    fn invalid_text_keeps_the_draft_and_shows_the_message() {
        let mut f = field(20.0, Some(limits(0.1, 500.0, 0.1)));
        f.set_text("abc");
        assert_eq!(f.commit(), Err(NumberParseError::NotANumber));
        assert!(f.is_invalid());
        assert!(f.is_editing());
        assert_eq!(f.text(), "abc");
        assert!(close(f.value(), 20.0));
        assert_eq!(f.error_message(), "Enter a number between 0.1 and 500 mm");
        // Editing clears the invalid state.
        f.set_text("ab");
        assert!(!f.is_invalid());
        // Empty is invalid too.
        f.set_text("");
        assert_eq!(f.commit(), Err(NumberParseError::Empty));
        assert_eq!(field(1.0, None).error_message(), "Enter a number in mm");
    }

    #[test]
    fn typing_then_enter_commits_once() {
        let mut f = field(20.0, None);
        f.begin_edit();
        assert_eq!(f.text(), "20");
        f.set_text("12.5");
        let c = f.commit();
        let Ok(Some(c)) = c else {
            panic!("expected a commit, got {c:?}");
        };
        assert!(close(c.value, 12.5));
        assert!(!f.is_editing());
        assert_eq!(f.text(), "12.5");
        // A second Return has nothing to commit.
        assert_eq!(f.commit(), Ok(None));
    }

    #[test]
    fn unchanged_text_keeps_the_exact_value() {
        let mut f = field(12.345_678, None);
        f.begin_edit();
        assert_eq!(f.text(), "12.346");
        assert_eq!(f.commit(), Ok(None));
        assert!(close(f.value(), 12.345_678));
        // Same number typed differently but equal within tolerance: no commit either.
        let mut g = field(12.5, None);
        g.set_text("12,5 mm");
        assert_eq!(g.commit(), Ok(None));
        assert!(!g.is_editing());
    }

    #[test]
    fn escape_reverts_and_blur_commits_or_reverts() {
        let mut f = field(20.0, None);
        f.set_text("30");
        f.revert();
        assert!(!f.is_editing());
        assert!(close(f.value(), 20.0));

        f.set_text("30");
        let c = f.commit_or_revert();
        assert!(matches!(c, CommitOutcome::Committed(c) if close(c.value, 30.0)));
        f.set_text("30 mm");
        assert_eq!(f.commit_or_revert(), CommitOutcome::Unchanged);
        assert_eq!(f.commit_or_revert(), CommitOutcome::Unchanged);

        f.set_text("thirty");
        assert_eq!(
            f.commit_or_revert(),
            CommitOutcome::Reverted(NumberParseError::NotANumber)
        );
        assert!(!f.is_editing());
        assert!(!f.is_invalid());
        assert!(close(f.value(), 30.0));
    }

    #[test]
    fn modifier_multipliers() {
        assert!(close(StepModifiers::NONE.multiplier(), 1.0));
        let shift = StepModifiers {
            shift: true,
            option: false,
        };
        let option = StepModifiers {
            shift: false,
            option: true,
        };
        let both = StepModifiers {
            shift: true,
            option: true,
        };
        assert!(close(shift.multiplier(), 0.1));
        assert!(close(option.multiplier(), 10.0));
        assert!(close(both.multiplier(), 1.0));
    }

    #[test]
    fn arrows_step_and_commit() {
        let mut f = field(20.0, Some(limits(0.1, 500.0, 0.5)));
        let c = f.step_by(StepDirection::Up, StepModifiers::NONE);
        assert!(c.is_some_and(|c| close(c.value, 20.5)));
        let shift = StepModifiers {
            shift: true,
            option: false,
        };
        let c = f.step_by(StepDirection::Down, shift);
        assert!(c.is_some_and(|c| close(c.value, 20.45)));
        let option = StepModifiers {
            shift: false,
            option: true,
        };
        let c = f.step_by(StepDirection::Up, option);
        assert!(c.is_some_and(|c| close(c.value, 25.45)));
        // Stepping from a valid draft ends the edit.
        f.set_text("100");
        let c = f.step_by(StepDirection::Up, StepModifiers::NONE);
        assert!(c.is_some_and(|c| close(c.value, 100.5)));
        assert!(!f.is_editing());
        // Clamps at the bound, then reports no change.
        let mut g = field(499.9, Some(limits(0.1, 500.0, 0.5)));
        let c = g.step_by(StepDirection::Up, StepModifiers::NONE);
        assert!(c.is_some_and(|c| close(c.value, 500.0) && c.clamp.is_some()));
        assert_eq!(g.step_by(StepDirection::Up, StepModifiers::NONE), None);
    }

    #[test]
    fn steps_have_no_binary_noise() {
        let mut f = field(0.0, Some(limits(-10.0, 10.0, 0.1)));
        for _ in 0..3 {
            f.step_by(StepDirection::Up, StepModifiers::NONE);
        }
        // Exactly 0.3, not 0.30000000000000004.
        assert_eq!(f.value().to_bits(), 0.3_f64.to_bits());
        assert_eq!(f.text(), "0.3");
    }

    #[test]
    fn scrub_moves_by_steps_per_points() {
        let mut f = field(20.0, Some(limits(0.1, 500.0, 0.1)));
        f.begin_scrub();
        assert!(f.is_scrubbing());
        // 10 points = 5 steps of 0.1.
        assert!(close(f.scrub_by(10.0, StepModifiers::NONE), 20.5));
        // Less than one step's worth adds nothing yet...
        assert!(close(f.scrub_by(1.0, StepModifiers::NONE), 20.5));
        // ...but it accumulates.
        assert!(close(f.scrub_by(1.0, StepModifiers::NONE), 20.6));
        // The committed value doesn't move until release.
        assert!(close(f.value(), 20.0));
        assert!(close(f.shown_value(), 20.6));
        assert_eq!(f.accessible_value(), "20.6 millimeters");
        let c = f.end_scrub();
        assert!(c.is_some_and(|c| close(c.value, 20.6) && close(c.previous, 20.0)));
        assert!(!f.is_scrubbing());
        assert!(close(f.value(), 20.6));
    }

    #[test]
    fn scrub_modifiers_scale_and_rebase() {
        let mut f = field(20.0, Some(limits(0.1, 500.0, 1.0)));
        let option = StepModifiers {
            shift: false,
            option: true,
        };
        let shift = StepModifiers {
            shift: true,
            option: false,
        };
        // Option: 4 points = 2 steps x 10 = 20.
        assert!(close(f.scrub_by(4.0, option), 40.0));
        // Switching to Shift rebases at 40: 4 points = 2 x 0.1.
        assert!(close(f.scrub_by(4.0, shift), 40.2));
        // Left drag decreases.
        assert!(close(f.scrub_by(-6.0, StepModifiers::NONE), 37.2));
    }

    #[test]
    fn scrub_clamps_and_drag_back_moves_at_once() {
        let mut f = field(499.0, Some(limits(0.1, 500.0, 1.0)));
        assert!(close(f.scrub_by(1000.0, StepModifiers::NONE), 500.0));
        assert!(close(f.scrub_by(-2.0, StepModifiers::NONE), 499.0));
        let c = f.end_scrub();
        assert_eq!(c, None, "499 -> 499 is no change");
    }

    #[test]
    fn scrub_escape_restores_and_ignores_bad_deltas() {
        let mut f = field(20.0, None);
        f.scrub_by(20.0, StepModifiers::NONE);
        assert!(close(f.shown_value(), 30.0));
        f.cancel_scrub();
        assert!(!f.is_scrubbing());
        assert!(close(f.value(), 20.0));

        let mut g = field(20.0, None);
        assert!(close(g.scrub_by(f64::NAN, StepModifiers::NONE), 20.0));
        assert!(close(g.scrub_by(f64::INFINITY, StepModifiers::NONE), 20.0));
        let big = g.scrub_by(f64::MAX, StepModifiers::NONE);
        assert!(big.is_finite());
        let big2 = g.scrub_by(f64::MAX, StepModifiers::NONE);
        assert!(big2.is_finite());
        assert!(g.end_scrub().is_none_or(|c| c.value.is_finite()));
    }

    #[test]
    fn construction_rejects_non_finite_and_builds_from_rows() {
        assert!(NumberFieldModel::new(NumberKind::Length, f64::NAN, None).is_err());
        assert!(NumberFieldModel::new(NumberKind::Angle, f64::INFINITY, None).is_err());
        let mut f = field(1.0, None);
        assert!(f.set_value(f64::NAN).is_err());
        assert!(close(f.value(), 1.0));

        let lim = limits(-89.0, 89.0, 0.5);
        let a = NumberFieldModel::for_value(&PropValue::Angle(15.0), Some(lim));
        let a = a.unwrap_or_else(|| panic!("angle row should build"));
        assert_eq!(a.kind(), NumberKind::Angle);
        assert!(close(a.step(), 0.5));
        assert_eq!(a.limits(), Some(lim));
        assert_eq!(a.accessible_value(), "15 degrees");
        assert!(NumberFieldModel::for_value(&PropValue::Bool(true), None).is_none());
        assert!(NumberFieldModel::for_value(&PropValue::Length(f64::NAN), None).is_none());
        assert!(close(field(1.0, None).step(), 1.0));
    }

    #[test]
    fn commit_values_become_prop_values() {
        assert_eq!(
            NumberKind::Length.prop_value(12.5),
            Ok(PropValue::Length(12.5))
        );
        assert_eq!(
            NumberKind::Angle.prop_value(15.0),
            Ok(PropValue::Angle(15.0))
        );
        assert_eq!(
            NumberKind::Length.prop_value(f64::NAN),
            Err(PropError::NonFinite)
        );
        assert_eq!(
            NumberKind::of(&PropValue::Length(1.0)),
            Some(NumberKind::Length)
        );
        assert_eq!(NumberKind::of(&PropValue::Text(String::new())), None);
    }

    fn lim500() -> Option<NumberLimits> {
        NumberLimits::new(0.1, 500.0, 1.0).ok()
    }

    #[test]
    fn stored_out_of_range_value_survives_tiny_scrubs() {
        let mut f = field(600.0, lim500());
        assert!(close(f.scrub_by(0.0, StepModifiers::NONE), 600.0));
        assert_eq!(f.end_scrub(), None);
        assert!(close(f.value(), 600.0));

        assert!(close(f.scrub_by(1.0, StepModifiers::NONE), 600.0));
        assert!(close(f.scrub_by(-1.0, StepModifiers::NONE), 600.0));
        assert_eq!(f.end_scrub(), None);
        assert!(close(f.value(), 600.0));

        // Dragging further out holds the value...
        assert!(close(f.scrub_by(50.0, StepModifiers::NONE), 600.0));
        assert_eq!(f.end_scrub(), None);
        assert!(close(f.value(), 600.0));
    }

    #[test]
    fn scrub_back_toward_the_range_snaps_to_the_near_bound() {
        let mut f = field(600.0, lim500());
        // ...and the drag out is forgotten, so coming back moves at once. Two 1-point moves
        // add up to one step.
        f.scrub_by(50.0, StepModifiers::NONE);
        assert!(close(f.scrub_by(-1.0, StepModifiers::NONE), 600.0));
        assert!(close(f.scrub_by(-1.0, StepModifiers::NONE), 500.0));
        assert!(close(f.scrub_by(-2.0, StepModifiers::NONE), 499.0));
        let c = f.end_scrub();
        assert!(c.is_some_and(|c| close(c.value, 499.0) && close(c.previous, 600.0)));

        let mut g = field(600.0, lim500());
        g.scrub_by(-2.0, StepModifiers::NONE);
        let c = g.end_scrub();
        let max = Some(Bound::Max);
        assert!(c.is_some_and(|c| close(c.value, 500.0) && c.clamp.map(|h| h.bound) == max));
    }

    #[test]
    fn stored_out_of_range_value_survives_steps_away() {
        let mut f = field(600.0, lim500());
        assert_eq!(f.step_by(StepDirection::Up, StepModifiers::NONE), None);
        assert!(close(f.value(), 600.0));
        let c = f.step_by(StepDirection::Down, StepModifiers::NONE);
        assert!(c.is_some_and(|c| close(c.value, 500.0)));

        let mut low = field(-5.0, Some(limits(0.0, 10.0, 1.0)));
        assert_eq!(low.step_by(StepDirection::Down, StepModifiers::NONE), None);
        assert!(close(low.value(), -5.0));
        let c = low.step_by(StepDirection::Up, StepModifiers::NONE);
        assert!(
            c.is_some_and(|c| close(c.value, 0.0) && c.clamp.map(|h| h.bound) == Some(Bound::Min))
        );

        // A big step back can pass through the range to the far bound.
        let mut g = field(600.0, Some(limits(0.1, 10.0, 100.0)));
        let c = g.step_by(StepDirection::Down, StepModifiers::NONE);
        assert!(c.is_some_and(|c| close(c.value, 10.0)));
    }

    #[test]
    fn untouched_draft_steps_from_the_stored_value() {
        let mut f = field(600.0, lim500());
        f.begin_edit();
        assert_eq!(f.text(), "600");
        assert_eq!(f.step_by(StepDirection::Up, StepModifiers::NONE), None);
        assert!(close(f.value(), 600.0));
        f.begin_edit();
        let c = f.step_by(StepDirection::Down, StepModifiers::NONE);
        assert!(c.is_some_and(|c| close(c.value, 500.0)));
        // A typed draft is still the base (clamped).
        let mut g = field(600.0, lim500());
        g.set_text("700");
        let c = g.step_by(StepDirection::Down, StepModifiers::NONE);
        assert!(c.is_some_and(|c| close(c.value, 499.0)));
    }

    #[test]
    fn clamp_hint_survives_jitter_at_a_bound() {
        let mut f = field(499.0, lim500());
        f.scrub_by(100.0, StepModifiers::NONE);
        f.scrub_by(1.0, StepModifiers::NONE);
        f.scrub_by(-1.0, StepModifiers::NONE);
        let c = f.end_scrub();
        let max = Some(Bound::Max);
        assert!(c.is_some_and(|c| close(c.value, 500.0) && c.clamp.map(|h| h.bound) == max));
    }

    #[test]
    fn messages_name_the_range_that_parses() {
        let f = field(0.0, Some(limits(-1e9, 1e9, 1.0)));
        assert_eq!(
            f.message_for(&NumberParseError::TooLarge),
            "Enter a number between -1000000 and 1000000 mm"
        );
        assert_eq!(
            f.message_for(&NumberParseError::NotANumber),
            "Enter a number between -1000000 and 1000000 mm"
        );
        let g = field(0.0, Some(limits(0.0, 2e6, 1.0)));
        assert_eq!(
            g.message_for(&NumberParseError::NotANumber),
            "Enter a number between 0 and 1000000 mm"
        );
    }

    #[test]
    fn fields_without_limits_have_a_sanity_bound() {
        assert!(close(ok(mm("1000000")), 1e6));
        assert_eq!(mm("1000000.001"), Err(NumberParseError::TooLarge));
        assert_eq!(mm("-1000001"), Err(NumberParseError::TooLarge));
        assert!(close(ok(deg("3600")), 3600.0));
        assert_eq!(deg("3601"), Err(NumberParseError::TooLarge));

        let mut f = field(0.0, None);
        assert_eq!(f.effective_limits(), NumberKind::Length.sanity_limits());
        assert!(close(f.scrub_by(1e12, StepModifiers::NONE), 1e6));
        let c = f.end_scrub();
        assert!(c.is_some_and(|c| c.clamp.map(|h| h.bound) == Some(Bound::Max)));
        assert_eq!(f.step_by(StepDirection::Up, StepModifiers::NONE), None);

        f.set_text("2000000");
        assert_eq!(f.commit(), Err(NumberParseError::TooLarge));
        assert_eq!(
            f.error_message(),
            "Enter a number between -1000000 and 1000000 mm"
        );
    }

    #[test]
    fn ordinal_indicator_is_a_degree_sign_and_minus_zero_is_zero() {
        assert!(close(ok(deg("15º")), 15.0));
        assert!(close(ok(deg("15 º")), 15.0));
        assert_eq!(
            mm("15º"),
            Err(NumberParseError::WrongUnit {
                found: "\u{ba}".into(),
                expected: "mm"
            })
        );
        for s in ["-0", "-0.0", "\u{2212}0", "-0,000 mm"] {
            assert_eq!(ok(mm(s)).to_bits(), 0.0_f64.to_bits(), "{s:?}");
        }
    }

    #[test]
    fn wrong_unit_message_names_the_unit() {
        let mut f = field(20.0, Some(limits(0.1, 500.0, 0.1)));
        f.set_text("2 in");
        assert!(f.commit().is_err());
        assert_eq!(
            f.error_message(),
            "Enter a number between 0.1 and 500 mm. Use mm."
        );
        let mut a = NumberFieldModel::new(NumberKind::Angle, 0.0, Some(limits(-89.0, 89.0, 0.5)))
            .unwrap_or_else(|e| panic!("{e}"));
        a.set_text("3 mm");
        let outcome = a.commit_or_revert();
        let CommitOutcome::Reverted(e) = outcome else {
            panic!("expected a revert, got {outcome:?}");
        };
        assert_eq!(
            a.message_for(&e),
            "Enter a number between -89 and 89 deg. Use deg."
        );
        assert_eq!(
            a.message_for(&NumberParseError::Empty),
            "Enter a number between -89 and 89 deg"
        );
    }

    /// Values on the display grid (multiples of 0.001), up to 1 km.
    fn grid_value() -> impl Strategy<Value = f64> {
        (-1_000_000_000_i64..=1_000_000_000_i64).prop_map(|k| {
            #[allow(clippy::cast_precision_loss)] // |k| <= 1e9 < 2^53: exact.
            let v = k as f64;
            v / 1000.0
        })
    }

    /// Anything a field might hold or be typed: odd separators, units, signs and Unicode.
    fn number_like() -> impl Strategy<Value = String> {
        prop_oneof![
            any::<String>(),
            "[ \t]*[-+\u{2212}]?[0-9]{0,40}[.,]?[0-9]{0,40}[ ]*(mm|MM|deg|°|in|cm|x|e3)?[ ]*",
            "[0-9.,eE+\\-*/() a-z°\u{2212}\u{a0}\u{3000}１２]{0,200}",
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 2048, ..ProptestConfig::default() })]

        /// format → parse returns the value within 1e-9 mm on the display grid, and formatting
        /// the result gives the same text.
        #[test]
        fn grid_values_round_trip(v in grid_value()) {
            for kind in [NumberKind::Length, NumberKind::Angle] {
                if v.abs() > kind.max_magnitude() {
                    continue;
                }
                let s = format_number(v);
                let back = parse_number(&s, kind);
                prop_assert!(back.is_ok(), "{s:?} -> {back:?}");
                let back = back.unwrap_or(f64::NAN);
                prop_assert!((back - v).abs() <= 1e-9, "{v} -> {s} -> {back}");
                prop_assert_eq!(format_number(back), s.clone());
                let with_unit = parse_number(&format_with_unit(v, kind), kind);
                prop_assert!(with_unit.is_ok_and(|b| (b - v).abs() <= 1e-9));
            }
        }

        /// Any finite value round-trips to within half a display step (plus 1e-9), and the text
        /// is stable after one round trip.
        #[test]
        fn any_value_round_trips_to_display_precision(v in -1e6_f64..1e6_f64) {
            let s = format_number(v);
            let back = parse_number(&s, NumberKind::Length);
            prop_assert!(back.is_ok(), "{s:?} -> {back:?}");
            let back = back.unwrap_or(f64::NAN);
            prop_assert!((back - v).abs() <= 0.0005 + 1e-9, "{v} -> {s} -> {back}");
            prop_assert_eq!(format_number(back), s);
        }

        /// Arbitrary text never panics, and a success is always finite.
        #[test]
        fn arbitrary_strings_never_panic(s in number_like()) {
            for kind in [NumberKind::Length, NumberKind::Angle] {
                if let Ok(v) = parse_number(&s, kind) {
                    prop_assert!(v.is_finite());
                }
            }
        }

        /// Any sequence of field operations with arbitrary text and deltas never panics and
        /// never leaves a non-finite or out-of-range committed value.
        #[test]
        fn field_operations_never_panic(
            start in -1000.0_f64..1000.0,
            ops in proptest::collection::vec(
                (0_u8..9, number_like(), any::<f64>(), any::<bool>(), any::<bool>()),
                0..24,
            ),
        ) {
            let lim = limits(-500.0, 500.0, 0.1);
            let mut f = field(start, Some(lim));
            for (op, text, dx, shift, option) in ops {
                let m = StepModifiers { shift, option };
                match op {
                    0 => f.begin_edit(),
                    1 => f.set_text(text),
                    2 => { let _ = f.commit(); }
                    3 => { let _ = f.commit_or_revert(); }
                    4 => f.revert(),
                    5 => {
                        // From the stored value (no draft), Up never lowers it and Down never
                        // raises it.
                        let from_value = !f.is_editing();
                        let before = f.value();
                        let dir = if shift { StepDirection::Up } else { StepDirection::Down };
                        let _ = f.step_by(dir, m);
                        if from_value {
                            match dir {
                                StepDirection::Up => prop_assert!(f.value() >= before),
                                StepDirection::Down => prop_assert!(f.value() <= before),
                            }
                        }
                    }
                    6 => {
                        let v = f.scrub_by(dx, m);
                        prop_assert!(v.to_bits() == start.to_bits() || lim.contains(v), "{v}");
                    }
                    7 => { let _ = f.end_scrub(); }
                    _ => f.cancel_scrub(),
                }
                // A stored out-of-range start is kept until the user moves it into the range;
                // after that the value never leaves it.
                let v = f.value();
                prop_assert!(v.to_bits() == start.to_bits() || lim.contains(v), "{v}");
                prop_assert!(f.shown_value().is_finite());
                let _ = (f.text(), f.accessible_value(), f.error_message(), f.validate_draft());
            }
            if let CommitOutcome::Committed(c) = f.commit_or_revert() {
                prop_assert!(lim.contains(c.value));
            }
        }
    }
}
