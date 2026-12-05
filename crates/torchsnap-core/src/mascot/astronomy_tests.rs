// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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
