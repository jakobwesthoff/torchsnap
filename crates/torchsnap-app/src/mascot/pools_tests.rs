// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use std::collections::BTreeSet;

const MASCOTS_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/mascot/mascots.json"
));
const GROUPS_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/mascot/mascot-groups.json"
));
const OCCASIONS_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/mascot/occasions.json"
));

fn entry(group: &str, occasions: &[&str]) -> MascotInfo {
    MascotInfo {
        nsfw: false,
        character: "test".to_owned(),
        group: group.to_owned(),
        occasions: occasions.iter().map(|o| (*o).to_owned()).collect(),
    }
}

// =========================================================
// Pools from a fixture
// =========================================================

fn fixture_groups() -> BTreeMap<String, GroupInfo> {
    [
        ("OffDuty", false),
        ("SciFi", false),
        ("Horror", false),
        ("Cartoons", false),
        ("Halloween", true),
        ("Christmas", true),
        ("Easter", true),
    ]
    .into_iter()
    .map(|(name, seasonal)| (name.to_owned(), GroupInfo { seasonal }))
    .collect()
}

fn fixture_occasions() -> Vec<Occasion> {
    [
        ("Christmas", "christmas", 40),
        ("Halloween", "halloween", 30),
        ("Easter", "easter", 20),
    ]
    .into_iter()
    .map(|(group, condition, share)| Occasion {
        group: group.to_owned(),
        condition: condition.to_owned(),
        share,
    })
    .collect()
}

fn fixture() -> BTreeMap<String, MascotInfo> {
    [
        ("original", entry("OffDuty", &[])),
        ("robot", entry("SciFi", &[])),
        ("brand-new-group", entry("SomethingNew", &[])),
        ("pumpkin", entry("Halloween", &[])),
        ("slasher", entry("Horror", &["Halloween"])),
        ("rabbit", entry("Cartoons", &["Easter"])),
        ("skeleton", entry("Halloween", &["Christmas"])),
        ("santa", entry("Christmas", &[])),
        ("bunny", entry("Easter", &[])),
    ]
    .into_iter()
    .map(|(key, info)| (key.to_owned(), info))
    .collect()
}

fn built() -> MascotPools {
    build_mascot_pools(&fixture(), &fixture_groups(), &fixture_occasions())
}

#[test]
fn all_year_holds_every_group_that_shows_all_year_unknown_groups_included() {
    assert_eq!(
        built().all_year,
        ["brand-new-group", "original", "rabbit", "robot", "slasher"]
    );
}

#[test]
fn seasonal_groups_stay_out_of_the_all_year_pool() {
    let pools = built();
    for key in ["pumpkin", "skeleton", "santa", "bunny"] {
        assert!(!pools.all_year.contains(&key.to_owned()), "{key}");
    }
}

#[test]
fn a_mascot_naming_an_occasion_joins_it_and_stays_all_year() {
    let pools = built();
    assert!(pools.occasions[1].variants.contains(&"slasher".to_owned()));
    assert!(pools.occasions[2].variants.contains(&"rabbit".to_owned()));
    assert!(pools.all_year.contains(&"slasher".to_owned()));
    assert!(pools.all_year.contains(&"rabbit".to_owned()));
}

#[test]
fn a_seasonal_mascot_can_join_another_occasion() {
    let pools = built();
    assert_eq!(pools.occasions[0].variants, ["santa", "skeleton"]);
    assert!(pools.occasions[1].variants.contains(&"skeleton".to_owned()));
}

#[test]
fn one_pool_per_occasion_in_file_order_with_condition_and_share() {
    let expected: Vec<OccasionPool> = vec![
        OccasionPool {
            group: "Christmas".into(),
            condition: "christmas".into(),
            share: 40,
            variants: vec!["santa".into(), "skeleton".into()],
        },
        OccasionPool {
            group: "Halloween".into(),
            condition: "halloween".into(),
            share: 30,
            variants: vec!["pumpkin".into(), "skeleton".into(), "slasher".into()],
        },
        OccasionPool {
            group: "Easter".into(),
            condition: "easter".into(),
            share: 20,
            variants: vec!["bunny".into(), "rabbit".into()],
        },
    ];
    assert_eq!(built().occasions, expected);
}

#[test]
fn the_plain_snappy_is_always_in_the_all_year_pool() {
    let without_off_duty: BTreeMap<_, _> = [("robot".to_owned(), entry("SciFi", &[]))].into();
    assert_eq!(
        build_mascot_pools(&without_off_duty, &fixture_groups(), &[]).all_year,
        ["original", "robot"]
    );
    assert_eq!(
        build_mascot_pools(&BTreeMap::new(), &fixture_groups(), &[]).all_year,
        ["original"]
    );
}

#[test]
fn the_plain_snappy_stays_all_year_whatever_its_group() {
    let seasonal_original: BTreeMap<_, _> =
        [("original".to_owned(), entry("Halloween", &[]))].into();
    let pools = build_mascot_pools(&seasonal_original, &fixture_groups(), &fixture_occasions());
    assert_eq!(pools.all_year, ["original"]);
    assert_eq!(pools.occasions[1].variants, ["original"]);
}

// =========================================================
// The shipped data
// =========================================================

struct Shipped {
    data: BTreeMap<String, MascotInfo>,
    groups: BTreeMap<String, GroupInfo>,
    pools: MascotPools,
    occasions: Vec<Occasion>,
}

fn shipped() -> Shipped {
    let data = parse_mascots(MASCOTS_JSON).expect("the shipped mascot data parses");
    let groups = parse_groups(GROUPS_JSON).expect("the shipped groups parse");
    let occasions = parse_occasions(OCCASIONS_JSON).expect("the shipped occasions parse");
    let pools = build_mascot_pools(&data, &groups, &occasions);
    Shipped {
        data,
        groups,
        pools,
        occasions,
    }
}

#[test]
fn the_pools_offer_every_mascot_of_the_data_and_nothing_else() {
    let shipped = shipped();
    let offered: BTreeSet<&String> = shipped
        .pools
        .all_year
        .iter()
        .chain(shipped.pools.occasions.iter().flat_map(|p| &p.variants))
        .collect();
    let known: BTreeSet<&String> = shipped.data.keys().collect();
    assert_eq!(offered, known);
}

#[test]
fn there_is_one_pool_per_occasion_in_file_order() {
    let shipped = shipped();
    let pool_groups: Vec<_> = shipped.pools.occasions.iter().map(|p| &p.group).collect();
    let occasion_groups: Vec<_> = shipped.occasions.iter().map(|o| &o.group).collect();
    assert_eq!(pool_groups, occasion_groups);
}

#[test]
fn the_plain_snappy_is_in_the_data_sfw_and_all_year() {
    let shipped = shipped();
    assert!(!shipped.data[ORIGINAL_MASCOT].nsfw);
    assert!(shipped.pools.all_year.contains(&ORIGINAL_MASCOT.to_owned()));
}

#[test]
fn every_mascot_names_only_known_groups_and_seasonal_occasions() {
    let shipped = shipped();
    for (key, mascot) in &shipped.data {
        assert!(shipped.groups.contains_key(&mascot.group), "{key}");
        for occasion in &mascot.occasions {
            assert!(
                shipped.groups.get(occasion).is_some_and(|g| g.seasonal),
                "{key} names {occasion}"
            );
        }
    }
}

#[test]
fn every_characters_id_is_one_of_its_variants() {
    let facts = facts_of(&shipped().data);
    for (key, mascot) in &facts {
        assert_eq!(
            facts.get(&mascot.character).map(|f| &f.character),
            Some(&mascot.character),
            "{key}"
        );
    }
}

#[test]
fn a_christmas_draw_on_the_shipped_data_can_pick_a_christmas_costume() {
    use crate::mascot::conditions::{ConditionContext, holds};
    use crate::mascot::selection::{DrawInput, draw_mascot};
    use jiff::civil::date;
    use jiff::tz::Offset;

    let shipped = shipped();
    let mascots = facts_of(&shipped.data);
    let now = date(2026, 12, 24)
        .at(12, 0, 0, 0)
        .to_zoned_datetime(Offset::constant(1).to_time_zone())
        .expect("the date is within jiff's years");
    let ctx = ConditionContext {
        now: now.clone(),
        location: None,
    };
    // A roll of 0 is below every share, so the first occasion that
    // holds wins; at noon on Christmas Eve that is Christmas.
    let draw = draw_mascot(DrawInput {
        pools: &shipped.pools,
        mascots: &mascots,
        holds: &|name| holds(name, &ctx),
        now,
        allow_nsfw: true,
        recent: &[],
        random: &mut || 0.0,
    });
    assert_eq!(draw.pool, "Christmas");
    assert!(draw.conditions_held.contains(&"christmas".to_owned()));
}

#[test]
fn malformed_data_is_an_error_naming_the_file() {
    assert!(
        parse_mascots("[]")
            .expect_err("the data is malformed")
            .to_string()
            .contains("mascot data")
    );
    assert!(
        parse_groups("[]")
            .expect_err("the data is malformed")
            .to_string()
            .contains("mascot groups")
    );
    assert!(
        parse_occasions("{}")
            .expect_err("the data is malformed")
            .to_string()
            .contains("occasions")
    );
}
