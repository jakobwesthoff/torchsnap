// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Keeps `vocabulary.json`, the contract of the tree that gadgets built for
//! a release depend on, equal to the types that declare the tree. The file
//! holds the JSON Schema of each root and the placement table; the
//! compatibility check of `torchsnap-core` compares it with the copy of
//! the last release. Run with `UPDATE_CONTRACT=1` to write the file.

use serde_json::{Map, Value, json};
use torchsnap_gadget_ui::model::{Node, Results, ScoredInline};

use crate::placement::PLACEMENT;

/// The file's format. The compatibility check compares two files only when
/// they have the same one.
const FORMAT: u64 = 2;

/// `schema` without the prose of its doc comments, which are not part of
/// what a gadget depends on. The keywords `title` and `description` are
/// dropped from a schema, but not the names of the fields a schema lists
/// under `properties` or the names under `$defs`, since a field may be
/// called `title`.
fn bare(mut schema: Value) -> Value {
    /// The keys whose value maps names, not keywords, to schemas.
    const NAMED: [&str; 3] = ["properties", "$defs", "patternProperties"];

    fn strip(value: &mut Value) {
        match value {
            Value::Object(map) => {
                map.remove("description");
                map.remove("title");
                for (key, child) in map.iter_mut() {
                    if NAMED.contains(&key.as_str()) {
                        if let Value::Object(named) = child {
                            named.values_mut().for_each(strip);
                        }
                    } else {
                        strip(child);
                    }
                }
            }
            Value::Array(list) => list.iter_mut().for_each(strip),
            _ => {}
        }
    }
    strip(&mut schema);
    schema
}

fn root<T: schemars::JsonSchema>() -> Value {
    bare(serde_json::to_value(schemars::schema_for!(T)).expect("a schema is JSON"))
}

/// The contract the types declare.
fn contract() -> Value {
    let placement: Map<String, Value> = PLACEMENT
        .iter()
        .map(|place| {
            (
                place.kind.to_owned(),
                json!({
                    "contexts": place.contexts,
                    "max-per-tree": place.max_per_tree,
                    "needs-key": place.needs_key,
                    "children": {"min": place.min_children, "max": place.max_children},
                }),
            )
        })
        .collect();
    json!({
        "format": FORMAT,
        "roots": {
            "view": root::<Node<String>>(),
            "inline": root::<ScoredInline<String>>(),
            "results": root::<Results<String>>(),
        },
        "placement": placement,
    })
}

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/vocabulary.json");

#[test]
fn the_contract_file_is_what_the_types_declare() {
    let live = serde_json::to_string_pretty(&contract()).expect("the contract is JSON") + "\n";
    if std::env::var_os("UPDATE_CONTRACT").is_some() {
        std::fs::write(FILE, &live).expect("the contract file is writable");
        return;
    }
    let file = std::fs::read_to_string(FILE).expect("the contract file exists");
    assert!(
        file == live,
        "vocabulary.json differs from the types; run with UPDATE_CONTRACT=1 when the change is meant"
    );
}

#[test]
fn every_kind_of_the_tree_has_a_placement() {
    let schema = contract();
    let kinds: Vec<String> = schema["roots"]["view"]["$defs"]["Kind"]["oneOf"]
        .as_array()
        .expect("Kind is a list of variants")
        .iter()
        .map(|variant| {
            variant["properties"]
                .as_object()
                .and_then(|properties| properties.keys().next().cloned())
                .expect("a variant names its kind")
        })
        .collect();
    let mut placed: Vec<&str> = PLACEMENT.iter().map(|place| place.kind).collect();
    placed.sort_unstable();
    let mut declared: Vec<&str> = kinds.iter().map(String::as_str).collect();
    declared.sort_unstable();
    // The table also places the kinds that are no node: the rows of a
    // results tree.
    placed.retain(|kind| declared.contains(kind));
    assert_eq!(placed, declared);
}

/// Every field a schema requires is one it lists. Dropping the prose of a
/// schema must not drop a field that is named like a schema keyword, such as
/// `title`.
#[test]
fn every_required_field_is_listed_in_the_schema() {
    fn check(path: &str, value: &Value, missing: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                if let (Some(required), Some(properties)) = (
                    map.get("required").and_then(Value::as_array),
                    map.get("properties").and_then(Value::as_object),
                ) {
                    for name in required.iter().filter_map(Value::as_str) {
                        if !properties.contains_key(name) {
                            missing.push(format!("{path}/{name}"));
                        }
                    }
                }
                for (key, child) in map {
                    check(&format!("{path}/{key}"), child, missing);
                }
            }
            Value::Array(list) => {
                for (index, child) in list.iter().enumerate() {
                    check(&format!("{path}/{index}"), child, missing);
                }
            }
            _ => {}
        }
    }
    let mut missing = Vec::new();
    check("", &contract(), &mut missing);
    assert!(missing.is_empty(), "required but not listed: {missing:?}");
}
