//! The window's real `NSAccessibility` tree, read in-process with `accessibilityChildren` (what
//! `VoiceOver` sees; needs no Accessibility permission). ADR 0010, layer 4.

use super::{Ns, sleep};
use gpui::AsyncWindowContext;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{msg_send, sel};
use objc2_core_foundation::CGRect;
use std::ffi::CStr;
use std::fmt::Write as _;

/// Guards against a cycle or a runaway tree.
const MAX_DEPTH: usize = 60;
const MAX_NODES: usize = 5000;

/// One accessibility element, read once.
pub struct Node {
    pub element: Retained<AnyObject>,
    pub depth: usize,
    pub role: String,
    pub subrole: String,
    /// The title, or the label when there is no title.
    pub name: String,
    pub help: String,
    pub value: String,
    pub min: String,
    pub max: String,
    pub enabled: bool,
    pub focused: bool,
    pub selected: bool,
    /// In window points from the top left, like GPUI's coordinates.
    pub frame: (f32, f32, f32, f32),
}

impl Node {
    pub fn center(&self) -> (f32, f32) {
        let (x, y, w, h) = self.frame;
        (x + w / 2.0, y + h / 2.0)
    }
}

/// Calls a zero-argument getter that returns an object, if the element has it, as text.
fn text(o: &AnyObject, getter: Sel) -> String {
    // SAFETY: a live object on the main thread; `respondsToSelector:` is checked first, and
    // `description` and `UTF8String` are valid on every NSObject and NSString.
    unsafe {
        let has: bool = msg_send![o, respondsToSelector: getter];
        if !has {
            return String::new();
        }
        let value: *mut AnyObject = msg_send![o, performSelector: getter];
        if value.is_null() {
            return String::new();
        }
        let description: *mut AnyObject = msg_send![value, description];
        if description.is_null() {
            return String::new();
        }
        let chars: *const std::ffi::c_char = msg_send![description, UTF8String];
        if chars.is_null() {
            return String::new();
        }
        CStr::from_ptr(chars).to_string_lossy().into_owned()
    }
}

macro_rules! flag {
    ($o:expr, $getter:ident) => {{
        // SAFETY: a BOOL getter on a live object on the main thread, checked first.
        unsafe {
            let has: bool = msg_send![$o, respondsToSelector: sel!($getter)];
            has && {
                let on: bool = msg_send![$o, $getter];
                on
            }
        }
    }};
}

#[allow(clippy::cast_possible_truncation)]
fn frame_of(ns: &Ns, o: &AnyObject) -> (f32, f32, f32, f32) {
    // SAFETY: AppKit getters on live objects on the main thread, checked first.
    unsafe {
        let has: bool = msg_send![o, respondsToSelector: sel!(accessibilityFrame)];
        if !has {
            return (0.0, 0.0, 0.0, 0.0);
        }
        let screen: CGRect = msg_send![o, accessibilityFrame];
        let r: CGRect = msg_send![&*ns.window, convertRectFromScreen: screen];
        (
            r.origin.x as f32,
            (ns.content_height() - r.origin.y - r.size.height) as f32,
            r.size.width as f32,
            r.size.height as f32,
        )
    }
}

fn visit(ns: &Ns, o: &AnyObject, depth: usize, out: &mut Vec<Node>) {
    if depth > MAX_DEPTH || out.len() >= MAX_NODES {
        return;
    }
    // SAFETY: retains a live object.
    let Some(element) = (unsafe { Retained::retain(std::ptr::from_ref(o).cast_mut()) }) else {
        return;
    };
    let title = text(o, sel!(accessibilityTitle));
    out.push(Node {
        element,
        depth,
        role: text(o, sel!(accessibilityRole)),
        subrole: text(o, sel!(accessibilitySubrole)),
        name: if title.is_empty() {
            text(o, sel!(accessibilityLabel))
        } else {
            title
        },
        help: text(o, sel!(accessibilityHelp)),
        value: text(o, sel!(accessibilityValue)),
        min: text(o, sel!(accessibilityMinValue)),
        max: text(o, sel!(accessibilityMaxValue)),
        enabled: flag!(o, isAccessibilityEnabled),
        focused: flag!(o, isAccessibilityFocused),
        selected: flag!(o, isAccessibilitySelected),
        frame: frame_of(ns, o),
    });
    // SAFETY: AppKit getters on live objects on the main thread, checked first.
    unsafe {
        let has: bool = msg_send![o, respondsToSelector: sel!(accessibilityChildren)];
        if !has {
            return;
        }
        let kids: *mut AnyObject = msg_send![o, accessibilityChildren];
        if kids.is_null() {
            return;
        }
        let count: usize = msg_send![kids, count];
        for i in 0..count {
            let kid: *mut AnyObject = msg_send![kids, objectAtIndex: i];
            if let Some(kid) = kid.as_ref() {
                visit(ns, kid, depth + 1, out);
            }
        }
    }
}

/// The tree as it is now.
fn read(ns: &Ns) -> Vec<Node> {
    let mut out = Vec::new();
    // SAFETY: AppKit getter on a live window on the main thread.
    let content: *mut AnyObject = unsafe { msg_send![&*ns.window, contentView] };
    // SAFETY: the content view lives as long as its window.
    if let Some(content) = unsafe { content.as_ref() } {
        visit(ns, content, 0, &mut out);
    }
    out
}

/// The tree after a redraw. The first read switches accessibility on, and the elements appear
/// with the next frame, so this retries for up to 3 s.
pub async fn tree(ns: &Ns, cx: &mut AsyncWindowContext) -> Result<Vec<Node>, String> {
    let mut nodes = Vec::new();
    for _ in 0..20 {
        cx.update(|window, _| window.refresh())
            .map_err(|e| e.to_string())?;
        sleep(cx, 150).await;
        nodes = read(ns);
        if nodes.len() >= MAX_NODES || nodes.iter().any(|n| n.depth >= MAX_DEPTH) {
            return Err("the accessibility tree is too big or too deep to check".into());
        }
        if nodes.len() > 10 {
            return Ok(nodes);
        }
    }
    Err(format!(
        "the accessibility tree has only {} elements",
        nodes.len()
    ))
}

/// The first element with this role and name.
pub fn find<'a>(nodes: &'a [Node], role: &str, name: &str) -> Result<&'a Node, String> {
    nodes
        .iter()
        .find(|n| n.role == role && n.name == name)
        .ok_or_else(|| {
            let same: Vec<_> = nodes
                .iter()
                .filter(|n| n.role == role)
                .map(|n| n.name.as_str())
                .collect();
            format!("no {role} named {name:?} in the accessibility tree; {role} names: {same:?}")
        })
}

/// One line per element, for a failure report.
pub fn dump(nodes: &[Node]) -> String {
    let mut s = String::new();
    for n in nodes {
        let _ = writeln!(
            s,
            "{}{} {} {:?} value={:?} min={:?} max={:?} help={:?} enabled={} focused={} selected={} {:?}",
            "  ".repeat(n.depth),
            n.role,
            n.subrole,
            n.name,
            n.value,
            n.min,
            n.max,
            n.help,
            n.enabled,
            n.focused,
            n.selected,
            n.frame
        );
    }
    s
}
