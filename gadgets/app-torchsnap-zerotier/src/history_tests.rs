// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn parses_saved_networks_canonical_shape() {
    let json = r#"{
            "abcdef0123456789": {
                "id": "abcdef0123456789",
                "name": "homenet",
                "settings": "{ ... stringified Network JSON ... }"
            },
            "fedcba9876543210": {
                "id": "fedcba9876543210",
                "name": "officevpn",
                "settings": "{}"
            }
        }"#;
    let mut entries = parse_saved_networks(json).expect("parse");
    entries.sort_by(|a, b| a.id.cmp(&b.id));
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].id, "abcdef0123456789");
    assert_eq!(entries[0].name, "homenet");
    assert_eq!(entries[1].id, "fedcba9876543210");
    assert_eq!(entries[1].name, "officevpn");
}

#[test]
fn parses_empty_saved_networks_object() {
    let entries = parse_saved_networks("{}").expect("parse");
    assert!(entries.is_empty());
}

#[test]
fn rejects_malformed_saved_networks() {
    assert!(parse_saved_networks("not json").is_err());
    assert!(parse_saved_networks("[]").is_err()); // top-level must be an object
}

#[test]
fn entry_with_missing_name_defaults_to_empty_string() {
    let json = r#"{"x":{"id":"abcdef0123456789"}}"#;
    let entries = parse_saved_networks(json).expect("parse");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].id, "abcdef0123456789");
    assert_eq!(entries[0].name, "");
}
