// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde_json::{Value, json};

use super::*;

type Tree = Primitive<String>;

fn tree(value: Value) -> Tree {
    serde_json::from_value(value).expect("a test tree decodes")
}

fn entry(key: &str) -> Value {
    json!({ "actionable": { "key": key, "label": key, "child": { "text": { "text": key } } } })
}

fn list(key: &str, rows: Vec<Value>) -> Value {
    json!({ "virtual_list": {
        "key": key, "label": "Rows", "row_height": 20.0, "rows": rows,
        "placeholder": { "text": { "text": "" } }
    } })
}

fn paths<'s, A>(stops: &'s [Stop<'_, A>]) -> Vec<&'s str> {
    stops.iter().map(Stop::path).collect()
}

// =========================================================
// The cases the check and the renderer share
// =========================================================

/// The cases of `stops_cases.json`, which the host's check and the
/// renderer test against the same verdicts.
fn cases() -> Vec<Value> {
    let file: Value =
        serde_json::from_str(include_str!("stops_cases.json")).expect("the stop cases are JSON");
    file["cases"]
        .as_array()
        .expect("the file holds a list of cases")
        .clone()
}

/// The stops a case expects, as the walk yields them: the links of one
/// markdown are one stop of the walk, which leaves counting them to the
/// renderer.
fn walk_stops(expected: &Value) -> Vec<String> {
    let mut stops: Vec<String> = Vec::new();
    for stop in expected.as_array().expect("a list of stops") {
        let stop = stop.as_str().expect("a stop is a path");
        let path = stop.split(" link ").next().expect("a path").to_owned();
        if stops.last() != Some(&path) {
            stops.push(path);
        }
    }
    stops
}

#[test]
fn the_walk_gives_every_shared_case_its_verdict() {
    let mut wrong = Vec::new();
    for case in cases() {
        let name = case["name"].as_str().expect("a named case");
        let tree = tree(case["tree"].clone());
        let walked = Stops::of(&tree, "");
        match case.get("refused") {
            Some(refused) => match walked.refusals.first() {
                Some(first) if first.path == refused["path"] => {}
                first => wrong.push(format!("{name}: refused {first:?}")),
            },
            None => {
                let found = paths(walked.reachable());
                if !walked.refusals.is_empty() || found != walk_stops(&case["stops"]) {
                    wrong.push(format!("{name}: {found:?}, {:?}", walked.refusals));
                }
            }
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}

// =========================================================
// What a stop carries
// =========================================================

#[test]
fn a_group_names_its_members_with_their_keys_and_its_marks() {
    let tree = tree(json!({ "tabgroup": {
        "key": "buttons", "active": true, "initial": "ok",
        "child": { "div": { "children": [entry("cancel"), entry("ok")] } }
    } }));
    let walked = Stops::of(&tree, "view");
    let [Stop::Group(group)] = walked.reachable() else {
        panic!("one group: {walked:?}");
    };
    assert_eq!(group.path, "view/buttons");
    assert!(group.tabgroup && group.active);
    assert_eq!(group.initial, Some("ok"));
    let members: Vec<_> = group
        .members
        .iter()
        .map(|member| (member.path.as_str(), member.key))
        .collect();
    assert_eq!(
        members,
        [
            ("view/buttons/#0/cancel", "cancel"),
            ("view/buttons/#0/ok", "ok")
        ]
    );
}

#[test]
fn a_lone_actionable_is_a_group_of_one_that_is_no_tabgroup() {
    let tree = tree(entry("settings"));
    let walked = Stops::of(&tree, "");
    let [Stop::Group(group)] = walked.reachable() else {
        panic!("one group: {walked:?}");
    };
    assert!(!group.tabgroup && !group.active);
    assert_eq!(group.members.len(), 1);
    assert_eq!(group.members[0].key, "settings");
}

#[test]
fn a_collection_carries_its_excerpt_and_its_marks() {
    let tree = tree(json!({ "virtual_list": {
        "key": "rows", "label": "Rows", "row_height": 20.0, "total": 40, "offset": 10,
        "rows": [entry("a"), entry("b")], "placeholder": { "text": { "text": "" } },
        "active": true
    } }));
    let walked = Stops::of(&tree, "");
    let [Stop::Collection(collection)] = walked.reachable() else {
        panic!("one collection: {walked:?}");
    };
    assert!(collection.active && !collection.grid && !collection.reading);
    assert_eq!((collection.total, collection.offset), (Some(40), 10));
    assert_eq!(collection.items.len(), 2);
}

#[test]
fn the_stops_behind_an_overlay_stay_apart_from_its_own() {
    let tree = tree(json!({ "div": { "key": "root", "children": [
        entry("behind"),
        { "overlay": { "label": "Dialog", "child": entry("ok") } }
    ] } }));
    let walked = Stops::of(&tree, "");
    assert_eq!(paths(&walked.stops), ["/root/behind"]);
    assert_eq!(paths(walked.reachable()), ["/root/#1/ok"]);
}

// =========================================================
// What the search field scrolls
// =========================================================

#[test]
fn the_field_scrolls_the_marked_div_else_the_first_list_to_read() {
    let marked = json!({ "div": { "key": "detail", "overflow": { "y": "auto" }, "scroll_from_field": true } });
    let mut code = list("code", vec![json!({ "text": { "text": "fn main() {}" } })]);
    code["virtual_list"]["reading"] = json!(true);
    let both = tree(json!({ "div": { "key": "root", "children": [code.clone(), marked] } }));
    assert_eq!(
        Stops::of(&both, "").scroll_from_field.as_deref(),
        Some("/root/detail")
    );
    let only_code =
        tree(json!({ "div": { "key": "root", "children": [list("rows", vec![]), code] } }));
    assert_eq!(
        Stops::of(&only_code, "").scroll_from_field.as_deref(),
        Some("/root/code")
    );
    assert_eq!(Stops::of(&tree(entry("a")), "").scroll_from_field, None);
}

// =========================================================
// Refusals
// =========================================================

fn first_refusal(value: Value) -> Misplaced {
    let tree = tree(value);
    Stops::of(&tree, "")
        .refusals
        .into_iter()
        .next()
        .expect("the walk refuses the tree")
}

#[test]
fn a_tabgroup_without_members_and_an_initial_that_names_none_are_refused() {
    let empty =
        first_refusal(json!({ "tabgroup": { "key": "g", "child": { "text": { "text": "a" } } } }));
    assert_eq!(empty.placement, Placement::EmptyTabgroup);
    assert!(empty.placement.to_string().contains("holds no actionable"));
    let unknown = first_refusal(json!({ "tabgroup": {
        "key": "g", "initial": "delete", "child": entry("cancel")
    } }));
    assert_eq!(unknown.path, "/g");
    assert_eq!(
        unknown.placement,
        Placement::UnknownInitial("delete".into())
    );
}

#[test]
fn nested_tabgroups_and_nested_actionables_are_refused() {
    let tabgroups = first_refusal(json!({ "tabgroup": { "key": "outer", "child": { "div": {
        "children": [{ "tabgroup": { "key": "inner", "child": entry("a") } }, entry("b")]
    } } } }));
    assert_eq!(tabgroups.path, "/outer/#0/inner");
    assert_eq!(tabgroups.placement, Placement::InTabgroup(Kind::Tabgroup));
    let actionables = first_refusal(json!({ "actionable": {
        "key": "outer", "label": "Outer", "child": entry("inner")
    } }));
    assert_eq!(actionables.path, "/outer/inner");
    assert!(
        actionables
            .placement
            .to_string()
            .contains("an actionable inside an actionable"),
        "{actionables:?}"
    );
}

#[test]
fn an_actionable_in_a_row_is_the_row_and_no_refusal() {
    let tree = tree(list("rows", vec![entry("a")]));
    assert_eq!(Stops::of(&tree, "").refusals, []);
}

#[test]
fn a_second_overlay_and_a_second_marked_div_are_refused() {
    let overlay = json!({ "overlay": { "label": "One", "child": { "text": { "text": "a" } } } });
    let overlays =
        first_refusal(json!({ "div": { "key": "root", "children": [overlay.clone(), overlay] } }));
    assert_eq!(overlays.path, "/root/#1");
    assert_eq!(overlays.placement, Placement::SecondOverlay);
    let marked = |key: &str| json!({ "div": { "key": key, "overflow": { "y": "auto" }, "scroll_from_field": true } });
    let divs = first_refusal(
        json!({ "div": { "key": "root", "children": [marked("first"), marked("second")] } }),
    );
    assert_eq!(divs.path, "/root/second");
    assert_eq!(divs.placement, Placement::SecondScrollFromField);
}

#[test]
fn a_placement_in_a_leaf_names_the_kind_and_the_leaf() {
    let in_row = first_refusal(list(
        "rows",
        vec![json!({ "tabgroup": { "key": "g", "child": entry("a") } })],
    ));
    assert_eq!(
        in_row.placement,
        Placement::InLeaf {
            kind: Kind::Tabgroup,
            leaf: Leaf::Item
        }
    );
    let reason = in_row.placement.to_string();
    assert!(
        reason.contains("a tabgroup") && reason.contains("row"),
        "{reason}"
    );
}

#[test]
fn the_placeholder_is_a_leaf_as_the_rows_are() {
    let mut rows = list("rows", vec![]);
    rows["virtual_list"]["placeholder"] =
        json!({ "div": { "key": "pane", "overflow": { "y": "auto" } } });
    let refusal = first_refusal(rows);
    assert_eq!(refusal.path, "/rows/pane");
    assert_eq!(
        refusal.placement,
        Placement::InLeaf {
            kind: Kind::ScrollingDiv,
            leaf: Leaf::Item
        }
    );
}
