//! `KeyBinding`s generated from each command's `default_binding` (ADR 0008 "Keybindings").
//!
//! Tooltips and the palette read the live binding back with `Window::bindings_for_action`, so a
//! future user override shows correctly; nothing else should read `default_binding` for display.

use std::fmt;
use std::rc::Rc;

use gpui::{App, KeyBinding, KeyBindingContextPredicate};

use super::{BindingSource, COMMANDS, CommandSpec};

/// A default binding that GPUI could not parse. The binding is skipped; the invariant tests make
/// sure the shipped table has none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingError {
    /// Whose binding failed: a command ID, or a native menu item's title.
    pub owner: &'static str,
    /// The keystroke text.
    pub keys: &'static str,
    /// What went wrong.
    pub reason: String,
}

impl fmt::Display for BindingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "`{}`: invalid default binding `{}`: {}",
            self.owner, self.keys, self.reason
        )
    }
}

impl std::error::Error for BindingError {}

/// Builds the `KeyBinding` for one command, or `None` if it has no default binding or the binding
/// is [`BindingSource::ProvidedByInput`] (gpui-base binds those itself).
///
/// # Errors
/// Returns a [`BindingError`] if the keystroke or context does not parse.
pub fn key_binding(spec: &CommandSpec, cx: &App) -> Result<Option<KeyBinding>, BindingError> {
    let Some(binding) = spec
        .default_binding
        .filter(|b| b.source == BindingSource::Registry)
    else {
        return Ok(None);
    };
    let err = |reason: String| BindingError {
        owner: spec.id.as_str(),
        keys: binding.keys,
        reason,
    };
    let predicate = binding
        .context
        .predicate()
        .map(|c| KeyBindingContextPredicate::parse(c).map(Rc::new))
        .transpose()
        .map_err(|e| err(e.to_string()))?;
    KeyBinding::load(binding.keys, (spec.action)(), predicate, false, None, cx)
        .map(Some)
        .map_err(|e| err(e.to_string()))
}

/// Builds every registry binding. Bindings that fail to parse are left out and returned as
/// errors.
#[must_use]
pub fn key_bindings(cx: &App) -> (Vec<KeyBinding>, Vec<BindingError>) {
    let mut bindings = Vec::new();
    let mut errors = Vec::new();
    for spec in COMMANDS {
        match key_binding(spec, cx) {
            Ok(Some(b)) => bindings.push(b),
            Ok(None) => {}
            Err(e) => errors.push(e),
        }
    }
    (bindings, errors)
}
