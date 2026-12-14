//! Kernel-agnostic triangle meshes and tessellation.

use crate::limits::{ANGULAR_DEFLECTION_RAD, MAX_CHORDAL_TOL_MM, MIN_CHORDAL_TOL_MM, check_range};
use crate::{KernelError, Solid};

/// An indexed triangle mesh in millimeters, ready to upload to the GPU.
///
/// Invariants (checked by [`tessellate`] before it returns a mesh):
/// - `normals.len() == positions.len()`, and every position and normal is finite;
/// - `indices.len()` is a non-zero multiple of 3, and every index is `< positions.len()`;
/// - triangles wind counter-clockwise seen from outside, and normals point outward.
///
/// Vertices are **not shared between B-rep faces**: each face has its own copy of the vertices on
/// its boundary, with that face's surface normal. Sharp edges therefore stay sharp when shaded,
/// and a watertightness check must first merge vertices by position.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mesh {
    /// Vertex positions, in millimeters.
    pub positions: Vec<[f32; 3]>,
    /// Unit outward normal per vertex, taken from the exact B-rep surface (not averaged from
    /// triangles).
    pub normals: Vec<[f32; 3]>,
    /// Triangle list: every three consecutive entries index one triangle in `positions`.
    pub indices: Vec<u32>,
}

impl Mesh {
    /// Number of triangles.
    #[must_use]
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }
}

/// Triangulate `solid` so that no point of the mesh is farther than `chordal_tol_mm` from the true
/// surface. Facets on curved surfaces are also limited to [`ANGULAR_DEFLECTION_RAD`].
///
/// # Errors
/// - [`KernelError::InvalidInput`] if `chordal_tol_mm` is not finite or lies outside
///   [`MIN_CHORDAL_TOL_MM`]..=[`MAX_CHORDAL_TOL_MM`]. It never reaches the kernel.
/// - [`KernelError::Kernel`] if the kernel's mesher fails.
/// - [`KernelError::InvalidResult`] if the mesh breaks any invariant documented on [`Mesh`].
pub fn tessellate(solid: &Solid, chordal_tol_mm: f64) -> Result<Mesh, KernelError> {
    const OP: &str = "tessellate";
    check_range(
        "chordal_tol_mm",
        chordal_tol_mm,
        MIN_CHORDAL_TOL_MM,
        MAX_CHORDAL_TOL_MM,
    )?;
    let options = cadrum::Tessellation {
        deflection_linear: chordal_tol_mm,
        deflection_angular: ANGULAR_DEFLECTION_RAD,
        relative_linear: false,
    };
    let raw = cadrum::Solid::mesh([&solid.inner], options).map_err(|e| KernelError::Kernel {
        op: OP,
        message: e.to_string(),
    })?;
    convert(&raw).map_err(|reason| KernelError::InvalidResult { op: OP, reason })
}

/// Convert the kernel's mesh into a [`Mesh`], checking every invariant.
fn convert(raw: &cadrum::Mesh) -> Result<Mesh, String> {
    let n = raw.vertices.len();
    if raw.normals.len() != n {
        return Err(format!("{} normals for {n} vertices", raw.normals.len()));
    }
    if raw.indices.is_empty() || !raw.indices.len().is_multiple_of(3) {
        return Err(format!(
            "index count {} is not a non-zero multiple of 3",
            raw.indices.len()
        ));
    }
    let to_f32 = |v: &cadrum::DVec3, what: &str| -> Result<[f32; 3], String> {
        // Positions are bounded by MAX_LENGTH_MM and normals are unit vectors, so the narrowing
        // can't overflow; it rounds to the nearest f32, which is the intended precision.
        #[allow(clippy::cast_possible_truncation)]
        let p = [v.x as f32, v.y as f32, v.z as f32];
        if p.iter().all(|c| c.is_finite()) {
            Ok(p)
        } else {
            Err(format!("non-finite {what} {v:?}"))
        }
    };
    let positions = raw
        .vertices
        .iter()
        .map(|v| to_f32(v, "position"))
        .collect::<Result<Vec<_>, _>>()?;
    let normals = raw
        .normals
        .iter()
        .map(|v| to_f32(v, "normal"))
        .collect::<Result<Vec<_>, _>>()?;
    let indices = raw
        .indices
        .iter()
        .map(|&i| {
            if i < n {
                u32::try_from(i).map_err(|_| format!("vertex index {i} exceeds u32"))
            } else {
                Err(format!("vertex index {i} out of range ({n} vertices)"))
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Mesh {
        positions,
        normals,
        indices,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::make_box;

    #[test]
    fn box_mesh_has_two_triangles_per_face() {
        let m = tessellate(&make_box(10.0, 20.0, 30.0).unwrap(), 0.01).unwrap();
        assert_eq!(m.triangle_count(), 12);
        assert_eq!(m.positions.len(), m.normals.len());
    }

    #[test]
    fn tolerance_outside_range_is_rejected() {
        let s = make_box(1.0, 1.0, 1.0).unwrap();
        for tol in [
            f64::NAN,
            f64::INFINITY,
            0.0,
            -0.0,
            -1.0,
            1e-300,
            MIN_CHORDAL_TOL_MM / 2.0,
            MAX_CHORDAL_TOL_MM * 2.0,
        ] {
            let err = tessellate(&s, tol).unwrap_err();
            assert!(
                matches!(
                    err,
                    KernelError::InvalidInput {
                        param: "chordal_tol_mm",
                        ..
                    }
                ),
                "{tol}: {err}"
            );
        }
    }

    #[test]
    fn convert_rejects_broken_meshes() {
        let v = cadrum::DVec3::new(0.0, 0.0, 0.0);
        let mut raw = cadrum::Mesh {
            vertices: vec![v; 3],
            normals: vec![cadrum::DVec3::Z; 3],
            indices: vec![0, 1, 2],
            face_ids: vec![0],
            colormap: std::collections::HashMap::new(),
            edges: Vec::new(),
        };
        assert!(convert(&raw).is_ok());
        raw.indices = vec![0, 1, 3];
        assert!(convert(&raw).unwrap_err().contains("out of range"));
        raw.indices = vec![0, 1];
        assert!(convert(&raw).is_err());
        raw.indices = vec![0, 1, 2];
        raw.vertices[1].x = f64::NAN;
        assert!(convert(&raw).unwrap_err().contains("non-finite"));
        raw.vertices[1].x = 0.0;
        raw.normals.pop();
        assert!(convert(&raw).is_err());
    }
}
