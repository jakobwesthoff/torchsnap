// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The mascot export read into memory, and the draw over it.
//!
//! The export is `mascots.json`, `mascot-groups.json` and
//! `timezone-coordinates.json` in the mascot store, plus
//! `occasions.json`, which ships inside the binary because it is code-side
//! configuration of the draw (it names the conditions of
//! `torchsnap_core::mascot::conditions`). The draw itself is core's
//! `draw_mascot`: this module supplies its data, the clock and the
//! system's time zone.

use std::collections::BTreeMap;

use anyhow::{Context as _, Result};
use chrono::{DateTime, FixedOffset};
use torchsnap_core::mascot::conditions::{ConditionContext, holds};
use torchsnap_core::mascot::nighttime::{TimezoneCoordinates, system_location};
use torchsnap_core::mascot::pools::{
    self, GroupInfo, MascotInfo as PoolInfo, ORIGINAL_MASCOT, build_mascot_pools, facts_of,
};
use torchsnap_core::mascot::selection::{DrawInput, MascotDraw, MascotFacts, MascotPools};
use torchsnap_platform::MascotStore;

use crate::shared::launcher_parts::mascot::MascotInfo;

/// The occasions in their priority order, named after the conditions of
/// core's registry.
const OCCASIONS_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/mascot/occasions.json"
));

/// The plain Snappy: shown with `random_mascots` off and the fallback
/// whenever a variant is missing.
pub const ORIGINAL: &str = ORIGINAL_MASCOT;

pub struct MascotData {
    /// Every variant with what the launcher reads about it.
    infos: BTreeMap<String, MascotInfo>,
    facts: BTreeMap<String, MascotFacts>,
    pools: MascotPools,
    time_zones: TimezoneCoordinates,
}

impl MascotData {
    pub fn load(store: &MascotStore) -> Result<Self> {
        let read = |file: &str| {
            let bytes = store.read(file).with_context(|| format!("read {file}"))?;
            String::from_utf8(bytes.into_owned()).with_context(|| format!("decode {file} as UTF-8"))
        };
        Self::from_json(
            &read("mascots.json")?,
            &read("mascot-groups.json")?,
            OCCASIONS_JSON,
            &read("timezone-coordinates.json")?,
        )
    }

    pub fn from_json(
        mascots: &str,
        groups: &str,
        occasions: &str,
        time_zones: &str,
    ) -> Result<Self> {
        let infos: BTreeMap<String, MascotInfo> =
            serde_json::from_str(mascots).context("parse the mascot data")?;
        let groups = pools::parse_groups(groups).context("parse the mascot groups")?;
        let occasions = pools::parse_occasions(occasions).context("parse the mascot occasions")?;
        Self::new(infos, &groups, &occasions, time_zones)
    }

    fn new(
        infos: BTreeMap<String, MascotInfo>,
        groups: &BTreeMap<String, GroupInfo>,
        occasions: &[pools::Occasion],
        time_zones: &str,
    ) -> Result<Self> {
        let pool_data: BTreeMap<String, PoolInfo> = infos
            .iter()
            .map(|(variant, info)| {
                (
                    variant.clone(),
                    PoolInfo {
                        nsfw: info.nsfw,
                        character: info.character.clone(),
                        group: info.group.clone(),
                        occasions: info.occasions.clone(),
                    },
                )
            })
            .collect();
        Ok(Self {
            facts: facts_of(&pool_data),
            pools: build_mascot_pools(&pool_data, groups, occasions),
            time_zones: TimezoneCoordinates::from_json(time_zones)
                .context("parse the time zone coordinates")?,
            infos,
        })
    }

    pub fn info(&self, variant: &str) -> Option<&MascotInfo> {
        self.infos.get(variant)
    }

    /// Every variant of the export.
    #[cfg(test)]
    pub fn variants(&self) -> impl Iterator<Item = (&String, &MascotInfo)> {
        self.infos.iter()
    }

    /// The character of `variant`; a variant outside the export is its
    /// own character, as in the draw.
    pub fn character_of<'a>(&'a self, variant: &'a str) -> &'a str {
        self.infos
            .get(variant)
            .map_or(variant, |info| info.character.as_str())
    }

    /// Whether `variant` may be on screen under the NSFW setting.
    pub fn is_allowed(&self, variant: &str, allow_nsfw: bool) -> bool {
        allow_nsfw || !self.infos.get(variant).is_some_and(|info| info.nsfw)
    }

    /// Draws the next variant at `now` in the system's time zone. The
    /// caller logs the draw with `log_draw` once the image is decoded.
    /// `recent` holds the characters shown lately, newest first, and
    /// `random` returns numbers in `[0, 1)`.
    pub fn draw(
        &self,
        now: DateTime<FixedOffset>,
        allow_nsfw: bool,
        recent: &[String],
        random: &mut dyn FnMut() -> f64,
    ) -> MascotDraw {
        let context = ConditionContext {
            now,
            location: system_location(&self.time_zones),
        };
        torchsnap_core::mascot::selection::draw_mascot(DrawInput {
            pools: &self.pools,
            mascots: &self.facts,
            holds: &|name| holds(name, &context),
            now,
            allow_nsfw,
            recent,
            random,
        })
    }
}

/// Writes the draw as one debug record, so the developer console shows
/// why the launcher wears this costume: the pool and its share, the
/// conditions that held and the characters left out as recently shown.
pub(super) fn log_draw(draw: &MascotDraw, recent: &[String], decode_ms: f64) {
    let share = draw
        .shares
        .iter()
        .find(|share| share.pool == draw.pool)
        .map_or(0.0, |share| share.share);
    log::debug!(
        target: "torchsnap_app::mascot",
        time = draw.now.to_rfc3339().as_str(),
        pool = draw.pool.as_str(),
        share = share,
        character = draw.character.as_str(),
        variant = draw.variant.as_str(),
        occasions = draw.conditions_held.join(", ").as_str(),
        recent = recent.join(", ").as_str(),
        excluded = draw.excluded,
        decode_ms = decode_ms;
        "drew mascot {}",
        draw.variant
    );
}

#[cfg(test)]
#[path = "mascot_data_tests.rs"]
mod tests;
