//! Logical accessibility tree: VisualTestContext + simulate_accessibility_activation, dumped to
//! `out/logical-tree.json` (and a flattened `out/logical-tree.txt`). Task 2.9.

use a11y_gallery::Gallery;
use gpui::{AppContext as _, TestAppContext, VisualTestContext};
use gpui_component::{Root, WindowExt as _, notification::Notification};

fn dump(vcx: &mut VisualTestContext, name: &str) -> String {
    let json = vcx
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("debug_a11y_tree_json returned None after activation");
    std::fs::create_dir_all("out").unwrap();
    std::fs::write(format!("out/{name}.json"), &json).unwrap();
    json
}

#[gpui::test]
fn dump_logical_tree(cx: &mut TestAppContext) {
    cx.update(|cx| gpui_component::init(cx));
    let (_root, vcx) = cx.add_window_view(|window, cx| {
        let gallery = cx.new(|cx| Gallery::new(window, cx));
        Root::new(gallery, window, cx)
    });

    // Before activation the tree is None (the documented behaviour).
    let before = vcx.update(|window, _| window.debug_a11y_tree_json());
    println!("before activation: {}", if before.is_none() { "None" } else { "Some" });

    vcx.simulate_accessibility_activation();
    vcx.update(|window, cx| {
        window.push_notification(Notification::success("Exported bracket.stl").title("Export finished"), cx);
    });
    vcx.run_until_parked();
    vcx.update(|window, _| window.refresh());
    vcx.run_until_parked();
    let json = dump(vcx, "logical-tree");
    assert!(json.len() > 100);
    assert!(before.is_none(), "tree should not exist before activation");
}

/// Focus order: Tab through the gallery and record which node holds GPUI focus each step.
#[gpui::test]
fn tab_order(cx: &mut TestAppContext) {
    cx.update(|cx| gpui_component::init(cx));
    let (_root, vcx) = cx.add_window_view(|window, cx| {
        let gallery = cx.new(|cx| Gallery::new(window, cx));
        Root::new(gallery, window, cx)
    });
    vcx.simulate_accessibility_activation();
    let mut lines = Vec::new();
    for step in 0..24 {
        vcx.simulate_keystrokes("tab");
        vcx.run_until_parked();
        let json = vcx.update(|w, _| w.debug_a11y_tree_json()).expect("tree");
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        let desc = match v["gpui_focus"].as_str() {
            None => "<none>".to_string(),
            Some(id) => {
                let n = &v["nodes"][id];
                format!("{} {} label={}", n["aria"]["role"], n["element_id"], n["aria"]["label"])
            }
        };
        lines.push(format!("{step:02} {desc}"));
    }
    std::fs::create_dir_all("out").unwrap();
    std::fs::write("out/tab-order.txt", lines.join("\n")).unwrap();
}

