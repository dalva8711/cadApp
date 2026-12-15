//! `settings.json` on disk (ADR 0009): where it lives, the load with the damaged-file policy,
//! and debounced, atomic writes.
//!
//! The store is plain Rust with an injected clock (`now: Instant` arguments), so the debounce,
//! the damaged-file policy and atomicity are unit-tested without GPUI or real sleeps. Writes
//! are split in two: [`SettingsStore::pending_write`] takes a snapshot on the owning thread, and
//! [`PendingWrite::write`] does the I/O anywhere (the app runs it on a background thread).
//! Writes are ordered by a generation number under one lock, so an older snapshot can never
//! replace a newer file, and [`SettingsStore::flush`] (on quit) waits for a write in flight.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::{MAX_FILE_BYTES, Settings, SettingsError, SettingsNotice, decode, encode};
use crate::identity::BUNDLE_ID;

/// The settings file's name inside the config folder.
pub const FILE_NAME: &str = "settings.json";
/// Where a damaged file is set aside (replacing any older one).
pub const BAD_FILE_NAME: &str = "settings.json.bad";
/// Prefix of the temporary file each write goes through before the atomic rename. The full
/// name adds the process ID ([`tmp_file_name`]), so two cadApp processes never share one.
pub const TMP_FILE_PREFIX: &str = "settings.json.tmp";
/// Stale temporary files (from a crash) older than this are removed at load. Younger ones may
/// belong to another cadApp process that is writing right now.
pub const STALE_TMP_AGE: Duration = Duration::from_secs(60);

/// This process's temporary file name: `settings.json.tmp.<pid>`.
#[must_use]
pub fn tmp_file_name() -> String {
    format!("{TMP_FILE_PREFIX}.{}", std::process::id())
}
/// Environment variable that replaces the whole config folder (an absolute path).
pub const CONFIG_DIR_ENV: &str = "CADAPP_CONFIG_DIR";
/// How long after the last change a write happens.
pub const DEBOUNCE: Duration = Duration::from_millis(500);

/// The config folder for this process: `$CADAPP_CONFIG_DIR` if it's an absolute path, a
/// per-process temporary folder under `SELFTEST=1` (so the self-test never touches real
/// settings), otherwise `~/Library/Application Support/<bundle id>`.
///
/// This is the only place that reads the environment; everything else takes the folder as an
/// argument.
#[must_use]
pub fn config_dir() -> PathBuf {
    resolve_config_dir(
        std::env::var_os(CONFIG_DIR_ENV),
        std::env::var("SELFTEST").as_deref() == Ok("1"),
        application_support_dir,
    )
}

/// The pure part of [`config_dir`].
#[must_use]
pub fn resolve_config_dir(
    override_dir: Option<OsString>,
    selftest: bool,
    application_support: impl FnOnce() -> Option<PathBuf>,
) -> PathBuf {
    if let Some(dir) = override_dir {
        let dir = PathBuf::from(dir);
        if dir.is_absolute() {
            return dir;
        }
        eprintln!("settings: ignoring {CONFIG_DIR_ENV}: not an absolute path");
    }
    if selftest {
        return std::env::temp_dir().join(format!("{BUNDLE_ID}.selftest-{}", std::process::id()));
    }
    if let Some(base) = application_support() {
        return base.join(BUNDLE_ID);
    }
    let dir = std::env::temp_dir().join(BUNDLE_ID);
    eprintln!(
        "settings: no Application Support folder; using {} (the system may clear it)",
        dir.display()
    );
    dir
}

/// `~/Library/Application Support` from `NSFileManager`, falling back to `$HOME`.
fn application_support_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::{NSFileManager, NSSearchPathDirectory, NSSearchPathDomainMask};
        let urls = NSFileManager::defaultManager().URLsForDirectory_inDomains(
            NSSearchPathDirectory::ApplicationSupportDirectory,
            NSSearchPathDomainMask::UserDomainMask,
        );
        if let Some(path) = urls.firstObject().and_then(|url| url.path()) {
            return Some(PathBuf::from(path.to_string()));
        }
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    home.is_absolute()
        .then(|| home.join("Library").join("Application Support"))
}

/// What [`SettingsStore::load`] found.
#[derive(Debug)]
pub struct Loaded {
    /// The store, holding the loaded settings (or defaults).
    pub store: SettingsStore,
    /// Toasts to show once a window exists.
    pub notices: Vec<SettingsNotice>,
    /// Why the file was treated as damaged (already logged). `None` when it loaded or was
    /// missing.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "logged in `load`; tests match on it")
    )]
    pub problem: Option<SettingsError>,
}

/// Owns the settings and their file.
#[derive(Debug)]
pub struct SettingsStore {
    dir: PathBuf,
    settings: Settings,
    /// A newer cadApp wrote the file: changes stay in memory and nothing is ever written.
    read_only: bool,
    /// Bumped on every change.
    generation: u64,
    /// When the last change happened (for the debounce).
    changed_at: Option<Instant>,
    /// The generation on disk and the lock that serializes writes.
    written: Arc<Written>,
}

impl SettingsStore {
    /// Loads `dir/settings.json`. Never fails and never panics: a missing file gives defaults;
    /// an unreadable, empty, truncated, non-UTF-8, malformed or oversized file gives defaults,
    /// is renamed to `settings.json.bad`, and adds a [`SettingsNotice::Damaged`]. Nothing is
    /// written here; a file that couldn't be set aside is replaced on the first change.
    #[must_use]
    pub fn load(dir: &Path) -> Loaded {
        remove_stale_tmp_files(dir);
        let path = dir.join(FILE_NAME);
        let mut notices = Vec::new();
        let mut problem = None;
        let mut settings = Settings::default();
        let mut read_only = false;
        match read_bounded(&path).and_then(|bytes| bytes.map(|b| decode(&b)).transpose()) {
            Ok(None) => {}
            Ok(Some(decoded)) => {
                for key in &decoded.dropped_secret_keys {
                    eprintln!("settings: dropped secret-looking key {key:?}");
                }
                if decoded.is_newer() {
                    read_only = true;
                    notices.push(SettingsNotice::NewerVersion);
                }
                settings = decoded.settings;
            }
            Err(e) => {
                let set_aside = fs::rename(&path, dir.join(BAD_FILE_NAME)).is_ok();
                eprintln!(
                    "settings: {e}; using defaults ({})",
                    if set_aside {
                        "damaged file renamed to settings.json.bad"
                    } else {
                        "damaged file could not be renamed"
                    }
                );
                notices.push(SettingsNotice::Damaged { set_aside });
                problem = Some(e);
            }
        }
        Loaded {
            store: Self {
                dir: dir.to_path_buf(),
                settings,
                read_only,
                generation: 0,
                changed_at: None,
                written: Arc::new(Written::default()),
            },
            notices,
            problem,
        }
    }

    /// The current settings.
    #[must_use]
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Whether a newer cadApp's file was loaded, so nothing will be written this session.
    #[must_use]
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Applies `f`. Returns whether anything changed; only a change starts the debounce.
    pub fn update(&mut self, now: Instant, f: impl FnOnce(&mut Settings)) -> bool {
        let before = self.settings.clone();
        f(&mut self.settings);
        if self.settings == before {
            return false;
        }
        self.generation = self.generation.saturating_add(1);
        self.changed_at = Some(now);
        true
    }

    /// Whether there are changes not yet on disk (always `false` when read-only).
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        // Lock-free: a background write holds the lock through `F_FULLFSYNC`, which can take
        // a while, and this runs on the main thread.
        !self.read_only && self.generation > self.written.on_disk.load(Ordering::Acquire)
    }

    /// A snapshot to write, if there are unsaved changes and [`DEBOUNCE`] has passed since the
    /// last one.
    ///
    /// # Errors
    /// Only if encoding fails (see [`encode`]).
    pub fn pending_write(&self, now: Instant) -> Result<Option<PendingWrite>, SettingsError> {
        let quiet = self
            .changed_at
            .is_none_or(|t| now.saturating_duration_since(t) >= DEBOUNCE);
        if quiet && self.is_dirty() {
            self.snapshot().map(Some)
        } else {
            Ok(None)
        }
    }

    /// Writes unsaved changes now, ignoring the debounce (quit). Waits for a write in flight.
    /// Returns whether a file was written.
    ///
    /// # Errors
    /// [`SettingsError::Io`] if the folder or file can't be written.
    pub fn flush(&self) -> Result<bool, SettingsError> {
        if !self.is_dirty() {
            return Ok(false);
        }
        self.snapshot()?.write()
    }

    fn snapshot(&self) -> Result<PendingWrite, SettingsError> {
        Ok(PendingWrite {
            dir: self.dir.clone(),
            bytes: encode(&self.settings)?,
            generation: self.generation,
            written: Arc::clone(&self.written),
        })
    }
}

/// One write of `settings.json`, ready to run on any thread.
#[derive(Debug)]
pub struct PendingWrite {
    dir: PathBuf,
    bytes: Vec<u8>,
    generation: u64,
    written: Arc<Written>,
}

/// Shared by the store and its pending writes.
#[derive(Debug, Default)]
struct Written {
    /// Held for the whole of each write, so writes never overlap.
    lock: Mutex<()>,
    /// The generation on disk. Changed only under `lock`, after a successful rename; read
    /// without it.
    on_disk: AtomicU64,
}

impl PendingWrite {
    /// Writes the snapshot atomically, unless a newer one is already on disk. Returns whether a
    /// file was written.
    ///
    /// # Errors
    /// [`SettingsError::Io`] if the folder or file can't be written. The old file is untouched.
    pub fn write(self) -> Result<bool, SettingsError> {
        self.write_inner(|| {})
    }

    /// [`PendingWrite::write`] that calls `while_locked` once it holds the write lock (tests
    /// use it to stand in for a slow fsync).
    #[cfg(test)]
    pub(super) fn write_holding(self, while_locked: impl FnOnce()) -> Result<bool, SettingsError> {
        self.write_inner(while_locked)
    }

    fn write_inner(self, while_locked: impl FnOnce()) -> Result<bool, SettingsError> {
        // The lock guards no data a panic could leave half-changed, so a poisoned lock is used
        // as is.
        let _guard = self
            .written
            .lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        while_locked();
        if self.written.on_disk.load(Ordering::Acquire) >= self.generation {
            return Ok(false);
        }
        write_atomic(&self.dir, &self.bytes)?;
        self.written
            .on_disk
            .store(self.generation, Ordering::Release);
        Ok(true)
    }
}

/// Best effort: removes `settings.json.tmp*` files left by a crash, if they are older than
/// [`STALE_TMP_AGE`]. Errors are ignored.
fn remove_stale_tmp_files(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with(TMP_FILE_PREFIX) {
            continue;
        }
        // `symlink_metadata`: judge the link itself, never what it points to.
        let old = fs::symlink_metadata(entry.path())
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age >= STALE_TMP_AGE);
        if old {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Reads at most `MAX_FILE_BYTES + 1` bytes; `Ok(None)` if the file doesn't exist.
fn read_bounded(path: &Path) -> Result<Option<Vec<u8>>, SettingsError> {
    let io_err = |source| SettingsError::Io {
        op: "read",
        path: path.to_path_buf(),
        source,
    };
    let file = match File::open(path) {
        Ok(f) => f,
        // No file, or no folder at all (a file where the folder should be): nothing to load.
        // A later write reports the folder problem.
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            return Ok(None);
        }
        Err(e) => return Err(io_err(e)),
    };
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(io_err)?;
    Ok(Some(bytes))
}

/// Writes `dir/settings.json` atomically: the bytes go to `settings.json.tmp.<pid>` in the same
/// folder, are synced, then renamed over the old file (atomic on APFS). The folder is created
/// with mode 0700 if missing. A leftover temporary file (or a symlink in its place) is removed
/// first and the new one is created exclusively with mode 0600, so neither old permissions nor
/// a planted link carry over.
///
/// # Errors
/// [`SettingsError::Io`] naming the step that failed. The old file is left as it was.
pub fn write_atomic(dir: &Path, bytes: &[u8]) -> Result<(), SettingsError> {
    write_atomic_with(dir, bytes, None)
}

/// [`write_atomic`] with a fault hook for tests: `Some(n)` writes only the first `n` bytes to
/// the temporary file and stops there, as if the process had died mid-write.
pub(super) fn write_atomic_with(
    dir: &Path,
    bytes: &[u8],
    interrupt_after: Option<usize>,
) -> Result<(), SettingsError> {
    let err = |op: &'static str, path: &Path| {
        let path = path.to_path_buf();
        move |source| SettingsError::Io { op, path, source }
    };
    create_dir(dir).map_err(err("create the folder", dir))?;
    let tmp = dir.join(tmp_file_name());
    let target = dir.join(FILE_NAME);
    match fs::remove_file(&tmp) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(err("remove", &tmp)(e)),
        _ => {}
    }
    let mut file = open_tmp(&tmp).map_err(err("create", &tmp))?;
    if let Some(n) = interrupt_after {
        let partial = bytes.get(..n).unwrap_or(bytes);
        file.write_all(partial).map_err(err("write", &tmp))?;
        return Err(SettingsError::Io {
            op: "write",
            path: tmp,
            source: io::Error::from(io::ErrorKind::Interrupted),
        });
    }
    let synced = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let result = synced
        .map_err(err("write", &tmp))
        .and_then(|()| fs::rename(&tmp, &target).map_err(err("rename", &tmp)));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    } else if let Ok(d) = File::open(dir) {
        // Persist the rename itself; best effort.
        let _ = d.sync_all();
    }
    result
}

fn create_dir(dir: &Path) -> io::Result<()> {
    let mut b = fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        b.mode(0o700);
    }
    b.create(dir)
}

fn open_tmp(path: &Path) -> io::Result<File> {
    let mut o = OpenOptions::new();
    // `create_new` (O_CREAT | O_EXCL) never follows a symlink and never reuses a file.
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        o.mode(0o600);
    }
    o.open(path)
}
