// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The mascot export read into memory, and the draw over it.
//!
//! The export is `mascots.json`, `mascot-groups.json` and
//! `timezone-coordinates.json` in the derived directory, plus
//! `occasions.json`, which ships inside the binary because it is code-side
//! configuration of the draw (it names the conditions of
//! `torchsnap_core::mascot::conditions`). The draw itself is core's
//! `draw_mascot`: this module supplies its data, the clock and the
//! system's time zone.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use chrono::{DateTime, FixedOffset};
use torchsnap_core::mascot::conditions::{ConditionContext, holds};
use torchsnap_core::mascot::nighttime::{TimezoneCoordinates, system_location};
use torchsnap_core::mascot::pools::{
    self, GroupInfo, MascotInfo as PoolInfo, ORIGINAL_MASCOT, build_mascot_pools, facts_of,
};
use torchsnap_core::mascot::selection::{DrawInput, MascotDraw, MascotFacts, MascotPools};

use crate::shared::launcher_parts::mascot::MascotInfo;

/// The occasions in their priority order, named after the conditions of
/// core's registry.
const OCCASIONS_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../src/mascot/occasions.json"
));

/// The plain Snappy: shown with `randomMascots` off and the fallback
/// whenever a variant is missing.
pub const ORIGINAL: &str = ORIGINAL_MASCOT;

/// The two directories of the mascot export.
///
/// TODO: replace by F2b's `mascot::MascotDirs::from_resources` once F2b is
/// merged; the fields are the same.
#[derive(Debug, Clone)]
pub struct MascotDirs {
    pub images: PathBuf,
    pub derived: PathBuf,
}

impl MascotDirs {
    /// The export as the checkout keeps it.
    pub fn from_repo_root(root: &Path) -> Self {
        Self {
            images: root.join("public/images/mascot"),
            derived: root.join("src/derived"),
        }
    }
}

pub struct MascotData {
    /// Every variant with what the launcher reads about it.
    infos: BTreeMap<String, MascotInfo>,
    facts: BTreeMap<String, MascotFacts>,
    pools: MascotPools,
    time_zones: TimezoneCoordinates,
}

impl MascotData {
    pub fn load(derived_dir: &Path) -> Result<Self> {
        let read = |file: &str| {
            std::fs::read_to_string(derived_dir.join(file))
                .with_context(|| format!("while attempting to read {file}"))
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
            serde_json::from_str(mascots).context("while attempting to parse the mascot data")?;
        let groups = pools::parse_groups(groups)?;
        let occasions = pools::parse_occasions(occasions)?;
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
            time_zones: TimezoneCoordinates::from_json(time_zones)?,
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

    /// Draws the next variant at `now` in the system's time zone.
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

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;
    use crate::shared::launcher_parts::mascot::{MascotMode, place};
    use crate::windows::launcher::{CARD_TOP_OFFSET, CARD_WIDTH, SHADOW_PADDING};

    fn shipped() -> MascotData {
        let dirs = MascotDirs::from_repo_root(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
        MascotData::load(&dirs.derived).expect("the checkout has the export")
    }

    fn at(month: u32, day: u32, hour: u32) -> DateTime<FixedOffset> {
        FixedOffset::east_opt(0)
            .expect("a zero offset is valid")
            .with_ymd_and_hms(2026, month, day, hour, 0, 0)
            .single()
            .expect("the date exists")
    }

    #[test]
    fn a_draw_on_christmas_can_pick_a_christmas_costume() {
        let data = shipped();
        // A first number under the occasion's share takes the occasion's
        // pool, the second and third pick character and variant.
        let mut randoms = [0.0, 0.0, 0.0].into_iter();
        let draw = data.draw(at(12, 24, 12), true, &[], &mut || {
            randoms.next().unwrap_or(0.0)
        });
        assert_eq!(draw.pool, "Christmas");
        assert_eq!(
            data.info(&draw.variant).map(|info| info.group.as_str()),
            Some("Christmas")
        );
    }

    #[test]
    fn a_draw_in_midsummer_stays_in_the_all_year_pool() {
        let data = shipped();
        let draw = data.draw(at(7, 10, 13), true, &[], &mut || 0.0);
        assert_eq!(draw.pool, "all-year");
    }

    #[test]
    fn nsfw_variants_are_not_allowed_when_the_setting_is_off() {
        let data = shipped();
        let nsfw = data
            .variants()
            .find(|(_, info)| info.nsfw)
            .map(|(variant, _)| variant.clone())
            .expect("the export has an NSFW variant");
        assert!(!data.is_allowed(&nsfw, false));
        assert!(data.is_allowed(&nsfw, true));
        assert!(data.is_allowed(ORIGINAL, false));
    }

    #[test]
    fn no_draw_with_nsfw_off_returns_an_nsfw_variant() {
        let data = shipped();
        for month in [1, 4, 7, 10, 12] {
            for step in 0..40 {
                let mut value = f64::from(step) / 40.0;
                let draw = data.draw(at(month, 25, 22), false, &[], &mut || {
                    value = (value + 0.37) % 1.0;
                    value
                });
                assert!(data.is_allowed(&draw.variant, false), "{}", draw.variant);
            }
        }
    }

    #[test]
    fn the_window_holds_every_mascot_in_both_modes() {
        let data = shipped();
        for (variant, info) in data.variants() {
            for mode in [MascotMode::Center, MascotMode::Sidekick] {
                let placement = place(mode, Some(info), CARD_WIDTH);
                assert!(
                    placement.top >= -CARD_TOP_OFFSET - 1e-3,
                    "{variant} {mode:?} pokes out above the window"
                );
                assert!(
                    placement.left >= -SHADOW_PADDING - 1e-3
                        && placement.left + placement.size <= CARD_WIDTH + SHADOW_PADDING + 1e-3,
                    "{variant} {mode:?} pokes out at the side"
                );
            }
        }
    }
}
