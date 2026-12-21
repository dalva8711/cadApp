//! Global listeners for the `app.*` commands (ADR 0008 "Where handlers live").
//!
//! `app.*` commands are registered with `App::on_action`, so they run whatever window is key,
//! including the Settings window. Every listener forwards to one [`CommandSink`]; the shell
//! (tasks 2.30 palette, 2.33 settings, 2.19 theme) decides what each command does.

use std::any::TypeId;
use std::rc::Rc;

use gpui::{Action, App};

use super::registry::{
    About, CommandPalette, KeyboardShortcuts, Settings, ThemeDark, ThemeLight, ThemeSystem,
};
use super::{CommandId, for_type};

/// Runs an app-global command. Receives the command's ID; never sees GPUI action types.
pub type CommandSink = Rc<dyn Fn(CommandId, &mut App)>;

/// One typed registration per `app.*` command. The invariant tests dispatch every `app.*`
/// command and fail if one is missing here.
const LISTENERS: &[fn(&mut App, &CommandSink)] = &[
    listen::<CommandPalette>,
    listen::<Settings>,
    listen::<ThemeSystem>,
    listen::<ThemeLight>,
    listen::<ThemeDark>,
    listen::<About>,
    listen::<KeyboardShortcuts>,
];

/// Resolves the command once, at registration, so dispatch neither boxes nor searches.
fn listen<A: Action>(cx: &mut App, sink: &CommandSink) {
    let Some(id) = for_type(TypeId::of::<A>()).map(|c| c.id) else {
        debug_assert!(false, "global listener for an unregistered action");
        return;
    };
    let sink = Rc::clone(sink);
    cx.on_action(move |_: &A, cx| sink(id, cx));
}

/// Registers the global listener for every `app.*` command.
pub fn register(cx: &mut App, sink: &CommandSink) {
    for listen in LISTENERS {
        listen(cx, sink);
    }
}
