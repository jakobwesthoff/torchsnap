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
#[path = "nighttime_tests.rs"]
mod tests;
