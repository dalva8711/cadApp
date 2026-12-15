//! cadApp design tokens as pure data (ADR 0007): no GPUI type appears in this module. The values
//! are `docs/specs/design-system.md` sections 2 to 7 (a spec-sync test, task 2.14, parses the
//! markdown tables and compares them with [`COLORS`], [`SPACE`], [`SIZE`], [`LAYOUT`], [`RADII`],
//! [`ELEVATIONS`], [`MOTION`] and [`TYPE_STEPS`]). Token names are the spec names (`surface.sidebar.opaque`).
//! Screens read colors through `crate::theme::Colors` (the same fields converted to GPUI colors) and
//! never hard-code a color, size, radius or duration.

#![allow(clippy::unreadable_literal)] // hex color literals read best unseparated
#![allow(missing_docs)] // pure-data tables: field and constant names are the spec names
#![allow(clippy::cast_possible_truncation)] // masked byte extraction from a packed u32

/// An sRGB color with straight (non-premultiplied) alpha, 8 bits per channel.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    /// Fully transparent black.
    pub const TRANSPARENT: Self = Self::hex(0x0000_0000);

    /// An opaque color from `0xRRGGBB`.
    #[must_use]
    pub const fn rgb(hex: u32) -> Self {
        Self::hex((hex << 8) | 0xff)
    }

    /// A color from `0xRRGGBBAA`.
    #[must_use]
    pub const fn hex(hex: u32) -> Self {
        Self {
            r: (hex >> 24) as u8,
            g: (hex >> 16) as u8,
            b: (hex >> 8) as u8,
            a: hex as u8,
        }
    }

    /// The color as `0xRRGGBBAA`.
    #[must_use]
    pub const fn to_u32(self) -> u32 {
        ((self.r as u32) << 24) | ((self.g as u32) << 16) | ((self.b as u32) << 8) | self.a as u32
    }

    /// Whether the color is fully opaque.
    #[must_use]
    pub const fn is_opaque(self) -> bool {
        self.a == 0xff
    }
}

/// Whether the sidebar and toolbar are drawn over the window blur (design-system.md section 6).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Material {
    /// Tinted translucent fills over `WindowBackgroundAppearance::Blurred`.
    Translucent,
    /// The `.opaque` twins over an opaque window: macOS Reduce Transparency, blur failure, goldens.
    Opaque,
}

/// One row of the color table: the spec name and both appearance values.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ColorToken {
    pub name: &'static str,
    pub light: Rgba,
    pub dark: Rgba,
}

impl ColorToken {
    /// The value for an appearance.
    #[must_use]
    pub const fn value(&self, dark: bool) -> Rgba {
        if dark { self.dark } else { self.light }
    }
}

/// Defines [`COLORS`] (the table, in spec order) and the generic [`Tokens`] struct with one field
/// per token. One list, so the table and the struct cannot drift.
macro_rules! color_tokens {
    ($($field:ident = $name:literal, $light:literal, $dark:literal;)*) => {
        /// Every color token of design-system.md section 2.4, in spec order.
        pub const COLORS: &[ColorToken] = &[
            $(ColorToken { name: $name, light: Rgba::hex($light), dark: Rgba::hex($dark) },)*
        ];

        /// `(field name, spec name)` for every token, in the same order as [`COLORS`].
        pub const FIELD_NAMES: &[(&str, &str)] = &[$((stringify!($field), $name),)*];

        /// One value of type `C` per color token (`surface.sidebar.opaque` is `surface_sidebar_opaque`).
        /// `Tokens<Rgba>` is pure data; `crate::theme::Colors` is `Tokens<gpui::Hsla>`.
        #[derive(Clone, Copy, Debug)]
        pub struct Tokens<C> {
            $(pub $field: C,)*
        }

        impl Tokens<Rgba> {
            /// Every token for one appearance, exactly as in the spec table (no material applied).
            #[must_use]
            pub const fn raw(dark: bool) -> Self {
                Self { $($field: if dark { Rgba::hex($dark) } else { Rgba::hex($light) },)* }
            }
        }

        impl<C: Copy> Tokens<C> {
            /// Convert every token, for example to a GPUI color type.
            #[must_use]
            pub fn map<D>(&self, mut f: impl FnMut(C) -> D) -> Tokens<D> {
                Tokens { $($field: f(self.$field),)* }
            }
        }
    };
}

// field = "spec name", light #RRGGBBAA, dark #RRGGBBAA
color_tokens! {
    surface_window = "surface.window", 0xF5F5F7FF, 0x1E1F22FF;
    surface_sidebar = "surface.sidebar", 0xEBEBF0E0, 0x1E1F23EB;
    surface_sidebar_opaque = "surface.sidebar.opaque", 0xE6E6EBFF, 0x2A2B2FFF;
    surface_toolbar = "surface.toolbar", 0xF8F8FAE6, 0x232428EB;
    surface_toolbar_opaque = "surface.toolbar.opaque", 0xF8F8FAFF, 0x2E2F33FF;
    surface_inspector = "surface.inspector", 0xF5F5F7FF, 0x252629FF;
    surface_viewport = "surface.viewport", 0xEEEFF2FF, 0x232428FF;
    surface_overlay = "surface.overlay", 0xFFFFFFFF, 0x313236FF;
    surface_raised = "surface.raised", 0xFFFFFFFF, 0x2B2C30FF;
    surface_input = "surface.input", 0xFFFFFFFF, 0x1A1B1EFF;
    surface_scrim = "surface.scrim", 0x00000040, 0x00000080;
    text_primary = "text.primary", 0x1D1D1FFF, 0xF5F5F7FF;
    text_secondary = "text.secondary", 0x44444BFF, 0xB4B4BBFF;
    text_tertiary = "text.tertiary", 0x5F5F66FF, 0x9C9CA4FF;
    text_disabled = "text.disabled", 0x9A9AA1FF, 0x6A6A72FF;
    text_on_accent = "text.on-accent", 0xFFFFFFFF, 0xFFFFFFFF;
    accent_default = "accent.default", 0x0A62D6FF, 0x2670E0FF;
    accent_hover = "accent.hover", 0x0958BFFF, 0x2068D2FF;
    accent_pressed = "accent.pressed", 0x0A4DA3FF, 0x1B5CBAFF;
    accent_text = "accent.text", 0x0958BAFF, 0x6CB0FFFF;
    accent_subtle = "accent.subtle", 0x0A62D61F, 0x2670E04C;
    border_focus = "border.focus", 0x0A62D6FF, 0x6CB0FFFF;
    border_hairline = "border.hairline", 0x0000001A, 0xFFFFFF1A;
    border_control = "border.control", 0x86868EFF, 0x7E7E86FF;
    control_fill = "control.fill", 0x0000000F, 0xFFFFFF14;
    control_hover = "control.hover", 0x0000000D, 0xFFFFFF12;
    control_pressed = "control.pressed", 0x0000001A, 0xFFFFFF1F;
    control_selected = "control.selected", 0xFFFFFFFF, 0xFFFFFF2E;
    control_disabled = "control.disabled", 0x00000008, 0xFFFFFF0A;
    status_success = "status.success", 0x1A6E2EFF, 0x5FD27AFF;
    status_warning = "status.warning", 0x855300FF, 0xF0B54AFF;
    status_danger = "status.danger", 0xB3221AFF, 0xFF8A80FF;
    status_info = "status.info", 0x0958BAFF, 0x6CB0FFFF;
    shadow_key = "shadow.key", 0x00000026, 0x00000099;
    shadow_ambient = "shadow.ambient", 0x0000000F, 0x00000066;
    viewport_edge = "viewport.edge", 0x3A3F4AFF, 0xD8DCE6FF;
    viewport_model_base = "viewport.model.base", 0xB8BEC8FF, 0x9AA3B2FF;
    viewport_sel = "viewport.sel", 0x0A62D6FF, 0x5AA7FFFF;
    viewport_hover = "viewport.hover", 0x3E7FD6FF, 0x8CC0FFFF;
    viewport_grid = "viewport.grid", 0xD3D6DCFF, 0x393B41FF;
    viewport_plate = "viewport.plate", 0xF8F8FAFF, 0x2B2D32FF;
}

impl Tokens<Rgba> {
    /// The tokens a screen draws with: [`Tokens::raw`] with the material applied. With
    /// [`Material::Opaque`] `surface.sidebar` and `surface.toolbar` become their `.opaque` twins.
    /// `surface.window` always keeps its real value; `theme::apply_theme` paints the root
    /// background transparent while the material is translucent.
    #[must_use]
    pub const fn resolve(dark: bool, material: Material) -> Self {
        let mut t = Self::raw(dark);
        match material {
            Material::Opaque => {
                t.surface_sidebar = t.surface_sidebar_opaque;
                t.surface_toolbar = t.surface_toolbar_opaque;
            }
            Material::Translucent => {}
        }
        t
    }
}

/// The color token with a spec name, if there is one.
#[must_use]
pub fn color(name: &str) -> Option<&'static ColorToken> {
    COLORS.iter().find(|t| t.name == name)
}

// ---------------------------------------------------------------------------------------------
// Typography (section 3). Points; tracking in points.

/// One named step of the type scale.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TypeStep {
    pub name: &'static str,
    pub size: f32,
    pub line: f32,
    pub weight: u16,
    pub tracking: f32,
}

macro_rules! step {
    ($name:literal, $size:expr, $line:expr, $weight:expr, $tracking:expr) => {
        TypeStep {
            name: $name,
            size: $size,
            line: $line,
            weight: $weight,
            tracking: $tracking,
        }
    };
}

pub const TYPE_CAPTION: TypeStep = step!("caption", 11.0, 14.0, 400, 0.06);
pub const TYPE_FOOTNOTE: TypeStep = step!("footnote", 12.0, 16.0, 400, 0.0);
pub const TYPE_BODY: TypeStep = step!("body", 13.0, 18.0, 400, 0.0);
pub const TYPE_BODY_EMPHASIS: TypeStep = step!("body.emphasis", 13.0, 18.0, 600, 0.0);
pub const TYPE_TITLE3: TypeStep = step!("title3", 15.0, 20.0, 600, -0.1);
pub const TYPE_TITLE2: TypeStep = step!("title2", 17.0, 22.0, 600, -0.2);
pub const TYPE_TITLE1: TypeStep = step!("title1", 22.0, 28.0, 700, -0.3);
pub const TYPE_MONO_NUMERIC: TypeStep = step!("mono.numeric", 12.0, 16.0, 400, 0.0);

/// The whole type scale, in spec order.
pub const TYPE_STEPS: &[TypeStep] = &[
    TYPE_CAPTION,
    TYPE_FOOTNOTE,
    TYPE_BODY,
    TYPE_BODY_EMPHASIS,
    TYPE_TITLE3,
    TYPE_TITLE2,
    TYPE_TITLE1,
    TYPE_MONO_NUMERIC,
];

// ---------------------------------------------------------------------------------------------
// Spacing, sizes and layout metrics (section 4). Points.

pub const SPACE_0_5: f32 = 2.0;
pub const SPACE_1: f32 = 4.0;
pub const SPACE_2: f32 = 8.0;
pub const SPACE_3: f32 = 12.0;
pub const SPACE_4: f32 = 16.0;
pub const SPACE_6: f32 = 24.0;
pub const SPACE_8: f32 = 32.0;

/// `space.*` tokens (the 4 pt grid, except `space.0.5`).
pub const SPACE: &[(&str, f32)] = &[
    ("space.0.5", SPACE_0_5),
    ("space.1", SPACE_1),
    ("space.2", SPACE_2),
    ("space.3", SPACE_3),
    ("space.4", SPACE_4),
    ("space.6", SPACE_6),
    ("space.8", SPACE_8),
];

pub const SIZE_CONTROL_MINI: f32 = 20.0;
pub const SIZE_CONTROL_SMALL: f32 = 24.0;
/// Default control height and the minimum hit target.
pub const SIZE_CONTROL_REGULAR: f32 = 28.0;
pub const SIZE_CONTROL_LARGE: f32 = 32.0;

/// `size.control.*` tokens (multiples of 2).
pub const SIZE: &[(&str, f32)] = &[
    ("size.control.mini", SIZE_CONTROL_MINI),
    ("size.control.small", SIZE_CONTROL_SMALL),
    ("size.control.regular", SIZE_CONTROL_REGULAR),
    ("size.control.large", SIZE_CONTROL_LARGE),
];

pub const TOOLBAR_HEIGHT: f32 = 52.0;
pub const SIDEBAR_WIDTH: f32 = 240.0;
pub const SIDEBAR_WIDTH_MIN: f32 = 200.0;
pub const SIDEBAR_WIDTH_MAX: f32 = 360.0;
pub const INSPECTOR_WIDTH: f32 = 280.0;
pub const INSPECTOR_WIDTH_MIN: f32 = 240.0;
pub const INSPECTOR_WIDTH_MAX: f32 = 400.0;
pub const TIMELINE_HEIGHT: f32 = 96.0;
pub const TIMELINE_HEIGHT_MIN: f32 = 64.0;
pub const TIMELINE_HEIGHT_COLLAPSED: f32 = 28.0;
/// Default glyph size.
pub const ICON_SIZE: f32 = 16.0;
/// Glyph size in an empty-state panel (design-system.md section 10.14).
pub const ICON_SIZE_EMPTY_STATE: f32 = 32.0;
/// Glyph size in the toolbar.
pub const ICON_SIZE_TOOLBAR: f32 = 20.0;
/// `focus.ring`: ring width.
pub const FOCUS_RING_WIDTH: f32 = 2.0;
/// `focus.ring`: gap between the control and the ring.
pub const FOCUS_RING_OFFSET: f32 = 2.0;
/// Horizontal space the native traffic lights take from the leading edge of the title band,
/// measured from a screenshot (task 2.18): the right edge of the green button, with
/// [`TRAFFIC_LIGHTS_X`] as the first button's position. The title starts `space.4` after it
/// (design-system.md section 10.1). Not reserved in native full screen.
pub const TRAFFIC_LIGHTS_WIDTH: f32 = 78.0;
/// Position of the traffic lights' leading edge in the title band (x, y), centered in
/// `toolbar.height`.
pub const TRAFFIC_LIGHTS_X: f32 = 18.0;
/// See [`TRAFFIC_LIGHTS_X`].
pub const TRAFFIC_LIGHTS_Y: f32 = 19.0;
/// `title.width.max`: widest the document title grows in the title band before it truncates.
pub const TITLE_MAX_WIDTH: f32 = 360.0;
/// `window.min`: minimum window size (width, height).
pub const WINDOW_MIN: (f32, f32) = (960.0, 600.0);

/// Layout metrics, including their min, max and variant values (all multiples of 4).
pub const LAYOUT: &[(&str, f32)] = &[
    ("toolbar.height", TOOLBAR_HEIGHT),
    ("sidebar.width", SIDEBAR_WIDTH),
    ("sidebar.width.min", SIDEBAR_WIDTH_MIN),
    ("sidebar.width.max", SIDEBAR_WIDTH_MAX),
    ("inspector.width", INSPECTOR_WIDTH),
    ("inspector.width.min", INSPECTOR_WIDTH_MIN),
    ("inspector.width.max", INSPECTOR_WIDTH_MAX),
    ("timeline.height", TIMELINE_HEIGHT),
    ("timeline.height.min", TIMELINE_HEIGHT_MIN),
    ("timeline.height.collapsed", TIMELINE_HEIGHT_COLLAPSED),
    ("title.width.max", TITLE_MAX_WIDTH),
    ("icon.size", ICON_SIZE),
    ("icon.size.toolbar", ICON_SIZE_TOOLBAR),
];

// ---------------------------------------------------------------------------------------------
// Radius and shadows (section 5). Points.

pub const RADIUS_CONTROL: f32 = 6.0;
pub const RADIUS_FIELD: f32 = 6.0;
pub const RADIUS_CARD: f32 = 10.0;
pub const RADIUS_POPOVER: f32 = 12.0;
pub const RADIUS_WINDOW: f32 = 10.0;
/// Segmented control track radius (section 10).
pub const RADIUS_SEGMENT_TRACK: f32 = 7.0;
/// Segmented control thumb radius (section 10).
pub const RADIUS_SEGMENT_THUMB: f32 = 5.0;

/// `radius.*` tokens.
pub const RADII: &[(&str, f32)] = &[
    ("radius.control", RADIUS_CONTROL),
    ("radius.field", RADIUS_FIELD),
    ("radius.card", RADIUS_CARD),
    ("radius.popover", RADIUS_POPOVER),
    ("radius.window", RADIUS_WINDOW),
];

/// One shadow layer: vertical offset and blur radius, in points.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ShadowLayer {
    pub y: f32,
    pub blur: f32,
}

/// An elevation: a key (directional, `shadow.key`) and an ambient (`shadow.ambient`) layer.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Elevation {
    pub name: &'static str,
    pub key: ShadowLayer,
    pub ambient: ShadowLayer,
}

const fn layer(y: f32, blur: f32) -> ShadowLayer {
    ShadowLayer { y, blur }
}

/// Segmented thumb, chips, raised cards.
pub const ELEVATION_1: Elevation = Elevation {
    name: "elevation.1",
    key: layer(1.0, 2.0),
    ambient: layer(0.0, 1.0),
};
/// Popover, menu, tooltip, toast.
pub const ELEVATION_2: Elevation = Elevation {
    name: "elevation.2",
    key: layer(4.0, 12.0),
    ambient: layer(1.0, 3.0),
};
/// Command palette, sheets, dialogs.
pub const ELEVATION_3: Elevation = Elevation {
    name: "elevation.3",
    key: layer(12.0, 32.0),
    ambient: layer(2.0, 6.0),
};

pub const ELEVATIONS: &[Elevation] = &[ELEVATION_1, ELEVATION_2, ELEVATION_3];

// ---------------------------------------------------------------------------------------------
// Motion (section 7). Milliseconds.

pub const MOTION_FAST_MS: u32 = 120;
pub const MOTION_BASE_MS: u32 = 180;
pub const MOTION_SLOW_MS: u32 = 250;
/// `ease.out`: cubic-bezier control points.
pub const EASE_OUT: [f32; 4] = [0.2, 0.0, 0.0, 1.0];
/// `ease.in-out`: cubic-bezier control points (panel collapse and expand).
pub const EASE_IN_OUT: [f32; 4] = [0.4, 0.0, 0.2, 1.0];

/// `ease.*` tokens.
pub const EASES: &[(&str, [f32; 4])] = &[("ease.out", EASE_OUT), ("ease.in-out", EASE_IN_OUT)];

/// `motion.*` tokens.
pub const MOTION: &[(&str, u32)] = &[
    ("motion.fast", MOTION_FAST_MS),
    ("motion.base", MOTION_BASE_MS),
    ("motion.slow", MOTION_SLOW_MS),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_has_41_color_tokens_with_unique_names() {
        assert_eq!(COLORS.len(), 41);
        let mut names: Vec<_> = COLORS.iter().map(|t| t.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 41);
    }

    #[test]
    fn rgba_round_trips() {
        assert_eq!(Rgba::hex(0x12345678).to_u32(), 0x12345678);
        assert_eq!(Rgba::rgb(0xABCDEF).to_u32(), 0xABCDEFFF);
    }

    #[test]
    fn material_picks_twins_and_keeps_window_real() {
        let o = Tokens::resolve(true, Material::Opaque);
        assert_eq!(o.surface_sidebar, o.surface_sidebar_opaque);
        assert!(o.surface_window.is_opaque());
        let t = Tokens::resolve(false, Material::Translucent);
        assert!(!t.surface_sidebar.is_opaque());
        assert!(t.surface_window.is_opaque());
    }

    #[test]
    fn field_names_match_spec_names() {
        assert_eq!(FIELD_NAMES.len(), COLORS.len());
        for (field, name) in FIELD_NAMES {
            assert_eq!(*field, name.replace(['.', '-'], "_"));
        }
    }
}
