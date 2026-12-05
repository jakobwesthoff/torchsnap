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
        "key": key, "label": "Rows", "row_height": 20.0, "total": rows.len(), "rows": rows,
        "placeholder": { "text": { "text": "" } }
    } })
}

fn paths(stops: &[Stop]) -> Vec<&str> {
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
    assert_eq!(group.key_path, "buttons", "the root segment is no key");
    assert!(group.tabgroup && group.active);
    assert_eq!(group.initial.as_deref(), Some("ok"));
    let members: Vec<_> = group
        .members
        .iter()
        .map(|member| (member.path.as_str(), member.key.as_str()))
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
    assert_eq!(group.key_path, "settings");
}

#[test]
fn a_stop_in_unkeyed_nodes_keeps_the_key_path_without_their_positions() {
    let tree = tree(json!({ "div": { "key": "root", "children": [
        { "div": { "children": [
            entry("go"),
            { "div": { "key": "pane", "overflow": { "y": "auto" } } }
        ] } }
    ] } }));
    let walked = Stops::of(&tree, "view");
    let key_paths: Vec<_> = walked.stops.iter().map(Stop::key_path).collect();
    assert_eq!(
        (paths(&walked.stops), key_paths),
        (
            vec!["view/root/#0/go", "view/root/#0/pane"],
            vec![Some("root/go"), Some("root/pane")]
        )
    );
    let [_, Stop::Scroller { key_path, .. }] = walked.stops.as_slice() else {
        panic!("a scroller follows the button: {walked:?}");
    };
    assert_eq!(key_path, "root/pane");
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
    assert_eq!(collection.key_path, "rows");
    assert_eq!((collection.total, collection.offset), (40, 10));
    assert_eq!(
        collection.row_keys,
        [Some("a".to_owned()), Some("b".to_owned())]
    );
}

#[test]
fn a_collection_holding_all_its_rows_has_them_as_its_total() {
    let tree = tree(list("rows", vec![entry("a"), entry("b"), entry("c")]));
    let walked = Stops::of(&tree, "");
    let [Stop::Collection(collection)] = walked.reachable() else {
        panic!("one collection: {walked:?}");
    };
    assert_eq!((collection.total, collection.offset), (3, 0));
}

#[test]
fn a_collection_finds_a_row_by_its_key_and_a_key_by_its_row() {
    let tree = tree(json!({ "virtual_list": {
        "key": "rows", "label": "Rows", "row_height": 20.0, "total": 40, "offset": 10,
        "rows": [entry("a"), { "text": { "text": "unkeyed" } }, entry("c")],
        "placeholder": { "text": { "text": "" } }
    } }));
    let walked = Stops::of(&tree, "");
    let [Stop::Collection(collection)] = walked.reachable() else {
        panic!("one collection: {walked:?}");
    };
    assert_eq!(collection.index_of("c"), Some(12));
    assert_eq!(collection.index_of("gone"), None);
    assert_eq!(collection.key_at(10), Some("a"));
    assert_eq!(collection.key_at(11), None, "an unkeyed row has no key");
    assert_eq!(collection.key_at(9), None, "before the excerpt");
    assert_eq!(collection.key_at(13), None, "past the excerpt");
}

#[test]
fn a_walk_gives_each_markdown_the_links_the_caller_counts() {
    let tree = tree(json!({ "div": { "key": "root", "children": [
        { "markdown": { "source": "one" } },
        { "markdown": { "source": "two" } }
    ] } }));
    let counted = Stops::counting_links(&tree, "view", &|path, source| {
        assert!(path.starts_with("view/root/#"));
        if source.as_str() == "one" { 3 } else { 0 }
    });
    let links: Vec<_> = counted
        .stops
        .iter()
        .map(|stop| match stop {
            Stop::Markdown { path, links } => (path.as_str(), *links),
            other => panic!("only markdown: {other:?}"),
        })
        .collect();
    assert_eq!(links, [("view/root/#0", 3), ("view/root/#1", 0)]);
    let uncounted = Stops::of(&tree, "view");
    assert!(matches!(
        uncounted.stops[0],
        Stop::Markdown { links: 0, .. }
    ));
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
    assert_eq!(
        paths(walked.behind_overlay()),
        ["/root/behind"],
        "the stops behind stay known, so their selections can stay (O13)"
    );
    let without = self::tree(json!({ "div": { "key": "root", "children": [entry("behind")] } }));
    assert!(Stops::of(&without, "").behind_overlay().is_empty());
}

// =========================================================
// Disabled actionables (F21)
// =========================================================

fn disabled(key: &str) -> Value {
    let mut entry = entry(key);
    entry["actionable"]["disabled"] = json!(true);
    entry
}

#[test]
fn a_disabled_actionable_is_no_member_and_no_stop() {
    let tree = tree(json!({ "div": { "key": "r", "children": [
        { "tabgroup": { "key": "g", "child": { "div": { "children": [entry("a"), disabled("b")] } } } },
        { "tabgroup": { "key": "off", "child": { "div": { "children": [disabled("c"), disabled("d")] } } } },
        disabled("lone"),
        entry("on")
    ] } }));
    let walked = Stops::of(&tree, "");
    assert_eq!(walked.refusals, []);
    assert_eq!(paths(walked.reachable()), ["/r/g", "/r/on"]);
    let Stop::Group(group) = &walked.reachable()[0] else {
        panic!("the tabgroup is a group: {walked:?}");
    };
    let members: Vec<&str> = group
        .members
        .iter()
        .map(|member| member.key.as_str())
        .collect();
    assert_eq!(members, ["a"], "the arrows pass the disabled one");
}

/// The check counts disabled actionables, so a tree stays valid when its
/// last button turns disabled.
#[test]
fn a_tabgroup_of_disabled_actionables_is_still_a_valid_tabgroup() {
    let only_disabled = tree(json!({ "tabgroup": {
        "key": "g", "initial": "save",
        "child": { "div": { "children": [disabled("save"), disabled("cancel")] } }
    } }));
    let walked = Stops::of(&only_disabled, "");
    assert_eq!(walked.refusals, []);
    assert!(walked.reachable().is_empty(), "no stop: {walked:?}");
}

#[test]
fn the_renderer_gives_a_tabgroup_a_focus_handle_only_while_it_has_an_enabled_member() {
    let group = |children: Vec<Value>| {
        let Primitive::Tabgroup(props) = tree(json!({ "tabgroup": {
            "key": "g", "child": { "div": { "children": children } }
        } })) else {
            unreachable!("built as a tabgroup");
        };
        props
    };
    assert!(tabgroup_is_stop(&group(vec![disabled("a"), entry("b")])));
    assert!(!tabgroup_is_stop(&group(vec![
        disabled("a"),
        disabled("b")
    ])));
}

// =========================================================
// What the search field scrolls
// =========================================================

#[test]
fn the_field_scrolls_the_marked_div_else_the_first_list_to_read() {
    let marked = json!({ "div": { "key": "detail", "overflow": { "y": "auto" }, "scrolled_by_search_field": true } });
    let mut code = list("code", vec![json!({ "text": { "text": "fn main() {}" } })]);
    code["virtual_list"]["reading"] = json!(true);
    let both = tree(json!({ "div": { "key": "root", "children": [code.clone(), marked] } }));
    assert_eq!(
        Stops::of(&both, "").scrolled_by_search_field.as_deref(),
        Some("/root/detail")
    );
    let only_code =
        tree(json!({ "div": { "key": "root", "children": [list("rows", vec![]), code] } }));
    assert_eq!(
        Stops::of(&only_code, "")
            .scrolled_by_search_field
            .as_deref(),
        Some("/root/code")
    );
    assert_eq!(
        Stops::of(&tree(entry("a")), "").scrolled_by_search_field,
        None
    );
}

/// Behind the scrim the field scrolls nothing, so Ctrl+D and Ctrl+U and
/// the footer's Scroll go by what the overlay holds (S5).
#[test]
fn while_an_overlay_shows_the_field_scrolls_only_what_is_inside_it() {
    let marked = |key: &str| json!({ "div": { "key": key, "overflow": { "y": "auto" }, "scrolled_by_search_field": true } });
    let overlay = |child: Value| json!({ "overlay": { "label": "Dialog", "child": child } });
    let mut code = list("code", vec![json!({ "text": { "text": "fn main() {}" } })]);
    code["virtual_list"]["reading"] = json!(true);

    let nothing_inside = tree(json!({ "div": { "key": "root", "children": [
        marked("detail"), overlay(json!({ "text": { "text": "Sure?" } }))
    ] } }));
    assert_eq!(
        Stops::of(&nothing_inside, "").scrolled_by_search_field,
        None
    );

    let code_inside = tree(json!({ "div": { "key": "root", "children": [
        marked("detail"), overlay(code.clone())
    ] } }));
    assert_eq!(
        Stops::of(&code_inside, "")
            .scrolled_by_search_field
            .as_deref(),
        Some("/root/#1/code")
    );

    let marked_inside = tree(json!({ "div": { "key": "root", "children": [
        code, overlay(marked("inner"))
    ] } }));
    assert_eq!(
        Stops::of(&marked_inside, "")
            .scrolled_by_search_field
            .as_deref(),
        Some("/root/#1/inner")
    );

    // A layer of its own: the overlay's marked div stands beside the
    // base layer's, and while the overlay shows, it is the one scrolled.
    let both_layers = tree(json!({ "div": { "key": "root", "children": [
        marked("detail"), overlay(marked("inner"))
    ] } }));
    let stops = Stops::of(&both_layers, "");
    assert!(stops.refusals.is_empty(), "{:?}", stops.refusals);
    assert_eq!(
        stops.scrolled_by_search_field.as_deref(),
        Some("/root/#1/inner")
    );

    // Two marked divs inside the overlay are one layer's two.
    let two_inside = first_refusal(json!({ "div": { "key": "root", "children": [
        overlay(json!({ "div": { "key": "dialog", "children": [marked("one"), marked("two")] } }))
    ] } }));
    assert_eq!(
        (two_inside.path.as_str(), two_inside.placement),
        (
            "/root/#0/dialog/two",
            Placement::SecondScrolledBySearchField
        )
    );
}

#[test]
fn several_scrolling_divs_are_fine_while_only_one_is_marked() {
    let scrolling = |key: &str| json!({ "div": { "key": key, "overflow": { "y": "auto" } } });
    let marked = json!({ "div": { "key": "second", "overflow": { "y": "auto" }, "scrolled_by_search_field": true } });
    let unmarked = tree(
        json!({ "div": { "key": "root", "children": [scrolling("first"), scrolling("second")] } }),
    );
    let stops = Stops::of(&unmarked, "");
    assert!(stops.refusals.is_empty(), "{:?}", stops.refusals);
    assert_eq!(
        stops.scrolled_by_search_field, None,
        "an unmarked area is not scrolled from the field"
    );

    let one_marked =
        tree(json!({ "div": { "key": "root", "children": [scrolling("first"), marked] } }));
    assert_eq!(
        Stops::of(&one_marked, "")
            .scrolled_by_search_field
            .as_deref(),
        Some("/root/second")
    );
}

#[test]
fn the_refusal_of_a_second_marked_div_names_the_rule() {
    let text = Placement::SecondScrolledBySearchField.to_string();
    assert!(
        text.contains("scrolled_by_search_field") && text.contains("per layer"),
        "{text}"
    );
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

/// One action per row (F11): the row's further actions are its slots.
#[test]
fn an_actionable_below_a_row_s_root_is_refused_and_told_to_use_slots() {
    let below = first_refusal(list(
        "rows",
        vec![json!({ "div": { "key": "line", "children": [entry("open"), entry("copy")] } })],
    ));
    assert_eq!(below.path, "/rows/line/open");
    assert_eq!(
        below.placement,
        Placement::InLeaf {
            kind: Kind::Actionable,
            leaf: Leaf::Item
        }
    );
    let reason = below.placement.to_string();
    assert!(
        reason.contains("root") && reason.contains("slots"),
        "{reason}"
    );
}

#[test]
fn a_second_overlay_and_a_second_marked_div_in_a_layer_are_refused() {
    let overlay = json!({ "overlay": { "label": "One", "child": { "text": { "text": "a" } } } });
    let overlays =
        first_refusal(json!({ "div": { "key": "root", "children": [overlay.clone(), overlay] } }));
    assert_eq!(overlays.path, "/root/#1");
    assert_eq!(overlays.placement, Placement::SecondOverlay);
    let marked = |key: &str| json!({ "div": { "key": key, "overflow": { "y": "auto" }, "scrolled_by_search_field": true } });
    let divs = first_refusal(
        json!({ "div": { "key": "root", "children": [marked("first"), marked("second")] } }),
    );
    assert_eq!(divs.path, "/root/second");
    assert_eq!(divs.placement, Placement::SecondScrolledBySearchField);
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

// =========================================================
// A div's pressed look
// =========================================================

/// A `div` keyed `key` whose look has a `pressed` fill, and a `hover`
/// fill when `hover` is set.
fn pressed_div(key: &str, hover: bool) -> Value {
    let mut look = json!({ "pressed": { "fill": "active" } });
    if hover {
        look["hover"] = json!({ "fill": "hover" });
    }
    json!({ "div": { "key": key, "look": look } })
}

fn actionable_around(key: &str, child: Value, disabled: bool) -> Value {
    json!({ "actionable": { "key": key, "label": key, "disabled": disabled, "child": child } })
}

#[test]
fn a_pressed_look_outside_every_actionable_is_refused() {
    let alone =
        first_refusal(json!({ "div": { "key": "root", "children": [pressed_div("face", true)] } }));
    assert_eq!(alone.path, "/root/face");
    assert_eq!(alone.placement, Placement::PressedOutsideActionable);
    let reason = alone.placement.to_string();
    assert!(
        reason.contains("pressed") && reason.contains("actionable"),
        "{reason}"
    );

    // A tabgroup's own element and a row without an actionable at its
    // root are pressed nowhere either.
    let in_group = first_refusal(json!({ "tabgroup": {
        "key": "g",
        "child": { "div": { "key": "bar", "look": { "pressed": { "fill": "active" } }, "children": [entry("a")] } }
    } }));
    assert_eq!(in_group.path, "/g/bar");
    assert_eq!(in_group.placement, Placement::PressedOutsideActionable);
    let in_row = first_refusal(list("rows", vec![pressed_div("line", false)]));
    assert_eq!(in_row.path, "/rows/line");
    assert_eq!(in_row.placement, Placement::PressedOutsideActionable);
    let mut placeholder = list("rows", vec![]);
    placeholder["virtual_list"]["placeholder"] = pressed_div("wait", false);
    assert_eq!(
        first_refusal(placeholder).placement,
        Placement::PressedOutsideActionable
    );
}

#[test]
fn a_pressed_look_inside_an_actionable_is_no_refusal_disabled_or_not() {
    let deep = json!({ "div": { "children": [pressed_div("face", false)] } });
    let trees = [
        actionable_around("button", pressed_div("face", false), false),
        actionable_around("button", pressed_div("face", true), true),
        actionable_around("button", deep, false),
        // The actionable at a row's root is the row.
        list(
            "rows",
            vec![actionable_around("row", pressed_div("face", true), false)],
        ),
        tabgroup(
            "g",
            vec![actionable_around("a", pressed_div("face", false), false)],
        ),
    ];
    for value in trees {
        let tree = tree(value.clone());
        assert_eq!(Stops::of(&tree, "").refusals, [], "{value}");
    }
}

#[test]
fn a_hover_look_stands_anywhere() {
    let hover = json!({ "div": { "key": "face", "look": { "hover": { "fill": "hover" } } } });
    let mut placeholder = list("rows", vec![hover.clone()]);
    placeholder["virtual_list"]["placeholder"] = hover.clone();
    for value in [hover, placeholder] {
        let tree = tree(value.clone());
        assert_eq!(Stops::of(&tree, "").refusals, [], "{value}");
    }
}

// =========================================================
// One key path for each stop with state (F6)
// =========================================================

fn tabgroup(key: &str, children: Vec<Value>) -> Value {
    json!({ "tabgroup": { "key": key, "child": { "div": { "children": children } } } })
}

fn scroller(key: Option<&str>) -> Value {
    let mut div = json!({ "div": { "overflow": { "y": "auto" } } });
    if let Some(key) = key {
        div["div"]["key"] = json!(key);
    }
    div
}

fn unkeyed(children: Vec<Value>) -> Value {
    json!({ "div": { "children": children } })
}

/// The kit's dialog keyed `ask`, whose buttons are the tabgroup at the
/// key path `ask/buttons`.
fn ask_dialog() -> Value {
    let dialog: Tree = crate::components::dialog(crate::components::Dialog {
        key: "ask".into(),
        tone: crate::tokens::Scale::Danger,
        icon: None,
        title: text::Line::new("Delete this clip?").expect("a fit title"),
        message: None,
        confirm: crate::components::DialogAction {
            label: text::Line::new("Delete").expect("a fit label"),
            message: "delete".to_owned(),
        },
        cancel: None,
    });
    serde_json::to_value(&dialog).expect("the dialog writes")
}

/// A selection, a scroll offset and a focus handle live under a stop's key
/// path, so the kit dialog's buttons and a view's group under the same key
/// path would share them: the dialog would open on the view's selection.
#[test]
fn a_view_group_at_the_key_path_of_the_dialog_s_buttons_is_refused() {
    let view_group = unkeyed(vec![json!({ "div": { "key": "ask", "children": [
        tabgroup("buttons", vec![entry("yes"), entry("no")])
    ] } })]);
    let refusal = first_refusal(unkeyed(vec![view_group, ask_dialog()]));
    assert_eq!(refusal.path, "/#0/#1/ask/buttons");
    assert_eq!(
        refusal.placement,
        Placement::SharedKeyPath("ask/buttons".into())
    );
    assert!(
        refusal
            .placement
            .to_string()
            .contains("key path \"ask/buttons\""),
        "{refusal:?}"
    );
    let apart = tree(unkeyed(vec![
        unkeyed(vec![tabgroup("buttons", vec![entry("yes")])]),
        ask_dialog(),
    ]));
    assert_eq!(Stops::of(&apart, "").refusals, []);
}

#[test]
fn tabgroups_scrolling_divs_lists_and_grids_share_one_set_of_key_paths() {
    let grid = json!({ "virtual_grid": {
        "key": "rows", "label": "Cells", "min_cell_width": 40.0, "aspect": 1.0, "total": 0, "cells": [],
        "placeholder": { "text": { "text": "" } }
    } });
    let pairs = [
        (
            "two tabgroups",
            tabgroup("g", vec![entry("a")]),
            tabgroup("g", vec![entry("b")]),
        ),
        (
            "two scrolling divs",
            scroller(Some("pane")),
            scroller(Some("pane")),
        ),
        ("two unkeyed scrolling divs", scroller(None), scroller(None)),
        ("two lists", list("rows", vec![]), list("rows", vec![])),
        ("a list and a grid", list("rows", vec![]), grid),
        (
            "a tabgroup and a list",
            tabgroup("rows", vec![entry("a")]),
            list("rows", vec![]),
        ),
        (
            "a scrolling div and a tabgroup",
            scroller(Some("g")),
            tabgroup("g", vec![entry("a")]),
        ),
    ];
    for (name, first, second) in pairs {
        let refusal = first_refusal(unkeyed(vec![unkeyed(vec![first]), unkeyed(vec![second])]));
        assert!(
            matches!(refusal.placement, Placement::SharedKeyPath(_))
                && refusal.path.starts_with("/#0/#1/"),
            "{name}: {refusal:?}"
        );
    }
}

/// A tabgroup whose actionables are all disabled is no stop, but it keeps
/// its key path, so the tree stays valid when they turn enabled.
#[test]
fn a_tabgroup_of_disabled_actionables_still_holds_its_key_path() {
    let refusal = first_refusal(unkeyed(vec![
        unkeyed(vec![tabgroup("g", vec![disabled("a")])]),
        unkeyed(vec![tabgroup("g", vec![entry("b")])]),
    ]));
    assert_eq!(refusal.placement, Placement::SharedKeyPath("g".into()));
}

/// A lone actionable's focus goes by its path, so two cards may each hold
/// a button keyed `open`; the members of two groups may share keys too.
#[test]
fn lone_actionables_and_group_members_may_share_a_key_path() {
    let card = |key: &str| {
        json!({ "div": { "key": key, "children": [
        unkeyed(vec![entry("open")])
    ] } })
    };
    let tree = tree(unkeyed(vec![
        unkeyed(vec![entry("open")]),
        unkeyed(vec![entry("open")]),
        card("one"),
        card("two"),
        tabgroup("left", vec![entry("ok")]),
        tabgroup("right", vec![entry("ok")]),
    ]));
    let walked = Stops::of(&tree, "");
    assert_eq!(walked.refusals, []);
    assert_eq!(walked.reachable().len(), 6);
}

/// The renderer's root segment is no key: the key paths are the host's.
#[test]
fn key_paths_go_below_the_renderer_s_root() {
    let tree = tree(unkeyed(vec![
        scroller(Some("pane")),
        scroller(Some("other")),
    ]));
    assert_eq!(Stops::of(&tree, "view").refusals, []);
    let tree = self::tree(unkeyed(vec![
        unkeyed(vec![scroller(Some("pane"))]),
        scroller(Some("pane")),
    ]));
    let refusal = Stops::of(&tree, "view")
        .refusals
        .into_iter()
        .next()
        .expect("the walk refuses the tree");
    assert_eq!(refusal.placement, Placement::SharedKeyPath("pane".into()));
}
