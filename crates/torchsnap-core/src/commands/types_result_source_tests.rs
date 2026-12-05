// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::ResultSource;

#[test]
fn gadget_variant_serializes_with_type_and_id_fields() {
    let json = serde_json::to_value(ResultSource::Gadget {
        id: "bangs".to_string(),
    })
    .expect("serialize gadget source");
    assert_eq!(json, serde_json::json!({ "type": "gadget", "id": "bangs" }));
}

#[test]
fn catalog_variant_serializes_with_only_type_field() {
    let json = serde_json::to_value(ResultSource::Catalog).expect("serialize catalog source");
    assert_eq!(json, serde_json::json!({ "type": "catalog" }));
}

#[test]
fn a_search_message_has_no_view_fields() {
    let json = serde_json::to_value(super::SearchMessage::SearchResults {
        source: ResultSource::Catalog,
        entries: Vec::new(),
        matched_prefix: None,
    })
    .expect("serialize search results");
    let mut keys: Vec<&str> = json
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, ["entries", "matchedPrefix", "source", "type"]);
}

#[test]
fn gadget_id_round_trips_special_characters() {
    let json = serde_json::to_value(ResultSource::Gadget {
        id: "my-weird.gadget-id".to_string(),
    })
    .expect("serialize weird id");
    assert_eq!(
        json["id"],
        serde_json::Value::String("my-weird.gadget-id".into())
    );
}
