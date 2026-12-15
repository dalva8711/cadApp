//! The toast view model. `cad-app` owns the queue (`AppState::notify`); the toast component
//! renders one [`Toast`] at a time.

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

/// One toast message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toast {
    /// Severity.
    pub kind: ToastKind,
    /// User-facing text: one or two plain sentences.
    pub message: String,
}

impl Toast {
    /// Creates a toast.
    #[must_use]
    pub fn new(kind: ToastKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}
