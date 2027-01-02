// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Roughly where the user is, from the name of the system's time zone.
//!
//! The table is `timezone-coordinates.json` of the mascot set, one point
//! per IANA zone. Nothing asks the system for a location.

use std::collections::HashMap;

use anyhow::{Context, Result};
use torchsnap_platform::MascotStore;

const FILE: &str = "timezone-coordinates.json";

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
    /// The table of `store`. One that cannot be read is empty, so that no
    /// zone has a location.
    pub fn of(store: &MascotStore) -> Self {
        Self::read(store).unwrap_or_else(|error| {
            log::warn!(reason:% = format_args!("{error:#}"); "Could not read the locations of the time zones: {error:#}");
            Self::default()
        })
    }

    fn read(store: &MascotStore) -> Result<Self> {
        let json = store.read(FILE).with_context(|| format!("read {FILE}"))?;
        let json = std::str::from_utf8(&json).with_context(|| format!("decode {FILE} as UTF-8"))?;
        Self::from_json(json)
    }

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
/// unknown or not in the table.
pub fn system_location(table: &TimezoneCoordinates) -> Option<Coordinates> {
    location_of(table, system_time_zone().as_deref())
}

/// Looks `zone` up; a missing zone name is a missing location.
pub fn location_of(table: &TimezoneCoordinates, zone: Option<&str>) -> Option<Coordinates> {
    zone.and_then(|zone| table.lookup(zone))
}

#[cfg(test)]
#[path = "location_tests.rs"]
mod tests;
