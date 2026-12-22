//! Golden-image harness (ADR 0010 section 2). Headless capture: `HeadlessAppContext` with the real
//! Apple text system and Metal headless renderer, under the normal `#[test]` harness.
use super::Scheme;
use gpui::{App, AssetSource, Entity, HeadlessAppContext, Render, SharedString, Window, px, size};
use image::{Rgba, RgbaImage};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

/// Backing scale factor, fixed by the headless test window.
pub const SCALE: f32 = 2.0;
/// A pixel differs when any channel differs by more than this (of 255). ADR 0010.
pub const CHANNEL_TOLERANCE: u8 = 2;
/// A golden fails when more than this fraction of pixels differ. ADR 0010 (0.1 %).
pub const DEFAULT_MAX_DIFF_FRACTION: f64 = 0.001;
/// Fixed clock advance before every capture, so settled-motion state is the same each run.
pub const CLOCK_SETTLE: Duration = Duration::from_millis(500);
/// Colour painted over the masked viewport region.
pub const MASK_COLOR: Rgba<u8> = Rgba([128, 128, 128, 255]);

/// What to capture.
#[derive(Clone, Copy, Debug)]
pub struct GoldenSpec {
    /// Window size in points.
    pub size: (f32, f32),
    /// Region (x, y, w, h in points) painted over with `MASK_COLOR` (the native viewport).
    pub mask: Option<(f32, f32, f32, f32)>,
    /// Failure threshold as a fraction of pixels.
    pub max_diff_fraction: f64,
}

impl GoldenSpec {
    /// A spec of `size` with no mask and the ADR tolerance.
    pub fn new(size: (f32, f32)) -> Self {
        Self {
            size,
            mask: None,
            max_diff_fraction: DEFAULT_MAX_DIFF_FRACTION,
        }
    }
    /// Masks the viewport region.
    #[must_use]
    pub fn masked(mut self, rect: (f32, f32, f32, f32)) -> Self {
        self.mask = Some(rect);
        self
    }
}

/// Asset source that wraps the app's and records every path it could not serve.
#[derive(Clone)]
pub struct RecordingAssets {
    inner: Arc<dyn AssetSource>,
    missing: Arc<Mutex<Vec<String>>>,
}

impl RecordingAssets {
    /// Wraps `inner`.
    pub fn new(inner: Arc<dyn AssetSource>) -> Self {
        Self {
            inner,
            missing: Arc::default(),
        }
    }
    /// Paths requested but not found so far.
    pub fn missing(&self) -> Vec<String> {
        self.missing
            .lock()
            .map_or_else(|_| Vec::new(), |m| m.clone())
    }
}

impl AssetSource for RecordingAssets {
    fn load(&self, path: &str) -> gpui::Result<Option<std::borrow::Cow<'static, [u8]>>> {
        // Some sources report a missing path as `Err`, others as `Ok(None)`: record both.
        let r = self.inner.load(path);
        if !matches!(r, Ok(Some(_))) {
            if let Ok(mut m) = self.missing.lock() {
                m.push(path.to_string());
            }
        }
        r
    }
    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        self.inner.list(path)
    }
}

/// The asset source goldens use: the app's own (`cad_ui::widgets::AppAssets`), so an icon the
/// app cannot load fails the golden (ADR 0010).
pub fn default_assets() -> Arc<dyn AssetSource> {
    Arc::new(cad_ui::widgets::AppAssets)
}

/// A rendered frame plus the asset paths that were missing while drawing it.
pub struct Captured {
    /// The 2x image.
    pub image: RgbaImage,
    /// Missing asset paths (a golden fails if non-empty).
    pub missing_assets: Vec<String>,
}

/// Renders one frame in `scheme`. `init` runs once before the window opens (install the theme,
/// force visual states); `build` creates the root view.
pub fn capture<V: Render + 'static>(
    spec: &GoldenSpec,
    scheme: Scheme,
    assets: Arc<dyn AssetSource>,
    init: &dyn Fn(&mut App, Scheme),
    build: &dyn Fn(Scheme, &mut Window, &mut App) -> Entity<V>,
) -> Result<Captured, String> {
    let recording = RecordingAssets::new(assets);
    let text = Arc::new(gpui_apple::AppleTextSystem::new());
    let mut cx = HeadlessAppContext::with_platform(
        text,
        Arc::new(recording.clone()),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| init(cx, scheme));
    let win = cx
        .open_window(size(px(spec.size.0), px(spec.size.1)), |w, cx| {
            build(scheme, w, cx)
        })
        .map_err(|e| format!("open_window: {e}"))?;
    let handle: gpui::AnyWindowHandle = win.into();
    cx.run_until_parked();
    cx.advance_clock(CLOCK_SETTLE);
    cx.run_until_parked();
    // The context draws once at open only: redraw explicitly before capturing.
    cx.update_window(handle, |_, w, cx| w.draw(cx).clear(cx))
        .map_err(|e| format!("draw: {e}"))?;
    let mut image = cx
        .capture_screenshot(handle)
        .map_err(|e| format!("capture: {e}"))?;
    if let Some(rect) = spec.mask {
        mask(&mut image, rect);
    }
    Ok(Captured {
        image,
        missing_assets: recording.missing(),
    })
}

/// Paints `rect` (points) with `MASK_COLOR`.
pub fn mask(img: &mut RgbaImage, rect: (f32, f32, f32, f32)) {
    let to_px = |v: f32| (v * SCALE).round().max(0.0) as u32;
    let (x0, y0) = (to_px(rect.0), to_px(rect.1));
    let (x1, y1) = (
        (x0 + to_px(rect.2)).min(img.width()),
        (y0 + to_px(rect.3)).min(img.height()),
    );
    for y in y0..y1 {
        for x in x0..x1 {
            img.put_pixel(x, y, MASK_COLOR);
        }
    }
}

/// Result of comparing two images.
#[derive(Debug)]
pub struct Comparison {
    /// Same dimensions.
    pub same_size: bool,
    /// Pixels where any channel differs by more than `CHANNEL_TOLERANCE`.
    pub over_tolerance: usize,
    /// All pixels.
    pub total: usize,
    /// Largest channel delta seen.
    pub max_delta: u8,
    /// Red-highlighted diff image (only when sizes match).
    pub diff: Option<RgbaImage>,
}

impl Comparison {
    /// True when within budget: same size and `over_tolerance / total <= max_fraction`.
    pub fn passes(&self, max_fraction: f64) -> bool {
        self.same_size && (self.over_tolerance as f64) <= max_fraction * self.total as f64
    }
}

/// Compares `actual` against `expected`.
pub fn compare(expected: &RgbaImage, actual: &RgbaImage) -> Comparison {
    if expected.dimensions() != actual.dimensions() {
        return Comparison {
            same_size: false,
            over_tolerance: 0,
            total: 0,
            max_delta: 0,
            diff: None,
        };
    }
    let mut diff = RgbaImage::new(actual.width(), actual.height());
    let (mut over, mut max_delta) = (0usize, 0u8);
    for (x, y, pe) in expected.enumerate_pixels() {
        let pa = actual.get_pixel(x, y);
        let m =
            pe.0.iter()
                .zip(pa.0.iter())
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap_or(0);
        max_delta = max_delta.max(m);
        let out = if m > CHANNEL_TOLERANCE {
            over += 1;
            Rgba([255, 0, 0, 255])
        } else {
            let g = pa.0;
            Rgba([g[0] / 3 + 170, g[1] / 3 + 170, g[2] / 3 + 170, 255])
        };
        diff.put_pixel(x, y, out);
    }
    Comparison {
        same_size: true,
        over_tolerance: over,
        total: (actual.width() * actual.height()) as usize,
        max_delta,
        diff: Some(diff),
    }
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `docs/specs/screenshots/golden`.
pub fn golden_root() -> PathBuf {
    repo_root().join("docs/specs/screenshots/golden")
}

fn diff_root() -> PathBuf {
    let base = std::env::var_os("CARGO_TARGET_DIR").map_or_else(
        || repo_root().join("target"),
        |v| {
            let p = PathBuf::from(v);
            if p.is_absolute() {
                p
            } else {
                repo_root().join(p)
            }
        },
    );
    base.join("golden-diffs")
}

fn env_flag(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|v| !v.is_empty() && v != "0" && v != "false")
}

/// True when running in CI (`CI` set and not "0" / "false").
pub fn in_ci() -> bool {
    env_flag("CI")
}

/// True when `UPDATE_GOLDENS` is set ("0" and empty mean off). In CI it also requires
/// `GOLDEN_RUNNER` (the runner image name recorded in `META.txt`); otherwise it panics.
pub fn update_mode() -> bool {
    let on = env_flag("UPDATE_GOLDENS");
    assert!(
        !(on && in_ci() && std::env::var_os("GOLDEN_RUNNER").is_none_or(|v| v.is_empty())),
        "UPDATE_GOLDENS=1 in CI requires GOLDEN_RUNNER=<runner image> (recorded in META.txt)"
    );
    on
}

fn local_macos() -> String {
    std::process::Command::new("sw_vers")
        .arg("-productVersion")
        .output()
        .ok()
        .map_or_else(
            || "unknown".into(),
            |o| String::from_utf8_lossy(&o.stdout).trim().to_string(),
        )
}

fn cpu() -> String {
    std::process::Command::new("sysctl")
        .args(["-n", "machdep.cpu.brand_string"])
        .output()
        .ok()
        .map_or_else(
            || "unknown".into(),
            |o| String::from_utf8_lossy(&o.stdout).trim().to_string(),
        )
}

fn meta(key: &str) -> Option<String> {
    let s = std::fs::read_to_string(golden_root().join("META.txt")).ok()?;
    let prefix = format!("{key}: ");
    s.lines().find_map(|l| {
        l.strip_prefix(prefix.as_str())
            .map(|v| v.trim().to_string())
    })
}

fn major(version: &str) -> &str {
    version.split('.').next().unwrap_or(version)
}

fn write_meta() {
    let runner = std::env::var("GOLDEN_RUNNER").unwrap_or_else(|_| "local".into());
    let body = format!(
        "runner: {runner}\nmacos: {}\ncpu: {}\nscale: {SCALE}\ntolerance: {CHANNEL_TOLERANCE} per channel, {} of pixels\n",
        local_macos(),
        cpu(),
        DEFAULT_MAX_DIFF_FRACTION
    );
    let path = golden_root().join("META.txt");
    if std::fs::read_to_string(&path).is_ok_and(|old| old == body) {
        return;
    }
    let _ = std::fs::create_dir_all(golden_root());
    let _ = std::fs::write(path, body);
}

/// Path of a golden file.
pub fn golden_path(group: &str, name: &str, scheme: Scheme) -> PathBuf {
    golden_root()
        .join(group)
        .join(format!("{name}-{}.png", scheme.suffix()))
}

/// Compares `actual` with the stored golden, or writes it under `UPDATE_GOLDENS=1`. On failure
/// writes `.actual.png` and `.diff.png` to `target/golden-diffs/` and returns the message. A
/// mismatch on a machine whose major macOS differs from `META.txt` is a warning outside CI; in CI
/// it fails (except while `META.txt` says `runner: local`, the bootstrap exception).
pub fn check_golden(
    group: &str,
    name: &str,
    scheme: Scheme,
    actual: &RgbaImage,
    max_fraction: f64,
) -> Result<(), String> {
    let path = golden_path(group, name, scheme);
    if update_mode() {
        // Skip only an identical image. One that merely passes the tolerance is still rewritten,
        // or a small intended change would leave a stale golden behind.
        if image::open(&path).is_ok_and(|old| old.to_rgba8() == *actual) {
            // Still recorded: identical images from CI make CI the canonical source.
            write_meta();
            return Ok(());
        }
        std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))
            .map_err(|e| e.to_string())?;
        actual
            .save(&path)
            .map_err(|e| format!("write {}: {e}", path.display()))?;
        write_meta();
        return Ok(());
    }
    let expected = image::open(&path)
        .map_err(|e| {
            format!(
                "missing golden {} ({e}); run with UPDATE_GOLDENS=1",
                path.display()
            )
        })?
        .to_rgba8();
    let cmp = compare(&expected, actual);
    if cmp.passes(max_fraction) {
        return Ok(());
    }
    let dir = diff_root().join(group);
    let _ = std::fs::create_dir_all(&dir);
    let stem = format!("{name}-{}", scheme.suffix());
    let _ = actual.save(dir.join(format!("{stem}.actual.png")));
    if let Some(d) = &cmp.diff {
        let _ = d.save(dir.join(format!("{stem}.diff.png")));
    }
    let msg = format!(
        "golden {group}/{stem} mismatch: same_size={} {}/{} pixels over tolerance (max delta {}); see {}",
        cmp.same_size,
        cmp.over_tolerance,
        cmp.total,
        cmp.max_delta,
        dir.display()
    );
    let local = local_macos();
    let recorded = meta("macos").unwrap_or_default();
    // Locally any version difference (even a point release) only warns, per ADR 0010; in CI only
    // the major version counts, and a mismatch fails unless the goldens are still the local bootstrap.
    let ci = in_ci();
    let os_differs = if ci {
        major(&recorded) != major(&local)
    } else {
        recorded != local
    };
    let bootstrap = meta("runner").as_deref() == Some("local");
    if mismatch_is_warning(os_differs, ci, bootstrap) {
        if ci {
            eprintln!(
                "WARNING (bootstrap exception: goldens were recorded on runner 'local' (macOS {recorded}); CI is on macOS {local}; this becomes a failure once task 2.38 regenerates them on CI): {msg}"
            );
        } else {
            eprintln!(
                "WARNING (not a failure: local macOS {local} differs from golden macOS {recorded}): {msg}"
            );
        }
        return Ok(());
    }
    Err(msg)
}

/// Whether a pixel mismatch is only a warning: the OS differs (any version locally, the major in CI) and either this is a local run
/// or CI is checking goldens recorded on `runner: local` (bootstrap, until task 2.38).
pub fn mismatch_is_warning(os_differs: bool, ci: bool, bootstrap: bool) -> bool {
    os_differs && (!ci || bootstrap)
}

/// Captures in both themes and checks each against its golden. Panics listing every failure.
pub fn assert_golden<V: Render + 'static>(
    group: &str,
    name: &str,
    spec: &GoldenSpec,
    init: &dyn Fn(&mut App, Scheme),
    build: &dyn Fn(Scheme, &mut Window, &mut App) -> Entity<V>,
) {
    let mut failures = Vec::new();
    for scheme in Scheme::BOTH {
        match capture(spec, scheme, default_assets(), init, build) {
            Err(e) => failures.push(format!("{name}-{}: {e}", scheme.suffix())),
            Ok(c) => {
                if !c.missing_assets.is_empty() {
                    failures.push(format!(
                        "{name}-{}: missing assets {:?}",
                        scheme.suffix(),
                        c.missing_assets
                    ));
                }
                if let Err(e) = check_golden(group, name, scheme, &c.image, spec.max_diff_fraction)
                {
                    failures.push(e);
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
