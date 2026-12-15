//! The GPUI side of settings: one app-wide [`SettingsModel`] entity, registered as a global.
//!
//! - [`init`] loads the file at startup (synchronous; it's small) and flushes unsaved changes
//!   when the app quits.
//! - [`SettingsModel::change`] applies a change, notifies observers, and (re)starts the
//!   debounce timer; when it fires the write runs on a background thread. The timer and the
//!   store's clock both use the executor's clock, so GPUI tests drive them with
//!   `advance_clock`.
//! - Notices (damaged file, newer version, write failure) wait in the model until a window's
//!   `AppState` drains them into its toast queue ([`SettingsModel::take_notices`]).

use std::path::Path;

use gpui::{App, AppContext as _, Context, Entity, Global, Task};

use super::store::{self, DEBOUNCE, SettingsStore};
use super::{Settings, SettingsError, SettingsNotice};

/// App-wide settings with persistence.
pub struct SettingsModel {
    store: SettingsStore,
    notices: Vec<SettingsNotice>,
    /// The debounce timer and the write it leads to. Replacing it cancels the old timer.
    write_task: Option<Task<()>>,
    /// Whether the user has been told that writing failed (told once until a write works).
    write_failure_reported: bool,
}

struct GlobalSettings(Entity<SettingsModel>);

impl Global for GlobalSettings {}

/// Loads settings from the process's config folder ([`store::config_dir`]) and registers the
/// global model.
pub fn init(cx: &mut App) -> Entity<SettingsModel> {
    install(&store::config_dir(), cx)
}

/// Loads settings from `dir` and registers the global model (tests pass a temporary folder).
pub fn install(dir: &Path, cx: &mut App) -> Entity<SettingsModel> {
    let loaded = SettingsStore::load(dir);
    let model = cx.new(|cx| {
        cx.on_app_quit(|model: &mut SettingsModel, _| {
            model.flush_now();
            async {}
        })
        .detach();
        SettingsModel {
            store: loaded.store,
            notices: loaded.notices,
            write_task: None,
            write_failure_reported: false,
        }
    });
    cx.set_global(GlobalSettings(model.clone()));
    model
}

/// The global model, if [`init`] has run.
#[must_use]
pub fn global(cx: &App) -> Option<Entity<SettingsModel>> {
    cx.try_global::<GlobalSettings>().map(|g| g.0.clone())
}

/// Writes pending changes of the global model now. For exits that skip `on_app_quit`
/// (`std::process::exit` in SELFTEST).
pub fn flush_global(cx: &mut App) {
    if let Some(model) = global(cx) {
        model.update(cx, |m, _| m.flush_now());
    }
}

impl SettingsModel {
    /// The current settings.
    #[must_use]
    pub fn settings(&self) -> &Settings {
        self.store.settings()
    }

    /// The underlying store (read-only).
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the Settings window (2.34) and tests")
    )]
    #[must_use]
    pub fn store(&self) -> &SettingsStore {
        &self.store
    }

    /// Applies `f`. If anything changed, notifies observers and schedules a write
    /// [`DEBOUNCE`] after the last change.
    pub fn change(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Settings)) {
        let now = cx.background_executor().now();
        if self.store.update(now, f) {
            cx.notify();
            self.schedule_write(cx);
        }
    }

    /// Notices not yet shown; the caller turns them into toasts.
    pub fn take_notices(&mut self) -> Vec<SettingsNotice> {
        std::mem::take(&mut self.notices)
    }

    /// Writes unsaved changes now (on quit). Errors are logged; there's no window to tell.
    pub fn flush_now(&mut self) {
        self.write_task = None;
        if let Err(e) = self.store.flush() {
            eprintln!("settings: couldn't save on quit: {e}");
        }
    }

    fn schedule_write(&mut self, cx: &mut Context<Self>) {
        if self.store.is_read_only() {
            return;
        }
        let timer = cx.background_executor().timer(DEBOUNCE);
        self.write_task = Some(cx.spawn(async move |this, cx| {
            timer.await;
            let pending = this.update(cx, |m, cx| {
                m.store.pending_write(cx.background_executor().now())
            });
            let result = match pending {
                Err(_) => return, // the model is gone
                Ok(Ok(None)) => {
                    // Not due yet (a timer can't fire early, but stay safe): try again.
                    let _ = this.update(cx, |m, cx| {
                        if m.store.is_dirty() {
                            m.schedule_write(cx);
                        }
                    });
                    return;
                }
                Ok(Ok(Some(write))) => {
                    cx.background_executor()
                        .spawn(async move { write.write() })
                        .await
                }
                Ok(Err(e)) => Err(e),
            };
            let _ = this.update(cx, |m, cx| m.on_write_result(result, cx));
        }));
    }

    fn on_write_result(&mut self, result: Result<bool, SettingsError>, cx: &mut Context<Self>) {
        match result {
            Ok(_) => self.write_failure_reported = false,
            Err(e) => {
                eprintln!("settings: couldn't save: {e}");
                if !std::mem::replace(&mut self.write_failure_reported, true) {
                    self.notices.push(SettingsNotice::WriteFailed);
                    cx.notify();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::ThemePref;
    use super::super::tests::TempDir;
    use super::*;
    use gpui::TestAppContext;

    fn file_theme(dir: &Path) -> Option<String> {
        let bytes = std::fs::read(dir.join(store::FILE_NAME)).ok()?;
        let v: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
        v.get("theme")?.as_str().map(str::to_owned)
    }

    /// The write happens `DEBOUNCE` after the last change, not the first, and only once.
    #[gpui::test]
    fn writes_are_debounced_on_the_executor_clock(cx: &mut TestAppContext) {
        let tmp = TempDir::new("debounce");
        let model = cx.update(|cx| install(tmp.path(), cx));
        model.update(cx, |m, cx| m.change(cx, |s| s.theme = ThemePref::Dark));
        cx.executor().advance_clock(DEBOUNCE / 2);
        cx.run_until_parked();
        assert_eq!(file_theme(tmp.path()), None, "nothing written mid-debounce");
        // A second change restarts the timer.
        model.update(cx, |m, cx| m.change(cx, |s| s.theme = ThemePref::Light));
        cx.executor().advance_clock(DEBOUNCE / 2 + DEBOUNCE / 4);
        cx.run_until_parked();
        assert_eq!(file_theme(tmp.path()), None, "the timer restarted");
        cx.executor().advance_clock(DEBOUNCE);
        cx.run_until_parked();
        assert_eq!(file_theme(tmp.path()).as_deref(), Some("light"));
        assert!(!model.read_with(cx, |m, _| m.store().is_dirty()));
    }

    /// A change with no effect schedules nothing.
    #[gpui::test]
    fn unchanged_settings_are_not_written(cx: &mut TestAppContext) {
        let tmp = TempDir::new("nochange");
        let model = cx.update(|cx| install(tmp.path(), cx));
        model.update(cx, |m, cx| m.change(cx, |s| s.theme = ThemePref::System));
        cx.executor().advance_clock(DEBOUNCE * 4);
        cx.run_until_parked();
        assert!(!tmp.path().join(store::FILE_NAME).exists());
    }

    /// A pending write is flushed when the app quits, before the debounce ends.
    #[gpui::test]
    fn quitting_flushes_a_pending_write(cx: &mut TestAppContext) {
        let tmp = TempDir::new("quit");
        let model = cx.update(|cx| install(tmp.path(), cx));
        model.update(cx, |m, cx| m.change(cx, |s| s.theme = ThemePref::Dark));
        assert_eq!(file_theme(tmp.path()), None);
        cx.update(App::shutdown);
        assert_eq!(file_theme(tmp.path()).as_deref(), Some("dark"));
    }

    /// A write failure is reported once, as a notice the window turns into a toast.
    #[gpui::test]
    fn a_write_failure_queues_one_notice(cx: &mut TestAppContext) {
        let tmp = TempDir::new("unwritable");
        // A regular file where the folder should be: creating the folder fails.
        let dir = tmp.path().join("not-a-dir");
        std::fs::write(&dir, b"x").ok();
        let model = cx.update(|cx| install(&dir, cx));
        for theme in [ThemePref::Dark, ThemePref::Light] {
            model.update(cx, |m, cx| m.change(cx, |s| s.theme = theme));
            cx.executor().advance_clock(DEBOUNCE * 2);
            cx.run_until_parked();
        }
        let notices = model.update(cx, |m, _| m.take_notices());
        assert_eq!(notices, vec![SettingsNotice::WriteFailed]);
        assert_eq!(
            model.read_with(cx, |m, _| m.settings().theme),
            ThemePref::Light
        );
    }

    /// Wiring: a window's `AppState` starts from the saved panel layout, saves changes back
    /// (debounced), and shows settings notices as toasts.
    #[gpui::test]
    fn app_state_loads_and_saves_the_panel_layout(cx: &mut TestAppContext) {
        use crate::app_state::{AppState, SettingsHandle};
        use cad_ui::shell::PanelIntent;
        let tmp = TempDir::new("appstate");
        std::fs::write(
            tmp.path().join(store::FILE_NAME),
            r#"{"panels": {"sidebar": "closed", "sidebar_width": 300}}"#,
        )
        .unwrap();
        let model = cx.update(|cx| install(tmp.path(), cx));
        let state = cx.new(|cx| AppState::new(SettingsHandle::new(model.clone()), cx));
        state.read_with(cx, |s, _| {
            assert_eq!(s.panels.sidebar, PanelIntent::Closed);
            assert!((s.panels.sidebar_width() - 300.0).abs() < f32::EPSILON);
            assert!(s.toasts().is_empty());
        });
        state.update(cx, |s, cx| {
            s.panels.inspector = PanelIntent::Closed;
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(
            model.read_with(cx, |m, _| m.settings().panels.inspector),
            PanelIntent::Closed
        );
        cx.executor().advance_clock(DEBOUNCE * 2);
        cx.run_until_parked();
        let bytes = std::fs::read(tmp.path().join(store::FILE_NAME)).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(v["panels"]["inspector"], "closed");
        assert_eq!(v["panels"]["sidebar"], "closed");
    }

    /// Wiring: the damaged-file notice from startup and a later write failure both reach the
    /// window's toast queue, once each.
    #[gpui::test]
    fn settings_notices_become_toasts(cx: &mut TestAppContext) {
        use crate::app_state::{AppState, SettingsHandle};
        use cad_ui::model::ToastKind;
        let tmp = TempDir::new("toasts");
        std::fs::write(tmp.path().join(store::FILE_NAME), b"{oops").unwrap();
        let model = cx.update(|cx| install(tmp.path(), cx));
        let state = cx.new(|cx| AppState::new(SettingsHandle::new(model.clone()), cx));
        let kinds = |cx: &mut TestAppContext| {
            state.read_with(cx, |s, _| {
                s.toasts().iter().map(|(_, t)| t.kind).collect::<Vec<_>>()
            })
        };
        assert_eq!(kinds(cx), vec![ToastKind::Warning]);
        // Make the folder unwritable, then change a setting.
        set_mode(tmp.path(), 0o500);
        for theme in [ThemePref::Dark, ThemePref::Light] {
            model.update(cx, |m, cx| m.change(cx, |s| s.theme = theme));
            cx.executor().advance_clock(DEBOUNCE * 2);
            cx.run_until_parked();
        }
        set_mode(tmp.path(), 0o700);
        assert_eq!(kinds(cx), vec![ToastKind::Warning, ToastKind::Error]);
    }

    /// Review fix: after a write works again, the next failure is reported again.
    #[gpui::test]
    fn each_new_run_of_failures_is_reported(cx: &mut TestAppContext) {
        let tmp = TempDir::new("failcycle");
        let model = cx.update(|cx| install(tmp.path(), cx));
        let step = |cx: &mut TestAppContext, theme: ThemePref, writable: bool| {
            set_mode(tmp.path(), if writable { 0o700 } else { 0o500 });
            model.update(cx, |m, cx| m.change(cx, |s| s.theme = theme));
            cx.executor().advance_clock(DEBOUNCE * 2);
            cx.run_until_parked();
            set_mode(tmp.path(), 0o700);
        };
        step(cx, ThemePref::Dark, false);
        step(cx, ThemePref::Light, false);
        step(cx, ThemePref::Dark, true);
        assert_eq!(file_theme(tmp.path()).as_deref(), Some("dark"));
        step(cx, ThemePref::Light, false);
        let notices = model.update(cx, |m, _| m.take_notices());
        assert_eq!(
            notices,
            vec![SettingsNotice::WriteFailed, SettingsNotice::WriteFailed]
        );
    }

    fn set_mode(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }
}
