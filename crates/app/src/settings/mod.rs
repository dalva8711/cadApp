//! User settings: the model, its lenient JSON form, and persistence (ADR 0009, task 2.33).
//!
//! - [`Settings`] is the typed model: theme, units, panel layout, window frame, and an `extra`
//!   map that keeps keys this version doesn't know.
//! - [`decode`] and [`encode`] convert it to and from `settings.json`. Decoding never panics:
//!   a field with a bad value falls back to its default, and only a file that isn't a JSON
//!   object at all (or is too large) is an error.
//! - [`store::SettingsStore`] owns the file: load with the damaged-file policy, debounced and
//!   atomic writes, and a flush on quit.
//! - [`app`] is the thin GPUI wrapper (a global entity) that the windows use.
//!
//! No field can hold a secret. Keys that look like secrets ([`is_secret_key`]) are dropped on
//! load and never written.

pub mod app;
pub mod store;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use cad_ui::model::{Toast, ToastKind};
use cad_ui::shell::PanelIntent;
use serde_json::{Map, Value};

use crate::app_state::PanelLayout;

/// The schema version this build writes. Bump it (and add a step to [`migrate_step`]) when a
/// change can't be expressed as a new key with a default.
pub const SCHEMA_VERSION: u32 = 1;

/// Files larger than this are treated as damaged (ADR 0009: a bounded read).
pub const MAX_FILE_BYTES: u64 = 1024 * 1024;

/// Largest absolute coordinate or size accepted for a saved window frame, in points. Anything
/// beyond is treated as a bad value (the frame is then forgotten).
pub const WINDOW_FRAME_LIMIT: f64 = 100_000.0;

/// Deepest nesting kept in `extra`; deeper values are replaced with `null`. Parsed files can't
/// reach it (`serde_json` stops at 128 levels), so it only guards values built in code.
const MAX_EXTRA_DEPTH: usize = 128;

const KEY_SCHEMA: &str = "schema_version";
const KEY_THEME: &str = "theme";
const KEY_UNITS: &str = "units";
const KEY_PANELS: &str = "panels";
const KEY_WINDOW_FRAME: &str = "window_frame";
const TOP_LEVEL_KEYS: [&str; 5] = [
    KEY_SCHEMA,
    KEY_THEME,
    KEY_UNITS,
    KEY_PANELS,
    KEY_WINDOW_FRAME,
];

const KEY_SIDEBAR: &str = "sidebar";
const KEY_SIDEBAR_WIDTH: &str = "sidebar_width";
const KEY_INSPECTOR: &str = "inspector";
const KEY_INSPECTOR_WIDTH: &str = "inspector_width";
const KEY_TIMELINE: &str = "timeline";
const PANEL_KEYS: [&str; 5] = [
    KEY_SIDEBAR,
    KEY_SIDEBAR_WIDTH,
    KEY_INSPECTOR,
    KEY_INSPECTOR_WIDTH,
    KEY_TIMELINE,
];

/// The appearance the user chose. `System` follows macOS live.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemePref {
    /// Follow the system appearance (the default).
    #[default]
    System,
    /// Always light.
    Light,
    /// Always dark.
    Dark,
}

impl ThemePref {
    fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    fn from_json(v: &Value) -> Option<Self> {
        match v.as_str()? {
            "system" => Some(Self::System),
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            _ => None,
        }
    }
}

/// Length units. Millimeters are the only choice (user answer 3); the setting exists so the
/// file format already has the key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Units {
    /// Millimeters, the internal unit.
    #[default]
    Millimeters,
}

impl Units {
    fn as_str(self) -> &'static str {
        match self {
            Self::Millimeters => "mm",
        }
    }

    fn from_json(v: &Value) -> Option<Self> {
        (v.as_str()? == "mm").then_some(Self::Millimeters)
    }
}

fn intent_str(intent: PanelIntent) -> &'static str {
    match intent {
        PanelIntent::Auto => "auto",
        PanelIntent::Open => "open",
        PanelIntent::Closed => "closed",
    }
}

fn intent_from_json(v: &Value) -> Option<PanelIntent> {
    match v.as_str()? {
        "auto" => Some(PanelIntent::Auto),
        "open" => Some(PanelIntent::Open),
        "closed" => Some(PanelIntent::Closed),
        _ => None,
    }
}

/// Longest display identifier kept (a UUID is 36 characters).
const DISPLAY_ID_MAX: usize = 64;

/// The main window's frame, in points, **in the coordinates of the display it was on** (GPUI on
/// macOS reports window and display bounds relative to the display's own origin), plus that
/// display's stable identifier (its UUID) when known. Always finite, with a positive size, and
/// within [`WINDOW_FRAME_LIMIT`]; whoever restores it still clamps it to the display.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowFrame {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    display: Option<String>,
}

impl WindowFrame {
    /// A frame, or `None` if any value is non-finite, out of range, or the size isn't positive.
    #[must_use]
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Option<Self> {
        let in_range = |v: f64| v.is_finite() && v.abs() <= WINDOW_FRAME_LIMIT;
        let ok = in_range(x) && in_range(y) && in_range(width) && in_range(height);
        (ok && width > 0.0 && height > 0.0).then_some(Self {
            x,
            y,
            width,
            height,
            display: None,
        })
    }

    /// The same frame on the display with identifier `display` (ignored if empty or too long).
    #[must_use]
    pub fn on_display(mut self, display: Option<String>) -> Self {
        self.display = display.filter(|d| !d.is_empty() && d.len() <= DISPLAY_ID_MAX);
        self
    }

    /// The identifier (UUID) of the display the frame is relative to, if it was saved.
    #[must_use]
    pub fn display(&self) -> Option<&str> {
        self.display.as_deref()
    }

    /// Left edge.
    #[must_use]
    pub fn x(&self) -> f64 {
        self.x
    }

    /// Top edge.
    #[must_use]
    pub fn y(&self) -> f64 {
        self.y
    }

    /// Width.
    #[must_use]
    pub fn width(&self) -> f64 {
        self.width
    }

    /// Height.
    #[must_use]
    pub fn height(&self) -> f64 {
        self.height
    }

    fn from_json(v: &Value) -> Option<Self> {
        let o = v.as_object()?;
        let f = |k: &str| o.get(k).and_then(Value::as_f64);
        // An older file has no `display`; a bad one is forgotten without dropping the frame.
        let display = o.get("display").and_then(Value::as_str).map(str::to_owned);
        Some(Self::new(f("x")?, f("y")?, f("width")?, f("height")?)?.on_display(display))
    }

    fn to_json(&self) -> Value {
        let mut o = Map::new();
        o.insert("x".into(), Value::from(self.x));
        o.insert("y".into(), Value::from(self.y));
        o.insert("width".into(), Value::from(self.width));
        o.insert("height".into(), Value::from(self.height));
        if let Some(display) = &self.display {
            o.insert("display".into(), Value::from(display.clone()));
        }
        Value::Object(o)
    }
}

/// All user settings (ADR 0009). Every field has a default, so a missing or bad field never
/// fails a load.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    /// Light, dark, or follow the system.
    pub theme: ThemePref,
    /// Length units (millimeters only).
    pub units: Units,
    /// Panel visibility and widths, shared by all windows.
    pub panels: PanelLayout,
    /// The main window's last frame; `None` lets the app pick.
    pub window_frame: Option<WindowFrame>,
    /// Unknown top-level keys, kept so a newer cadApp's settings survive a write by this one.
    extra: Map<String, Value>,
    /// Unknown keys inside `panels`, kept for the same reason.
    panels_extra: Map<String, Value>,
}

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "for later settings (Phase 6, Phase 8) and tests")
)]
impl Settings {
    /// Unknown top-level keys, in file order.
    #[must_use]
    pub fn extra(&self) -> &Map<String, Value> {
        &self.extra
    }

    /// Stores an extra key. Refused (returns `false`) for a known key or a key that looks like a
    /// secret ([`is_secret_key`]); secret-looking keys nested inside `value` are dropped.
    pub fn insert_extra(&mut self, key: impl Into<String>, mut value: Value) -> bool {
        let key = key.into();
        if TOP_LEVEL_KEYS.contains(&key.as_str()) || is_secret_key(&key) {
            return false;
        }
        let mut dropped = Vec::new();
        strip_secrets(&mut value, &key, 0, &mut dropped);
        self.extra.insert(key, value);
        true
    }
}

/// The result of [`decode`].
#[derive(Debug)]
pub struct Decoded {
    /// The settings, with defaults for anything missing or bad.
    pub settings: Settings,
    /// The `schema_version` the file declared. Any non-negative integer counts, even one past
    /// `u32` (that is "newer"). A missing value, or one that isn't a non-negative integer
    /// (string, fraction, negative, null), is a bad field value and falls back to this build's
    /// version, like every other field (ADR 0009's per-field rule); the file isn't damaged.
    pub schema_version: u64,
    /// Names (dotted paths) of secret-looking keys that were dropped. Log names only.
    pub dropped_secret_keys: Vec<String>,
}

impl Decoded {
    /// Whether a newer cadApp wrote the file. Such a file is never overwritten (ADR 0009).
    #[must_use]
    pub fn is_newer(&self) -> bool {
        self.schema_version > u64::from(SCHEMA_VERSION)
    }
}

/// Errors from reading or writing settings. Messages never contain file contents.
#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    /// A file-system operation failed.
    #[error("couldn't {op} {path}: {source}", path = path.display())]
    Io {
        /// What was being done ("read", "create the folder", "write", "rename", ...).
        op: &'static str,
        /// The path involved.
        path: PathBuf,
        /// The OS error.
        #[source]
        source: std::io::Error,
    },
    /// The file isn't valid JSON (empty, truncated, not UTF-8, or malformed).
    #[error("settings file isn't valid JSON (line {line}, column {column})")]
    Parse {
        /// 1-based line of the problem (0 at end of input).
        line: usize,
        /// 1-based column of the problem.
        column: usize,
    },
    /// The file is valid JSON but not an object.
    #[error("settings file isn't a JSON object")]
    NotAnObject,
    /// The file is larger than [`MAX_FILE_BYTES`].
    #[error("settings file is too large ({len} bytes)")]
    TooLarge {
        /// Bytes read (at least `MAX_FILE_BYTES + 1`).
        len: u64,
    },
}

/// Something the user should be told about settings; the caller shows it as a toast.
///
/// Returned as values rather than posted to a window: settings load before any window (and its
/// `AppState` toast queue) exists, and the store stays free of GPUI so it's testable on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsNotice {
    /// The file was damaged and defaults are in use. `set_aside` says whether it was renamed to
    /// `settings.json.bad`.
    Damaged {
        /// Whether the rename to `settings.json.bad` worked.
        set_aside: bool,
    },
    /// A newer cadApp wrote the file; changes this session stay in memory.
    NewerVersion,
    /// Settings couldn't be saved; changes stay in memory.
    WriteFailed,
}

impl SettingsNotice {
    /// The toast for this notice. The damaged-file wording is fixed by ADR 0009.
    #[must_use]
    pub fn toast(self) -> Toast {
        match self {
            Self::Damaged { set_aside: true } => Toast::new(
                ToastKind::Warning,
                "Your settings file was damaged, so cadApp started with default settings.",
            ),
            Self::Damaged { set_aside: false } => Toast::new(
                ToastKind::Warning,
                "Your settings file was damaged, so cadApp started with default settings. It \
                 will be replaced when you change a setting.",
            ),
            Self::NewerVersion => Toast::new(
                ToastKind::Info,
                "Your settings were saved by a newer version of cadApp. Changes you make now \
                 won't be saved.",
            ),
            Self::WriteFailed => Toast::new(
                ToastKind::Error,
                "cadApp couldn't save your settings. Changes will last until you quit.",
            ),
        }
    }
}

/// Whether `key` looks like it holds a secret (ADR 0009 deny rule, case-insensitive): it equals
/// `api_key`, `token`, `secret` or `password`, or ends with `_key`, `_token`, `_secret` or
/// `_password`.
#[must_use]
pub fn is_secret_key(key: &str) -> bool {
    const EXACT: [&str; 4] = ["api_key", "token", "secret", "password"];
    const SUFFIX: [&str; 4] = ["_key", "_token", "_secret", "_password"];
    let k = key.to_lowercase();
    EXACT.contains(&k.as_str()) || SUFFIX.iter().any(|s| k.ends_with(s))
}

/// Removes secret-looking keys at any depth of `value`, recording their dotted paths.
fn strip_secrets(value: &mut Value, path: &str, depth: usize, dropped: &mut Vec<String>) {
    if depth >= MAX_EXTRA_DEPTH {
        if value.is_object() || value.is_array() {
            *value = Value::Null;
        }
        return;
    }
    match value {
        Value::Object(map) => {
            let mut kept = Map::new();
            for (k, mut v) in std::mem::take(map) {
                let child = format!("{path}.{k}");
                if is_secret_key(&k) {
                    dropped.push(child);
                } else {
                    strip_secrets(&mut v, &child, depth + 1, dropped);
                    kept.insert(k, v);
                }
            }
            *map = kept;
        }
        Value::Array(items) => {
            for (i, v) in items.iter_mut().enumerate() {
                strip_secrets(v, &format!("{path}[{i}]"), depth + 1, dropped);
            }
        }
        _ => {}
    }
}

/// Moves the unknown keys of `map` into `extra`, without secrets.
fn keep_unknown(
    map: Map<String, Value>,
    known: &[&str],
    prefix: &str,
    extra: &mut Map<String, Value>,
    dropped: &mut Vec<String>,
) {
    for (k, mut v) in map {
        if known.contains(&k.as_str()) {
            continue;
        }
        let path = if prefix.is_empty() {
            k.clone()
        } else {
            format!("{prefix}.{k}")
        };
        if is_secret_key(&k) {
            dropped.push(path);
        } else {
            strip_secrets(&mut v, &path, 1, dropped);
            extra.insert(k, v);
        }
    }
}

/// One migration step from schema `from` to `from + 1`, over the raw JSON. Version 0 never
/// shipped, so its step changes nothing.
fn migrate_step(from: u32, value: Map<String, Value>) -> Map<String, Value> {
    // Add `1 => migrate_v1_to_v2(value),` and so on as the schema grows.
    let _ = from;
    value
}

/// Parses a settings file. Never panics on any input.
///
/// # Errors
/// [`SettingsError::TooLarge`] past [`MAX_FILE_BYTES`], [`SettingsError::Parse`] for anything
/// that isn't JSON (including an empty or truncated file), and [`SettingsError::NotAnObject`].
pub fn decode(bytes: &[u8]) -> Result<Decoded, SettingsError> {
    let len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    if len > MAX_FILE_BYTES {
        return Err(SettingsError::TooLarge { len });
    }
    let value: Value = serde_json::from_slice(bytes).map_err(|e| SettingsError::Parse {
        line: e.line(),
        column: e.column(),
    })?;
    let Value::Object(mut map) = value else {
        return Err(SettingsError::NotAnObject);
    };
    let schema_version = map
        .get(KEY_SCHEMA)
        .and_then(Value::as_u64)
        .unwrap_or(u64::from(SCHEMA_VERSION));
    // Older files only (a newer one is loaded leniently, never migrated down).
    if let Ok(declared) = u32::try_from(schema_version) {
        for from in declared..SCHEMA_VERSION {
            map = migrate_step(from, map);
        }
    }

    let mut s = Settings::default();
    let mut dropped = Vec::new();
    if let Some(t) = map.get(KEY_THEME).and_then(ThemePref::from_json) {
        s.theme = t;
    }
    if let Some(u) = map.get(KEY_UNITS).and_then(Units::from_json) {
        s.units = u;
    }
    s.window_frame = map.get(KEY_WINDOW_FRAME).and_then(WindowFrame::from_json);
    if let Some(Value::Object(p)) = map.get(KEY_PANELS) {
        let intent = |k: &str| p.get(k).and_then(intent_from_json);
        let width = |k: &str| p.get(k).and_then(Value::as_f64);
        if let Some(i) = intent(KEY_SIDEBAR) {
            s.panels.sidebar = i;
        }
        if let Some(i) = intent(KEY_INSPECTOR) {
            s.panels.inspector = i;
        }
        if let Some(i) = intent(KEY_TIMELINE) {
            s.panels.timeline = i;
        }
        if let Some(w) = width(KEY_SIDEBAR_WIDTH) {
            s.panels.set_sidebar_width(narrow(w));
        }
        if let Some(w) = width(KEY_INSPECTOR_WIDTH) {
            s.panels.set_inspector_width(narrow(w));
        }
    }
    if let Some(Value::Object(p)) = map.get(KEY_PANELS).cloned() {
        keep_unknown(
            p,
            &PANEL_KEYS,
            KEY_PANELS,
            &mut s.panels_extra,
            &mut dropped,
        );
    }
    keep_unknown(map, &TOP_LEVEL_KEYS, "", &mut s.extra, &mut dropped);
    Ok(Decoded {
        settings: s,
        schema_version,
        dropped_secret_keys: dropped,
    })
}

/// f64 to f32. Out-of-range values become infinite, which the panel setters turn into the
/// default; everything else is clamped there.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the setters clamp and reject non-finite"
)]
fn narrow(w: f64) -> f32 {
    w as f32
}

/// The JSON form of `s`: known keys in a fixed order, then `extra` (without secrets).
#[must_use]
pub fn to_json(s: &Settings) -> Value {
    let mut panels = Map::new();
    panels.insert(KEY_SIDEBAR.into(), intent_str(s.panels.sidebar).into());
    panels.insert(
        KEY_SIDEBAR_WIDTH.into(),
        Value::from(f64::from(s.panels.sidebar_width())),
    );
    panels.insert(KEY_INSPECTOR.into(), intent_str(s.panels.inspector).into());
    panels.insert(
        KEY_INSPECTOR_WIDTH.into(),
        Value::from(f64::from(s.panels.inspector_width())),
    );
    panels.insert(KEY_TIMELINE.into(), intent_str(s.panels.timeline).into());
    let mut dropped = Vec::new();
    let mut panels_extra = Map::new();
    keep_unknown(
        s.panels_extra.clone(),
        &PANEL_KEYS,
        KEY_PANELS,
        &mut panels_extra,
        &mut dropped,
    );
    panels.extend(panels_extra);

    let mut o = Map::new();
    o.insert(KEY_SCHEMA.into(), SCHEMA_VERSION.into());
    o.insert(KEY_THEME.into(), s.theme.as_str().into());
    o.insert(KEY_UNITS.into(), s.units.as_str().into());
    o.insert(KEY_PANELS.into(), Value::Object(panels));
    o.insert(
        KEY_WINDOW_FRAME.into(),
        s.window_frame
            .as_ref()
            .map_or(Value::Null, WindowFrame::to_json),
    );
    let mut extra = Map::new();
    keep_unknown(
        s.extra.clone(),
        &TOP_LEVEL_KEYS,
        "",
        &mut extra,
        &mut dropped,
    );
    o.extend(extra);
    Value::Object(o)
}

/// The bytes of `settings.json`: pretty-printed UTF-8 JSON with a trailing newline.
///
/// # Errors
/// Only if `serde_json` fails to serialize a `Value`, which doesn't happen in practice.
pub fn encode(s: &Settings) -> Result<Vec<u8>, SettingsError> {
    let mut bytes = serde_json::to_vec_pretty(&to_json(s)).map_err(|e| SettingsError::Io {
        op: "encode",
        path: PathBuf::from(store::FILE_NAME),
        source: std::io::Error::other(e),
    })?;
    bytes.push(b'\n');
    Ok(bytes)
}
