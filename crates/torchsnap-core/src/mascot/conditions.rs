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
use super::nighttime::{Coordinates, is_nighttime, is_twilight};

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
        name: "fullMoonNight",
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
        name: "newYear",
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
mod tests {
    use super::*;
    use crate::mascot::pools::{parse_groups, parse_occasions};
    use chrono::TimeZone;

    const GROUPS_JSON: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/mascot/mascot-groups.json"
    ));
    const OCCASIONS_JSON: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/mascot/occasions.json"
    ));
    const TABLE_JSON: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/mascot/timezone-coordinates.json"
    ));

    fn at(
        offset_hours: i32,
        (year, month, day, hour, minute): (i32, u32, u32, u32, u32),
    ) -> DateTime<FixedOffset> {
        FixedOffset::east_opt(offset_hours * 3600)
            .unwrap()
            .with_ymd_and_hms(year, month, day, hour, minute, 0)
            .unwrap()
    }

    // =========================================================
    // occasions.json against the registry and the groups
    // =========================================================

    #[test]
    fn every_occasion_names_a_registered_condition_and_every_condition_is_used() {
        let occasions = parse_occasions(OCCASIONS_JSON).unwrap();
        for occasion in &occasions {
            assert!(
                condition(&occasion.condition).is_some(),
                "{} names the unregistered condition {}",
                occasion.group,
                occasion.condition
            );
        }
        let mut named: Vec<_> = occasions.iter().map(|o| o.condition.as_str()).collect();
        named.sort_unstable();
        let mut registered: Vec<_> = CONDITIONS.iter().map(|c| c.name).collect();
        registered.sort_unstable();
        assert_eq!(named, registered);
    }

    #[test]
    fn every_occasion_names_a_known_seasonal_group_exactly_once() {
        let occasions = parse_occasions(OCCASIONS_JSON).unwrap();
        let groups = parse_groups(GROUPS_JSON).unwrap();
        for occasion in &occasions {
            assert!(
                groups.get(&occasion.group).is_some_and(|g| g.seasonal),
                "{} is not a known seasonal group",
                occasion.group
            );
        }
        let mut named: Vec<_> = occasions.iter().map(|o| o.group.clone()).collect();
        named.sort();
        let mut seasonal: Vec<_> = groups
            .iter()
            .filter(|(_, group)| group.seasonal)
            .map(|(name, _)| name.clone())
            .collect();
        seasonal.sort();
        assert_eq!(named, seasonal);
    }

    #[test]
    fn every_occasion_has_a_whole_percent_share_from_1_to_100() {
        for occasion in parse_occasions(OCCASIONS_JSON).unwrap() {
            assert!((1..=100).contains(&occasion.share), "{}", occasion.group);
        }
    }

    // =========================================================
    // The conditions on fixed dates
    // =========================================================

    #[test]
    fn every_condition_has_a_description() {
        for condition in CONDITIONS {
            assert!(!condition.description.is_empty(), "{}", condition.name);
        }
    }

    #[test]
    fn fixed_date_conditions_hold_on_their_windows() {
        let cases = [
            ("halloween", (2026, 10, 24, 0, 0), true),
            ("halloween", (2026, 10, 31, 23, 59), true),
            ("halloween", (2026, 10, 23, 23, 59), false),
            ("halloween", (2026, 11, 1, 0, 0), false),
            ("christmas", (2026, 12, 20, 0, 0), true),
            ("christmas", (2026, 12, 26, 23, 59), true),
            ("christmas", (2026, 12, 19, 23, 59), false),
            ("christmas", (2026, 12, 27, 0, 0), false),
            ("newYear", (2026, 12, 31, 20, 0), true),
            ("newYear", (2027, 1, 1, 11, 59), true),
            ("newYear", (2026, 12, 31, 19, 59), false),
            ("newYear", (2027, 1, 1, 12, 0), false),
            // Easter 2027 is on March 28: Good Friday March 26, Monday March 29.
            ("easter", (2027, 3, 26, 0, 0), true),
            ("easter", (2027, 3, 29, 23, 59), true),
            ("easter", (2027, 3, 25, 23, 59), false),
            ("easter", (2027, 3, 30, 0, 0), false),
        ];
        for (name, date, expected) in cases {
            let ctx = ConditionContext {
                now: at(1, date),
                location: None,
            };
            assert_eq!(holds(name, &ctx), expected, "{name} on {date:?}");
        }
    }

    #[test]
    fn an_unregistered_condition_never_holds() {
        let ctx = ConditionContext {
            now: at(1, (2026, 12, 24, 12, 0)),
            location: None,
        };
        assert!(!holds("blueMoon", &ctx));
    }

    // The full moon of 2026-03-03 11:33 UTC; Berlin is at UTC+1 then, with
    // civil dusk around 18:40 and civil dawn around 06:25.
    #[test]
    fn full_moon_night_needs_the_moon_and_the_dark() {
        let table = crate::mascot::nighttime::TimezoneCoordinates::from_json(TABLE_JSON).unwrap();
        let berlin = table.lookup("Europe/Berlin");
        let cases = [
            ("the night after the full moon", (2026, 3, 3, 23, 0), true),
            ("the night before it", (2026, 3, 2, 23, 0), true),
            ("dusk on the full-moon day", (2026, 3, 3, 18, 30), true),
            ("noon on the full-moon day", (2026, 3, 3, 12, 0), false),
            ("a night three days later", (2026, 3, 6, 23, 0), false),
            ("a night three days before", (2026, 2, 28, 23, 0), false),
        ];
        for (label, date, expected) in cases {
            let ctx = ConditionContext {
                now: at(1, date),
                location: berlin,
            };
            assert_eq!(holds("fullMoonNight", &ctx), expected, "{label}: {date:?}");
        }
    }

    #[test]
    fn full_moon_night_describes_both_parts_of_its_window() {
        assert_eq!(
            condition("fullMoonNight").unwrap().description,
            "full moon within 1.5 days, dusk to dawn"
        );
    }
}
