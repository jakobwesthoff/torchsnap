// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use chrono::TimeZone;

use super::*;
use crate::shared::launcher_parts::mascot::{MascotMode, place};
use crate::test_support::log_capture::logged_during;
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
fn each_malformed_data_file_is_named_in_its_error() {
    let ok = std::fs::read_to_string(
        crate::test_support::mascot_set::export_dir().join("mascot-groups.json"),
    )
    .expect("the export has groups");
    let mascots =
        std::fs::read_to_string(crate::test_support::mascot_set::export_dir().join("mascots.json"))
            .expect("the export has mascots");
    let zones = std::fs::read_to_string(
        crate::test_support::mascot_set::export_dir().join("timezone-coordinates.json"),
    )
    .expect("the export has time zones");

    let start = |error: anyhow::Error| format!("{error:#}");
    assert!(
        start(
            MascotData::from_json("nope", &ok, OCCASIONS_JSON, &zones)
                .err()
                .expect("bad mascots")
        )
        .starts_with("parse the mascot data: ")
    );
    assert!(
        start(
            MascotData::from_json(&mascots, "nope", OCCASIONS_JSON, &zones)
                .err()
                .expect("bad groups")
        )
        .starts_with("parse the mascot groups: ")
    );
    assert!(
        start(
            MascotData::from_json(&mascots, &ok, "nope", &zones)
                .err()
                .expect("bad occasions")
        )
        .starts_with("parse the mascot occasions: ")
    );
    assert!(
        start(
            MascotData::from_json(&mascots, &ok, OCCASIONS_JSON, "nope")
                .err()
                .expect("bad zones")
        )
        .starts_with("parse the time zone coordinates: ")
    );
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

#[test]
fn a_draw_logs_exactly_one_debug_record_with_what_led_to_it() {
    let data = shipped();
    let recent = vec!["snappy".to_owned(), "other".to_owned()];
    let mut draw = None;
    let records = logged_during(|| {
        // The first number takes Christmas, then character and variant.
        let mut randoms = [0.0, 0.0, 0.0].into_iter();
        let drawn = data.draw(at(12, 24, 12), true, &recent, &mut || {
            randoms.next().unwrap_or(0.0)
        });
        log_draw(&drawn, &recent, 3.5);
        draw = Some(drawn);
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
    assert_eq!(record.field("decode_ms"), "3.5");
}

#[test]
fn drawing_alone_logs_nothing_as_the_record_waits_for_the_decode() {
    let data = shipped();
    let records = logged_during(|| {
        data.draw(at(7, 10, 13), true, &[], &mut || 0.0);
    });
    assert!(records.is_empty(), "{records:?}");
}

#[test]
fn an_all_year_draw_logs_the_all_year_pool_with_its_remaining_share() {
    let data = shipped();
    let records = logged_during(|| {
        let draw = data.draw(at(7, 10, 13), true, &[], &mut || 0.0);
        log_draw(&draw, &[], 2.0);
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
