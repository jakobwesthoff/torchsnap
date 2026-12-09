// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use chrono::TimeZone;

#[test]
fn a_broken_table_names_the_parse_step() {
    let error = TimezoneCoordinates::from_json("[]").expect_err("an array is no table");
    assert_eq!(error.to_string(), "parse the time zone table");
}

const TABLE_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/mascot/timezone-coordinates.json"
));

fn table() -> TimezoneCoordinates {
    TimezoneCoordinates::from_json(TABLE_JSON).expect("the shipped table parses")
}

/// A local wall-clock time in a zone of the given UTC offset in hours.
fn at(offset_hours: i32, month: u32, day: u32, hour: u32, minute: u32) -> DateTime<FixedOffset> {
    FixedOffset::east_opt(offset_hours * 3600)
        .expect("the offset is within a day")
        .with_ymd_and_hms(2026, month, day, hour, minute, 0)
        .unwrap()
}

fn state(now: &DateTime<FixedOffset>, zone: &str) -> (bool, bool) {
    let location = location_of(&table(), Some(zone));
    assert!(location.is_some(), "{zone} is in the table");
    (is_nighttime(now, location), is_twilight(now, location))
}

// Berlin (52.5 N) on the June solstice: sunset about 21:31, civil dusk
// about 22:22, civil dawn about 03:52, sunrise about 04:42 (CEST). On
// the December solstice: sunset about 15:56, civil dusk about 16:38.
#[test]
fn berlin_tells_day_twilight_and_night_apart_on_a_summer_evening() {
    let zone = "Europe/Berlin";
    let expected = [
        (at(2, 6, 21, 12, 0), false, false),
        (at(2, 6, 21, 21, 0), false, false),
        (at(2, 6, 21, 21, 55), false, true),
        (at(2, 6, 21, 23, 0), true, false),
        (at(2, 6, 21, 1, 0), true, false),
        (at(2, 6, 21, 4, 15), false, true),
        (at(2, 6, 21, 5, 30), false, false),
    ];
    for (now, night, twilight) in expected {
        assert_eq!(state(&now, zone), (night, twilight), "{now}");
    }
}

#[test]
fn berlin_is_already_night_at_half_past_five_on_a_winter_evening() {
    assert!(state(&at(1, 12, 21, 17, 30), "Europe/Berlin").0);
    assert!(!state(&at(2, 6, 21, 17, 30), "Europe/Berlin").0);
}

#[test]
fn berlin_is_twilight_shortly_after_a_winter_sunset() {
    assert_eq!(
        state(&at(1, 12, 21, 16, 15), "Europe/Berlin"),
        (false, true)
    );
}

#[test]
fn the_southern_hemisphere_follows_the_local_season() {
    // Sydney (33.9 S): June is winter, so 18:30 is dark while the
    // December evening is still light.
    assert!(state(&at(10, 6, 21, 18, 30), "Australia/Sydney").0);
    assert!(!state(&at(11, 12, 21, 18, 30), "Australia/Sydney").0);
}

#[test]
fn the_midnight_sun_has_neither_night_nor_twilight() {
    assert_eq!(
        state(&at(2, 6, 21, 0, 30), "Arctic/Longyearbyen"),
        (false, false)
    );
}

#[test]
fn the_polar_night_is_dark_at_noon_without_twilight() {
    assert_eq!(
        state(&at(1, 12, 21, 12, 0), "Arctic/Longyearbyen"),
        (true, false)
    );
}

#[test]
fn a_zone_without_coordinates_uses_night_from_19_to_06() {
    assert!(!is_nighttime(&at(0, 6, 21, 18, 59), None));
    assert!(is_nighttime(&at(0, 6, 21, 19, 0), None));
    assert!(is_nighttime(&at(0, 6, 21, 5, 59), None));
    assert!(!is_nighttime(&at(0, 6, 21, 6, 0), None));
}

#[test]
fn a_zone_without_coordinates_has_35_minutes_of_twilight_on_the_day_side() {
    assert!(!is_twilight(&at(0, 6, 21, 18, 24), None));
    assert!(is_twilight(&at(0, 6, 21, 18, 25), None));
    assert!(!is_twilight(&at(0, 6, 21, 19, 0), None));
    assert!(is_twilight(&at(0, 6, 21, 6, 0), None));
    assert!(is_twilight(&at(0, 6, 21, 6, 34), None));
    assert!(!is_twilight(&at(0, 6, 21, 6, 35), None));
}

// =========================================================
// Time zone lookup
// =========================================================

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
