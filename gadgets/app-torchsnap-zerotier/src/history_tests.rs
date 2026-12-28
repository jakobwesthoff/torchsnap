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

#[test]
fn an_observed_network_takes_a_new_name_and_keeps_it_over_an_empty_one() {
    testing_database();
    let names = || {
        list_all(&connection())
            .expect("history reads")
            .into_iter()
            .map(|row| row.name)
            .collect::<Vec<_>>()
    };

    upsert_observed(&connection(), "8056c2e21c000001", "").expect("remembered");
    assert_eq!(names(), [""]);
    upsert_observed(&connection(), "8056c2e21c000001", "homenet").expect("named");
    upsert_observed(&connection(), "8056c2e21c000001", "").expect("seen unnamed");
    assert_eq!(names(), ["homenet"]);
    upsert_observed(&connection(), "8056c2e21c000001", "office").expect("renamed");
    assert_eq!(names(), ["office"]);
}

#[test]
fn an_import_adds_the_unknown_networks_and_leaves_the_known_ones() {
    testing_database();
    upsert_observed(&connection(), "8056c2e21c000001", "homenet").expect("remembered");
    let saved = r#"{
        "a": { "id": "8056c2e21c000001", "name": "old name" },
        "b": { "id": "8056c2e21c000002", "name": "officevpn" }
    }"#;

    let inserted = import_saved_networks(&connection(), saved).expect("imports");

    assert_eq!(inserted, 1);
    let mut names: Vec<String> = list_all(&connection())
        .expect("history reads")
        .into_iter()
        .map(|row| row.name)
        .collect();
    names.sort();
    assert_eq!(names, ["homenet", "officevpn"]);
}

/// The gadget's database with all its migrations, without a gadget.
fn testing_database() {
    torchsnap_gadget_sdk::testing::Fakes::current()
        .load_manifest(std::path::Path::new(env!("CARGO_MANIFEST_DIR")))
        .expect("the gadget's migrations");
}

#[test]
fn a_database_of_the_first_schema_keeps_its_networks_and_loses_the_unused_columns() {
    use torchsnap_gadget_sdk::sql_storage::SqlValue;
    use torchsnap_gadget_sdk::testing::Fakes;

    // The gadget as it shipped with the first migration alone.
    let second_migration = "    \"migrations/002_drop_unused_columns.sql\",\n";
    let manifest = include_str!("../manifest.toml");
    assert!(manifest.contains(second_migration));
    let first_schema =
        std::env::temp_dir().join(format!("zerotier-first-schema-{}", std::process::id()));
    std::fs::create_dir_all(first_schema.join("migrations")).expect("temp dir");
    std::fs::write(
        first_schema.join("manifest.toml"),
        manifest.replace(second_migration, ""),
    )
    .expect("manifest written");
    std::fs::write(
        first_schema.join("migrations/001_init.sql"),
        include_str!("../migrations/001_init.sql"),
    )
    .expect("migration written");

    let fakes = Fakes::current();
    fakes.load_manifest(&first_schema).expect("first schema");
    std::fs::remove_dir_all(&first_schema).expect("temp dir removed");
    connection()
        .execute(
            "INSERT INTO networks
             (id, name, first_seen, last_seen, last_status, last_snapshot)
             VALUES ('8056c2e21c000001', 'homenet', 1, 2, '\"OK\"', '{\"mac\":\"aa\"}'),
                    ('8056c2e21c000002', '', 3, 4, NULL, NULL)",
            &[],
        )
        .expect("rows in the first schema");

    fakes
        .load_manifest(std::path::Path::new(env!("CARGO_MANIFEST_DIR")))
        .expect("the gadget's migrations");

    let columns_and_values = connection()
        .query("SELECT * FROM networks ORDER BY id", &[])
        .expect("networks read");
    let text = |value: &str| SqlValue::Text(value.to_owned());
    assert_eq!(
        columns_and_values
            .into_iter()
            .map(|row| row.0)
            .collect::<Vec<_>>(),
        [
            vec![text("8056c2e21c000001"), text("homenet")],
            vec![text("8056c2e21c000002"), text("")],
        ]
    );
}
