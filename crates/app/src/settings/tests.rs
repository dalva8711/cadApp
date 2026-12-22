//! Settings model and persistence tests (task 2.33). Each test uses its own temporary config
//! folder passed in explicitly; nothing reads or sets `CADAPP_CONFIG_DIR` or touches the real
//! Application Support folder.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use cad_ui::shell::PanelIntent;
use proptest::prelude::*;
use serde_json::{Value, json};

use super::store::{
    self, BAD_FILE_NAME, DEBOUNCE, FILE_NAME, STALE_TMP_AGE, SettingsStore, TMP_FILE_PREFIX,
    resolve_config_dir, tmp_file_name,
};
use super::*;
use crate::identity::BUNDLE_ID;

/// A unique temporary folder, removed (after restoring permissions) on drop.
pub(super) struct TempDir(PathBuf);

impl TempDir {
    pub(super) fn new(name: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "cadapp-settings-test-{}-{n}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub(super) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        set_mode(&self.0, 0o700);
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt as _;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode));
}

fn settings_path(dir: &Path) -> PathBuf {
    dir.join(FILE_NAME)
}

fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

/// Every field away from its default.
fn everything_set() -> Settings {
    let mut s = Settings {
        theme: ThemePref::Dark,
        window_frame: WindowFrame::new(12.5, -40.0, 1280.0, 800.0),
        ..Settings::default()
    };
    s.panels.sidebar = PanelIntent::Closed;
    s.panels.inspector = PanelIntent::Open;
    s.panels.timeline = PanelIntent::Closed;
    s.panels.set_sidebar_width(287.3);
    s.panels.set_inspector_width(333.0);
    assert!(s.insert_extra("printer_profile", json!({"nozzle_mm": 0.4})));
    s
}

fn change(store: &mut SettingsStore, f: impl FnOnce(&mut Settings)) {
    assert!(store.update(Instant::now(), f), "expected a change");
}

// ---- Acceptance: round trip -------------------------------------------------------------------

#[test]
fn round_trip_through_the_file() {
    let tmp = TempDir::new("roundtrip");
    let mut store = SettingsStore::load(tmp.path()).store;
    let want = everything_set();
    change(&mut store, |s| *s = want.clone());
    assert!(store.flush().unwrap());
    let loaded = SettingsStore::load(tmp.path());
    assert_eq!(loaded.notices, []);
    assert!(loaded.problem.is_none());
    assert_eq!(loaded.store.settings(), &want);
}

#[test]
fn missing_file_gives_defaults_and_writes_nothing() {
    let tmp = TempDir::new("missing");
    let loaded = SettingsStore::load(tmp.path());
    assert_eq!(loaded.store.settings(), &Settings::default());
    assert_eq!(loaded.notices, []);
    assert!(loaded.problem.is_none());
    assert!(!loaded.store.is_dirty());
    assert!(!loaded.store.flush().unwrap());
    assert!(!settings_path(tmp.path()).exists());
}

#[test]
fn file_is_pretty_json_with_stable_key_order() {
    let tmp = TempDir::new("format");
    let mut store = SettingsStore::load(tmp.path()).store;
    change(&mut store, |s| s.theme = ThemePref::Light);
    store.flush().unwrap();
    let text = fs::read_to_string(settings_path(tmp.path())).unwrap();
    assert!(text.ends_with("}\n"), "{text}");
    assert!(text.contains("\n  \"theme\": \"light\""), "{text}");
    let keys: Vec<String> = match read_json(&settings_path(tmp.path())) {
        Value::Object(m) => m.keys().cloned().collect(),
        other => panic!("{other}"),
    };
    assert_eq!(
        keys,
        ["schema_version", "theme", "units", "panels", "window_frame"]
    );
    let v = read_json(&settings_path(tmp.path()));
    assert_eq!(v["schema_version"], json!(SCHEMA_VERSION));
    assert_eq!(v["units"], json!("mm"));
    assert_eq!(v["panels"]["sidebar"], json!("auto"));
    assert_eq!(v["window_frame"], Value::Null);
}

#[test]
fn folder_is_created_private() {
    use std::os::unix::fs::PermissionsExt as _;
    let tmp = TempDir::new("mode");
    let dir = tmp.path().join("nested").join(BUNDLE_ID);
    let mut store = SettingsStore::load(&dir).store;
    change(&mut store, |s| s.theme = ThemePref::Dark);
    store.flush().unwrap();
    let mode = fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o700);
}

// ---- Acceptance: unknown keys preserved -------------------------------------------------------

#[test]
fn unknown_keys_are_preserved_on_write() {
    let tmp = TempDir::new("unknown");
    let original = json!({
        "schema_version": 1,
        "theme": "dark",
        "future_top": {"a": [1, 2, {"b": null}], "c": "text"},
        "panels": {"sidebar": "open", "properties_visible": true},
        "another": 3.5,
    });
    fs::write(settings_path(tmp.path()), original.to_string()).unwrap();
    let mut store = SettingsStore::load(tmp.path()).store;
    assert_eq!(store.settings().extra().len(), 2);
    change(&mut store, |s| s.theme = ThemePref::Light);
    store.flush().unwrap();
    let v = read_json(&settings_path(tmp.path()));
    assert_eq!(v["theme"], json!("light"));
    assert_eq!(v["future_top"], original["future_top"]);
    assert_eq!(v["another"], json!(3.5));
    assert_eq!(v["panels"]["properties_visible"], json!(true));
    assert_eq!(v["panels"]["sidebar"], json!("open"));
}

#[test]
fn extra_cannot_shadow_a_known_key() {
    let mut s = Settings::default();
    assert!(!s.insert_extra("theme", json!("dark")));
    assert!(!s.insert_extra("schema_version", json!(7)));
    assert_eq!(s.extra().len(), 0);
}

// ---- Acceptance: damaged files ----------------------------------------------------------------

fn damaged_cases() -> Vec<(&'static str, Vec<u8>)> {
    let good = to_json(&everything_set()).to_string().into_bytes();
    let half = good.get(..good.len() / 2).unwrap().to_vec();
    vec![
        ("empty", Vec::new()),
        ("whitespace", b"  \n\t ".to_vec()),
        ("truncated", half),
        ("garbage", b"\x00\x01not json at all {{{".to_vec()),
        ("not utf-8", b"{\"theme\": \"\xff\xfe\"}".to_vec()),
        ("array", b"[1, 2, 3]".to_vec()),
        ("number", b"42".to_vec()),
        ("trailing junk", b"{\"theme\": \"dark\"} trailing".to_vec()),
        ("oversized", {
            let mut v = b"{\"pad\": \"".to_vec();
            v.extend(std::iter::repeat_n(
                b'a',
                usize::try_from(MAX_FILE_BYTES).unwrap(),
            ));
            v.extend_from_slice(b"\"}");
            v
        }),
    ]
}

#[test]
fn damaged_files_fall_back_to_defaults_and_are_set_aside() {
    for (name, bytes) in damaged_cases() {
        let tmp = TempDir::new("damaged");
        fs::write(settings_path(tmp.path()), &bytes).unwrap();
        let loaded = SettingsStore::load(tmp.path());
        assert_eq!(loaded.store.settings(), &Settings::default(), "{name}");
        assert_eq!(
            loaded.notices,
            vec![SettingsNotice::Damaged { set_aside: true }],
            "{name}"
        );
        assert!(loaded.problem.is_some(), "{name}");
        assert!(!settings_path(tmp.path()).exists(), "{name}: renamed away");
        assert_eq!(
            fs::read(tmp.path().join(BAD_FILE_NAME)).unwrap(),
            bytes,
            "{name}: .bad keeps the original bytes"
        );
        assert!(!loaded.store.is_dirty(), "{name}: nothing to write yet");
    }
}

#[test]
fn damaged_file_errors_are_typed() {
    let kind = |bytes: &[u8]| match decode(bytes) {
        Err(SettingsError::Parse { .. }) => "parse",
        Err(SettingsError::NotAnObject) => "not an object",
        Err(SettingsError::TooLarge { .. }) => "too large",
        Err(SettingsError::Io { .. }) => "io",
        Ok(_) => "ok",
    };
    assert_eq!(kind(b""), "parse");
    assert_eq!(kind(b"{\"theme\":"), "parse");
    assert_eq!(kind(b"\xff"), "parse");
    assert_eq!(kind(b"null"), "not an object");
    assert_eq!(kind(b"\"x\""), "not an object");
    let big = vec![b' '; usize::try_from(MAX_FILE_BYTES).unwrap() + 1];
    assert_eq!(kind(&big), "too large");
    let max = vec![b' '; usize::try_from(MAX_FILE_BYTES).unwrap()];
    assert_eq!(kind(&max), "parse", "exactly the limit is still read");
    assert_eq!(kind(b"{}"), "ok");
}

#[test]
fn damaged_file_replaces_an_older_bad_file() {
    let tmp = TempDir::new("oldbad");
    fs::write(tmp.path().join(BAD_FILE_NAME), b"old").unwrap();
    fs::write(settings_path(tmp.path()), b"{oops").unwrap();
    let loaded = SettingsStore::load(tmp.path());
    assert_eq!(
        loaded.notices,
        vec![SettingsNotice::Damaged { set_aside: true }]
    );
    assert_eq!(fs::read(tmp.path().join(BAD_FILE_NAME)).unwrap(), b"{oops");
}

#[test]
fn damaged_file_that_cannot_be_renamed_is_replaced_on_first_change() {
    let tmp = TempDir::new("norename");
    fs::write(settings_path(tmp.path()), b"{oops").unwrap();
    set_mode(tmp.path(), 0o500); // no rename inside the folder
    let loaded = SettingsStore::load(tmp.path());
    set_mode(tmp.path(), 0o700);
    assert_eq!(
        loaded.notices,
        vec![SettingsNotice::Damaged { set_aside: false }]
    );
    assert!(!tmp.path().join(BAD_FILE_NAME).exists());
    assert_eq!(fs::read(settings_path(tmp.path())).unwrap(), b"{oops");
    let mut store = loaded.store;
    assert!(!store.flush().unwrap(), "not replaced without a change");
    change(&mut store, |s| s.theme = ThemePref::Dark);
    assert!(store.flush().unwrap());
    assert_eq!(
        read_json(&settings_path(tmp.path()))["theme"],
        json!("dark")
    );
}

#[test]
fn unreadable_path_is_treated_as_damaged() {
    let tmp = TempDir::new("isdir");
    fs::create_dir(settings_path(tmp.path())).unwrap();
    let loaded = SettingsStore::load(tmp.path());
    assert_eq!(loaded.store.settings(), &Settings::default());
    assert!(matches!(loaded.problem, Some(SettingsError::Io { .. })));
    assert_eq!(loaded.notices.len(), 1);
}

#[test]
fn damaged_notice_toasts_use_the_adr_wording() {
    let set_aside = SettingsNotice::Damaged { set_aside: true }.toast();
    assert_eq!(set_aside.kind, cad_ui::model::ToastKind::Warning);
    assert_eq!(
        set_aside.message,
        "Your settings file was damaged, so cadApp started with default settings."
    );
    let kept = SettingsNotice::Damaged { set_aside: false }.toast();
    assert_eq!(
        kept.message,
        "Your settings file was damaged, so cadApp started with default settings. It will be \
         replaced when you change a setting."
    );
}

// ---- Lenient fields ---------------------------------------------------------------------------

#[test]
fn bad_field_values_fall_back_per_field() {
    let d = decode(
        json!({
            "schema_version": "one",
            "theme": 5,
            "units": "in",
            "panels": {
                "sidebar": "sideways",
                "sidebar_width": "wide",
                "inspector": "closed",
                "inspector_width": 1e300,
                "timeline": null,
            },
            "window_frame": {"x": 0, "y": 0, "width": -5, "height": 600},
        })
        .to_string()
        .as_bytes(),
    )
    .unwrap();
    let s = d.settings;
    assert_eq!(d.schema_version, u64::from(SCHEMA_VERSION));
    assert_eq!(s.theme, ThemePref::System);
    assert_eq!(s.units, Units::Millimeters);
    assert_eq!(s.panels.sidebar, PanelIntent::Auto);
    assert_eq!(
        s.panels.inspector,
        PanelIntent::Closed,
        "good fields still load"
    );
    assert_eq!(s.panels.timeline, PanelIntent::Auto);
    let defaults = PanelLayout::default();
    assert!((s.panels.sidebar_width() - defaults.sidebar_width()).abs() < f32::EPSILON);
    assert!((s.panels.inspector_width() - defaults.inspector_width()).abs() < f32::EPSILON);
    assert_eq!(s.window_frame, None);
    assert_eq!(s.extra().len(), 0, "known keys never land in extra");
}

#[test]
fn panel_widths_are_clamped_on_load() {
    let d = decode(br#"{"panels": {"sidebar_width": 5, "inspector_width": 9999}}"#).unwrap();
    let (min_s, _) = PanelLayout::SIDEBAR_RANGE;
    let (_, max_i) = PanelLayout::INSPECTOR_RANGE;
    assert!((d.settings.panels.sidebar_width() - min_s).abs() < f32::EPSILON);
    assert!((d.settings.panels.inspector_width() - max_i).abs() < f32::EPSILON);
}

#[test]
fn window_frame_validation() {
    let f = WindowFrame::new(1.0, 2.0, 960.0, 600.0).unwrap();
    assert_eq!(
        (f.x(), f.y(), f.width(), f.height()),
        (1.0, 2.0, 960.0, 600.0)
    );
    assert!(WindowFrame::new(-500.0, 30.0, 1.0, 1.0).is_some());
    assert!(WindowFrame::new(f64::NAN, 0.0, 960.0, 600.0).is_none());
    assert!(WindowFrame::new(0.0, f64::INFINITY, 960.0, 600.0).is_none());
    assert!(WindowFrame::new(0.0, 0.0, 0.0, 600.0).is_none());
    assert!(WindowFrame::new(0.0, 0.0, 960.0, -1.0).is_none());
    assert!(WindowFrame::new(WINDOW_FRAME_LIMIT * 2.0, 0.0, 960.0, 600.0).is_none());
    let d = decode(br#"{"window_frame": {"x": 1, "y": 2, "width": 3}}"#).unwrap();
    assert_eq!(d.settings.window_frame, None, "missing height");
}

/// The frame's display (a UUID) is additive: an old file without it loads, a good one round-trips,
/// and a bad one is forgotten without losing the frame.
#[test]
fn window_frame_display_is_optional_and_round_trips() {
    let old =
        decode(br#"{"window_frame": {"x": 1, "y": 2, "width": 960, "height": 600}}"#).unwrap();
    let f = old.settings.window_frame.clone().unwrap();
    assert_eq!(f.display(), None);
    let uuid = "0F5B6C2A-1111-4222-8333-444455556666";
    let s = Settings {
        window_frame: Some(f.on_display(Some(uuid.to_owned()))),
        ..Settings::default()
    };
    let back = decode(&encode(&s).unwrap()).unwrap().settings;
    assert_eq!(
        back.window_frame.as_ref().and_then(|f| f.display()),
        Some(uuid)
    );
    assert_eq!(back, s);
    let long = format!("\"{}\"", "x".repeat(200));
    for bad in ["7", "\"\"", "null", long.as_str()] {
        let json = format!(
            "{{\"window_frame\": {{\"x\": 1, \"y\": 2, \"width\": 960, \"height\": 600, \"display\": {bad}}}}}"
        );
        let f = decode(json.as_bytes())
            .unwrap()
            .settings
            .window_frame
            .unwrap();
        assert_eq!(f.display(), None, "{bad}");
        assert!((f.width() - 960.0).abs() < 1e-6, "{bad}");
    }
}

// ---- Versioning -------------------------------------------------------------------------------

#[test]
fn newer_schema_loads_but_is_never_overwritten() {
    let tmp = TempDir::new("newer");
    let original = br#"{"schema_version": 99, "theme": "dark", "new_thing": 1}"#;
    fs::write(settings_path(tmp.path()), original).unwrap();
    let loaded = SettingsStore::load(tmp.path());
    assert_eq!(loaded.notices, vec![SettingsNotice::NewerVersion]);
    let mut store = loaded.store;
    assert!(store.is_read_only());
    assert_eq!(store.settings().theme, ThemePref::Dark);
    assert!(store.update(Instant::now(), |s| s.theme = ThemePref::Light));
    assert_eq!(
        store.settings().theme,
        ThemePref::Light,
        "applies in memory"
    );
    assert!(!store.is_dirty());
    assert!(!store.flush().unwrap());
    assert!(
        store
            .pending_write(Instant::now() + DEBOUNCE * 2)
            .unwrap()
            .is_none()
    );
    assert_eq!(fs::read(settings_path(tmp.path())).unwrap(), original);
}

#[test]
fn older_or_missing_schema_version_loads_and_writes_the_current_one() {
    for text in [
        r#"{"theme": "dark"}"#,
        r#"{"schema_version": 0, "theme": "dark"}"#,
    ] {
        let tmp = TempDir::new("older");
        fs::write(settings_path(tmp.path()), text).unwrap();
        let loaded = SettingsStore::load(tmp.path());
        assert_eq!(loaded.notices, [], "{text}");
        let mut store = loaded.store;
        assert_eq!(store.settings().theme, ThemePref::Dark);
        change(&mut store, |s| s.theme = ThemePref::Light);
        store.flush().unwrap();
        assert_eq!(
            read_json(&settings_path(tmp.path()))["schema_version"],
            json!(SCHEMA_VERSION)
        );
    }
}

// ---- Acceptance: unwritable folder ------------------------------------------------------------

#[test]
fn unwritable_folder_gives_a_typed_error() {
    let tmp = TempDir::new("readonly");
    let mut store = SettingsStore::load(tmp.path()).store;
    change(&mut store, |s| s.theme = ThemePref::Dark);
    set_mode(tmp.path(), 0o500);
    let err = store.flush();
    set_mode(tmp.path(), 0o700);
    match err {
        Err(SettingsError::Io {
            op,
            ref path,
            ref source,
        }) => {
            assert_eq!(op, "create");
            assert_eq!(path, &tmp.path().join(tmp_file_name()));
            assert_eq!(source.kind(), std::io::ErrorKind::PermissionDenied);
        }
        other => panic!("expected an I/O error, got {other:?}"),
    }
    assert!(store.is_dirty(), "the change is kept for a later write");
    assert_eq!(store.settings().theme, ThemePref::Dark);
    assert!(store.flush().unwrap(), "works once the folder is writable");
}

#[test]
fn folder_that_cannot_be_created_gives_a_typed_error() {
    let tmp = TempDir::new("notadir");
    let file = tmp.path().join("file");
    fs::write(&file, b"x").unwrap();
    let mut store = SettingsStore::load(&file.join("cfg")).store;
    change(&mut store, |s| s.theme = ThemePref::Dark);
    assert!(matches!(
        store.flush(),
        Err(SettingsError::Io {
            op: "create the folder",
            ..
        })
    ));
}

// ---- Acceptance: atomic writes ----------------------------------------------------------------

#[test]
fn interrupted_write_leaves_the_old_file_whole() {
    let tmp = TempDir::new("atomic");
    let mut store = SettingsStore::load(tmp.path()).store;
    change(&mut store, |s| s.theme = ThemePref::Dark);
    store.flush().unwrap();
    let before = fs::read(settings_path(tmp.path())).unwrap();

    let new_bytes = encode(&everything_set()).unwrap();
    let cut = new_bytes.len() / 3;
    let result = store::write_atomic_with(tmp.path(), &new_bytes, Some(cut));
    assert!(matches!(result, Err(SettingsError::Io { op: "write", .. })));

    // The real file is untouched; only the temporary file has the partial bytes.
    assert_eq!(fs::read(settings_path(tmp.path())).unwrap(), before);
    assert_eq!(
        fs::read(tmp.path().join(tmp_file_name())).unwrap(),
        new_bytes.get(..cut).unwrap()
    );
    let loaded = SettingsStore::load(tmp.path());
    assert_eq!(loaded.notices, [], "the leftover temp file is ignored");
    assert_eq!(loaded.store.settings().theme, ThemePref::Dark);

    // The next write goes through the stale temp file and completes.
    let mut store = loaded.store;
    change(&mut store, |s| *s = everything_set());
    assert!(store.flush().unwrap());
    assert!(!tmp.path().join(tmp_file_name()).exists());
    assert_eq!(fs::read(settings_path(tmp.path())).unwrap(), new_bytes);
}

#[test]
fn failed_write_keeps_the_old_file() {
    let tmp = TempDir::new("failwrite");
    let mut store = SettingsStore::load(tmp.path()).store;
    change(&mut store, |s| s.theme = ThemePref::Dark);
    store.flush().unwrap();
    let before = fs::read(settings_path(tmp.path())).unwrap();
    fs::create_dir(tmp.path().join(tmp_file_name())).unwrap(); // the temp path can't be opened
    change(&mut store, |s| s.theme = ThemePref::Light);
    assert!(store.flush().is_err());
    assert_eq!(fs::read(settings_path(tmp.path())).unwrap(), before);
}

// ---- Debounce and write ordering --------------------------------------------------------------

#[test]
fn pending_write_waits_for_the_debounce_after_the_last_change() {
    let tmp = TempDir::new("pending");
    let mut store = SettingsStore::load(tmp.path()).store;
    let t0 = Instant::now();
    assert!(store.update(t0, |s| s.theme = ThemePref::Dark));
    assert!(store.pending_write(t0).unwrap().is_none());
    let almost = DEBOUNCE.saturating_sub(Duration::from_millis(1));
    assert!(store.pending_write(t0 + almost).unwrap().is_none());
    // Another change restarts the wait.
    let t1 = t0 + almost;
    assert!(store.update(t1, |s| s.theme = ThemePref::Light));
    assert!(store.pending_write(t0 + DEBOUNCE).unwrap().is_none());
    let write = store.pending_write(t1 + DEBOUNCE).unwrap().unwrap();
    assert!(write.write().unwrap());
    assert!(!store.is_dirty());
    assert!(store.pending_write(t1 + DEBOUNCE * 3).unwrap().is_none());
    assert_eq!(
        read_json(&settings_path(tmp.path()))["theme"],
        json!("light")
    );
}

#[test]
fn an_older_snapshot_never_replaces_a_newer_file() {
    let tmp = TempDir::new("order");
    let mut store = SettingsStore::load(tmp.path()).store;
    let t0 = Instant::now();
    store.update(t0, |s| s.theme = ThemePref::Dark);
    let old = store.pending_write(t0 + DEBOUNCE).unwrap().unwrap();
    store.update(t0, |s| s.theme = ThemePref::Light);
    let new = store.pending_write(t0 + DEBOUNCE).unwrap().unwrap();
    assert!(new.write().unwrap());
    assert!(!old.write().unwrap(), "stale snapshot skipped");
    assert_eq!(
        read_json(&settings_path(tmp.path()))["theme"],
        json!("light")
    );
}

// ---- Secrets (ADR 0009) -----------------------------------------------------------------------

#[test]
fn secret_key_rule() {
    for k in [
        "api_key",
        "API_KEY",
        "Token",
        "secret",
        "PASSWORD",
        "claude_api_key",
        "Auth_Token",
        "client_secret",
        "db_password",
    ] {
        assert!(is_secret_key(k), "{k}");
    }
    for k in [
        "theme",
        "keys",
        "tokenizer",
        "key_count",
        "secretary",
        "passwords_seen",
        "monkey",
        "sidebar_width",
    ] {
        assert!(!is_secret_key(k), "{k}");
    }
}

#[test]
fn serialized_settings_hold_no_secret() {
    let mut s = everything_set();
    assert!(!s.insert_extra("api_key", json!("sk-ant-123")));
    assert!(!s.insert_extra("Claude_Token", json!("sk-ant-456")));
    assert!(s.insert_extra(
        "nested",
        json!({"Password": "sk-ant-789", "ok": [{"x_secret": 1}]})
    ));
    let text = String::from_utf8(encode(&s).unwrap()).unwrap();
    assert!(!text.contains("sk-ant-"), "{text}");
    assert_no_denied_keys(&serde_json::from_str(&text).unwrap());
    assert_eq!(s.extra()["nested"], json!({"ok": [{}]}));
}

#[test]
fn secret_keys_in_a_file_are_dropped_on_load_and_never_written() {
    let tmp = TempDir::new("secrets");
    let text = json!({
        "theme": "dark",
        "API_KEY": "sk-ant-aaa",
        "My_Token": "sk-ant-bbb",
        "future": {"Secret": "sk-ant-ccc", "list": [{"db_PASSWORD": "x"}, 1], "keep": 2},
        "panels": {"sidebar": "open", "Panel_Secret": "sk-ant-ddd"},
    });
    fs::write(settings_path(tmp.path()), text.to_string()).unwrap();
    let mut store = SettingsStore::load(tmp.path()).store;
    change(&mut store, |s| s.theme = ThemePref::Light);
    store.flush().unwrap();
    let out = fs::read_to_string(settings_path(tmp.path())).unwrap();
    assert!(!out.contains("sk-ant-"), "{out}");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_no_denied_keys(&v);
    assert_eq!(v["future"], json!({"list": [{}, 1], "keep": 2}));
    assert_eq!(v["panels"]["sidebar"], json!("open"));
}

#[test]
fn dropped_secret_keys_are_reported_by_name_only() {
    let d = decode(br#"{"api_key": "sk-ant-x", "a": {"b_token": 1}}"#).unwrap();
    assert_eq!(d.dropped_secret_keys, vec!["api_key", "a.b_token"]);
}

fn assert_no_denied_keys(v: &Value) {
    match v {
        Value::Object(m) => {
            for (k, child) in m {
                assert!(!is_secret_key(k), "denied key {k} written");
                assert_no_denied_keys(child);
            }
        }
        Value::Array(items) => items.iter().for_each(assert_no_denied_keys),
        _ => {}
    }
}

// ---- Config folder ----------------------------------------------------------------------------

#[test]
fn config_folder_resolution() {
    let support = || Some(PathBuf::from("/Users/x/Library/Application Support"));
    assert_eq!(
        resolve_config_dir(Some("/tmp/cfg".into()), true, support),
        PathBuf::from("/tmp/cfg"),
        "an absolute override wins, even under SELFTEST"
    );
    assert_eq!(
        resolve_config_dir(Some("relative/cfg".into()), false, support),
        PathBuf::from("/Users/x/Library/Application Support").join(BUNDLE_ID),
        "a relative override is ignored"
    );
    assert_eq!(
        resolve_config_dir(Some("".into()), false, support),
        PathBuf::from("/Users/x/Library/Application Support").join(BUNDLE_ID),
        "an empty override is ignored"
    );
    let selftest = resolve_config_dir(None, true, || panic!("SELFTEST never asks"));
    assert!(
        selftest.starts_with(std::env::temp_dir()),
        "{}",
        selftest.display()
    );
    let none = resolve_config_dir(None, false, || None);
    assert!(none.starts_with(std::env::temp_dir()));
}

// ---- Fuzz-style: nothing reachable from file content panics -----------------------------------

fn arb_json() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        any::<f64>().prop_map(Value::from),
        "[a-z_A-Z]{0,12}".prop_map(Value::from),
    ];
    leaf.prop_recursive(4, 48, 6, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..6).prop_map(Value::from),
            prop::collection::btree_map(
                prop_oneof![
                    Just("theme".to_owned()),
                    Just("units".to_owned()),
                    Just("panels".to_owned()),
                    Just("window_frame".to_owned()),
                    Just("schema_version".to_owned()),
                    Just("sidebar_width".to_owned()),
                    Just("x".to_owned()),
                    Just("width".to_owned()),
                    Just("api_key".to_owned()),
                    "[a-zA-Z_]{1,10}",
                ],
                inner,
                0..6
            )
            .prop_map(|m| Value::Object(m.into_iter().collect())),
        ]
    })
}

proptest! {
    #[test]
    fn decode_never_panics_on_bytes(bytes in prop::collection::vec(any::<u8>(), 0..512)) {
        let _ = decode(&bytes);
    }

    #[test]
    fn any_json_object_decodes_and_re_encodes(v in arb_json()) {
        let bytes = v.to_string().into_bytes();
        if let Ok(d) = decode(&bytes) {
            // Whatever loaded is stable through a write and a reload.
            let again = decode(&encode(&d.settings).unwrap()).unwrap();
            prop_assert_eq!(again.settings, d.settings);
            prop_assert!(again.dropped_secret_keys.is_empty());
        } else {
            prop_assert!(!v.is_object());
        }
    }

    #[test]
    fn settings_round_trip(
        theme in prop_oneof![Just(ThemePref::System), Just(ThemePref::Light), Just(ThemePref::Dark)],
        intents in prop::array::uniform3(prop_oneof![
            Just(PanelIntent::Auto), Just(PanelIntent::Open), Just(PanelIntent::Closed)
        ]),
        widths in (any::<f32>(), any::<f32>()),
        frame in prop::option::of((-2e5f64..2e5, -2e5f64..2e5, -10f64..2e5, -10f64..2e5)),
    ) {
        let mut s = Settings { theme, ..Settings::default() };
        s.panels.sidebar = intents[0];
        s.panels.inspector = intents[1];
        s.panels.timeline = intents[2];
        s.panels.set_sidebar_width(widths.0);
        s.panels.set_inspector_width(widths.1);
        s.window_frame = frame.and_then(|(x, y, w, h)| WindowFrame::new(x, y, w, h));
        let d = decode(&encode(&s).unwrap()).unwrap();
        prop_assert_eq!(d.settings, s);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// The whole load path (read, decode, rename) on random file contents.
    #[test]
    fn load_never_panics_on_random_files(bytes in prop::collection::vec(any::<u8>(), 0..256)) {
        let tmp = TempDir::new("fuzz");
        fs::write(settings_path(tmp.path()), &bytes).unwrap();
        let loaded = SettingsStore::load(tmp.path());
        if loaded.problem.is_some() {
            prop_assert_eq!(&loaded.notices, &vec![SettingsNotice::Damaged { set_aside: true }]);
            prop_assert_eq!(loaded.store.settings(), &Settings::default());
        }
    }
}

// ---- Review fixes -----------------------------------------------------------------------------

#[test]
fn schema_version_edge_cases() {
    let version = |text: &str| {
        let d = decode(text.as_bytes()).unwrap();
        (d.schema_version, d.is_newer())
    };
    let current = u64::from(SCHEMA_VERSION);
    assert_eq!(version(r#"{"schema_version": 2}"#), (2, true));
    assert_eq!(
        version(r#"{"schema_version": 4294967296}"#),
        (4_294_967_296, true),
        "past u32"
    );
    assert!(version(r#"{"schema_version": 18446744073709551615}"#).1);
    for bad in [r#""2""#, "1.5", "-1", "null", "true", "[2]", "1e2"] {
        let text = format!(r#"{{"schema_version": {bad}, "theme": "dark"}}"#);
        let d = decode(text.as_bytes()).unwrap();
        assert_eq!((d.schema_version, d.is_newer()), (current, false), "{bad}");
        assert_eq!(
            d.settings.theme,
            ThemePref::Dark,
            "{bad}: the rest still loads"
        );
    }
}

#[test]
fn a_huge_schema_version_makes_the_store_read_only() {
    let tmp = TempDir::new("hugever");
    let original = br#"{"schema_version": 99999999999, "theme": "dark"}"#;
    fs::write(settings_path(tmp.path()), original).unwrap();
    let loaded = SettingsStore::load(tmp.path());
    assert_eq!(loaded.notices, vec![SettingsNotice::NewerVersion]);
    let mut store = loaded.store;
    assert!(store.update(Instant::now(), |s| s.theme = ThemePref::Light));
    assert!(!store.flush().unwrap());
    assert_eq!(fs::read(settings_path(tmp.path())).unwrap(), original);
}

#[test]
fn leftover_temp_file_permissions_and_symlinks_do_not_carry_over() {
    use std::os::unix::fs::PermissionsExt as _;
    let tmp = TempDir::new("tmpperm");
    // A leftover world-readable temp file.
    let leftover = tmp.path().join(tmp_file_name());
    fs::write(&leftover, b"old").unwrap();
    set_mode(&leftover, 0o644);
    let mut store = SettingsStore::load(tmp.path()).store;
    change(&mut store, |s| s.theme = ThemePref::Dark);
    assert!(store.flush().unwrap());
    let mode = fs::metadata(settings_path(tmp.path()))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600);

    // A symlink planted at the temp path: the link is replaced, its target untouched.
    let victim = tmp.path().join("victim");
    fs::write(&victim, b"keep me").unwrap();
    std::os::unix::fs::symlink(&victim, &leftover).unwrap();
    change(&mut store, |s| s.theme = ThemePref::Light);
    assert!(store.flush().unwrap());
    assert_eq!(fs::read(&victim).unwrap(), b"keep me");
    assert_eq!(
        read_json(&settings_path(tmp.path()))["theme"],
        json!("light")
    );
    assert!(
        fs::symlink_metadata(&leftover).is_err(),
        "temp path gone after the rename"
    );
}

#[test]
fn stale_temp_files_are_cleaned_up_at_load() {
    let tmp = TempDir::new("stale");
    let old_time = std::time::SystemTime::now() - STALE_TMP_AGE * 2;
    let stale = tmp.path().join(format!("{TMP_FILE_PREFIX}.12345"));
    let bare = tmp.path().join(TMP_FILE_PREFIX);
    let fresh = tmp.path().join(format!("{TMP_FILE_PREFIX}.67890"));
    let other = tmp.path().join("notes.txt");
    for p in [&stale, &bare, &fresh, &other] {
        fs::write(p, b"x").unwrap();
    }
    for p in [&stale, &bare, &other] {
        fs::File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(old_time)
            .unwrap();
    }
    let loaded = SettingsStore::load(tmp.path());
    assert_eq!(loaded.notices, []);
    assert!(!stale.exists() && !bare.exists(), "old temp files removed");
    assert!(fresh.exists(), "a recent one may belong to another process");
    assert!(other.exists(), "other files are left alone");
}

#[test]
fn is_dirty_does_not_wait_for_a_write_in_flight() {
    let tmp = TempDir::new("lockfree");
    let mut store = SettingsStore::load(tmp.path()).store;
    let t0 = Instant::now();
    store.update(t0, |s| s.theme = ThemePref::Dark);
    let write = store.pending_write(t0 + DEBOUNCE).unwrap().unwrap();
    // Hold the write lock on another thread, as a slow background fsync would.
    let (held_tx, held_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let handle = std::thread::spawn(move || {
        write.write_holding(|| {
            held_tx.send(()).unwrap();
            release_rx.recv().unwrap();
        })
    });
    held_rx.recv().unwrap();
    // Ask from another thread with a timeout, so a regression fails instead of hanging.
    let answer = std::thread::scope(|scope| {
        let (tx, rx) = std::sync::mpsc::channel();
        let store = &store;
        scope.spawn(move || tx.send(store.is_dirty()));
        let answer = rx.recv_timeout(Duration::from_secs(2));
        release_tx.send(()).unwrap();
        answer
    });
    assert_eq!(answer, Ok(true), "answered while the lock is held");
    assert!(handle.join().unwrap().unwrap());
    assert!(!store.is_dirty());
}
