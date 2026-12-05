// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The process-wide `UpdateModel` and the start steps of the updater:
//! the hidden verify mode (step 1), the model (step 15), the marker that
//! shows the launcher once after an update (step 20) and the schedule of
//! automatic checks (step 22).

pub mod commands;
pub mod verify_mode;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use gpui::{App, AppContext as _, Entity, Global};
use torchsnap_core::error::Chain;
use torchsnap_core::updates::marker;
use torchsnap_core::updates::schedule::{
    INTERVAL_OVERRIDE_VAR, SCHEDULER_TICK, STARTUP_DELAY, interval_from_env,
};

use crate::adapters::update::{
    CoreUpdate, UnavailableBackend, UpdateParts, check_context, feed_backend,
};
use crate::app_state::{self, AppState};
use crate::bridge::call::BlockingPool;
use crate::models::settings::SettingsModel;
use crate::models::update::{UpdateModel, UpdateModelEvent};
use crate::ports::update::UpdatePort;
use crate::shell::registry;
use crate::shell::spec::OpenRequest;

struct UpdateGlobal(Entity<UpdateModel>);

impl Global for UpdateGlobal {}

/// The update model. Panics before start step 15.
pub fn model(cx: &App) -> Entity<UpdateModel> {
    cx.global::<UpdateGlobal>().0.clone()
}

// =========================================================
// Step 1: the hidden verify mode
// =========================================================

/// The hidden `--verify-update` mode of `release-build`: verifies an
/// archive with the compiled-in key. Returns the exit code when this run
/// is that mode, before any other start step.
pub fn verify_mode() -> Option<i32> {
    verify_mode::run()
}

// =========================================================
// Step 15: the model
// =========================================================

/// Builds the update model over core's state machine and the feed
/// backend.
pub fn init(cx: &mut App) {
    let Some((data_dir, settings_store)) = crate::adapters::core::started_store(cx) else {
        log::error!("core did not start, so there is no update model");
        return;
    };
    let platform = cx.global::<AppState>().platform.clone();
    let pending = follow_pending_changes(cx);
    let backend = feed_backend(&platform).unwrap_or_else(|error| {
        log::error!("the updater is unavailable: {}", Chain(&error));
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

/// The update model, `None` before start step 15 or when core did not
/// start.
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
        None => log::warn!("there is no update model, so no check for updates can start"),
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
                torchsnap_core::best_effort::discard(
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
// Step 20: the marker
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
        None => log::warn!("the launcher is not registered, so it stays hidden after the update"),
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
// Step 22: the schedule
// =========================================================

/// Starts the automatic checks: the first one after the start-up delay,
/// then one look at the clock every tick.
pub fn start_schedule(cx: &mut App) {
    let interval = interval_from_env(std::env::var(INTERVAL_OVERRIDE_VAR).ok().as_deref());
    schedule_after_welcome(STARTUP_DELAY, interval, SCHEDULER_TICK, cx);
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
    if !crate::welcome::is_pending(cx) {
        run_schedule(model(cx), startup_delay, interval, tick, cx);
        return;
    }
    crate::welcome::on_finished(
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
mod tests {
    use std::cell::Cell;

    use gpui::TestAppContext;
    use torchsnap_core::updates::state::{Available, InstallOutcome, Phase};

    use super::*;
    use crate::test_support::settings::{FakeSettings, settings_model};
    use crate::test_support::update::FakeUpdate;

    // One counter per test thread: tests run in parallel, and a shared
    // counter would let one test reset another's.
    thread_local! {
        static SHOWN: Cell<usize> = const { Cell::new(0) };
        static QUIT: Cell<usize> = const { Cell::new(0) };
    }

    fn count_show(_: &mut App) {
        SHOWN.with(|shown| shown.set(shown.get() + 1));
    }

    #[gpui::test]
    fn the_marker_shows_the_launcher_once_and_is_consumed(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().expect("temp dir");
        marker::write(dir.path()).expect("writes");
        SHOWN.with(|shown| shown.set(0));

        cx.update(|cx| take_marker_with(dir.path(), count_show, cx));
        assert_eq!(SHOWN.with(Cell::get), 1, "the marker shows it");
        assert!(!dir.path().join(".show-launcher-after-update").exists());

        cx.update(|cx| take_marker_with(dir.path(), count_show, cx));
        assert_eq!(SHOWN.with(Cell::get), 1, "a second start shows nothing");
    }

    #[gpui::test]
    fn without_a_marker_the_launcher_stays_hidden(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().expect("temp dir");
        SHOWN.with(|shown| shown.set(0));
        cx.update(|cx| take_marker_with(dir.path(), count_show, cx));
        assert_eq!(SHOWN.with(Cell::get), 0);
    }

    fn quit_counter(_: &mut App) {
        QUIT.with(|quit| quit.set(quit.get() + 1));
    }

    /// An update the window offers; the install names its version.
    fn offered() -> Phase {
        Phase::Available(Available {
            installed: "0.16.0".into(),
            version: "0.17.0".into(),
            releases: vec![],
            pending_gadget_changes: 0,
            location_problem: None,
            download_url: String::new(),
        })
    }

    fn model_over(
        fake: &Arc<FakeUpdate>,
        on_installed: fn(&mut App),
        cx: &mut TestAppContext,
    ) -> Entity<UpdateModel> {
        let port: Arc<dyn UpdatePort> = fake.clone();
        cx.update(|cx| {
            let settings = settings_model(FakeSettings::new([]), cx);
            init_with(port, settings, BlockingPool::TestExecutor, on_installed, cx)
        })
    }

    #[gpui::test]
    fn a_finished_install_quits_the_app(cx: &mut TestAppContext) {
        let fake = FakeUpdate::new(offered());
        let model = model_over(&fake, quit_counter, cx);
        QUIT.with(|quit| quit.set(0));
        fake.set_install_outcome(InstallOutcome::Installed);

        model.update(cx, |model, cx| model.install(cx));
        cx.run_until_parked();

        assert_eq!(QUIT.with(Cell::get), 1);
    }

    #[gpui::test]
    fn a_failed_install_keeps_the_app_running(cx: &mut TestAppContext) {
        let fake = FakeUpdate::new(offered());
        let model = model_over(&fake, quit_counter, cx);
        QUIT.with(|quit| quit.set(0));
        fake.set_install_outcome(InstallOutcome::Failed);

        model.update(cx, |model, cx| model.install(cx));
        cx.run_until_parked();

        assert_eq!(QUIT.with(Cell::get), 0);
    }

    #[gpui::test]
    fn the_model_is_a_global(cx: &mut TestAppContext) {
        let fake = FakeUpdate::new(Phase::Checking);
        let built = model_over(&fake, quit_counter, cx);
        let found = cx.update(|cx| model(cx));
        assert_eq!(built, found);
    }

    #[gpui::test]
    fn the_first_due_check_waits_for_the_delay_and_then_follows_every_tick(
        cx: &mut TestAppContext,
    ) {
        let fake = FakeUpdate::new(Phase::Idle);
        let model = model_over(&fake, quit_counter, cx);
        cx.update(|cx| {
            run_schedule(
                model,
                Duration::from_secs(10),
                Duration::from_secs(86_400),
                Duration::from_secs(900),
                cx,
            );
        });

        cx.executor().advance_clock(Duration::from_secs(9));
        cx.run_until_parked();
        assert!(fake.calls().is_empty(), "nothing before the delay");

        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        assert_eq!(fake.calls(), ["check_if_due 86400"]);

        cx.executor().advance_clock(Duration::from_secs(900));
        cx.run_until_parked();
        assert_eq!(fake.calls().len(), 2, "one more per tick");
    }

    /// A welcome that opened at start and has not finished.
    fn pending_welcome(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::welcome::init(crate::test_support::welcome::FakeWelcome::new(), cx);
            crate::welcome::set_pending(cx);
        });
    }

    fn schedule(model: Entity<UpdateModel>, cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_global(UpdateGlobal(model));
            schedule_after_welcome(
                Duration::from_secs(10),
                Duration::from_secs(86_400),
                Duration::from_secs(900),
                cx,
            );
        });
    }

    #[gpui::test]
    fn without_a_welcome_the_schedule_starts_at_once(cx: &mut TestAppContext) {
        let fake = FakeUpdate::new(Phase::Idle);
        let model = model_over(&fake, quit_counter, cx);
        schedule(model, cx);
        cx.executor().advance_clock(Duration::from_secs(11));
        cx.run_until_parked();
        assert_eq!(fake.calls(), ["check_if_due 86400"]);
    }

    #[gpui::test]
    fn an_open_welcome_holds_the_first_check_back(cx: &mut TestAppContext) {
        let fake = FakeUpdate::new(Phase::Idle);
        let model = model_over(&fake, quit_counter, cx);
        pending_welcome(cx);
        schedule(model, cx);
        cx.executor().advance_clock(Duration::from_secs(3_600));
        cx.run_until_parked();
        assert!(fake.calls().is_empty(), "the welcome has not finished");
    }

    #[gpui::test]
    fn a_finished_welcome_starts_the_first_check_after_its_delay(cx: &mut TestAppContext) {
        let fake = FakeUpdate::new(Phase::Idle);
        let model = model_over(&fake, quit_counter, cx);
        pending_welcome(cx);
        schedule(model, cx);

        cx.update(|cx| {
            crate::welcome::announce_finished(Some(Duration::from_secs(60)), cx);
        });
        cx.executor().advance_clock(Duration::from_secs(59));
        cx.run_until_parked();
        assert!(fake.calls().is_empty(), "60 s after finishing, not before");

        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        assert_eq!(fake.calls(), ["check_if_due 86400"]);
    }

    #[gpui::test]
    fn a_welcome_finished_with_checks_off_leaves_the_startup_delay(cx: &mut TestAppContext) {
        let fake = FakeUpdate::new(Phase::Idle);
        let model = model_over(&fake, quit_counter, cx);
        pending_welcome(cx);
        schedule(model, cx);

        cx.update(|cx| crate::welcome::announce_finished(None, cx));
        cx.executor().advance_clock(Duration::from_secs(11));
        cx.run_until_parked();
        assert_eq!(fake.calls(), ["check_if_due 86400"]);
    }

    #[gpui::test]
    fn the_schedule_ends_with_the_model(cx: &mut TestAppContext) {
        let fake = FakeUpdate::new(Phase::Idle);
        let model = model_over(&fake, quit_counter, cx);
        cx.update(|cx| {
            run_schedule(
                model.clone(),
                Duration::from_secs(10),
                Duration::from_secs(86_400),
                Duration::from_secs(900),
                cx,
            );
            // The global holds the model too.
            cx.remove_global::<UpdateGlobal>();
        });
        drop(model);
        cx.run_until_parked();

        cx.executor().advance_clock(Duration::from_secs(3_600));
        cx.run_until_parked();
        assert!(fake.calls().is_empty(), "a dropped model is not asked");
    }

    #[gpui::test]
    fn the_pending_gadget_count_follows_the_install_model(cx: &mut TestAppContext) {
        use torchsnap_core::gadget_install::pending::PendingKind;

        use crate::test_support::install::{FakeInstall, install_model, pending_gadget};

        let fake = FakeInstall::new(vec![], [("a", pending_gadget(PendingKind::Installed))]);
        let count = cx.update(|cx| {
            let model = install_model(fake.clone(), cx);
            crate::install::provide(model, cx);
            follow_pending_changes(cx)
        });
        assert_eq!(count.load(Ordering::Relaxed), 1, "the first read");

        fake.set_pending([
            ("a", pending_gadget(PendingKind::Installed)),
            ("b", pending_gadget(PendingKind::Uninstalled)),
        ]);
        cx.run_until_parked();
        assert_eq!(count.load(Ordering::Relaxed), 2, "a change");
    }

    #[gpui::test]
    fn without_an_install_model_nothing_is_pending(cx: &mut TestAppContext) {
        let count = cx.update(follow_pending_changes);
        assert_eq!(count.load(Ordering::Relaxed), 0);
    }
}
