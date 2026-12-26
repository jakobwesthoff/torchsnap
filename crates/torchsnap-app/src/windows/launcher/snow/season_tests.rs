// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use chrono::TimeZone;

use super::*;

const NORTH: Coordinates = Coordinates {
    lat: 52.5,
    lon: 13.4,
};
const SOUTH: Coordinates = Coordinates {
    lat: -33.9,
    lon: 151.2,
};

fn at(month: u32, day: u32, hour: u32) -> DateTime<FixedOffset> {
    FixedOffset::east_opt(3600)
        .expect("the offset is within a day")
        .with_ymd_and_hms(2027, month, day, hour, 59, 59)
        .unwrap()
}

#[test]
fn northern_winter_runs_from_december_to_the_end_of_february() {
    for place in [Some(NORTH), None] {
        assert!(!is_winter(&at(11, 30, 23), place));
        assert!(is_winter(&at(12, 1, 0), place));
        assert!(is_winter(&at(1, 15, 12), place));
        assert!(is_winter(&at(2, 28, 23), place));
        assert!(!is_winter(&at(3, 1, 0), place));
        assert!(!is_winter(&at(7, 1, 12), place));
    }
}

#[test]
fn southern_winter_runs_from_june_to_the_end_of_august() {
    assert!(!is_winter(&at(5, 31, 23), Some(SOUTH)));
    assert!(is_winter(&at(6, 1, 0), Some(SOUTH)));
    assert!(is_winter(&at(8, 31, 23), Some(SOUTH)));
    assert!(!is_winter(&at(9, 1, 0), Some(SOUTH)));
    assert!(!is_winter(&at(12, 24, 12), Some(SOUTH)));
}
