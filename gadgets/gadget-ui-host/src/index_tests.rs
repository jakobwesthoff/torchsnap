// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde_json::{Value, json};
use torchsnap_ui_kit::Primitive;

use super::*;

fn tree(value: Value) -> Primitive<String> {
    serde_json::from_value(value).expect("a test tree decodes")
}

fn entry(key: &str) -> Value {
    json!({ "actionable": { "key": key, "label": key,
        "actions": { "primary": { "command": format!("open:{key}") } },
        "child": { "text": { "text": key } } } })
}

#[test]
fn actionables_come_in_tree_order_with_the_renderer_s_paths() {
    let tree = tree(json!({ "div": { "children": [
        entry("first"),
        { "div": { "key": "group", "children": [entry("second")] } }
    ] } }));
    let found = index(&tree);
    let paths: Vec<&str> = found.actionables.iter().map(|a| a.path.as_str()).collect();
    assert_eq!(paths, ["/#0/first", "/#0/group/second"]);
    assert_eq!(found.actionables[0].key, "first");
    assert!(!found.actionables[0].item);
}

#[test]
fn a_row_of_an_excerpt_is_an_item_at_its_index_in_the_whole_list() {
    let tree = tree(
        json!({ "div": { "key": "pane", "children": [{ "virtual_list": {
        "key": "rows", "row_height": 20.0, "total": 100, "offset": 40,
        "rows": [entry("a"), { "div": { "children": [{ "text": { "text": "b" } }] } }],
        "placeholder": { "text": { "text": "" } }
    } }] } }),
    );
    let found = index(&tree);
    assert_eq!(found.actionables[0].path, "/pane/rows/a");
    assert!(found.actionables[0].item);
    assert_eq!(
        found.collections,
        [IndexedCollection {
            path: "/pane/rows".into(),
            key_path: "pane/rows".into(),
            total: 100,
            offset: 40,
            sent: 2,
        }]
    );
}

#[test]
fn the_overlay_markdown_images_and_picture_icons_are_found() {
    let tree = tree(json!({ "div": { "children": [
        { "markdown": { "source": "[a](https://example.com)" } },
        { "image": { "source": { "key": "chart" }, "alt": "decorative" } },
        { "icon": { "icon": { "hero_icon": "star" } } },
        { "icon": { "icon": { "asset_icon": "icon.png" } } },
        { "overlay": { "label": "Sure?", "dismiss": "cancel", "child": entry("ok") } }
    ] } }));
    let found = index(&tree);
    assert_eq!(
        found.markdown,
        [("/#0/#0".to_owned(), "[a](https://example.com)")]
    );
    assert_eq!(found.images.len(), 1);
    assert_eq!(found.icons, [&Icon::AssetIcon("icon.png".into())]);
    assert_eq!(
        found.overlay,
        Some(("/#0/#4".to_owned(), Some(&"cancel".to_owned())))
    );
    assert_eq!(found.actionables[0].path, "/#0/#4/ok");
}

#[test]
fn a_placeholder_adds_its_images_only() {
    let tree = tree(json!({ "virtual_list": {
        "key": "rows", "row_height": 20.0, "total": 10, "rows": [],
        "placeholder": { "div": { "children": [
            { "image": { "source": { "key": "blank" }, "alt": "decorative" } },
            { "markdown": { "source": "x" } }
        ] } }
    } }));
    let found = index(&tree);
    assert_eq!(found.images.len(), 1);
    assert!(found.markdown.is_empty());
    assert!(found.actionables.is_empty());
    assert_eq!(found.collections.len(), 1);
}

#[test]
fn a_disabled_actionable_is_indexed_as_disabled() {
    let mut off = entry("off");
    off["actionable"]["disabled"] = json!(true);
    let tree = tree(json!({ "div": { "children": [entry("on"), off] } }));
    let found = index(&tree);
    let disabled: Vec<(&str, bool)> = found
        .actionables
        .iter()
        .map(|actionable| (actionable.key, actionable.disabled))
        .collect();
    assert_eq!(disabled, [("on", false), ("off", true)]);
}

#[test]
fn an_actionable_is_indexed_with_its_query_preview() {
    let mut with = entry("with");
    with["actionable"]["query_preview"] = json!("12*7");
    let tree = tree(json!({ "div": { "children": [entry("without"), with] } }));
    let previews: Vec<(&str, Option<&str>)> = index(&tree)
        .actionables
        .iter()
        .map(|actionable| (actionable.key, actionable.query_preview.map(|p| p.as_str())))
        .collect();
    assert_eq!(previews, [("without", None), ("with", Some("12*7"))]);
}
