// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Mascot data and the pools the draw picks from.
//!
//! The mascots come from `mascots.json` and their groups from
//! `mascot-groups.json`, both written by the export of the mascot set.
//! The pools are built from each mascot's `group` and `occasions` and
//! the entries of `occasions.json`: every group that is not seasonal
//! joins the all-year pool, and an occasion's pool holds its seasonal
//! group plus every mascot that names the occasion. NSFW mascots sit in
//! the pools like the others and the draw leaves them out while the user
//! has them turned off.

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use serde::Deserialize;

use super::selection::{MascotFacts, MascotPools, OccasionPool};

/// The plain Snappy without a costume. It is never hidden and always in
/// the all-year pool, so that pool is never empty.
pub const ORIGINAL_MASCOT: &str = "original";

/// The fields of a `mascots.json` entry that the draw reads.
#[derive(Debug, Clone, Deserialize)]
pub struct MascotInfo {
    pub nsfw: bool,
    /// The key of one of the character's variants.
    pub character: String,
    /// Theme group, such as `SciFi` or `Halloween`.
    pub group: String,
    /// Seasonal groups whose occasion the mascot joins besides its own
    /// group.
    pub occasions: Vec<String>,
}

/// The field of a `mascot-groups.json` entry that the draw reads.
#[derive(Debug, Clone, Deserialize)]
pub struct GroupInfo {
    /// A seasonal group's mascots show only on its occasion.
    pub seasonal: bool,
}

/// An entry of `occasions.json`; the file's order is the priority.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Occasion {
    /// The seasonal group whose mascots show on the occasion.
    pub group: String,
    /// A name from the registry in `conditions.rs`.
    pub condition: String,
    /// Whole percent, 1 to 100, of the launches still left.
    pub share: u32,
}

#[derive(Deserialize)]
struct OccasionsFile {
    occasions: Vec<Occasion>,
}

pub fn parse_mascots(json: &str) -> Result<BTreeMap<String, MascotInfo>> {
    serde_json::from_str(json).context("parse the mascot data")
}

pub fn parse_groups(json: &str) -> Result<BTreeMap<String, GroupInfo>> {
    serde_json::from_str(json).context("parse the mascot groups")
}

pub fn parse_occasions(json: &str) -> Result<Vec<Occasion>> {
    let file: OccasionsFile = serde_json::from_str(json).context("parse the occasions")?;
    Ok(file.occasions)
}

/// The draw's view of the mascot data.
pub fn facts_of(data: &BTreeMap<String, MascotInfo>) -> BTreeMap<String, MascotFacts> {
    data.iter()
        .map(|(key, info)| {
            (
                key.clone(),
                MascotFacts {
                    character: info.character.clone(),
                    nsfw: info.nsfw,
                },
            )
        })
        .collect()
}

/// Builds the pools the draw picks from. A variant whose group `groups`
/// does not know joins the all-year pool. `original` is added to the
/// all-year pool even when `data` lacks it, so leaving a group out of
/// `data` can never hide it.
pub fn build_mascot_pools(
    data: &BTreeMap<String, MascotInfo>,
    groups: &BTreeMap<String, GroupInfo>,
    occasions: &[Occasion],
) -> MascotPools {
    let is_seasonal = |group: &str| groups.get(group).is_some_and(|info| info.seasonal);

    // BTreeMap iterates in key order, which the pools keep.
    let mut all_year: Vec<String> = data
        .iter()
        .filter(|(key, info)| !is_seasonal(&info.group) && key.as_str() != ORIGINAL_MASCOT)
        .map(|(key, _)| key.clone())
        .collect();
    all_year.push(ORIGINAL_MASCOT.to_owned());
    all_year.sort();

    MascotPools {
        all_year,
        occasions: occasions
            .iter()
            .map(|occasion| OccasionPool {
                group: occasion.group.clone(),
                condition: occasion.condition.clone(),
                share: occasion.share,
                variants: data
                    .iter()
                    .filter(|(_, info)| {
                        info.group == occasion.group || info.occasions.contains(&occasion.group)
                    })
                    .map(|(key, _)| key.clone())
                    .collect(),
            })
            .collect(),
    }
}

#[cfg(test)]
#[path = "pools_tests.rs"]
mod tests;
