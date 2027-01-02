// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! When it is winter.

use jiff::ZonedDateTime;

use crate::services::location::Coordinates;

/// December and January, or June and July south of the equator, by the
/// local date. An unknown place counts as north.
pub fn is_winter(now: &ZonedDateTime, place: Option<Coordinates>) -> bool {
    let south = place.is_some_and(|place| place.lat < 0.0);
    let months = if south { [6, 7] } else { [12, 1] };
    months.contains(&now.month())
}

#[cfg(test)]
#[path = "season_tests.rs"]
mod tests;
