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
pub const MAX_RECENT_CHARACTERS: usize = 20;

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
/// without a second entry, cut to [`MAX_RECENT_CHARACTERS`].
pub fn remember_shown(recent: &[String], character: &str) -> Vec<String> {
    std::iter::once(character.to_owned())
        .chain(recent.iter().filter(|entry| *entry != character).cloned())
        .take(MAX_RECENT_CHARACTERS)
        .collect()
}

#[cfg(test)]
#[path = "selection_tests.rs"]
mod tests;
