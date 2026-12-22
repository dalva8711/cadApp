# UI spike: design scoring (task 1.13)

Owner: ui-designer · Date: 2026-12-13 · Input to task 1.14 (`ui-spike-results.md`, ADR 0002)

This scores three rubric criteria from Spike A in `docs/phase-plans/phase-1.md`:
- **Apple look with fast tool access** (weight 25): scored blind
- **Text rendering quality** (weight 10)
- **Accessibility** (weight 10)

Each criterion is scored 0–5. The "points" column is score / 5 × weight, so that 1.14 can drop the numbers straight in.

The user asked that the app be Apple-like but **not too minimal**. Tools should be reachable fast through a visible toolbar, an inspector, and keyboard shortcuts. The look score therefore rewards visible, grouped tools and a dense but calm inspector over empty whitespace.

## 1. Blind protocol

1. The six screenshots, plus the two `*-palette.png` shots, were copied to an anonymised scratch folder as `A-*`, `B-*`, and `C-*`. I viewed only those copies.
2. No framework doc (`docs/specs/ui-spike/*.md`) or spike source was opened before scoring. I read `CLAUDE.md`, the design brief, and the Spike A rubric beforehand, because none of them identifies a screenshot.
3. The scores and rationale below were written to a scratch file at **20:53 PST, before unblinding**. They are copied here unchanged. Corrections found after unblinding are listed separately in §2.1.

## 2. Blind scores: Apple look with fast tool access (weight 25)

| | Score | Rationale (written blind) |
|---|---|---|
| **A** | **3.5** | **For:** the toolbar is grouped with separators (select · sketch tools · features · measure), and the selected tool has an accent tint. Tree rows show trailing metadata (20 mm, Ø5). A has the richest inspector: a header with an icon, an Options section with a popup and a toggle, and a Physical section. The search field carries a ⌘K pill. The palette has icons and shortcuts, and chips in the viewport show hints and fps. **Against:** the single sun/moon icon doesn't show whether the theme follows the system. In dark mode, the selected segment of the segmented control is nearly invisible: it is *darker* than its track. The Operation popup overflows the inspector's right margin by about 12 pt. The palette's "esc" hint floats in the middle of the field. The sidebars are flat and opaque, with no material. |
| **B** | **3.0** | **For:** B has the most native-looking type and traffic lights, Finder-style solid-accent selection, and −/+ steppers for fast nudging. The theme switch has three states, and the inspector has a printability row. **Against:** the toolbar is one ungrouped run of icons with no separators, and the selected tool is grey rather than accent in light mode. Some glyphs are questionable: an upload arrow stands for Extrude. There's no ground grid and no overlays, so the viewport reads as flat with no depth cue. Every tree icon is accent blue, which is noisy. Spec rows use a tighter rhythm (22 pt) than the dimension rows (30 pt). There's no ⌘K palette shot to judge, and the sidebars are opaque. |
| **C** | **4.0** | **For:** the toolbar is grouped with separators and the selected tool has an accent tint. The theme control has three states (system, light, dark). The inspector uses System Settings-style inset grouped cards, and the Width label has a scrub glyph. Viewport chips show the projection and "Tool: Select". A status bar shows units, material, and grid. The palette uses Title Case and offers more commands, including Open in Slicer. **Against:** the palette has no icons. In light mode, white fields sit on white cards and rely on a hairline to separate them. The ground grid is nearly invisible in light mode, and the tracking looks tight. The sidebars are opaque. *(The blind note also flagged "history count 10 but 9 rows". That was my miscount; see §2.1.)* |

**Shared by all three:** none shows a real material such as sidebar vibrancy or blur. Section headers, units, and hints all use a tertiary text color that fails WCAG AA (see §4.1).

### 2.1 Unblinding

| Label | Framework |
|---|---|
| A | **Slint** 1.19.1 |
| B | **GPUI** (gpui-pre 0.3.16 + gpui-component 0.13.0) |
| C | **iced** 0.14.0 |

Corrections after unblinding. None of them changes a score.
- **iced:** the history list does have 10 rows (Origin through Mirror 1), so that blind nit is withdrawn.
- **Slint:** per `slint.md`, the theme button cycles System → Light → Dark. The issue is only that its current state isn't visible.
- **Slint:** the light screenshot was taken unfocused, which explains its grey traffic lights. That wasn't held against it.
- **GPUI:** per `gpui.md`, it sets `WindowBackgroundAppearance::Blurred`, but its panels are opaque, so the blur doesn't show. That's tunable, but it wasn't demonstrated.
- **Not visible in stills, so not scored:** all three docs claim tooltips with shortcuts. Slint animates its segmented thumb and hover states at 120 ms. iced has no motion, and GPUI's motion wasn't explored.

### 2.2 Annotated screenshots

Red numbered boxes mark issues and green "+" boxes mark strengths. All files are in `spikes/ui/screenshots/crops/`.

- `annotated-slint-dark.png`
  1. The selected segment is darker than the track, so contrast is too low.
  2. The Operation popup overflows the inspector's margin.
  3. The appearance button doesn't show its state.
  4. The sidebar is flat and opaque.
- `annotated-slint-dark-palette.png`
  5. The "esc" hint is mid-field instead of trailing.
- `annotated-gpui-light.png`
  1. The toolbar is ungrouped.
  2. The selected tool isn't accent-colored.
  3. The Extrude glyph is an upload arrow.
  4. There's no grid or depth cue.
  5. Spec rows have a different rhythm from the dimension rows.
- `annotated-iced-light.png`
  1. Fields sit on same-color cards in light mode.
  2. The grid is near-invisible in light mode.
- `annotated-iced-dark-palette.png`
  3. Palette rows have no icons.

## 3. Text rendering quality (weight 10)

**Method.** I used the same strings at the same nominal sizes in each case:
- 11 pt semibold "DIMENSIONS"
- 13 pt regular "Fillet 1" and "Fillet radius"
- the "Extrude 1" heading
- 16–17 pt palette field text

Each crop was trimmed to its ink bounding box from the 2× screenshots, then zoomed 2× more (nearest neighbor). The **native reference** is a small AppKit app (`NSTextField` with `NSFont.systemFont`) in light and dark, captured as a single window with `spikes/ui/tools/shot.sh`. Ink widths and heights were measured in device pixels.

Crops (each sheet lists native, Slint, GPUI, and iced from top to bottom, labelled):
- `crops/11pt-DIMENSIONS-{light,dark}.png`
- `crops/13pt-Fillet-1-{light,dark}.png`
- `crops/13pt-Fillet-radius-{light,dark}.png`
- `crops/heading-Extrude-1-{light,dark}.png`
- `crops/17pt-palette-dark.png`

Measured ink width × height in device px, light theme. Dark matches within 1 px.

| Sample | AppKit | Slint | GPUI | iced |
|---|---|---|---|---|
| "DIMENSIONS" 11 pt semibold | 141 × 17 | 135 × 17 (with +0.3 px letter-spacing) | **142 × 18** | 127 × 16 |
| "Fillet 1" 13 pt regular | 72 × 21 | 65 × 21 (−10 %) | **72 × 21** | 64 × 19 (−11 %, and smaller) |
| "Fillet radius" | 137 × 21 at 13 pt | 124 × 21 at 13 pt | 128 × 20 at **12 pt** (spike's choice; proportional to AppKit at 12 pt) | 121 × 19 at 13 pt |
| "Extrude 1" heading | 113 × 21 at 13 sb · 128 × 24 at 15 sb | 126 × 24 at 15 bold | **113 × 21 at 13 sb** | 113 × 21 at 15 sb (renders at the AppKit 13 pt size) |
| Palette field | 285 × 33 at 17 ("Type a command…") | 269 × 32 at 17 (−6 %) | no palette shot | different string at 16 pt, not comparable |

All three use grayscale anti-aliasing, as current macOS does, and stems look crisp at 2×. Weight is the most reliable signal at 4× zoom: GPUI is indistinguishable from AppKit, Slint matches the weight but looks crowded, and iced looks slightly lighter and smaller.

| Framework | Score | Points (/10) | Rationale |
|---|---|---|---|
| **GPUI** | **5.0** | 10 | Text is shaped by CoreText, and its ink width matches AppKit within 1 px at 11 and 13 pt. Weight, kerning, and optical-size tracking all match. This is native text. |
| **Slint** | **3.5** | 7 | Size and weight are correct (heights match AppKit), but tracking is about 10 % tight at 13 pt, about 4 % at 11 pt even with +0.3 px letter-spacing, and about 6 % at 17 pt. Skia doesn't apply SF's per-size tracking. This contradicts `slint.md`'s "kerning looks native", and it was noticeable in the blind look. It can be mitigated with per-size `letter-spacing` tokens that approximate SF's tracking table, but that's an approximation we would maintain. |
| **iced** | **2.5** | 5 | Glyphs render about 10 % smaller than the nominal size: 13 pt draws at 19 px of ink height versus 21 px in AppKit, and 15 pt draws at AppKit's 13 pt size. Tracking is also tight, so a 13 pt label is 11 % narrower. Sizes could be scaled to compensate, but tracking stays off. The family and weights are correct. |

## 4. Accessibility (weight 10)

**What was verified today.**
- I re-ran GPUI's `SELFTEST=1` (release build). It walks the `NSAccessibility` tree in-process and reported `A11Y nodes=52 buttons=21 labeled_buttons=21 text_fields=4 radio_buttons=3 tree_rows=10 toolbars=1`. All 9 tools, the palette button, and the 3 theme options are named. The 4 fields expose their values, but `label=""`, and the name is on the parent group.
- I checked whether each release binary links AccessKit. Slint has 23 AccessKit symbols/strings, GPUI has 18, and **iced has 0**. That agrees with `Cargo.lock`, where iced has no `accesskit` entry.
- I inspected the source for keyboard focus:
  - **Slint:** custom controls declare `accessible-role` on buttons, the tab-list, list items, and spinboxes. The only `FocusScope` is the root one, so the custom toolbar buttons, tree rows, and segments can't take focus.
  - **GPUI:** `tab_index`/`tab_stop` aren't used, so nothing custom can be reached with Tab.
  - **iced:** there's no `focus_next` binding, and only text inputs can take focus.

**What wasn't verified: a live VoiceOver session.** `AXIsProcessTrusted()` is false in this environment, so the AX tree can't be read from outside the process. Turning VoiceOver on would also change the user's machine. The Slint result rests on its in-process `a11y-probe`, as reported in `slint.md`, which reads Slint's accessible properties rather than the macOS adapter's output. That's weaker evidence than GPUI's `NSAccessibility` walk. A live VoiceOver pass is still required before 1.0, whichever framework wins.

| Framework | Score | Points (/10) | Rationale |
|---|---|---|---|
| **GPUI** | **3.5** | 7 | A real AccessKit → `NSAccessibility` tree, re-verified at the macOS layer. The toolbar has the toolbar role, buttons are named, the theme control is a radio group, and tree items carry level and expanded state. **Gaps:** the numeric field nodes have no own label, and their values lack units ("40.00" instead of "40 millimeters"). No custom control is in the Tab order. |
| **Slint** | **3.0** | 6 | AccessKit is linked, and the declared semantics are the richest of the three: spinboxes have "millimeters", min, max, step, and increment/decrement actions, and buttons have default actions. **But** this was verified only at Slint's own property layer. There's no tree role ("`AccessibleRole.tree` not provided yet"), and custom controls aren't focusable. |
| **iced** | **0.5** | 1 | No AccessKit and no native accessibility in 0.14, so VoiceOver sees an empty window. Only text inputs take focus, and IME works. Shipping an accessible 1.0 would require upstream work or a fork. |

### 4.1 Shared contrast finding (not framework-specific)

Approximate WCAG contrast was measured from screenshot pixels, comparing the darkest ink pixel to the background.

| Element | Slint | GPUI | iced |
|---|---|---|---|
| Section headers ("DIMENSIONS") | 2.3 light, 3.1 dark | 2.1 light, 2.6 dark | 2.3 light, 2.9 dark |
| Other tertiary text | | "mm" 2.2–2.4, ⌘K hint 1.8 | "mm" 2.6 |

All of these fail AA's 4.5:1 for small text. The fix is a design-system token change: raise tertiary text to at least 4.5:1, or reserve it for non-essential decoration. It doesn't separate the frameworks, and it goes into `design-system.md` in Phase 2.

## 5. Summary

| | Look + tool access (25) | Text (10) | Accessibility (10) | Subtotal (45) |
|---|---|---|---|---|
| **Slint** | 3.5 → 17.5 | 3.5 → 7 | 3.0 → 6 | **30.5** |
| **GPUI** | 3.0 → 15 | 5.0 → 10 | 3.5 → 7 | **32.0** |
| **iced** | 4.0 → 20 | 2.5 → 5 | 0.5 → 1 | **26.0** |

The look scores are close (3.0–4.0). Every gap I found is a matter of styling choices made in the time-box, not a framework limit. Text and accessibility are the opposite: they're framework properties that are expensive to fix ourselves. In those two criteria, GPUI leads and iced trails badly.

## 6. What each would need to reach our design bar

**Slint**
- Tracking tokens per text size to approximate SF. This is the one framework-level cost.
- An inverted dark segmented thumb (lighter than its track).
- Constrain the popup to the inspector column, and right-align the "esc" hint.
- Make the theme button show its state, or use a 3-segment control as the others do.
- A `FocusScope` on every custom control, with a visible focus ring.
- Native materials need an `NSVisualEffectView` behind a transparent window, which Slint can't do today. Accept opaque sidebars or work around it.
- Window dragging from the toolbar, which `slint.md` lists as not implemented.

**GPUI**
- Group the toolbar with separators and use the accent tint for the selected tool.
- Commission or choose proper CAD glyphs. The spike substituted generic Lucide icons, such as `ArrowUpFromLine` for Extrude.
- Add the ground grid, a contact shadow, and viewport chips (hints, tool, projection).
- Unify inspector row rhythm on one 4 pt grid. Use monochrome tree icons with the accent only on selection.
- Make the panels translucent so the existing blurred window background shows through.
- Accessibility: label the inner fields, include units in the values, and set `tab_index` on custom controls.
- Restyle the shadcn-flavored gpui-component defaults. That work had mostly been done in the spike.

**iced**
- The look is already the closest to the bar. It needs palette icons, a stronger field-on-card contrast in light mode, a more visible light grid, and real motion (hover and selection transitions at 150–250 ms).
- The blockers are not visual. Text renders about 10 % small with tight tracking.
- There is **no accessibility** at all. That fails our WCAG and VoiceOver requirement, so iced can't ship 1.0 without upstream AccessKit or a fork.
- Every macOS widget would be ours to build and maintain.

## 7. Phase 2 blind re-score (task 2.39, 2026-12-22)

Scored by a ui-designer in a fresh context, from images only: the 1440×900 shell goldens in both themes with the offscreen viewport composited in (`scripts/compose-shell.sh`), plus component goldens. The scorer saw the earlier scores in §2 as calibration, was not told the target, and opened no source or plan.

| Criterion | Phase 1 (GPUI) | Phase 2 | Target |
|---|---|---|---|
| **Look, with fast tool access** | 3.0 | **3.4** | 4.0: **not met** |
| Text rendering | see §3 | 4.3 | none set |
| Accessibility, as far as visible | 3.5 | 3.8 | none set |

**3.4 is under 3.5, so it met the Phase 2 plan's rule "Below 3.5: reopen ADR 0002".** It did not meet the ADR's own "Revisit if", which counts the score after the styling items. That score is in §7.1: 3.5, which meets neither. The user decides what follows.

What lowered the look score, in the scorer's order:

| # | Issue | Kind | Where it belongs |
|---|---|---|---|
| 1 | No grid, build plate, axes, view cube or shadow: "a flat box on a flat field" | Missing content | Phase 3 |
| 2 | The selected feature isn't highlighted on the model, and the model has no crisp edges | Missing content | Phase 3 |
| 3 | A failed feature is selected, but the inspector says nothing about the failure | Missing content | Phase 2 |
| 4 | Toolbar icons are unexplained and weakly grouped, and most are grey | Styling | Phase 2 |
| 5 | The palette cuts its last row in half | Styling | Phase 2 |
| 6 | Uneven inspector spacing; read-only values look editable | Styling | Phase 2 |
| 7 | The lower inspector is empty: no print information | Missing content | Phase 6 |
| 8 | The theme switch takes prime toolbar space | Styling | Phase 2 |
| 9 | Selection, segment and field boundaries are faint | Styling | Phase 2 |
| 10 | No image shows focus on tree rows, palette rows, menus, segments or switches | Evidence | Phase 2 |

The scorer's judgment is that fixing 1 to 4 would bring the look to about 4. None of the ten names a GPUI limit, and none names the window material as the cause, so task 2.40's vibrancy half isn't triggered.

### 7.1 Second blind score, after the styling pass (2026-12-22)

Another ui-designer in a fresh context, with the same kind of images. It saw only the Phase 1 scores (§2) as calibration and didn't know about the 3.4 or the target.

| Criterion | First | After styling | Target |
|---|---|---|---|
| **Look, with fast tool access** | 3.4 | **3.5** | 4.0: **not met** |
| Text rendering | 4.3 | 4.3 | none set |
| Accessibility, as far as visible | 3.8 | 4.0 | none set |

The styling pass covered issues 3, 5 and 6 above, a toolbar divider for 4, and dark images that show "Dark" selected.

Issues that lower the score, in the new scorer's order: (1) the viewport has no grid, build plate, edges or view cube; (2) the viewport shows a box that doesn't match the document; (3) the toolbar is sparse and unlabelled; (4) the palette image shows no modeling commands; (5) all surfaces are opaque; (6) the theme switch is too prominent. It says 1 to 4 account for most of the gap, and that the material matters less than the empty viewport.

- **ADR 0002:** its "Revisit if" says "stays below 3.5 after the styling items". 3.5 is exactly on the line, so it isn't triggered, and neither is the plan's "Below 3.5" rule, which the first score did meet. There is no margin.
- **Task 2.40:** the opaque surfaces are named (fifth), so its condition is arguably met. The images always use the opaque fallback, though, so they can't show a material: a vibrancy spike could not move this score as it is measured.
- The plan allows one re-score, so there was no third.
- **Decided by the user (2026-12-22):** 3.5 is accepted for Phase 2, 2.40 is skipped, and the look is scored again at the end of Phase 3 against the same 4.0.
