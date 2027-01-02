// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::{Cell, RefCell};

use gpui::{AppContext as _, Entity, TestAppContext};
use serde_json::{Value, json};

use super::*;
use crate::mascot::figure::place;
use crate::test_support::log_capture::logged_during;
use crate::test_support::mascot_set::{dir_store, pack_store};
use crate::test_support::settings::{FakeSettings, settings_model};
use crate::windows::launcher::{CARD_TOP_OFFSET, CARD_WIDTH, SHADOW_PADDING};

/// The lifecycle plus what a launcher window holds: the mascot it
/// shows, and the scale of the screen it opened on.
struct Rig {
    settings: Entity<SettingsModel>,
    session: Entity<LauncherSession>,
    held: RefCell<Option<PreparedMascot>>,
    scale: Cell<f64>,
}

fn store() -> Arc<MascotStore> {
    dir_store()
}

fn noon() -> ZonedDateTime {
    "2026-07-10T13:00:00+00:00[UTC]"
        .parse()
        .expect("a valid timestamp")
}

fn christmas_eve() -> ZonedDateTime {
    "2026-12-24T12:00:00+00:00[UTC]"
        .parse()
        .expect("a valid timestamp")
}

thread_local! {
    static CLOCK: RefCell<Option<ZonedDateTime>> = const { RefCell::new(None) };
}

/// The time the lifecycle sees: `noon` unless a test moved it.
fn clock() -> ZonedDateTime {
    CLOCK.with_borrow(Clone::clone).unwrap_or_else(noon)
}

fn set_clock(now: ZonedDateTime) {
    CLOCK.set(Some(now));
}

/// The lifecycle over a settings model holding `initial` and a
/// deterministic random source. The launcher is hidden: nothing is
/// drawn until `show`.
fn rig(initial: &[(&'static str, Value)], cx: &mut TestAppContext) -> Rig {
    rig_over(store(), initial, cx)
}

fn rig_over(
    store: Arc<MascotStore>,
    initial: &[(&'static str, Value)],
    cx: &mut TestAppContext,
) -> Rig {
    let mut state = 0.0_f64;
    rig_with_random(
        store,
        initial,
        Box::new(move || {
            state = (state + 0.618_033_988_75) % 1.0;
            state
        }),
        cx,
    )
}

fn rig_with_random(
    store: Arc<MascotStore>,
    initial: &[(&'static str, Value)],
    random: Box<dyn FnMut() -> f64>,
    cx: &mut TestAppContext,
) -> Rig {
    CLOCK.with(|clock| clock.replace(None));
    let rig = cx.update(|cx| {
        let settings = settings_model(FakeSettings::new(initial.iter().cloned()), cx);
        let session = cx.new(|_| LauncherSession::default());
        start(
            store,
            Arc::default(),
            settings.clone(),
            session.clone(),
            random,
            clock,
            cx,
        );
        Rig {
            settings,
            session,
            held: RefCell::new(None),
            scale: Cell::new(2.0),
        }
    });
    cx.run_until_parked();
    rig
}

/// The lifecycle with the launcher open on a screen of scale 2.
fn shown_rig(initial: &[(&'static str, Value)], cx: &mut TestAppContext) -> Rig {
    let rig = rig(initial, cx);
    show(&rig, 2.0, cx);
    rig
}

/// A launcher opens on a screen of `scale` and picks its mascot.
fn show(rig: &Rig, scale: f64, cx: &mut TestAppContext) {
    rig.scale.set(scale);
    *rig.held.borrow_mut() = cx.update(|cx| pick(scale, cx));
}

/// The launcher's window is released.
fn release(rig: &Rig, cx: &mut TestAppContext) {
    if let Some(shown) = rig.held.take() {
        cx.update(|cx| remember(&shown, cx));
    }
}

/// A setting changes while the launcher is open: its window
/// reconciles the mascot it holds.
fn set(rig: &Rig, key: &str, value: Value, cx: &mut TestAppContext) {
    rig.settings
        .update(cx, |settings, cx| settings.set_raw(key, value, cx));
    cx.run_until_parked();
    let next = cx.update(|cx| reconcile(rig.held.borrow().as_ref(), rig.scale.get(), cx));
    *rig.held.borrow_mut() = next;
}

fn held(rig: &Rig) -> Option<PreparedMascot> {
    rig.held.borrow().clone()
}

fn recent(rig: &Rig, cx: &mut TestAppContext) -> Vec<String> {
    rig.session
        .read_with(cx, |session, _| session.recent_characters().to_vec())
}

fn decoded(variant: &str, mode: MascotMode) -> PreparedMascot {
    let data = MascotData::load(&store()).expect("the checkout has the export");
    let file_size = figure::file_size_for(mode.size(), 2.0);
    PreparedMascot {
        mode,
        variant: variant.to_owned(),
        info: data.info(variant).cloned(),
        image: figure::decode(
            &store(),
            &figure::image_name(variant, file_size),
            mode == MascotMode::Sidekick,
        )
        .expect("the export has the file"),
        file_size,
        random: true,
    }
}

fn some_nsfw_variant() -> String {
    let data = MascotData::load(&store()).expect("the checkout has the export");
    data.variants()
        .find(|(_, info)| info.nsfw && info.group != "Halloween")
        .map(|(variant, _)| variant.clone())
        .expect("the export has an NSFW variant")
}

// ---- plan ----

fn plan_for(variant: &str, mode: MascotMode, random: bool, wanted: MascotSettings) -> Plan {
    let data = MascotData::load(&store()).expect("the checkout has the export");
    let mut held = decoded(variant, mode);
    held.random = random;
    plan(Some(&held), wanted, &data)
}

const CENTRE: MascotSettings = MascotSettings {
    mode: MascotMode::Center,
    random: true,
    allow_nsfw: true,
};

#[test]
fn the_plan_keeps_a_mascot_that_matches_the_settings() {
    assert_eq!(
        plan_for("original", MascotMode::Center, true, CENTRE),
        Plan::Keep
    );
}

#[test]
fn the_plan_clears_when_the_mode_turns_off() {
    let off = MascotSettings {
        mode: MascotMode::Off,
        ..CENTRE
    };
    assert_eq!(
        plan_for("original", MascotMode::Center, true, off),
        Plan::Clear
    );
}

#[test]
fn the_plan_decodes_again_for_another_mode_and_keeps_the_variant() {
    let sidekick = MascotSettings {
        mode: MascotMode::Sidekick,
        ..CENTRE
    };
    assert_eq!(
        plan_for("original", MascotMode::Center, true, sidekick),
        Plan::Redecode
    );
}

#[test]
fn the_plan_draws_again_when_nsfw_turns_off_under_an_nsfw_variant() {
    let sfw = MascotSettings {
        allow_nsfw: false,
        ..CENTRE
    };
    assert_eq!(
        plan_for(&some_nsfw_variant(), MascotMode::Center, true, sfw),
        Plan::Draw
    );
    assert_eq!(
        plan_for("original", MascotMode::Center, true, sfw),
        Plan::Keep
    );
}

#[test]
fn the_plan_draws_again_when_random_changes() {
    let fixed = MascotSettings {
        random: false,
        ..CENTRE
    };
    assert_eq!(
        plan_for("original", MascotMode::Center, true, fixed),
        Plan::Draw
    );
    assert_eq!(
        plan_for("original", MascotMode::Center, false, CENTRE),
        Plan::Draw
    );
}

// ---- lifecycle ----

#[gpui::test]
fn nothing_is_drawn_at_start(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    assert!(held(&rig).is_none(), "a hidden launcher holds no mascot");
}

#[gpui::test]
fn a_mascot_is_drawn_and_decoded_from_the_pack(cx: &mut TestAppContext) {
    let rig = rig_over(pack_store(), &[], cx);
    show(&rig, 2.0, cx);
    let held = held(&rig).expect("a mascot is prepared from the pack");
    let expected = decoded(&held.variant, held.mode);
    assert_eq!(held.file_size, expected.file_size);
    assert_eq!(held.image.size(0), expected.image.size(0));
    assert_eq!(
        held.image.as_bytes(0),
        figure::decode(
            &dir_store(),
            &figure::image_name(&held.variant, held.file_size),
            false
        )
        .expect("the directory has the file")
        .as_bytes(0),
        "the pack gives the pixels of the file"
    );
}

#[gpui::test]
fn a_pack_that_lacks_the_data_files_leaves_the_launcher_without_a_mascot(cx: &mut TestAppContext) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let rig = rig_over(
        Arc::new(MascotStore::open(tmp.path()).expect("an empty directory opens")),
        &[],
        cx,
    );
    show(&rig, 2.0, cx);
    assert!(held(&rig).is_none());
}

#[gpui::test]
fn showing_draws_and_decodes_the_mascot(cx: &mut TestAppContext) {
    let rig = shown_rig(&[], cx);
    let held = held(&rig).expect("a mascot is prepared");
    assert_eq!(held.mode, MascotMode::Center);
    assert_eq!(held.file_size, 384, "192 points at a scale of 2");
    assert!(held.random);
}

#[gpui::test]
fn the_file_size_follows_the_scale_passed_at_show(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    show(&rig, 1.0, cx);
    assert_eq!(held(&rig).expect("held").file_size, 192);
    show(&rig, 2.0, cx);
    assert_eq!(held(&rig).expect("held").file_size, 384);
}

#[gpui::test]
fn every_show_draws_again(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    let mut variants = Vec::new();
    for _ in 0..4 {
        show(&rig, 2.0, cx);
        variants.push(held(&rig).expect("held").variant);
    }
    variants.dedup();
    assert!(variants.len() > 1, "the draws differ: {variants:?}");
}

#[gpui::test]
fn an_occasion_that_held_before_the_show_is_not_drawn_at_the_show(cx: &mut TestAppContext) {
    let rig = rig_with_random(store(), &[], Box::new(|| 0.0), cx);
    set_clock(christmas_eve());
    show(&rig, 2.0, cx);
    assert_eq!(
        held(&rig).and_then(|held| held.info).map(|info| info.group),
        Some("Christmas".to_owned()),
        "at Christmas the first number takes the occasion"
    );
    release(&rig, cx);

    set_clock(noon());
    show(&rig, 2.0, cx);
    let group = held(&rig).and_then(|held| held.info).map(|info| info.group);
    assert_ne!(
        group,
        Some("Christmas".to_owned()),
        "the occasion is over when the launcher opens"
    );
}

#[gpui::test]
fn a_shown_mascot_is_remembered_by_its_character(cx: &mut TestAppContext) {
    let rig = shown_rig(&[], cx);
    let shown = held(&rig).expect("a mascot is prepared");
    release(&rig, cx);
    let expected = shown.info.map_or(shown.variant, |info| info.character);
    assert_eq!(recent(&rig, cx), [expected]);
}

#[gpui::test]
fn a_mascot_shown_with_random_off_is_not_remembered(cx: &mut TestAppContext) {
    let rig = shown_rig(&[("random_mascots", json!(false))], cx);
    release(&rig, cx);
    assert!(recent(&rig, cx).is_empty());
}

#[gpui::test]
fn the_draw_is_logged_once_with_the_decode_time(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    let records = logged_during(|| show(&rig, 2.0, cx));
    let shown = held(&rig).expect("a mascot is prepared");
    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(records[0].target, "torchsnap_app::mascot");
    assert_eq!(records[0].field("variant"), shown.variant);
    let (number, unit) = records[0]
        .field("decode")
        .split_once(' ')
        .expect("the decode time carries its unit");
    let number: f64 = number.parse().expect("the decode time is a number");
    assert!(number > 0.0, "{number} {unit}");
}

// ---- settings changes ----

#[gpui::test]
fn settings_changes_while_hidden_are_read_by_the_next_show(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    rig.settings.update(cx, |settings, cx| {
        settings.set_raw("mascot_mode", json!("sidekick"), cx);
        settings.set_raw("random_mascots", json!(false), cx);
    });
    cx.run_until_parked();
    assert!(recent(&rig, cx).is_empty());
    show(&rig, 2.0, cx);
    let held = held(&rig).expect("a mascot is prepared");
    assert_eq!(held.mode, MascotMode::Sidekick);
    assert_eq!(held.variant, ORIGINAL);
}

#[gpui::test]
fn mascot_mode_off_removes_the_mascot_and_turning_it_on_draws_one(cx: &mut TestAppContext) {
    let rig = shown_rig(&[], cx);
    set(&rig, "mascot_mode", json!("off"), cx);
    assert!(held(&rig).is_none());
    set(&rig, "mascot_mode", json!("sidekick"), cx);
    let held = held(&rig).expect("a mascot is drawn again");
    assert_eq!(held.mode, MascotMode::Sidekick);
    assert_eq!(held.file_size, 192, "96 points at a scale of 2");
}

#[gpui::test]
fn changing_the_mode_keeps_the_variant(cx: &mut TestAppContext) {
    let rig = shown_rig(&[], cx);
    let before = held(&rig).expect("a mascot is prepared");
    set(&rig, "mascot_mode", json!("sidekick"), cx);
    let after = held(&rig).expect("a mascot is prepared");
    assert_eq!(after.variant, before.variant);
    assert_eq!(after.mode, MascotMode::Sidekick);
}

#[gpui::test]
fn a_change_while_shown_decodes_at_the_scale_of_the_show(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    show(&rig, 1.0, cx);
    set(&rig, "mascot_mode", json!("sidekick"), cx);
    assert_eq!(
        held(&rig).expect("held").file_size,
        figure::file_size_for(MascotMode::Sidekick.size(), 1.0)
    );
}

#[gpui::test]
fn turning_nsfw_off_replaces_an_nsfw_variant_at_once(cx: &mut TestAppContext) {
    let rig = shown_rig(&[], cx);
    let nsfw = some_nsfw_variant();
    *rig.held.borrow_mut() = Some(decoded(&nsfw, MascotMode::Center));
    set(&rig, "show_nsfw_mascots", json!(false), cx);
    let after = held(&rig).expect("a mascot is prepared");
    assert_ne!(after.variant, nsfw);
    assert!(!after.info.expect("the variant is in the export").nsfw);
}

#[gpui::test]
fn a_mascot_a_setting_replaces_was_on_screen_and_is_remembered(cx: &mut TestAppContext) {
    let rig = shown_rig(&[], cx);
    let nsfw = some_nsfw_variant();
    let character = decoded(&nsfw, MascotMode::Center)
        .info
        .expect("the variant is in the export")
        .character;
    *rig.held.borrow_mut() = Some(decoded(&nsfw, MascotMode::Center));

    set(&rig, "show_nsfw_mascots", json!(false), cx);
    assert_eq!(recent(&rig, cx), [character], "replaced by a draw");

    set(&rig, "mascot_mode", json!("off"), cx);
    let drawn = recent(&rig, cx);
    assert_eq!(drawn.len(), 2, "removed by the mode: {drawn:?}");

    release(&rig, cx);
    assert_eq!(recent(&rig, cx).len(), 2, "nothing is held to remember");
}

#[gpui::test]
fn a_mascot_whose_replacement_does_not_exist_is_kept_and_not_remembered(cx: &mut TestAppContext) {
    // A store with the data files and none of the images: a draw has
    // nothing to decode.
    let data_only = tempfile::tempdir().expect("tempdir");
    for file in ["mascots.json", "mascot-groups.json"] {
        std::fs::copy(
            crate::test_support::mascot_set::export_dir().join(file),
            data_only.path().join(file),
        )
        .expect("the export has the data file");
    }
    let rig = rig_over(
        Arc::new(MascotStore::open(data_only.path()).expect("the directory opens")),
        &[],
        cx,
    );
    let nsfw = decoded(&some_nsfw_variant(), MascotMode::Center);
    *rig.held.borrow_mut() = Some(nsfw.clone());

    set(&rig, "show_nsfw_mascots", json!(false), cx);

    let kept = held(&rig).expect("the mascot stays when no other can be drawn");
    assert_eq!(kept.variant, nsfw.variant);
    assert!(recent(&rig, cx).is_empty(), "nothing replaced it");
}

#[gpui::test]
fn a_mascot_that_only_changes_its_mode_is_not_remembered(cx: &mut TestAppContext) {
    let rig = shown_rig(&[], cx);
    set(&rig, "mascot_mode", json!("sidekick"), cx);
    assert!(recent(&rig, cx).is_empty());
}

#[gpui::test]
fn reconciling_on_a_screen_of_another_scale_decodes_the_same_variant_again(
    cx: &mut TestAppContext,
) {
    let rig = rig(&[], cx);
    show(&rig, 1.0, cx);
    let before = held(&rig).expect("a mascot is prepared");
    assert_eq!(before.file_size, 192);

    let after = cx
        .update(|cx| reconcile(Some(&before), 2.0, cx))
        .expect("the mascot stays");

    assert_eq!(after.variant, before.variant);
    assert_eq!(after.file_size, 384);
    assert!(
        !Arc::ptr_eq(&after.image, &before.image),
        "the image was decoded again"
    );
    assert!(recent(&rig, cx).is_empty());
}

#[gpui::test]
fn reconciling_on_the_same_scale_keeps_the_image(cx: &mut TestAppContext) {
    let rig = shown_rig(&[], cx);
    let before = held(&rig).expect("a mascot is prepared");
    let after = cx
        .update(|cx| reconcile(Some(&before), 2.0, cx))
        .expect("the mascot stays");
    assert!(Arc::ptr_eq(&after.image, &before.image));
}

#[gpui::test]
fn random_off_shows_the_original_and_random_on_draws_again(cx: &mut TestAppContext) {
    let rig = shown_rig(&[], cx);
    set(&rig, "random_mascots", json!(false), cx);
    let fixed = held(&rig).expect("a mascot is prepared");
    assert_eq!(fixed.variant, ORIGINAL);
    assert!(!fixed.random);
    set(&rig, "random_mascots", json!(true), cx);
    assert!(held(&rig).expect("a mascot is prepared").random);
}

#[gpui::test]
fn two_changes_in_a_row_end_on_the_last_one(cx: &mut TestAppContext) {
    let rig = shown_rig(&[], cx);
    rig.settings.update(cx, |settings, cx| {
        settings.set_raw("mascot_mode", json!("sidekick"), cx);
        settings.set_raw("mascot_mode", json!("center"), cx);
    });
    cx.run_until_parked();
    assert_eq!(held(&rig).expect("held").mode, MascotMode::Center);
}

#[test]
fn the_window_holds_every_mascot_in_both_modes() {
    let data = MascotData::load(&dir_store()).expect("the export parses");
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
