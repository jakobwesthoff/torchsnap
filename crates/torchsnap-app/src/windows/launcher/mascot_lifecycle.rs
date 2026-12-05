// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which mascot the launcher shows, and when it changes.
//!
//! The launcher window owns the mascot it shows and drops it with itself.
//! This module decides which mascot that is and keeps track of which
//! characters were on screen lately, in `LauncherSession`:
//!
//! - `pick` draws at the time of opening, so an occasion decides by the
//!   moment the user sees the mascot, and decodes the WebP file on the
//!   calling thread before the window opens. The file is the smallest
//!   that covers the mascot at the scale of the screen the launcher opens
//!   on. A decode takes a few milliseconds.
//! - `remember` records the character of a mascot that was on screen, so
//!   the next draws avoid it. The launcher calls it when the window is
//!   released and when a settings change replaces the mascot.
//! - `reconcile` brings a held mascot in line with the settings. A change
//!   of `mascotMode`, `randomMascots` or `showNsfwMascots` applies at once
//!   to the open launcher, and a launcher that comes back from its
//!   fade-out reconciles too. Turning NSFW off replaces an NSFW variant in
//!   the same step. While the launcher is hidden a change does nothing:
//!   the next show draws with the new settings.

use std::sync::Arc;
use std::time::Instant;

use chrono::{DateTime, FixedOffset, Local};
use gpui::{App, Global, RenderImage, Subscription};
use torchsnap_core::settings::keys::{
    MascotMode as MascotModeKey, RandomMascots, SettingKey as _, ShowNsfwMascots,
};
use torchsnap_platform::{MainThreadPlatform, MascotStore};

use super::Launcher;
use super::mascot_data::{self, MascotData, ORIGINAL};
use crate::app_state::models;
use crate::models::launcher_session::LauncherSession;
use crate::models::settings::{SettingChanged, SettingsModel};
use crate::shared::launcher_parts::mascot::{self, MascotInfo, MascotMode};
use crate::shell::registry;

/// The mascot the open launcher shows, already decoded.
#[derive(Clone)]
pub struct PreparedMascot {
    pub mode: MascotMode,
    pub variant: String,
    pub info: Option<MascotInfo>,
    pub image: Arc<RenderImage>,
    /// The edge of the WebP file the image was decoded from.
    pub file_size: u32,
    /// Whether `randomMascots` was on when the variant was drawn. With it
    /// off the variant is `original`, which is not a draw to remember.
    pub random: bool,
}

/// The scale assumed when no screen answers, which is a Retina display.
const FALLBACK_SCALE: f64 = 2.0;

/// The scale of the screen the launcher opens on, the one under the
/// cursor.
pub fn launch_scale() -> f64 {
    MainThreadPlatform::current()
        .and_then(|platform| crate::shell::present::panel_screen(&platform))
        .map_or(FALLBACK_SCALE, |screen| screen.scale)
}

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
        _settings_changed: subscription,
    });
}

/// Draws the mascot for a launcher that opens now, on a screen of `scale`,
/// and decodes it. `None` when the mode is off, there is no export or the
/// file does not decode.
pub fn pick(scale: f64, cx: &mut App) -> Option<PreparedMascot> {
    let lifecycle = cx.try_global::<MascotLifecycle>()?;
    let wanted = MascotSettings::read(lifecycle.settings.read(cx));
    if wanted.mode == MascotMode::Off {
        return None;
    }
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
    let (prepared, decode_ms) = decode(&variant, wanted.mode, wanted.random, scale, cx)?;
    if let Some(draw) = draw {
        mascot_data::log_draw(&draw, &recent, decode_ms);
    }
    Some(prepared)
}

/// Records that `shown` was on screen, so the next draws avoid its
/// character. A variant that was not drawn is not a draw to remember.
pub fn remember(shown: &PreparedMascot, cx: &mut App) {
    let Some(lifecycle) = cx.try_global::<MascotLifecycle>() else {
        return;
    };
    if !shown.random {
        return;
    }
    let character = lifecycle.data.character_of(&shown.variant).to_owned();
    let session = lifecycle.session.clone();
    session.update(cx, |session, _| session.remember_character(&character));
}

/// The mascot a launcher that holds `held` shows under the current
/// settings, on a screen of `scale`. A mascot the settings replace by a
/// draw, or remove, was on screen and is remembered first.
pub fn reconcile(
    held: Option<&PreparedMascot>,
    scale: f64,
    cx: &mut App,
) -> Option<PreparedMascot> {
    let lifecycle = cx.try_global::<MascotLifecycle>()?;
    let wanted = MascotSettings::read(lifecycle.settings.read(cx));
    let data = lifecycle.data.clone();
    match plan(held, wanted, &data) {
        Plan::Keep => {
            let held = held?;
            // The window may have moved to a screen of another scale.
            let file_size = mascot::file_size_for(held.mode.size(), scale as f32);
            if held.file_size == file_size {
                return Some(held.clone());
            }
            decode(&held.variant, held.mode, held.random, scale, cx)
                .map(|(redecoded, _)| redecoded)
                .or_else(|| Some(held.clone()))
        }
        Plan::Clear => {
            remember_held(held, cx);
            None
        }
        Plan::Redecode => {
            let held = held?;
            decode(&held.variant, wanted.mode, held.random, scale, cx)
                .map(|(redecoded, _)| redecoded)
                .or_else(|| Some(held.clone()))
        }
        Plan::Draw => match redraw(wanted, scale, cx) {
            Some(drawn) => {
                remember_held(held, cx);
                Some(drawn)
            }
            // The mascot on screen stays when no other can be shown.
            None => held.cloned(),
        },
    }
}

fn remember_held(held: Option<&PreparedMascot>, cx: &mut App) {
    if let Some(held) = held {
        remember(held, cx);
    }
}

/// A change of the mascot settings while a launcher is open: the open
/// window brings its mascot in line.
fn apply_settings(cx: &mut App) {
    let Some(handle) = registry::window_handle::<Launcher>(cx) else {
        return;
    };
    // The update fails only when the window is already gone.
    torchsnap_ui::released::ignore_released(handle.update(cx, |launcher, window, cx| {
        launcher.apply_mascot_settings(f64::from(window.scale_factor()), window, cx)
    }));
}

/// Draws a variant for the settings of a change while the launcher is
/// open and decodes it.
fn redraw(wanted: MascotSettings, scale: f64, cx: &mut App) -> Option<PreparedMascot> {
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
    decode(&variant, wanted.mode, wanted.random, scale, cx).map(|(prepared, _)| prepared)
}

// =========================================================
// Pixels
// =========================================================

/// Decodes `variant` on the calling thread for a screen of `scale`.
/// Returns the mascot and the time the decode took in milliseconds, or
/// `None` when the file did not decode.
fn decode(
    variant: &str,
    mode: MascotMode,
    random: bool,
    scale: f64,
    cx: &App,
) -> Option<(PreparedMascot, f64)> {
    let lifecycle = cx.global::<MascotLifecycle>();
    let file_size = mascot::file_size_for(mode.size(), scale as f32);
    let name = mascot::image_name(variant, file_size);
    let info = lifecycle.data.info(variant).cloned();
    let started = Instant::now();
    let decoded = mascot::decode(&lifecycle.store, &name, mode == MascotMode::Sidekick);
    let decode_ms = started.elapsed().as_secs_f64() * 1000.0;
    match decoded {
        Ok(image) => Some((
            PreparedMascot {
                mode,
                variant: variant.to_owned(),
                info,
                image,
                file_size,
                random,
            },
            decode_ms,
        )),
        Err(error) => {
            log::warn!("mascot {variant}: {error:#}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use gpui::{AppContext as _, Entity, TestAppContext};
    use serde_json::{Value, json};

    use super::*;
    use crate::test_support::log_capture::logged_during;
    use crate::test_support::mascot_set::{dir_store, pack_store};
    use crate::test_support::settings::{FakeSettings, settings_model};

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
        let rig = shown_rig(&[("randomMascots", json!(false))], cx);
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
        let decode_ms: f64 = records[0]
            .field("decode_ms")
            .parse()
            .expect("the decode time is a number");
        assert!(decode_ms > 0.0, "{decode_ms}");
    }

    // ---- settings changes ----

    #[gpui::test]
    fn settings_changes_while_hidden_are_read_by_the_next_show(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        rig.settings.update(cx, |settings, cx| {
            settings.set_raw("mascotMode", json!("sidekick"), cx);
            settings.set_raw("randomMascots", json!(false), cx);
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
        set(&rig, "mascotMode", json!("off"), cx);
        assert!(held(&rig).is_none());
        set(&rig, "mascotMode", json!("sidekick"), cx);
        let held = held(&rig).expect("a mascot is drawn again");
        assert_eq!(held.mode, MascotMode::Sidekick);
        assert_eq!(held.file_size, 192, "96 points at a scale of 2");
    }

    #[gpui::test]
    fn changing_the_mode_keeps_the_variant(cx: &mut TestAppContext) {
        let rig = shown_rig(&[], cx);
        let before = held(&rig).expect("a mascot is prepared");
        set(&rig, "mascotMode", json!("sidekick"), cx);
        let after = held(&rig).expect("a mascot is prepared");
        assert_eq!(after.variant, before.variant);
        assert_eq!(after.mode, MascotMode::Sidekick);
    }

    #[gpui::test]
    fn a_change_while_shown_decodes_at_the_scale_of_the_show(cx: &mut TestAppContext) {
        let rig = rig(&[], cx);
        show(&rig, 1.0, cx);
        set(&rig, "mascotMode", json!("sidekick"), cx);
        assert_eq!(
            held(&rig).expect("held").file_size,
            mascot::file_size_for(MascotMode::Sidekick.size(), 1.0)
        );
    }

    #[gpui::test]
    fn turning_nsfw_off_replaces_an_nsfw_variant_at_once(cx: &mut TestAppContext) {
        let rig = shown_rig(&[], cx);
        let nsfw = some_nsfw_variant();
        *rig.held.borrow_mut() = Some(decoded(&nsfw, MascotMode::Center));
        set(&rig, "showNsfwMascots", json!(false), cx);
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

        set(&rig, "showNsfwMascots", json!(false), cx);
        assert_eq!(recent(&rig, cx), [character], "replaced by a draw");

        set(&rig, "mascotMode", json!("off"), cx);
        let drawn = recent(&rig, cx);
        assert_eq!(drawn.len(), 2, "removed by the mode: {drawn:?}");

        release(&rig, cx);
        assert_eq!(recent(&rig, cx).len(), 2, "nothing is held to remember");
    }

    #[gpui::test]
    fn a_mascot_whose_replacement_does_not_exist_is_kept_and_not_remembered(
        cx: &mut TestAppContext,
    ) {
        // A store with the data files and none of the images: a draw has
        // nothing to decode.
        let data_only = tempfile::tempdir().expect("tempdir");
        for file in [
            "mascots.json",
            "mascot-groups.json",
            "timezone-coordinates.json",
        ] {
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

        set(&rig, "showNsfwMascots", json!(false), cx);

        let kept = held(&rig).expect("the mascot stays when no other can be drawn");
        assert_eq!(kept.variant, nsfw.variant);
        assert!(recent(&rig, cx).is_empty(), "nothing replaced it");
    }

    #[gpui::test]
    fn a_mascot_that_only_changes_its_mode_is_not_remembered(cx: &mut TestAppContext) {
        let rig = shown_rig(&[], cx);
        set(&rig, "mascotMode", json!("sidekick"), cx);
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
        set(&rig, "randomMascots", json!(false), cx);
        let fixed = held(&rig).expect("a mascot is prepared");
        assert_eq!(fixed.variant, ORIGINAL);
        assert!(!fixed.random);
        set(&rig, "randomMascots", json!(true), cx);
        assert!(held(&rig).expect("a mascot is prepared").random);
    }

    #[gpui::test]
    fn two_changes_in_a_row_end_on_the_last_one(cx: &mut TestAppContext) {
        let rig = shown_rig(&[], cx);
        rig.settings.update(cx, |settings, cx| {
            settings.set_raw("mascotMode", json!("sidekick"), cx);
            settings.set_raw("mascotMode", json!("center"), cx);
        });
        cx.run_until_parked();
        assert_eq!(held(&rig).expect("held").mode, MascotMode::Center);
    }
}
