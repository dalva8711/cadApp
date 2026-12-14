//! Orbit camera: Z-up, right-handed, looking at a target from a distance.
//!
//! `yaw` rotates about the world Z axis (0 looks from the front, i.e. from -Y toward +Y) and
//! `pitch` is the elevation above the XY plane. All inputs are sanitised: NaN and infinities are
//! ignored and the angles and distance are clamped, so no input can poison the matrices.

// Vector math reads best with the usual one-letter names (a, b, c, r, u, f, t).
#![allow(clippy::many_single_char_names)]

use crate::math::{self, Mat4, Vec3};

/// Pitch is kept this far from straight up or down so the view basis never degenerates.
const PITCH_LIMIT: f32 = std::f32::consts::FRAC_PI_2 - 0.01;
/// Closest the eye may get to the target, in millimeters.
const MIN_DISTANCE: f32 = 0.05;
/// Farthest the eye may get from the target, in millimeters.
const MAX_DISTANCE: f32 = 1.0e6;

/// A ray in world space. `direction` is a unit vector.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ray {
    /// Ray start (the eye position for a perspective camera).
    pub origin: Vec3,
    /// Unit direction.
    pub direction: Vec3,
}

/// Perspective orbit camera.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// The point the camera orbits and looks at, in millimeters.
    pub target: Vec3,
    /// Eye-to-target distance, in millimeters.
    pub distance: f32,
    /// Rotation about world Z, in radians.
    pub yaw: f32,
    /// Elevation above the XY plane, in radians.
    pub pitch: f32,
    /// Vertical field of view, in radians.
    pub fov_y: f32,
    /// Radius of the scene's bounding sphere; sizes the near and far planes.
    pub scene_radius: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            target: [0.0; 3],
            distance: 100.0,
            yaw: -0.6,
            pitch: 0.45,
            fov_y: 35.0_f32.to_radians(),
            scene_radius: 30.0,
        }
    }
}

impl Camera {
    /// Returns a copy that is safe to render: non-finite fields fall back to the defaults, and
    /// angles, distance, field of view and scene radius are clamped to their valid ranges. Used
    /// whenever a whole camera is replaced from outside, so no input can poison the matrices.
    #[must_use]
    pub fn sanitized(self) -> Self {
        let d = Self::default();
        let fin = |v: f32, fallback: f32| if v.is_finite() { v } else { fallback };
        let target = if self.target.iter().all(|c| c.is_finite()) {
            self.target
        } else {
            d.target
        };
        Self {
            target,
            distance: fin(self.distance, d.distance).clamp(MIN_DISTANCE, MAX_DISTANCE),
            yaw: fin(self.yaw, d.yaw).rem_euclid(std::f32::consts::TAU),
            pitch: fin(self.pitch, d.pitch).clamp(-PITCH_LIMIT, PITCH_LIMIT),
            fov_y: fin(self.fov_y, d.fov_y).clamp(1.0_f32.to_radians(), 170.0_f32.to_radians()),
            scene_radius: fin(self.scene_radius, d.scene_radius).clamp(1.0e-3, MAX_DISTANCE),
        }
    }

    /// Position of the eye in world space.
    #[must_use]
    pub fn eye(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        math::add(
            self.target,
            math::scale([sy * cp, -cy * cp, sp], self.distance),
        )
    }

    /// Unit vector from the eye toward the target.
    #[must_use]
    pub fn forward(&self) -> Vec3 {
        math::normalize(math::sub(self.target, self.eye()))
    }

    /// Orthonormal camera basis `(right, up, forward)`.
    #[must_use]
    pub fn basis(&self) -> (Vec3, Vec3, Vec3) {
        let f = self.forward();
        let r = math::normalize(math::cross(f, [0.0, 0.0, 1.0]));
        let u = math::cross(r, f);
        (r, u, f)
    }

    /// World-to-view matrix.
    #[must_use]
    pub fn view(&self) -> Mat4 {
        math::look_at(self.eye(), self.target, [0.0, 0.0, 1.0])
    }

    /// Near and far clip distances, derived from the distance and the scene size.
    #[must_use]
    pub fn clip_planes(&self) -> (f32, f32) {
        let near = (self.distance - self.scene_radius * 1.5).max(self.distance * 0.02);
        let far = self.distance + self.scene_radius * 3.0 + 1.0;
        (near.max(1.0e-3), far)
    }

    /// Projection matrix for the given viewport aspect ratio (width / height).
    #[must_use]
    pub fn projection(&self, aspect: f32) -> Mat4 {
        let (near, far) = self.clip_planes();
        math::perspective(self.fov_y, sanitize_aspect(aspect), near, far)
    }

    /// Combined world-to-clip matrix.
    #[must_use]
    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        math::mul(&self.projection(aspect), &self.view())
    }

    /// Orbit by `dyaw` and `dpitch` radians. Non-finite deltas are ignored.
    pub fn orbit(&mut self, dyaw: f32, dpitch: f32) {
        if dyaw.is_finite() {
            self.yaw = (self.yaw + dyaw).rem_euclid(std::f32::consts::TAU);
        }
        if dpitch.is_finite() {
            self.pitch = (self.pitch + dpitch).clamp(-PITCH_LIMIT, PITCH_LIMIT);
        }
    }

    /// Dolly by a multiplicative `factor` (below 1 moves closer). Non-finite or non-positive
    /// factors are ignored.
    pub fn zoom(&mut self, factor: f32) {
        if factor.is_finite() && factor > 0.0 {
            self.distance = (self.distance * factor).clamp(MIN_DISTANCE, MAX_DISTANCE);
        }
    }

    /// Pan the target in the view plane. `dx` and `dy` are fractions of the view height (one
    /// unit moves the scene by one viewport height at the target's depth), `dx` to the right and
    /// `dy` up.
    pub fn pan(&mut self, dx: f32, dy: f32) {
        if !(dx.is_finite() && dy.is_finite()) {
            return;
        }
        let (r, u, _) = self.basis();
        let height = 2.0 * self.distance * (self.fov_y * 0.5).tan();
        let shift = math::add(math::scale(r, -dx * height), math::scale(u, -dy * height));
        self.target = math::add(self.target, shift);
    }

    /// Aim at a bounding sphere and back off until the whole sphere fits in the view for any
    /// aspect ratio at least `min_aspect` wide-to-tall (use `aspect.min(1.0)` to fit portrait
    /// viewports too). A non-finite or non-positive radius is ignored.
    pub fn frame_sphere(&mut self, center: Vec3, radius: f32, aspect: f32) {
        if !(radius.is_finite() && radius > 0.0 && center.iter().all(|c| c.is_finite())) {
            return;
        }
        let aspect = sanitize_aspect(aspect);
        let half_fov_y = self.fov_y * 0.5;
        let half_fov_x = (half_fov_y.tan() * aspect).atan();
        let half = half_fov_y.min(half_fov_x);
        self.target = center;
        self.scene_radius = radius;
        self.distance = (radius / half.sin() * 1.08).clamp(MIN_DISTANCE, MAX_DISTANCE);
    }

    /// World-space picking ray through the pixel `(x, y)` of a `width` x `height` viewport
    /// (origin top-left, y down). Returns `None` for an empty viewport or non-finite input.
    #[must_use]
    pub fn pixel_ray(&self, x: f32, y: f32, width: u32, height: u32) -> Option<Ray> {
        if width == 0 || height == 0 || !x.is_finite() || !y.is_finite() {
            return None;
        }
        #[allow(clippy::cast_precision_loss)]
        let (w, h) = (width as f32, height as f32);
        let ndc_x = 2.0 * x / w - 1.0;
        let ndc_y = 1.0 - 2.0 * y / h;
        let (r, u, f) = self.basis();
        let t = (self.fov_y * 0.5).tan();
        let dir = math::add(
            f,
            math::add(
                math::scale(r, ndc_x * t * (w / h)),
                math::scale(u, ndc_y * t),
            ),
        );
        Some(Ray {
            origin: self.eye(),
            direction: math::normalize(dir),
        })
    }
}

fn sanitize_aspect(aspect: f32) -> f32 {
    if aspect.is_finite() && aspect > 1.0e-3 {
        aspect
    } else {
        1.0
    }
}

/// Distance along `ray` to the triangle `(a, b, c)` (Moller-Trumbore, both faces), if hit.
#[must_use]
pub fn ray_triangle(ray: &Ray, a: Vec3, b: Vec3, c: Vec3) -> Option<f32> {
    let e1 = math::sub(b, a);
    let e2 = math::sub(c, a);
    let p = math::cross(ray.direction, e2);
    let det = math::dot(e1, p);
    if det.abs() < 1.0e-12 {
        return None;
    }
    let inv = 1.0 / det;
    let t_vec = math::sub(ray.origin, a);
    let u = math::dot(t_vec, p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = math::cross(t_vec, e1);
    let v = math::dot(ray.direction, q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = math::dot(e2, q) * inv;
    (t > 0.0).then_some(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1.0e-4;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < EPS * (1.0 + a.abs().max(b.abs()))
    }

    fn cam() -> Camera {
        Camera {
            target: [5.0, -3.0, 2.0],
            distance: 80.0,
            yaw: 0.7,
            pitch: 0.4,
            ..Camera::default()
        }
    }

    #[test]
    fn eye_is_at_distance_from_target() {
        let c = cam();
        assert!(close(
            math::length(math::sub(c.eye(), c.target)),
            c.distance
        ));
    }

    #[test]
    fn zero_yaw_zero_pitch_looks_from_front() {
        let c = Camera {
            target: [0.0; 3],
            distance: 10.0,
            yaw: 0.0,
            pitch: 0.0,
            ..Camera::default()
        };
        let e = c.eye();
        assert!(close(e[0], 0.0) && close(e[1], -10.0) && close(e[2], 0.0));
    }

    #[test]
    fn view_puts_target_on_negative_z_axis() {
        let c = cam();
        let p = math::transform_point4(&c.view(), c.target);
        assert!(close(p[0], 0.0) && close(p[1], 0.0) && close(p[2], -c.distance));
    }

    #[test]
    fn target_projects_to_ndc_center_with_valid_depth() {
        let c = cam();
        let p = math::transform_point4(&c.view_proj(1.6), c.target);
        let (x, y, z) = (p[0] / p[3], p[1] / p[3], p[2] / p[3]);
        assert!(close(x, 0.0) && close(y, 0.0), "ndc = ({x}, {y})");
        assert!((0.0..1.0).contains(&z), "depth {z}");
    }

    #[test]
    fn right_and_up_orient_the_screen() {
        let c = Camera {
            yaw: 0.0,
            pitch: 0.0,
            target: [0.0; 3],
            distance: 50.0,
            ..Camera::default()
        };
        let vp = c.view_proj(1.0);
        let px = math::transform_point4(&vp, [5.0, 0.0, 0.0]);
        let pz = math::transform_point4(&vp, [0.0, 0.0, 5.0]);
        assert!(px[0] / px[3] > 0.0, "+X must be right of center");
        assert!(pz[1] / pz[3] > 0.0, "+Z must be above center");
    }

    #[test]
    fn sanitized_repairs_poisoned_camera() {
        let bad = Camera {
            target: [f32::NAN, 0.0, 0.0],
            distance: f32::INFINITY,
            yaw: f32::NAN,
            pitch: 10.0,
            fov_y: -1.0,
            scene_radius: f32::NEG_INFINITY,
        };
        let c = bad.sanitized();
        let d = Camera::default();
        assert_eq!(c.target, d.target);
        assert!((c.distance - d.distance).abs() < 1e-6);
        assert!((c.yaw - d.yaw.rem_euclid(std::f32::consts::TAU)).abs() < 1e-6);
        assert!(c.pitch <= PITCH_LIMIT);
        assert!(c.fov_y > 0.0);
        assert!(c.scene_radius > 0.0);
        let m = c.view_proj(1.5);
        assert!(m.iter().flatten().all(|v| v.is_finite()));
    }

    #[test]
    fn orbit_clamps_pitch_and_wraps_yaw() {
        let mut c = cam();
        c.orbit(0.0, 100.0);
        assert!(c.pitch < std::f32::consts::FRAC_PI_2);
        c.orbit(0.0, -200.0);
        assert!(c.pitch > -std::f32::consts::FRAC_PI_2);
        c.orbit(50.0, 0.0);
        assert!((0.0..std::f32::consts::TAU).contains(&c.yaw));
    }

    #[test]
    fn non_finite_input_is_ignored() {
        let mut c = cam();
        let before = c;
        c.orbit(f32::NAN, f32::INFINITY);
        c.zoom(f32::NAN);
        c.zoom(-1.0);
        c.zoom(0.0);
        c.pan(f32::NAN, 0.0);
        c.frame_sphere([0.0; 3], f32::NAN, 1.0);
        c.frame_sphere([f32::NAN; 3], 5.0, 1.0);
        assert_eq!(c, before);
        assert!(c.pixel_ray(f32::NAN, 0.0, 10, 10).is_none());
        assert!(c.pixel_ray(1.0, 1.0, 0, 10).is_none());
    }

    #[test]
    fn zoom_scales_and_clamps_distance() {
        let mut c = cam();
        c.zoom(0.5);
        assert!(close(c.distance, 40.0));
        c.zoom(1.0e-12);
        assert!(c.distance >= MIN_DISTANCE);
        c.zoom(1.0e30);
        assert!(c.distance <= MAX_DISTANCE);
    }

    #[test]
    fn pan_moves_target_in_the_view_plane() {
        let mut c = cam();
        let (_, _, f) = c.basis();
        let before = c.target;
        c.pan(0.1, -0.05);
        let moved = math::sub(c.target, before);
        assert!(math::dot(moved, f).abs() < 1.0e-3, "pan must not dolly");
        assert!(math::length(moved) > 1.0);
        // Dragging right drags the scene right, so the target moves left of the view.
        let (r, ..) = c.basis();
        assert!(math::dot(moved, r) < 0.0);
    }

    #[test]
    fn frame_sphere_fits_the_sphere_in_the_view() {
        for aspect in [0.5_f32, 1.0, 1.6, 2.4] {
            let mut c = Camera::default();
            let (center, radius) = ([10.0, 20.0, 30.0], 27.0);
            c.frame_sphere(center, radius, aspect);
            let (r, u, _) = c.basis();
            // The sphere's silhouette points along the view axes must be inside clip space.
            let vp = c.view_proj(aspect);
            for dir in [r, math::scale(r, -1.0), u, math::scale(u, -1.0)] {
                let p = math::transform_point4(&vp, math::add(center, math::scale(dir, radius)));
                assert!(
                    (p[0] / p[3]).abs() <= 1.001 && (p[1] / p[3]).abs() <= 1.001,
                    "aspect {aspect}: ({}, {})",
                    p[0] / p[3],
                    p[1] / p[3]
                );
            }
        }
    }

    #[test]
    fn center_pixel_ray_points_at_the_target() {
        let c = cam();
        let ray = c.pixel_ray(400.0, 300.0, 800, 600).expect("ray");
        assert!(math::length(math::sub(ray.origin, c.eye())) < EPS);
        let f = c.forward();
        for i in 0..3 {
            assert!(close(ray.direction[i], f[i]));
        }
    }

    #[test]
    fn pixel_ray_agrees_with_projection() {
        // Project a world point to a pixel, cast a ray through that pixel: it must pass through
        // the point. This ties the picking math to the rendering math.
        let c = cam();
        let (w, h) = (1200_u32, 800_u32);
        let world = [12.0, 3.0, 9.0];
        let p = math::transform_point4(
            &c.view_proj(
                f32::from(u16::try_from(w).unwrap_or(1)) / f32::from(u16::try_from(h).unwrap_or(1)),
            ),
            world,
        );
        let (nx, ny) = (p[0] / p[3], p[1] / p[3]);
        let px = f32::midpoint(nx, 1.0) * 1200.0;
        let py = f32::midpoint(-ny, 1.0) * 800.0;
        let ray = c.pixel_ray(px, py, w, h).expect("ray");
        let to_point = math::sub(world, ray.origin);
        let along = math::dot(to_point, ray.direction);
        let closest = math::add(ray.origin, math::scale(ray.direction, along));
        assert!(math::length(math::sub(closest, world)) < 0.01);
    }

    #[test]
    fn ray_triangle_hits_and_misses() {
        let tri = ([0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0]);
        let down = Ray {
            origin: [2.0, 2.0, 5.0],
            direction: [0.0, 0.0, -1.0],
        };
        let t = ray_triangle(&down, tri.0, tri.1, tri.2).expect("hit");
        assert!(close(t, 5.0));
        let miss = Ray {
            origin: [9.0, 9.0, 5.0],
            direction: [0.0, 0.0, -1.0],
        };
        assert!(ray_triangle(&miss, tri.0, tri.1, tri.2).is_none());
        let behind = Ray {
            origin: [2.0, 2.0, -5.0],
            direction: [0.0, 0.0, -1.0],
        };
        assert!(ray_triangle(&behind, tri.0, tri.1, tri.2).is_none());
        let parallel = Ray {
            origin: [2.0, 2.0, 5.0],
            direction: [1.0, 0.0, 0.0],
        };
        assert!(ray_triangle(&parallel, tri.0, tri.1, tri.2).is_none());
    }
}
