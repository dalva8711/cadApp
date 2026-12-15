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
use std::rc::Rc;

use cad_ui::model::Toast;
use gpui::{AppContext, Context, Entity};

use crate::selection::Selection;

/// Placeholder for the loaded settings. Task 2.33 replaces the contents with ADR 0009's
/// `Settings` (and persistence); the handle stays an `Rc` so readers share one copy.
#[derive(Clone, Debug, Default)]
pub struct SettingsHandle(Rc<SettingsPlaceholder>);

/// Empty until task 2.33.
#[derive(Debug, Default)]
pub struct SettingsPlaceholder;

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
    /// Left sidebar shown.
    pub sidebar_visible: bool,
    /// Left sidebar width, kept in [`PanelLayout::SIDEBAR_RANGE`].
    sidebar_width: f32,
    /// Right inspector shown.
    pub inspector_visible: bool,
    /// Right inspector width, kept in [`PanelLayout::INSPECTOR_RANGE`].
    inspector_width: f32,
    /// Bottom timeline shown.
    pub timeline_visible: bool,
}

impl PanelLayout {
    /// Default sidebar width (phase plan 2.18).
    pub const SIDEBAR_DEFAULT: f32 = 240.0;
    /// Allowed sidebar widths (phase plan 2.18).
    pub const SIDEBAR_RANGE: (f32, f32) = (200.0, 360.0);
    /// Default inspector width (phase plan 2.18).
    pub const INSPECTOR_DEFAULT: f32 = 280.0;
    /// Allowed inspector widths (provisional until task 2.18).
    pub const INSPECTOR_RANGE: (f32, f32) = (240.0, 400.0);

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

    /// Sets the inspector width, clamped like [`PanelLayout::set_sidebar_width`].
    pub fn set_inspector_width(&mut self, width: f32) {
        self.inspector_width = clamp_width(width, Self::INSPECTOR_RANGE, Self::INSPECTOR_DEFAULT);
    }
}

impl Default for PanelLayout {
    fn default() -> Self {
        Self {
            sidebar_visible: true,
            sidebar_width: Self::SIDEBAR_DEFAULT,
            inspector_visible: true,
            inspector_width: Self::INSPECTOR_DEFAULT,
            timeline_visible: true,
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
    /// Loaded settings (placeholder until task 2.33).
    pub settings: SettingsHandle,
    /// The active modeling tool.
    pub active_tool: ActiveTool,
    /// Panel visibility and sizes.
    pub panels: PanelLayout,
    /// The selection entity, observed by the tree, viewport and inspector.
    pub selection: Entity<Selection>,
    /// The open document (placeholder); `None` is a new, untitled document.
    pub doc: Option<DocPlaceholder>,
    /// Whether a text input in this window has keyboard focus. The shell sets it on focus
    /// changes (task 2.18 onward); the command registry enables the six input-routed commands
    /// (undo, redo, cut, copy, paste, select all) while it is true, because the input's own
    /// handler takes those actions (ADR 0008).
    pub text_input_focused: bool,
    toasts: ToastQueue,
}

impl AppState {
    /// Title shown for a document that has never been saved.
    pub const UNTITLED: &'static str = "Untitled";

    /// Creates the state and its [`Selection`] entity.
    pub fn new(settings: SettingsHandle, cx: &mut Context<Self>) -> Self {
        Self {
            settings,
            active_tool: ActiveTool::default(),
            panels: PanelLayout::default(),
            selection: cx.new(|_| Selection::default()),
            doc: None,
            text_input_focused: false,
            toasts: ToastQueue::default(),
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

    /// The toast queue (read-only).
    #[must_use]
    pub fn toasts(&self) -> &ToastQueue {
        &self.toasts
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_ui::model::ToastKind;

    #[test]
    fn panel_defaults_match_the_phase_plan() {
        let p = PanelLayout::default();
        assert!(p.sidebar_visible && p.inspector_visible && p.timeline_visible);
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
