// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use jiff::civil::date;
use jiff::tz::Offset;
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
                    character: key
                        .split('-')
                        .next()
                        .expect("a split yields a first piece")
                        .to_owned(),
                    nsfw: key.ends_with("-nsfw"),
                },
            )
        })
        .collect()
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

fn now() -> ZonedDateTime {
    date(2026, 12, 24)
        .at(22, 14, 0, 0)
        .to_zoned_datetime(Offset::constant(1).to_time_zone())
        .expect("the date is within jiff's years")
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
            occasion("FullMoon", "full_moon_night", 90, &["wolf", "wolf-nsfw"]),
            occasion("NewYear", "new_year", 90, &["party"]),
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
        ("full_moon_night", "FullMoon", 0.9),
        ("new_year", "NewYear", 0.9),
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
    scenario.conditions = vec!["full_moon_night", "christmas"];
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
    scenario.conditions = vec!["new_year", "full_moon_night"];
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
    scenario.conditions = vec!["full_moon_night", "christmas"];
    let seen = scenario.frequencies(20_000, 7, |draw| draw.pool.clone());
    close(seen["FullMoon"], 0.9, 0.05);
    close(seen["Christmas"], 0.04, 0.05);
    close(seen[ALL_YEAR], 0.06, 0.05);
}

#[test]
fn the_walk_takes_an_occasion_when_its_roll_is_below_its_share() {
    let mut scenario = Scenario::new();
    scenario.conditions = vec!["full_moon_night", "christmas"];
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
    scenario.conditions = vec!["full_moon_night", "christmas"];
    scenario.pools.occasions = vec![
        occasion("FullMoon", "full_moon_night", 90, &["wolf-nsfw"]),
        occasion("Christmas", "christmas", 40, &["santa"]),
    ];
    scenario.allow_nsfw = false;
    let draw = scenario.draw_seeded(1);
    let names: Vec<_> = draw.shares.iter().map(|s| s.pool.as_str()).collect();
    assert_eq!(names, ["Christmas", ALL_YEAR]);
    close(shares_of(&draw)["Christmas"], 0.4, 1e-10);
    assert_eq!(draw.conditions_held, ["full_moon_night", "christmas"]);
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
    scenario.conditions = vec!["easter", "full_moon_night"];
    assert_eq!(
        scenario.draw_seeded(1).conditions_held,
        ["full_moon_night", "easter"]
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
    scenario.conditions = vec!["full_moon_night"];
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
        scenario.recent = keys.into_iter().take(MAX_RECENT_CHARACTERS).collect();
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
        "full_moon_night",
        100,
        &["wolf", "wolf-nsfw"],
    )];
    scenario.conditions = vec!["full_moon_night"];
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
    let full: Vec<String> = (0..MAX_RECENT_CHARACTERS)
        .map(|i| format!("c{i}"))
        .collect();
    let next = remember_shown(&full, "new");
    assert_eq!(MAX_RECENT_CHARACTERS, 20);
    assert_eq!(next.len(), 20);
    assert_eq!(next[0], "new");
    assert!(!next.contains(&"c19".to_owned()));
}
