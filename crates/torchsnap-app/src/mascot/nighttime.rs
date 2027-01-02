// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Whether it is dark outside, from civil twilight at the user's
//! approximate location.
//!
//! Three states of the sky are told apart: daylight, twilight (the sun
//! between the horizon and 6 degrees below it) and night (below that).
//! Without a location (see `crate::services::location`) fixed windows apply: night
//! from 19:00 to 06:00 and 35 minutes of twilight on the day side of each
//! boundary.
//!
//! Everything is a pure function of the instant, its UTC offset and the
//! location handed in.

use jiff::ZonedDateTime;

use super::astronomy::{
    CIVIL_TWILIGHT_ALTITUDE, HourAngle, SUNSET_ALTITUDE, sun_altitude_hour_angle,
};
use crate::services::location::Coordinates;

// =========================================================
// Fallback: fixed time windows
// =========================================================

const FALLBACK_NIGHT_START: i32 = 19;
const FALLBACK_NIGHT_END: i32 = 6;
const FALLBACK_TWILIGHT_MINUTES: i32 = 35;

fn is_nighttime_fallback(now: &ZonedDateTime) -> bool {
    !(FALLBACK_NIGHT_END..FALLBACK_NIGHT_START).contains(&i32::from(now.hour()))
}

fn is_twilight_fallback(now: &ZonedDateTime) -> bool {
    let minutes = i32::from(now.hour()) * 60 + i32::from(now.minute());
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
fn solar_noon_local(now: &ZonedDateTime, lon: f64) -> f64 {
    let tz_offset_hours = f64::from(now.offset().seconds()) / 3600.0;
    12.0 - lon / 15.0 + tz_offset_hours
}

/// The local time of day as fractional hours, 19.5 for 19:30.
fn fractional_hour(now: &ZonedDateTime) -> f64 {
    f64::from(now.hour()) + f64::from(now.minute()) / 60.0
}

// =========================================================
// Public checks
// =========================================================

/// True once the sun is below -6 degrees at `location`. Without a
/// location, true from 19:00 to 06:00 local time.
pub fn is_nighttime(now: &ZonedDateTime, location: Option<Coordinates>) -> bool {
    let Some(Coordinates { lat, lon }) = location else {
        return is_nighttime_fallback(now);
    };

    match sun_altitude_hour_angle(
        now.timestamp().as_millisecond(),
        lat,
        CIVIL_TWILIGHT_ALTITUDE,
    ) {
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
pub fn is_twilight(now: &ZonedDateTime, location: Option<Coordinates>) -> bool {
    let Some(Coordinates { lat, lon }) = location else {
        return is_twilight_fallback(now);
    };

    let millis = now.timestamp().as_millisecond();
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
