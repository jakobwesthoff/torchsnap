// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Lunar phase and the distance to the nearest full moon, from the
//! low-precision Meeus formulas for the sun and the moon.

use std::f64::consts::PI;

use super::astronomy::{RAD, declination, right_ascension, sun_coords, to_days};

/// Mean synodic month in days.
const SYNODIC_MONTH: f64 = 29.53059;

/// Earth to sun in kilometres.
const EARTH_SUN_DIST: f64 = 149_598_000.0;

struct MoonCoords {
    ra: f64,
    dec: f64,
    dist: f64,
}

fn moon_coords(d: f64) -> MoonCoords {
    let l_mean = RAD * (218.316 + 13.176396 * d);
    let m = RAD * (134.963 + 13.064993 * d);
    let f = RAD * (93.272 + 13.22935 * d);

    let l = l_mean + RAD * 6.289 * m.sin();
    let b = RAD * 5.128 * f.sin();
    let dist = 385_001.0 - 20_905.0 * m.cos();

    MoonCoords {
        ra: right_ascension(l, b),
        dec: declination(l, b),
        dist,
    }
}

/// The lunar phase of an instant in [0, 1): 0 is a new moon, 0.25 the
/// first quarter, 0.5 a full moon and 0.75 the last quarter.
pub fn lunar_phase(epoch_millis: i64) -> f64 {
    let d = to_days(epoch_millis);
    let s = sun_coords(d);
    let m = moon_coords(d);

    // Angular separation of sun and moon seen from the earth.
    let phi = (s.dec.sin() * m.dec.sin() + s.dec.cos() * m.dec.cos() * (s.ra - m.ra).cos()).acos();
    let inc = (EARTH_SUN_DIST * phi.sin()).atan2(m.dist - EARTH_SUN_DIST * phi.cos());

    // The sign of the angle tells a waxing from a waning moon.
    let angle = (s.dec.cos() * (s.ra - m.ra).sin())
        .atan2(s.dec.sin() * m.dec.cos() - s.dec.cos() * m.dec.sin() * (s.ra - m.ra).cos());

    0.5 + (0.5 * inc * if angle < 0.0 { -1.0 } else { 1.0 }) / PI
}

/// Whole days to the nearest full moon, rounded: 0 on the day of a full
/// moon.
pub fn full_moon_distance(epoch_millis: i64) -> u32 {
    let phase_distance = (lunar_phase(epoch_millis) - 0.5).abs();
    (phase_distance * SYNODIC_MONTH).round() as u32
}

#[cfg(test)]
#[path = "moon_tests.rs"]
mod tests;
