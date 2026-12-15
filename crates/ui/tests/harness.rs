//! Self-tests for the golden and accessibility harness (task 2.15).
//! Regenerate goldens with `UPDATE_GOLDENS=1 cargo test -p cad-ui --test harness`
//! (in CI also set `GOLDEN_RUNNER`).
//! Debug builds only: `cad_ui::debug_states::force` is `cfg(debug_assertions)`, so `cargo test --release` does not compile this target.
#![allow(missing_docs, clippy::expect_used, clippy::unwrap_used)]

mod support;

use gpui::{AppContext as _, TestAppContext};
use support::{
    Scheme,
    a11y::{self, State},
    fixture::{self, Fixture, Tweak},
    golden::{self, GoldenSpec},
    states::{VisualState, force},
};

fn spec() -> GoldenSpec {
    GoldenSpec::new(fixture::SIZE).masked(fixture::VIEWPORT)
}

fn shot(scheme: Scheme, tweak: Tweak) -> golden::Captured {
    golden::capture(
        &spec(),
        scheme,
        golden::default_assets(),
        &|_, _| {},
        &move |s, _w, cx| cx.new(|_| Fixture::new(s, tweak)),
    )
    .expect("capture")
}

#[test]
fn golden_fixture_both_themes() {
    golden::assert_golden("harness", "fixture", &spec(), &|_, _| {}, &|s, _w, cx| {
        cx.new(|_| Fixture::new(s, Tweak::default()))
    });
}

#[test]
fn golden_forced_visual_states() {
    let init = |cx: &mut gpui::App, _s: Scheme| {
        force(cx, "btn-1", VisualState::Hover);
        force(cx, "btn-2", VisualState::Pressed);
        force(cx, "btn-3", VisualState::Focus);
        force(cx, "btn-4", VisualState::Disabled);
    };
    golden::assert_golden("harness", "states", &spec(), &init, &|s, _w, cx| {
        cx.new(|_| Fixture::new(s, Tweak::default()))
    });
}

#[test]
fn forced_states_change_pixels() {
    let rest = shot(Scheme::Light, Tweak::default()).image;
    let forced = golden::capture(
        &spec(),
        Scheme::Light,
        golden::default_assets(),
        &|cx, _| force(cx, "btn-1", VisualState::Hover),
        &|s, _w, cx| cx.new(|_| Fixture::new(s, Tweak::default())),
    )
    .expect("capture")
    .image;
    assert!(!golden::compare(&rest, &forced).passes(0.0));
}

#[test]
fn capture_is_deterministic_and_scaled() {
    let a = shot(Scheme::Dark, Tweak::default()).image;
    let b = shot(Scheme::Dark, Tweak::default()).image;
    assert_eq!(a.dimensions(), (640, 400), "320x200 pt at scale 2.0");
    assert_eq!(a.as_raw(), b.as_raw());
}

#[test]
fn viewport_region_is_masked() {
    let a = shot(Scheme::Light, Tweak::default()).image;
    let b = shot(
        Scheme::Light,
        Tweak {
            viewport_shift: 60,
            ..Tweak::default()
        },
    )
    .image;
    assert_eq!(
        a.as_raw(),
        b.as_raw(),
        "viewport content must not reach the golden"
    );
}

/// Acceptance: an injected colour change on a 1 pt line fails the comparison.
#[test]
fn injected_one_point_line_colour_change_fails_golden() {
    for scheme in Scheme::BOTH {
        // A fresh capture is the baseline: this proves the comparison, not the stored files.
        let expected = shot(scheme, Tweak::default()).image;
        let ok = shot(scheme, Tweak::default()).image;
        assert!(golden::compare(&expected, &ok).passes(golden::DEFAULT_MAX_DIFF_FRACTION));
        let bad = shot(
            scheme,
            Tweak {
                border_delta: 16,
                ..Tweak::default()
            },
        )
        .image;
        let cmp = golden::compare(&expected, &bad);
        assert!(
            !cmp.passes(golden::DEFAULT_MAX_DIFF_FRACTION),
            "{scheme:?}: {cmp:?}"
        );
        assert!(cmp.over_tolerance > 0);
    }
}

#[test]
fn compare_semantics() {
    let base = shot(Scheme::Light, Tweak::default()).image;
    // Within the per-channel tolerance: not counted.
    let mut near = base.clone();
    let p = near.get_pixel_mut(5, 5);
    p.0[0] = p.0[0].saturating_add(2);
    assert_eq!(golden::compare(&base, &near).over_tolerance, 0);
    // One device pixel, large change: over tolerance, but inside the default 0.1 % budget.
    let mut one = base.clone();
    one.get_pixel_mut(5, 5).0 = [255, 0, 0, 255];
    let c = golden::compare(&base, &one);
    assert_eq!(c.over_tolerance, 1);
    assert!(c.passes(golden::DEFAULT_MAX_DIFF_FRACTION));
    assert!(!c.passes(0.0), "a zero budget catches a single pixel");
    // Different size always fails.
    let small = image::RgbaImage::new(4, 4);
    assert!(!golden::compare(&base, &small).passes(1.0));
}

#[test]
fn missing_golden_and_missing_icon_fail() {
    if golden::update_mode() {
        return; // update mode writes instead of failing
    }
    let err = golden::check_golden(
        "harness",
        "does-not-exist",
        Scheme::Light,
        &image::RgbaImage::new(2, 2),
        0.001,
    )
    .expect_err("no golden");
    assert!(err.contains("missing golden"), "{err}");
    let c = shot(
        Scheme::Light,
        Tweak {
            missing_icon: true,
            ..Tweak::default()
        },
    );
    assert!(
        c.missing_assets
            .iter()
            .any(|p| p.contains("definitely-not-an-icon")),
        "{:?}",
        c.missing_assets
    );
    let clean = shot(Scheme::Light, Tweak::default()).missing_assets;
    assert_eq!(clean, Vec::<String>::new());
}

fn window(cx: &mut TestAppContext, tweak: Tweak) -> &mut gpui::VisualTestContext {
    // The Root installs the Tab / Shift-Tab bindings, exactly as in the app.
    cx.update(gpui_component::init);
    let (_v, vcx) = cx.add_window_view(|w, cx| {
        let view = cx.new(|_| Fixture::new(Scheme::Light, tweak));
        gpui_component::Root::new(view, w, cx)
    });
    a11y::activate(vcx);
    vcx
}

#[gpui::test]
fn a11y_roles_names_and_states(cx: &mut TestAppContext) {
    let vcx = window(cx, Tweak::default());
    let tree = a11y::tree(vcx);
    assert!(tree.len() > 5);
    a11y::assert_a11y(&tree, "Toolbar", "Tools", &State::default());
    for n in fixture::NAMES {
        a11y::assert_a11y(&tree, "Button", n, &State::default());
    }
    a11y::assert_no_unlabeled(&tree);
}

#[gpui::test]
fn a11y_detects_unlabeled_control(cx: &mut TestAppContext) {
    let vcx = window(
        cx,
        Tweak {
            unlabeled_button: true,
            ..Tweak::default()
        },
    );
    let tree = a11y::tree(vcx);
    let bad = tree.unlabeled();
    assert_eq!(bad.len(), 1, "{bad:?}");
    assert!(bad[0].starts_with("Button"));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        a11y::assert_no_unlabeled(&tree);
    }));
    assert!(r.is_err());
}

#[gpui::test]
fn a11y_tab_order_follows_render_order(cx: &mut TestAppContext) {
    let vcx = window(cx, Tweak::default());
    let order = a11y::tab_order(vcx, 12);
    let want: Vec<String> = fixture::NAMES
        .iter()
        .map(|n| format!("Button:{n}"))
        .collect();
    assert_eq!(order, want);
}

#[test]
fn os_mismatch_policy() {
    // (os_differs, ci, bootstrap) -> downgraded to a warning?
    assert!(
        golden::mismatch_is_warning(true, false, false),
        "local, other OS"
    );
    assert!(
        golden::mismatch_is_warning(true, true, true),
        "CI bootstrap exception"
    );
    assert!(
        !golden::mismatch_is_warning(true, true, false),
        "CI must fail"
    );
    assert!(
        !golden::mismatch_is_warning(false, false, false),
        "same OS must fail"
    );
    assert!(
        !golden::mismatch_is_warning(false, true, true),
        "same OS must fail"
    );
}

#[gpui::test]
fn a11y_focus_state_and_tab_order_limits(cx: &mut TestAppContext) {
    let vcx = window(cx, Tweak::default());
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| a11y::tab_order(vcx, 3)));
    assert!(r.is_err(), "a too-small max must panic, not truncate");
    let tree = a11y::tree(vcx);
    let state = |focused| State {
        focused: Some(focused),
        disabled: Some(false),
        ..State::default()
    };
    // After three Tab presses the third button holds focus.
    a11y::assert_a11y(&tree, "Button", "Extrude", &state(true));
    a11y::assert_a11y(&tree, "Button", "Select", &state(false));
}
