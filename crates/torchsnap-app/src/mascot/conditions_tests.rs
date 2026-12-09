// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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
        .expect("the offset is within a day")
        .with_ymd_and_hms(year, month, day, hour, minute, 0)
        .unwrap()
}

// =========================================================
// occasions.json against the registry and the groups
// =========================================================

#[test]
fn every_occasion_names_a_registered_condition_and_every_condition_is_used() {
    let occasions = parse_occasions(OCCASIONS_JSON).expect("the shipped occasions parse");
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
    let occasions = parse_occasions(OCCASIONS_JSON).expect("the shipped occasions parse");
    let groups = parse_groups(GROUPS_JSON).expect("the shipped groups parse");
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
    for occasion in parse_occasions(OCCASIONS_JSON).expect("the shipped occasions parse") {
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
        ("new_year", (2026, 12, 31, 20, 0), true),
        ("new_year", (2027, 1, 1, 11, 59), true),
        ("new_year", (2026, 12, 31, 19, 59), false),
        ("new_year", (2027, 1, 1, 12, 0), false),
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
    let table = crate::mascot::nighttime::TimezoneCoordinates::from_json(TABLE_JSON)
        .expect("the shipped time zone table parses");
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
        assert_eq!(
            holds("full_moon_night", &ctx),
            expected,
            "{label}: {date:?}"
        );
    }
}

#[test]
fn full_moon_night_describes_both_parts_of_its_window() {
    assert_eq!(
        condition("full_moon_night")
            .expect("full_moon_night is registered")
            .description,
        "full moon within 1.5 days, dusk to dawn"
    );
}

/// `occasions.json` names its conditions in snake_case, and every name it
/// uses is a condition the code knows.
#[test]
fn every_condition_of_occasions_json_exists_under_its_snake_case_name() {
    let occasions = parse_occasions(OCCASIONS_JSON).expect("the shipped file parses");

    for occasion in &occasions {
        assert!(
            condition(&occasion.condition).is_some(),
            "{} names no condition",
            occasion.condition
        );
    }
    for registered in CONDITIONS {
        assert!(
            registered
                .name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c == '_'),
            "{} is not snake_case",
            registered.name
        );
    }
}
