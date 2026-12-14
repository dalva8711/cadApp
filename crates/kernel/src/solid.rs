//! Solids and the primitives that create them.

use crate::KernelError;
use crate::limits::{MAX_LENGTH_MM, MIN_LENGTH_MM, check_range};

/// A closed B-rep solid, in millimeters.
///
/// Opaque: the kernel's representation is private to `cad-kernel` (ADR 0003, §3). Create one
/// with [`make_box`]; turn it into triangles with [`tessellate`](crate::tessellate).
///
/// A `Solid` is neither `Send` nor `Sync` (enforced by a marker field, ADR 0003): OCCT shape
/// handles are not safe to share between threads. Build and tessellate on the same worker thread,
/// and hand the resulting [`Mesh`](crate::Mesh) (plain data, `Send`) to other threads.
///
/// ```compile_fail
/// fn assert_send<T: Send>() {}
/// assert_send::<cad_kernel::Solid>();
/// ```
///
/// ```compile_fail
/// fn assert_sync<T: Sync>() {}
/// assert_sync::<cad_kernel::Solid>();
/// ```
pub struct Solid {
    pub(crate) inner: cadrum::Solid,
    /// Makes `Solid` `!Send` and `!Sync` regardless of what the wrapped type implements.
    _not_send: std::marker::PhantomData<*const ()>,
}

impl Solid {
    /// Exact volume of the B-rep, in mm³, computed from the surfaces rather than from a mesh.
    #[must_use]
    pub fn volume_mm3(&self) -> f64 {
        self.inner.volume()
    }

    /// Number of B-rep faces.
    #[must_use]
    pub fn face_count(&self) -> usize {
        self.inner.iter_face().count()
    }

    /// Wrap a kernel result, rejecting solids the kernel can silently produce but that are never
    /// valid (ADR 0003, §2.2): no faces, or a volume that is not finite and positive.
    fn checked(op: &'static str, inner: cadrum::Solid) -> Result<Self, KernelError> {
        let solid = Self {
            inner,
            _not_send: std::marker::PhantomData,
        };
        let faces = solid.face_count();
        if faces == 0 {
            return Err(KernelError::InvalidResult {
                op,
                reason: "the solid has no faces".to_owned(),
            });
        }
        let volume = solid.volume_mm3();
        if !(volume.is_finite() && volume > 0.0) {
            return Err(KernelError::InvalidResult {
                op,
                reason: format!("the solid's volume is {volume} mm³"),
            });
        }
        Ok(solid)
    }
}

impl std::fmt::Debug for Solid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Solid")
            .field("faces", &self.face_count())
            .field("volume_mm3", &self.volume_mm3())
            .finish()
    }
}

/// Make an axis-aligned box with one corner at the origin and the opposite corner at
/// `(dx, dy, dz)`, in millimeters.
///
/// # Errors
/// - [`KernelError::InvalidInput`] if any extent is not finite or lies outside
///   [`MIN_LENGTH_MM`]..=[`MAX_LENGTH_MM`] (this covers NaN, ±∞, zero, −0, negatives and
///   subnormals). Such values never reach the kernel, where some of them abort the process.
/// - [`KernelError::InvalidResult`] if the kernel's solid fails the post-checks (no faces, or a
///   volume that isn't positive or doesn't match `dx·dy·dz`).
pub fn make_box(dx: f64, dy: f64, dz: f64) -> Result<Solid, KernelError> {
    const OP: &str = "make_box";
    check_range("dx", dx, MIN_LENGTH_MM, MAX_LENGTH_MM)?;
    check_range("dy", dy, MIN_LENGTH_MM, MAX_LENGTH_MM)?;
    check_range("dz", dz, MIN_LENGTH_MM, MAX_LENGTH_MM)?;

    let inner = cadrum::Solid::cube(cadrum::DVec3::ZERO, cadrum::DVec3::new(dx, dy, dz));
    let solid = Solid::checked(OP, inner)?;

    let expected = dx * dy * dz;
    let volume = solid.volume_mm3();
    if (volume - expected).abs() > 1e-9 * expected {
        return Err(KernelError::InvalidResult {
            op: OP,
            reason: format!("volume {volume} mm³ differs from dx·dy·dz = {expected} mm³"),
        });
    }
    Ok(solid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_has_six_faces_and_exact_volume() {
        let s = make_box(40.0, 30.0, 20.0).unwrap();
        assert_eq!(s.face_count(), 6);
        assert!((s.volume_mm3() - 24_000.0).abs() <= 1e-9 * 24_000.0);
        assert!(format!("{s:?}").contains("faces: 6"));
    }

    #[test]
    fn invalid_extent_names_the_parameter() {
        let err = make_box(1.0, -0.0, 1.0).unwrap_err();
        assert!(matches!(err, KernelError::InvalidInput { param: "dy", .. }));
        assert!(err.to_string().contains("dy"));
    }
}
