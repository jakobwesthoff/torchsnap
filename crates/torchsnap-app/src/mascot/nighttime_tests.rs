// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::services::location::{TimezoneCoordinates, location_of};
use jiff::civil::date;
use jiff::tz::offset;

const TABLE_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/mascot/timezone-coordinates.json"
));

fn table() -> TimezoneCoordinates {
    TimezoneCoordinates::from_json(TABLE_JSON).expect("the shipped table parses")
}

/// A local wall-clock time in a zone of the given UTC offset in hours.
fn at(offset_hours: i8, month: i8, day: i8, hour: i8, minute: i8) -> ZonedDateTime {
    date(2026, month, day)
        .at(hour, minute, 0, 0)
        .to_zoned_datetime(offset(offset_hours).to_time_zone())
        .expect("a fixed offset has every time")
}

fn state(now: &ZonedDateTime, zone: &str) -> (bool, bool) {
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
