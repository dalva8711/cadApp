//! Logical accessibility-tree assertions (ADR 0010 section 3). Works on a `VisualTestContext`
//! from `TestAppContext::add_window_view`; the tree comes from `debug_a11y_tree_json`.
use gpui::VisualTestContext;
use serde_json::Value;

/// Roles whose own value is their text.
pub const TEXT_ROLES: &[&str] = &["Label", "StaticText", "TextRun"];

/// Roles that must carry an accessible name.
pub const NAMED_ROLES: &[&str] = &[
    "Button",
    "Switch",
    "CheckBox",
    "RadioButton",
    "SpinButton",
    "TextInput",
    "Tree",
    "Slider",
    "ComboBox",
];

/// Expected state of a node; `None` fields are not checked.
#[derive(Clone, Debug, Default)]
pub struct State<'a> {
    /// `selected`.
    pub selected: Option<bool>,
    /// `expanded`.
    pub expanded: Option<bool>,
    /// `disabled` (absent in the tree counts as false).
    pub disabled: Option<bool>,
    /// Whether GPUI focus is on this node.
    pub focused: Option<bool>,
    /// `toggled` ("True" / "False" / "Mixed").
    pub toggled: Option<&'a str>,
    /// `value` (for example "40 millimeters").
    pub value: Option<&'a str>,
}

/// A snapshot of the logical tree.
pub struct Tree(Value);

/// Enables accessibility and draws a frame. Call once after creating the window.
pub fn activate(vcx: &mut VisualTestContext) {
    vcx.simulate_accessibility_activation();
    vcx.run_until_parked();
    vcx.update(|w, _| w.refresh());
    vcx.run_until_parked();
}

/// Reads the tree. Panics on `None` (after activation that means the harness is broken).
pub fn tree(vcx: &mut VisualTestContext) -> Tree {
    let json = vcx
        .update(|w, _| w.debug_a11y_tree_json())
        .expect("debug_a11y_tree_json returned None: call a11y::activate first");
    Tree(serde_json::from_str(&json).expect("a11y tree is valid JSON"))
}

impl Tree {
    fn nodes(&self) -> impl Iterator<Item = (&String, &Value)> {
        self.0["nodes"].as_object().into_iter().flatten()
    }

    fn role(n: &Value) -> &str {
        n["aria"]["role"].as_str().unwrap_or("")
    }

    /// The accessible name of node `n`: its label; for text roles (`Label`, `StaticText`,
    /// `TextRun`) its value; for a control, the text of a descendant text node (the search does
    /// not enter nested controls). A control's own value (a text field's content, a spin
    /// button's number) is not a name.
    fn name(&self, n: &Value) -> String {
        if let Some(l) = n["aria"]["label"].as_str().filter(|l| !l.is_empty()) {
            return l.to_string();
        }
        if TEXT_ROLES.contains(&Self::role(n)) {
            return n["aria"]["value"].as_str().unwrap_or("").to_string();
        }
        for c in n["children"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            let child = &self.0["nodes"][c];
            // A nested control has its own name; a wrapper must not borrow it, so the search
            // stops at (and never descends into) nodes whose role is in `NAMED_ROLES`.
            if NAMED_ROLES.contains(&Self::role(child)) {
                continue;
            }
            let found = self.name(child);
            if !found.is_empty() {
                return found;
            }
        }
        String::new()
    }

    /// Number of nodes.
    pub fn len(&self) -> usize {
        self.0["nodes"].as_object().map_or(0, serde_json::Map::len)
    }

    /// True when empty.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Descriptions ("Role element_id") of nodes in `NAMED_ROLES` with no accessible name.
    pub fn unlabeled(&self) -> Vec<String> {
        self.nodes()
            .filter(|(_, n)| NAMED_ROLES.contains(&Self::role(n)) && self.name(n).is_empty())
            .map(|(_, n)| format!("{} {}", Self::role(n), n["element_id"]))
            .collect()
    }

    /// The first node with `role` and accessible `name`.
    pub fn find(&self, role: &str, name: &str) -> Option<(&String, &Value)> {
        self.nodes()
            .find(|(_, n)| Self::role(n) == role && self.name(n) == name)
    }

    /// The active descendant of the focused node as "Role:name", if any (`aria-activedescendant`).
    pub fn active_descendant(&self) -> Option<String> {
        let id = self.0["active_descendant_focus"].as_str()?;
        let n = &self.0["nodes"][id];
        Some(format!("{}:{}", Self::role(n), self.name(n)))
    }

    /// The focus holder as "Role:name", if any.
    pub fn focus(&self) -> Option<String> {
        let id = self.0["gpui_focus"].as_str()?;
        let n = &self.0["nodes"][id];
        Some(format!("{}:{}", Self::role(n), self.name(n)))
    }
}

/// Asserts a node with `role` and `name` exists and has the expected `state`.
pub fn assert_a11y(tree: &Tree, role: &str, name: &str, state: &State) {
    let (id, n) = tree
        .find(role, name)
        .unwrap_or_else(|| panic!("no a11y node {role} named {name:?}"));
    let a = &n["aria"];
    if let Some(d) = state.disabled {
        assert_eq!(
            a["disabled"].as_bool().unwrap_or(false),
            d,
            "{role} {name:?}: disabled"
        );
    }
    if let Some(f) = state.focused {
        assert_eq!(
            tree.0["gpui_focus"].as_str() == Some(id.as_str()),
            f,
            "{role} {name:?}: focused"
        );
    }
    if let Some(s) = state.selected {
        assert_eq!(
            a["selected"].as_bool(),
            Some(s),
            "{role} {name:?}: selected"
        );
    }
    if let Some(e) = state.expanded {
        assert_eq!(
            a["expanded"].as_bool(),
            Some(e),
            "{role} {name:?}: expanded"
        );
    }
    if let Some(t) = state.toggled {
        assert_eq!(a["toggled"].as_str(), Some(t), "{role} {name:?}: toggled");
    }
    if let Some(v) = state.value {
        assert_eq!(a["value"].as_str(), Some(v), "{role} {name:?}: value");
    }
}

/// Asserts no control in `NAMED_ROLES` is nameless.
pub fn assert_no_unlabeled(tree: &Tree) {
    let bad = tree.unlabeled();
    assert!(bad.is_empty(), "unlabeled controls: {bad:?}");
}

/// Presses Tab and returns the focus holders in order until the cycle wraps (a holder repeats).
/// Panics if a press leaves no focus holder, or if `max` presses never wrap (the order is longer
/// than expected, or focus is trapped).
pub fn tab_order(vcx: &mut VisualTestContext, max: usize) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for press in 1..=max {
        vcx.simulate_keystrokes("tab");
        vcx.run_until_parked();
        let f = tree(vcx)
            .focus()
            .unwrap_or_else(|| panic!("no focus holder after Tab press {press} (seen {seen:?})"));
        if seen.contains(&f) {
            return seen;
        }
        seen.push(f);
    }
    panic!("tab_order: {max} presses did not wrap; seen {seen:?}");
}
