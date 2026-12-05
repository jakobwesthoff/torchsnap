// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Whether it is dark outside, from civil twilight at the user's
//! approximate location.
//!
//! The location comes from the IANA time zone name through the
//! coordinate table `assets/mascot/timezone-coordinates.json`. Three states
//! of the sky are told apart: daylight, twilight (the sun between the
//! horizon and 6 degrees below it) and night (below that). A zone without
//! coordinates, such as `UTC`, falls back to fixed windows: night from
//! 19:00 to 06:00 and 35 minutes of twilight on the day side of each
//! boundary.
//!
//! Everything is a pure function of the instant, its UTC offset and the
//! location handed in.

use std::collections::HashMap;

use anyhow::{Context, Result};
use chrono::{DateTime, FixedOffset, Timelike};

use super::astronomy::{
    CIVIL_TWILIGHT_ALTITUDE, HourAngle, SUNSET_ALTITUDE, sun_altitude_hour_angle,
};

// =========================================================
// Time zone to coordinates
// =========================================================

/// Latitude and longitude in degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coordinates {
    pub lat: f64,
    pub lon: f64,
}

/// The table of `timezone-coordinates.json`: one point per IANA zone.
#[derive(Debug, Clone, Default)]
pub struct TimezoneCoordinates(HashMap<String, Coordinates>);

impl TimezoneCoordinates {
    /// Parses the JSON file, an object of `"Zone/Name": [lat, lon]`.
    pub fn from_json(json: &str) -> Result<Self> {
        let raw: HashMap<String, [f64; 2]> =
            serde_json::from_str(json).context("parse the time zone table")?;
        Ok(Self(
            raw.into_iter()
                .map(|(zone, [lat, lon])| (zone, Coordinates { lat, lon }))
                .collect(),
        ))
    }

    /// The point of a zone, `None` for zones outside the table (`UTC`,
    /// `GMT`, anything unknown).
    pub fn lookup(&self, zone: &str) -> Option<Coordinates> {
        self.0.get(zone).copied()
    }
}

/// The IANA name of the system time zone, `None` when the system does
/// not tell.
pub fn system_time_zone() -> Option<String> {
    iana_time_zone::get_timezone().ok()
}

/// The location of the system time zone, `None` when the zone is
/// unknown or not in the table; callers then get the fixed windows.
pub fn system_location(table: &TimezoneCoordinates) -> Option<Coordinates> {
    location_of(table, system_time_zone().as_deref())
}

/// Looks `zone` up; a missing zone name is a missing location.
pub fn location_of(table: &TimezoneCoordinates, zone: Option<&str>) -> Option<Coordinates> {
    zone.and_then(|zone| table.lookup(zone))
}

// =========================================================
// Fallback: fixed time windows
// =========================================================

const FALLBACK_NIGHT_START: u32 = 19;
const FALLBACK_NIGHT_END: u32 = 6;
const FALLBACK_TWILIGHT_MINUTES: u32 = 35;

fn is_nighttime_fallback(now: &DateTime<FixedOffset>) -> bool {
    let hour = now.hour();
    !(FALLBACK_NIGHT_END..FALLBACK_NIGHT_START).contains(&hour)
}

fn is_twilight_fallback(now: &DateTime<FixedOffset>) -> bool {
    let minutes = now.hour() * 60 + now.minute();
    let evening_start = FALLBACK_NIGHT_START * 60 - FALLBACK_TWILIGHT_MINUTES;
    let morning_end = FALLBACK_NIGHT_END * 60 + FALLBACK_TWILIGHT_MINUTES;
    (evening_start..FALLBACK_NIGHT_START * 60).contains(&minutes)
        || (FALLBACK_NIGHT_END * 60..morning_end).contains(&minutes)
}

// =========================================================
// Solar time
// =========================================================

/// Solar noon in local clock hours. The longitude term places the
/// observer inside their zone: a city on the western edge sees solar
/// noon about half an hour after one on the eastern edge. The equation
/// of time is left out; it costs up to a quarter of an hour, which the
/// mascot does not need.
fn solar_noon_local(now: &DateTime<FixedOffset>, lon: f64) -> f64 {
    let tz_offset_hours = f64::from(now.offset().local_minus_utc()) / 3600.0;
    12.0 - lon / 15.0 + tz_offset_hours
}

/// The local time of day as fractional hours, 19.5 for 19:30.
fn fractional_hour(now: &DateTime<FixedOffset>) -> f64 {
    f64::from(now.hour()) + f64::from(now.minute()) / 60.0
}

// =========================================================
// Public checks
// =========================================================

/// True once the sun is below -6 degrees at `location`. Without a
/// location, true from 19:00 to 06:00 local time.
pub fn is_nighttime(now: &DateTime<FixedOffset>, location: Option<Coordinates>) -> bool {
    let Some(Coordinates { lat, lon }) = location else {
        return is_nighttime_fallback(now);
    };

    match sun_altitude_hour_angle(now.timestamp_millis(), lat, CIVIL_TWILIGHT_ALTITUDE) {
        // Polar day or polar night: the sun never crosses -6 degrees.
        HourAngle::AlwaysAbove => false,
        HourAngle::AlwaysBelow => true,
        HourAngle::Hours(ha) => {
            let noon = solar_noon_local(now, lon);
            let hour = fractional_hour(now);
            hour >= noon + ha || hour < noon - ha
        }
    }
}

/// True during civil twilight: the sun between the horizon (-0.833
/// degrees) and -6 degrees. Without a location, 35 minutes on the day
/// side of each fallback night boundary.
pub fn is_twilight(now: &DateTime<FixedOffset>, location: Option<Coordinates>) -> bool {
    let Some(Coordinates { lat, lon }) = location else {
        return is_twilight_fallback(now);
    };

    let millis = now.timestamp_millis();
    let (HourAngle::Hours(ha_sunset), HourAngle::Hours(ha_twilight)) = (
        sun_altitude_hour_angle(millis, lat, SUNSET_ALTITUDE),
        sun_altitude_hour_angle(millis, lat, CIVIL_TWILIGHT_ALTITUDE),
    ) else {
        // A threshold the sun never crosses leaves no twilight period.
        return false;
    };

    let noon = solar_noon_local(now, lon);
    let hour = fractional_hour(now);

    let evening = hour >= noon + ha_sunset && hour < noon + ha_twilight;
    let morning = hour >= noon - ha_twilight && hour < noon - ha_sunset;
    evening || morning
}

#[cfg(test)]
mod tests {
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
    fn at(
        offset_hours: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
    ) -> DateTime<FixedOffset> {
        FixedOffset::east_opt(offset_hours * 3600)
            .unwrap()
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
        let error = TimezoneCoordinates::from_json("[1, 2]").unwrap_err();
        assert!(error.to_string().contains("time zone table"));
    }

    #[test]
    fn the_system_lookup_never_panics_and_agrees_with_the_zone_name() {
        let table = table();
        let expected = system_time_zone().and_then(|zone| table.lookup(&zone));
        assert_eq!(system_location(&table), expected);
    }
}
