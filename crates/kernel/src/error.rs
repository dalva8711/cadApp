//! The kernel's typed error.

/// Why a kernel operation failed.
///
/// Every variant is recoverable: nothing in this crate panics or aborts on bad input. The
/// messages are written to be shown to the user, or handed back to the AI agent (Phase 8).
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum KernelError {
    /// An argument was rejected before it reached the geometry kernel.
    #[error("invalid {param} = {value}: {reason}")]
    InvalidInput {
        /// The parameter's name, as in the function signature (for example `"dx"`).
        param: &'static str,
        /// The rejected value.
        value: f64,
        /// Why it was rejected, including the allowed range.
        reason: String,
    },

    /// The geometry kernel reported a failure. `message` is the kernel's own text.
    #[error("{op} failed in the geometry kernel: {message}")]
    Kernel {
        /// The operation that failed (for example `"tessellate"`).
        op: &'static str,
        /// The kernel's message.
        message: String,
    },

    /// The kernel returned a result that fails cadApp's sanity checks (for example a solid with
    /// no volume, or a mesh with out-of-range indices). It is never handed out as a value.
    #[error("{op} produced an invalid result: {reason}")]
    InvalidResult {
        /// The operation whose result was rejected.
        op: &'static str,
        /// What was wrong with it.
        reason: String,
    },
}
