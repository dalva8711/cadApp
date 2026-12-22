//! Offscreen render tests. They need a GPU adapter and skip (with a message) without one,
//! unless `REQUIRE_GPU=1` (set in CI, ADR 0010), which makes a missing adapter a failure.
#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::cast_precision_loss
)]

use cad_kernel::{Mesh, make_box, tessellate};
use cad_render::{Camera, Image, OffscreenRenderer, RenderError, SceneMeshes, Theme};

const W: u32 = 320;
const H: u32 = 240;

/// `None` (after printing why) when the machine has no usable GPU adapter.
fn renderer() -> Option<OffscreenRenderer> {
    match OffscreenRenderer::new() {
        Ok(r) => Some(r),
        Err(e @ (RenderError::NoAdapter(_) | RenderError::Device(_))) => {
            assert!(
                std::env::var("REQUIRE_GPU").as_deref() != Ok("1"),
                "REQUIRE_GPU=1 and no usable GPU: {e}"
            );
            eprintln!("SKIP offscreen render test: {e}");
            None
        }
        Err(e) => panic!("unexpected renderer error: {e}"),
    }
}

fn box_scene() -> SceneMeshes {
    let solid = make_box(40.0, 30.0, 20.0).expect("box");
    SceneMeshes::single(tessellate(&solid, 0.1).expect("mesh"))
}

fn framed(scene: &SceneMeshes) -> Camera {
    let mut camera = Camera::default();
    let (center, radius) = scene.bounding_sphere().expect("non-empty");
    camera.frame_sphere(center, radius, W as f32 / H as f32);
    camera
}

fn close(a: [u8; 4], b: [u8; 3], tol: u8) -> bool {
    (0..3).all(|i| a[i].abs_diff(b[i]) <= tol)
}

fn render(r: &mut OffscreenRenderer, scene: &SceneMeshes, camera: &Camera, theme: Theme) -> Image {
    r.render(scene, camera, &theme, W, H).expect("render")
}

#[test]
fn center_is_the_box_and_corner_is_the_clear_color() {
    let Some(mut r) = renderer() else { return };
    let scene = box_scene();
    let camera = framed(&scene);
    for theme in [Theme::LIGHT, Theme::DARK] {
        let img = render(&mut r, &scene, &camera, theme);
        let center = img.pixel(W / 2, H / 2).expect("center");
        assert!(
            !close(center, theme.clear, 6),
            "center {center:?} must differ from clear {:?} (dark={})",
            theme.clear,
            theme.dark
        );
        for (x, y) in [(0, 0), (W - 1, 0), (0, H - 1), (W - 1, H - 1)] {
            let corner = img.pixel(x, y).expect("corner");
            assert!(
                close(corner, theme.clear, 2),
                "corner ({x},{y}) {corner:?} must be the clear color {:?}",
                theme.clear
            );
        }
        assert_eq!(center[3], 255, "opaque");
    }
    assert!(
        r.validation_errors().is_empty(),
        "{:?}",
        r.validation_errors()
    );
}

#[test]
fn faces_are_shaded_differently_and_depth_hides_the_far_side() {
    let Some(mut r) = renderer() else { return };
    let scene = box_scene();
    let mut camera = framed(&scene);
    camera.yaw = -0.6;
    camera.pitch = 0.5;
    let img = render(&mut r, &scene, &camera, Theme::LIGHT);
    // Collect distinct luminance levels over the box: three visible faces must give at least
    // three clearly different shades, which flat or depth-fighting rendering would not.
    let mut shades = std::collections::BTreeSet::new();
    for y in (0..H).step_by(4) {
        for x in (0..W).step_by(4) {
            let p = img.pixel(x, y).expect("pixel");
            if !close(p, Theme::LIGHT.clear, 6) {
                shades.insert(p[0] / 12);
            }
        }
    }
    assert!(
        shades.len() >= 3,
        "expected distinct face shades, got {shades:?}"
    );
}

#[test]
fn orbiting_changes_the_image_and_rendering_is_deterministic() {
    let Some(mut r) = renderer() else { return };
    let scene = box_scene();
    let mut camera = framed(&scene);
    let a = render(&mut r, &scene, &camera, Theme::LIGHT);
    let a2 = render(&mut r, &scene, &camera, Theme::LIGHT);
    assert_eq!(a, a2, "same inputs must give identical pixels");
    camera.orbit(0.8, 0.0);
    let b = render(&mut r, &scene, &camera, Theme::LIGHT);
    assert_ne!(a, b, "orbit must change the picture");
}

#[test]
fn light_and_dark_differ() {
    let Some(mut r) = renderer() else { return };
    let scene = box_scene();
    let camera = framed(&scene);
    let l = render(&mut r, &scene, &camera, Theme::LIGHT);
    let d = render(&mut r, &scene, &camera, Theme::DARK);
    assert_ne!(l.pixel(W / 2, H / 2), d.pixel(W / 2, H / 2));
}

#[test]
fn bad_input_is_an_error_not_a_panic() {
    let Some(mut r) = renderer() else { return };
    let mut bad = Mesh {
        positions: vec![[0.0; 3]; 3],
        normals: vec![[0.0, 0.0, 1.0]; 3],
        indices: vec![0, 1, 7],
    };
    let camera = Camera::default();
    assert!(matches!(
        r.render(
            &SceneMeshes::single(bad.clone()),
            &camera,
            &Theme::LIGHT,
            64,
            64
        ),
        Err(RenderError::InvalidMesh(_))
    ));
    bad.indices = vec![0, 1, 2];
    assert!(matches!(
        r.render(
            &SceneMeshes::single(bad.clone()),
            &camera,
            &Theme::LIGHT,
            0,
            64
        ),
        Err(RenderError::InvalidSize { .. })
    ));
    assert!(matches!(
        r.render(
            &SceneMeshes::single(bad),
            &camera,
            &Theme::LIGHT,
            1_000_000,
            64
        ),
        Err(RenderError::InvalidSize { .. })
    ));
    // An empty scene renders just the background.
    let img = r
        .render(&SceneMeshes::default(), &camera, &Theme::DARK, 32, 32)
        .expect("empty scene");
    assert!(close(img.pixel(16, 16).expect("px"), Theme::DARK.clear, 2));
    assert!(
        r.validation_errors().is_empty(),
        "{:?}",
        r.validation_errors()
    );
}

/// Not a check: writes the viewport as raw RGBA for `scripts/compose-shell.sh` (the shell goldens
/// can't show it). `DUMP_VIEWPORT=<folder> cargo test -p cad-render --test offscreen -- --ignored`.
#[test]
#[ignore = "a tool: writes images for scripts/compose-shell.sh"]
fn dump_the_viewport_for_the_shell_images() {
    let dir = std::env::var_os("DUMP_VIEWPORT").expect("DUMP_VIEWPORT=<folder>");
    let mut r = renderer().expect("a GPU");
    // The viewport of the 1440x900 shell at 2x.
    let (w, h) = (1840, 1504);
    let scene = box_scene();
    let mut camera = Camera::default();
    let (center, radius) = scene.bounding_sphere().expect("non-empty");
    camera.frame_sphere(center, radius, w as f32 / h as f32);
    for theme in [Theme::LIGHT, Theme::DARK] {
        let img = r.render(&scene, &camera, &theme, w, h).expect("render");
        let name = if theme.dark {
            "dark.rgba"
        } else {
            "light.rgba"
        };
        std::fs::write(std::path::Path::new(&dir).join(name), &img.rgba).expect("write");
    }
}
