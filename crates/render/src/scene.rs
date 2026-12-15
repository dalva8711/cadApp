//! Scene data handed to the renderer, and the CPU-side picking that works on it.

use crate::camera::{Ray, ray_triangle};
use crate::error::RenderError;
use crate::math::{self, Vec3};
use cad_kernel::Mesh;

/// The meshes to draw, one per body. Shared with the render thread as an `Arc`.
#[derive(Debug, Clone, Default)]
pub struct SceneMeshes {
    /// One mesh per body.
    pub bodies: Vec<Mesh>,
}

/// Result of a pick: the nearest surface point under a pixel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PickHit {
    /// Index of the body in [`SceneMeshes::bodies`].
    pub body: usize,
    /// Index of the triangle within that body.
    pub triangle: usize,
    /// Distance from the eye along the ray, in millimeters.
    pub distance: f32,
    /// World-space hit point.
    pub point: Vec3,
    /// Unit normal of the hit triangle (geometric, front-facing toward the ray).
    pub normal: Vec3,
}

/// Whether an index count fits the `u32` the draw call takes (review N9).
fn index_count_fits(len: usize) -> bool {
    u32::try_from(len).is_ok()
}

impl SceneMeshes {
    /// A scene with a single body.
    #[must_use]
    pub fn single(mesh: Mesh) -> Self {
        Self { bodies: vec![mesh] }
    }

    /// Check every invariant the renderer relies on, so uploading can never index out of bounds.
    ///
    /// # Errors
    /// [`RenderError::InvalidMesh`] naming the first broken invariant.
    pub fn validate(&self) -> Result<(), RenderError> {
        for (i, m) in self.bodies.iter().enumerate() {
            let bad = |why: &str| Err(RenderError::InvalidMesh(format!("body {i}: {why}")));
            if m.normals.len() != m.positions.len() {
                return bad("normals and positions differ in length");
            }
            if !m.indices.len().is_multiple_of(3) {
                return bad("index count is not a multiple of 3");
            }
            if !index_count_fits(m.indices.len()) {
                return bad("too many indices");
            }
            let n = m.positions.len();
            if m.indices.iter().any(|&ix| ix as usize >= n) {
                return bad("index out of range");
            }
            if m.positions.iter().flatten().any(|c| !c.is_finite())
                || m.normals.iter().flatten().any(|c| !c.is_finite())
            {
                return bad("non-finite vertex data");
            }
        }
        Ok(())
    }

    /// Bounding sphere `(center, radius)` of all vertices, or `None` for an empty scene.
    #[must_use]
    pub fn bounding_sphere(&self) -> Option<(Vec3, f32)> {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for p in self.bodies.iter().flat_map(|m| m.positions.iter()) {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        if !lo.iter().chain(hi.iter()).all(|c| c.is_finite()) {
            return None;
        }
        let center = math::scale(math::add(lo, hi), 0.5);
        let radius = math::length(math::sub(hi, center));
        Some((center, radius.max(1.0e-3)))
    }

    /// Total triangle count.
    #[must_use]
    pub fn triangle_count(&self) -> usize {
        self.bodies.iter().map(Mesh::triangle_count).sum()
    }

    /// Nearest triangle hit by `ray`, by brute force over all triangles. Fast enough for a click
    /// (a 500k-triangle model takes a few milliseconds); an acceleration structure comes with the
    /// full picking system. Returns `None` when nothing is hit or the scene is invalid.
    #[must_use]
    pub fn pick(&self, ray: &Ray) -> Option<PickHit> {
        let mut best: Option<PickHit> = None;
        for (body, m) in self.bodies.iter().enumerate() {
            for (tri, &ix) in m.indices.as_chunks::<3>().0.iter().enumerate() {
                let (Some(&a), Some(&b), Some(&c)) = (
                    m.positions.get(ix[0] as usize),
                    m.positions.get(ix[1] as usize),
                    m.positions.get(ix[2] as usize),
                ) else {
                    continue;
                };
                if let Some(t) = ray_triangle(ray, a, b, c)
                    && best.is_none_or(|h| t < h.distance)
                {
                    let mut normal = math::normalize(math::cross(math::sub(b, a), math::sub(c, a)));
                    if math::dot(normal, ray.direction) > 0.0 {
                        normal = math::scale(normal, -1.0);
                    }
                    best = Some(PickHit {
                        body,
                        triangle: tri,
                        distance: t,
                        point: math::add(ray.origin, math::scale(ray.direction, t)),
                        normal,
                    });
                }
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A unit quad in the z = 0 plane, two triangles, normal +Z.
    fn quad() -> Mesh {
        Mesh {
            positions: vec![
                [0.0, 0.0, 0.0],
                [10.0, 0.0, 0.0],
                [10.0, 10.0, 0.0],
                [0.0, 10.0, 0.0],
            ],
            normals: vec![[0.0, 0.0, 1.0]; 4],
            indices: vec![0, 1, 2, 0, 2, 3],
        }
    }

    #[test]
    fn validate_rejects_bad_meshes() {
        assert!(SceneMeshes::single(quad()).validate().is_ok());
        let mut m = quad();
        m.indices[0] = 99;
        assert!(SceneMeshes::single(m).validate().is_err());
        let mut m = quad();
        m.normals.pop();
        assert!(SceneMeshes::single(m).validate().is_err());
        let mut m = quad();
        m.indices.pop();
        assert!(SceneMeshes::single(m).validate().is_err());
        let mut m = quad();
        m.positions[0][0] = f32::NAN;
        assert!(SceneMeshes::single(m).validate().is_err());
    }

    #[test]
    fn index_count_above_u32_max_is_rejected() {
        assert!(index_count_fits(u32::MAX as usize));
        #[cfg(target_pointer_width = "64")]
        assert!(!index_count_fits(u32::MAX as usize + 1));
    }

    #[test]
    fn bounding_sphere_encloses_the_vertices() {
        let (c, r) = SceneMeshes::single(quad())
            .bounding_sphere()
            .expect("sphere");
        assert!(math::length(math::sub(c, [5.0, 5.0, 0.0])) < 1.0e-5);
        assert!((r - 50.0_f32.sqrt()).abs() < 1.0e-4);
        assert!(SceneMeshes::default().bounding_sphere().is_none());
    }

    #[test]
    fn pick_returns_nearest_hit_with_facing_normal() {
        let ray = Ray {
            origin: [3.0, 2.0, 20.0],
            direction: [0.0, 0.0, -1.0],
        };
        let hit = SceneMeshes::single(quad()).pick(&ray).expect("hit");
        assert!((hit.distance - 20.0).abs() < 1.0e-4);
        assert!((hit.point[0] - 3.0).abs() < 1.0e-4);
        assert!(hit.normal[2] > 0.99);
        // From below, the normal flips toward the viewer.
        let below = Ray {
            origin: [3.0, 2.0, -20.0],
            direction: [0.0, 0.0, 1.0],
        };
        assert!(
            SceneMeshes::single(quad())
                .pick(&below)
                .expect("hit")
                .normal[2]
                < -0.99
        );
        let off = Ray {
            origin: [30.0, 2.0, 20.0],
            direction: [0.0, 0.0, -1.0],
        };
        assert!(SceneMeshes::single(quad()).pick(&off).is_none());
    }
}
