// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The process-wide `UpdateModel` and what the updater does at the start:
//! the hidden verify mode, the model, the marker that shows the launcher
//! once after an update and the schedule of automatic checks.

pub mod commands;
pub mod verify_mode;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use gpui::{App, AppContext as _, Entity, Global};
use torchsnap_base::error::Chain;
use torchsnap_updates::marker;
use torchsnap_updates::schedule::{
    INTERVAL_OVERRIDE_VAR, SCHEDULER_INTERVAL, STARTUP_DELAY, interval_from_env,
};

use crate::adapters::update::{
    CoreUpdate, UnavailableBackend, UpdateParts, check_context, feed_backend,
};
use crate::app::app_state::{self, AppState};
use crate::bridge::call::BlockingPool;
use crate::models::settings::SettingsModel;
use crate::models::update::{UpdateModel, UpdateModelEvent};
use crate::ports::update::UpdatePort;
use crate::shell::registry;
use crate::shell::spec::OpenRequest;

struct UpdateGlobal(Entity<UpdateModel>);

impl Global for UpdateGlobal {}

/// The update model. Panics before the `feature_models` step of the start.
pub fn model(cx: &App) -> Entity<UpdateModel> {
    cx.global::<UpdateGlobal>().0.clone()
}

// =========================================================
// The hidden verify mode
// =========================================================

/// The hidden `--verify-update` mode of `release-build`: verifies an
/// archive with the compiled-in key. Returns the exit code when this run
/// is that mode, before anything else of the start.
pub fn verify_mode() -> Option<i32> {
    verify_mode::run()
}

// =========================================================
// The model
// =========================================================

/// Builds the update model over core's state machine and the feed
/// backend.
pub fn init(cx: &mut App) {
    let Some((data_dir, settings_store)) = crate::adapters::core::started_store(cx) else {
        log::error!("Could not set up updates: the core did not start");
        return;
    };
    let platform = cx.global::<AppState>().platform.clone();
    let pending = follow_pending_changes(cx);
    let backend = feed_backend(&platform).unwrap_or_else(|error| {
        log::error!(reason:% = Chain(&error); "Could not set up the updater: {}", Chain(&error));
        Arc::new(UnavailableBackend::new(error))
    });
    let port = Arc::new(CoreUpdate::new(
        backend,
        UpdateParts {
            settings: settings_store,
            data_dir,
            context: check_context(&platform),
            pending_gadget_changes: {
                let pending = pending.clone();
                Box::new(move || pending.load(Ordering::Relaxed))
            },
        },
    ));
    let settings = app_state::models(cx).settings;
    init_with(port, settings, BlockingPool::Core, app_state::quit, cx);
    commands::register(cx);
}

/// The number of gadget changes the restart will apply, kept current from
/// `InstallModel`. The state machine reads it on a pool thread, where the
/// model itself is out of reach.
fn follow_pending_changes(cx: &mut App) -> Arc<AtomicUsize> {
    let count = Arc::new(AtomicUsize::new(0));
    let Some(install) = crate::install::try_model(cx) else {
        return count;
    };
    count.store(install.read(cx).pending().len(), Ordering::Relaxed);
    let shared = count.clone();
    cx.observe(&install, move |install, cx| {
        shared.store(install.read(cx).pending().len(), Ordering::Relaxed);
    })
    .detach();
    count
}

/// The update model, `None` before the `feature_models` step or when core did
/// not start.
pub fn try_model(cx: &App) -> Option<Entity<UpdateModel>> {
    cx.try_global::<UpdateGlobal>()
        .map(|global| global.0.clone())
}

/// Starts a manual check, for every control that offers one. The model
/// asks for its window itself once the check is under way, so callers
/// open nothing.
pub fn check_for_updates(cx: &mut App) {
    match try_model(cx) {
        Some(model) => model.update(cx, |model, cx| model.check_now(cx)),
        None => log::warn!("Could not check for updates: there is no update model"),
    }
}

/// Builds the model over `port` and makes the app quit through
/// `on_installed` once an install has put the new bundle in place.
pub fn init_with(
    port: Arc<dyn UpdatePort>,
    settings: Entity<SettingsModel>,
    pool: BlockingPool,
    on_installed: fn(&mut App),
    cx: &mut App,
) -> Entity<UpdateModel> {
    let model = cx.new(|cx| UpdateModel::with_pool(port, settings, pool, cx));
    cx.subscribe(&model, move |_, event, cx| {
        match event {
            UpdateModelEvent::Installed => on_installed(cx),
            // `open` logs a failure itself.
            UpdateModelEvent::ShowWindow => {
                torchsnap_base::best_effort::discard(
                    registry::open(OpenRequest::Update, cx),
                    "open logs its own failure",
                );
            }
        }
    })
    .detach();
    cx.set_global(UpdateGlobal(model.clone()));
    model
}

// =========================================================
// The marker
// =========================================================

/// Takes `.show-launcher-after-update` and shows the launcher once.
pub fn take_marker(cx: &mut App) {
    let Some((data_dir, _)) = crate::adapters::core::started_store(cx) else {
        return;
    };
    take_marker_with(&data_dir, show_launcher, cx);
}

/// Shows the launcher the way a hotkey would, so the update marker needs
/// no path of its own into the launcher.
fn show_launcher(cx: &mut App) {
    match registry::launcher_control(cx) {
        Some(launcher) => (launcher.show)(cx),
        None => log::warn!("Could not show the launcher after the update: it is not registered"),
    }
}

/// Removes the marker in `data_dir`. When it was there, calls `show`.
/// The marker is gone either way, so a launcher that fails to show does
/// not come back on every start.
pub fn take_marker_with(data_dir: &Path, show: impl FnOnce(&mut App), cx: &mut App) {
    if marker::take(data_dir) {
        show(cx);
    }
}

// =========================================================
// The schedule
// =========================================================

/// Starts the automatic checks: the first one after the start-up delay,
/// then one look at the clock every tick.
pub fn start_schedule(cx: &mut App) {
    let interval = interval_from_env(std::env::var(INTERVAL_OVERRIDE_VAR).ok().as_deref());
    schedule_after_welcome(STARTUP_DELAY, interval, SCHEDULER_INTERVAL, cx);
}

/// Runs the schedule with `startup_delay`, unless the welcome is open: a
/// first-day user is then still choosing whether to be asked at all, so
/// the schedule waits for the welcome to finish and takes the delay it
/// names (60 s with checks on). With checks off it falls back to
/// `startup_delay`; `check_if_due` itself skips the check while the
/// setting is off, and the schedule stays alive for a user who turns
/// checks on later.
fn schedule_after_welcome(
    startup_delay: Duration,
    interval: Duration,
    tick: Duration,
    cx: &mut App,
) {
    if !crate::windows::welcome::lifecycle::is_pending(cx) {
        run_schedule(model(cx), startup_delay, interval, tick, cx);
        return;
    }
    crate::windows::welcome::lifecycle::on_finished(
        move |first_check, cx| {
            let delay = first_check.unwrap_or(startup_delay);
            run_schedule(model(cx), delay, interval, tick, cx);
        },
        cx,
    );
}

/// Asks the model for a due check after `first_delay` and then every
/// `tick`, until the model is gone.
pub fn run_schedule(
    model: Entity<UpdateModel>,
    first_delay: Duration,
    interval: Duration,
    tick: Duration,
    cx: &mut App,
) {
    // The task holds the model weakly: it ends with the model instead of
    // keeping it alive.
    let model = model.downgrade();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(first_delay).await;
        loop {
            if model
                .update(cx, |model, cx| model.check_if_due(interval, cx))
                .is_err()
            {
                break;
            }
            cx.background_executor().timer(tick).await;
        }
    })
    .detach();
}

#[cfg(test)]
mod tests;
