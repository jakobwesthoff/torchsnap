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

/// The plain Snappy: shown with `randomMascots` off and the fallback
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
            let bytes = store
                .read(file)
                .with_context(|| format!("while attempting to read {file}"))?;
            String::from_utf8(bytes.into_owned())
                .with_context(|| format!("while attempting to decode {file} as UTF-8"))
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
        let draw = torchsnap_core::mascot::selection::draw_mascot(DrawInput {
            pools: &self.pools,
            mascots: &self.facts,
            holds: &|name| holds(name, &context),
            now,
            allow_nsfw,
            recent,
            random,
        });
        log_draw(&draw, recent);
        draw
    }
}

/// Writes the draw as one debug record, so the developer console shows
/// why the launcher wears this costume: the pool and its share, the
/// conditions that held and the characters left out as recently shown.
fn log_draw(draw: &MascotDraw, recent: &[String]) {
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
        excluded = draw.excluded;
        "drew mascot {}",
        draw.variant
    );
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;
    use crate::shared::launcher_parts::mascot::{MascotMode, place};
    use crate::test_support::mascot_set::{dir_store, pack_store};
    use crate::windows::launcher::{CARD_TOP_OFFSET, CARD_WIDTH, SHADOW_PADDING};

    fn shipped() -> MascotData {
        MascotData::load(&dir_store()).expect("the export parses")
    }

    #[test]
    fn the_data_of_the_pack_equals_the_data_of_the_directory() {
        let from_pack = MascotData::load(&pack_store()).expect("the pack parses");
        let from_dir = shipped();
        let variants = |data: &MascotData| {
            data.variants()
                .map(|(variant, info)| (variant.clone(), info.character.clone(), info.nsfw))
                .collect::<Vec<_>>()
        };
        assert_eq!(variants(&from_pack), variants(&from_dir));
        assert!(variants(&from_pack).len() > 100);
    }

    #[test]
    fn a_store_without_the_data_files_fails_to_load_and_names_the_file() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let store = MascotStore::open(tmp.path()).expect("an empty directory opens");
        let error = MascotData::load(&store).err().expect("no data to read");
        assert!(format!("{error:#}").contains("mascots.json"), "{error:#}");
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

    // =========================================================
    // The draw's log record
    // =========================================================

    /// A record of the `log` crate as the console would receive it.
    #[derive(Debug, Clone)]
    struct Captured {
        level: log::Level,
        target: String,
        message: String,
        fields: Vec<(String, String)>,
    }

    impl Captured {
        fn field(&self, key: &str) -> &str {
            self.fields
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.as_str())
                .unwrap_or_else(|| panic!("no field {key} in {:?}", self.fields))
        }
    }

    thread_local! {
        static CAPTURED: std::cell::RefCell<Vec<Captured>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    struct Pairs(Vec<(String, String)>);

    impl<'kvs> log::kv::VisitSource<'kvs> for Pairs {
        fn visit_pair(
            &mut self,
            key: log::kv::Key<'kvs>,
            value: log::kv::Value<'kvs>,
        ) -> Result<(), log::kv::Error> {
            self.0.push((key.to_string(), value.to_string()));
            Ok(())
        }
    }

    /// Keeps the app's own records per thread, so parallel tests read
    /// only what their own thread logged.
    struct CapturingLogger;

    impl log::Log for CapturingLogger {
        fn enabled(&self, metadata: &log::Metadata) -> bool {
            metadata.target().starts_with("torchsnap_app")
        }

        fn log(&self, record: &log::Record) {
            if !self.enabled(record.metadata()) {
                return;
            }
            let mut pairs = Pairs(Vec::new());
            record.key_values().visit(&mut pairs).ok();
            CAPTURED.with(|captured| {
                captured.borrow_mut().push(Captured {
                    level: record.level(),
                    target: record.target().to_owned(),
                    message: record.args().to_string(),
                    fields: pairs.0,
                });
            });
        }

        fn flush(&self) {}
    }

    /// The records this thread logged while `run` ran.
    fn logged_during(run: impl FnOnce()) -> Vec<Captured> {
        static LOGGER: CapturingLogger = CapturingLogger;
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            log::set_logger(&LOGGER).expect("no other logger in the app's test binary");
            log::set_max_level(log::LevelFilter::Debug);
        });
        CAPTURED.with(|captured| captured.borrow_mut().clear());
        run();
        CAPTURED.with(|captured| captured.borrow_mut().drain(..).collect())
    }

    #[test]
    fn a_draw_logs_exactly_one_debug_record_with_what_led_to_it() {
        let data = shipped();
        let recent = vec!["snappy".to_owned(), "other".to_owned()];
        let mut draw = None;
        let records = logged_during(|| {
            // The first number takes Christmas, then character and variant.
            let mut randoms = [0.0, 0.0, 0.0].into_iter();
            draw = Some(data.draw(at(12, 24, 12), true, &recent, &mut || {
                randoms.next().unwrap_or(0.0)
            }));
        });
        let draw = draw.expect("the closure ran");

        assert_eq!(records.len(), 1, "{records:?}");
        let record = &records[0];
        assert_eq!(record.level, log::Level::Debug);
        assert_eq!(record.target, "torchsnap_app::mascot");
        assert!(record.message.contains(&draw.variant), "{}", record.message);
        assert_eq!(record.field("time"), "2026-12-24T12:00:00+00:00");
        assert_eq!(record.field("pool"), "Christmas");
        assert_eq!(record.field("share"), "0.4");
        assert_eq!(record.field("character"), draw.character);
        assert_eq!(record.field("variant"), draw.variant);
        assert!(record.field("occasions").contains("christmas"));
        assert_eq!(record.field("recent"), "snappy, other");
        assert_eq!(record.field("excluded"), draw.excluded.to_string());
    }

    #[test]
    fn an_all_year_draw_logs_the_all_year_pool_with_its_remaining_share() {
        let data = shipped();
        let records = logged_during(|| {
            data.draw(at(7, 10, 13), true, &[], &mut || 0.0);
        });

        assert_eq!(records.len(), 1, "{records:?}");
        assert_eq!(records[0].field("pool"), "all-year");
        assert_eq!(records[0].field("share"), "1");
        assert_eq!(records[0].field("occasions"), "");
        assert_eq!(records[0].field("recent"), "");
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
