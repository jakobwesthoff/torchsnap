// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::Cell;

use gpui::TestAppContext;
use torchsnap_updates::state::{Available, InstallOutcome, Phase};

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
        init_with(
            port,
            settings,
            BlockingPool::TEST_EXECUTOR,
            on_installed,
            cx,
        )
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
fn the_first_due_check_waits_for_the_delay_and_then_follows_every_tick(cx: &mut TestAppContext) {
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
        crate::windows::welcome::lifecycle::init(Arc::default(), cx);
        crate::windows::welcome::lifecycle::set_pending(cx);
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
        crate::windows::welcome::lifecycle::announce_finished(Some(Duration::from_secs(60)), cx);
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

    cx.update(|cx| crate::windows::welcome::lifecycle::announce_finished(None, cx));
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
    use torchsnap_install::pending::PendingKind;

    use crate::test_support::install::{FakeInstall, install_model, pending_gadget};

    let fake = FakeInstall::new(vec![], [("a", pending_gadget(PendingKind::Installed))]);
    let count = cx.update(|cx| {
        let model = install_model(fake.clone(), cx);
        crate::models::install::provide(model, cx);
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
