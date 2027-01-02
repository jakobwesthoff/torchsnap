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
//!   released, when it hides and when a settings change replaces the mascot.
//! - `reconcile` brings a held mascot in line with the settings. A change
//!   of `mascot_mode`, `random_mascots` or `show_nsfw_mascots` applies at once
//!   to the open launcher. Turning NSFW off replaces an NSFW variant in
//!   the same step. While the launcher is hidden a change does nothing:
//!   the next show draws with the new settings.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use gpui::{App, Global, RenderImage, Subscription};
use jiff::ZonedDateTime;
use torchsnap_base::settings::keys::{
    MascotMode as MascotModeKey, RandomMascots, SettingKey as _, ShowNsfwMascots,
};
use torchsnap_base::time::local_time;
use torchsnap_platform::{MainThreadPlatform, MascotStore};

use super::Launcher;
use super::mascot_data::{self, MascotData, ORIGINAL};
use crate::app_state::models;
use crate::location::{TimezoneCoordinates, system_location};
use crate::models::launcher_session::LauncherSession;
use crate::models::settings::{SettingChanged, SettingsModel};
use crate::shell::registry;
use crate::windows::launcher::parts::mascot::{self, MascotInfo, MascotMode};

/// The mascot the open launcher shows, already decoded.
#[derive(Clone)]
pub struct PreparedMascot {
    pub mode: MascotMode,
    pub variant: String,
    pub info: Option<MascotInfo>,
    pub image: Arc<RenderImage>,
    /// The edge of the WebP file the image was decoded from.
    pub file_size: u32,
    /// Whether `random_mascots` was on when the variant was drawn. With it
    /// off the variant is `original`, which is not a draw to remember.
    pub random: bool,
}

/// The scale assumed when no screen answers, which is a Retina display.
const FALLBACK_SCALE: f64 = 2.0;

/// The scale of the screen the launcher opens on, the one under the
/// cursor.
pub fn launch_scale() -> f64 {
    MainThreadPlatform::current()
        .and_then(|platform| platform.screens.cursor_display_or_primary())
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
/// comparison because a variant held under `random_mascots` off is the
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
    time_zones: Arc<TimezoneCoordinates>,
    store: Arc<MascotStore>,
    settings: gpui::Entity<SettingsModel>,
    session: gpui::Entity<LauncherSession>,
    random: Box<dyn FnMut() -> f64>,
    now: fn() -> ZonedDateTime,
    _settings_changed: Subscription,
}

impl Global for MascotLifecycle {}

/// Starts the lifecycle over the process-wide models. Without a readable
/// export the launcher shows no mascot.
pub fn init(store: Option<Arc<MascotStore>>, time_zones: Arc<TimezoneCoordinates>, cx: &mut App) {
    let Some(store) = store else {
        log::warn!("Could not show mascots: their export is not in the resources");
        return;
    };
    let models = models(cx);
    start(
        store,
        time_zones,
        models.settings,
        models.launcher_session,
        Box::new(rand::random),
        || local_time(SystemTime::now()),
        cx,
    );
}

pub(super) fn start(
    store: Arc<MascotStore>,
    time_zones: Arc<TimezoneCoordinates>,
    settings: gpui::Entity<SettingsModel>,
    session: gpui::Entity<LauncherSession>,
    random: Box<dyn FnMut() -> f64>,
    now: fn() -> ZonedDateTime,
    cx: &mut App,
) {
    let data = match MascotData::load(&store) {
        Ok(data) => Arc::new(data),
        Err(error) => {
            log::warn!(reason:% = format_args!("{error:#}"); "Could not show mascots: {error:#}");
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
        time_zones,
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
    let location = system_location(&lifecycle.time_zones);
    let recent = lifecycle.session.read(cx).recent_characters().to_vec();
    let draw = wanted.random.then(|| {
        let lifecycle = cx.global_mut::<MascotLifecycle>();
        data.draw(
            now,
            location,
            wanted.allow_nsfw,
            &recent,
            &mut lifecycle.random,
        )
    });
    let variant = draw
        .as_ref()
        .map_or_else(|| ORIGINAL.to_owned(), |draw| draw.variant.clone());
    let (prepared, decode_time) = decode(&variant, wanted.mode, wanted.random, scale, cx)?;
    if let Some(draw) = draw {
        mascot_data::log_draw(&draw, &recent, decode_time);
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
    let location = system_location(&lifecycle.time_zones);
    let recent = lifecycle.session.read(cx).recent_characters().to_vec();
    let variant = if wanted.random {
        let lifecycle = cx.global_mut::<MascotLifecycle>();
        data.draw(
            now,
            location,
            wanted.allow_nsfw,
            &recent,
            &mut lifecycle.random,
        )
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
) -> Option<(PreparedMascot, Duration)> {
    let lifecycle = cx.global::<MascotLifecycle>();
    let file_size = mascot::file_size_for(mode.size(), scale as f32);
    let name = mascot::image_name(variant, file_size);
    let info = lifecycle.data.info(variant).cloned();
    let started = Instant::now();
    let decoded = mascot::decode(&lifecycle.store, &name, mode == MascotMode::Sidekick);
    let decode_time = started.elapsed();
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
            decode_time,
        )),
        Err(error) => {
            log::warn!(variant:% = variant, reason:% = format_args!("{error:#}"); "Could not decode the mascot {variant}: {error:#}");
            None
        }
    }
}

#[cfg(test)]
#[path = "mascot_lifecycle_tests.rs"]
mod tests;
