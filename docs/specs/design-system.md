# cadApp design system

- **Status:** Draft v1 for Phase 2 (tasks 2.6 and 2.7). Owner: ui-designer. Approved decisions: translucent sidebar via whole-window blur with an automatic opaque fallback; one fixed cadApp accent color (not the macOS accent, no Accent setting); millimeters only; working name "cadApp" with a placeholder cube icon.
- **Authority:** UI code reads only the tokens in this file. The token tables in section 2 are machine-readable and are checked against `cad-ui/src/tokens.rs` by a test (task 2.14). If you change a value, change it here and in code in the same commit, and add a changelog line (section 16).
- **Build target:** buildable at the pins (gpui-pre 0.3.16, gpui-component 0.13.0) in `cad-ui` (ADR 0007) with the workarounds in sections 5, 7, 8 and 9; open spikes: R1 (blur plus the Metal viewport) and R3 (accessibility tree). Spike-dependent items are marked **[spike]**.

## 1. Principles

1. **Calm and clean.** Generous spacing, clear hierarchy, few borders. Separate regions with surface differences and hairlines, not boxes.
2. **One accent.** The fixed cadApp blue is the only chromatic UI color. Status colors appear only for status.
3. **Native feel.** macOS HIG layout, SF Pro, rounded corners, soft layered shadows, translucent sidebar, standard menus and shortcuts.
4. **Motion with a reason.** 120 to 250 ms ease-out, only to explain a change (hover, selection, appear/disappear, resize). Never decorative.
5. **Both themes, always.** Every token has an explicit light and dark value. Screens never contain a color, font size, radius, spacing, or duration literal.
6. **Progressive disclosure.** Beginners see the essentials. Advanced options live one click deeper (inspector disclosure sections, command palette).
7. **Plain words.** UI copy is written for someone new to CAD (section 12).

## 2. Color tokens

### 2.1 Architecture

Two layers. **Primitives** (gray and blue ramps) are private to `tokens.rs` and are never referenced by screens. **Semantic tokens** (`group.role[.state]`) are the only thing UI code reads. Theme is `System | Light | Dark`; `System` is the default and follows `window.appearance()` live. An "Increased contrast" appearance is deferred (future work, not Phase 2).

Rust shape: one `Tokens` struct per appearance in `cad-ui/src/tokens.rs`, with a field per token below (`surface.sidebar.opaque` becomes `surface_sidebar_opaque`). `cad-app` converts `surface.viewport` and the `viewport.*` tokens into `cad_render::Theme`; the two must not drift (a test compares them).

### 2.2 The accent

The accent is **fixed**: it does not follow the macOS accent color. It has an explicit light and dark value, and three roles that must not be mixed up:

| Role | Token | Light | Dark | Use |
|---|---|---|---|---|
| Fill | `accent.default` / `.hover` / `.pressed` | `#0A62D6` / `#0958BF` / `#0A4DA3` | `#2670E0` / `#2068D2` / `#1B5CBA` | Primary button, checked switch, selected segment fill. Always carries `text.on-accent` (white). Never used as text or a thin glyph on a surface (dark fill is only 2.7 to 3.7:1 against surfaces). |
| Text/glyph | `accent.text` | `#0958BA` | `#6CB0FF` | Links, selected tool or row glyph (never selected-row label text), info status. |
| Tint | `accent.subtle` | `#0A62D6` at 12% | `#2670E0` at 30% | Selected row background. Composited over its surface. |

The focus ring (`border.focus`) is `#0A62D6` light and `#6CB0FF` dark.

### 2.3 Format and rules for the token table

- Columns are exactly `token | light | dark | notes`. Values are `#RRGGBB` or `#RRGGBBAA` (sRGB, alpha last), in backticks.
- Translucent tokens (alpha below FF) are composited over what is behind them. Surfaces that can be translucent (`surface.sidebar`, `surface.toolbar`) always have a `.opaque` twin with the same intended look.
- `viewport.*` tokens feed `cad-render`. `surface.viewport` must equal the renderer clear color.
- Every token must have both values. Token names match `^[a-z]+(\.[a-z0-9-]+)+$`.

### 2.4 Token table

| token | light | dark | notes |
|---|---|---|---|
| `surface.window` | `#F5F5F7` | `#1E1F22` | App window base; behind blurred regions when blur is off |
| `surface.sidebar` | `#EBEBF0E0` | `#1E1F23EB` | TRANSLUCENT over window blur. Falls back to `.opaque` |
| `surface.sidebar.opaque` | `#E6E6EB` | `#2A2B2F` | Fallback for Reduce Transparency, blur unsupported, goldens |
| `surface.toolbar` | `#F8F8FAE6` | `#232428EB` | TRANSLUCENT; falls back to `.opaque` |
| `surface.toolbar.opaque` | `#F8F8FA` | `#2E2F33` | Fallback |
| `surface.inspector` | `#F5F5F7` | `#252629` | Opaque right panel and bottom timeline |
| `surface.viewport` | `#EEEFF2` | `#232428` | MUST equal `cad_render::Theme` clear color (LIGHT `#EEEFF2`, DARK `#232428`) |
| `surface.overlay` | `#FFFFFF` | `#313236` | Popover, menu, tooltip, toast, palette (with shadow) |
| `surface.raised` | `#FFFFFF` | `#2B2C30` | Cards, empty-state panels |
| `surface.input` | `#FFFFFF` | `#1A1B1E` | Text and numeric field fill |
| `surface.scrim` | `#00000040` | `#00000080` | Behind modal sheets only |
| `text.primary` | `#1D1D1F` | `#F5F5F7` | Default text and glyphs |
| `text.secondary` | `#44444B` | `#B4B4BB` | Labels, units, secondary glyphs |
| `text.tertiary` | `#5F5F66` | `#9C9CA4` | Placeholders, captions. Must stay at least 4.5:1 (11 pt) |
| `text.disabled` | `#8A8A92` | `#7A7A84` | Disabled controls only. WCAG-exempt; informational ratio only |
| `text.on-accent` | `#FFFFFF` | `#FFFFFF` | Text/glyph on `accent.*` fills |
| `accent.default` | `#0A62D6` | `#2670E0` | FIXED cadApp accent fill (primary button, selected thumb, checked switch). Fill only, never text or glyph on surfaces |
| `accent.hover` | `#0958BF` | `#2068D2` | Fill hover (darker in both themes so white text keeps 4.5:1) |
| `accent.pressed` | `#0A4DA3` | `#1B5CBA` | Fill pressed |
| `accent.text` | `#0958BA` | `#6CB0FF` | Accent used as text, link, or glyph on a surface (selected tool glyph, link) |
| `accent.subtle` | `#0A62D61F` | `#2670E04C` | Selection row tint, composited over its surface |
| `border.focus` | `#0A62D6` | `#6CB0FF` | Focus ring, 2 pt, drawn 2 pt off the control (section 9) |
| `border.hairline` | `#0000001A` | `#FFFFFF1A` | Dividers and panel edges (decorative, exempt) |
| `border.control` | `#86868E` | `#7E7E86` | Outline of text/numeric fields and checkboxes |
| `control.fill` | `#0000000F` | `#FFFFFF14` | Segmented track, field wells, resting control wash |
| `control.hover` | `#0000000D` | `#FFFFFF12` | Hover wash on ghost controls and rows |
| `control.pressed` | `#0000001A` | `#FFFFFF1F` | Pressed wash |
| `control.selected` | `#FFFFFF` | `#FFFFFF2E` | Segmented thumb (light: opaque white; dark: 18% white) |
| `control.disabled` | `#00000008` | `#FFFFFF0A` | Disabled control wash |
| `status.success` | `#1A6E2E` | `#5FD27A` | Success text/glyph |
| `status.warning` | `#855300` | `#F0B54A` | Warning text/glyph |
| `status.danger` | `#B3221A` | `#FF8A80` | Error text/glyph, destructive |
| `status.info` | `#0958BA` | `#6CB0FF` | Info text/glyph (same as accent.text) |
| `shadow.key` | `#00000026` | `#00000099` | Key (directional) shadow color |
| `shadow.ambient` | `#0000000F` | `#00000066` | Ambient shadow color |
| `viewport.edge` | `#3A3F4A` | `#D8DCE6` | Model edge lines (consumed by Phase 3) |
| `viewport.model.base` | `#B8BEC8` | `#9AA3B2` | Default shaded body color |
| `viewport.sel` | `#0A62D6` | `#5AA7FF` | Selected face/edge/body highlight |
| `viewport.hover` | `#3E7FD6` | `#8CC0FF` | Hover pre-highlight |
| `viewport.grid` | `#D3D6DC` | `#393B41` | Ground grid lines (decorative) |
| `viewport.plate` | `#F8F8FA` | `#2B2D32` | Build-plate fill (decorative) |

Token count: **41 color tokens**.

### 2.5 Contrast pairs (required, tested by 2.14)

Rule: body and 11 pt text need **4.5:1**. Large text (18 pt, or 14 pt bold), non-text glyphs, the focus ring, and control outlines need **3:1**. The contrast test computes the WCAG 2.x relative-luminance ratio for each row below, for both themes, and fails the build under the minimum. `ALL_SURFACES` is the ten `surface.*` tokens excluding `surface.scrim`.

For translucent surfaces the test composites the token over fixed worst-case backdrops: light `#A0A0A0` and `#FFFFFF`; dark `#000000` and `#48484C`. These bound what the material (`UnderWindowBackground`, appearance-aware) is expected to show behind the tint. The opaque twin is tested separately. The ratio shown is the worst case; the surface that produces it is in brackets. Ratios assume sRGB-space source-over compositing (alpha blending on the 8-bit sRGB values, no linear-light blending). Printed ratios are informational (task 2.14 keeps them within 0.01 of the computed worst case); the test computes them and the minimums are what bind.

| fg | on (bg) | min | light (worst bg) | dark (worst bg) |
|---|---|---|---|---|
| `text.primary` | `ALL_SURFACES` | 4.5 | 13.02 (sidebar) | 11.76 (overlay) |
| `text.secondary` | `ALL_SURFACES` | 4.5 | 7.47 (sidebar) | 6.21 (overlay) |
| `text.tertiary` | `ALL_SURFACES` | 4.5 | 4.90 (sidebar) | 4.70 (overlay) |
| `accent.text` | `ALL_SURFACES` | 4.5 | 5.21 (sidebar) | 5.67 (overlay) |
| `status.success` | `ALL_SURFACES` | 4.5 | 4.90 (sidebar) | 6.70 (overlay) |
| `status.warning` | `ALL_SURFACES` | 4.5 | 5.02 (sidebar) | 6.96 (overlay) |
| `status.danger` | `ALL_SURFACES` | 4.5 | 5.14 (sidebar) | 5.61 (overlay) |
| `status.info` | `ALL_SURFACES` | 4.5 | 5.21 (sidebar) | 5.67 (overlay) |
| `border.focus` | `ALL_SURFACES` | 3.0 | 4.35 (sidebar) | 5.67 (overlay) |
| `text.on-accent` | `accent.default` | 4.5 | 5.63 (accent.default) | 4.69 (accent.default) |
| `text.on-accent` | `accent.hover` | 4.5 | 6.65 (accent.hover) | 5.29 (accent.hover) |
| `text.on-accent` | `accent.pressed` | 4.5 | 8.07 (accent.pressed) | 6.39 (accent.pressed) |
| `border.control` | `surface.input` | 3.0 | 3.61 () | 4.28 () |
| `border.control` | `surface.window` | 3.0 | 3.32 () | 4.09 () |
| `border.control` | `surface.overlay` | 3.0 | 3.61 () | 3.18 () |
| `viewport.edge` | `surface.viewport` | 3.0 | 9.18 () | 11.30 () |
| `viewport.sel` | `surface.viewport` | 3.0 | 4.90 () | 6.21 () |
| `viewport.hover` | `surface.viewport` | 3.0 | 3.50 () | 8.19 () |
| `text.primary` | `control.selected` over `control.fill` over `surface.toolbar.opaque` | 4.5 | 16.83 | 5.61 |
| `text.primary` / `text.secondary` | `accent.subtle` over `surface.window`, `surface.inspector`, `surface.sidebar.opaque`, `surface.toolbar.opaque`, and over `surface.sidebar` / `surface.toolbar` (translucent, over the stated backdrops) | 4.5 | 11.08 / 6.36 (sidebar, worst) | 9.24 / 4.88 (toolbar.opaque, worst) |
| `accent.text` (glyph only) | the same tinted backgrounds, including the toolbar selected-tool pair | 3.0 | 4.43 (sidebar) | 4.45 (toolbar) |
| `text.tertiary` (glyph only) | `accent.subtle` over `surface.sidebar.opaque` and over `surface.sidebar` (selected sidebar row, translucent over the stated backdrops) | 3.0 | 4.17 (sidebar) | 3.85 (sidebar.opaque) |
| `status.danger` (glyph only) | `accent.subtle` over `surface.sidebar.opaque` and over `surface.sidebar` (selected sidebar row) | 3.0 | 4.37 (sidebar) | 4.60 (sidebar.opaque) |

Not subject to the minimum: `text.disabled` (WCAG exempts disabled controls; measured 3.15 light on window (3.43 on input) and 3.88 dark on window (4.05 on input), informational; nudged in task 2.21 so dimmed toolbar tools stay legible), `border.hairline`, `viewport.grid`, `viewport.plate`, `viewport.model.base` (shaded; the edge lines carry the 3:1). Other required checks:

- **Distinct sidebar.** `surface.sidebar.opaque` vs `surface.viewport` contrast ratio at least 1.05 (light 1.08, dark 1.10). Closes review item 2.
- **Tertiary is distinct from secondary.** `text.secondary` and `text.tertiary` differ in every theme (light `#44444B` vs `#5F5F66`; dark `#B4B4BB` vs `#9C9CA4`) and both pass 4.5:1. Closes the light-theme defect where they were equal.
- **Selected suppressed row (task 2.23).** `text.tertiary` over the selected tint measures 4.17 (light) and 3.85 (dark), under the 4.5 a label needs, so a selected suppressed row uses `text.secondary` for its label and icon (6.36 or better); only its slashed-eye glyph stays `text.tertiary` (3:1, rows above). The glyph and the word "suppressed" in the name carry the state. The `accent.text` glyph on the selected row is the existing tinted-background row. Unselected suppressed rows use `text.tertiary` on the plain sidebar (4.90).
- **Rule for selected items.** Labels on a selected segment thumb or selected row use `text.primary` (secondary on the dark thumb is only 2.95:1). `accent.text` appears on a selected row or tool only as a glyph (3:1), never as label text.
- **Status is never color alone.** Pair status color with a glyph and words.

## 3. Typography

SF Pro through the system font stack (`.SystemUIFont`), no bundled fonts. Only the named steps below exist. Font-size literals, `text_size(...)`, and raw weights are forbidden outside the `cad_ui` token and style modules listed in ADR 0007 (`tokens`, `theme`; a lint test greps for them). All numeric readouts and fields use **tabular figures**: `tnum` through one shared `static TNUM: LazyLock<FontFeatures>` built as `FontFeatures(Arc::new(vec![("tnum".into(), 1)]))` (the gpui-pre 0.3.16 type is `FontFeatures(pub Arc<Vec<(String, u32)>>)`, so it can't be a `const`).

| step | size pt | line pt | weight | tracking | use |
|---|---|---|---|---|---|
| `caption` | 11 | 14 | 400 | +0.06 | Chips, units, tooltips' secondary line |
| `footnote` | 12 | 16 | 400 | 0 | Helper text, timeline labels |
| `body` | 13 | 18 | 400 | 0 | Default: rows, fields, buttons, menus |
| `body.emphasis` | 13 | 18 | 600 | 0 | Selected/primary labels, section headers |
| `title3` | 15 | 20 | 600 | -0.1 | Panel titles, dialog titles |
| `title2` | 17 | 22 | 600 | -0.2 | Empty-state titles, settings page titles |
| `title1` | 22 | 28 | 700 | -0.3 | Welcome and large empty states only |
| `mono.numeric` | 12 | 16 | 400 | 0 | Numeric readouts: SF Pro with `tnum` |

Rules: sentence case everywhere ("Add sketch", not "Add Sketch"), with one exception: macOS menu bar items use Title Case per the HIG ("Zoom to Fit", "Hide Sidebar"); all other UI copy, the command palette included, stays sentence case. Menu titles are derived from the registry titles (ADR 0008, task 2.31). Section headers use `body.emphasis` in `text.secondary`, not all caps. Minimum text is `caption` (11 pt). Truncate with an ellipsis in the middle for file names, at the end otherwise, and show the full text in a tooltip. macOS has no Dynamic Type, so sizes are fixed; layouts must not clip at the sizes in section 11.

## 4. Spacing, sizes, and layout metrics

4 pt grid. All gaps, paddings, and sizes come from this table (a test asserts every `size.*` is a multiple of 2 and every `space.*` a multiple of 4, except `space.0.5`; the same grid test also covers the layout metrics `toolbar.height`, `sidebar.width`, `inspector.width`, `timeline.height` and `icon.size` (every layout-metric token), matched by name or prefix so their min, max and variant values are included, and requires them to be multiples of 4).

| token | value (pt) | use |
|---|---|---|
| `space.0.5` | 2 | Icon-to-text hairline gaps |
| `space.1` | 4 | Tight gaps inside controls |
| `space.2` | 8 | Default gap between related items |
| `space.3` | 12 | Padding in rows, popovers |
| `space.4` | 16 | Panel padding |
| `space.6` | 24 | Section separation |
| `space.8` | 32 | Empty-state spacing |
| `size.control.mini` | 20 | Chips, inline tags |
| `size.control.small` | 24 | Dense rows, small buttons |
| `size.control.regular` | 28 | **Default control height and minimum hit target** |
| `size.control.large` | 32 | Primary dialog buttons, command palette field |
| `toolbar.height` | 52 | Title/toolbar band |
| `sidebar.width` | 240 | Default (min 200, max 360) |
| `inspector.width` | 280 | Default (min 240, max 400) |
| `timeline.height` | 96 | Default (min 64, collapsed 28) |
| `window.min` | 960x600 | Minimum window size |
| `title.width.max` | 360 | Document title truncates beyond this width |
| `icon.size` | 16 | Glyph size everywhere, the toolbar included |
| `focus.ring` | 2 | Ring width; offset 2 |

Hit targets: every interactive element is at least 28x28 pt, including icon-only buttons (a 16 pt glyph sits in a 28 pt box). Layout tests assert bounds. **Exceptions:** tree rows are 24 pt tall like a Finder list (full width, stacked without gaps), and their disclosure chevron is 16 pt wide and the full row height (Left and Right do the same from the keyboard).

## 5. Radius and shadows

Corners are plain rounded rectangles (GPUI 0.3.16 has only circular-arc corners; that is the design, not a fallback). Nested corners follow `inner = outer - padding`.

| token | pt | use |
|---|---|---|
| `radius.control` | 6 | Buttons, segmented control (track 7, thumb 5), rows |
| `radius.field` | 6 | Text and numeric fields |
| `radius.card` | 10 | Cards, chips, empty-state panels, inspector sections |
| `radius.popover` | 12 | Popover, menu, palette, toast |
| `radius.window` | 10 | Window content clipping (follows the OS window) |

Shadows are two layers (key plus ambient) tinted with `shadow.key` and `shadow.ambient`. Hairline `border.hairline` is drawn at width `1 / scale_factor` logical px (one physical pixel) and is added to overlays so they hold up in dark theme.

| token | key (y, blur) | ambient (y, blur) | use |
|---|---|---|---|
| `elevation.1` | 1, 2 | 0, 1 | Segmented thumb, chips, raised cards |
| `elevation.2` | 4, 12 | 1, 3 | Popover, menu, tooltip, toast |
| `elevation.3` | 12, 32 | 2, 6 | Command palette, sheets, dialogs |

## 6. Materials and transparency

Decision: **whole-window blur** (`WindowBackgroundAppearance::Blurred`, an `NSVisualEffectView` with material `UnderWindowBackground`) with translucent tokens on the sidebar and toolbar only. All other regions are opaque. No per-region `NSVisualEffectView`.

- `surface.sidebar` and `surface.toolbar` are tinted translucent fills (about 88% and 90% in light, 92% in dark). They sit over the blurred backdrop, so the sidebar reads as a frosted material.
- **Automatic opaque fallback.** The app uses `surface.sidebar.opaque` and `surface.toolbar.opaque` (and switches the window from Blurred to Opaque) when any of these is true: macOS **Reduce Transparency** is on; blur is unsupported or fails to initialize; the app runs under a golden/test hook. Mechanism: `cad-app` reads `NSWorkspace.accessibilityDisplayShouldReduceTransparency`, observes `NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification`, passes a `Material` value (`Translucent | Opaque`) to `cad-ui`, and sets the window background. No ancestor element may paint an opaque fill behind a translucent region. The opaque twins are designed to look finished on their own: they must pass the blind look without blur.
- Goldens always render the opaque twins, because the backdrop is otherwise machine-dependent. A separate non-golden screenshot is used for ui-designer review of the blurred look.
- Window inactive state: surfaces keep their tokens; text and glyphs drop to `text.secondary` for window-title chrome only (standard macOS behavior). Do not invent an inactive palette.
- The seam between the translucent toolbar and sidebar is a 1 px `border.hairline`.
- **[spike]** R1: confirm the blurred window looks right under a translucent sidebar and that the `NativeView` viewport (a `CAMetalLayer`) is opaque and unaffected.

**R1 result (task 2.11, 2026-12-14): GO for real blur, with one tuning item.** Evidence: `SELFTEST` asserts an `NSVisualEffectView` in the window tree when translucent, and none plus `window.isOpaque == true` when Reduce Transparency is forced; the viewport keeps rendering through both switches; the OS notification path is exercised by posting `NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification`. Window-server captures of the real app (via `spikes/ui/tools/shot.sh`) in light and dark, translucent versus opaque:
- Dark: the frosted sidebar and toolbar read clearly as a macOS sidebar material (lighter, desktop-tinted, softly graded versus the opaque viewport). Light: translucent is close to its opaque twin; the difference is subtle, which is correct for a light sidebar.
- No artifacts at the viewport edge: the `CAMetalLayer` is opaque and its left edge meets the sidebar at the 1 px separator with no halo, gap, or bleed-through; the rounded window corners are intact.
- Tuning item (RESOLVED in task 2.13: dark `surface.sidebar` is now `#1E1F23EB` and `surface.toolbar` `#232428EB`; re-captured, translucent reads `#2B2C2F` / `#2F3034` against opaque `#2A2B2F` / `#2E2F33` on the test wallpaper; all contrast pairs in 2.5 re-verified; light is unchanged). Original finding: in dark the translucent sidebar renders noticeably lighter (about `#424246` over this wallpaper) than `surface.sidebar.opaque` (`#2A2B2F`), so the two do not yet look the same as section 2.3 requires. Over a bright wallpaper the gap grows. Raise the dark `surface.sidebar` and `surface.toolbar` alpha (try `D1` to `E8`) or darken the tint, then re-capture; the backdrop is machine- and wallpaper-dependent, so judge on at least one light and one dark wallpaper. The conditional 2.40 `NativeView` spike is not triggered by this check.
- Implementation facts: GPUI's `Blurred` adds one window-wide `NSVisualEffectView` (material `UnderWindowBackground`) below the content; `gpui-component`'s `Root` paints `theme.colors.background` over the whole window, so `cad-app` sets that color transparent while translucent (and to `surface.window` when opaque). Any future ancestor fill behind the sidebar or toolbar would silently disable the blur.

## 7. Motion

| token | value | use |
|---|---|---|
| `motion.fast` | 120 ms | Hover and pressed washes, tooltips appearing, focus ring |
| `motion.base` | 180 ms | Selection thumb slide, popover and toast in/out, disclosure |
| `motion.slow` | 250 ms | Panel collapse/expand, sheet |
| `ease.out` | cubic-bezier(0.2, 0, 0, 1) | Default (things appearing, moving into place) |
| `ease.in-out` | cubic-bezier(0.4, 0, 0.2, 1) | Panel resize and collapse |

**As built (Phase 2):** the slides and fades use a cubic ease-out, not these exact bezier curves. Panel collapse, the hover fade and the chevron rotation are instant. A shared easing in `motion.rs` and those three animations are owed.

What animates: hover/pressed fade, segmented thumb slide, popover/menu/toast appear and disappear (fade plus 4 pt rise), panel collapse, disclosure chevron. What must not: text, the viewport camera except explicit view changes, layout on window resize, anything while a user is typing in a field. Toast and tooltip exits use `motion.fast`.

**Reduce Motion** (`NSWorkspace.accessibilityDisplayShouldReduceMotion`, observed live): **every animation, fades included, becomes instant**, and the viewport auto-orbit stops. `cad-app` reads the OS setting and calls `App::set_reduce_motion`. A test hook overrides the setting.

## 8. Iconography

One icon family: **Lucide** (already shipped via `gpui-kit-assets`, ISC), rendered at 16 pt everywhere, the toolbar included, with its native 2-unit stroke on the 24 grid (about 1.33 pt at 16 pt; no stroke tuning), drawn in `text.secondary` at rest, `text.primary` on hover, `accent.text` when selected, `text.disabled` when disabled. Custom SVGs on the same 24 grid and 2-unit stroke for CAD-specific glyphs: sketch, extrude, revolve, fillet, chamfer, hole, mirror (owned by ui-designer; license goes in ADR 0006). They load through a `cad-ui` `AssetSource` that serves ours first and falls back to `gpui_kit_assets::Assets`; never register `AllAssets` (about 1 MiB more). SF Symbols are not used (not redistributable outside Apple platforms, not loadable as SVG in GPUI). Names: `icon.<noun-or-verb>`. Every icon-only control has a tooltip and an accessibility label (same text). Icons are never the only carrier of meaning in a status.

## 9. State matrix (applies to every interactive component)

A missing required state is a **review blocker**. "n/a" must be justified in the component entry.

| state | visual rule |
|---|---|
| default | Resting tokens |
| hover | `control.hover` wash, fade `motion.fast`. No hover on touch-less disabled controls |
| pressed | `control.pressed` wash (fills: `accent.pressed`), no scale |
| focus | 2 pt `border.focus` ring. Text and numeric fields show it on any focus; every other control only for keyboard focus. Implementation: GPUI has no outline-offset, so the ring is an absolutely positioned overlay, 2 pt thick, inset -4 pt from the control box (so a 2 pt gap shows), radius = control radius + 4 (the ring's outer edge, concentric with the control; its inner edge is then control radius + 2). Containers that hold focusable controls must not clip a 4 pt margin. gpui-component's own ring is disabled (`Theme::focus_ring = false`, `Theme::ring = border.focus`) |
| selected / checked | Segments: `control.selected` thumb. Rows: `accent.subtle` plus `text.primary`. Toggles: `accent.default` fill |
| disabled | `text.disabled`, `control.disabled`, no hover or pointer cursor, still exposed to VoiceOver as dimmed with the reason in help text |
| loading | Inline 16 pt indeterminate spinner (static if Reduce Motion), control keeps its size |
| error | `status.danger` text and glyph plus a message; fields also use a `status.danger` outline |

Components list these states in section 10. Golden tests cover default, hover, pressed, focus, selected, and disabled for each component in both themes using a forced-state debug override (not real pointer input).

## 10. Component catalog

Each entry: anatomy, tokens, states (beyond the section 9 baseline), keyboard, and accessibility (role and label rule). View models and events follow ADR 0007; components emit events and never read the document.

### 10.1 Window shell and title bar
- **Anatomy:** native traffic lights, integrated title/toolbar band (`toolbar.height`), then sidebar, viewport, inspector, timeline. The title is the real document name (leading, `body.emphasis`, `space.4` after the traffic lights, truncated at `title.width.max`) with an edited dot; "Untitled" when new. The traffic lights sit at x 18, y 19 and take 78 pt from the leading edge; in native full screen they are gone and that space is not reserved. A press on empty band space or the title drags the window (double-click zooms); a press on a tool does not.
- **Tokens:** `surface.toolbar`, `border.hairline`, `text.primary`.
- **States:** active and inactive window; full screen.
- **Keyboard:** standard window shortcuts (cmd-W, cmd-M, ctrl-cmd-F).
- **A11y:** window labelled with the document name; main regions are landmarks with the labels in section 11.

### 10.2 Toolbar
- **Anatomy:** left: sidebar toggle; center: tool groups (select, sketch, extrude, ...) as icon buttons with 8 pt gaps and 24 pt between groups; right: undo/redo, command palette, inspector toggle. Items overflow into a "More" menu under `window.min`.
- **Tokens:** `surface.toolbar`, `text.secondary`, `control.hover`, `accent.text` (selected tool), `accent.subtle` under the selected tool.
- **States:** the selected tool shows `accent.text` glyph over `accent.subtle` (3:1+ in both themes, measured section 2.5).
- **Keyboard:** the toolbar is one Tab stop (roving focus: the first enabled button, then the one last used or clicked). Left and Right move to the previous or next enabled item in visual order, skipping dimmed ones, without wrapping at either end; Tab and Shift-Tab leave the toolbar. Space/Return activates; each item shows its shortcut in the tooltip. A mouse click on a toolbar button does **not** take keyboard focus (as in macOS toolbars), so the shortcuts of whatever had focus, the viewport above all, keep working; the click does move the toolbar's Tab stop to that button. If the button holding the stop (and focus) becomes unavailable, the stop and focus pass to the next enabled button, or the first. **The appearance control (segmented control, section 10.4) is one entry in this order**, between the modeling group and the View group: Right (or Left) from the neighbouring button lands on its *selected* segment; inside it the arrows change the selection (selection follows focus); Right on the last segment or Left on the first hands focus to the neighbouring toolbar button (no wrap). A radio group is one Tab stop, so Tab and Shift-Tab leave it like any other toolbar entry. **Spacing:** groups are `space.6` apart; a tinted control (the segmented track) gets `space.8` to its neighbour, because its fill makes `space.6` read as tight. The sidebar and inspector toggles are selectable buttons: selected while their panel is on screen, and they expose that state as "selected"; plain command buttons expose no selected state.
- **Not built yet:** undo/redo and the "More" overflow menu (with the document), and tooltips on keyboard focus (early Phase 3; today they appear on hover only).
- **As built (2.39):** a divider with `space.6` on each side separates the sidebar toggle from the tools, and the tools from Export.
- **A11y:** role toolbar, labelled "Tools"; each item a button with a name from the command title, toggle state exposed as "selected".

### 10.3 Button
- Variants: **primary** (`accent.default` fill, `text.on-accent`), **secondary** (`control.fill`, `text.primary`), **ghost/icon** (transparent, `control.hover`), **destructive** (secondary with `status.danger` text; the confirm dialog uses a primary-style danger only if no safer default exists).
- Height `size.control.regular` (large in dialogs), `radius.control`, `body.emphasis` for primary. One primary button per view.
- **Keyboard:** Tab focus with ring; Space/Return activate; Return triggers the default button in dialogs; Escape the cancel button.
- **A11y:** role button; label is visible text, or the tooltip text for icon-only; busy state announced.

### 10.4 Segmented control
- **Anatomy:** track (`control.fill`, radius 7) and a thumb (`control.selected`, `elevation.1`, radius 5) that slides `motion.base` ease-out; labels `body` with `text.primary` on the selected segment and `text.secondary` otherwise. Used for Theme (System/Light/Dark), view modes, and sketch/3D toggles.
- **States:** per-segment hover/pressed/disabled; whole-control disabled; focus ring around the whole control.
- **Keyboard:** one Tab stop (the selected segment; the first enabled one if that is dimmed); Left/Right (and Up/Down) move to the next enabled segment and select it; Home/End jump to the first or last enabled one. No wrapping. Selection follows focus, so each change emits one `on_change`. Inside a toolbar Left on the first segment and Right on the last hand focus to the neighbouring button (section 10.2). A click focuses the segment, except inside a toolbar, where (as for toolbar buttons) it only moves the toolbar's Tab stop.
- **Content and layout:** a segment shows a glyph (its label is the tooltip and the accessibility name) or a text label; all segments of a control share the width of the widest, minimum 28 pt, so the thumb is a plain fraction of the track. The focus ring goes around the whole track (radius 7 + `space.1`).
- **Thumb:** `control.selected`, radius 5. Light: opaque white with `elevation.1`. Dark: 18 % white with **no shadow** (a shadow is painted under the whole box and would darken a translucent fill below the track; the lift over the track separates it). It slides for `motion.base` ease-out (cubic), from `cad_ui::motion`, so it jumps at once under Reduce Motion.
- **Contrast (measured by `segmented_contrast_pairs`, task 2.22, over `surface.toolbar.opaque`, `.raised`, `.window` and `.inspector`):** `text.primary` on the thumb over the track 16.8 light / 5.6 dark worst (4.5 needed); the resting `text.secondary` label on the track 7.8 light / 5.1 dark worst (4.5 needed). **The thumb against the track is under 3:1** (light 1.14 to 1.24, dark 1.71 to 1.78), so the thumb alone does not carry the selected state: the selected label's contrast (`text.primary` against `text.secondary` on the others) and the thumb lift together do, as in `NSSegmentedControl`. Tested floor 1.1:1 for the lift. A pressed unselected segment differs from the thumb by at least 1.19:1 (dark worst).
- **Dimmed:** a segment or the whole control uses `text.disabled`; a dimmed whole control keeps its thumb at 60 % opacity with no shadow.
- **A11y extras:** the group is horizontal and each radio reports its position and the set size.
- **API (`cad_ui::segmented`):** `SegmentedControl::new(id, label, segments, selected, colors)` with `.on_change(|index, window, cx|)`, `.disabled(bool)`, `.nav(&ToolbarNav)`; `Segment::icon(glyph, label)` / `Segment::text(label)`, `.disabled(bool)`. Controlled: the owner stores the index. Forced states: the control `id` (focus, disabled) and segment `"{id}-{i}"` (hover, pressed, disabled).
- **A11y:** radio-group semantics; each segment is a radio with "selected" state; if the tree cannot expose it, the label carries it ("Light, selected") **[spike R3]**.

### 10.5 Sidebar (history and bodies)
- **Anatomy:** `surface.sidebar` material and one section header, "Parts" (`body.emphasis`, `text.secondary`), whose text lines up with the icons of the top-level rows (32 pt from the edge). The folder rows ("Sketches", "Bodies") are the sub-sections, each with a disclosure chevron. Rows are `size.control.small` tall (24) at 16 pt indent per level (8 pt was narrower than the 16 pt chevron slot, so levels did not read), then a 16 pt chevron slot (leaves keep it empty so icons align), a 16 pt icon, a `body` label that truncates at the end, and a trailing state glyph. Row states, each carried by a glyph and by words, never colour alone: ok; suppressed (`text.tertiary` label and icon, or `text.secondary` when selected (section 2.5); slashed-eye glyph, "suppressed" in the accessible name); error (warning-triangle glyph in `status.danger`, accessible name "failed to build", the message as description and tooltip); AI-made (sparkles glyph in `text.secondary`, not the accent, so it doesn't compete with the selected row's glyph; accessible name "made by Claude", tooltip "Made by Claude"). The chevron swaps glyphs instantly; the `motion.base` rotation is owed.
- **Selection:** `accent.subtle` background with `radius.control`, 4 pt inset from the edges.
- **States:** hover, pressed, selected, disabled/suppressed, renaming (inline text field), drop target. There is no separate focused-row ring: the cursor is the selected row and the region ring shows keyboard focus (see Keyboard). The selection keeps its accent tint when the sidebar loses focus (deliberate: macOS greys it, but here the selection is shared with the viewport and inspector and must stay visible while they have focus). A label that may be truncated shows its full name in a tooltip.
- **Keyboard:** the tree is one Tab stop (the sidebar region). With focus there, Up/Down move the selection, Shift extends it, Home/End jump, Left collapses an expanded row or moves to the parent, Right expands a collapsed row or moves to the first child. Return rename, Space toggle visibility, Delete remove (with undo) and type-ahead are **not built**; they arrive with the document. The cursor is the primary selected row, so there is no separate row focus ring; the region ring shows keyboard focus. Click selects on press, Shift-click extends from the anchor, Command-click toggles, the chevron toggles without selecting.
- **A11y:** role tree named "Parts and features"; each row a tree item with level, expanded and selected state set natively and repeated in the name (`"Bodies, expanded, level 1"`), because macOS does not expose level or expanded. The primary row is the active descendant. An error row's name says "failed to build" and its description holds the message.

### 10.6 Inspector panel
- **Anatomy:** opaque `surface.inspector`, `space.4` padding, sections with a `body.emphasis` header and disclosure; rows are label (left, `text.secondary`, `body`) and value (right). Advanced sections collapsed by default.
- **Tokens:** `surface.inspector`, `border.hairline` between sections, `radius.card` for grouped rows on `surface.raised`.
- **States:** empty (nothing selected, section 12), multi-selection ("Mixed" value), read-only, loading.
- **Keyboard:** Tab moves value to value; Return commits; Escape reverts.
- **A11y:** role group per section labelled with its header; each row's field is labelled by its row label.
- **As built (2.26):** `cad_ui::inspector::InspectorPanel` (an entity that keeps one `NumberField` per numeric row) with reusable `RowFrame` rows. Section header `body.emphasis` in `text.primary`, `border.hairline` and `space.3` above every section after the first; labels of every row line up with the number fields' labels (`1 + space.2` inset). A number field row leaves `space.1` plus one `caption` line (18 pt, `ROW_RESERVE`) free below its field (the floating hint lives there, measured inside it by a test); switch and choice rows leave the same; rows that can't be edited (static text, read-only numbers) end with `space.1` (`FACT_GAP`), so facts read as a tight list (2.39). A failed feature shows why in a `surface.raised` card (`status.danger` hairline and glyph, `radius.card`) above its sections, even when it has no rows (2.39). An inline row's value is at most 144 pt wide (`INLINE_VALUE_MAX_WIDTH`) and the label takes the rest (about 40 % at the default width) and ends with an ellipsis. Rows by value: number (`NumberField`, read-only rows have no box at rest), switch (label left, switch right), choice (label above, a full-width segmented control below; options share the width and are cut with an ellipsis if too long, so choices beyond three short options wait for the menu, 2.28), text (static, `text.primary`, `text.tertiary` when read-only; renaming stays in the tree). An unusable value (NaN, a choice with no options) reads "Unavailable". The panel is controlled: it emits `InspectorEvent`s and shows the model it is given. `InspectorEvent::PreviewEnd { key }` ends a scrub preview explicitly (cancel, a scrub back at its start, a vanished or rebuilt row); consumers never infer it from values. A field that goes away (row vanished, or rebuilt with new limits or label) is settled first: typed valid text becomes one `Commit` (a kind change drops it), so nothing typed is lost. **Not yet:** disclosure for advanced sections (the model has no flag), editable text rows.

### 10.7 Numeric field with units and scrubbing
- **Anatomy:** label (scrub handle), value in `mono.numeric` with `tnum`, unit suffix `mm` or `deg` in `text.secondary`, optional stepper chevrons on hover. `surface.input` fill, `border.control` outline, `radius.field`, height `size.control.regular`.
- **Behavior:** typing accepts a number with or without the unit (`12.5`, `12.5mm`); millimeters only in Phase 2 (inches later via a setting, same data). Display up to 3 decimals, trailing zeros trimmed. Scrub: horizontal drag on the label changes the value; the cursor hides while dragging; Shift is fine (0.1x), Option is coarse (10x); the value updates live and commits as **one undo step** on release. Return or blur commits; Escape reverts. Up/Down arrows step (Shift 0.1x, Option 10x). Out-of-range values clamp with a brief `status.warning` hint.
- **States:** default, hover, focused (ring plus caret), scrubbing (`accent.text` label), invalid (`status.danger` outline plus message "Enter a number between 0.1 and 500 mm"), read-only, disabled, mixed.
- **As built (2.25):** the label column is 72 pt wide (ellipsis beyond), the value is right-aligned next to the unit, and a message (invalid in `status.danger` and in flow; hint in `status.warning` floating, see below; `caption`, a live region) sits `space.1` under the field and fades in for `motion.fast`. Tab selects the whole value and a click places the caret; Escape with nothing to revert is passed on. Where the host cannot hide the pointer the resize cursor shows instead (ADR 0007 "As built (task 2.25)").
- **As built (2.25), review notes:** a transient `status.warning` hint floats under the field (absolute, no layout shift); the owner leaves `space.1` plus one caption line free below the field and must not clip it. The persistent invalid message stays in flow and is also the SpinButton's description ("Invalid. ..."; this GPUI has no `aria_invalid`). **Return and blur differ on purpose:** Return on invalid text keeps the text and shows the invalid state so it can be fixed; blur has nowhere to keep it, so it reverts and flashes the reason. A scrub starts after 3 pt of travel (`SCRUB_THRESHOLD`); typing still open is committed or reverted first. Window deactivation, Escape, or the field becoming disabled or read-only ends a scrub without a commit. **Stepper chevrons on hover are deliberately deferred** (spec says optional; arrows and scrubbing cover the need). Click focuses with a caret; Tab selects all. The engine's `AddCursorAbove` and `AddCursorBelow` actions (Cmd-Option arrows) are captured and do nothing.
- **As built (2.26 review):** an editable field rests on `border.hairline` (its `surface.input` fill marks it as editable), takes `border.control` on hover, scrub and focus (plus the ring on focus); a read-only field has no fill, and no outline until it is focused (hairline plus ring), so it doesn't look editable but its value can still be copied (2.39); invalid is `status.danger`. The hint and message lines are `caption` with a 14 pt line height.
- **A11y:** role spin button or text field with the label, the value with its unit spoken ("40 millimeters"), range, and increment/decrement actions. If `NumberInput` cannot label its inner field, we write our own `NumberField` (no fork) **[spike R3]**.

### 10.8 Text field and switch
- **Text field:** same chrome as the numeric field; placeholder in `text.tertiary`; clear button when non-empty; error text below in `status.danger` `footnote`.
- **Switch:** 38x22 pt in a 28 pt tall hit box, track `control.fill` off / `accent.default` on, white thumb with `elevation.1`; slide `motion.base`. Label sits left in `body`, switch right. Space toggles; role switch with checked state.
- **As built (2.26):** `cad_ui::switch::Switch`, our own (the stock one has no toggled state or name on its node and its own theme keys). The off track also gets a 1 px `border.control` outline, because `control.fill` alone is about 1.1:1 against the panel; on has `accent.default` (hover `accent.hover`, pressed `accent.pressed`). One Tab stop, Space or Return toggles, the click focuses it, the ring shows for keyboard focus only. A dimmed switch uses `control.disabled` (on: 40 % accent) with a 60 % white thumb in both states and no shadow and its description reads "Read-only" (this GPUI has no disabled state on a node).

### 10.9 Popover, menu, context menu, tooltip
- **Anatomy:** `surface.overlay`, `radius.popover`, `elevation.2`, 1 px `border.hairline`, `space.3` padding; menu rows `size.control.regular` tall with a shortcut in `text.secondary` aligned right. Appear: fade plus 4 pt rise `motion.base`, 8 pt from the anchor.
- **Tooltip:** `surface.overlay`, `caption` text, shows after 500 ms hover or on keyboard focus, hides on press; includes the shortcut in `text.secondary`.
- **Keyboard:** Escape closes and returns focus to the trigger; Up/Down move in menus; Return activates; type-ahead; Tab does not leave a menu.
- **A11y:** menu and menu item roles; popovers are dialogs/popups labelled by their trigger; tooltip text is the accessible description.
- **As built (2.28):** `cad_ui::popover::Popover` and `cad_ui::menu::ContextMenu`, our own (gpui-component's use their own theme keys and can't explain a dimmed item). Both cover the window with a clear layer, so a press outside only closes them; both stay `space.2` inside the window. Popover: `space.3` padding, 8 pt below its trigger or above when there is no room, closes on Escape (a field inside reverts first), on a press outside, or when focus moves elsewhere in the window (it stays open while the user is in another app); focus returns to the trigger unless the user moved it. Menu: `space.1` padding, 200 to 320 pt wide, 28 pt items with `radius.control` (tighter than section 5's nesting rule, so the highlight matches selected rows), a hairline between groups, the highlighted item on `accent.subtle` (`text.primary` stays, as for selected rows), dimmed items in `text.disabled` with the reason as their description. Arrows skip dimmed items and wrap; Home, End, type-ahead, Return and Space work; Tab does nothing. It also closes when the window loses focus.
- **Sidebar row menus:** right-click, control-click or Shift-F10 on the primary row. A row outside the selection is selected first, as in Finder. Items are registry commands: Sketch has Extrude and Revolve; Body has Fillet and the exports; Origin and planes have New sketch; every row has Zoom to fit and Show or Hide inspector (panel toggles name the outcome, as in the menu bar). Delete, Rename and Suppress join when the document exists (Phase 5).

### 10.10 Toast
- **Anatomy:** bottom-center in the viewport area (the stack sits `space.4` above the bottom edge of the viewport rectangle, above the native view), 360 pt wide, `surface.overlay`, `radius.popover`, `elevation.2`, 1 px `border.hairline`, `space.3` padding. A 16 pt glyph in the status color, a different shape per kind (circled i, circled check, warning triangle, octagon with a cross), then the `body` message, an optional single action ("Undo", "Show details") in `accent.text` below it, and a close button ("Dismiss", 28 pt target, 16 pt cross; its description is the message). Both buttons are 28 pt tall; neither has a disabled state. With an action, the gap under the action equals the gap above the message.
- **Queue:** at most 3 on screen, **oldest on top, newest at the bottom**; the stack grows upward. The rest wait (max 8 in all) ordered by severity: a waiting error goes ahead of waiting info, success and warning (equal severity keeps posting order), and a toast on screen is never displaced. When the queue is full the least severe waiting toast goes (the oldest among equals), so Info goes before Error; a new toast milder than everything waiting is itself dropped. The same message (kind and text) posted again does not stack: the one toast stays, its time restarts, and its live region is announced again so a repeated error is not silent. A toast with an action is never merged (two "Undo"s are two different things to undo). A waiting toast's timer starts when it comes on screen.
- **Time:** auto-dismiss after 5 s; errors persist until dismissed. Hovering a toast, or keyboard focus inside it, pauses the timer, and leaving or blurring restarts the **full** 5 s.
- **Motion:** in = fade plus 4 pt rise over `motion.base`; out = fade over `motion.fast` (exits are quicker than entrances), the leaving card keeps its slot until it is gone. Both instant under Reduce Motion.
- **Pointer:** a card occludes the pointer: a press or scroll on a toast never reaches the viewport behind it, and a press on a toast button does not move keyboard focus. The empty part of the overlay passes events through. A future bottom-edge viewport chip (view cube hints, units readout) must reserve space for the stack rather than sit under it.
- **States:** info, success, warning, error; with/without action; hover pauses dismissal.
- **A11y:** announced through a live region (polite; errors assertive); not focus-stealing; the buttons are Tab stops while the toast is visible (they come last in the Tab order) and are reachable from the palette ("Show last message", task 2.30 or later). When a toast that holds focus goes, focus returns to what had it before, or to the viewport. The stack is a group named "Notifications"; the glyph is an image named for the kind; a fading card has no roles.

### 10.11 Command palette (cmd-K)
- **Anatomy:** centered `surface.overlay` panel, 560 pt wide, `radius.popover`, `elevation.3`, search field (`size.control.large`) over a result list of rows with icon, title, optional category in `text.secondary`, and shortcut as a `kbd` chip. Backdrop is `surface.scrim`. Appears with fade and 4 pt rise `motion.base`.
- **Behavior:** fuzzy ranking over the command registry (ADR 0008); unavailable commands are shown dimmed with the reason ("Available in a later version"); recent commands first when the query is empty (not built in Phase 2: the interim order is by usefulness, View panels and Zoom to fit first, then Appearance, Window, Edit, App, and the not-yet-built modeling commands last, so the first highlighted row is a command a beginner wants; ties keep registry order); empty results show "No commands match". A row that can run shows its group in an 88 pt right-aligned column and its shortcut chip in a 72 pt right-aligned column, so both line up down the list; a dimmed row shows its reason (`caption`, `text.tertiary`, at most 200 pt wide) at the trailing edge and is skipped by the arrows. The query text starts at the same x as the row titles. The shortcut text ("⌘K") is also a search keyword. Help > Keyboard Shortcuts opening the palette is interim: a dedicated shortcuts sheet may replace it, and the palette leaves that command and the palette command itself out of its rows. The shortcut chip is `control.fill` with `footnote` text. The query is `body`; the panel sits 80 pt below the top of the window.
- **Keyboard:** cmd-K opens and toggles; Up/Down move the highlight; Return runs; Escape closes and restores focus; cmd-1..9 optional later.
- **As built (2.39):** the list shows at most 8 whole rows and then scrolls; no row is cut. When more rows exist, a 4 pt `border.control` thumb shows in the right inset.
- **A11y:** combobox plus listbox pattern; the highlighted row is announced with its title, category, and shortcut; the result count and the highlighted command are announced through a polite live region (GPUI can't report an active descendant outside the focused node's subtree).

### 10.12 Settings window
- Separate window opened by cmd-comma, Phase 2 scope: **Appearance** only (Theme: System, Light, Dark as a segmented control with a live preview; no accent option; Units shows "Millimeters" as fixed text). Page uses `surface.window` and groups on `surface.raised`; no visible page title (the window is titled "Settings").
- **Keyboard:** Tab through controls; cmd-W closes. **A11y:** window labelled "Settings", groups labelled.
- **As built (2.34):** `cad_ui::settings::SettingsView`, own rows (gpui-component's `setting` pages bring a sidebar, a search field, their own theme keys and no a11y roles, so they were not used). One page with no sidebar. The window is already titled "Settings", so the page has no visible heading and no section label; "Appearance" is the accessible name of the page's group (VoiceOver), and the first card starts at `space.6`. Window: titled "Settings", 480 x 164 pt content (AppKit adds 1 pt; the height is the layout's natural height rounded up to the 4 pt grid, a test keeps them in step), standard title bar whose native appearance follows the theme choice, not resizable or minimizable, opaque, centred on the main window's display. Page: `space.6` padding, a `surface.raised` card (radius.card) of 52 pt rows (`size.control.regular` + 2 x `space.3`, label left in `body`, control right, `border.hairline` between, `space.4` side padding), the Theme row 60 pt with a help line under its label (`footnote` in `text.secondary`, `space.0.5` below: "System follows your Mac.", exposed as a label). Rows: Theme (segmented control System / Light / Dark, accessible name "Theme") and Units ("Millimeters", read-only, read as "Units, Millimeters"). The system choice is called "System" everywhere (menu, palette, toolbar tooltip, this page). Tab reaches the Theme control (one stop), arrows change it and apply at once. A pick runs the `app.theme_*` command, so the menu check mark, the toolbar and the saved setting follow. No gpui-component `Root` (it would enable Edit > Copy with no text field); the page handles Tab itself.

### 10.13 Bottom timeline (placeholder strip)
- A `surface.inspector` strip showing "Timeline" with a muted empty state until Phase 4. Collapsible; collapsed height `28`. Becomes the feature-order strip later (steps as 24 pt chips).
- **A11y:** region labelled "Timeline".
- **As built (2.27):** `cad_ui::timeline::Timeline`, display only until Phase 5 (chips take no clicks and are not Tab stops). Chips are `size.control.small` tall, `control.fill`, `radius.control`, `space.1` apart: a 16 pt type glyph, the label in `footnote` (cut at 160 pt, whole in the tooltip), and the sidebar's trailing state glyph (warning triangle, sparkles, slashed eye), so no state is colour alone. The rollback cursor is a 2 pt `border.focus` bar the height of a chip, shown at the end too; steps after it use `text.tertiary` and read "rolled back". The strip scrolls sideways and brings the cursor into view when it moves. Role List named "Features" with ListItem steps ("Fillet 1, failed to build"; the error text is the description).

### 10.14 Empty-state panel, viewport chip, and dialogs
- **Empty state:** icon (32 pt, `text.tertiary`), `title2` title, `body` `text.secondary` one-line help, optional primary button. Centered, `space.8` gaps. Used in the sidebar, inspector, and an empty viewport.
- **Viewport chip:** opaque overlay such as the grid/units readout: `surface.overlay`, `caption` text, `radius.card`, `elevation.1`. Not interactive unless it holds a button, in which case it follows 10.3.
- **Dialog and sheet:** `surface.overlay`, `radius.popover`, `elevation.3`, max 400 pt wide, `title3` title, `body` message, buttons right-aligned with the default on the right; destructive actions name their effect ("Delete sketch"). Used rarely; prefer undo over confirmation.

## 11. Layout

Four regions in one window: left **sidebar**, center **viewport**, right **inspector**, bottom **timeline** (under the viewport, between the sidebar and inspector). The toolbar spans the top.

- **Minimum window:** 960x600. At min size the sidebar and inspector shrink toward their minimums (200 and 240) only as far as needed to keep the viewport at least 480 wide; timeline collapsed by default under 700 pt height. No element overlaps (layout test asserts non-intersecting bounds).
- **Collapse rules:** below 1100 pt width the inspector collapses first; below 1000 the sidebar collapses to hidden; both reopen from the toolbar toggles and the shortcuts in section 13. The sidebar and inspector minimums above are the widths used when the user reopens a panel; the collapse rules fire as the window shrinks toward the 960 minimum. Collapsing animates `motion.slow` ease-in-out and restores the previous sizes. Panel visibility and sizes persist in settings (one panels struct, ADR 0009), not per window.
- **Resizing:** drag handles are 1 px hairlines with an 8 pt hit area; double-click resets the default width; cursor changes to resize.
- **Focus order:** toolbar, sidebar, viewport, inspector, timeline. F6 / shift-F6 cycle regions; Tab moves within a region. A synthetic Tab test asserts the order.
- **Accessible names (landmarks):** "Toolbar", "Sidebar", "Viewport", "Inspector", "Timeline".
- **Viewport:** full-bleed, never covered by chrome except the chip overlays; its background is `surface.viewport` and changes with the theme in the same frame.

## 12. Empty, error, and loading patterns

Tone: short, plain words, active voice, no jargon (say "shape" or "part" before "body" when a beginner is likely to read it, and "undo" not "revert"). Say what happened, then what to do. No blame, no exclamation marks, no raw error codes in the main text.

| situation | where | copy |
|---|---|---|
| Nothing in the model yet | Sidebar | "No parts yet" / "Sketch a shape to get started." |
| Nothing selected | Inspector | "No selection" / "Select a feature to see its properties." (task 2.26: the plan's "Select something to see its properties" and the earlier "Select a shape or a feature to see its settings" were both replaced after UI review: it names what can be selected, uses the Phase 2 word "feature" and fits on one line at 280 pt; the title stays) |
| No commands match | Palette | "No commands match" |
| The 3D view failed to start | Viewport | "The 3D view couldn't start. Quit cadApp and open it again." (the reason goes to stderr, which only a terminal launch shows; a real log is owed) |
| Build failed | Toast and the failed row | "Couldn't build Extrude 1. The sketch isn't closed." (row shows `status.danger` glyph; details in the inspector) |
| Build failed, cause unknown (generic fallback, task 2.29) | Toast (error) | "Couldn't build your part." A second sentence ("Your last change was not applied." or similar) waits until undo exists (Phase 5). The specific rows above replace it once a feature can say why. |
| Invalid number | Field | "Enter a number between 0.1 and 500 mm" |
| Settings file unreadable | Toast | "Your settings file was damaged, so cadApp started with default settings." (If the damaged file could not be set aside as `settings.json.bad`, the toast says: "Your settings file was damaged, so cadApp started with default settings. It will be replaced when you change a setting." This wording is owned by ADR 0009.) |
| Settings from a newer version | Toast (info) | "Your settings were saved by a newer version of cadApp. Changes you make now won't be saved." |
| Settings could not be saved | Toast (error, once until a save succeeds) | "cadApp couldn't save your settings. Changes will last until you quit." |
| Feature not built yet | Palette, menus | Item dimmed; help text "Available in a later version" |
| Text-editing command with no text field focused (cut, copy, paste, select all, undo, redo) | Palette, menus | Item dimmed; help text "Select a text field first" |

Loading: an inline 16 pt spinner for operations over 300 ms and a skeleton row (`gpui-component` `skeleton`, tinted `control.fill`) for lists; nothing blocks the window. **Not built in Phase 2**, which has no operation meant to take that long; it is due before the first slow one (Phase 4).

## 13. Accessibility

- **Contrast:** the table in 2.5, enforced by test; target WCAG AA in both themes.
- **Keyboard:** everything reachable and operable without a pointer. Visible focus ring on every focusable element (3:1 against its surface, measured). No keyboard traps; Escape always backs out one level.
- **VoiceOver:** every control has a role, a name, and a value or state. Icon-only controls have labels equal to their tooltip. Names are plain ("Extrude", not "icon.extrude"). Values include units ("40 millimeters"). Status changes use live regions. The whole tree must contain zero unlabeled nodes (a gate test walks `debug_a11y_tree_json()` and the `NSAccessibility` tree).
- **Motion:** Reduce Motion rule in section 7. **Transparency:** Reduce Transparency rule in section 6.
- **Color:** no state conveyed by color alone (status uses glyph plus words, selection uses tint plus weight/ring on focus).
- **Targets:** 28x28 pt minimum.
- **Known limits (to be filled by spike R3):** value/range for spin buttons, segmented selected state, expanded state, live-region support at the pins. Fallback: put the state in the label.

Keyboard map. The command registry (ADR 0008) is authoritative; menus, the palette, and tooltips show these same bindings. Bindings are in GPUI keystroke syntax. The first table has the same rows and values as ADR 0008's seed table. "none (global)" means a `KeyBinding` with no key context, so the binding also works when the Settings window is key. `Input` is gpui-component's text-input key context.

| CommandId | binding | key context |
|---|---|---|
| `app.command_palette` | `cmd-k` (View menu, first item) | none (global) |
| `app.settings` | `cmd-,` (native) | none (global) |
| `app.theme_system`, `app.theme_light`, `app.theme_dark` | none (View > Appearance menu with a check mark, palette, Settings window) | none (global) |
| `app.about` | none (App menu) | none (global) |
| `app.keyboard_shortcuts` | none (Help menu: opens the palette) | none (global) |
| `view.toggle_sidebar` | `ctrl-cmd-s` (menu: Show/Hide Sidebar) | Workspace |
| `view.toggle_inspector` | `cmd-alt-i` (menu: Show/Hide Inspector) | Workspace |
| `view.toggle_timeline` | none for now (menu: Show/Hide Timeline; palette) | Workspace |
| `view.zoom_to_fit` | `cmd-0` | Workspace |
| `window.focus_next_region` | `f6` | Workspace |
| `window.focus_prev_region` | `shift-f6` | Workspace |
| `edit.undo` | `cmd-z` (native; a focused text field handles it first) | Workspace |
| `edit.redo` | `cmd-shift-z` (native; same routing) | Workspace |
| `edit.cut`, `edit.copy`, `edit.paste`, `edit.select_all` | `cmd-x`, `cmd-c`, `cmd-v`, `cmd-a` (native `OsAction`; bound by the text input itself, so enabled only while a text field has focus) | Input |
| `sketch.new`, `feature.extrude`, `feature.revolve`, `feature.fillet` | none yet (later phase, disabled) | Workspace |
| `export.stl`, `export.3mf` | none yet (later phase, disabled) | Workspace |

Not in the registry in Phase 2:

| item | binding | note |
|---|---|---|
| `file.new`, `file.open`, `file.save` | `cmd-n`, `cmd-o`, `cmd-s` | later phase (Phase 7), **not registered** in Phase 2 |
| window close, quit | `cmd-w`, `cmd-q` | native, handled by macOS |
| cancel | `escape` | any context; handled by each component |

The viewport host has a focus handle and the `Viewport` key context (for future viewport-only bindings). `cmd-0` is bound in `Workspace`, so Zoom to Fit works wherever focus is in the main window (task 2.31).

## 14. Verification (how this spec is enforced)

| check | test |
|---|---|
| Token table equals code (name, light, dark) | spec-sync test (2.14) |
| Contrast pairs in 2.5 | contrast test (2.14), fails the build |
| No raw color, font-size, radius, or duration literals outside the `cad_ui` token and style modules (ADR 0007) | token-lint test |
| Spacing and sizes on the grid | token test |
| Every component has all section 9 states | golden gallery, both themes |
| Zero unlabeled a11y nodes, correct roles | a11y-tree tests |
| Opaque fallback looks right | goldens use the opaque twins |
| Blind look at least 4.0 | rerun the 1.13 rubric on goldens (exit check) |

## 15. Review checklist (ui-designer signs against this, task 2.42)

Blocker unless noted.

1. Every color, font size, radius, spacing, shadow, and duration comes from a token; both themes correct.
2. Contrast: all pairs in 2.5 pass; any new pair is added to the table first.
3. All section 9 states exist, including focus ring and disabled; golden exists for each.
4. Hit targets at least 28 pt; spacing rhythm on the 4 pt grid; alignment to the grid (nit if off by under 2 pt, blocker if visible).
5. Keyboard: reachable, ordered, Escape and Return behave, no trap.
6. VoiceOver: role, name, value/state, unit-bearing values; icon-only controls labelled; no unlabeled nodes.
7. Motion: 120 to 250 ms ease-out, purposeful; Reduce Motion path works.
8. Sidebar/toolbar degrade to opaque with Reduce Transparency and look finished.
9. Empty, error, and loading states exist with plain-language copy (should-fix if copy only).
10. Progressive disclosure: advanced options are one click deeper (should-fix).
11. Matches the native feel: standard menus, cmd-comma settings, traffic lights, no custom chrome that fights macOS.
12. Cold start unchanged within the per-task budget (30 ms).

Review output format: a list of issues, each with severity (blocker, should-fix, nit), location, and concrete fix. Any blocker means the change is not done.

## 16. Changelog

| date | change |
|---|---|
| 2026-12-14 | v1 Draft (Phase 2, tasks 2.6 and 2.7). Fixed accent `#0A62D6` light and `#2670E0` dark (fill), with separate `accent.text`. 41 color tokens. Distinct `text.tertiary`. Contrast pairs computed. Whole-window blur with opaque twins. |
| 2026-12-14 | v1.1 review fixes: rounded corners only; instant Reduce Motion; native Lucide stroke; focus-ring, easing, hairline, and material mechanisms; shortcut table; selected-row rules and translucent tint pairs; `size.control.*` rename. |
| 2026-12-14 | v1.2 final review fixes (rust-architect): `app.*` bindings global (no key context); `view.zoom_to_fit` = cmd-0 in `Viewport`; `Input` key context; F6/shift-F6 are `window.focus_next_region`/`window.focus_prev_region`; theme commands in View > Appearance; `file.*` not registered in Phase 2; shortcut table mirrors ADR 0008 row for row; focus-ring radius = control radius + 4 (outer edge); `tnum` as a `LazyLock<FontFeatures>`; grid test covers layout metrics. |
| 2026-12-14 | Task 2.13: dark `surface.sidebar` `#2A2B2FD1` to `#1E1F23EB` and dark `surface.toolbar` `#2E2F33E6` to `#232428EB` so the translucent material matches its `.opaque` twin; contrast re-verified, no ratio changed below its minimum. |
| 2026-12-14 | Task 2.14: refreshed the printed ratios in section 2.5 to the computed worst cases (sRGB-space source-over compositing); the test now keeps them within 0.01. |
| 2026-12-15 | Task 2.21: toolbar icons are 16 pt like every other icon (the 20 pt toolbar size and `icon.size.toolbar` are removed); toolbar roving focus (one Tab stop, Left/Right, no wrap, dimmed items skipped) specified. |
| 2026-12-15 | Task 2.21 review: `text.disabled` nudged to `#8A8A92` light and `#7A7A84` dark so dimmed tools stay legible (still WCAG-exempt); toolbar clicks do not take focus; panel toggles are selectable. |
| 2026-12-15 | Task 2.25: `NumberField` view built (wrap, not fork); `theme::TNUM` and `TypeStyle::tabular()` added; section 10.7 notes the as-built layout and the pointer-hide hook. |
