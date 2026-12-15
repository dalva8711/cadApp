//! Per-window application state (ADR 0007; Phase 2 architecture memo §2.5).
//!
//! One `Entity<AppState>` per window holds the settings handle, the active tool, the panel
//! layout, the [`Selection`] entity, the document placeholder and the toast queue. The command
//! registry's availability predicates (task 2.17) take `&AppState`.
//!
//! The pure pieces ([`PanelLayout`], [`ToastQueue`], [`ActiveTool`]) are plain structs, tested
//! without GPUI; [`AppState`] is the thin GPUI wrapper that owns them.

// Wired into the shell by task 2.18 onward. In test builds some of the API is used and some
// (the GPUI wrappers) is not, so the expectation only applies to non-test builds.
#![cfg_attr(not(test), expect(dead_code, reason = "wired in 2.18"))]
#![cfg_attr(test, allow(dead_code, reason = "GPUI wrappers are wired in 2.18"))]

use std::collections::VecDeque;

use cad_ui::model::Toast;
use cad_ui::shell::{Panel, PanelIntent};
use cad_ui::tokens;
use gpui::{AppContext, Context, Entity, Subscription};

use crate::selection::Selection;
use crate::settings::{self, app::SettingsModel};
use crate::sidebar::SidebarState;
use cad_ui::model::{TreeModel, fixtures::Fixture};

/// The app-wide settings model (ADR 0009, task 2.33), or none: tests and tools that build an
/// `AppState` without persistence use [`SettingsHandle::default`], which starts from default
/// settings and saves nothing.
#[derive(Clone, Debug, Default)]
pub struct SettingsHandle(Option<Entity<SettingsModel>>);

impl SettingsHandle {
    /// A handle on `model`.
    #[must_use]
    pub fn new(model: Entity<SettingsModel>) -> Self {
        Self(Some(model))
    }

    /// The global model registered by `settings::app::init`, if any.
    #[must_use]
    pub fn global(cx: &gpui::App) -> Self {
        Self(settings::app::global(cx))
    }

    /// The model, if persistence is on.
    #[must_use]
    pub fn model(&self) -> Option<&Entity<SettingsModel>> {
        self.0.as_ref()
    }
}

/// The modeling tool in use. Phase 2 has only selection; sketch and feature tools arrive in
/// Phases 4 and 5.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ActiveTool {
    /// Pick and select items.
    #[default]
    Select,
}

/// Panel visibility and sizes, in points. Mirrors ADR 0009's `panels` settings field; task 2.18
/// owns the final collapse rules.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelLayout {
    /// Left sidebar: open, closed, or following the window-size collapse rules.
    pub sidebar: PanelIntent,
    /// Left sidebar width, kept in [`PanelLayout::SIDEBAR_RANGE`].
    sidebar_width: f32,
    /// Right inspector intent.
    pub inspector: PanelIntent,
    /// Right inspector width, kept in [`PanelLayout::INSPECTOR_RANGE`].
    inspector_width: f32,
    /// Bottom timeline intent (closed is the 28 pt strip).
    pub timeline: PanelIntent,
}

impl PanelLayout {
    /// Default sidebar width (phase plan 2.18).
    pub const SIDEBAR_DEFAULT: f32 = tokens::SIDEBAR_WIDTH;
    /// Allowed sidebar widths (phase plan 2.18).
    pub const SIDEBAR_RANGE: (f32, f32) = (tokens::SIDEBAR_WIDTH_MIN, tokens::SIDEBAR_WIDTH_MAX);
    /// Default inspector width (phase plan 2.18).
    pub const INSPECTOR_DEFAULT: f32 = tokens::INSPECTOR_WIDTH;
    /// Allowed inspector widths (phase plan 2.18).
    pub const INSPECTOR_RANGE: (f32, f32) =
        (tokens::INSPECTOR_WIDTH_MIN, tokens::INSPECTOR_WIDTH_MAX);

    /// Sidebar width in points.
    #[must_use]
    pub fn sidebar_width(&self) -> f32 {
        self.sidebar_width
    }

    /// Inspector width in points.
    #[must_use]
    pub fn inspector_width(&self) -> f32 {
        self.inspector_width
    }

    /// Sets the sidebar width, clamped to the allowed range. A non-finite value (for example
    /// from a damaged settings file) resets it to the default.
    pub fn set_sidebar_width(&mut self, width: f32) {
        self.sidebar_width = clamp_width(width, Self::SIDEBAR_RANGE, Self::SIDEBAR_DEFAULT);
    }

    /// Sets the intent of a panel.
    pub fn set_intent(&mut self, panel: Panel, intent: PanelIntent) {
        match panel {
            Panel::Sidebar => self.sidebar = intent,
            Panel::Inspector => self.inspector = intent,
            Panel::Timeline => self.timeline = intent,
        }
    }

    /// Sets the inspector width, clamped like [`PanelLayout::set_sidebar_width`].
    pub fn set_inspector_width(&mut self, width: f32) {
        self.inspector_width = clamp_width(width, Self::INSPECTOR_RANGE, Self::INSPECTOR_DEFAULT);
    }
}

impl Default for PanelLayout {
    fn default() -> Self {
        Self {
            sidebar: PanelIntent::Auto,
            sidebar_width: Self::SIDEBAR_DEFAULT,
            inspector: PanelIntent::Auto,
            inspector_width: Self::INSPECTOR_DEFAULT,
            timeline: PanelIntent::Auto,
        }
    }
}

fn clamp_width(width: f32, (min, max): (f32, f32), default: f32) -> f32 {
    if width.is_finite() {
        width.clamp(min, max)
    } else {
        default
    }
}

/// Identifies a queued toast so it can be dismissed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ToastId(u64);

/// The app-level toast queue: bounded, oldest first. Later phases (rebuild errors, AI cost) post
/// through [`AppState::notify`].
#[derive(Debug, Default)]
pub struct ToastQueue {
    queue: VecDeque<(ToastId, Toast)>,
    next_id: u64,
}

impl ToastQueue {
    /// Most toasts kept; pushing past this drops the oldest.
    pub const CAPACITY: usize = 8;

    /// Queues a toast and returns its id.
    pub fn push(&mut self, toast: Toast) -> ToastId {
        let id = ToastId(self.next_id);
        self.next_id = self.next_id.wrapping_add(1);
        if self.queue.len() >= Self::CAPACITY {
            self.queue.pop_front();
        }
        self.queue.push_back((id, toast));
        id
    }

    /// The toast to show now (the oldest).
    #[must_use]
    pub fn front(&self) -> Option<(ToastId, &Toast)> {
        self.queue.front().map(|(id, t)| (*id, t))
    }

    /// Removes a toast. Returns whether it was queued.
    pub fn dismiss(&mut self, id: ToastId) -> bool {
        let before = self.queue.len();
        self.queue.retain(|(i, _)| *i != id);
        self.queue.len() != before
    }

    /// Number of queued toasts.
    #[must_use]
    pub fn len(&self) -> usize {
        self.queue.len()
    }

    /// Whether nothing is queued.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    /// Queued toasts, oldest first.
    pub fn iter(&self) -> impl Iterator<Item = (ToastId, &Toast)> {
        self.queue.iter().map(|(id, t)| (*id, t))
    }
}

/// Placeholder for the open document session (`DocSession`, Phase 5/7). Holds only the name the
/// title bar shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocPlaceholder {
    /// Document name, without extension.
    pub name: String,
}

/// Per-window application state. Create with [`AppState::new`] inside `cx.new`.
pub struct AppState {
    /// The app-wide settings. Panel layout changes are saved through it, and its notices
    /// (damaged file, failed write) become toasts here.
    pub settings: SettingsHandle,
    /// The active modeling tool.
    pub active_tool: ActiveTool,
    /// Panel visibility and sizes.
    pub panels: PanelLayout,
    /// The selection entity, observed by the tree, viewport and inspector.
    pub selection: Entity<Selection>,
    /// The sidebar tree's rows and expanded flags (the selection lives in `selection`).
    pub sidebar: SidebarState,
    /// The open document (placeholder); `None` is a new, untitled document.
    pub doc: Option<DocPlaceholder>,
    /// Whether a text input in this window has keyboard focus. The shell sets it on focus
    /// changes (task 2.18 onward); the command registry enables the six input-routed commands
    /// (undo, redo, cut, copy, paste, select all) while it is true, because the input's own
    /// handler takes those actions (ADR 0008).
    pub text_input_focused: bool,
    toasts: ToastQueue,
    _settings_subscriptions: Vec<Subscription>,
}

impl AppState {
    /// Title shown for a document that has never been saved.
    pub const UNTITLED: &'static str = "Untitled";

    /// Creates the state and its [`Selection`] entity. The panel layout starts from the saved
    /// settings; later layout changes are saved back, and settings notices are queued as toasts.
    pub fn new(settings: SettingsHandle, cx: &mut Context<Self>) -> Self {
        Self::with_sidebar(settings, Fixture::Empty.tree(), cx)
    }

    /// Like [`AppState::new`], with `sidebar_tree` as the sidebar's rows (Phase 2 has no
    /// document, so only UI fixtures go here; the selection starts as the tree marks it).
    /// Reads no environment variables.
    pub fn with_sidebar(
        settings: SettingsHandle,
        sidebar_tree: TreeModel,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut subscriptions = Vec::new();
        let mut panels = PanelLayout::default();
        let mut toasts = ToastQueue::default();
        if let Some(model) = settings.model() {
            panels = model.read(cx).settings().panels;
            for notice in model.update(cx, |m, _| m.take_notices()) {
                toasts.push(notice.toast());
            }
            subscriptions.push(cx.observe(model, |state, model, cx| {
                let notices = model.update(cx, |m, _| m.take_notices());
                for notice in notices {
                    state.notify(notice.toast(), cx);
                }
            }));
            subscriptions.push(cx.observe_self(AppState::save_panels));
        }
        let sidebar = SidebarState::new(sidebar_tree);
        let initial = sidebar.initial_selection();
        let selection = cx.new(|cx| {
            let mut s = Selection::default();
            s.set(initial, cx);
            s
        });
        Self {
            settings,
            active_tool: ActiveTool::default(),
            panels,
            selection,
            sidebar,
            doc: None,
            text_input_focused: false,
            toasts,
            _settings_subscriptions: subscriptions,
        }
    }

    /// Saves the panel layout if it differs from the stored one (the store debounces).
    fn save_panels(&mut self, cx: &mut Context<Self>) {
        let Some(model) = self.settings.model() else {
            return;
        };
        let panels = self.panels;
        if model.read(cx).settings().panels != panels {
            model.update(cx, |m, cx| m.change(cx, |s| s.panels = panels));
        }
    }

    /// The name for the title bar: the document's, or "Untitled".
    #[must_use]
    pub fn document_name(&self) -> &str {
        self.doc
            .as_ref()
            .map_or(Self::UNTITLED, |d| d.name.as_str())
    }

    /// Queues a toast and re-renders observers.
    pub fn notify(&mut self, toast: Toast, cx: &mut Context<Self>) -> ToastId {
        let id = self.toasts.push(toast);
        cx.notify();
        id
    }

    /// Dismisses a toast and re-renders observers if it was queued.
    pub fn dismiss_toast(&mut self, id: ToastId, cx: &mut Context<Self>) {
        if self.toasts.dismiss(id) {
            cx.notify();
        }
    }

    /// Sets whether a text input has focus; re-renders observers only on a change.
    pub fn set_text_input_focused(&mut self, focused: bool, cx: &mut Context<Self>) {
        if self.text_input_focused != focused {
            self.text_input_focused = focused;
            cx.notify();
        }
    }

    /// The toast queue (read-only).
    #[must_use]
    pub fn toasts(&self) -> &ToastQueue {
        &self.toasts
    }
}

/// Whether keyboard focus is inside a text input: some element on the focused dispatch path has
/// the `Input` key context (gpui-component's text input, `KeyContext::Input` in the registry).
#[must_use]
pub fn focus_is_in_text_input(window: &gpui::Window) -> bool {
    window.context_stack().iter().any(|c| c.contains("Input"))
}

/// Per-view state for [`watch_text_input_focus`].
#[derive(Debug, Default)]
pub struct TextInputWatch {
    rendered_before: bool,
    /// Weak, so a dropped input's handle is not kept alive by the watch.
    last_focus: Option<gpui::WeakFocusHandle>,
}

/// Keeps `AppState::text_input_focused` in step with the window's focus. Call from a view's
/// `render`: the write is deferred, so it never notifies during a draw, and it only notifies
/// when the flag changes.
///
/// The check reads the dispatch tree of the previous frame, so an input created and focused in
/// the same update is not in it yet. Whenever the focused element changed since the last render
/// the check is repeated in a deferred callback, which runs after the frame has drawn, when the
/// tree is current; it writes
/// only on a change, so there is no render loop.
///
/// The dispatch tree is empty during the window's very first draw, so that draw is skipped.
pub fn watch_text_input_focus<V: 'static>(
    state: &Entity<AppState>,
    watch: &mut TextInputWatch,
    window: &mut gpui::Window,
    cx: &mut Context<V>,
) {
    if !std::mem::replace(&mut watch.rendered_before, true) {
        watch.last_focus = window.focused(cx).map(|f| f.downgrade());
        return;
    }
    let focus = window.focused(cx);
    let moved = match (&watch.last_focus, &focus) {
        (Some(was), Some(now)) => was != now,
        (None, None) => false,
        _ => true,
    };
    if !moved {
        // Focus is where it was last frame, so the previous frame's tree is current.
        let now = focus_is_in_text_input(window);
        if state.read(cx).text_input_focused != now {
            let state = state.clone();
            cx.defer(move |cx| state.update(cx, |s, cx| s.set_text_input_focused(now, cx)));
        }
        return;
    }
    // Focus moved: the previous frame's tree may not hold the new element yet, so decide only
    // after this frame has drawn (no stale intermediate write).
    watch.last_focus = focus.map(|f| f.downgrade());
    let state = state.clone();
    window.defer(cx, move |window, cx| {
        let now = focus_is_in_text_input(window);
        if state.read(cx).text_input_focused != now {
            state.update(cx, |s, cx| s.set_text_input_focused(now, cx));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_ui::model::ToastKind;
    use gpui::{
        FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Render,
        TestAppContext, Window, div,
    };

    /// A window with one text-input-like element (key context `Input`) and one plain element.
    struct Probe {
        state: Entity<AppState>,
        input: FocusHandle,
        other: FocusHandle,
        rendered: TextInputWatch,
    }

    impl Render for Probe {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            watch_text_input_focus(&self.state.clone(), &mut self.rendered, window, cx);
            div()
                .child(
                    div()
                        .id("input")
                        .key_context("Input")
                        .track_focus(&self.input),
                )
                .child(div().id("other").track_focus(&self.other))
        }
    }

    /// Acceptance (2.18 review note): moving focus into and out of a text input toggles the flag.
    #[gpui::test]
    fn focus_in_and_out_of_a_text_input_toggles_the_flag(cx: &mut TestAppContext) {
        let state = cx.new(|cx| AppState::new(SettingsHandle::default(), cx));
        let probe_state = state.clone();
        let (probe, vcx) = cx.add_window_view(move |_, cx| Probe {
            state: probe_state,
            input: cx.focus_handle(),
            other: cx.focus_handle(),
            rendered: TextInputWatch::default(),
        });
        let flag = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            state.read_with(vcx, |s, _| s.text_input_focused)
        };
        assert!(!flag(vcx), "nothing focused");
        let (input, other) = probe.read_with(vcx, |p, _| (p.input.clone(), p.other.clone()));
        vcx.update(|w, cx| input.focus(w, cx));
        assert!(flag(vcx), "focus entered the input");
        vcx.update(|w, cx| other.focus(w, cx));
        assert!(!flag(vcx), "focus left the input");
        vcx.update(|w, cx| input.focus(w, cx));
        assert!(flag(vcx));
        vcx.update(gpui::Window::blur);
        assert!(!flag(vcx), "focus cleared");
    }

    /// A view whose text input only exists once `show` is set.
    struct LateProbe {
        state: Entity<AppState>,
        input: FocusHandle,
        show: bool,
        watch: TextInputWatch,
    }

    impl Render for LateProbe {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            watch_text_input_focus(&self.state.clone(), &mut self.watch, window, cx);
            let root = div();
            if self.show {
                root.child(
                    div()
                        .id("input")
                        .key_context("Input")
                        .track_focus(&self.input),
                )
            } else {
                root
            }
        }
    }

    /// Review fix: an input created and focused in the same update is not in the previous
    /// frame's dispatch tree, so the flag is re-checked once the frame has drawn.
    #[gpui::test]
    fn an_input_created_and_focused_in_one_update_sets_the_flag(cx: &mut TestAppContext) {
        let state = cx.new(|cx| AppState::new(SettingsHandle::default(), cx));
        let probe_state = state.clone();
        let (probe, vcx) = cx.add_window_view(move |_, cx| LateProbe {
            state: probe_state,
            input: cx.focus_handle(),
            show: false,
            watch: TextInputWatch::default(),
        });
        vcx.run_until_parked();
        let input = probe.read_with(vcx, |p, _| p.input.clone());
        vcx.update(|w, cx| {
            probe.update(cx, |p, cx| {
                p.show = true;
                cx.notify();
            });
            input.focus(w, cx);
        });
        vcx.run_until_parked();
        assert!(state.read_with(vcx, |s, _| s.text_input_focused));
    }

    #[test]
    fn panel_defaults_match_the_phase_plan() {
        let p = PanelLayout::default();
        assert_eq!(
            (p.sidebar, p.inspector, p.timeline),
            (PanelIntent::Auto, PanelIntent::Auto, PanelIntent::Auto)
        );
        assert!((p.sidebar_width() - 240.0).abs() < f32::EPSILON);
        assert!((p.inspector_width() - 280.0).abs() < f32::EPSILON);
    }

    #[test]
    fn panel_widths_are_clamped_and_never_non_finite() {
        let mut p = PanelLayout::default();
        p.set_sidebar_width(50.0);
        assert!((p.sidebar_width() - 200.0).abs() < f32::EPSILON);
        p.set_sidebar_width(10_000.0);
        assert!((p.sidebar_width() - 360.0).abs() < f32::EPSILON);
        p.set_sidebar_width(300.0);
        assert!((p.sidebar_width() - 300.0).abs() < f32::EPSILON);
        p.set_sidebar_width(f32::NAN);
        assert!((p.sidebar_width() - 240.0).abs() < f32::EPSILON);
        p.set_inspector_width(f32::INFINITY);
        assert!((p.inspector_width() - 280.0).abs() < f32::EPSILON);
        p.set_inspector_width(0.0);
        assert!((p.inspector_width() - 240.0).abs() < f32::EPSILON);
    }

    #[test]
    fn toasts_are_fifo_with_unique_ids() {
        let mut q = ToastQueue::default();
        let a = q.push(Toast::new(ToastKind::Info, "a"));
        let b = q.push(Toast::new(ToastKind::Warning, "b"));
        assert_ne!(a, b);
        assert_eq!(
            q.front().map(|(id, t)| (id, t.message.as_str())),
            Some((a, "a"))
        );
        assert!(q.dismiss(a));
        assert!(!q.dismiss(a));
        assert_eq!(q.front().map(|(id, _)| id), Some(b));
        assert!(q.dismiss(b));
        assert!(q.is_empty());
    }

    #[test]
    fn toast_queue_is_bounded_and_drops_oldest() {
        let mut q = ToastQueue::default();
        let ids: Vec<_> = (0..ToastQueue::CAPACITY + 3)
            .map(|i| q.push(Toast::new(ToastKind::Info, i.to_string())))
            .collect();
        assert_eq!(q.len(), ToastQueue::CAPACITY);
        assert_eq!(q.front().map(|(id, _)| id), ids.get(3).copied());
        assert_eq!(q.iter().last().map(|(id, _)| id), ids.last().copied());
    }

    #[test]
    fn default_tool_is_select() {
        assert_eq!(ActiveTool::default(), ActiveTool::Select);
    }
}
