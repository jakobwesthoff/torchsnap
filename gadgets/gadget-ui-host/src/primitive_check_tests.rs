// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde_json::{Value, json};
use torchsnap_ui_kit::Node;

use super::*;

fn check(tree: Value) -> Result<Checked<Node<String>>, Refusal> {
    check_primitives(&TreeJson::from_json(tree.to_string()), "view", &Caps::HOST)
}

fn accepted(tree: Value) -> Checked<Node<String>> {
    check(tree).expect("the tree is accepted")
}

fn written(node: &Node<String>) -> Value {
    serde_json::to_value(node).expect("a checked tree writes")
}

fn kinds(checked: &Checked<Node<String>>) -> Vec<(DiagnosticKind, String)> {
    checked
        .diagnostics
        .iter()
        .map(|diagnostic| (diagnostic.kind, diagnostic.path.clone()))
        .collect()
}

fn entry(key: &str) -> Value {
    json!({ "actionable": { "key": key, "label": key, "child": { "text": { "text": key } } } })
}

#[test]
fn a_clean_tree_passes_unchanged() {
    let tree = json!({ "div": { "key": "root", "children": [
        { "tabgroup": { "key": "rows", "child": { "div": { "children": [entry("a"), entry("b")] } } } },
        { "text": { "text": "Hello" } }
    ] } });
    let checked = accepted(tree.clone());
    assert_eq!(checked.diagnostics, []);
    assert_eq!(written(&checked.value), tree);
}

#[test]
fn an_unknown_field_refuses_the_tree_with_its_path() {
    let refusal = check(json!({ "div": { "children": [{ "text": { "txt": "a" } }] } }))
        .expect_err("an unknown field");
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal.detail.contains("view.div.children[0].text"),
        "{}",
        refusal.detail
    );
}

#[test]
fn a_value_outside_its_bounds_is_repaired_and_named() {
    let checked = accepted(json!({ "div": { "key": "root", "children": [
        { "div": { "sizing": { "size": { "width": { "fraction": 3.0 } } } } }
    ] } }));
    assert_eq!(
        kinds(&checked),
        [(DiagnosticKind::BadPropertyValue, "/root/#0".to_owned())]
    );
    assert_eq!(
        written(&checked.value)["div"]["children"][0]["div"]["sizing"]["size"]["width"],
        json!({ "fraction": 1.0 })
    );
}

#[test]
fn a_tabgroup_inside_a_tabgroup_is_refused() {
    let inner = json!({ "tabgroup": { "key": "inner", "child": entry("a") } });
    let refusal = check(json!({ "tabgroup": { "key": "outer", "child": { "div": { "children": [inner, entry("b")] } } } }))
        .expect_err("nested tab groups");
    assert_eq!(refusal.kind, RefusalKind::MisplacedKind);
}

#[test]
fn a_tabgroup_without_an_actionable_draws_as_its_child() {
    let checked = accepted(
        json!({ "tabgroup": { "key": "empty", "child": { "text": { "text": "none" } } } }),
    );
    assert_eq!(
        kinds(&checked),
        [(DiagnosticKind::EmptyGroup, "/empty".to_owned())]
    );
    assert_eq!(
        written(&checked.value),
        json!({ "text": { "text": "none" } })
    );
}

#[test]
fn a_spin_turns_only_an_icon() {
    let icon = json!({ "icon": { "icon": { "hero-icon": "arrow-path" } } });
    let spinning = accepted(json!({ "animate": { "animation": "spin", "child": icon.clone() } }));
    assert_eq!(spinning.diagnostics, []);
    let text = json!({ "text": { "text": "busy" } });
    let still = accepted(json!({ "animate": { "animation": "spin", "child": text.clone() } }));
    assert_eq!(
        kinds(&still),
        [(DiagnosticKind::MisplacedKind, "/".to_owned())]
    );
    assert_eq!(written(&still.value), text);
}

#[test]
fn a_view_keeps_one_overlay_and_one_div_scrolled_from_the_field() {
    let overlay = |label: &str| json!({ "overlay": { "label": label, "child": { "text": { "text": label } } } });
    let scrolled = |key: &str| json!({ "div": { "key": key, "overflow": { "y": "scroll" }, "scroll_from_field": true } });
    let checked = accepted(json!({ "div": { "key": "root", "children": [
        scrolled("first"), scrolled("second"), overlay("one"), overlay("two")
    ] } }));
    assert_eq!(
        kinds(&checked),
        [
            (DiagnosticKind::MisplacedKind, "/root/second".to_owned()),
            (DiagnosticKind::MisplacedKind, "/root/#3".to_owned()),
        ]
    );
    let children = &written(&checked.value)["div"]["children"];
    assert_eq!(
        children.as_array().map(Vec::len),
        Some(3),
        "the second overlay is dropped"
    );
    assert_eq!(children[1]["div"].get("scroll_from_field"), None);
}

#[test]
fn an_actionable_without_a_usable_key_is_refused_and_a_div_loses_its_key() {
    let refusal = check(entry(" ")).expect_err("a blank key");
    assert_eq!(refusal.kind, RefusalKind::MissingKey);
    let checked = accepted(json!({ "div": { "key": "\u{7}" } }));
    assert_eq!(
        kinds(&checked),
        [(DiagnosticKind::KeyRejected, "/".to_owned())]
    );
    assert_eq!(written(&checked.value), json!({ "div": {} }));
}

#[test]
fn texts_are_cleaned() {
    let checked = accepted(json!({ "text": { "text": "a\u{0}b" } }));
    assert_eq!(written(&checked.value), json!({ "text": { "text": "ab" } }));
}

#[test]
fn a_tree_deeper_than_the_cap_is_refused() {
    let mut tree = json!({ "text": { "text": "deep" } });
    for _ in 0..=Caps::HOST.depth {
        tree = json!({ "div": { "children": [tree] } });
    }
    let refusal = check(tree).expect_err("too deep");
    assert_eq!(refusal.kind, RefusalKind::TooDeep);
}

#[test]
fn a_key_used_by_an_earlier_sibling_drops_its_node() {
    let checked = accepted(
        json!({ "div": { "key": "root", "children": [entry("a"), entry("a"), entry("b")] } }),
    );
    assert_eq!(
        kinds(&checked),
        [(DiagnosticKind::DuplicateKey, "/root/a".to_owned())]
    );
    let keys: Vec<Value> = written(&checked.value)["div"]["children"]
        .as_array()
        .expect("children")
        .iter()
        .map(|child| child["actionable"]["key"].clone())
        .collect();
    assert_eq!(keys, [json!("a"), json!("b")]);
}

#[test]
fn an_image_past_the_cap_keeps_an_empty_box() {
    // Rows of 16 images, so no container holds more children than its cap.
    let image = json!({ "image": { "source": { "asset": "a.png" }, "alt": "decorative" } });
    let row = json!({ "div": { "children": vec![image; 16] } });
    let rows = MAX_IMAGES / 16 + 1;
    let checked = accepted(json!({ "div": { "key": "root", "children": vec![row; rows] } }));
    assert_eq!(checked.diagnostics.len(), 1, "{:?}", checked.diagnostics);
    let written = written(&checked.value);
    let last_row = &written["div"]["children"][rows - 1]["div"]["children"];
    assert!(
        last_row[0].get("div").is_some(),
        "the 257th image is a box: {last_row}"
    );
    let full_row = &written["div"]["children"][rows - 2]["div"]["children"];
    assert!(full_row[15].get("image").is_some(), "the 256th image stays");
}
