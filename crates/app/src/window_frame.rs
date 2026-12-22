//! Remembering the main window's frame (ADR 0009, task 2.34): saving it when the window moves or
//! is resized, and restoring it at launch on a display that still exists.
//!
//! **Per-display coordinates.** GPUI on macOS reports a window's bounds and a display's visible
//! bounds relative to that display's own origin, and `open_window` places a window on the primary
//! display unless it is given a `display_id`. So a frame is saved together with the display's
//! UUID and restored against that display only: the display is found by UUID and passed as the
//! window's `display_id`, and the frame is validated and clamped to its visible area. If the
//! display is gone (or none was saved, as in an older file) the primary display is used.
//!
//! [`restore`] and [`choose_display`] are pure, in points. The user may have unplugged a display
//! or changed resolution since the frame was saved, so a saved frame is only used if enough of it
//! is still on the display; it is then moved and shrunk to lie inside it. Otherwise the caller
//! falls back to a centred default.

use std::time::Duration;

use cad_ui::tokens;
use gpui::{App, Bounds, DisplayId, Pixels, Window, WindowBounds, point, px, size};

use crate::settings::WindowFrame;

/// A rectangle in points, origin at the top left (GPUI's screen coordinates).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    fn right(self) -> f32 {
        self.x + self.w
    }

    fn bottom(self) -> f32 {
        self.y + self.h
    }

    /// The size of the overlap with `other` (zero where they only touch or miss).
    fn overlap(self, other: Self) -> (f32, f32) {
        (
            (self.right().min(other.right()) - self.x.max(other.x)).max(0.0),
            (self.bottom().min(other.bottom()) - self.y.max(other.y)).max(0.0),
        )
    }
}

/// How much of a saved frame must still be on a screen (width and height, in points) for it to
/// count as reachable: enough to see the title bar and grab it.
pub const MIN_VISIBLE: (f32, f32) = (120.0, 60.0);

/// The frame to open the window at, or `None` when the saved one is no longer reachable (then
/// the caller centres a default). `screen` is the display's visible area (without the menu bar
/// and Dock) in the same per-display coordinates as `saved`. The result is at least `min` in size
/// where the display allows, never larger than the display, and entirely on it. A screen that is
/// empty or not finite gives `None`.
#[must_use]
#[allow(clippy::many_single_char_names)]
pub fn restore(saved: Rect, screen: Rect, min: (f32, f32)) -> Option<Rect> {
    let finite = |r: Rect| [r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite());
    if !finite(saved) || !finite(screen) || screen.w <= 0.0 || screen.h <= 0.0 {
        return None;
    }
    let (ow, oh) = saved.overlap(screen);
    if ow < MIN_VISIBLE.0.min(saved.w) || oh < MIN_VISIBLE.1.min(saved.h) {
        return None;
    }
    // Fit the size to the display (but not below the window's minimum when it has room).
    let w = saved.w.max(min.0).min(screen.w);
    let h = saved.h.max(min.1).min(screen.h);
    let x = saved.x.clamp(screen.x, (screen.right() - w).max(screen.x));
    let y = saved.y.clamp(screen.y, (screen.bottom() - h).max(screen.y));
    Some(Rect { x, y, w, h })
}

/// How long the window must keep still before its frame is remembered, so a step of a zoom or
/// full-screen animation is never taken for a frame the user chose.
pub const SETTLE: Duration = Duration::from_millis(300);

/// Which display a saved frame belongs on: the one whose UUID is `wanted`, else `primary`.
/// `uuids` has one entry per display (`None` where the platform can't say). `None` for no displays.
#[must_use]
pub fn choose_display(
    wanted: Option<&str>,
    uuids: &[Option<String>],
    primary: usize,
) -> Option<usize> {
    wanted
        .and_then(|w| uuids.iter().position(|u| u.as_deref() == Some(w)))
        .or_else(|| (primary < uuids.len()).then_some(primary))
        .or_else(|| (!uuids.is_empty()).then_some(0))
}

fn rect_of(b: Bounds<Pixels>) -> Rect {
    Rect {
        x: f32::from(b.origin.x),
        y: f32::from(b.origin.y),
        w: f32::from(b.size.width),
        h: f32::from(b.size.height),
    }
}

#[allow(clippy::cast_possible_truncation)]
fn rect_of_frame(f: &WindowFrame) -> Rect {
    Rect {
        x: f.x() as f32,
        y: f.y() as f32,
        w: f.width() as f32,
        h: f.height() as f32,
    }
}

/// Where to open the main window: the display to put it on and the bounds on it, from the saved
/// frame; `None` when there is none or it is no longer reachable (the caller centres a default).
#[must_use]
pub fn saved_placement(
    frame: Option<&WindowFrame>,
    cx: &App,
) -> Option<(DisplayId, Bounds<Pixels>)> {
    let frame = frame?;
    let displays = cx.displays();
    let uuids: Vec<Option<String>> = displays
        .iter()
        .map(|d| d.uuid().ok().map(|u| u.to_string()))
        .collect();
    let primary = cx
        .primary_display()
        .and_then(|p| displays.iter().position(|d| d.id() == p.id()))
        .unwrap_or(0);
    let display = displays.get(choose_display(frame.display(), &uuids, primary)?)?;
    let r = restore(
        rect_of_frame(frame),
        rect_of(display.visible_bounds()),
        tokens::WINDOW_MIN,
    )?;
    Some((
        display.id(),
        Bounds::new(point(px(r.x), px(r.y)), size(px(r.w), px(r.h))),
    ))
}

/// The frame to remember for `window`: its current bounds and display. A zoomed window saves
/// nothing (the last ordinary frame stays, which is what un-zooming gives); a full-screen window
/// saves the frame it will return to.
#[must_use]
pub fn frame_to_save(window: &Window, cx: &App) -> Option<WindowFrame> {
    if window.is_maximized() || crate::native::is_zoomed(window) {
        return None;
    }
    let b = match window.window_bounds() {
        WindowBounds::Windowed(b) | WindowBounds::Fullscreen(b) => b,
        WindowBounds::Maximized(_) => return None,
    };
    let r = rect_of(b);
    let display = window
        .display(cx)
        .and_then(|d| d.uuid().ok())
        .map(|u| u.to_string());
    Some(
        WindowFrame::new(
            f64::from(r.x),
            f64::from(r.y),
            f64::from(r.w),
            f64::from(r.h),
        )?
        .on_display(display),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: (f32, f32) = (960.0, 600.0);
    /// A display's visible area in its own coordinates: the origin is the display's, so the
    /// menu bar shows as a y offset and an external display looks the same as the built-in one.
    const BUILT_IN: Rect = Rect {
        x: 0.0,
        y: 33.0,
        w: 1728.0,
        h: 1084.0,
    };
    const EXTERNAL: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 2560.0,
        h: 1415.0,
    };

    fn at(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    #[track_caller]
    fn close(got: (f32, f32), want: (f32, f32), what: &str) {
        assert!(
            (got.0 - want.0).abs() < 1e-3 && (got.1 - want.1).abs() < 1e-3,
            "{what}: {got:?}, want {want:?}"
        );
    }

    #[track_caller]
    fn same(got: Option<Rect>, want: Rect) {
        let got = got.expect("a frame");
        close((got.x, got.y), (want.x, want.y), "origin");
        close((got.w, got.h), (want.w, want.h), "size");
    }

    #[test]
    fn a_frame_on_its_display_is_kept_exactly() {
        let f = at(100.0, 80.0, 1200.0, 800.0);
        same(restore(f, BUILT_IN, MIN), f);
        // The same numbers mean the same place on any display: the origin is per display.
        same(
            restore(at(1500.0, 200.0, 1000.0, 700.0), EXTERNAL, MIN),
            at(1500.0, 200.0, 1000.0, 700.0),
        );
    }

    #[test]
    fn a_frame_from_a_bigger_display_is_pulled_onto_a_smaller_one() {
        // Saved on the 2560 pt external display at x 1500; the built-in one is 1728 wide.
        let r = restore(at(1500.0, 200.0, 1000.0, 700.0), BUILT_IN, MIN).unwrap();
        assert!((r.x - (BUILT_IN.right() - 1000.0)).abs() < 1e-3, "{r:?}");
        close((r.w, r.h), (1000.0, 700.0), "size");
        // Entirely beyond the display's width: unreachable.
        assert_eq!(
            restore(at(1800.0, 200.0, 1000.0, 700.0), BUILT_IN, MIN),
            None
        );
    }

    #[test]
    fn a_sliver_is_not_reachable_but_a_title_bars_worth_is() {
        assert_eq!(
            restore(at(1700.0, 100.0, 1200.0, 800.0), BUILT_IN, MIN),
            None,
            "28 pt visible"
        );
        assert!(restore(at(1600.0, 100.0, 1200.0, 800.0), BUILT_IN, MIN).is_some());
        assert_eq!(restore(at(0.0, 5000.0, 1200.0, 800.0), BUILT_IN, MIN), None);
        assert_eq!(
            restore(at(-5000.0, 0.0, 1200.0, 800.0), BUILT_IN, MIN),
            None
        );
    }

    #[test]
    fn a_partly_off_screen_frame_is_pulled_back_on() {
        let r = restore(at(1500.0, 900.0, 1200.0, 800.0), BUILT_IN, MIN).unwrap();
        assert!((r.x - (BUILT_IN.right() - 1200.0)).abs() < 1e-3);
        assert!((r.y - (BUILT_IN.bottom() - 800.0)).abs() < 1e-3);
        let r = restore(at(-300.0, -20.0, 1200.0, 800.0), BUILT_IN, MIN).unwrap();
        close((r.x, r.y), (BUILT_IN.x, BUILT_IN.y), "below the menu bar");
    }

    #[test]
    fn size_is_fitted_to_the_display() {
        let r = restore(at(0.0, 0.0, 5000.0, 3000.0), BUILT_IN, MIN).unwrap();
        close((r.w, r.h), (BUILT_IN.w, BUILT_IN.h), "size");
        close((r.x, r.y), (BUILT_IN.x, BUILT_IN.y), "origin");
        let r = restore(at(200.0, 200.0, 300.0, 200.0), BUILT_IN, MIN).unwrap();
        close((r.w, r.h), MIN, "size");
        let small = at(0.0, 0.0, 800.0, 500.0);
        let r = restore(at(10.0, 10.0, 1200.0, 800.0), small, MIN).unwrap();
        close(
            (r.w, r.h),
            (800.0, 500.0),
            "the display is smaller than the minimum",
        );
    }

    #[test]
    fn bad_numbers_and_empty_screens_never_give_a_frame() {
        for v in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            for f in [
                at(v, 0.0, 1200.0, 800.0),
                at(0.0, v, 1200.0, 800.0),
                at(0.0, 0.0, v, 800.0),
                at(0.0, 0.0, 1200.0, v),
            ] {
                assert_eq!(restore(f, BUILT_IN, MIN), None, "{f:?}");
            }
            assert_eq!(
                restore(at(0.0, 0.0, 1200.0, 800.0), at(0.0, 0.0, v, 900.0), MIN),
                None
            );
            assert_eq!(
                restore(at(0.0, 0.0, 1200.0, 800.0), at(v, 0.0, 900.0, 900.0), MIN),
                None
            );
        }
        for empty in [
            at(0.0, 0.0, 0.0, 900.0),
            at(0.0, 0.0, 900.0, 0.0),
            at(0.0, 0.0, -5.0, 900.0),
        ] {
            assert_eq!(
                restore(at(0.0, 0.0, 1200.0, 800.0), empty, MIN),
                None,
                "{empty:?}"
            );
        }
    }

    fn ids(list: &[Option<&str>]) -> Vec<Option<String>> {
        list.iter().map(|u| u.map(str::to_owned)).collect()
    }

    #[test]
    fn the_saved_display_is_found_by_uuid_else_the_primary() {
        let d = ids(&[Some("A"), Some("B"), None]);
        assert_eq!(choose_display(Some("B"), &d, 0), Some(1));
        assert_eq!(
            choose_display(Some("A"), &d, 1),
            Some(0),
            "saved display wins over primary"
        );
        assert_eq!(
            choose_display(Some("GONE"), &d, 1),
            Some(1),
            "unplugged: primary"
        );
        assert_eq!(choose_display(None, &d, 1), Some(1), "an old file: primary");
        assert_eq!(choose_display(None, &d, 9), Some(0), "bad primary index");
        assert_eq!(choose_display(Some("A"), &[], 0), None, "no displays");
    }
}
