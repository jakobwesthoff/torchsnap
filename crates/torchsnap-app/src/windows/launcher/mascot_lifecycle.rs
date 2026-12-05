// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which mascot the launcher shows, and when it changes.
//!
//! The launcher shows the mascot of `LauncherSession`. This module fills
//! that model when the launcher opens and empties it when it hides:
//!
//! - `show_mascot` draws at the time of opening, so an occasion decides
//!   by the moment the user sees the mascot, and decodes the WebP file on
//!   the calling thread before the window opens. The file is the smallest
//!   that covers the mascot at the scale of the screen the launcher opens
//!   on. A decode takes a few milliseconds.
//! - `release_mascot` records the shown character and drops the image, so
//!   a hidden launcher holds no pixels.
//! - A change of `mascotMode`, `randomMascots` or `showNsfwMascots`
//!   applies at once while the launcher is open. Turning NSFW off
//!   replaces an NSFW variant in the same step. While the launcher is
//!   hidden a change does nothing: the next show draws with the new
//!   settings. A change while open decodes at the scale of the show.

use std::sync::Arc;
use std::time::Instant;

use chrono::{DateTime, FixedOffset, Local};
use gpui::{App, Global, Subscription};
use torchsnap_core::settings::keys::{
    MascotMode as MascotModeKey, RandomMascots, SettingKey as _, ShowNsfwMascots,
};
use torchsnap_platform::MascotStore;

use super::mascot_data::{self, MascotData, ORIGINAL};
use crate::app_state::models;
use crate::models::launcher_session::{LauncherSession, PreparedMascot};
use crate::models::settings::{SettingChanged, SettingsModel};
use crate::shared::launcher_parts::mascot::{self, MascotMode};

// =========================================================
// What the settings ask for
// =========================================================

/// The three settings that decide the mascot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MascotSettings {
    pub mode: MascotMode,
    pub random: bool,
    pub allow_nsfw: bool,
}

impl MascotSettings {
    pub fn read(settings: &SettingsModel) -> Self {
        Self {
            mode: MascotMode::from_setting(Some(&settings.get::<MascotModeKey>())),
            random: settings.get::<RandomMascots>(),
            allow_nsfw: settings.get::<ShowNsfwMascots>(),
        }
    }
}

/// What a state of the settings means for the mascot held ready.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    /// The held mascot stays.
    Keep,
    /// No mascot: the mode is off.
    Clear,
    /// The held variant stays, decoded again for another mode.
    Redecode,
    /// A new variant is drawn.
    Draw,
}

/// Compares the held mascot with the settings. `random` is part of the
/// comparison because a variant held under `randomMascots` off is the
/// original, which a user who turns the setting on does not expect to
/// keep seeing.
pub fn plan(held: Option<&PreparedMascot>, wanted: MascotSettings, data: &MascotData) -> Plan {
    if wanted.mode == MascotMode::Off {
        return if held.is_some() {
            Plan::Clear
        } else {
            Plan::Keep
        };
    }
    let Some(held) = held else {
        return Plan::Draw;
    };
    if held.random != wanted.random || !data.is_allowed(&held.variant, wanted.allow_nsfw) {
        Plan::Draw
    } else if held.mode != wanted.mode {
        Plan::Redecode
    } else {
        Plan::Keep
    }
}

// =========================================================
// The lifecycle
// =========================================================

pub struct MascotLifecycle {
    data: Arc<MascotData>,
    store: Arc<MascotStore>,
    settings: gpui::Entity<SettingsModel>,
    session: gpui::Entity<LauncherSession>,
    random: Box<dyn FnMut() -> f64>,
    now: fn() -> DateTime<FixedOffset>,
    /// Whether the launcher is open. Only then does a settings change
    /// touch the image.
    shown: bool,
    /// The scale of the screen the launcher opened on, for decodes that
    /// a settings change causes while it is open.
    scale: f64,
    _settings_changed: Subscription,
}

impl Global for MascotLifecycle {}

/// Starts the lifecycle over the process-wide models. Without a readable
/// export the launcher shows no mascot.
pub fn init(store: Option<Arc<MascotStore>>, cx: &mut App) {
    let Some(store) = store else {
        log::warn!("no mascots: the export is not in the resources");
        return;
    };
    let models = models(cx);
    start(
        store,
        models.settings,
        models.launcher_session,
        Box::new(rand::random),
        || Local::now().fixed_offset(),
        cx,
    );
}

pub(super) fn start(
    store: Arc<MascotStore>,
    settings: gpui::Entity<SettingsModel>,
    session: gpui::Entity<LauncherSession>,
    random: Box<dyn FnMut() -> f64>,
    now: fn() -> DateTime<FixedOffset>,
    cx: &mut App,
) {
    let data = match MascotData::load(&store) {
        Ok(data) => Arc::new(data),
        Err(error) => {
            log::warn!("no mascots: {error:#}");
            return;
        }
    };
    let subscription = cx.subscribe(&settings, |_, event: &SettingChanged, cx| {
        let mascot_keys = [MascotModeKey::KEY, RandomMascots::KEY, ShowNsfwMascots::KEY];
        if mascot_keys.contains(&event.key.as_str()) {
            apply_settings(cx);
        }
    });
    cx.set_global(MascotLifecycle {
        data,
        store,
        settings,
        session,
        random,
        now,
        shown: false,
        scale: 1.0,
        _settings_changed: subscription,
    });
}

/// The launcher is about to open on a screen of `scale`: draws the mascot
/// for this moment and decodes it before the window shows it.
pub fn show_mascot(scale: f64, cx: &mut App) {
    if !cx.has_global::<MascotLifecycle>() {
        return;
    }
    let lifecycle = cx.global_mut::<MascotLifecycle>();
    lifecycle.shown = true;
    lifecycle.scale = scale;
    let settings = lifecycle.settings.clone();
    let wanted = MascotSettings::read(settings.read(cx));
    if wanted.mode == MascotMode::Off {
        replace(None, cx);
        return;
    }
    let lifecycle = cx.global::<MascotLifecycle>();
    let data = lifecycle.data.clone();
    let now = (lifecycle.now)();
    let recent = lifecycle.session.read(cx).recent_characters().to_vec();
    let draw = wanted.random.then(|| {
        let lifecycle = cx.global_mut::<MascotLifecycle>();
        data.draw(now, wanted.allow_nsfw, &recent, &mut lifecycle.random)
    });
    let variant = draw
        .as_ref()
        .map_or_else(|| ORIGINAL.to_owned(), |draw| draw.variant.clone());
    let decode_ms = decode(&variant, wanted.mode, wanted.random, cx);
    if let (Some(draw), Some(decode_ms)) = (draw, decode_ms) {
        mascot_data::log_draw(&draw, &recent, decode_ms);
    }
}

/// The launcher hid: the mascot on screen counts as shown and its image
/// is dropped.
pub fn release_mascot(cx: &mut App) {
    if !cx.has_global::<MascotLifecycle>() {
        return;
    }
    let lifecycle = cx.global_mut::<MascotLifecycle>();
    lifecycle.shown = false;
    let session = lifecycle.session.clone();
    let data = lifecycle.data.clone();
    session.update(cx, |session, _| {
        if let Some(held) = session.mascot()
            && held.random
        {
            let character = data.character_of(&held.variant).to_owned();
            session.remember_character(&character);
        }
    });
    replace(None, cx);
}

fn apply_settings(cx: &mut App) {
    let lifecycle = cx.global::<MascotLifecycle>();
    if !lifecycle.shown {
        return;
    }
    let wanted = MascotSettings::read(lifecycle.settings.read(cx));
    let held = lifecycle.session.read(cx).mascot().cloned();
    match plan(held.as_ref(), wanted, &lifecycle.data) {
        Plan::Keep => {}
        Plan::Clear => replace(None, cx),
        Plan::Draw => redraw(wanted, cx),
        Plan::Redecode => {
            if let Some(held) = held {
                decode(&held.variant, wanted.mode, held.random, cx);
            }
        }
    }
}

/// Draws a variant for the settings of a change while the launcher is
/// open and decodes it.
fn redraw(wanted: MascotSettings, cx: &mut App) {
    let lifecycle = cx.global::<MascotLifecycle>();
    let data = lifecycle.data.clone();
    let now = (lifecycle.now)();
    let recent = lifecycle.session.read(cx).recent_characters().to_vec();
    let variant = if wanted.random {
        let lifecycle = cx.global_mut::<MascotLifecycle>();
        data.draw(now, wanted.allow_nsfw, &recent, &mut lifecycle.random)
            .variant
    } else {
        ORIGINAL.to_owned()
    };
    decode(&variant, wanted.mode, wanted.random, cx);
}

// =========================================================
// Pixels
// =========================================================

/// Decodes `variant` on the calling thread at the scale of the show and
/// puts it into the session. Returns the time the decode took in
/// milliseconds, or `None` when the file did not decode.
fn decode(variant: &str, mode: MascotMode, random: bool, cx: &mut App) -> Option<f64> {
    let lifecycle = cx.global::<MascotLifecycle>();
    let file_size = mascot::file_size_for(mode.size(), lifecycle.scale as f32);
    let name = mascot::image_name(variant, file_size);
    let info = lifecycle.data.info(variant).cloned();
    let started = Instant::now();
    let decoded = mascot::decode(&lifecycle.store, &name, mode == MascotMode::Sidekick);
    let decode_ms = started.elapsed().as_secs_f64() * 1000.0;
    match decoded {
        Ok(image) => {
            replace(
                Some(PreparedMascot {
                    mode,
                    variant: variant.to_owned(),
                    info,
                    image,
                    file_size,
                    random,
                }),
                cx,
            );
            Some(decode_ms)
        }
        Err(error) => {
            log::warn!("mascot {variant}: {error:#}");
            None
        }
    }
}

/// Puts `next` into the session and drops the previous image from the
/// atlas, so one mascot's pixels are held at a time.
fn replace(next: Option<PreparedMascot>, cx: &mut App) {
    let session = cx.global::<MascotLifecycle>().session.clone();
    let previous = session.update(cx, |session, cx| session.replace_mascot(next, cx));
    if let Some(previous) = previous {
        cx.drop_image(previous.image, None);
    }
    cx.refresh_windows();
}

#[cfg(test)]
mod tests {
    use gpui::{AppContext as _, Entity, TestAppContext};
    use serde_json::{Value, json};

    use super::*;
    use crate::test_support::log_capture::logged_during;
    use crate::test_support::mascot_set::{dir_store, pack_store};
    use crate::test_support::settings::{FakeSettings, settings_model};

    struct Rig {
        settings: Entity<SettingsModel>,
        session: Entity<LauncherSession>,
    }

    fn store() -> Arc<MascotStore> {
        dir_store()
    }

    fn noon() -> DateTime<FixedOffset> {
        "2026-07-10T13:00:00+00:00"
            .parse()
            .expect("a valid timestamp")
    }

    fn christmas_eve() -> DateTime<FixedOffset> {
        "2026-12-24T12:00:00+00:00"
            .parse()
            .expect("a valid timestamp")
    }

    thread_local! {
        static CLOCK: std::cell::Cell<Option<DateTime<FixedOffset>>> =
            const { std::cell::Cell::new(None) };
    }

    /// The time the lifecycle sees: `noon` unless a test moved it.
    fn clock() -> DateTime<FixedOffset> {
        CLOCK.with(|clock| clock.get()).unwrap_or_else(noon)
    }

    fn set_clock(now: DateTime<FixedOffset>) {
        CLOCK.with(|clock| clock.set(Some(now)));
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
        CLOCK.with(|clock| clock.set(None));
        let rig = cx.update(|cx| {
            let settings = settings_model(FakeSettings::new(initial.iter().cloned()), cx);
            let session = cx.new(|_| LauncherSession::default());
            start(store, settings.clone(), session.clone(), random, clock, cx);
            Rig { settings, session }
        });
        cx.run_until_parked();
        rig
    }

    /// The lifecycle with the launcher open on a screen of scale 2.
    fn shown_rig(initial: &[(&'static str, Value)], cx: &mut TestAppContext) -> Rig {
        let rig = rig(initial, cx);
        cx.update(|cx| show_mascot(2.0, cx));
        rig
    }

    fn set(rig: &Rig, key: &str, value: Value, cx: &mut TestAppContext) {
        rig.settings
            .update(cx, |settings, cx| settings.set_raw(key, value, cx));
        cx.run_until_parked();
    }

    fn held(rig: &Rig, cx: &mut TestAppContext) -> Option<PreparedMascot> {
        rig.session
            .read_with(cx, |session, _| session.mascot().cloned())
    }

    fn decoded(variant: &str, mode: MascotMode) -> PreparedMascot {
        let data = MascotData::load(&store()).expect("the checkout has the export");
        let file_size = mascot::file_size_for(mode.size(), 2.0);
        PreparedMascot {
            mode,
            variant: variant.to_owned(),
            info: data.info(variant).cloned(),
            image: mascot::decode(
                &store(),
                &mascot::image_name(variant, file_size),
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
        assert!(
            held(&rig, cx).is_none(),
            "a hidden launcher holds no mascot"
        );
    }

    #[gpui::test]
    fn a_mascot_is_drawn_and_decoded_from_the_pack(cx: &mut TestAppContext) {
        let rig = rig_over(pack_store(), &[], cx);
        cx.update(|cx| show_mascot(2.0, cx));
        let held = held(&rig, cx).expect("a mascot is prepared from the pack");
        let expected = decoded(&held.variant, held.mode);
        assert_eq!(held.file_size, expected.file_size);
        assert_eq!(held.image.size(0), expected.image.size(0));
        assert_eq!(
            held.image.as_bytes(0),
            mascot::decode(
                &dir_store(),
                &mascot::image_name(&held.variant, held.file_size),
                false
            )
            .expect("the directory has the file")
            .as_bytes(0),
            "the pack gives the pixels of the file"
        );
    }

    #[gpui::test]
    fn a_pack_that_lacks_the_data_files_leaves_the_launcher_without_a_mascot(
        cx: &mut TestAppContext,
    ) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let rig = rig_over(
            Arc::new(MascotStore::open(tmp.path()).expect("an empty directory opens")),
            &[],
            cx,
        );
        cx.update(|cx| show_mascot(2.0, cx));
        assert!(held(&rig, cx).is_none());
    }

    #[gpui::test]
    fn showing_draws_and_decodes_the_mascot(cx: &mut TestAppContext) {
        let rig = shown_rig(&[], cx);
        let held = held(&rig, cx).expect("a mascot is prepared");
        assert_eq!(held.mode, MascotMode::Center);
        assert_eq!(held.file_size, 384, "192 points at a scale of 2");
        assert!(held.random);
    }

    #[gpui::test]
    fn the_file_size_follows_the_scale_passed_at_show(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        cx.update(|cx| show_mascot(1.0, cx));
        assert_eq!(held(&rig, cx).expect("held").file_size, 192);
        cx.update(|cx| show_mascot(2.0, cx));
        assert_eq!(held(&rig, cx).expect("held").file_size, 384);
    }

    #[gpui::test]
    fn every_show_draws_again(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        let mut variants = Vec::new();
        for _ in 0..4 {
            cx.update(|cx| show_mascot(2.0, cx));
            variants.push(held(&rig, cx).expect("held").variant);
        }
        variants.dedup();
        assert!(variants.len() > 1, "the draws differ: {variants:?}");
    }

    #[gpui::test]
    fn an_occasion_that_held_before_the_show_is_not_drawn_at_the_show(cx: &mut TestAppContext) {
        let rig = rig_with_random(store(), &[], Box::new(|| 0.0), cx);
        set_clock(christmas_eve());
        cx.update(|cx| show_mascot(2.0, cx));
        assert_eq!(
            held(&rig, cx)
                .and_then(|held| held.info)
                .map(|info| info.group),
            Some("Christmas".to_owned()),
            "at Christmas the first number takes the occasion"
        );
        cx.update(release_mascot);

        set_clock(noon());
        cx.update(|cx| show_mascot(2.0, cx));
        let group = held(&rig, cx)
            .and_then(|held| held.info)
            .map(|info| info.group);
        assert_ne!(
            group,
            Some("Christmas".to_owned()),
            "the occasion is over when the launcher opens"
        );
    }

    #[gpui::test]
    fn releasing_leaves_no_mascot_and_remembers_the_shown_character(cx: &mut TestAppContext) {
        let rig = shown_rig(&[], cx);
        let shown = held(&rig, cx).expect("a mascot is prepared");
        cx.update(release_mascot);
        let recent = rig
            .session
            .read_with(cx, |session, _| session.recent_characters().to_vec());
        let expected = shown.info.map_or(shown.variant, |info| info.character);
        assert_eq!(recent, [expected]);
        assert!(
            held(&rig, cx).is_none(),
            "a hidden launcher holds no mascot"
        );
    }

    #[gpui::test]
    fn releasing_with_random_off_remembers_nothing(cx: &mut TestAppContext) {
        let rig = shown_rig(&[("randomMascots", json!(false))], cx);
        cx.update(release_mascot);
        let recent = rig
            .session
            .read_with(cx, |session, _| session.recent_characters().len());
        assert_eq!(recent, 0);
        assert!(held(&rig, cx).is_none());
    }

    #[gpui::test]
    fn the_draw_is_logged_once_with_the_decode_time(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        let records = logged_during(|| cx.update(|cx| show_mascot(2.0, cx)));
        let shown = held(&rig, cx).expect("a mascot is prepared");
        assert_eq!(records.len(), 1, "{records:?}");
        assert_eq!(records[0].target, "torchsnap_app::mascot");
        assert_eq!(records[0].field("variant"), shown.variant);
        let decode_ms: f64 = records[0]
            .field("decode_ms")
            .parse()
            .expect("the decode time is a number");
        assert!(decode_ms > 0.0, "{decode_ms}");
    }

    // ---- settings changes ----

    #[gpui::test]
    fn settings_changes_while_hidden_leave_the_launcher_without_a_mascot(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        set(&rig, "mascotMode", json!("sidekick"), cx);
        set(&rig, "randomMascots", json!(false), cx);
        assert!(held(&rig, cx).is_none(), "the next show draws");
        cx.update(|cx| show_mascot(2.0, cx));
        let held = held(&rig, cx).expect("a mascot is prepared");
        assert_eq!(held.mode, MascotMode::Sidekick);
        assert_eq!(held.variant, ORIGINAL);
    }

    #[gpui::test]
    fn mascot_mode_off_removes_the_mascot_and_turning_it_on_draws_one(cx: &mut TestAppContext) {
        let rig = shown_rig(&[], cx);
        set(&rig, "mascotMode", json!("off"), cx);
        assert!(held(&rig, cx).is_none());
        set(&rig, "mascotMode", json!("sidekick"), cx);
        let held = held(&rig, cx).expect("a mascot is drawn again");
        assert_eq!(held.mode, MascotMode::Sidekick);
        assert_eq!(held.file_size, 192, "96 points at a scale of 2");
    }

    #[gpui::test]
    fn changing_the_mode_keeps_the_variant(cx: &mut TestAppContext) {
        let rig = shown_rig(&[], cx);
        let before = held(&rig, cx).expect("a mascot is prepared");
        set(&rig, "mascotMode", json!("sidekick"), cx);
        let after = held(&rig, cx).expect("a mascot is prepared");
        assert_eq!(after.variant, before.variant);
        assert_eq!(after.mode, MascotMode::Sidekick);
    }

    #[gpui::test]
    fn a_change_while_shown_decodes_at_the_scale_of_the_show(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        cx.update(|cx| show_mascot(1.0, cx));
        set(&rig, "mascotMode", json!("sidekick"), cx);
        assert_eq!(
            held(&rig, cx).expect("held").file_size,
            mascot::file_size_for(MascotMode::Sidekick.size(), 1.0)
        );
    }

    #[gpui::test]
    fn turning_nsfw_off_replaces_an_nsfw_variant_at_once(cx: &mut TestAppContext) {
        let rig = shown_rig(&[], cx);
        let nsfw = some_nsfw_variant();
        rig.session.update(cx, |session, cx| {
            session.replace_mascot(Some(decoded(&nsfw, MascotMode::Center)), cx);
        });
        set(&rig, "showNsfwMascots", json!(false), cx);
        let after = held(&rig, cx).expect("a mascot is prepared");
        assert_ne!(after.variant, nsfw);
        assert!(!after.info.expect("the variant is in the export").nsfw);
    }

    #[gpui::test]
    fn random_off_shows_the_original_and_random_on_draws_again(cx: &mut TestAppContext) {
        let rig = shown_rig(&[], cx);
        set(&rig, "randomMascots", json!(false), cx);
        let fixed = held(&rig, cx).expect("a mascot is prepared");
        assert_eq!(fixed.variant, ORIGINAL);
        assert!(!fixed.random);
        set(&rig, "randomMascots", json!(true), cx);
        assert!(held(&rig, cx).expect("a mascot is prepared").random);
    }

    #[gpui::test]
    fn two_changes_in_a_row_end_on_the_last_one(cx: &mut TestAppContext) {
        let rig = shown_rig(&[], cx);
        rig.settings.update(cx, |settings, cx| {
            settings.set_raw("mascotMode", json!("sidekick"), cx);
            settings.set_raw("mascotMode", json!("center"), cx);
        });
        cx.run_until_parked();
        assert_eq!(held(&rig, cx).expect("held").mode, MascotMode::Center);
    }
}
