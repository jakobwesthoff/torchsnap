// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::test_support::log_capture::logged_during;
use crate::test_support::mascot_set::dir_store;

const TABLE_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/mascot/timezone-coordinates.json"
));

fn table() -> TimezoneCoordinates {
    TimezoneCoordinates::from_json(TABLE_JSON).expect("the shipped table parses")
}

#[test]
fn a_broken_table_names_the_parse_step() {
    let error = TimezoneCoordinates::from_json("[]").expect_err("an array is no table");
    assert_eq!(error.to_string(), "parse the time zone table");
}

#[test]
fn the_table_parses_and_lists_berlin() {
    let berlin = table().lookup("Europe/Berlin").expect("Berlin is listed");
    assert!((berlin.lat - 52.5).abs() < 1.0);
    assert!((berlin.lon - 13.4).abs() < 1.0);
}

#[test]
fn utc_and_unknown_zones_have_no_location() {
    let table = table();
    assert_eq!(location_of(&table, Some("UTC")), None);
    assert_eq!(location_of(&table, Some("Mars/Olympus_Mons")), None);
    assert_eq!(location_of(&table, None), None);
}

#[test]
fn a_listed_zone_has_a_location() {
    assert_eq!(
        location_of(&table(), Some("Europe/Berlin")),
        table().lookup("Europe/Berlin")
    );
}

#[test]
fn a_malformed_table_is_an_error() {
    let error = TimezoneCoordinates::from_json("[1, 2]").expect_err("the table is malformed");
    assert!(error.to_string().contains("time zone table"));
}

#[test]
fn the_system_lookup_never_panics_and_agrees_with_the_zone_name() {
    let table = table();
    let expected = system_time_zone().and_then(|zone| table.lookup(&zone));
    assert_eq!(system_location(&table), expected);
}

#[test]
fn the_table_comes_out_of_the_mascot_set() {
    let table = TimezoneCoordinates::of(&dir_store());
    assert!(table.lookup("Europe/Berlin").is_some());
}

#[test]
fn a_set_without_a_readable_table_gives_an_empty_one_and_a_warning() {
    for content in [None, Some("nope")] {
        let set = tempfile::tempdir().expect("tempdir");
        if let Some(content) = content {
            std::fs::write(set.path().join(FILE), content).expect("write the table");
        }
        let store = MascotStore::open(set.path()).expect("the directory opens");
        let records = logged_during(|| {
            assert!(
                TimezoneCoordinates::of(&store)
                    .lookup("Europe/Berlin")
                    .is_none()
            );
        });
        assert_eq!(records.len(), 1, "{records:?}");
        assert_eq!(records[0].level, log::Level::Warn);
    }
}
