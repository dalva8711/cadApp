//! Documented input limits, checked before any call into the geometry kernel (ADR 0003, §2.1).

use crate::KernelError;

/// Smallest accepted length, in millimeters (1 µm).
///
/// Well above OCCT's `Precision::Confusion()` (1e-7 mm), so no accepted value is degenerate to
/// the kernel, and far below anything a 3D printer can resolve.
pub const MIN_LENGTH_MM: f64 = 1e-3;

/// Largest accepted length, in millimeters (10 m).
///
/// Far beyond any printable part, and small enough that [`Mesh`](crate::Mesh) positions keep
/// sub-micrometer resolution in `f32` (one ulp at 10 000 is about 0.001 mm).
pub const MAX_LENGTH_MM: f64 = 10_000.0;

/// Smallest accepted chordal tessellation tolerance, in millimeters.
///
/// Bounds the triangle count (and memory) a single [`tessellate`](crate::tessellate) call can
/// produce on curved surfaces.
pub const MIN_CHORDAL_TOL_MM: f64 = 1e-3;

/// Largest accepted chordal tessellation tolerance, in millimeters.
pub const MAX_CHORDAL_TOL_MM: f64 = 10.0;

/// Angular deflection used by [`tessellate`](crate::tessellate), in radians: the largest angle
/// between the normals of adjacent facets on a curved surface. It keeps small fillets round even
/// when the chordal tolerance alone would allow very few facets.
pub const ANGULAR_DEFLECTION_RAD: f64 = 0.1;

/// Check that `value` is finite and within `[min, max]`.
///
/// NaN, ±∞, zero, −0, negatives and subnormals all fail, because `min > 0`.
pub(crate) fn check_range(
    param: &'static str,
    value: f64,
    min: f64,
    max: f64,
) -> Result<(), KernelError> {
    let reason = if !value.is_finite() {
        "must be a finite number".to_owned()
    } else if value < min || value > max {
        format!("must be between {min} and {max} mm")
    } else {
        return Ok(());
    };
    Err(KernelError::InvalidInput {
        param,
        value,
        reason,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_check_rejects_everything_outside() {
        for v in [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            0.0,
            -0.0,
            -1.0,
            f64::MIN_POSITIVE / 2.0,
            MIN_LENGTH_MM / 2.0,
            MAX_LENGTH_MM * 1.000_001,
            f64::MAX,
        ] {
            assert!(
                check_range("x", v, MIN_LENGTH_MM, MAX_LENGTH_MM).is_err(),
                "{v} accepted"
            );
        }
        for v in [MIN_LENGTH_MM, 1.0, MAX_LENGTH_MM] {
            assert!(check_range("x", v, MIN_LENGTH_MM, MAX_LENGTH_MM).is_ok());
        }
    }

    #[test]
    fn limits_are_consistent() {
        const {
            assert!(MIN_LENGTH_MM >= 1e-7);
            assert!(MIN_LENGTH_MM < MAX_LENGTH_MM);
            assert!(MIN_CHORDAL_TOL_MM > 0.0);
            assert!(MIN_CHORDAL_TOL_MM < MAX_CHORDAL_TOL_MM);
            assert!(ANGULAR_DEFLECTION_RAD > 0.0);
        }
    }
}
