// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Compares two vocabularies of gadget UI: `vocabulary.json` of the
//! release and the live one.
//!
//! Within one major version a rule of the vocabulary may only loosen, so
//! that a tree a gadget built for the release stays valid:
//!
//! - V1 a kind or a property is gone, or has another type or `since`.
//! - V2 a closed set of values lost a value, a default changed, an
//!   optional property became required, a class changed, or the level fell.
//! - V3 a property added to a released kind, or to the common ones, is
//!   required (a new kind may have required properties), or a record or an
//!   extension of the release is gone or changed.
//! - V4 the placement of a kind tightened (fewer contexts, a lower limit
//!   per tree, a key it did not need, fewer children), or a rule that
//!   refused now repairs backwards, or is gone.
//!
//! Descriptions are not compared. A section the released copy lacks counts
//! as empty.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::Finding;

fn array(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

/// The entries of `list` by the value of `key`.
fn by<'a>(list: &'a Value, key: &str) -> BTreeMap<&'a str, &'a Value> {
    array(list)
        .iter()
        .map(|entry| (text(&entry[key]), entry))
        .collect()
}

fn texts(value: &Value) -> Vec<&str> {
    array(value).iter().map(text).collect()
}

/// Compares the live vocabulary with the released one.
pub fn compare(released: &Value, current: &Value) -> Vec<Finding> {
    let mut findings = Vec::new();

    let (was, now) = (released["level"].as_u64(), current["level"].as_u64());
    if was > now {
        findings.push(Finding::new(
            "V2",
            "level".to_owned(),
            format!("the level fell from {was:?} to {now:?}"),
        ));
    }

    props(
        "common",
        &released["common"],
        &current["common"],
        &mut findings,
    );

    let live_kinds = by(&current["kinds"], "kind");
    for (name, kind) in by(&released["kinds"], "kind") {
        let path = format!("kinds/{name}");
        let Some(live) = live_kinds.get(name) else {
            findings.push(Finding::new(
                "V1",
                path,
                format!("the kind `{name}` is gone"),
            ));
            continue;
        };
        if kind["since"] != live["since"] {
            findings.push(Finding::new(
                "V1",
                path.clone(),
                format!("the kind `{name}` has another `since`"),
            ));
        }
        props(&path, &kind["props"], &live["props"], &mut findings);
        placement(&path, &kind["placement"], &live["placement"], &mut findings);
    }

    records(released, current, &mut findings);
    extensions(released, current, &mut findings);
    rules(released, current, &mut findings);
    findings
}

/// V1 to V3 for the properties of one kind, or of `common`.
fn props(path: &str, released: &Value, current: &Value, findings: &mut Vec<Finding>) {
    let live = by(current, "name");
    let before = by(released, "name");
    for (name, prop) in &before {
        let at = format!("{path}/{name}");
        let Some(now) = live.get(name) else {
            findings.push(Finding::new(
                "V1",
                at,
                format!("the property `{name}` is gone"),
            ));
            continue;
        };
        if prop["type"] != now["type"] {
            findings.push(Finding::new(
                "V1",
                at.clone(),
                format!("`{name}` changed its type"),
            ));
        }
        if prop["since"] != now["since"] {
            findings.push(Finding::new(
                "V1",
                at.clone(),
                format!("`{name}` has another `since`"),
            ));
        }
        let lost: Vec<&str> = texts(&prop["values"])
            .into_iter()
            .filter(|value| !texts(&now["values"]).contains(value))
            .collect();
        if !lost.is_empty() {
            findings.push(Finding::new(
                "V2",
                at.clone(),
                format!("the values {lost:?} of `{name}` are gone"),
            ));
        }
        if prop["default"] != now["default"] {
            findings.push(Finding::new(
                "V2",
                at.clone(),
                format!("the default of `{name}` changed"),
            ));
        }
        if now["required"] == true && prop["required"] != true {
            findings.push(Finding::new(
                "V2",
                at.clone(),
                format!("the optional `{name}` became required"),
            ));
        }
        if prop["class"] != now["class"] {
            findings.push(Finding::new(
                "V2",
                at,
                format!("`{name}` changed its class"),
            ));
        }
    }
    for (name, now) in &live {
        if !before.contains_key(name) && now["required"] == true {
            findings.push(Finding::new(
                "V3",
                format!("{path}/{name}"),
                format!("the property `{name}` was added to a released kind and is required"),
            ));
        }
    }
}

/// V4 for the placement of one kind.
fn placement(path: &str, released: &Value, current: &Value, findings: &mut Vec<Finding>) {
    if released.is_null() {
        return;
    }
    let tighter = |what: String| {
        Finding::new(
            "V4",
            path.to_owned(),
            format!("the placement tightened: {what}"),
        )
    };
    let live = texts(&current["contexts"]);
    for context in texts(&released["contexts"]) {
        if !live.contains(&context) {
            findings.push(tighter(format!("the kind no longer stands in `{context}`")));
        }
    }
    // A limit of `null` is no limit.
    let rank = |value: &Value| value.as_u64().unwrap_or(u64::MAX);
    if rank(&current["max-per-tree"]) < rank(&released["max-per-tree"]) {
        findings.push(tighter("fewer of the kind may stand in a tree".to_owned()));
    }
    if current["needs-key"] == true && released["needs-key"] != true {
        findings.push(tighter("the kind needs a key".to_owned()));
    }
    // A broken rule that was mended may not refuse the tree now.
    for column in ["contexts", "max-per-tree", "needs-key", "children"] {
        if released["outcomes"][column] == "repair" && current["outcomes"][column] == "refuse" {
            findings.push(tighter(format!(
                "breaking the `{column}` rule refuses the tree"
            )));
        }
    }
    let (before, after) = (&released["children"], &current["children"]);
    if after["min"].as_u64() > before["min"].as_u64() {
        findings.push(tighter("the kind needs more children".to_owned()));
    }
    if rank(&after["max"]) < rank(&before["max"]) {
        findings.push(tighter("the kind takes fewer children".to_owned()));
    }
}

/// V3 for the records: each one of the release stays, with its properties.
fn records(released: &Value, current: &Value, findings: &mut Vec<Finding>) {
    let live = by(&current["records"], "record");
    for (name, record) in by(&released["records"], "record") {
        let path = format!("records/{name}");
        let Some(now) = live.get(name) else {
            findings.push(Finding::new(
                "V3",
                path,
                format!("the record `{name}` is gone"),
            ));
            continue;
        };
        let after = by(&now["props"], "name");
        for (prop, entry) in by(&record["props"], "name") {
            let at = format!("{path}/{prop}");
            match after.get(prop) {
                None => findings.push(Finding::new(
                    "V3",
                    at,
                    format!("the property `{prop}` of `{name}` is gone"),
                )),
                Some(live) if live["type"] != entry["type"] || live["since"] != entry["since"] => {
                    findings.push(Finding::new(
                        "V3",
                        at,
                        format!("the property `{prop}` of `{name}` changed"),
                    ));
                }
                Some(_) => {}
            }
        }
    }
}

/// V3 for the extensions: each one of the release stays.
fn extensions(released: &Value, current: &Value, findings: &mut Vec<Finding>) {
    let live = by(&current["extensions"], "kind");
    for (name, extension) in by(&released["extensions"], "kind") {
        let path = format!("extensions/{name}");
        match live.get(name) {
            None => findings.push(Finding::new(
                "V3",
                path,
                format!("the extension `{name}` is gone"),
            )),
            Some(now) if now["since"] != extension["since"] => findings.push(Finding::new(
                "V3",
                path,
                format!("the extension `{name}` has another `since`"),
            )),
            Some(_) => {}
        }
    }
}

/// V4 for the rules, named `refusal/<name>` when the validator refuses the
/// tree and `diagnostic/<name>` when it accepts the tree and reports. One
/// that refused may report instead, never the reverse, none is gone, and
/// none may start to drop more than it did: a notice that repairs is a
/// finding.
fn rules(released: &Value, current: &Value, findings: &mut Vec<Finding>) {
    /// How hard a rule hits the tree: it only reports, it drops what it
    /// cannot keep, or it refuses the tree.
    fn severity(outcome: &str) -> u8 {
        match outcome {
            "notice" => 0,
            "repair" => 1,
            _ => 2,
        }
    }
    let live: Vec<(&str, &str)> = array(&current["rules"])
        .iter()
        .map(|rule| (text(&rule["id"]), text(&rule["outcome"])))
        .collect();
    let find = |id: &str| live.iter().find(|(live_id, _)| *live_id == id);
    for rule in array(&released["rules"]) {
        let id = text(&rule["id"]);
        let kept = find(id).or_else(|| {
            let name = id.strip_prefix("refusal/")?;
            find(&format!("diagnostic/{name}"))
        });
        match kept {
            None => findings.push(Finding::new(
                "V4",
                format!("rules/{id}"),
                format!("the rule `{id}` no longer works as the release did"),
            )),
            Some((_, outcome)) if severity(outcome) > severity(text(&rule["outcome"])) => {
                findings.push(Finding::new(
                    "V4",
                    format!("rules/{id}"),
                    format!("the rule `{id}` now does more to the tree: {outcome}"),
                ));
            }
            Some(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A small vocabulary: one released kind with one optional closed
    /// property, a common property, a record, an extension and two rules.
    fn vocabulary() -> Value {
        json!({
            "level": 1,
            "common": [
                { "name": "required", "type": "flag", "required": false,
                  "default": null, "values": [], "class": "decorative", "since": 1 }
            ],
            "kinds": [{
                "kind": "ts.stack",
                "since": 1,
                "props": [
                    { "name": "gap", "type": "text", "required": false,
                      "default": "small", "values": ["none", "small"],
                      "class": "decorative", "since": 1 }
                ],
                "placement": {
                    "contexts": ["view", "inline"],
                    "max-per-tree": 4,
                    "needs-key": false,
                    "children": { "min": 0, "max": 10 },
                    "outcomes": {
                        "contexts": "repair",
                        "max-per-tree": "refuse",
                        "needs-key": null,
                        "children": "repair"
                    }
                }
            }],
            "records": [
                { "record": "view-info", "props": [
                    { "name": "badge", "type": "text", "since": 1 }
                ] }
            ],
            "extensions": [{ "kind": "x.chart", "since": 1 }],
            "rules": [
                { "id": "refusal/empty-table", "outcome": "refuse" },
                { "id": "diagnostic/text-cut", "outcome": "repair" },
                { "id": "diagnostic/unkeyed-state", "outcome": "notice" }
            ]
        })
    }

    fn changed(edit: impl FnOnce(&mut Value)) -> Value {
        let mut live = vocabulary();
        edit(&mut live);
        live
    }

    fn ids(findings: &[Finding]) -> Vec<String> {
        let mut ids: Vec<String> = findings.iter().map(Finding::id).collect();
        ids.sort();
        ids
    }

    fn only(live: &Value) -> Vec<String> {
        ids(&compare(&vocabulary(), live))
    }

    // ----- what passes -------------------------------------

    #[test]
    fn an_identical_vocabulary_passes() {
        assert_eq!(compare(&vocabulary(), &vocabulary()), []);
    }

    #[test]
    fn a_looser_vocabulary_passes() {
        let live = changed(|live| {
            live["level"] = json!(2);
            live["kinds"][0]["props"][0]["values"] = json!(["none", "small", "large"]);
            live["kinds"][0]["props"][0]["required"] = json!(false);
            live["kinds"][0]["props"]
                .as_array_mut()
                .expect("props")
                .push(json!({ "name": "align", "type": "text", "required": false,
                        "default": null, "values": [], "class": "decorative", "since": 2 }));
            live["common"]
                .as_array_mut()
                .expect("common")
                .push(json!({ "name": "hint", "type": "text", "required": false,
                        "default": null, "values": [], "class": "decorative", "since": 2 }));
            live["kinds"].as_array_mut().expect("kinds").push(json!({
                "kind": "ts.chart", "since": 2,
                "props": [{ "name": "data", "type": "floats", "required": true,
                            "default": null, "values": [], "class": "must-understand",
                            "since": 2 }]
            }));
            live["kinds"][0]["placement"] = json!({
                "contexts": ["view", "inline", "results"],
                "max-per-tree": null,
                "needs-key": false,
                "children": { "min": 0, "max": null }
            });
            live["records"][0]["props"]
                .as_array_mut()
                .expect("props")
                .push(json!({ "name": "hint", "type": "text", "since": 2 }));
            live["records"]
                .as_array_mut()
                .expect("records")
                .push(json!({ "record": "timer", "props": [] }));
            live["rules"][0] = json!({ "id": "diagnostic/empty-table", "outcome": "repair" });
        });
        assert_eq!(only(&live), Vec::<String>::new());
    }

    #[test]
    fn a_section_the_release_lacks_counts_as_empty() {
        let mut released = vocabulary();
        for section in ["records", "extensions", "rules"] {
            released.as_object_mut().expect("an object").remove(section);
        }
        released["kinds"][0]
            .as_object_mut()
            .expect("an object")
            .remove("placement");
        assert_eq!(compare(&released, &vocabulary()), []);
    }

    // ----- V1 ----------------------------------------------

    #[test]
    fn a_removed_kind_is_v1() {
        let live = changed(|live| live["kinds"] = json!([]));
        assert_eq!(only(&live), ["V1 kinds/ts.stack"]);
    }

    #[test]
    fn a_removed_property_is_v1() {
        let live = changed(|live| live["kinds"][0]["props"] = json!([]));
        assert_eq!(only(&live), ["V1 kinds/ts.stack/gap"]);
        let live = changed(|live| live["common"] = json!([]));
        assert_eq!(only(&live), ["V1 common/required"]);
    }

    #[test]
    fn a_property_with_another_type_or_since_is_v1() {
        let live = changed(|live| live["kinds"][0]["props"][0]["type"] = json!("int"));
        assert_eq!(only(&live), ["V1 kinds/ts.stack/gap"]);
        let live = changed(|live| live["kinds"][0]["props"][0]["since"] = json!(2));
        assert_eq!(only(&live), ["V1 kinds/ts.stack/gap"]);
        let live = changed(|live| live["kinds"][0]["since"] = json!(2));
        assert_eq!(only(&live), ["V1 kinds/ts.stack"]);
    }

    // ----- V2 ----------------------------------------------

    #[test]
    fn a_value_that_left_a_closed_set_is_v2() {
        let live = changed(|live| live["kinds"][0]["props"][0]["values"] = json!(["none"]));
        assert_eq!(only(&live), ["V2 kinds/ts.stack/gap"]);
    }

    #[test]
    fn a_changed_default_is_v2() {
        let live = changed(|live| live["kinds"][0]["props"][0]["default"] = json!("none"));
        assert_eq!(only(&live), ["V2 kinds/ts.stack/gap"]);
    }

    #[test]
    fn an_optional_property_that_became_required_is_v2() {
        let live = changed(|live| live["kinds"][0]["props"][0]["required"] = json!(true));
        assert_eq!(only(&live), ["V2 kinds/ts.stack/gap"]);
    }

    #[test]
    fn a_changed_class_is_v2() {
        let live = changed(|live| live["kinds"][0]["props"][0]["class"] = json!("must-understand"));
        assert_eq!(only(&live), ["V2 kinds/ts.stack/gap"]);
    }

    #[test]
    fn a_falling_level_is_v2() {
        let mut released = vocabulary();
        released["level"] = json!(2);
        assert_eq!(ids(&compare(&released, &vocabulary())), ["V2 level"]);
    }

    // ----- V3 ----------------------------------------------

    #[test]
    fn a_new_required_property_on_a_released_kind_or_on_common_is_v3() {
        let live = changed(|live| {
            live["kinds"][0]["props"]
                .as_array_mut()
                .expect("props")
                .push(json!({ "name": "align", "type": "text", "required": true,
                        "default": null, "values": [], "class": "decorative", "since": 2 }));
        });
        assert_eq!(only(&live), ["V3 kinds/ts.stack/align"]);
        let live = changed(|live| {
            live["common"]
                .as_array_mut()
                .expect("common")
                .push(json!({ "name": "hint", "type": "text", "required": true,
                        "default": null, "values": [], "class": "decorative", "since": 2 }));
        });
        assert_eq!(only(&live), ["V3 common/hint"]);
    }

    #[test]
    fn a_removed_or_changed_record_is_v3() {
        let live = changed(|live| live["records"] = json!([]));
        assert_eq!(only(&live), ["V3 records/view-info"]);
        let live = changed(|live| live["records"][0]["props"] = json!([]));
        assert_eq!(only(&live), ["V3 records/view-info/badge"]);
        let live = changed(|live| live["records"][0]["props"][0]["type"] = json!("int"));
        assert_eq!(only(&live), ["V3 records/view-info/badge"]);
    }

    #[test]
    fn a_removed_extension_is_v3() {
        let live = changed(|live| live["extensions"] = json!([]));
        assert_eq!(only(&live), ["V3 extensions/x.chart"]);
    }

    // ----- V4 ----------------------------------------------

    #[test]
    fn a_placement_that_tightened_is_v4() {
        let edits: [fn(&mut Value); 5] = [
            |live: &mut Value| live["kinds"][0]["placement"]["contexts"] = json!(["view"]),
            |live: &mut Value| live["kinds"][0]["placement"]["max-per-tree"] = json!(2),
            |live: &mut Value| live["kinds"][0]["placement"]["needs-key"] = json!(true),
            |live: &mut Value| live["kinds"][0]["placement"]["children"]["min"] = json!(1),
            |live: &mut Value| live["kinds"][0]["placement"]["children"]["max"] = json!(3),
        ];
        for edit in edits {
            assert_eq!(only(&changed(edit)), ["V4 kinds/ts.stack"]);
        }
    }

    #[test]
    fn a_rule_that_repairs_no_more_or_is_gone_is_v4() {
        let live = changed(|live| {
            live["rules"][1] = json!({ "id": "refusal/text-cut", "outcome": "refuse" });
        });
        assert_eq!(only(&live), ["V4 rules/diagnostic/text-cut"]);
        let live = changed(|live| live["rules"] = json!([]));
        assert_eq!(
            only(&live),
            [
                "V4 rules/diagnostic/text-cut",
                "V4 rules/diagnostic/unkeyed-state",
                "V4 rules/refusal/empty-table"
            ]
        );
    }

    #[test]
    fn a_notice_that_starts_dropping_nodes_is_v4_and_the_reverse_is_not() {
        let live = changed(|live| {
            live["rules"][2]["outcome"] = json!("repair");
        });
        assert_eq!(only(&live), ["V4 rules/diagnostic/unkeyed-state"]);
        let live = changed(|live| {
            live["rules"][1]["outcome"] = json!("notice");
        });
        assert_eq!(only(&live), Vec::<String>::new());
    }

    #[test]
    fn an_outcome_that_went_from_repair_to_refuse_is_v4() {
        let live = changed(|live| {
            live["kinds"][0]["placement"]["outcomes"]["contexts"] = json!("refuse");
        });
        assert_eq!(only(&live), ["V4 kinds/ts.stack"]);
        let live = changed(|live| {
            live["kinds"][0]["placement"]["outcomes"]["max-per-tree"] = json!("repair");
        });
        assert_eq!(only(&live), Vec::<String>::new());
    }
}
