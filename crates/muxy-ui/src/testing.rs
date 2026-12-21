pub mod native;

use crate::runtime::VisualTestContext;
use serde_json::Value;

#[track_caller]
#[allow(
    clippy::expect_used,
    reason = "An unavailable tree must fail the calling test"
)]
pub fn accessibility_tree(cx: &mut VisualTestContext) -> Vec<Value> {
    if !cx.update(|window, _| window.is_a11y_active()) {
        cx.simulate_accessibility_activation();
    }
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let json = cx
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("window has no accessibility tree");
    let tree: Value = serde_json::from_str(&json).expect("invalid accessibility tree");
    let root = tree["root"].as_str().expect("missing accessibility root");
    let mut nodes = Vec::new();
    visit(&tree, root, &mut nodes);
    nodes
}

fn visit(tree: &Value, id: &str, nodes: &mut Vec<Value>) {
    let node = &tree["nodes"][id];
    let mut entry = node["aria"].clone();
    if tree["gpui_focus"] == id {
        entry["focused"] = true.into();
    }
    if tree["active_descendant_focus"] == id {
        entry["active_descendant"] = true.into();
    }
    nodes.push(entry);
    if let Some(children) = node["children"].as_array() {
        for child in children.iter().filter_map(Value::as_str) {
            visit(tree, child, nodes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normalization_preserves_tree_order_and_focus_without_ids() {
        let frame = json!({
            "gpui_focus": "z",
            "active_descendant_focus": "aa",
            "nodes": {
                "wrapper": { "children": ["z", "a"], "aria": { "role": "Window" } },
                "z": { "children": ["aa"], "aria": { "role": "Tree" }, "element_id": "id" },
                "aa": { "aria": { "role": "TreeItem", "expanded": false }, "accesskit_id": "42" },
                "a": { "aria": { "role": "Button" } }
            }
        });
        let mut nodes = Vec::new();
        visit(&frame, "wrapper", &mut nodes);
        assert_eq!(
            nodes,
            [
                json!({ "role": "Window" }),
                json!({ "role": "Tree", "focused": true }),
                json!({ "role": "TreeItem", "expanded": false, "active_descendant": true }),
                json!({ "role": "Button" }),
            ]
        );
    }
}
