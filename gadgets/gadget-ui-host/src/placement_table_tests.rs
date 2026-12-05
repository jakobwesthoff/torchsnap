// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `vocabulary.json` says where each kind may stand: `placement.rs` is the
//! table, and the validator holds the same rules as literals in its arms.
//! This test puts each kind of the table into each entry point, in the
//! place the kind needs (a detail below a split, a scroll with its key) and
//! compares what the validator does with what the table says. A table that
//! drifts from the validator would let the release check compare two wrong
//! tables, so a kind placed in a place the table does not list fails here,
//! and so does a place the table lists and the validator refuses.
//!
//! The test reads the entry points, the number of a kind per tree, whether
//! a kind needs a key and how many children it takes.

use crate::model::{
    Caps, DiagnosticKind, validate_content, validate_inline, validate_stats, validate_view,
};
use crate::placement::PLACEMENT;
use crate::test_support::json;

/// The smallest valid node of each kind, with the key its kind needs.
fn node(kind: &str) -> String {
    let text = r#"{"kind":{"ts.text":{"text":"x"}}}"#;
    match kind {
        "ts.stack" => r#"{"kind":{"ts.stack":{}}}"#.to_owned(),
        "ts.group" => format!(r#"{{"kind":{{"ts.group":{{"title":"G","children":[{text}]}}}}}}"#),
        "ts.divider" | "ts.spacer" => format!(r#"{{"kind":{{"{kind}":{{}}}}}}"#),
        "ts.text" => text.to_owned(),
        "ts.icon" => r#"{"kind":{"ts.icon":{"icon":{"emoji":"x"}}}}"#.to_owned(),
        "ts.badge" => r#"{"kind":{"ts.badge":{"label":"x"}}}"#.to_owned(),
        "ts.facts" => r#"{"kind":{"ts.facts":{"facts":[]}}}"#.to_owned(),
        "ts.progress" => r#"{"kind":{"ts.progress":{"label":"x"}}}"#.to_owned(),
        "ts.time" => r#"{"kind":{"ts.time":{"unix-seconds":0}}}"#.to_owned(),
        "ts.inline" => format!(
            r#"{{"key":"i","kind":{{"ts.inline":{{"key":"i","title":"T","content":{text}}}}}}}"#
        ),
        "ts.collection" => {
            r#"{"kind":{"ts.collection":{"label":"L","layout":{"rows":{}}}}}"#.to_owned()
        }
        "ts.empty" => r#"{"kind":{"ts.empty":{"title":"E"}}}"#.to_owned(),
        "ts.status" => r#"{"kind":{"ts.status":{"text":"x"}}}"#.to_owned(),
        "ts.split" => format!(r#"{{"kind":{{"ts.split":{{"first":{text},"second":{text}}}}}}}"#),
        "ts.detail" => format!(r#"{{"kind":{{"ts.detail":{{"for":"a","content":{text}}}}}}}"#),
        "ts.scroll" => format!(r#"{{"key":"s","kind":{{"ts.scroll":{{"child":{text}}}}}}}"#),
        "ts.code" => r#"{"kind":{"ts.code":{"text":"x"}}}"#.to_owned(),
        "ts.markdown" => r#"{"kind":{"ts.markdown":{"source":"x"}}}"#.to_owned(),
        "ts.image" => {
            r#"{"kind":{"ts.image":{"source":{"asset":"a.png"},"alt":"decorative"}}}"#.to_owned()
        }
        other => panic!("no node for {other}"),
    }
}

/// `nodes` below one stack.
fn stack_of(nodes: &[String]) -> String {
    format!(
        r#"{{"kind":{{"ts.stack":{{"children":[{}]}}}}}}"#,
        nodes.join(",")
    )
}

/// Whether the entry point takes the tree as it is, with no node dropped
/// or refused for where it stands.
fn view_accepts(tree: &str) -> bool {
    validate_view(&json(tree), &Caps::HOST).is_ok_and(|checked| !misplaced(&checked.diagnostics))
}

fn misplaced(diagnostics: &[crate::model::Diagnostic]) -> bool {
    diagnostics
        .iter()
        .any(|diagnostic| diagnostic.kind == DiagnosticKind::MisplacedKind)
}

/// Whether the entry point `context` takes `kind` standing where it
/// belongs there.
fn accepts(kind: &str, context: &str, copies: usize) -> bool {
    let one = node(kind);
    let many = vec![one.clone(); copies];
    // An inline view is the node `ts.inline` at its entry point, and the
    // content of one holds none.
    if kind == "ts.inline" && context == "inline" {
        let tree = format!(
            r#"{{"inline":{{"key":"k","title":"T","content":{}}}}}"#,
            node("ts.text")
        );
        return copies == 1 && validate_inline(&json(tree), &Caps::HOST).is_ok();
    }
    match context {
        "content" => validate_content(&json(stack_of(&many)), &Caps::HOST)
            .is_ok_and(|checked| !misplaced(&checked.diagnostics)),
        "stats" => validate_stats(&json(one), &Caps::HOST).is_ok(),
        "inline" => {
            let tree = format!(
                r#"{{"inline":{{"key":"k","title":"T","content":{}}}}}"#,
                stack_of(&many)
            );
            validate_inline(&json(tree), &Caps::HOST)
                .is_ok_and(|checked| !misplaced(&checked.diagnostics))
        }
        "view" => match kind {
            // A split has one second pane, so a second detail has no place.
            "ts.detail" => copies == 1 && view_accepts(&node_in_split(&one)),
            _ => view_accepts(&stack_of(&many)),
        },
        other => panic!("no entry point {other}"),
    }
}

/// A split of the list and `detail`, the detail of the row `a`.
fn node_in_split(detail: &str) -> String {
    let list = node("ts.collection");
    format!(r#"{{"kind":{{"ts.split":{{"first":{list},"second":{detail}}}}}}}"#)
}

#[test]
fn every_kind_stands_exactly_in_the_entry_points_the_table_lists() {
    let mut drift = Vec::new();
    for place in PLACEMENT {
        // Rows are no nodes: the results root and its items are checked
        // by the rows' own tests.
        if matches!(place.kind, "ts.results" | "ts.item") {
            continue;
        }
        for context in ["content", "view", "inline", "stats"] {
            let listed = place.contexts.contains(&context);
            let accepted = accepts(place.kind, context, 1);
            if listed != accepted {
                drift.push(format!(
                    "{} in {context}: the table says {listed}, the validator {accepted}",
                    place.kind
                ));
            }
        }
    }
    assert!(drift.is_empty(), "{drift:#?}");
}

#[test]
fn a_kind_with_a_limit_per_tree_stands_up_to_it_and_no_more() {
    let mut drift = Vec::new();
    for place in PLACEMENT {
        let (Some(limit), Some(context)) = (place.max_per_tree, place.contexts.first()) else {
            continue;
        };
        if matches!(place.kind, "ts.results" | "ts.item") || *context == "stats" {
            continue;
        }
        let limit = limit as usize;
        if !accepts(place.kind, context, limit) {
            drift.push(format!("{} refused at its limit of {limit}", place.kind));
        }
        if accepts(place.kind, context, limit + 1) {
            drift.push(format!("{} accepted past its limit of {limit}", place.kind));
        }
    }
    assert!(drift.is_empty(), "{drift:#?}");
}

/// The entry point a kind is first listed for, which the checks below
/// stand it in.
fn first_context(kind: &str) -> &'static str {
    PLACEMENT
        .iter()
        .find(|place| place.kind == kind)
        .and_then(|place| place.contexts.first().copied())
        .expect("a placed kind stands somewhere")
}

/// `tree` with the key of its outermost node left out.
fn without_the_key(tree: &str) -> String {
    let key = tree
        .find(r#""key":"#)
        .filter(|at| *at < tree.find(r#""kind":"#).unwrap_or(0));
    let Some(at) = key else {
        return tree.to_owned();
    };
    let end = tree[at..].find(',').expect("a key is followed by the kind") + at + 1;
    format!("{}{}", &tree[..at], &tree[end..])
}

/// Whether the entry point of `kind` takes it as `tree`.
fn accepts_tree(kind: &str, tree: &str) -> bool {
    match first_context(kind) {
        "view" if kind == "ts.detail" => view_accepts(tree),
        "view" => view_accepts(&stack_of(&[tree.to_owned()])),
        "content" => validate_content(&json(stack_of(&[tree.to_owned()])), &Caps::HOST)
            .is_ok_and(|checked| !misplaced(&checked.diagnostics)),
        other => panic!("no check for {other}"),
    }
}

#[test]
fn a_kind_the_table_says_needs_a_key_is_refused_without_one() {
    let mut drift = Vec::new();
    for place in PLACEMENT {
        if matches!(place.kind, "ts.results" | "ts.item" | "ts.inline") {
            // Rows and inline views are checked by their own tests: the key
            // of an inline view is a field of its type.
            continue;
        }
        let keyed = node(place.kind);
        let bare = without_the_key(&keyed);
        let needs = bare != keyed && !accepts_tree(place.kind, &bare);
        let has_key = keyed.starts_with(r#"{"key":"#);
        if has_key && place.needs_key != needs {
            drift.push(format!(
                "{}: the table says needs-key {}, the validator {needs}",
                place.kind, place.needs_key
            ));
        }
        if !has_key && place.needs_key {
            drift.push(format!(
                "{}: the table needs a key, the test node has none",
                place.kind
            ));
        }
    }
    assert!(drift.is_empty(), "{drift:#?}");
}

#[test]
fn the_children_the_table_lists_are_the_child_slots_of_the_kind() {
    // How many child nodes the type of each kind holds: fields that are a
    // node, as `(required, optional)`. A stack and a group hold any number.
    let slots = |kind: &str| -> (u32, u32) {
        match kind {
            "ts.inline" | "ts.scroll" => (1, 0),
            "ts.split" => (2, 0),
            "ts.detail" => (0, 1),
            _ => (0, 0),
        }
    };
    let mut drift = Vec::new();
    for place in PLACEMENT {
        if matches!(place.kind, "ts.results" | "ts.item" | "ts.collection") {
            continue;
        }
        let (required, optional) = slots(place.kind);
        let (min, max) = match place.kind {
            "ts.stack" | "ts.group" => (place.min_children, None),
            _ => (required, Some(required + optional)),
        };
        if place.min_children != min || place.max_children != max {
            drift.push(format!(
                "{}: the table says {}..{:?}, the type holds {min}..{max:?}",
                place.kind, place.min_children, place.max_children
            ));
        }
    }
    assert!(drift.is_empty(), "{drift:#?}");
}

#[test]
fn a_container_with_a_minimum_of_children_does_not_stand_empty() {
    for kind in ["ts.stack", "ts.group"] {
        let place = PLACEMENT
            .iter()
            .find(|place| place.kind == kind)
            .expect("placed");
        let empty = match kind {
            "ts.stack" => stack_of(&[]),
            _ => r#"{"kind":{"ts.group":{"title":"G"}}}"#.to_owned(),
        };
        let tree = stack_of(&[empty]);
        let standing = validate_view(&json(tree), &Caps::HOST).is_ok_and(|checked| {
            !checked
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.kind == DiagnosticKind::EmptyGroup)
        });
        assert_eq!(standing, place.min_children == 0, "{kind}");
    }
}
