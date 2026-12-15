//! Task 2.9 spike: an accessibility-tree gallery with one of each primitive the Phase 2 shell
//! plans to use (button, radio group / segmented, tree, NumberInput, command list, notification,
//! switch), each next to a "fallback" variant built from GPUI's own aria_* primitives.
//!
//! Used by two entry points:
//!   - `tests/logical.rs`: VisualTestContext + simulate_accessibility_activation -> debug_a11y_tree_json
//!   - `src/main.rs`: opens the real window and walks NSAccessibility in-process.
//!
//! Throwaway code (spikes/README.md).

use gpui::{
    Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, prelude::*, px,
};
use gpui_component::{
    Icon, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _, Toggle, ToggleGroup},
    command::{Command, CommandItem, CommandState},
    input::{Input, InputState, NumberInput},
    list::ListItem,
    live_region::LiveRegion,
    notification::Notification,
    radio::{Radio, RadioGroup},
    switch::Switch,
    tree::{TreeItem, TreeState, tree},
};
use gpui_kit_assets::IconName as Lucide;

gpui_kit_assets::icon_assets!(
    ExtraIcons,
    [Box, Search, Sun, Moon, SunMoon, Folder, ChevronRight, ChevronDown, Ruler, Check, Plus]
);

/// Asset source: the Lucide subset above on top of the kit's defaults.
pub struct AppAssets;
impl gpui::AssetSource for AppAssets {
    fn load(&self, path: &str) -> gpui::Result<Option<std::borrow::Cow<'static, [u8]>>> {
        if let Some(b) = ExtraIcons.load(path)? {
            return Ok(Some(b));
        }
        gpui_kit_assets::Assets.load(path)
    }
    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        let mut p = gpui_kit_assets::Assets.list(path)?;
        p.extend(ExtraIcons.list(path)?);
        p.sort();
        p.dedup();
        Ok(p)
    }
}

/// The gallery view.
pub struct Gallery {
    number: Entity<InputState>,
    depth: Entity<InputState>,
    tree: Entity<TreeState>,
    command: Entity<CommandState>,
    switch_on: bool,
    radio: usize,
    toggle: usize,
    segmented: usize,
    height_mm: f64,
}

impl Gallery {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let number = cx.new(|cx| InputState::new(window, cx).default_value("40.00"));
        let depth = cx.new(|cx| InputState::new(window, cx).default_value("30.00"));
        let tree = cx.new(|cx| {
            TreeState::new(cx).items(vec![
                TreeItem::new("doc", "Bracket v3")
                    .expanded(true)
                    .child(TreeItem::new("origin", "Origin"))
                    .child(
                        TreeItem::new("sketches", "Sketches")
                            .expanded(true)
                            .child(TreeItem::new("s1", "Base profile")),
                    )
                    .child(
                        TreeItem::new("bodies", "Bodies")
                            .expanded(false)
                            .child(TreeItem::new("b1", "Body 1")),
                    ),
            ])
        });
        let command = cx.new(|cx| CommandState::new(window, cx));
        Self { number, depth, tree, command, switch_on: false, radio: 0, toggle: 0, segmented: 1, height_mm: 20.0 }
    }

    /// Pushes one toast through gpui-component's `Notification`.
    pub fn push_toast(&self, window: &mut Window, cx: &mut gpui::App) {
        window.push_notification(Notification::success("Exported bracket.stl").title("Export finished"), cx);
    }

    fn section(title: &'static str) -> gpui::Div {
        div().flex().flex_col().gap(px(6.)).child(div().text_size(px(11.)).child(title))
    }
}

impl Render for Gallery {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // ---- 1. buttons ----
        let buttons = Self::section("Buttons").child(
            div()
                .id("toolbar")
                .role(Role::Toolbar)
                .aria_label("Modeling tools")
                .flex()
                .gap(px(6.))
                .child(Button::new("btn-icon-labeled").icon(Icon::new(Lucide::Box)).ghost().accessibility_label("Extrude"))
                .child(Button::new("btn-icon-unlabeled").icon(Icon::new(Lucide::Ruler)).ghost())
                .child(Button::new("btn-label").label("Export")),
        );

        // ---- 2. radio group / segmented-like ----
        let radio = Self::section("Radio group (gpui-component RadioGroup)").child(
            RadioGroup::horizontal("radio-group")
                .selected_index(Some(self.radio))
                .children(["Light", "Dark", "Match system"].map(|l| Radio::new(l).label(l)))
                .on_click(cx.listener(|this, ix: &usize, _, cx| {
                    this.radio = *ix;
                    cx.notify();
                })),
        );
        let toggles = Self::section("Segmented (gpui-component ToggleGroup)").child(
            ToggleGroup::new("toggle-group")
                .segmented()
                .single()
                .child(Toggle::new("tg-model").label("Model").checked(self.toggle == 0))
                .child(Toggle::new("tg-sketch").label("Sketch").checked(self.toggle == 1))
                .child(Toggle::new("tg-print").label("Print").checked(self.toggle == 2))
                .on_click(cx.listener(|this, checks: &Vec<bool>, _, cx| {
                    this.toggle = checks.iter().position(|c| *c).unwrap_or(0);
                    cx.notify();
                })),
        );
        // Custom segmented control built from GPUI primitives: role + aria_selected on each segment,
        // and a "label carries state" variant for the native fallback check.
        let seg_labels = ["Model", "Sketch", "Print"];
        let custom_seg = Self::section("Segmented (custom, aria_selected)").child(
            div()
                .id("seg")
                .role(Role::RadioGroup)
                .aria_label("Workspace mode")
                .flex()
                .gap(px(2.))
                .children(seg_labels.iter().enumerate().map(|(i, l)| {
                    let sel = self.segmented == i;
                    div()
                        .id(("seg", i))
                        .role(Role::RadioButton)
                        .aria_label(*l)
                        .aria_selected(sel)
                        .aria_toggled(if sel { gpui::Toggled::True } else { gpui::Toggled::False })
                        .px(px(10.))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.segmented = i;
                            cx.notify();
                        }))
                        .child(gpui::text!(*l).with_id(i))
                })),
        );
        let label_seg = Self::section("Segmented (fallback: label carries state)").child(
            div()
                .id("seg-label")
                .role(Role::RadioGroup)
                .aria_label("Appearance")
                .flex()
                .gap(px(2.))
                .children(["Light", "Dark"].iter().enumerate().map(|(i, l)| {
                    let sel = self.radio == i;
                    let name = if sel { format!("{l}, selected") } else { (*l).to_string() };
                    div()
                        .id(("seg-label", i))
                        .role(Role::Button)
                        .aria_label(name)
                        .px(px(10.))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.radio = i;
                            cx.notify();
                        }))
                        .child(gpui::Text::new_inaccessible(SharedString::from(*l)))
                })),
        );

        // ---- 3. tree ----
        let tree_view = Self::section("Tree (gpui-component tree)").child(
            div().h(px(150.)).w(px(260.)).child(tree(&self.tree, |ix, entry, _selected, _w, _cx| {
                ListItem::new(ix).pl(px(12. * entry.depth() as f32)).child(entry.item().label.clone())
            })),
        );
        // Fallback tree rows from primitives: role TreeItem + level + expanded + selected.
        let rows = [("Bracket v3", 1usize, Some(true)), ("Sketches", 2, Some(true)), ("Bodies", 2, Some(false)), ("Origin", 2, None)];
        let custom_tree = Self::section("Tree (custom rows: aria_level/aria_expanded)").child(
            div().id("ctree").role(Role::Tree).aria_label("Feature tree").children(rows.iter().enumerate().map(
                |(i, (label, level, expanded))| {
                    // Fallback: the label carries expanded state and level, because accesskit_macos
                    // exposes neither (see docs/specs/ui-spike/a11y-gaps.md). The aria_* values stay
                    // set so the logical tree (and a future adapter) keeps the clean semantics.
                    let state = match expanded {
                        Some(true) => ", expanded",
                        Some(false) => ", collapsed",
                        None => "",
                    };
                    let mut row = div()
                        .id(("crow", i))
                        .role(Role::TreeItem)
                        .aria_label(format!("{label}{state}, level {level}"))
                        .aria_level(*level)
                        .aria_selected(i == 0)
                        .pl(px(12. * *level as f32));
                    if let Some(e) = expanded {
                        row = row.aria_expanded(*e);
                    }
                    row.child(gpui::Text::new_inaccessible(SharedString::from(*label)))
                },
            )),
        );

        // ---- 4. NumberInput ----
        let number = Self::section("NumberInput").child(
            div().w(px(200.)).child(
                NumberInput::new(&self.number)
                    .small()
                    .accessibility_label("Width")
                    .suffix(div().text_size(px(11.)).child("mm")),
            ),
        );
        let h = self.height_mm;
        let custom_number = Self::section("Number field (custom SpinButton)").child(
            div()
                .id("height")
                .focusable()
                .tab_stop(true)
                .role(Role::SpinButton)
                .aria_label("Height")
                .aria_value(format!("{h:.0} millimeters"))
                .aria_numeric_value(h)
                .aria_min_numeric_value(0.1)
                .aria_max_numeric_value(500.0)
                .aria_numeric_value_step(1.0)
                .on_a11y_action(gpui::AccessibleAction::Increment, {
                    let this = cx.entity().downgrade();
                    move |_, _, cx| {
                        this.update(cx, |t, cx| {
                            t.height_mm += 1.0;
                            cx.notify();
                        })
                        .ok();
                    }
                })
                .child(gpui::Text::new_inaccessible(SharedString::from(format!("{h:.0} mm")))),
        );

        let d = 30.0;
        let field = Self::section("NumberField (fallback: SpinButton wrapper + labelled inner Input)").child(
            div()
                .id("depth")
                .role(Role::SpinButton)
                .aria_label("Depth")
                .aria_value(format!("{d:.0} millimeters"))
                .aria_numeric_value(d)
                .aria_min_numeric_value(0.1)
                .aria_max_numeric_value(500.0)
                .aria_numeric_value_step(1.0)
                .w(px(200.))
                .child(Input::new(&self.depth).small().aria_label("Depth")),
        );

        // ---- 5. command list ----
        let command = Self::section("Command list").child(
            div().w(px(320.)).h(px(170.)).child(
                Command::new(&self.command)
                    .placeholder("Search commands")
                    .items(["Extrude", "Revolve", "Fillet"].map(|n| CommandItem::new().label(n).icon(Icon::new(Lucide::Box)))),
            ),
        );

        // ---- 6. notification: the real one is pushed by the host; plus a LiveRegion ----
        let live = Self::section("Toast / live region").child(LiveRegion::new("status", "Exported bracket.stl").text_sm());

        // ---- 7. switch ----
        let sw = Self::section("Switch").child(
            Switch::new("switch")
                .checked(self.switch_on)
                .label("Show grid")
                .on_click(cx.listener(|this, on: &bool, _, cx| {
                    this.switch_on = *on;
                    cx.notify();
                })),
        );

        div()
            .id("gallery")
            .role(Role::Group)
            .aria_label("Gallery")
            .size_full()
            .p(px(16.))
            .flex()
            .gap(px(24.))
            .child(div().flex().flex_col().gap(px(14.)).child(buttons).child(radio).child(toggles).child(custom_seg).child(label_seg).child(sw))
            .child(div().flex().flex_col().gap(px(14.)).child(tree_view).child(custom_tree).child(number).child(custom_number).child(field).child(live))
            .child(command)
    }
}
