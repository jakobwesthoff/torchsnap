// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use jiff::civil::date;
use jiff::tz::offset;

use super::*;

const NORTH: Coordinates = Coordinates {
    lat: 52.5,
    lon: 13.4,
};
const SOUTH: Coordinates = Coordinates {
    lat: -33.9,
    lon: 151.2,
};

fn at(month: i8, day: i8, hour: i8) -> ZonedDateTime {
    date(2027, month, day)
        .at(hour, 59, 59, 0)
        .to_zoned_datetime(offset(1).to_time_zone())
        .expect("a fixed offset has every time")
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
