// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The registry of occasion conditions.
//!
//! `occasions.json` names a condition per occasion and this file holds
//! what each name means. The JSON carries no dates or parameters, so a
//! new kind of timing is a new entry here. The descriptions ship with the
//! code because the draw records which conditions held and the debug
//! output shows their descriptions.

use chrono::{DateTime, FixedOffset};

use super::holidays::{is_christmas, is_easter, is_halloween, is_new_year};
use super::moon::full_moon_distance;
use super::nighttime::{is_nighttime, is_twilight};
use crate::location::Coordinates;

/// What a condition may look at: the instant with its local wall clock,
/// and the location the night checks use (`None` selects the fixed
/// night windows).
#[derive(Debug, Clone, Copy)]
pub struct ConditionContext {
    pub now: DateTime<FixedOffset>,
    pub location: Option<Coordinates>,
}

pub struct Condition {
    /// The name `occasions.json` uses.
    pub name: &'static str,
    /// What the condition checks, in a few words.
    pub description: &'static str,
    pub is_active: fn(&ConditionContext) -> bool,
}

pub const CONDITIONS: &[Condition] = &[
    Condition {
        name: "full_moon_night",
        description: "full moon within 1.5 days, dusk to dawn",
        // The distance is rounded to whole days, so 1 covers up to 1.5
        // days on either side. It only counts after dark, so the
        // werewolf does not show up at noon.
        is_active: |ctx| {
            full_moon_distance(ctx.now.timestamp_millis()) <= 1
                && (is_nighttime(&ctx.now, ctx.location) || is_twilight(&ctx.now, ctx.location))
        },
    },
    Condition {
        name: "new_year",
        description: "December 31 20:00 to January 1 12:00",
        is_active: |ctx| is_new_year(&ctx.now),
    },
    Condition {
        name: "christmas",
        description: "December 20 to 26",
        is_active: |ctx| is_christmas(&ctx.now),
    },
    Condition {
        name: "halloween",
        description: "October 24 to 31",
        is_active: |ctx| is_halloween(&ctx.now),
    },
    Condition {
        name: "easter",
        description: "Good Friday to Easter Monday",
        is_active: |ctx| is_easter(&ctx.now),
    },
];

/// The registered condition of that name.
pub fn condition(name: &str) -> Option<&'static Condition> {
    CONDITIONS.iter().find(|condition| condition.name == name)
}

/// Whether the named condition holds; a name the registry lacks never
/// holds.
pub fn holds(name: &str, ctx: &ConditionContext) -> bool {
    condition(name).is_some_and(|condition| (condition.is_active)(ctx))
}

#[cfg(test)]
#[path = "conditions_tests.rs"]
mod tests;
