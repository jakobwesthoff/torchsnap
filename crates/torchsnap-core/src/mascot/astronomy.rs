// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Low-precision solar and coordinate formulas after Jean Meeus,
//! *Astronomical Algorithms*. They are good to a few hours in the
//! current century, which is enough to decide whether a mascot
//! occasion holds and whether it is dark outside.
//!
//! The functions work on the instant alone (milliseconds since the Unix
//! epoch), never on a local clock.

use std::f64::consts::PI;

/// Degrees to radians.
pub const RAD: f64 = PI / 180.0;

const MS_PER_DAY: f64 = 86_400_000.0;

/// Julian date of the Unix epoch.
const J1970: f64 = 2_440_588.0;

/// Julian date of the J2000.0 epoch.
const J2000: f64 = 2_451_545.0;

const OBLIQUITY: f64 = RAD * 23.4397;

/// Sun altitude at sunrise and sunset, including atmospheric refraction.
pub const SUNSET_ALTITUDE: f64 = RAD * -0.833;

/// Sun altitude at the edge of civil twilight.
pub const CIVIL_TWILIGHT_ALTITUDE: f64 = RAD * -6.0;

/// Days since J2000.0 of an instant given in milliseconds since the
/// Unix epoch.
pub fn to_days(epoch_millis: i64) -> f64 {
    epoch_millis as f64 / MS_PER_DAY - 0.5 + J1970 - J2000
}

/// Declination from ecliptic longitude and latitude, in radians.
pub fn declination(l: f64, b: f64) -> f64 {
    (b.sin() * OBLIQUITY.cos() + b.cos() * OBLIQUITY.sin() * l.sin()).asin()
}

/// Right ascension from ecliptic longitude and latitude, in radians.
pub fn right_ascension(l: f64, b: f64) -> f64 {
    (l.sin() * OBLIQUITY.cos() - b.tan() * OBLIQUITY.sin()).atan2(l.cos())
}

fn solar_mean_anomaly(d: f64) -> f64 {
    RAD * (357.5291 + 0.98560028 * d)
}

fn ecliptic_longitude(m: f64) -> f64 {
    let c = RAD * (1.9148 * m.sin() + 0.02 * (2.0 * m).sin() + 0.0003 * (3.0 * m).sin());
    let p = RAD * 102.9372;
    m + c + p + PI
}

/// Declination and right ascension of the sun on day `d` since J2000.0.
pub fn sun_coords(d: f64) -> SunCoords {
    let l = ecliptic_longitude(solar_mean_anomaly(d));
    SunCoords {
        dec: declination(l, 0.0),
        ra: right_ascension(l, 0.0),
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SunCoords {
    pub dec: f64,
    pub ra: f64,
}

/// What the sun does with an altitude threshold on a given day.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HourAngle {
    /// The sun crosses the threshold, this many hours before and after
    /// solar noon.
    Hours(f64),
    /// The sun stays above the threshold all day (midnight sun).
    AlwaysAbove,
    /// The sun stays below the threshold all day (polar night).
    AlwaysBelow,
}

/// The offset from solar noon, in hours, at which the sun crosses
/// `altitude` at latitude `lat_deg` on the day of the instant. Sunset is
/// solar noon plus the angle, sunrise solar noon minus it.
pub fn sun_altitude_hour_angle(epoch_millis: i64, lat_deg: f64, altitude: f64) -> HourAngle {
    let dec = sun_coords(to_days(epoch_millis)).dec;
    let lat = lat_deg * RAD;
    let cos_h = (altitude.sin() - lat.sin() * dec.sin()) / (lat.cos() * dec.cos());

    if cos_h < -1.0 {
        HourAngle::AlwaysAbove
    } else if cos_h > 1.0 {
        HourAngle::AlwaysBelow
    } else {
        // pi radians are 12 hours.
        HourAngle::Hours(cos_h.acos() * (12.0 / PI))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_unix_epoch_is_half_a_day_before_j2000_noon_offset() {
        // 2000-01-01T12:00:00Z is day 0.
        assert!(to_days(946_728_000_000).abs() < 1e-9);
    }

    #[test]
    fn berlin_has_a_finite_hour_angle_in_june_and_the_pole_does_not() {
        // 2026-06-21T12:00:00Z
        let solstice = 1_782_043_200_000;
        assert!(matches!(
            sun_altitude_hour_angle(solstice, 52.5, SUNSET_ALTITUDE),
            HourAngle::Hours(_)
        ));
        assert_eq!(
            sun_altitude_hour_angle(solstice, 78.0, SUNSET_ALTITUDE),
            HourAngle::AlwaysAbove
        );
        assert_eq!(
            sun_altitude_hour_angle(solstice, -85.0, SUNSET_ALTITUDE),
            HourAngle::AlwaysBelow
        );
    }
}
