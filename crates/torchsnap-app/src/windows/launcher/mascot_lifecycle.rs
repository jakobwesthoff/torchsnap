// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which mascot the launcher holds ready, and when it changes.
//!
//! The launcher shows the mascot of `LauncherSession`. This module keeps
//! that one current:
//!
//! - After every dismiss it draws the next one, and once at start.
//! - A change of `mascotMode`, `randomMascots` or `showNsfwMascots`
//!   applies at once, also while the launcher is on screen. Turning NSFW
//!   off replaces an NSFW variant in the same step, so it never stays
//!   visible until the next dismiss.
//! - The WebP file is the smallest that covers the mascot at the scale of
//!   the screen the launcher opens on. The prepared image is decoded for
//!   the screen under the cursor and checked again when the window is
//!   placed.
//!
//! Decoding runs in the background. A newer request cancels an older one
//! that has not finished, so the model never receives a stale image.

use std::sync::Arc;

use chrono::{DateTime, FixedOffset, Local};
use gpui::{App, AppContext as _, Global, Subscription, Task};
use torchsnap_core::settings::keys::{
    MascotMode as MascotModeKey, RandomMascots, SettingKey as _, ShowNsfwMascots,
};
use torchsnap_platform::{MainThreadPlatform, MascotStore};

use super::mascot_data::{MascotData, ORIGINAL};
use crate::app_state::models;
use crate::models::launcher_session::{LauncherSession, PreparedMascot};
use crate::models::settings::{SettingChanged, SettingsModel};
use crate::shared::launcher_parts::mascot::{self, MascotMode};

/// The scale assumed when no screen answers, which is a Retina display.
const FALLBACK_SCALE: f64 = 2.0;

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
    /// The decode in flight. Replacing it cancels the older one.
    decoding: Option<Task<()>>,
    _settings_changed: Subscription,
}

impl Global for MascotLifecycle {}

/// Starts the lifecycle over the process-wide models and draws the first
/// mascot. Without a readable export the launcher shows none.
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

fn start(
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
        decoding: None,
        _settings_changed: subscription,
    });
    apply_settings(cx);
}

/// The launcher was dismissed: the mascot that was on screen counts as
/// shown and the next one is drawn.
pub fn prepare_next_mascot(cx: &mut App) {
    let Some(lifecycle) = cx.try_global::<MascotLifecycle>() else {
        return;
    };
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
    draw(cx);
}

/// The launcher is about to open on a screen of `scale`. A mascot decoded
/// for another scale is decoded again before the window shows it.
pub fn fit_to_screen(scale: f64, cx: &mut App) {
    let Some(lifecycle) = cx.try_global::<MascotLifecycle>() else {
        return;
    };
    let held = lifecycle.session.read(cx).mascot().cloned();
    let Some(held) = held else {
        return;
    };
    if held.file_size == mascot::file_size_for(held.mode.size(), scale as f32) {
        return;
    }
    decode_now(&held.variant, held.mode, held.random, scale, cx);
}

fn apply_settings(cx: &mut App) {
    let Some(lifecycle) = cx.try_global::<MascotLifecycle>() else {
        return;
    };
    let wanted = MascotSettings::read(lifecycle.settings.read(cx));
    let held = lifecycle.session.read(cx).mascot().cloned();
    match plan(held.as_ref(), wanted, &lifecycle.data) {
        Plan::Keep => {}
        Plan::Clear => {
            cx.global_mut::<MascotLifecycle>().decoding = None;
            replace(None, cx);
        }
        Plan::Draw => draw(cx),
        Plan::Redecode => {
            if let Some(held) = held {
                request(held.variant, wanted.mode, held.random, cx);
            }
        }
    }
}

/// Draws a variant for the current settings and decodes it.
fn draw(cx: &mut App) {
    let lifecycle = cx.global::<MascotLifecycle>();
    let wanted = MascotSettings::read(lifecycle.settings.read(cx));
    if wanted.mode == MascotMode::Off {
        cx.global_mut::<MascotLifecycle>().decoding = None;
        replace(None, cx);
        return;
    }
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
    request(variant, wanted.mode, wanted.random, cx);
}

// =========================================================
// Pixels
// =========================================================

/// The scale of the screen the launcher will open on: the one under the
/// cursor.
fn target_scale() -> f64 {
    MainThreadPlatform::current()
        .map(|platform| {
            platform.window.cursor_display().map_or_else(
                || platform.window.main_screen_scale(),
                |screen| screen.scale,
            )
        })
        .unwrap_or(FALLBACK_SCALE)
}

/// Decodes `variant` in the background and hands the result to the
/// session when it is ready.
fn request(variant: String, mode: MascotMode, random: bool, cx: &mut App) {
    let lifecycle = cx.global::<MascotLifecycle>();
    let file_size = mascot::file_size_for(mode.size(), target_scale() as f32);
    let name = mascot::image_name(&variant, file_size);
    let store = lifecycle.store.clone();
    let info = lifecycle.data.info(&variant).cloned();
    let task = cx.spawn(async move |cx| {
        let decoded = cx
            .background_spawn(
                async move { mascot::decode(&store, &name, mode == MascotMode::Sidekick) },
            )
            .await;
        match decoded {
            Ok(image) => cx.update(|cx| {
                replace(
                    Some(PreparedMascot {
                        mode,
                        variant,
                        info,
                        image,
                        file_size,
                        random,
                    }),
                    cx,
                );
            }),
            Err(error) => log::warn!("mascot {variant}: {error}"),
        }
    });
    cx.global_mut::<MascotLifecycle>().decoding = Some(task);
}

/// Decodes on the calling thread, for the moment a window is about to
/// show the mascot and cannot wait for a background task.
fn decode_now(variant: &str, mode: MascotMode, random: bool, scale: f64, cx: &mut App) {
    let lifecycle = cx.global_mut::<MascotLifecycle>();
    lifecycle.decoding = None;
    let file_size = mascot::file_size_for(mode.size(), scale as f32);
    let name = mascot::image_name(variant, file_size);
    let info = lifecycle.data.info(variant).cloned();
    match mascot::decode(&lifecycle.store, &name, mode == MascotMode::Sidekick) {
        Ok(image) => replace(
            Some(PreparedMascot {
                mode,
                variant: variant.to_owned(),
                info,
                image,
                file_size,
                random,
            }),
            cx,
        ),
        Err(error) => log::warn!("mascot {variant}: {error}"),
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
    use gpui::{Entity, TestAppContext};
    use serde_json::{Value, json};

    use super::*;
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

    /// The lifecycle over a settings model holding `initial` and a
    /// deterministic random source, with its first draw decoded.
    fn rig(initial: &[(&'static str, Value)], cx: &mut TestAppContext) -> Rig {
        rig_over(store(), initial, cx)
    }

    fn rig_over(
        store: Arc<MascotStore>,
        initial: &[(&'static str, Value)],
        cx: &mut TestAppContext,
    ) -> Rig {
        let rig = cx.update(|cx| {
            let settings = settings_model(FakeSettings::new(initial.iter().cloned()), cx);
            let session = cx.new(|_| LauncherSession::default());
            let mut state = 0.0_f64;
            start(
                store,
                settings.clone(),
                session.clone(),
                Box::new(move || {
                    state = (state + 0.618_033_988_75) % 1.0;
                    state
                }),
                noon,
                cx,
            );
            Rig { settings, session }
        });
        cx.run_until_parked();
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
    fn a_mascot_is_drawn_and_decoded_from_the_pack(cx: &mut TestAppContext) {
        let rig = rig_over(pack_store(), &[], cx);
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
        assert!(held(&rig, cx).is_none());
    }

    #[gpui::test]
    fn the_first_mascot_is_drawn_and_decoded_at_start(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        let held = held(&rig, cx).expect("a mascot is prepared");
        assert_eq!(held.mode, MascotMode::Center);
        assert_eq!(held.file_size, 384, "192 points at the fallback scale of 2");
        assert!(held.random);
    }

    #[gpui::test]
    fn mascot_mode_off_removes_the_mascot_and_turning_it_on_draws_one(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        set(&rig, "mascotMode", json!("off"), cx);
        assert!(held(&rig, cx).is_none());
        set(&rig, "mascotMode", json!("sidekick"), cx);
        let held = held(&rig, cx).expect("a mascot is drawn again");
        assert_eq!(held.mode, MascotMode::Sidekick);
        assert_eq!(held.file_size, 192, "96 points at the fallback scale of 2");
    }

    #[gpui::test]
    fn changing_the_mode_keeps_the_variant(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        let before = held(&rig, cx).expect("a mascot is prepared");
        set(&rig, "mascotMode", json!("sidekick"), cx);
        let after = held(&rig, cx).expect("a mascot is prepared");
        assert_eq!(after.variant, before.variant);
        assert_eq!(after.mode, MascotMode::Sidekick);
    }

    #[gpui::test]
    fn turning_nsfw_off_replaces_an_nsfw_variant_at_once(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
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
        let rig = rig(&[], cx);
        set(&rig, "randomMascots", json!(false), cx);
        let fixed = held(&rig, cx).expect("a mascot is prepared");
        assert_eq!(fixed.variant, ORIGINAL);
        assert!(!fixed.random);
        set(&rig, "randomMascots", json!(true), cx);
        assert!(held(&rig, cx).expect("a mascot is prepared").random);
    }

    #[gpui::test]
    fn a_dismiss_remembers_the_shown_character_and_draws_the_next(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        let shown = held(&rig, cx).expect("a mascot is prepared");
        cx.update(prepare_next_mascot);
        cx.run_until_parked();
        let character = rig
            .session
            .read_with(cx, |session, _| session.recent_characters().to_vec());
        let expected = shown.info.map_or(shown.variant, |info| info.character);
        assert_eq!(character, [expected]);
        assert!(held(&rig, cx).is_some());
    }

    #[gpui::test]
    fn a_dismiss_with_random_off_remembers_nothing(cx: &mut TestAppContext) {
        let rig = rig(&[("randomMascots", json!(false))], cx);
        cx.update(prepare_next_mascot);
        cx.run_until_parked();
        let recent = rig
            .session
            .read_with(cx, |session, _| session.recent_characters().len());
        assert_eq!(recent, 0);
    }

    #[gpui::test]
    fn the_file_size_follows_the_screen_the_window_opens_on(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        cx.update(|cx| fit_to_screen(1.0, cx));
        assert_eq!(held(&rig, cx).expect("held").file_size, 192);
        cx.update(|cx| fit_to_screen(2.0, cx));
        assert_eq!(held(&rig, cx).expect("held").file_size, 384);
    }

    #[gpui::test]
    fn a_newer_request_wins_over_an_unfinished_one(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        rig.settings.update(cx, |settings, cx| {
            settings.set_raw("mascotMode", json!("sidekick"), cx);
            settings.set_raw("mascotMode", json!("center"), cx);
        });
        cx.run_until_parked();
        assert_eq!(held(&rig, cx).expect("held").mode, MascotMode::Center);
    }
}
