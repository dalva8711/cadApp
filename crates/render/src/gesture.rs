//! Mapping from raw trackpad and mouse deltas to camera commands.
//!
//! Pure functions with no UI dependency, so the shell passes plain numbers and this crate keeps
//! the sanitizing and clamping (non-finite input is ignored, huge input is clamped). The result
//! still goes through [`crate::CameraCommand`], whose handlers sanitize again.
//!
//! Conventions (the same direction as a mouse drag, so every input feels like one camera):
//! - A precise (pixel) scroll is a two-finger trackpad swipe: it orbits as if the surface were
//!   dragged by the fingers. macOS already applies the user's natural-scrolling setting to the
//!   delta, so no extra flip is applied here.
//! - A mouse drag (`Gesture::Drag`) is the same mapping as a precise scroll: orbit, or pan
//!   with shift.
//! - A non-precise (line) scroll is a mouse wheel: it zooms. A positive (content-down) wheel
//!   delta zooms in. With natural scrolling (the macOS default) that is the wheel moving up
//!   or the finger pushing away, as in Apple Maps; macOS has already applied the user's
//!   setting to the delta, so no flip is done here.
//! - Magic Mouse and smooth-scroll mice report precise (`Pixels`) deltas, so they orbit like
//!   a trackpad; only a notched wheel zooms.
//! - Shift with a notched wheel makes macOS report a horizontal delta, so shift-wheel pans
//!   sideways only; use a trackpad or shift-drag for vertical pan.
//! - Shift turns either scroll into a pan.
//! - A pinch zooms; spreading the fingers (positive delta) zooms in.

use crate::CameraCommand;

/// Radians of orbit per pixel of two-finger scroll.
pub const ORBIT_RAD_PER_PX: f32 = 0.008;
/// Zoom exponent per pixel of wheel scroll.
pub const WHEEL_ZOOM_PER_PX: f32 = 0.004;
/// Pixels one wheel "line" is worth.
pub const LINE_PX: f32 = 16.0;
/// Largest scroll delta per event, in pixels, per axis. A bigger value is clamped.
pub const MAX_SCROLL_PX: f32 = 400.0;
/// Largest pinch magnification per event (a fraction, 0.5 is 50 percent). A bigger value is
/// clamped.
pub const MAX_PINCH: f32 = 0.5;
/// A delta smaller than this (pixels or fractions) is treated as no motion.
const EPS: f32 = 1.0e-6;

/// A raw gesture sample.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Gesture {
    /// A left-button mouse drag step, in points moved since the last event.
    Drag {
        /// Horizontal movement, positive to the right.
        dx: f32,
        /// Vertical movement, positive downward.
        dy: f32,
        /// Shift held: pan instead of orbit.
        shift: bool,
    },
    /// A trackpad pinch: magnification as a fraction, positive zooms in.
    Pinch {
        /// The event's magnification.
        delta: f32,
    },
    /// A scroll step.
    Scroll {
        /// Horizontal delta, in pixels when `precise`, otherwise in lines.
        dx: f32,
        /// Vertical delta, in pixels when `precise`, otherwise in lines.
        dy: f32,
        /// True for a continuous device (trackpad), false for wheel notches.
        precise: bool,
        /// Shift held: pan instead.
        shift: bool,
    },
}

/// Map a gesture to a camera command. `view_height_px` is the viewport height in points (pan
/// is expressed in fractions of it). Returns `None` for non-finite, zero or sub-threshold input.
#[must_use]
pub fn camera_command(gesture: Gesture, view_height_px: f32) -> Option<CameraCommand> {
    match gesture {
        Gesture::Pinch { delta } => {
            if !delta.is_finite() || delta.abs() < EPS {
                return None;
            }
            let d = delta.clamp(-MAX_PINCH, MAX_PINCH);
            // Magnification 0.1 makes the scene 10 percent bigger: distance / 1.1.
            Some(CameraCommand::Zoom(1.0 / (1.0 + d)))
        }
        Gesture::Drag { dx, dy, shift } => camera_command(
            Gesture::Scroll {
                dx,
                dy,
                precise: true,
                shift,
            },
            view_height_px,
        ),
        Gesture::Scroll {
            dx,
            dy,
            precise,
            shift,
        } => {
            if !(dx.is_finite() && dy.is_finite()) {
                return None;
            }
            let unit = if precise { 1.0 } else { LINE_PX };
            let dx = (dx * unit).clamp(-MAX_SCROLL_PX, MAX_SCROLL_PX);
            let dy = (dy * unit).clamp(-MAX_SCROLL_PX, MAX_SCROLL_PX);
            if dx.abs() < EPS && dy.abs() < EPS {
                return None;
            }
            if shift {
                let h = if view_height_px.is_finite() {
                    view_height_px.max(1.0)
                } else {
                    1.0
                };
                Some(CameraCommand::Pan {
                    dx: dx / h,
                    dy: -dy / h,
                })
            } else if precise {
                Some(CameraCommand::Orbit {
                    dyaw: -dx * ORBIT_RAD_PER_PX,
                    dpitch: dy * ORBIT_RAD_PER_PX,
                })
            } else if dy.abs() < EPS {
                None // a sideways wheel tick does nothing
            } else {
                Some(CameraCommand::Zoom((-dy * WHEEL_ZOOM_PER_PX).exp()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scroll(dx: f32, dy: f32, precise: bool, shift: bool) -> Option<CameraCommand> {
        camera_command(
            Gesture::Scroll {
                dx,
                dy,
                precise,
                shift,
            },
            500.0,
        )
    }

    #[test]
    fn non_finite_and_zero_are_ignored() {
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(camera_command(Gesture::Pinch { delta: bad }, 500.0), None);
            for (precise, shift) in [(true, false), (false, false), (true, true), (false, true)] {
                assert_eq!(scroll(bad, 1.0, precise, shift), None);
                assert_eq!(scroll(1.0, bad, precise, shift), None);
            }
        }
        assert_eq!(camera_command(Gesture::Pinch { delta: 0.0 }, 500.0), None);
        assert_eq!(scroll(0.0, 0.0, true, false), None);
        assert_eq!(scroll(0.0, 0.0, false, true), None);
    }

    #[test]
    fn huge_deltas_are_clamped() {
        let Some(CameraCommand::Zoom(f)) = camera_command(Gesture::Pinch { delta: 1.0e9 }, 500.0)
        else {
            panic!("expected zoom");
        };
        assert!((f - 1.0 / (1.0 + MAX_PINCH)).abs() < 1e-6);
        let Some(CameraCommand::Zoom(f)) = camera_command(Gesture::Pinch { delta: -1.0e9 }, 500.0)
        else {
            panic!("expected zoom");
        };
        assert!((f - 2.0).abs() < 1e-6, "clamped at -0.5 means factor 2");
        for d in [-1.0, -2.0, -0.5] {
            let Some(CameraCommand::Zoom(f)) = camera_command(Gesture::Pinch { delta: d }, 500.0)
            else {
                panic!("expected zoom");
            };
            assert!((f - 2.0).abs() < 1e-6, "delta {d} must clamp to factor 2");
        }
        let Some(CameraCommand::Orbit { dyaw, dpitch }) = scroll(1.0e9, -1.0e9, true, false) else {
            panic!("expected orbit");
        };
        assert!((dyaw + MAX_SCROLL_PX * ORBIT_RAD_PER_PX).abs() < 1e-5);
        assert!((dpitch + MAX_SCROLL_PX * ORBIT_RAD_PER_PX).abs() < 1e-5);
        let Some(CameraCommand::Zoom(f)) = scroll(0.0, 1.0e30, false, false) else {
            panic!("expected zoom");
        };
        assert!(f.is_finite() && f > 0.0);
    }

    #[test]
    fn drag_matches_a_precise_scroll() {
        for shift in [false, true] {
            assert_eq!(
                camera_command(
                    Gesture::Drag {
                        dx: 7.0,
                        dy: -3.0,
                        shift
                    },
                    400.0
                ),
                scroll_h(7.0, -3.0, true, shift, 400.0)
            );
        }
        assert_eq!(
            camera_command(
                Gesture::Drag {
                    dx: f32::NAN,
                    dy: 1.0,
                    shift: false
                },
                400.0
            ),
            None
        );
        assert_eq!(
            camera_command(
                Gesture::Drag {
                    dx: 0.0,
                    dy: 0.0,
                    shift: true
                },
                400.0
            ),
            None
        );
        let Some(CameraCommand::Orbit { dyaw, dpitch }) = camera_command(
            Gesture::Drag {
                dx: 10.0,
                dy: 5.0,
                shift: false,
            },
            400.0,
        ) else {
            panic!("expected orbit");
        };
        assert!((dyaw + 0.08).abs() < 1e-6 && (dpitch - 0.04).abs() < 1e-6);
        let Some(CameraCommand::Pan { dx, dy }) = camera_command(
            Gesture::Drag {
                dx: 40.0,
                dy: 20.0,
                shift: true,
            },
            400.0,
        ) else {
            panic!("expected pan");
        };
        assert!((dx - 0.1).abs() < 1e-6 && (dy + 0.05).abs() < 1e-6);
    }

    fn scroll_h(dx: f32, dy: f32, precise: bool, shift: bool, h: f32) -> Option<CameraCommand> {
        camera_command(
            Gesture::Scroll {
                dx,
                dy,
                precise,
                shift,
            },
            h,
        )
    }

    #[test]
    fn pinch_out_zooms_in_and_pinch_in_zooms_out() {
        let Some(CameraCommand::Zoom(f)) = camera_command(Gesture::Pinch { delta: 0.1 }, 500.0)
        else {
            panic!("expected zoom");
        };
        assert!(f < 1.0 && (f - 1.0 / 1.1).abs() < 1e-6);
        let Some(CameraCommand::Zoom(f)) = camera_command(Gesture::Pinch { delta: -0.1 }, 500.0)
        else {
            panic!("expected zoom");
        };
        assert!(f > 1.0);
    }

    #[test]
    fn two_finger_scroll_orbits_like_a_drag() {
        // Fingers right: yaw decreases, as a drag right does. Fingers down: pitch increases.
        let Some(CameraCommand::Orbit { dyaw, dpitch }) = scroll(10.0, 5.0, true, false) else {
            panic!("expected orbit");
        };
        assert!(dyaw < 0.0 && dpitch > 0.0);
        assert!((dyaw + 10.0 * ORBIT_RAD_PER_PX).abs() < 1e-6);
    }

    #[test]
    fn wheel_zooms_and_up_is_in() {
        let Some(CameraCommand::Zoom(f)) = scroll(0.0, 1.0, false, false) else {
            panic!("expected zoom");
        };
        assert!(f < 1.0);
        let Some(CameraCommand::Zoom(f)) = scroll(0.0, -1.0, false, false) else {
            panic!("expected zoom");
        };
        assert!(f > 1.0);
        // A sideways wheel tick does nothing.
        assert_eq!(scroll(2.0, 0.0, false, false), None);
    }

    #[test]
    fn shift_pans_for_both_devices() {
        for precise in [true, false] {
            let Some(CameraCommand::Pan { dx, dy }) = scroll(10.0, 10.0, precise, true) else {
                panic!("expected pan");
            };
            assert!(dx > 0.0 && dy < 0.0, "same sign as shift-drag");
        }
        let Some(CameraCommand::Pan { dx, .. }) = scroll(50.0, 0.0, true, true) else {
            panic!("expected pan");
        };
        assert!((dx - 0.1).abs() < 1e-6, "50 px over a 500 px view");
        // A bad view height cannot produce NaN or a division by zero.
        for h in [0.0, -5.0, f32::NAN, f32::INFINITY] {
            let c = camera_command(
                Gesture::Scroll {
                    dx: 10.0,
                    dy: 10.0,
                    precise: true,
                    shift: true,
                },
                h,
            );
            let Some(CameraCommand::Pan { dx, dy }) = c else {
                panic!("expected pan");
            };
            assert!(dx.is_finite() && dy.is_finite());
        }
    }
}
