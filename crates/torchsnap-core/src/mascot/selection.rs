// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The mascot draw: which costume the launcher shows next.
//!
//! A draw is a pure function of its input. It runs in two layers:
//!
//! 1. The occasions whose condition holds, in the priority order of
//!    `occasions.json`. Each takes its share of the launches still left:
//!    40% for Christmas alone, and on a full-moon night at Christmas
//!    FullMoon 90% and Christmas 40% of the remaining 10%.
//! 2. When no occasion was picked, the all-year pool.
//!
//! Inside the chosen pool it picks a character uniformly, leaving out
//! the most recently shown ones, then one of that character's variants.
//! A character with nine variants therefore shows as often as one with a
//! single variant, and SFW/NSFW twins never double a character's chance.
//!
//! The random calls and their order are part of the behaviour: one roll
//! per occasion taking part until one hits, then one for the character
//! and one for the variant.

use std::collections::BTreeMap;

use chrono::{DateTime, FixedOffset};

// =========================================================
// Types
// =========================================================

/// What the draw needs to know about a variant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MascotFacts {
    pub character: String,
    pub nsfw: bool,
}

/// The variants of one occasion, with the entry of `occasions.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OccasionPool {
    pub group: String,
    pub condition: String,
    /// Whole percent of the launches still left while the condition holds.
    pub share: u32,
    pub variants: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MascotPools {
    pub all_year: Vec<String>,
    /// In priority order.
    pub occasions: Vec<OccasionPool>,
}

pub struct DrawInput<'a> {
    pub pools: &'a MascotPools,
    pub mascots: &'a BTreeMap<String, MascotFacts>,
    /// Whether the named condition holds now; a name it does not know
    /// does not hold.
    pub holds: &'a dyn Fn(&str) -> bool,
    pub now: DateTime<FixedOffset>,
    pub allow_nsfw: bool,
    /// Recently shown characters, most recent first.
    pub recent: &'a [String],
    /// Returns a number in [0, 1).
    pub random: &'a mut dyn FnMut() -> f64,
}

/// One pool's effective share of a draw, as a fraction.
#[derive(Debug, Clone, PartialEq)]
pub struct PoolShare {
    pub pool: String,
    pub share: f64,
}

/// The result of a draw and what led to it, for the debug output.
#[derive(Debug, Clone, PartialEq)]
pub struct MascotDraw {
    pub variant: String,
    pub character: String,
    /// An occasion's group, or [`ALL_YEAR`].
    pub pool: String,
    /// Names of the conditions that held, in the occasions' order. An
    /// occasion whose pool had no eligible character is listed too.
    pub conditions_held: Vec<String>,
    /// Every pool that took part, in walking order, the all-year pool last.
    pub shares: Vec<PoolShare>,
    /// Recently shown characters left out of the chosen pool.
    pub excluded: usize,
    /// Length of the recent list the draw saw.
    pub remembered: usize,
    pub now: DateTime<FixedOffset>,
}

/// The name the all-year pool goes by in a draw.
pub const ALL_YEAR: &str = "all-year";

/// How many recently shown characters are remembered.
pub const RECENT_LIMIT: usize = 20;

// =========================================================
// Pool contents
// =========================================================

/// The eligible variants of a pool grouped by character. A variant
/// outside the data counts as its own SFW character, so a pool holding
/// one (`original` added by the pool builder) still draws. Characters
/// and the variants inside them are sorted, so one random number maps to
/// one result.
fn characters_in(
    variants: &[String],
    mascots: &BTreeMap<String, MascotFacts>,
    allow_nsfw: bool,
) -> BTreeMap<String, Vec<String>> {
    let mut sorted: Vec<&String> = variants.iter().collect();
    sorted.sort();

    let mut by_character: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for variant in sorted {
        let (character, nsfw) = match mascots.get(variant) {
            Some(facts) => (facts.character.as_str(), facts.nsfw),
            None => (variant.as_str(), false),
        };
        if nsfw && !allow_nsfw {
            continue;
        }
        by_character
            .entry(character.to_owned())
            .or_default()
            .push(variant.clone());
    }
    by_character
}

fn pick<'a, T>(items: &'a [T], random: &mut dyn FnMut() -> f64) -> &'a T {
    &items[(random() * items.len() as f64).floor() as usize]
}

// =========================================================
// The draw
// =========================================================

pub fn draw_mascot(input: DrawInput<'_>) -> MascotDraw {
    let DrawInput {
        pools,
        mascots,
        holds,
        now,
        allow_nsfw,
        recent,
        random,
    } = input;

    // Layer 1: an occasion takes part when its condition holds and its
    // pool has an eligible character. A share it cannot use passes down.
    let mut conditions_held = Vec::new();
    let mut taking_part: Vec<(&OccasionPool, BTreeMap<String, Vec<String>>)> = Vec::new();
    for pool in &pools.occasions {
        if !holds(&pool.condition) {
            continue;
        }
        conditions_held.push(pool.condition.clone());
        let characters = characters_in(&pool.variants, mascots, allow_nsfw);
        if !characters.is_empty() {
            taking_part.push((pool, characters));
        }
    }

    let mut shares = Vec::new();
    let mut left = 1.0;
    for (pool, _) in &taking_part {
        let share = f64::from(pool.share) / 100.0;
        shares.push(PoolShare {
            pool: pool.group.clone(),
            share: share * left,
        });
        left *= 1.0 - share;
    }
    shares.push(PoolShare {
        pool: ALL_YEAR.to_owned(),
        share: left,
    });

    let mut chosen = None;
    for (pool, characters) in taking_part {
        if random() < f64::from(pool.share) / 100.0 {
            chosen = Some((pool.group.clone(), characters));
            break;
        }
    }
    // Layer 2. The pool builder always puts `original` into the all-year
    // pool, so it has an eligible character whatever the filters.
    let (pool_name, characters) = chosen.unwrap_or_else(|| {
        (
            ALL_YEAR.to_owned(),
            characters_in(&pools.all_year, mascots, allow_nsfw),
        )
    });

    // Leave out fewer than half of the pool's characters, the most
    // recently shown ones: a pool of 3 drops the last one shown, a pool
    // of 1 or 2 drops none and stays random instead of alternating.
    let eligible: Vec<&String> = characters.keys().collect();
    let cap = eligible.len().saturating_sub(1) / 2;
    let excluded: Vec<&String> = recent
        .iter()
        .filter(|character| characters.contains_key(*character))
        .take(cap)
        .collect();
    let candidates: Vec<&String> = eligible
        .into_iter()
        .filter(|candidate| !excluded.contains(candidate))
        .collect();
    let character = (*pick(&candidates, random)).clone();
    let variant = pick(&characters[&character], random).clone();

    MascotDraw {
        variant,
        character,
        pool: pool_name,
        conditions_held,
        shares,
        excluded: excluded.len(),
        remembered: recent.len(),
        now,
    }
}

// =========================================================
// Around the draw
// =========================================================

/// The recent list after `character` was on screen: moved to the front,
/// without a second entry, cut to [`RECENT_LIMIT`].
pub fn remember_shown(recent: &[String], character: &str) -> Vec<String> {
    std::iter::once(character.to_owned())
        .chain(recent.iter().filter(|entry| *entry != character).cloned())
        .take(RECENT_LIMIT)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use std::collections::HashMap;

    // =========================================================
    // Fixtures
    // =========================================================

    /// mulberry32, the generator the React tests use, so the share tests
    /// see the same sequences.
    fn seeded(seed: u32) -> impl FnMut() -> f64 {
        let mut state = seed;
        move || {
            state = state.wrapping_add(0x6d2b_79f5);
            let mut t = state;
            t = (t ^ (t >> 15)).wrapping_mul(t | 1);
            t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
            f64::from(t ^ (t >> 14)) / 4_294_967_296.0
        }
    }

    /// A random source that returns the given values in order.
    fn sequence(values: &[f64]) -> impl FnMut() -> f64 + use<> {
        let values = values.to_vec();
        let mut index = 0;
        move || {
            let value = *values
                .get(index)
                .expect("the draw asked for more random numbers than given");
            index += 1;
            value
        }
    }

    fn held(names: &[&str]) -> impl Fn(&str) -> bool + use<> {
        let names: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
        move |name| names.iter().any(|held| held == name)
    }

    /// Facts for variants named `<character>` or `<character>-<suffix>`;
    /// a key ending in `-nsfw` is NSFW.
    fn facts(keys: &[&str]) -> BTreeMap<String, MascotFacts> {
        keys.iter()
            .map(|key| {
                (
                    (*key).to_owned(),
                    MascotFacts {
                        character: key.split('-').next().unwrap().to_owned(),
                        nsfw: key.ends_with("-nsfw"),
                    },
                )
            })
            .collect()
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    fn now() -> DateTime<FixedOffset> {
        FixedOffset::east_opt(3600)
            .unwrap()
            .with_ymd_and_hms(2026, 12, 24, 22, 14, 0)
            .unwrap()
    }

    fn occasion(group: &str, condition: &str, share: u32, variants: &[&str]) -> OccasionPool {
        OccasionPool {
            group: group.to_owned(),
            condition: condition.to_owned(),
            share,
            variants: strings(variants),
        }
    }

    fn mascots() -> BTreeMap<String, MascotFacts> {
        facts(&[
            "original",
            "robot",
            "robot-nsfw",
            "ghost",
            "wolf",
            "wolf-nsfw",
            "santa",
            "party",
            "bunny",
            "pumpkin",
        ])
    }

    fn pools() -> MascotPools {
        MascotPools {
            all_year: strings(&["ghost", "original", "robot", "robot-nsfw"]),
            occasions: vec![
                occasion("FullMoon", "fullMoonNight", 90, &["wolf", "wolf-nsfw"]),
                occasion("NewYear", "newYear", 90, &["party"]),
                occasion("Christmas", "christmas", 40, &["santa"]),
                occasion("Halloween", "halloween", 40, &["pumpkin"]),
                occasion("Easter", "easter", 40, &["bunny"]),
            ],
        }
    }

    /// One draw with the common defaults and the overrides of the call.
    struct Scenario {
        pools: MascotPools,
        mascots: BTreeMap<String, MascotFacts>,
        conditions: Vec<&'static str>,
        allow_nsfw: bool,
        recent: Vec<String>,
    }

    impl Scenario {
        fn new() -> Self {
            Self {
                pools: pools(),
                mascots: mascots(),
                conditions: vec![],
                allow_nsfw: true,
                recent: vec![],
            }
        }

        fn draw(&self, random: &mut dyn FnMut() -> f64) -> MascotDraw {
            let holds = held(&self.conditions);
            draw_mascot(DrawInput {
                pools: &self.pools,
                mascots: &self.mascots,
                holds: &holds,
                now: now(),
                allow_nsfw: self.allow_nsfw,
                recent: &self.recent,
                random,
            })
        }

        fn draw_seeded(&self, seed: u32) -> MascotDraw {
            self.draw(&mut seeded(seed))
        }

        /// How often each value of `pick` comes up in `draws` draws, as
        /// fractions.
        fn frequencies(
            &self,
            draws: u32,
            seed: u32,
            pick: impl Fn(&MascotDraw) -> String,
        ) -> HashMap<String, f64> {
            let mut random = seeded(seed);
            let mut counts: HashMap<String, u32> = HashMap::new();
            for _ in 0..draws {
                *counts.entry(pick(&self.draw(&mut random))).or_default() += 1;
            }
            counts
                .into_iter()
                .map(|(key, count)| (key, f64::from(count) / f64::from(draws)))
                .collect()
        }
    }

    fn shares_of(draw: &MascotDraw) -> HashMap<String, f64> {
        draw.shares
            .iter()
            .map(|share| (share.pool.clone(), share.share))
            .collect()
    }

    fn close(actual: f64, expected: f64, tolerance: f64) {
        assert!(
            (actual - expected).abs() < tolerance,
            "{actual} is not within {tolerance} of {expected}"
        );
    }

    fn sorted_keys(map: &HashMap<String, f64>) -> Vec<&str> {
        let mut keys: Vec<&str> = map.keys().map(String::as_str).collect();
        keys.sort_unstable();
        keys
    }

    // =========================================================
    // Layer 1 and 2: the effective shares
    // =========================================================

    #[test]
    fn the_all_year_pool_gets_everything_when_no_condition_holds() {
        assert_eq!(
            Scenario::new().draw_seeded(1).shares,
            [PoolShare {
                pool: ALL_YEAR.to_owned(),
                share: 1.0
            }]
        );
    }

    #[test]
    fn a_single_condition_gets_its_share() {
        for (condition, pool, share) in [
            ("fullMoonNight", "FullMoon", 0.9),
            ("newYear", "NewYear", 0.9),
            ("christmas", "Christmas", 0.4),
            ("halloween", "Halloween", 0.4),
            ("easter", "Easter", 0.4),
        ] {
            let mut scenario = Scenario::new();
            scenario.conditions = vec![condition];
            let draw = scenario.draw_seeded(1);
            let names: Vec<_> = draw.shares.iter().map(|s| s.pool.as_str()).collect();
            assert_eq!(names, [pool, ALL_YEAR]);
            let shares = shares_of(&draw);
            close(shares[pool], share, 1e-10);
            close(shares[ALL_YEAR], 1.0 - share, 1e-10);
        }
    }

    #[test]
    fn a_full_moon_night_at_christmas_splits_90_4_6() {
        let mut scenario = Scenario::new();
        scenario.conditions = vec!["fullMoonNight", "christmas"];
        let draw = scenario.draw_seeded(1);
        let names: Vec<_> = draw.shares.iter().map(|s| s.pool.as_str()).collect();
        assert_eq!(names, ["FullMoon", "Christmas", ALL_YEAR]);
        let shares = shares_of(&draw);
        close(shares["FullMoon"], 0.9, 1e-10);
        close(shares["Christmas"], 0.04, 1e-10);
        close(shares[ALL_YEAR], 0.06, 1e-10);
    }

    #[test]
    fn a_full_moon_night_on_new_years_eve_splits_90_9_1() {
        let mut scenario = Scenario::new();
        scenario.conditions = vec!["newYear", "fullMoonNight"];
        let draw = scenario.draw_seeded(1);
        let names: Vec<_> = draw.shares.iter().map(|s| s.pool.as_str()).collect();
        assert_eq!(names, ["FullMoon", "NewYear", ALL_YEAR]);
        let shares = shares_of(&draw);
        close(shares["NewYear"], 0.09, 1e-10);
        close(shares[ALL_YEAR], 0.01, 1e-10);
    }

    #[test]
    fn pools_are_drawn_in_proportion_to_their_shares() {
        let mut scenario = Scenario::new();
        scenario.conditions = vec!["fullMoonNight", "christmas"];
        let seen = scenario.frequencies(20_000, 7, |draw| draw.pool.clone());
        close(seen["FullMoon"], 0.9, 0.05);
        close(seen["Christmas"], 0.04, 0.05);
        close(seen[ALL_YEAR], 0.06, 0.05);
    }

    #[test]
    fn the_walk_takes_an_occasion_when_its_roll_is_below_its_share() {
        let mut scenario = Scenario::new();
        scenario.conditions = vec!["fullMoonNight", "christmas"];
        // FullMoon misses (0.95 >= 0.9), Christmas hits (0.1 < 0.4), then
        // the character and the variant.
        let draw = scenario.draw(&mut sequence(&[0.95, 0.1, 0.0, 0.0]));
        assert_eq!(draw.pool, "Christmas");
        assert_eq!(draw.variant, "santa");
    }

    #[test]
    fn every_occasion_missing_falls_to_the_all_year_pool() {
        let mut scenario = Scenario::new();
        scenario.conditions = vec!["christmas"];
        let draw = scenario.draw(&mut sequence(&[0.4, 0.0, 0.0]));
        assert_eq!(draw.pool, ALL_YEAR);
        assert_eq!(draw.variant, "ghost");
    }

    #[test]
    fn an_occasion_without_an_eligible_character_passes_its_share_down() {
        let mut scenario = Scenario::new();
        scenario.conditions = vec!["fullMoonNight", "christmas"];
        scenario.pools.occasions = vec![
            occasion("FullMoon", "fullMoonNight", 90, &["wolf-nsfw"]),
            occasion("Christmas", "christmas", 40, &["santa"]),
        ];
        scenario.allow_nsfw = false;
        let draw = scenario.draw_seeded(1);
        let names: Vec<_> = draw.shares.iter().map(|s| s.pool.as_str()).collect();
        assert_eq!(names, ["Christmas", ALL_YEAR]);
        close(shares_of(&draw)["Christmas"], 0.4, 1e-10);
        assert_eq!(draw.conditions_held, ["fullMoonNight", "christmas"]);
    }

    #[test]
    fn an_occasion_with_an_empty_pool_takes_no_part() {
        let mut scenario = Scenario::new();
        scenario.conditions = vec!["easter"];
        scenario.pools.occasions = vec![occasion("Easter", "easter", 40, &[])];
        assert_eq!(
            scenario.draw_seeded(1).shares,
            [PoolShare {
                pool: ALL_YEAR.to_owned(),
                share: 1.0
            }]
        );
    }

    #[test]
    fn a_condition_the_registry_lacks_does_not_hold() {
        let scenario = Scenario::new();
        let draw = draw_mascot(DrawInput {
            pools: &scenario.pools,
            mascots: &scenario.mascots,
            holds: &|_| false,
            now: now(),
            allow_nsfw: true,
            recent: &[],
            random: &mut seeded(1),
        });
        assert!(draw.conditions_held.is_empty());
        assert_eq!(draw.pool, ALL_YEAR);
    }

    #[test]
    fn the_conditions_that_held_come_in_the_occasions_order() {
        let mut scenario = Scenario::new();
        scenario.conditions = vec!["easter", "fullMoonNight"];
        assert_eq!(
            scenario.draw_seeded(1).conditions_held,
            ["fullMoonNight", "easter"]
        );
    }

    #[test]
    fn a_100_percent_occasion_is_taken_every_time() {
        let mut scenario = Scenario::new();
        scenario.conditions = vec!["christmas"];
        scenario.pools.occasions = vec![occasion("Christmas", "christmas", 100, &["santa"])];
        let seen = scenario.frequencies(500, 1, |draw| draw.pool.clone());
        assert_eq!(sorted_keys(&seen), ["Christmas"]);
        close(seen["Christmas"], 1.0, 1e-12);
    }

    // =========================================================
    // Character, then variant
    // =========================================================

    fn many_characters() -> Scenario {
        let keys = [
            "proton", "proton-2", "proton-3", "proton-4", "proton-5", "proton-6", "proton-7",
            "proton-8", "proton-9", "single",
        ];
        let mut scenario = Scenario::new();
        scenario.mascots = facts(&keys);
        scenario.pools = MascotPools {
            all_year: strings(&keys),
            occasions: vec![],
        };
        scenario
    }

    #[test]
    fn nine_variants_do_not_beat_one() {
        let seen = many_characters().frequencies(20_000, 3, |draw| draw.character.clone());
        close(seen["proton"], 0.5, 0.05);
        close(seen["single"], 0.5, 0.05);
    }

    #[test]
    fn the_variant_is_uniform_among_the_characters_variants() {
        let seen = many_characters().frequencies(45_000, 4, |draw| {
            if draw.character == "proton" {
                draw.variant.clone()
            } else {
                "other".to_owned()
            }
        });
        for variant in ["proton", "proton-2", "proton-3", "proton-9"] {
            close(seen[variant], 0.5 / 9.0, 0.005);
        }
    }

    #[test]
    fn a_twin_never_doubles_a_characters_chance() {
        let seen = Scenario::new().frequencies(20_000, 5, |draw| draw.character.clone());
        for character in ["ghost", "original", "robot"] {
            close(seen[character], 1.0 / 3.0, 0.05);
        }
    }

    #[test]
    fn only_variants_of_the_chosen_pool_are_picked() {
        let mut scenario = Scenario::new();
        scenario.conditions = vec!["halloween"];
        scenario.pools = MascotPools {
            all_year: strings(&["ghost", "pumpkin"]),
            occasions: vec![occasion("Halloween", "halloween", 100, &["pumpkin"])],
        };
        scenario.mascots.insert(
            "ghost".to_owned(),
            MascotFacts {
                character: "pumpkin".to_owned(),
                nsfw: false,
            },
        );
        let seen = scenario.frequencies(500, 1, |draw| draw.variant.clone());
        assert_eq!(sorted_keys(&seen), ["pumpkin"]);
    }

    #[test]
    fn the_draw_records_what_led_to_it() {
        // Characters ghost, original, robot: 0.9 picks robot; its
        // variants robot, robot-nsfw: 0.99 picks robot-nsfw.
        let draw = Scenario::new().draw(&mut sequence(&[0.9, 0.99]));
        assert_eq!(
            draw,
            MascotDraw {
                variant: "robot-nsfw".to_owned(),
                character: "robot".to_owned(),
                pool: ALL_YEAR.to_owned(),
                conditions_held: vec![],
                shares: vec![PoolShare {
                    pool: ALL_YEAR.to_owned(),
                    share: 1.0
                }],
                excluded: 0,
                remembered: 0,
                now: now(),
            }
        );
    }

    #[test]
    fn a_variant_without_data_is_its_own_sfw_character() {
        let mut scenario = Scenario::new();
        scenario.pools = MascotPools {
            all_year: strings(&["stranger"]),
            occasions: vec![],
        };
        scenario.allow_nsfw = false;
        let draw = scenario.draw_seeded(1);
        assert_eq!(draw.variant, "stranger");
        assert_eq!(draw.character, "stranger");
    }

    // =========================================================
    // NSFW
    // =========================================================

    #[test]
    fn no_nsfw_variant_is_drawn_while_nsfw_is_off() {
        let mut scenario = Scenario::new();
        scenario.allow_nsfw = false;
        scenario.conditions = vec!["fullMoonNight"];
        let mut random = seeded(9);
        for _ in 0..2_000 {
            let draw = scenario.draw(&mut random);
            assert!(!scenario.mascots[&draw.variant].nsfw, "{}", draw.variant);
        }
    }

    #[test]
    fn a_character_without_an_sfw_variant_is_dropped_and_the_pool_keeps_its_share() {
        let mut scenario = Scenario::new();
        scenario.pools.all_year = strings(&["ghost", "robot-nsfw"]);
        scenario.allow_nsfw = false;
        scenario.conditions = vec!["christmas"];
        close(shares_of(&scenario.draw_seeded(11))[ALL_YEAR], 0.6, 1e-10);
        let seen = scenario.frequencies(2_000, 11, |draw| draw.character.clone());
        assert_eq!(sorted_keys(&seen), ["ghost", "santa"]);
    }

    #[test]
    fn nsfw_variants_are_drawn_while_nsfw_is_on() {
        let seen = Scenario::new().frequencies(4_000, 12, |draw| draw.variant.clone());
        assert!(seen.contains_key("robot-nsfw"));
    }

    // =========================================================
    // Recently shown characters
    // =========================================================

    /// A pool of `k` characters named c0, c1, ...
    fn pool_of(k: usize) -> (Vec<String>, Scenario) {
        let keys: Vec<String> = (0..k).map(|i| format!("c{i}")).collect();
        let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
        let mut scenario = Scenario::new();
        scenario.mascots = facts(&refs);
        scenario.pools = MascotPools {
            all_year: keys.clone(),
            occasions: vec![],
        };
        (keys, scenario)
    }

    #[test]
    fn fewer_than_half_of_a_pool_is_excluded_when_all_of_it_is_recent() {
        for (k, expected) in [(1, 0), (2, 0), (3, 1), (5, 2), (8, 3), (58, 20)] {
            let (keys, mut scenario) = pool_of(k);
            scenario.recent = keys.into_iter().take(RECENT_LIMIT).collect();
            assert_eq!(scenario.draw_seeded(1).excluded, expected, "pool of {k}");
        }
    }

    #[test]
    fn the_most_recent_characters_are_out_even_when_the_whole_pool_was_recent() {
        let (keys, mut scenario) = pool_of(8);
        scenario.recent = keys.into_iter().rev().collect();
        let seen = scenario.frequencies(8_000, 13, |draw| draw.character.clone());
        // The three most recent (c7, c6, c5) are out, the other five share.
        assert_eq!(sorted_keys(&seen), ["c0", "c1", "c2", "c3", "c4"]);
    }

    #[test]
    fn the_excluded_characters_are_the_most_recent_of_the_pool() {
        let (_, mut scenario) = pool_of(5);
        scenario.recent = strings(&["c3", "c1"]);
        let seen = scenario.frequencies(5_000, 14, |draw| draw.character.clone());
        assert_eq!(sorted_keys(&seen), ["c0", "c2", "c4"]);
    }

    #[test]
    fn only_as_many_are_excluded_as_are_found_when_few_are_recent() {
        let (_, mut scenario) = pool_of(58);
        scenario.recent = strings(&["c5", "c9"]);
        let draw = scenario.draw_seeded(1);
        assert_eq!(draw.excluded, 2);
        assert_eq!(draw.remembered, 2);
    }

    #[test]
    fn recent_characters_of_other_pools_do_not_count_against_a_thin_pool() {
        let mut scenario = Scenario::new();
        scenario.pools.occasions = vec![occasion(
            "FullMoon",
            "fullMoonNight",
            100,
            &["wolf", "wolf-nsfw"],
        )];
        scenario.conditions = vec!["fullMoonNight"];
        scenario.recent = strings(&["ghost", "robot", "wolf"]);
        let draw = scenario.draw_seeded(1);
        assert_eq!(draw.character, "wolf");
        assert_eq!(draw.excluded, 0);
    }

    #[test]
    fn recent_characters_outside_the_pool_are_skipped_when_walking_the_list() {
        let (_, mut scenario) = pool_of(3);
        scenario.recent = strings(&["x", "y", "c2", "c1"]);
        let draw = scenario.draw_seeded(1);
        assert_eq!(draw.excluded, 1);
        assert_ne!(draw.character, "c2");
    }

    #[test]
    fn only_the_pools_eligible_characters_count() {
        // With NSFW off the robot character still has its SFW variant: k = 3.
        let mut scenario = Scenario::new();
        scenario.allow_nsfw = false;
        scenario.recent = strings(&["robot", "ghost", "original"]);
        let draw = scenario.draw_seeded(1);
        assert_eq!(draw.excluded, 1);
        assert_ne!(draw.character, "robot");
    }

    #[test]
    fn the_seeded_generator_matches_the_react_sequence() {
        // The first values of the React tests' mulberry32(1), computed in
        // Node, so the share tests here see the same stream.
        let mut random = seeded(1);
        assert_eq!(random(), 0.6270739405881613);
        assert_eq!(random(), 0.002735721180215478);
        assert_eq!(random(), 0.5274470399599522);
    }

    // =========================================================
    // remember_shown
    // =========================================================

    #[test]
    fn remember_puts_the_shown_character_first() {
        assert_eq!(remember_shown(&strings(&["b", "c"]), "a"), ["a", "b", "c"]);
    }

    #[test]
    fn remember_moves_a_character_already_listed_to_the_front() {
        assert_eq!(
            remember_shown(&strings(&["b", "a", "c"]), "a"),
            ["a", "b", "c"]
        );
        assert_eq!(remember_shown(&strings(&["a", "b"]), "a"), ["a", "b"]);
    }

    #[test]
    fn remember_keeps_the_20_most_recent() {
        let full: Vec<String> = (0..RECENT_LIMIT).map(|i| format!("c{i}")).collect();
        let next = remember_shown(&full, "new");
        assert_eq!(RECENT_LIMIT, 20);
        assert_eq!(next.len(), 20);
        assert_eq!(next[0], "new");
        assert!(!next.contains(&"c19".to_owned()));
    }
}
