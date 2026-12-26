// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! When it is winter.

use chrono::{DateTime, Datelike, FixedOffset};

use crate::location::Coordinates;

/// December to February, or June to August south of the equator, by the
/// local date. An unknown place counts as north.
pub fn is_winter(now: &DateTime<FixedOffset>, place: Option<Coordinates>) -> bool {
    let south = place.is_some_and(|place| place.lat < 0.0);
    let months = if south { [6, 7, 8] } else { [12, 1, 2] };
    months.contains(&now.month())
}

#[cfg(test)]
#[path = "season_tests.rs"]
mod tests;
