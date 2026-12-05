// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Compares two contracts of the gadget UI tree: `vocabulary.json` of the
//! release and the live one.
//!
//! The file holds the JSON Schema of each root the host decodes and the
//! placement table. Within one major version the tree may only loosen, so
//! that a tree a gadget built for the release still decodes:
//!
//! - V1 a type of the release is gone, a field is gone, a field or a type
//!   has another schema, or the file has another format (a copy of an older
//!   format cannot be compared, which is one finding).
//! - V2 a closed set or the kinds of a tagged enum lost a value or a
//!   variant.
//! - V3 a field added to a type of the release is required (a new type
//!   may have required fields), or a root is no object.
//! - V4 the placement of a kind tightened (fewer contexts, a lower limit
//!   per tree, a key it did not need, fewer children).
//!
//! Descriptions are not part of the file.

use serde_json::Value;

use crate::Finding;

fn texts(value: &Value) -> Vec<&str> {
    value.as_array().map_or_else(Vec::new, |list| {
        list.iter().filter_map(Value::as_str).collect()
    })
}

/// What names a variant of a `oneOf`: the one property of an externally
/// tagged variant, or the constant of a unit one.
fn variant_id(variant: &Value) -> Option<String> {
    if let Some(constant) = variant["const"].as_str() {
        return Some(constant.to_owned());
    }
    variant["properties"]
        .as_object()
        .and_then(|properties| properties.keys().next().cloned())
}

/// Compares `released` with `live` at `path`, below `roots/<root>`.
fn schema(path: &str, released: &Value, live: &Value, findings: &mut Vec<Finding>) {
    if released == live {
        return;
    }
    let (Some(was), Some(now)) = (released.as_object(), live.as_object()) else {
        findings.push(Finding::new(
            "V1",
            path.to_owned(),
            "the schema changed".to_owned(),
        ));
        return;
    };

    for key in ["type", "format", "$ref", "minimum", "maximum"] {
        if was.get(key) != now.get(key) {
            findings.push(Finding::new(
                "V1",
                path.to_owned(),
                format!(
                    "`{key}` changed from {:?} to {:?}",
                    was.get(key),
                    now.get(key)
                ),
            ));
        }
    }

    // A closed set may only gain values.
    let live_values = texts(&live["enum"]);
    for value in texts(&released["enum"]) {
        if !live_values.contains(&value) {
            findings.push(Finding::new(
                "V2",
                format!("{path}/{value}"),
                format!("the value `{value}` is gone"),
            ));
        }
    }

    // A tagged enum may only gain variants, and each variant keeps its schema.
    if let Some(variants) = was.get("oneOf").and_then(Value::as_array) {
        let live_variants = live["oneOf"].as_array().cloned().unwrap_or_default();
        for variant in variants {
            let Some(id) = variant_id(variant) else {
                continue;
            };
            let at = format!("{path}/{id}");
            match live_variants
                .iter()
                .find(|candidate| variant_id(candidate).as_deref() == Some(id.as_str()))
            {
                Some(candidate) => schema(&at, variant, candidate, findings),
                None => findings.push(Finding::new(
                    "V2",
                    at,
                    format!("the variant `{id}` is gone"),
                )),
            }
        }
    }

    // An `anyOf` of the release keeps every alternative it had.
    if let Some(alternatives) = was.get("anyOf").and_then(Value::as_array) {
        let live_alternatives = live["anyOf"].as_array().cloned().unwrap_or_default();
        for alternative in alternatives {
            if !live_alternatives.contains(alternative) {
                findings.push(Finding::new(
                    "V1",
                    path.to_owned(),
                    "an alternative of the type is gone or changed".to_owned(),
                ));
            }
        }
    }

    // Fields stay, keep their schema, and a new one is not required.
    if let Some(properties) = was.get("properties").and_then(Value::as_object) {
        let live_properties = live["properties"].as_object();
        for (name, field) in properties {
            let at = format!("{path}/{name}");
            match live_properties.and_then(|live| live.get(name)) {
                Some(live_field) => schema(&at, field, live_field, findings),
                None => findings.push(Finding::new(
                    "V1",
                    at,
                    format!("the field `{name}` is gone"),
                )),
            }
        }
    }
    // A field the release did not have is as much a break as one it had
    // when it is required: every tree the release wrote lacks it.
    let was_required = texts(&released["required"]);
    for name in texts(&live["required"]) {
        if !was_required.contains(&name) {
            findings.push(Finding::new(
                "V3",
                format!("{path}/{name}"),
                format!("the field `{name}` is required, the release's types did not require it"),
            ));
        }
    }
    if let Some(items) = was.get("items") {
        schema(&format!("{path}/items"), items, &live["items"], findings);
    }
}

/// V1 to V3 over the types of one root.
fn root(name: &str, released: &Value, live: &Value, findings: &mut Vec<Finding>) {
    let path = format!("roots/{name}");
    if released["type"] == "object" && live["type"] != "object" {
        findings.push(Finding::new(
            "V3",
            path.clone(),
            "the root is no object".to_owned(),
        ));
    }
    schema(&path, released, live, findings);
    let live_types = live["$defs"].as_object();
    let Some(types) = released["$defs"].as_object() else {
        return;
    };
    for (type_name, definition) in types {
        let at = format!("{path}/{type_name}");
        match live_types.and_then(|live| live.get(type_name)) {
            Some(live_definition) => schema(&at, definition, live_definition, findings),
            None => findings.push(Finding::new(
                "V1",
                at,
                format!("the type `{type_name}` is gone"),
            )),
        }
    }
}

/// V4: nothing a tree of the release could do is refused now.
fn placement(released: &Value, live: &Value, findings: &mut Vec<Finding>) {
    let Some(kinds) = released.as_object() else {
        return;
    };
    for (kind, place) in kinds {
        let path = format!("placement/{kind}");
        let Some(now) = live.get(kind) else {
            findings.push(Finding::new(
                "V1",
                path,
                format!("the placement of `{kind}` is gone"),
            ));
            continue;
        };
        let tighter = |what: String| {
            Finding::new(
                "V4",
                path.clone(),
                format!("the placement tightened: {what}"),
            )
        };
        let now_contexts = texts(&now["contexts"]);
        for context in texts(&place["contexts"]) {
            if !now_contexts.contains(&context) {
                findings.push(tighter(format!("the kind no longer stands in `{context}`")));
            }
        }
        // A limit of `null` is no limit.
        let rank = |value: &Value| value.as_u64().unwrap_or(u64::MAX);
        if rank(&now["max-per-tree"]) < rank(&place["max-per-tree"]) {
            findings.push(tighter("fewer of the kind may stand in a tree".to_owned()));
        }
        if now["needs-key"] == true && place["needs-key"] != true {
            findings.push(tighter("the kind needs a key".to_owned()));
        }
        if now["children"]["min"].as_u64() > place["children"]["min"].as_u64() {
            findings.push(tighter("the kind needs more children".to_owned()));
        }
        if rank(&now["children"]["max"]) < rank(&place["children"]["max"]) {
            findings.push(tighter("the kind takes fewer children".to_owned()));
        }
    }
}

/// Compares the live contract of the tree with the released one.
pub fn compare(released: &Value, live: &Value) -> Vec<Finding> {
    let mut findings = Vec::new();
    if released["format"] != live["format"] {
        findings.push(Finding::new(
            "V1",
            "format".to_owned(),
            format!(
                "the file changed its format from {} to {}",
                released["format"], live["format"]
            ),
        ));
        return findings;
    }
    if let Some(roots) = released["roots"].as_object() {
        for (name, released_root) in roots {
            root(name, released_root, &live["roots"][name], &mut findings);
        }
    }
    placement(&released["placement"], &live["placement"], &mut findings);
    findings
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A contract of one root with one type of two fields and a tagged enum.
    fn contract() -> Value {
        json!({
            "format": 2,
            "roots": {"view": {
                "type": "object",
                "properties": {"kind": {"$ref": "#/$defs/Kind"}},
                "required": ["kind"],
                "$defs": {
                    "Badge": {
                        "type": "object",
                        "properties": {
                            "label": {"type": "string"},
                            "count": {"type": "integer", "format": "uint32", "minimum": 0}
                        },
                        "required": ["label"]
                    },
                    "Tone": {"type": "string", "enum": ["normal", "danger"]},
                    "Kind": {"oneOf": [
                        {"type": "object", "properties": {"ts.badge": {"$ref": "#/$defs/Badge"}}},
                        {"type": "object", "properties": {"ts.text": {"type": "string"}}}
                    ]}
                }
            }},
            "placement": {"ts.badge": {
                "contexts": ["content", "view"],
                "max-per-tree": null,
                "needs-key": false,
                "children": {"min": 0, "max": 0}
            }}
        })
    }

    fn live_after(change: impl FnOnce(&mut Value)) -> Vec<Finding> {
        let mut live = contract();
        change(&mut live);
        compare(&contract(), &live)
    }

    #[test]
    fn the_same_contract_has_no_finding() {
        assert!(compare(&contract(), &contract()).is_empty());
    }

    #[test]
    fn another_format_is_one_finding_and_no_comparison() {
        let found = live_after(|live| live["format"] = json!(3));
        assert_eq!(found.len(), 1);
        assert!(found[0].id().starts_with("V1 format"), "{found:?}");
    }

    #[test]
    fn a_field_that_became_required_is_found() {
        let found = live_after(|live| {
            live["roots"]["view"]["$defs"]["Badge"]["required"] = json!(["label", "count"]);
        });
        assert!(
            found
                .iter()
                .any(|f| f.id().starts_with("V3 roots/view/Badge/count")),
            "{found:?}"
        );
    }

    #[test]
    fn a_new_optional_field_is_no_finding() {
        let found = live_after(|live| {
            live["roots"]["view"]["$defs"]["Badge"]["properties"]["extra"] =
                json!({"type": "string"});
        });
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn a_new_required_field_of_a_released_type_is_found() {
        // Every tree a gadget of the release wrote lacks the field.
        let found = live_after(|live| {
            let badge = &mut live["roots"]["view"]["$defs"]["Badge"];
            badge["properties"]["caption"] = json!({"type": "string"});
            badge["required"] = json!(["label", "caption"]);
        });
        assert!(
            found
                .iter()
                .any(|f| f.id().starts_with("V3 roots/view/Badge/caption")),
            "{found:?}"
        );
    }

    #[test]
    fn a_new_required_field_of_a_new_type_is_no_finding() {
        let found = live_after(|live| {
            live["roots"]["view"]["$defs"]["Fresh"] = json!({
                "type": "object", "properties": {"a": {"type": "string"}}, "required": ["a"]
            });
        });
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn an_integer_that_got_narrower_is_found() {
        let found = live_after(|live| {
            live["roots"]["view"]["$defs"]["Badge"]["properties"]["count"] =
                json!({"type": "integer", "format": "uint8", "minimum": 0});
        });
        assert!(
            found
                .iter()
                .any(|f| f.id().starts_with("V1 roots/view/Badge/count")),
            "{found:?}"
        );
    }

    #[test]
    fn a_field_that_is_gone_is_found() {
        let found = live_after(|live| {
            live["roots"]["view"]["$defs"]["Badge"]["properties"]
                .as_object_mut()
                .expect("an object")
                .remove("count");
        });
        assert!(
            found
                .iter()
                .any(|f| f.text.contains("the field `count` is gone")),
            "{found:?}"
        );
    }

    #[test]
    fn a_closed_set_that_lost_a_value_is_found_and_one_that_gained_is_not() {
        let lost = live_after(|live| {
            live["roots"]["view"]["$defs"]["Tone"]["enum"] = json!(["normal"]);
        });
        assert!(
            lost.iter()
                .any(|f| f.id().starts_with("V2 roots/view/Tone/danger")),
            "{lost:?}"
        );
        let gained = live_after(|live| {
            live["roots"]["view"]["$defs"]["Tone"]["enum"] = json!(["normal", "danger", "neon"]);
        });
        assert!(gained.is_empty(), "{gained:?}");
    }

    #[test]
    fn a_kind_that_is_gone_is_found_and_a_new_one_is_not() {
        let gone = live_after(|live| {
            live["roots"]["view"]["$defs"]["Kind"]["oneOf"]
                .as_array_mut()
                .expect("a list")
                .remove(1);
        });
        assert!(
            gone.iter()
                .any(|f| f.id().starts_with("V2 roots/view/Kind/ts.text")),
            "{gone:?}"
        );
        let new = live_after(|live| {
            live["roots"]["view"]["$defs"]["Kind"]["oneOf"]
                .as_array_mut()
                .expect("a list")
                .push(json!({"type": "object", "properties": {"ts.fresh": {"type": "string"}}}));
        });
        assert!(new.is_empty(), "{new:?}");
    }

    #[test]
    fn a_type_that_is_gone_is_found() {
        let found = live_after(|live| {
            live["roots"]["view"]["$defs"]
                .as_object_mut()
                .expect("an object")
                .remove("Tone");
        });
        assert!(
            found
                .iter()
                .any(|f| f.text.contains("the type `Tone` is gone")),
            "{found:?}"
        );
    }

    #[test]
    fn a_root_that_is_no_object_any_more_is_found() {
        let found = live_after(|live| live["roots"]["view"]["type"] = json!("array"));
        assert!(
            found.iter().any(|f| f.id().starts_with("V3 roots/view")),
            "{found:?}"
        );
    }

    #[test]
    fn a_tighter_placement_is_found_and_a_looser_one_is_not() {
        let tighter = live_after(|live| {
            live["placement"]["ts.badge"]["needs-key"] = json!(true);
            live["placement"]["ts.badge"]["contexts"] = json!(["view"]);
        });
        assert_eq!(tighter.len(), 2, "{tighter:?}");
        assert!(
            tighter
                .iter()
                .all(|f| f.id().starts_with("V4 placement/ts.badge"))
        );
        let looser = live_after(|live| {
            live["placement"]["ts.badge"]["contexts"] = json!(["content", "view", "inline"]);
            live["placement"]["ts.badge"]["children"]["max"] = json!(3);
        });
        assert!(looser.is_empty(), "{looser:?}");
    }
}
