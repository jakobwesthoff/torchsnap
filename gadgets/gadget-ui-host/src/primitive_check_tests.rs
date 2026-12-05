// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde_json::{Value, json};
use torchsnap_ui_kit::Primitive;

use super::*;

fn check(tree: Value) -> Result<Primitive<String>, Refusal> {
    Primitive::from_wire(&TreeJson::from_json(tree.to_string()), "view", &Caps::HOST)
}

/// The kind and the detail of the refusal of `tree`.
fn refused(tree: Value) -> (RefusalKind, String) {
    let refusal = check(tree).expect_err("the tree is refused");
    (refusal.kind, refusal.detail)
}

fn entry(key: &str) -> Value {
    json!({ "actionable": { "key": key, "label": key, "child": { "text": { "text": key } } } })
}

#[test]
fn a_clean_tree_passes_unchanged() {
    let tree = json!({ "div": { "key": "root", "children": [
        { "tabgroup": { "key": "rows", "child": { "div": { "children": [entry("a"), entry("b")] } } } },
        { "text": { "text": "Hello\n\tthere" } }
    ] } });
    let node = check(tree.clone()).expect("a clean tree is accepted");
    assert_eq!(serde_json::to_value(&node).expect("the tree writes"), tree);
}

#[test]
fn an_unknown_field_refuses_the_tree_with_its_path() {
    let (kind, detail) = refused(json!({ "div": { "children": [{ "text": { "txt": "a" } }] } }));
    assert_eq!(kind, RefusalKind::Decode);
    assert!(detail.contains("view.div.children[0].text"), "{detail}");
}

#[test]
fn a_value_outside_its_bounds_is_refused_with_the_node_and_the_field() {
    let (kind, detail) = refused(json!({ "div": { "key": "root", "children": [
        { "div": { "sizing": { "size": { "width": { "fraction": 3.0 } } } } }
    ] } }));
    assert_eq!(kind, RefusalKind::BadValue);
    assert!(
        detail.starts_with("/root/#0: sizing.size.width:"),
        "{detail}"
    );
}

#[test]
fn nested_tabgroups_and_nested_actionables_are_refused() {
    let inner = json!({ "tabgroup": { "key": "inner", "child": entry("a") } });
    let tabgroups = json!({ "tabgroup": { "key": "outer", "child": { "div": { "children": [inner, entry("b")] } } } });
    assert_eq!(refused(tabgroups).0, RefusalKind::MisplacedKind);
    let actionables =
        json!({ "actionable": { "key": "outer", "label": "Outer", "child": entry("inner") } });
    let (kind, detail) = refused(actionables);
    assert_eq!(kind, RefusalKind::MisplacedKind);
    assert!(
        detail.contains("an actionable inside an actionable"),
        "{detail}"
    );
}

#[test]
fn a_tabgroup_without_an_actionable_is_refused() {
    let (kind, detail) =
        refused(json!({ "tabgroup": { "key": "empty", "child": { "text": { "text": "none" } } } }));
    assert_eq!(kind, RefusalKind::MisplacedKind);
    assert!(detail.contains("holds no actionable"), "{detail}");
}

#[test]
fn a_spin_turns_only_an_icon() {
    let icon = json!({ "icon": { "icon": { "hero-icon": "arrow-path" } } });
    check(json!({ "animate": { "animation": "spin", "child": icon } })).expect("a spinning icon");
    let text = json!({ "text": { "text": "busy" } });
    assert_eq!(
        refused(json!({ "animate": { "animation": "spin", "child": text } })).0,
        RefusalKind::MisplacedKind
    );
}

#[test]
fn a_view_has_one_overlay_and_one_div_scrolled_from_the_field() {
    let overlay = |label: &str| json!({ "overlay": { "label": label, "child": { "text": { "text": label } } } });
    let scrolled = |key: &str| json!({ "div": { "key": key, "overflow": { "y": "scroll" }, "scroll_from_field": true } });
    let two_overlays = json!({ "div": { "children": [overlay("one"), overlay("two")] } });
    assert_eq!(refused(two_overlays).0, RefusalKind::MisplacedKind);
    let two_scrolled =
        json!({ "div": { "key": "root", "children": [scrolled("first"), scrolled("second")] } });
    let (kind, detail) = refused(two_scrolled);
    assert_eq!(kind, RefusalKind::MisplacedKind);
    assert!(detail.starts_with("/root/second"), "{detail}");
}

#[test]
fn a_key_that_is_unusable_or_taken_is_refused() {
    assert_eq!(refused(entry(" ")).0, RefusalKind::MissingKey);
    assert_eq!(
        refused(json!({ "div": { "key": "a\u{7}b" } })).0,
        RefusalKind::MissingKey
    );
    let (kind, detail) =
        refused(json!({ "div": { "key": "root", "children": [entry("a"), entry("a")] } }));
    assert_eq!(kind, RefusalKind::DuplicateKey);
    assert!(detail.starts_with("/root/a:"), "{detail}");
}

#[test]
fn text_with_control_characters_or_past_its_length_fails_the_decode_with_its_path() {
    let (kind, detail) = refused(json!({ "text": { "text": "a\u{0}b" } }));
    assert_eq!(kind, RefusalKind::Decode);
    assert!(
        detail.contains("view.text.text") && detail.contains("control"),
        "{detail}"
    );
    let long_label = "x".repeat(Caps::HOST.line_graphemes + 1);
    let (kind, detail) = refused(
        json!({ "actionable": { "key": "a", "label": long_label, "child": { "text": { "text": "a" } } } }),
    );
    assert_eq!(kind, RefusalKind::Decode);
    assert!(
        detail.contains("view.actionable.label") && detail.contains("a line is at most"),
        "{detail}"
    );
}

#[test]
fn a_tree_deeper_than_the_cap_is_refused() {
    let mut tree = json!({ "text": { "text": "deep" } });
    for _ in 0..=Caps::HOST.depth {
        tree = json!({ "div": { "children": [tree] } });
    }
    assert_eq!(refused(tree).0, RefusalKind::TooDeep);
}

#[test]
fn an_image_past_the_cap_is_refused() {
    // Rows of 16 images, so no container holds more children than its cap.
    let image = json!({ "image": { "source": { "asset": "a.png" }, "alt": "decorative" } });
    let row = json!({ "div": { "children": vec![image; 16] } });
    let fits = json!({ "div": { "children": vec![row.clone(); MAX_IMAGES / 16] } });
    check(fits).expect("256 images fit");
    let one_more = json!({ "div": { "children": vec![row; MAX_IMAGES / 16 + 1] } });
    assert_eq!(refused(one_more).0, RefusalKind::TooManyImages);
}
