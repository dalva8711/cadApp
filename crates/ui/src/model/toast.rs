//! The toast view model and its queue (design-system.md section 10.10). `cad-app` owns one
//! [`ToastQueue`] per window (`AppState::notify`); the `ToastStack` component renders the
//! [`ToastQueue::visible`] prefix of it. Nothing here touches GPUI, so the rules are unit and
//! property tested on their own.

use std::collections::VecDeque;
use std::time::Duration;

/// How long a non-error toast stays before it dismisses itself (spec 10.10).
pub const AUTO_DISMISS: Duration = Duration::from_secs(5);

/// Most toasts on screen at once (spec 10.10: "Max 3 stacked").
pub const MAX_VISIBLE: usize = 3;

/// Severity of a toast; picks the icon and semantic color.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToastKind {
    /// Neutral information.
    #[default]
    Info,
    /// Something finished well.
    Success,
    /// Something needs attention but the app carried on.
    Warning,
    /// Something failed.
    Error,
}

impl ToastKind {
    /// Every kind, least severe first.
    pub const ALL: [ToastKind; 4] = [Self::Info, Self::Success, Self::Warning, Self::Error];

    /// The kind as a word, for the accessible name of its icon ("Error").
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Info => "Information",
            Self::Success => "Success",
            Self::Warning => "Warning",
            Self::Error => "Error",
        }
    }

    /// How much losing a toast of this kind would cost; higher is kept longer.
    const fn severity(self) -> u8 {
        match self {
            Self::Info => 0,
            Self::Success => 1,
            Self::Warning => 2,
            Self::Error => 3,
        }
    }

    /// Whether the live region announces it assertively (errors interrupt; the rest wait).
    #[must_use]
    pub const fn assertive(self) -> bool {
        matches!(self, Self::Error)
    }
}

/// One toast message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toast {
    /// Severity.
    pub kind: ToastKind,
    /// User-facing text: one or two plain sentences.
    pub message: String,
    /// The optional single action's label ("Undo", "Show details").
    pub action: Option<String>,
}

impl Toast {
    /// Creates a toast without an action.
    #[must_use]
    pub fn new(kind: ToastKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            action: None,
        }
    }

    /// Adds the single action button.
    #[must_use]
    pub fn with_action(mut self, label: impl Into<String>) -> Self {
        self.action = Some(label.into());
        self
    }

    /// How long it stays on screen untouched: [`AUTO_DISMISS`], or for ever (until the user
    /// closes it) for an error (spec 10.10).
    #[must_use]
    pub const fn auto_dismiss(&self) -> Option<Duration> {
        match self.kind {
            ToastKind::Error => None,
            _ => Some(AUTO_DISMISS),
        }
    }
}

/// Identifies a queued toast so it can be dismissed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ToastId(u64);

impl ToastId {
    /// The id as a number, for keying per-toast element state.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// A toast as the stack shows it: the queue's id, the toast, and how many times an identical
/// message has been posted again while it was queued (so the stack restarts its timer).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownToast {
    /// Its id.
    pub id: ToastId,
    /// The toast.
    pub toast: Toast,
    /// Bumped each time the same message is posted again.
    pub revision: u32,
}

/// The app-level toast queue: bounded. The first [`MAX_VISIBLE`] are on screen
/// (oldest on top, newest at the bottom) and are never displaced by a later toast. The rest wait,
/// ordered by severity: a waiting error goes ahead of waiting infos, so a failure never hides
/// behind older chatter, and toasts of equal severity keep their posting order. A waiting toast's
/// timer has not started.
///
/// Posting a toast identical to one already queued (same kind and message, and no action: toasts
/// with an action are never merged) posts nothing
/// new: the existing one stays where it is and its revision goes up, which restarts its timer.
#[derive(Debug, Default)]
pub struct ToastQueue {
    queue: VecDeque<Entry>,
    next_id: u64,
}

#[derive(Debug)]
struct Entry {
    id: ToastId,
    toast: Toast,
    revision: u32,
}

const _: () = assert!(
    ToastQueue::CAPACITY > MAX_VISIBLE,
    "something must be able to wait"
);

impl ToastQueue {
    /// Most toasts kept (on screen and waiting).
    pub const CAPACITY: usize = 8;

    /// Queues a toast and returns its id (the existing toast's, for a repeat). When the queue is
    /// full, one toast that is not on screen is dropped first: the least severe, and the oldest
    /// among those (Info goes before Error, and an Error is dropped only when nothing less severe
    /// is waiting). A toast less severe than everything waiting is itself the one dropped: the
    /// queue doesn't change and the returned id is not queued ([`Self::dismiss`] gives `false`).
    pub fn push(&mut self, toast: Toast) -> ToastId {
        // A toast with an action is never merged: two "Undo"s mean two different things to undo.
        let mergeable = toast.action.is_none();
        if let Some(existing) = self
            .queue
            .iter_mut()
            .find(|e| mergeable && e.toast == toast)
        {
            existing.revision = existing.revision.wrapping_add(1);
            return existing.id;
        }
        let id = ToastId(self.next_id);
        self.next_id = self.next_id.wrapping_add(1);
        if self.queue.len() >= Self::CAPACITY {
            // `min_by_key` keeps the first minimum, which is the oldest.
            let victim = self
                .queue
                .iter()
                .enumerate()
                .skip(MAX_VISIBLE)
                .min_by_key(|(_, e)| e.toast.kind.severity())
                .map(|(i, e)| (i, e.toast.kind.severity()));
            if let Some((i, severity)) = victim {
                if toast.kind.severity() < severity {
                    return id;
                }
                self.queue.remove(i);
            }
        }
        // Into a free on-screen slot at the end, otherwise into the waiting list ahead of the
        // first waiting toast that is strictly less severe.
        let at = if self.queue.len() < MAX_VISIBLE {
            self.queue.len()
        } else {
            let severity = toast.kind.severity();
            self.queue
                .iter()
                .enumerate()
                .skip(MAX_VISIBLE)
                .find(|(_, e)| e.toast.kind.severity() < severity)
                .map_or(self.queue.len(), |(i, _)| i)
        };
        self.queue.insert(
            at,
            Entry {
                id,
                toast,
                revision: 0,
            },
        );
        id
    }

    /// The toast to show first (the oldest).
    #[must_use]
    pub fn front(&self) -> Option<(ToastId, &Toast)> {
        self.queue.front().map(|e| (e.id, &e.toast))
    }

    /// The toasts on screen, oldest first: at most [`MAX_VISIBLE`].
    pub fn visible(&self) -> impl Iterator<Item = (ToastId, &Toast)> {
        self.iter().take(MAX_VISIBLE)
    }

    /// The toasts on screen as the stack shows them.
    #[must_use]
    pub fn shown(&self) -> Vec<ShownToast> {
        self.queue
            .iter()
            .take(MAX_VISIBLE)
            .map(|e| ShownToast {
                id: e.id,
                toast: e.toast.clone(),
                revision: e.revision,
            })
            .collect()
    }

    /// Removes a toast. Returns whether it was queued.
    pub fn dismiss(&mut self, id: ToastId) -> bool {
        let before = self.queue.len();
        self.queue.retain(|e| e.id != id);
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

    /// Every queued toast in queue order: the ones on screen, oldest first, then the waiting ones,
    /// most severe first.
    pub fn iter(&self) -> impl Iterator<Item = (ToastId, &Toast)> {
        self.queue.iter().map(|e| (e.id, &e.toast))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn kinds(q: &ToastQueue) -> Vec<ToastKind> {
        q.iter().map(|(_, t)| t.kind).collect()
    }

    fn unique(kind: ToastKind, n: usize) -> Toast {
        Toast::new(kind, format!("message {n}"))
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
    fn at_most_three_are_visible_and_the_rest_wait() {
        let mut q = ToastQueue::default();
        let ids: Vec<_> = (0..5).map(|i| q.push(unique(ToastKind::Info, i))).collect();
        let shown: Vec<_> = q.visible().map(|(id, _)| id).collect();
        assert_eq!(shown, ids[..MAX_VISIBLE]);
        q.dismiss(ids[0]);
        let shown: Vec<_> = q.visible().map(|(id, _)| id).collect();
        assert_eq!(shown, ids[1..=MAX_VISIBLE], "the next one steps up");
    }

    #[test]
    fn a_full_queue_drops_the_oldest_off_screen_toast() {
        let mut q = ToastQueue::default();
        let ids: Vec<_> = (0..ToastQueue::CAPACITY + 3)
            .map(|i| q.push(unique(ToastKind::Info, i)))
            .collect();
        assert_eq!(q.len(), ToastQueue::CAPACITY);
        // The three on screen are untouched; the oldest waiting ones went.
        let kept: Vec<_> = q.iter().map(|(id, _)| id).collect();
        assert_eq!(kept[..MAX_VISIBLE], ids[..MAX_VISIBLE]);
        assert_eq!(q.iter().last().map(|(id, _)| id), ids.last().copied());
        assert!(!kept.contains(&ids[MAX_VISIBLE]), "oldest waiting evicted");
    }

    #[test]
    fn a_waiting_error_goes_ahead_of_waiting_chatter_but_never_displaces_the_screen() {
        let mut q = ToastQueue::default();
        for i in 0..MAX_VISIBLE {
            q.push(unique(ToastKind::Info, i));
        }
        let info = q.push(unique(ToastKind::Info, 10));
        let success = q.push(unique(ToastKind::Success, 11));
        let error1 = q.push(unique(ToastKind::Error, 12));
        let warning = q.push(unique(ToastKind::Warning, 13));
        let error2 = q.push(unique(ToastKind::Error, 14));
        let order: Vec<_> = q.iter().skip(MAX_VISIBLE).map(|(id, _)| id).collect();
        // Errors first (posting order), then warning, success, info.
        assert_eq!(order, [error1, error2, warning, success, info]);
        // The screen still shows the first three infos.
        assert!(q.visible().all(|(_, t)| t.kind == ToastKind::Info));
        // When one goes, the waiting error steps up first.
        let first = q.front().map(|(id, _)| id).expect("front");
        q.dismiss(first);
        assert!(q.visible().any(|(id, _)| id == error1));
    }

    #[test]
    fn info_is_evicted_before_error_even_when_the_error_is_older() {
        let mut q = ToastQueue::default();
        for i in 0..MAX_VISIBLE {
            q.push(unique(ToastKind::Error, i));
        }
        let waiting = [
            ToastKind::Error,
            ToastKind::Success,
            ToastKind::Info,
            ToastKind::Warning,
            ToastKind::Info,
        ];
        for (i, k) in waiting.into_iter().enumerate() {
            q.push(unique(k, 100 + i));
        }
        assert_eq!(q.len(), ToastQueue::CAPACITY);
        q.push(unique(ToastKind::Success, 200));
        // The oldest Info went; the new success slots in among the successes.
        assert_eq!(
            kinds(&q)[MAX_VISIBLE..],
            [
                ToastKind::Error,
                ToastKind::Warning,
                ToastKind::Success,
                ToastKind::Success,
                ToastKind::Info
            ]
        );
        // Then the remaining Info, then the Successes, then the Warning; only then an Error.
        for n in 0..4 {
            q.push(unique(ToastKind::Error, 300 + n));
        }
        assert_eq!(kinds(&q)[MAX_VISIBLE..], [ToastKind::Error; 5]);
        q.push(unique(ToastKind::Error, 400));
        assert_eq!(q.len(), ToastQueue::CAPACITY, "now an old error goes");
    }

    #[test]
    fn a_repeated_message_is_one_toast_with_a_new_revision() {
        let mut q = ToastQueue::default();
        let t = Toast::new(ToastKind::Warning, "Your settings file was damaged.");
        let a = q.push(t.clone());
        let other = q.push(unique(ToastKind::Info, 1));
        let again = q.push(t.clone());
        assert_eq!(again, a, "the existing toast");
        assert_eq!(q.len(), 2);
        let shown = q.shown();
        assert_eq!(shown[0].revision, 1, "its timer restarts");
        assert_eq!(shown[1].id, other);
        assert_eq!(shown[1].revision, 0);
        // A different kind is a different toast, and a toast with an action is never merged.
        q.push(Toast::new(ToastKind::Error, t.message.clone()));
        let undo = t.with_action("Undo");
        let first = q.push(undo.clone());
        let second = q.push(undo);
        assert_ne!(first, second);
        assert_eq!(q.len(), 5);
    }

    #[test]
    fn a_milder_toast_never_pushes_out_waiting_errors() {
        let mut q = ToastQueue::default();
        let errors: Vec<_> = (0..ToastQueue::CAPACITY)
            .map(|n| q.push(unique(ToastKind::Error, n)))
            .collect();
        let info = q.push(unique(ToastKind::Info, 99));
        let ids: Vec<_> = q.iter().map(|(id, _)| id).collect();
        assert_eq!(ids, errors, "every unread error is still there");
        assert!(!q.dismiss(info), "the info was not queued");
        // An equally severe one still replaces the oldest waiting.
        let newest = q.push(unique(ToastKind::Error, 100));
        let ids: Vec<_> = q.iter().map(|(id, _)| id).collect();
        assert!(!ids.contains(&errors[MAX_VISIBLE]) && ids.contains(&newest));
    }

    #[test]
    fn only_errors_persist() {
        for k in ToastKind::ALL {
            let t = Toast::new(k, "x");
            assert_eq!(t.auto_dismiss().is_none(), k == ToastKind::Error, "{k:?}");
            assert_eq!(k.assertive(), k == ToastKind::Error);
            assert_ne!(k.word(), "");
        }
        assert_eq!(
            Toast::new(ToastKind::Info, "x").auto_dismiss(),
            Some(AUTO_DISMISS)
        );
    }

    #[derive(Clone, Debug)]
    enum Op {
        /// A kind and a message number (few numbers, so repeats happen).
        Push(u8, u8),
        Dismiss(usize),
    }

    fn kind_of(n: u8) -> ToastKind {
        ToastKind::ALL[usize::from(n % 4)]
    }

    proptest! {
        /// Whatever happens: bounded; ids unique; a push drops at most one toast and exactly one
        /// when it adds to a full queue; the dropped one is off screen, the least severe and the
        /// oldest of those; survivors keep their order; the screen is never displaced; the
        /// waiting list stays ordered by severity.
        #[test]
        fn queue_invariants(ops in proptest::collection::vec(
            prop_oneof![
                (0u8..4, 0u8..14).prop_map(|(k, m)| Op::Push(k, m)),
                (0usize..12).prop_map(Op::Dismiss),
            ],
            0..120,
        )) {
            let mut q = ToastQueue::default();
            for op in ops {
                match op {
                    Op::Push(k, m) => {
                        let toast = Toast::new(kind_of(k), format!("m{m}"));
                        let before: Vec<_> =
                            q.iter().map(|(id, t)| (id, t.clone())).collect();
                        let repeat = toast.action.is_none() && before.iter().any(|(_, t)| *t == toast);
                        let id = q.push(toast);
                        let after: Vec<_> = q.iter().map(|(id, _)| id).collect();
                        if repeat {
                            prop_assert_eq!(after.len(), before.len(), "a repeat adds nothing");
                            prop_assert!(after.contains(&id));
                            prop_assert_eq!(
                                after.clone(),
                                before.iter().map(|(i, _)| *i).collect::<Vec<_>>()
                            );
                            continue;
                        }
                        let full = before.len() >= ToastQueue::CAPACITY;
                        let gone: Vec<_> = before
                            .iter()
                            .enumerate()
                            .filter(|(_, (i, _))| !after.contains(i))
                            .collect();
                        let mildest_waiting = before
                            .iter()
                            .skip(MAX_VISIBLE)
                            .map(|(_, t)| t.kind.severity())
                            .min();
                        let refused =
                            full && mildest_waiting.is_some_and(|s| kind_of(k).severity() < s);
                        prop_assert_eq!(gone.len(), usize::from(full && !refused));
                        prop_assert_eq!(after.contains(&id), !refused);
                        // Survivors keep their order.
                        let survivors: Vec<_> = before
                            .iter()
                            .map(|(i, _)| *i)
                            .filter(|i| after.contains(i))
                            .collect();
                        let rest: Vec<_> = after.iter().copied().filter(|i| *i != id).collect();
                        prop_assert_eq!(survivors, rest);
                        // The screen is never displaced by a later toast.
                        let screen = before.len().min(MAX_VISIBLE);
                        prop_assert_eq!(
                            before.iter().take(screen).map(|(i, _)| *i).collect::<Vec<_>>(),
                            after.iter().copied().take(screen).collect::<Vec<_>>()
                        );
                        if let Some((pos, (_, victim))) = gone.first() {
                            prop_assert!(*pos >= MAX_VISIBLE, "an on-screen toast was evicted");
                            let v = victim.kind.severity();
                            for (p, (_, other)) in before.iter().enumerate().skip(MAX_VISIBLE) {
                                prop_assert!(other.kind.severity() >= v);
                                if other.kind.severity() == v {
                                    prop_assert!(p >= *pos, "an older equal was kept");
                                }
                            }
                        }
                    }
                    Op::Dismiss(i) => {
                        let id = q.iter().nth(i).map(|(id, _)| id);
                        if let Some(id) = id {
                            prop_assert!(q.dismiss(id));
                        }
                    }
                }
                prop_assert!(q.len() <= ToastQueue::CAPACITY);
                let mut ids: Vec<_> = q.iter().map(|(id, _)| id.get()).collect();
                ids.sort_unstable();
                ids.dedup();
                prop_assert_eq!(ids.len(), q.len());
                prop_assert!(q.visible().count() <= MAX_VISIBLE);
                let waiting: Vec<u8> = q
                    .iter()
                    .skip(MAX_VISIBLE)
                    .map(|(_, t)| t.kind.severity())
                    .collect();
                prop_assert!(waiting.windows(2).all(|w| w[0] >= w[1]), "{waiting:?}");
            }
        }
    }
}
