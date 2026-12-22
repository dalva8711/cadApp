//! Token test suite (Phase 2, task 2.14): WCAG contrast for every declared pair, both themes defined,
//! grid rules, sidebar vs viewport separation, spec sync with `docs/specs/design-system.md`, and the
//! token lint. Pure data, no GPU or window, so it runs everywhere `cargo test --workspace` does.
//!
//! Lint scope (documented decision): the lint scans `crates/*/src` (shipping code) and skips
//! `crates/ui/src/{tokens,theme}.rs` (ADR 0007 allows literals there). It does not scan `crates/*/tests`:
//! test-support code (the golden fixture paints with raw `rgb(...)` on purpose so a token bug cannot
//! hide itself) is not shipping UI. There are no spike crates under `crates/*/src` (spikes live
//! outside it), so nothing else is excluded. Code after a `#[cfg(test)]` line in a `src` file is
//! also skipped when the next non-blank line starts with `mod ` (a trailing test module); other
//! `#[cfg(test)]` items keep being scanned. `//` comments are stripped by a plain split on `//`, so
//! a `//` inside a string literal hides the rest of that line from the lint (known limit).
#![allow(missing_docs, clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use cad_ui::tokens::{
    self, COLORS, EASES, ELEVATIONS, FIELD_NAMES, LAYOUT, MOTION, RADII, Rgba, SIZE, SPACE,
    TYPE_STEPS, Tokens,
};

const EPS: f64 = 1e-6;

// ---------------------------------------------------------------------------------------------
// Spec parsing

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root")
}

fn spec_text() -> String {
    std::fs::read_to_string(repo_root().join("docs/specs/design-system.md")).expect("read spec")
}

/// The lines of the section that starts with `heading` (e.g. `"### 2.4"`), up to the next heading.
fn section(spec: &str, heading: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut inside = false;
    for line in spec.lines() {
        if line.starts_with('#') {
            if inside {
                break;
            }
            if line == heading || line.starts_with(&format!("{heading} ")) {
                inside = true;
            }
            continue;
        }
        if inside {
            out.push(line.to_string());
        }
    }
    assert!(inside, "spec section {heading} not found");
    out
}

/// Markdown tables in a section: each is its rows (header and separator dropped) of trimmed cells with
/// backticks removed. The header is returned separately as the first element of the pair.
fn tables(lines: &[String]) -> Vec<(Vec<String>, Vec<Vec<String>>)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].starts_with('|') {
            let mut block = Vec::new();
            while i < lines.len() && lines[i].starts_with('|') {
                block.push(lines[i].clone());
                i += 1;
            }
            let cells = |l: &str| -> Vec<String> {
                l.trim()
                    .trim_matches('|')
                    .split('|')
                    .map(|c| c.trim().replace('`', ""))
                    .collect()
            };
            let header = cells(&block[0]);
            let rows = block.iter().skip(2).map(|l| cells(l)).collect();
            out.push((header, rows));
        } else {
            i += 1;
        }
    }
    out
}

fn table_with_header(lines: &[String], first_header: &str) -> Vec<Vec<String>> {
    tables(lines)
        .into_iter()
        .find(|(h, _)| h[0] == first_header)
        .unwrap_or_else(|| panic!("no table with header {first_header}"))
        .1
}

fn parse_hex(cell: &str) -> Rgba {
    let h = cell.trim().strip_prefix('#').expect("hex starts with #");
    match h.len() {
        6 => Rgba::rgb(u32::from_str_radix(h, 16).expect("hex")),
        8 => Rgba::hex(u32::from_str_radix(h, 16).expect("hex")),
        n => panic!("bad hex length {n} in {cell}"),
    }
}

fn hexes_in(cell: &str) -> Vec<Rgba> {
    cell.split('#')
        .skip(1)
        .map(|s| {
            let digits: String = s.chars().take_while(char::is_ascii_hexdigit).collect();
            parse_hex(&format!("#{digits}"))
        })
        .collect()
}

fn leading_f64(cell: &str) -> f64 {
    let s: String = cell
        .trim()
        .trim_start_matches('+')
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-'))
        .collect();
    s.parse()
        .unwrap_or_else(|_| panic!("no number in {cell:?}"))
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-4
}

fn tok(name: &str, dark: bool) -> Rgba {
    tokens::color(name)
        .unwrap_or_else(|| panic!("unknown token {name}"))
        .value(dark)
}

// ---------------------------------------------------------------------------------------------
// WCAG maths

type Rgb = [f64; 3];

fn rgb_of(c: Rgba) -> Rgb {
    [f64::from(c.r), f64::from(c.g), f64::from(c.b)]
}

fn hex_rgb(h: u32) -> Rgb {
    [
        f64::from((h >> 16) & 0xff),
        f64::from((h >> 8) & 0xff),
        f64::from(h & 0xff),
    ]
}

/// Source-over compositing of `fg` (with its alpha) on an opaque background, in sRGB space (what
/// the compositor does).
fn over(fg: Rgba, bg: Rgb) -> Rgb {
    let a = f64::from(fg.a) / 255.0;
    let f = rgb_of(fg);
    [
        f[0] * a + bg[0] * (1.0 - a),
        f[1] * a + bg[1] * (1.0 - a),
        f[2] * a + bg[2] * (1.0 - a),
    ]
}

fn lin(c: f64) -> f64 {
    let c = c / 255.0;
    if c <= 0.03928 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn luminance(c: Rgb) -> f64 {
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

fn ratio(a: Rgb, b: Rgb) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Spec 2.5 backdrops behind translucent surfaces.
fn backdrops(dark: bool) -> [Rgb; 2] {
    if dark {
        [hex_rgb(0x00_0000), hex_rgb(0x48_484C)]
    } else {
        [hex_rgb(0xA0_A0A0), hex_rgb(0xFF_FFFF)]
    }
}

/// Every opaque rendering of a surface: one for an opaque token, one per backdrop for a translucent one.
fn backgrounds_of(name: &str, dark: bool) -> Vec<(String, Rgb)> {
    let c = tok(name, dark);
    if c.is_opaque() {
        vec![(name.to_string(), rgb_of(c))]
    } else {
        backdrops(dark)
            .iter()
            .map(|b| (format!("{name} over {b:?}"), over(c, *b)))
            .collect()
    }
}

/// `ALL_SURFACES`: the ten `surface.*` tokens excluding the scrim.
fn all_surfaces() -> Vec<&'static str> {
    let v: Vec<&str> = COLORS
        .iter()
        .map(|t| t.name)
        .filter(|n| n.starts_with("surface.") && *n != "surface.scrim")
        .collect();
    assert_eq!(v.len(), 10, "ALL_SURFACES is ten tokens: {v:?}");
    v
}

/// Backgrounds of the selected-row tint: `accent.subtle` over each surface (spec 2.5 last two rows).
fn subtle_backgrounds(dark: bool) -> Vec<(String, Rgb)> {
    let subtle = tok("accent.subtle", dark);
    [
        "surface.window",
        "surface.inspector",
        "surface.sidebar.opaque",
        "surface.toolbar.opaque",
        "surface.sidebar",
        "surface.toolbar",
    ]
    .iter()
    .flat_map(|s| backgrounds_of(s, dark))
    .map(|(n, bg)| (format!("accent.subtle over {n}"), over(subtle, bg)))
    .collect()
}

/// The selected sidebar row only: `accent.subtle` over the opaque and the translucent sidebar.
fn sidebar_subtle_backgrounds(dark: bool) -> Vec<(String, Rgb)> {
    let subtle = tok("accent.subtle", dark);
    ["surface.sidebar.opaque", "surface.sidebar"]
        .iter()
        .flat_map(|s| backgrounds_of(s, dark))
        .map(|(n, bg)| (format!("accent.subtle over {n}"), over(subtle, bg)))
        .collect()
}

/// One row of the spec 2.5 table, encoded once here. `evaluate` returns, per foreground token, the
/// worst (lowest) ratio and the background that produced it, for one theme. [`contrast_spec_sync`]
/// keeps `fg`, `on` and `min` honest against the markdown.
struct Pair {
    fg: &'static [&'static str],
    on: &'static [&'static str],
    min: f64,
    evaluate: fn(dark: bool) -> Vec<(f64, String)>,
}

fn worst(fg: &str, dark: bool, bgs: &[(String, Rgb)]) -> (f64, String) {
    let f = tok(fg, dark);
    assert!(f.is_opaque(), "{fg} must be opaque to be a text color");
    bgs.iter()
        .map(|(n, bg)| (ratio(rgb_of(f), *bg), n.clone()))
        .fold((f64::INFINITY, String::new()), |a, b| {
            if b.0 < a.0 { b } else { a }
        })
}

fn on_all_surfaces(fg: &'static str) -> impl Fn(bool) -> Vec<(f64, String)> {
    move |dark| {
        let bgs: Vec<_> = all_surfaces()
            .iter()
            .flat_map(|s| backgrounds_of(s, dark))
            .collect();
        vec![worst(fg, dark, &bgs)]
    }
}

macro_rules! all_surfaces_row {
    ($fg:literal, $min:expr) => {
        Pair {
            fg: &[$fg],
            on: &["ALL_SURFACES"],
            min: $min,
            evaluate: |d| on_all_surfaces($fg)(d),
        }
    };
}

macro_rules! simple_row {
    ($fg:literal, $on:literal) => {
        Pair {
            fg: &[$fg],
            on: &[$on],
            min: if $fg == "text.on-accent" { 4.5 } else { 3.0 },
            evaluate: |d| vec![worst($fg, d, &backgrounds_of($on, d))],
        }
    };
}

/// The spec 2.5 table, in spec order.
fn pairs() -> Vec<Pair> {
    vec![
        all_surfaces_row!("text.primary", 4.5),
        all_surfaces_row!("text.secondary", 4.5),
        all_surfaces_row!("text.tertiary", 4.5),
        all_surfaces_row!("accent.text", 4.5),
        all_surfaces_row!("status.success", 4.5),
        all_surfaces_row!("status.warning", 4.5),
        all_surfaces_row!("status.danger", 4.5),
        all_surfaces_row!("status.info", 4.5),
        all_surfaces_row!("border.focus", 3.0),
        simple_row!("text.on-accent", "accent.default"),
        simple_row!("text.on-accent", "accent.hover"),
        simple_row!("text.on-accent", "accent.pressed"),
        simple_row!("border.control", "surface.input"),
        simple_row!("border.control", "surface.window"),
        simple_row!("border.control", "surface.overlay"),
        simple_row!("viewport.edge", "surface.viewport"),
        simple_row!("viewport.sel", "surface.viewport"),
        simple_row!("viewport.hover", "surface.viewport"),
        Pair {
            fg: &["text.primary"],
            on: &["control.selected", "control.fill", "surface.toolbar.opaque"],
            min: 4.5,
            evaluate: |d| {
                let bg = over(
                    tok("control.selected", d),
                    over(
                        tok("control.fill", d),
                        rgb_of(tok("surface.toolbar.opaque", d)),
                    ),
                );
                vec![worst("text.primary", d, &[("selected thumb".into(), bg)])]
            },
        },
        Pair {
            fg: &["text.primary", "text.secondary"],
            on: &["accent.subtle", "surface.sidebar", "surface.toolbar"],
            min: 4.5,
            evaluate: |d| {
                let bgs = subtle_backgrounds(d);
                vec![
                    worst("text.primary", d, &bgs),
                    worst("text.secondary", d, &bgs),
                ]
            },
        },
        Pair {
            fg: &["accent.text"],
            on: &["tinted backgrounds"],
            min: 3.0,
            evaluate: |d| vec![worst("accent.text", d, &subtle_backgrounds(d))],
        },
        // The selected sidebar row's other two foregrounds (task 2.23).
        Pair {
            fg: &["text.tertiary"],
            on: &["surface.sidebar.opaque", "surface.sidebar"],
            min: 3.0,
            evaluate: |d| vec![worst("text.tertiary", d, &sidebar_subtle_backgrounds(d))],
        },
        Pair {
            fg: &["status.danger"],
            on: &["surface.sidebar.opaque", "surface.sidebar"],
            min: 3.0,
            evaluate: |d| vec![worst("status.danger", d, &sidebar_subtle_backgrounds(d))],
        },
    ]
}

fn contrast_failures() -> Vec<String> {
    let mut bad = Vec::new();
    for dark in [false, true] {
        for p in pairs() {
            for (fg, (r, bg)) in p.fg.iter().zip((p.evaluate)(dark)) {
                if r < p.min {
                    bad.push(format!(
                        "{} {fg} on {:?}: {r:.2} < {} ({bg})",
                        if dark { "dark" } else { "light" },
                        p.on,
                        p.min
                    ));
                }
            }
        }
    }
    bad
}

#[test]
fn contrast_every_declared_pair_meets_wcag_in_both_themes() {
    let bad = contrast_failures();
    assert!(bad.is_empty(), "contrast failures:\n{}", bad.join("\n"));
}

#[test]
fn contrast_math_matches_known_wcag_values() {
    // Black on white is exactly 21:1; identical colors are 1:1; compositing 50% black over white is #808080.
    assert!(close(ratio([0.0; 3], [255.0; 3]), 21.0));
    assert!(close(ratio([77.0; 3], [77.0; 3]), 1.0));
    let mid = over(Rgba::hex(0x0000_0080), [255.0; 3]);
    assert!(mid.iter().all(|c| (c - 127.0).abs() < 1.0), "{mid:?}");
}

#[test]
fn contrast_pair_table_is_in_sync_with_the_spec() {
    let spec = spec_text();
    let rows = table_with_header(&section(&spec, "### 2.5"), "fg");
    let encoded = pairs();
    assert_eq!(
        rows.len(),
        encoded.len(),
        "spec 2.5 has {} contrast rows, the test encodes {}: update both",
        rows.len(),
        encoded.len()
    );
    for (row, p) in rows.iter().zip(&encoded) {
        let fg_cell = p.fg.join(" / ");
        assert!(
            row[0].starts_with(&fg_cell),
            "foreground cell drifted: {:?} vs {fg_cell}",
            row[0]
        );
        for needle in p.on {
            assert!(
                row[1].contains(needle),
                "row {fg_cell}: `on` cell {:?} lacks {needle}",
                row[1]
            );
        }
        if p.on == ["tinted backgrounds"] {
            assert!(row[1].contains("same tinted backgrounds"), "{:?}", row[1]);
        } else if p.on.len() == 1 {
            // exact `on` for single-surface rows
            assert_eq!(row[1], p.on[0], "row {fg_cell}: `on` cell drifted");
        }
        assert!(
            close(leading_f64(&row[2]), p.min),
            "row {fg_cell} on {:?}: min {} vs spec {}",
            p.on,
            p.min,
            row[2]
        );
    }
    // Backdrops and thresholds the evaluation hard-codes.
    for needle in [
        "light `#A0A0A0` and `#FFFFFF`",
        "dark `#000000` and `#48484C`",
        "at least 1.05",
    ] {
        assert!(spec.contains(needle), "spec no longer says: {needle}");
    }
}

#[test]
fn contrast_printed_ratios_match_computed_worst_case() {
    // The spec prints the worst-case ratio per row; a stale or overstated number means a token changed
    // without the table being refreshed. Informational in the spec, but kept honest here (0.01 tolerance, two-sided).
    let spec = spec_text();
    let rows = table_with_header(&section(&spec, "### 2.5"), "fg");
    for (row, p) in rows.iter().zip(pairs()) {
        for (col, dark) in [(3, false), (4, true)] {
            let printed: Vec<f64> = row[col].split(" / ").map(leading_f64).collect();
            let computed = (p.evaluate)(dark);
            assert_eq!(printed.len(), computed.len(), "row {:?}", p.fg);
            for (pr, (c, bg)) in printed.iter().zip(&computed) {
                assert!(
                    (c - pr).abs() <= 0.01,
                    "row {:?} {}: spec prints {pr}, computed {c:.3} ({bg})",
                    p.fg,
                    if dark { "dark" } else { "light" }
                );
            }
        }
    }
}

#[test]
fn text_tertiary_is_distinct_from_secondary_in_every_theme() {
    for dark in [false, true] {
        assert_ne!(tok("text.secondary", dark), tok("text.tertiary", dark));
    }
}

#[test]
fn sidebar_is_distinct_from_viewport_in_both_themes() {
    // Spec 2.5: surface.sidebar.opaque vs surface.viewport contrast ratio at least 1.05.
    const MIN: f64 = 1.05;
    for dark in [false, true] {
        let r = ratio(
            rgb_of(tok("surface.sidebar.opaque", dark)),
            rgb_of(tok("surface.viewport", dark)),
        );
        assert!(
            r >= MIN,
            "{} sidebar/viewport ratio {r:.3} < {MIN}",
            if dark { "dark" } else { "light" }
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Both themes, names, grid

#[test]
fn every_token_is_defined_in_both_themes_and_the_struct_matches_the_table() {
    fn valid_name(n: &str) -> bool {
        // ^[a-z]+(\.[a-z0-9-]+)+$
        let mut parts = n.split('.');
        let first = parts.next().unwrap_or("");
        let rest: Vec<_> = parts.collect();
        !first.is_empty()
            && first.chars().all(|c| c.is_ascii_lowercase())
            && !rest.is_empty()
            && rest.iter().all(|p| {
                !p.is_empty()
                    && p.chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            })
    }
    let mut seen = std::collections::BTreeSet::new();
    for t in COLORS {
        assert!(valid_name(t.name), "bad token name {}", t.name);
        assert!(seen.insert(t.name), "duplicate token {}", t.name);
    }
    assert_eq!(FIELD_NAMES.len(), COLORS.len());
    for (dark, name) in [(false, "light"), (true, "dark")] {
        let dbg = format!("{:?}", Tokens::raw(dark));
        assert_eq!(
            dbg.matches("Rgba {").count(),
            COLORS.len(),
            "{name}: struct field count"
        );
        for (t, (field, spec_name)) in COLORS.iter().zip(FIELD_NAMES) {
            assert_eq!(t.name, *spec_name);
            let v = t.value(dark);
            let want = format!(
                "{field}: Rgba {{ r: {}, g: {}, b: {}, a: {} }}",
                v.r, v.g, v.b, v.a
            );
            assert!(dbg.contains(&want), "{name}: Tokens::raw lacks `{want}`");
        }
    }
}

#[test]
fn spacing_sizes_and_layout_are_on_the_grid() {
    for (n, v) in SPACE {
        if *n == "space.0.5" {
            assert!(
                (f64::from(*v) - 2.0).abs() < EPS,
                "space.0.5 is the one off-grid exception: 2 pt"
            );
        } else {
            assert!(on_multiple(*v, 4.0), "{n} = {v} is not a multiple of 4");
        }
        assert!(*v > 0.0);
    }
    for (n, v) in SIZE {
        assert!(on_multiple(*v, 2.0), "{n} = {v} is not a multiple of 2");
    }
    for (n, v) in LAYOUT {
        assert!(on_multiple(*v, 4.0), "{n} = {v} is not a multiple of 4");
    }
    assert!(LAYOUT.iter().any(|(n, _)| *n == "inspector.width"));
    // Minimum hit target is 28 pt (spec 4).
    assert!(std::hint::black_box(tokens::SIZE_CONTROL_REGULAR) >= 28.0);
    // Min <= default <= max for the resizable panels.
    let get = |k: &str| LAYOUT.iter().find(|(n, _)| *n == k).expect(k).1;
    for base in ["sidebar.width", "inspector.width"] {
        assert!(
            get(&format!("{base}.min")) <= get(base) && get(base) <= get(&format!("{base}.max"))
        );
    }
    assert!(get("timeline.height.collapsed") < get("timeline.height.min"));
}

fn on_multiple(v: f32, m: f64) -> bool {
    let q = f64::from(v) / m;
    (q - q.round()).abs() < EPS
}

#[test]
fn motion_is_within_the_spec_range_and_ordered() {
    let ms: Vec<u32> = MOTION.iter().map(|(_, v)| *v).collect();
    assert!(
        ms.windows(2).all(|w| w[0] < w[1]),
        "fast < base < slow: {ms:?}"
    );
    assert!(
        ms.iter().all(|v| (120..=250).contains(v)),
        "principle 4: 120 to 250 ms"
    );
    for (n, p) in EASES {
        assert!(
            (0.0..=1.0).contains(&p[0]) && (0.0..=1.0).contains(&p[2]),
            "{n}: x control points in [0,1]"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Spec sync (both directions)

#[test]
fn spec_sync_color_table() {
    let spec = spec_text();
    let rows = table_with_header(&section(&spec, "### 2.4"), "token");
    assert_eq!(
        rows.len(),
        COLORS.len(),
        "spec has {} color rows, code has {}",
        rows.len(),
        COLORS.len()
    );
    assert!(spec.contains(&format!("Token count: **{} color tokens**", COLORS.len())));
    let in_code: BTreeMap<_, _> = COLORS.iter().map(|t| (t.name, *t)).collect();
    for (i, row) in rows.iter().enumerate() {
        let name = row[0].as_str();
        let t = in_code
            .get(name)
            .unwrap_or_else(|| panic!("spec token {name} is missing in code"));
        assert_eq!(COLORS[i].name, name, "spec order drifted at row {i}");
        assert_eq!(
            parse_hex(&row[1]),
            t.light,
            "{name} light differs from spec ({})",
            row[1]
        );
        assert_eq!(
            parse_hex(&row[2]),
            t.dark,
            "{name} dark differs from spec ({})",
            row[2]
        );
    }
    let in_spec: Vec<_> = rows.iter().map(|r| r[0].as_str()).collect();
    for t in COLORS {
        assert!(
            in_spec.contains(&t.name),
            "code token {} is missing in the spec",
            t.name
        );
    }
}

#[test]
fn spec_sync_accent_roles_and_focus_ring() {
    let spec = spec_text();
    let rows = table_with_header(&section(&spec, "### 2.2"), "Role");
    let find = |role: &str| {
        rows.iter()
            .find(|r| r[0] == role)
            .unwrap_or_else(|| panic!("accent role {role}"))
            .clone()
    };
    let fill = find("Fill");
    for (col, dark) in [(2, false), (3, true)] {
        let v = hexes_in(&fill[col]);
        let want = [
            tok("accent.default", dark),
            tok("accent.hover", dark),
            tok("accent.pressed", dark),
        ];
        let got: Vec<Rgba> = v.iter().map(|c| Rgba { a: 0xff, ..*c }).collect();
        assert_eq!(got, want, "accent fill ({dark})");
    }
    let text = find("Text/glyph");
    assert_eq!(hexes_in(&text[2]), vec![tok("accent.text", false)]);
    assert_eq!(hexes_in(&text[3]), vec![tok("accent.text", true)]);
    let focus = spec
        .lines()
        .find(|l| l.starts_with("The focus ring (`border.focus`)"))
        .expect("focus ring sentence");
    assert_eq!(
        hexes_in(focus),
        vec![tok("border.focus", false), tok("border.focus", true)]
    );
}

#[test]
fn spec_sync_type_scale() {
    let spec = spec_text();
    let rows = table_with_header(&section(&spec, "## 3."), "step");
    assert_eq!(rows.len(), TYPE_STEPS.len(), "type step count");
    for (row, s) in rows.iter().zip(TYPE_STEPS) {
        assert_eq!(row[0], s.name, "type step order or name");
        let n = s.name;
        assert!(close(leading_f64(&row[1]), f64::from(s.size)), "{n} size");
        assert!(close(leading_f64(&row[2]), f64::from(s.line)), "{n} line");
        assert!(
            close(leading_f64(&row[3]), f64::from(s.weight)),
            "{n} weight"
        );
        assert!(
            close(leading_f64(&row[4]), f64::from(s.tracking)),
            "{n} tracking"
        );
    }
}

fn spec_numbers_table(spec: &str) -> BTreeMap<String, (String, String)> {
    table_with_header(&section(spec, "## 4."), "token")
        .into_iter()
        .map(|r| (r[0].clone(), (r[1].clone(), r[2].clone())))
        .collect()
}

#[test]
fn spec_sync_space_size_and_layout() {
    let spec = spec_text();
    let t = spec_numbers_table(&spec);
    let named = |prefix: &str| -> BTreeMap<String, f64> {
        t.iter()
            .filter(|(k, _)| k.starts_with(prefix))
            .map(|(k, (v, _))| (k.clone(), leading_f64(v)))
            .collect()
    };
    let code = |xs: &[(&str, f32)]| -> BTreeMap<String, f64> {
        xs.iter()
            .map(|(k, v)| ((*k).to_string(), f64::from(*v)))
            .collect()
    };
    assert_eq!(named("space."), code(SPACE), "space.* spec vs code");
    assert_eq!(named("size."), code(SIZE), "size.* spec vs code");

    // Layout metrics: base rows carry the value; min, max and collapsed come from the use cell.
    let mut expected = BTreeMap::new();
    for (k, (v, usage)) in &t {
        if k.starts_with("space.")
            || k.starts_with("size.")
            || k == "window.min"
            || k == "focus.ring"
        {
            continue;
        }
        expected.insert(k.clone(), leading_f64(v));
        for (marker, suffix) in [
            ("min ", ".min"),
            ("max ", ".max"),
            ("collapsed ", ".collapsed"),
        ] {
            if let Some(i) = usage.find(marker) {
                expected.insert(
                    format!("{k}{suffix}"),
                    leading_f64(&usage[i + marker.len()..]),
                );
            }
        }
    }
    assert_eq!(expected, code(LAYOUT), "layout metrics spec vs code");

    let (wmin, _) = &t["window.min"];
    let (w, h) = wmin.split_once('x').expect("960x600");
    assert!(close(leading_f64(w), f64::from(tokens::WINDOW_MIN.0)));
    assert!(close(leading_f64(h), f64::from(tokens::WINDOW_MIN.1)));
    let (ring, usage) = &t["focus.ring"];
    assert!(close(
        leading_f64(ring),
        f64::from(tokens::FOCUS_RING_WIDTH)
    ));
    let off = usage.find("offset ").expect("offset in focus.ring row");
    assert!(close(
        leading_f64(&usage[off + 7..]),
        f64::from(tokens::FOCUS_RING_OFFSET)
    ));
}

#[test]
fn spec_sync_radii_and_elevations() {
    let spec = spec_text();
    let radius_lines = section(&spec, "## 5.");
    let radii = table_with_header(&radius_lines, "token")
        .into_iter()
        .filter(|r| r[0].starts_with("radius."))
        .collect::<Vec<_>>();
    let spec_radii: BTreeMap<_, _> = radii
        .iter()
        .map(|r| (r[0].clone(), leading_f64(&r[1])))
        .collect();
    let code_radii: BTreeMap<_, _> = RADII
        .iter()
        .map(|(k, v)| ((*k).to_string(), f64::from(*v)))
        .collect();
    assert_eq!(spec_radii, code_radii, "radius.* spec vs code");
    let control_use = &radii
        .iter()
        .find(|r| r[0] == "radius.control")
        .expect("radius.control")[2];
    for (marker, v) in [
        ("track ", tokens::RADIUS_SEGMENT_TRACK),
        ("thumb ", tokens::RADIUS_SEGMENT_THUMB),
    ] {
        let i = control_use
            .find(marker)
            .unwrap_or_else(|| panic!("{marker} in radius.control use"));
        assert!(
            close(leading_f64(&control_use[i + marker.len()..]), f64::from(v)),
            "segmented {marker}"
        );
    }

    // Elevation table: the second table in the section, header `token | key (y, blur) | ...`.
    let rows = tables(&radius_lines)
        .into_iter()
        .find(|(h, _)| h.get(1).is_some_and(|c| c.starts_with("key")))
        .expect("elevation table")
        .1;
    assert_eq!(rows.len(), ELEVATIONS.len());
    let pair = |cell: &str| -> (f64, f64) {
        let (a, b) = cell.split_once(',').expect("y, blur");
        (leading_f64(a), leading_f64(b))
    };
    for (row, e) in rows.iter().zip(ELEVATIONS) {
        assert_eq!(row[0], e.name);
        assert_eq!(
            pair(&row[1]),
            (f64::from(e.key.y), f64::from(e.key.blur)),
            "{} key",
            e.name
        );
        assert_eq!(
            pair(&row[2]),
            (f64::from(e.ambient.y), f64::from(e.ambient.blur)),
            "{} ambient",
            e.name
        );
    }
}

#[test]
fn spec_sync_motion_and_easing() {
    let spec = spec_text();
    let rows = table_with_header(&section(&spec, "## 7."), "token");
    let motion: Vec<_> = rows
        .iter()
        .filter(|r| r[0].starts_with("motion."))
        .collect();
    assert_eq!(motion.len(), MOTION.len());
    for (row, (name, ms)) in motion.iter().zip(MOTION) {
        assert_eq!(row[0], *name);
        assert!(row[1].ends_with("ms"), "{}", row[1]);
        assert!(close(leading_f64(&row[1]), f64::from(*ms)), "{name}");
    }
    let eases: Vec<_> = rows.iter().filter(|r| r[0].starts_with("ease.")).collect();
    assert_eq!(eases.len(), EASES.len());
    for (row, (name, pts)) in eases.iter().zip(EASES) {
        assert_eq!(row[0], *name);
        let inner = row[1]
            .strip_prefix("cubic-bezier(")
            .and_then(|s| s.strip_suffix(')'))
            .expect("cubic-bezier(...)");
        let got: Vec<f64> = inner.split(',').map(leading_f64).collect();
        let want: Vec<f64> = pts.iter().map(|v| f64::from(*v)).collect();
        assert_eq!(got.len(), 4);
        for (g, w) in got.iter().zip(&want) {
            assert!(close(*g, *w), "{name}: {got:?} vs {want:?}");
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Token lint

/// Calls that must not appear in shipping UI code outside `cad_ui::{tokens, theme}`.
const FORBIDDEN: &[&str] = &[
    "rgb(",
    "rgba(",
    "hsla(",
    "text_size(",
    "font_size(",
    "text_xs(",
    "text_sm(",
    "text_base(",
    "text_lg(",
    "text_xl(",
    "text_2xl(",
    "text_3xl(",
    "Rgba {",
    "Hsla {",
    "white()",
    "black()",
    "transparent_black()",
    "opaque_grey(",
];

/// Prefixes that make an occurrence legitimate: only the token converter `theme::hsla(`. Screens
/// get colors from `theme::colors(..)` or `theme::rgb8(..)`; a raw `Rgba::rgb(..)` is flagged.
const ALLOWED_PREFIX: &[(&str, &str)] = &[("hsla(", "theme::")];

/// `(line number, offending call)` for every violation in `source`.
fn lint_source(source: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let lines: Vec<&str> = source.lines().collect();
    for (i, raw) in lines.iter().enumerate() {
        if raw.trim_start().starts_with("#[cfg(test)]") {
            // Stop only at a trailing test module: the next non-blank line starts with `mod `.
            let next = lines[i + 1..].iter().find(|l| !l.trim().is_empty());
            if next.is_some_and(|l| l.trim_start().starts_with("mod ")) {
                break;
            }
        }
        let line = raw.split("//").next().unwrap_or("");
        for pat in FORBIDDEN {
            let mut from = 0;
            while let Some(pos) = line[from..].find(pat) {
                let at = from + pos;
                from = at + pat.len();
                let before = &line[..at];
                let ident_prefix = before
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_alphanumeric() || c == '_');
                if ident_prefix {
                    continue; // e.g. `to_rgb(`, `viewport_hsla(`
                }
                let allowed = ALLOWED_PREFIX
                    .iter()
                    .any(|(p, prefix)| p == pat && before.ends_with(prefix));
                if !allowed {
                    out.push((i + 1, (*pat).to_string()));
                }
            }
        }
        // `theme::rgb8` converts colour bytes that come from a token; a literal byte array is a raw colour.
        let mut from = 0;
        while let Some(pos) = line[from..].find("rgb8([") {
            let at = from + pos + "rgb8([".len();
            from = at;
            if line[at..]
                .trim_start()
                .starts_with(|c: char| c.is_ascii_digit())
            {
                out.push((i + 1, "rgb8([<literal>".to_string()));
            }
        }
    }
    out
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).expect("read_dir").flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

fn lint_targets() -> Vec<PathBuf> {
    let mut files = Vec::new();
    let crates = repo_root().join("crates");
    for c in std::fs::read_dir(&crates).expect("crates dir").flatten() {
        let src = c.path().join("src");
        if src.is_dir() {
            rust_files(&src, &mut files);
        }
    }
    files.sort();
    files
}

fn is_token_module(p: &Path) -> bool {
    p.ends_with("crates/ui/src/tokens.rs") || p.ends_with("crates/ui/src/theme.rs")
}

#[test]
fn token_lint_finds_no_literals_in_shipping_code() {
    let files = lint_targets();
    // Guard against a path bug turning the lint into a no-op.
    for must in [
        "crates/app/src/workspace.rs",
        "crates/ui/src/widgets.rs",
        "crates/ui/src/tokens.rs",
    ] {
        assert!(
            files.iter().any(|f| f.ends_with(must)),
            "lint did not scan {must}"
        );
    }
    assert!(files.iter().any(|f| is_token_module(f)));
    let mut report = String::new();
    for f in files.iter().filter(|f| !is_token_module(f)) {
        let src = std::fs::read_to_string(f).expect("read source");
        for (line, call) in lint_source(&src) {
            let _ = writeln!(
                report,
                "{}:{line}: `{call}`",
                f.strip_prefix(repo_root()).unwrap_or(f).display()
            );
        }
    }
    assert!(
        report.is_empty(),
        "token lint: use tokens (`TypeStyle::type_step`, `theme::colors`) instead of literals:\n{report}"
    );
}

#[test]
fn token_lint_detects_each_forbidden_form_and_allows_token_helpers() {
    let bad = [
        ".text_size(px(11.))",
        "div().bg(rgb(0xffffff))",
        "gpui::rgba(0x00000080)",
        "let c = hsla(0.0, 0.0, 0.0, 1.0);",
        ".font_size(px(13.))",
        ".text_sm()",
        "theme::hsla(tokens::Rgba::rgb(0xff0000))",
        "tokens::Rgba::rgb(0x112233)",
        "let c = gpui::Rgba { r: 1.0, g: 0.0, b: 0.0, a: 1.0 };",
        "let c = Hsla { h: 0.0, s: 0.0, l: 0.5, a: 1.0 };",
        ".bg(gpui::white())",
        ".bg(black())",
        ".bg(gpui::transparent_black())",
        ".bg(opaque_grey(0.5, 1.0))",
        ".bg(theme::rgb8([255, 0, 0]))",
    ];
    for b in bad {
        let src = format!("fn f() {{ {b} }}");
        assert!(!lint_source(&src).is_empty(), "lint missed: {b}");
    }
    let ok = [
        "theme::hsla(c)",
        "theme::rgb8([c.r, c.g, c.b])",
        "// .text_size(px(11.)) in a comment",
        ".type_step(tokens::TYPE_BODY)",
        "let to_rgb(x) = 1;",
        ".gap(px(8.))",
    ];
    for g in ok {
        assert!(lint_source(g).is_empty(), "lint flagged legitimate: {g}");
    }
    // Unit-test modules at the end of a file are not linted.
    assert_eq!(
        lint_source("fn a() {}\n#[cfg(test)]\n\nmod t { fn b() { rgb(1); } }").len(),
        0
    );
    // A `#[cfg(test)]` on a non-module item does not stop the scan.
    assert_eq!(
        lint_source("#[cfg(test)]\nfn helper() {}\nfn later() { x.text_size(1) }").len(),
        1
    );
    // The line number is reported.
    assert_eq!(
        lint_source("fn a() {}\nx.text_size(1)\n"),
        vec![(2, "text_size(".to_string())]
    );
}
