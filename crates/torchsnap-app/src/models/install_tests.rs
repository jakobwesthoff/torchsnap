// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::test_support::ids::gid;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{AppContext as _, Entity, Subscription, TestAppContext};
use torchsnap_core::error::SharedError;
use torchsnap_install::InstallOrigin;
use torchsnap_install::pending::PendingKind;

use super::*;
use crate::test_support::install::{FakeInstall, pending_gadget, request};

struct Rig {
    fake: Arc<FakeInstall>,
    model: Entity<InstallModel>,
    notified: Rc<Cell<usize>>,
    arrivals: Rc<Cell<usize>>,
    _subscriptions: Vec<Subscription>,
}

fn rig(fake: Arc<FakeInstall>, cx: &mut TestAppContext) -> Rig {
    rig_on(fake, BlockingPool::TEST_EXECUTOR, cx)
}

fn rig_on(fake: Arc<FakeInstall>, pool: BlockingPool, cx: &mut TestAppContext) -> Rig {
    let port: Arc<dyn InstallPort> = fake.clone();
    let notified = Rc::new(Cell::new(0));
    let arrivals = Rc::new(Cell::new(0));
    let (counter, arrival_counter) = (notified.clone(), arrivals.clone());
    let model = cx.update(|cx| cx.new(|cx| InstallModel::with_pool(port, pool, cx)));
    let _subscriptions = cx.update(|cx| {
        vec![
            cx.observe(&model, move |_, _| counter.set(counter.get() + 1)),
            cx.subscribe(&model, move |_, _: &InstallRequestArrived, _| {
                arrival_counter.set(arrival_counter.get() + 1);
            }),
        ]
    });
    cx.run_until_parked();
    Rig {
        fake,
        model,
        notified,
        arrivals,
        _subscriptions,
    }
}

fn ids(rig: &Rig, cx: &mut TestAppContext) -> Vec<String> {
    rig.model.read_with(cx, |model, _| {
        model.requests().iter().map(|r| r.id.to_string()).collect()
    })
}

#[gpui::test]
fn the_queue_and_the_pending_changes_come_from_the_port(cx: &mut TestAppContext) {
    let fake = FakeInstall::new(
        vec![request("r1")],
        [("weather", pending_gadget(PendingKind::Installed))],
    );
    let rig = rig(fake, cx);
    assert_eq!(ids(&rig, cx), ["r1"]);
    let count = rig.model.read_with(cx, |model, _| model.pending().len());
    assert_eq!(count, 1);
}

#[gpui::test]
fn a_change_of_the_queue_shows_and_notifies(cx: &mut TestAppContext) {
    let rig = rig(FakeInstall::new(Vec::new(), []), cx);
    let before = rig.notified.get();
    rig.fake.set_queue(vec![request("r1"), request("r2")]);
    cx.run_until_parked();
    assert_eq!(ids(&rig, cx), ["r1", "r2"]);
    assert_eq!(rig.notified.get(), before + 1);
}

#[gpui::test]
fn a_change_of_the_pending_changes_shows_and_notifies(cx: &mut TestAppContext) {
    let rig = rig(FakeInstall::new(Vec::new(), []), cx);
    let before = rig.notified.get();
    rig.fake
        .set_pending([("weather", pending_gadget(PendingKind::Uninstalled))]);
    cx.run_until_parked();
    let kind = rig.model.read_with(cx, |model, _| {
        model.pending().get("weather").map(|gadget| gadget.kind)
    });
    assert_eq!(kind, Some(PendingKind::Uninstalled));
    assert_eq!(rig.notified.get(), before + 1);
}

#[gpui::test]
fn an_unchanged_snapshot_does_not_notify(cx: &mut TestAppContext) {
    let rig = rig(FakeInstall::new(vec![request("r1")], []), cx);
    let before = rig.notified.get();
    rig.fake.set_queue(vec![request("r1")]);
    cx.run_until_parked();
    assert_eq!(rig.notified.get(), before);
}

#[gpui::test]
fn a_request_arriving_in_an_empty_queue_is_announced_once(cx: &mut TestAppContext) {
    let rig = rig(FakeInstall::new(Vec::new(), []), cx);
    assert_eq!(rig.arrivals.get(), 0);

    rig.fake.set_queue(vec![request("r1")]);
    cx.run_until_parked();
    assert_eq!(rig.arrivals.get(), 1);

    // Still waiting: the user may have gone to another page on
    // purpose.
    rig.fake.set_queue(vec![request("r1"), request("r2")]);
    cx.run_until_parked();
    assert_eq!(rig.arrivals.get(), 1);

    rig.fake.set_queue(Vec::new());
    cx.run_until_parked();
    rig.fake.set_queue(vec![request("r3")]);
    cx.run_until_parked();
    assert_eq!(rig.arrivals.get(), 2);
}

#[gpui::test]
fn requests_waiting_at_the_start_count_as_an_arrival(cx: &mut TestAppContext) {
    let rig = rig(FakeInstall::new(vec![request("r1")], []), cx);
    assert_eq!(rig.arrivals.get(), 1);
}

#[gpui::test]
fn an_uninstall_goes_to_the_port_and_leaves_no_error(cx: &mut TestAppContext) {
    let rig = rig(FakeInstall::new(Vec::new(), []), cx);
    rig.model
        .update(cx, |model, cx| model.uninstall(&gid("weather"), cx));
    cx.run_until_parked();
    assert_eq!(rig.fake.calls(), ["uninstall weather"]);
    assert!(rig.model.read_with(cx, |model, _| model.error().is_none()));
}

#[gpui::test]
fn a_failed_uninstall_keeps_its_reason_until_dismissed(cx: &mut TestAppContext) {
    let rig = rig(FakeInstall::new(Vec::new(), []), cx);
    rig.fake.script_failure(
        "uninstall",
        PortError::caused_by("Could not remove", SharedError::msg("busy")),
    );
    rig.model
        .update(cx, |model, cx| model.uninstall(&gid("weather"), cx));
    cx.run_until_parked();
    let message = rig
        .model
        .read_with(cx, |model, _| model.error().map(|e| e.message.clone()));
    assert_eq!(message.as_deref(), Some("Could not remove"));

    rig.model.update(cx, |model, cx| model.dismiss_error(cx));
    assert!(rig.model.read_with(cx, |model, _| model.error().is_none()));
}

#[gpui::test]
fn an_uninstall_of_a_failed_load_goes_to_the_port_by_its_path(cx: &mut TestAppContext) {
    use crate::test_support::install::unloaded_archive;
    let rig = rig(FakeInstall::new(Vec::new(), []), cx);
    let path = unloaded_archive("weather");

    rig.model
        .update(cx, |model, cx| model.uninstall_unloaded(&path, cx));
    cx.run_until_parked();

    assert_eq!(
        rig.fake.calls(),
        ["uninstall-unloaded /data/gadgets/weather.torchsnap"]
    );
    assert!(rig.model.read_with(cx, |model, _| model.error().is_none()));
}

#[gpui::test]
fn a_second_uninstall_of_a_failed_load_while_the_first_runs_makes_no_second_call(
    cx: &mut TestAppContext,
) {
    use crate::test_support::install::unloaded_archive;
    let rig = rig(FakeInstall::new(Vec::new(), []), cx);
    let path = unloaded_archive("weather");

    let during = rig.model.update(cx, |model, cx| {
        model.uninstall_unloaded(&path, cx);
        model.uninstall_unloaded(&path, cx);
        model.is_uninstalling_unloaded(&path)
    });
    cx.run_until_parked();

    assert!(during, "the job is shown as running");
    assert_eq!(
        rig.fake.calls(),
        ["uninstall-unloaded /data/gadgets/weather.torchsnap"]
    );
    assert!(
        !rig.model
            .read_with(cx, |model, _| model.is_uninstalling_unloaded(&path))
    );
}

#[gpui::test]
fn a_failed_uninstall_of_a_failed_load_can_be_tried_again(cx: &mut TestAppContext) {
    use crate::test_support::install::unloaded_archive;
    let rig = rig(FakeInstall::new(Vec::new(), []), cx);
    let path = unloaded_archive("weather");
    rig.fake
        .script_failure("uninstall-unloaded", PortError::new("Busy"));
    rig.model
        .update(cx, |model, cx| model.uninstall_unloaded(&path, cx));
    cx.run_until_parked();
    assert!(
        !rig.model
            .read_with(cx, |model, _| model.is_uninstalling_unloaded(&path))
    );

    rig.model
        .update(cx, |model, cx| model.uninstall_unloaded(&path, cx));
    cx.run_until_parked();

    assert_eq!(rig.fake.calls().len(), 2);
}

#[gpui::test]
fn a_refused_uninstall_of_a_failed_load_shows_its_reason(cx: &mut TestAppContext) {
    use crate::test_support::install::unloaded_archive;
    let rig = rig(FakeInstall::new(Vec::new(), []), cx);
    rig.fake.script_failure(
        "uninstall-unloaded",
        PortError::new("The gadget was not uninstalled"),
    );

    rig.model.update(cx, |model, cx| {
        model.uninstall_unloaded(&unloaded_archive("weather"), cx)
    });
    cx.run_until_parked();

    let message = rig
        .model
        .read_with(cx, |model, _| model.error().map(|e| e.message.clone()));
    assert_eq!(message.as_deref(), Some("The gadget was not uninstalled"));
}

#[gpui::test]
fn the_model_names_the_id_of_an_archive_in_the_gadgets_directory(cx: &mut TestAppContext) {
    use crate::test_support::install::unloaded_archive;
    let rig = rig(FakeInstall::new(Vec::new(), []), cx);

    let (inside, outside) = rig.model.read_with(cx, |model, _| {
        (
            model.unloaded_gadget_id(&unloaded_archive("weather")),
            model.unloaded_gadget_id(Path::new("/elsewhere/weather.torchsnap")),
        )
    });

    assert_eq!(inside, Some(gid("weather")));
    assert_eq!(outside, None);
}

#[gpui::test]
fn an_undo_goes_to_the_port_and_a_failure_shows(cx: &mut TestAppContext) {
    let rig = rig(FakeInstall::new(Vec::new(), []), cx);
    rig.model
        .update(cx, |model, cx| model.undo(&gid("weather"), cx));
    cx.run_until_parked();
    assert_eq!(rig.fake.calls(), ["undo weather"]);

    rig.fake
        .script_failure("undo", PortError::new("Nothing to undo"));
    rig.model
        .update(cx, |model, cx| model.undo(&gid("weather"), cx));
    cx.run_until_parked();
    let message = rig
        .model
        .read_with(cx, |model, _| model.error().map(|e| e.message.clone()));
    assert_eq!(message.as_deref(), Some("Nothing to undo"));
}

#[gpui::test]
fn a_job_the_pool_lost_shows_its_sentence_and_the_background_task_text(cx: &mut TestAppContext) {
    let rig = rig_on(FakeInstall::new(Vec::new(), []), BlockingPool::FAILING, cx);

    rig.model
        .update(cx, |model, cx| model.uninstall(&gid("weather"), cx));
    cx.run_until_parked();

    let shown = rig
        .model
        .read_with(cx, |model, _| model.error().map(ToString::to_string));
    assert_eq!(
        shown.as_deref(),
        Some("Failed to uninstall the gadget: a background task failed")
    );
    assert!(rig.fake.calls().is_empty(), "the lost job never ran");
}

#[gpui::test]
fn an_uninstall_of_a_failed_load_the_pool_lost_shows_its_sentence_and_can_be_tried_again(
    cx: &mut TestAppContext,
) {
    use crate::test_support::install::unloaded_archive;
    let rig = rig_on(FakeInstall::new(Vec::new(), []), BlockingPool::FAILING, cx);
    let path = unloaded_archive("weather");

    rig.model
        .update(cx, |model, cx| model.uninstall_unloaded(&path, cx));
    cx.run_until_parked();

    let (shown, running) = rig.model.read_with(cx, |model, _| {
        (
            model.error().map(ToString::to_string),
            model.is_uninstalling_unloaded(&path),
        )
    });
    assert_eq!(
        shown.as_deref(),
        Some("Failed to uninstall the gadget: a background task failed")
    );
    assert!(!running, "the button comes back");
    assert!(rig.fake.calls().is_empty(), "the lost job never ran");
}

#[gpui::test]
fn a_restart_the_pool_lost_shows_its_sentence_and_the_background_task_text(
    cx: &mut TestAppContext,
) {
    let rig = rig_on(FakeInstall::new(Vec::new(), []), BlockingPool::FAILING, cx);

    rig.model.update(cx, |model, cx| model.restart(cx));
    cx.run_until_parked();

    let (shown, restarting) = rig.model.read_with(cx, |model, _| {
        (
            model.error().map(ToString::to_string),
            model.is_restarting(),
        )
    });
    assert_eq!(
        shown.as_deref(),
        Some("Torchsnap did not restart: a background task failed")
    );
    assert!(!restarting);
}

#[gpui::test]
fn dropping_the_model_ends_the_subscription(cx: &mut TestAppContext) {
    let rig = rig(FakeInstall::new(Vec::new(), []), cx);
    assert!(rig.fake.listening() >= 1);
    let Rig {
        fake,
        model,
        _subscriptions,
        ..
    } = rig;
    drop(_subscriptions);
    drop(model);
    cx.run_until_parked();
    // The pump task ends with its model; the next announcement finds
    // the receiver gone.
    fake.set_queue(vec![request("r1")]);
    cx.run_until_parked();
    assert_eq!(fake.listening(), 0);
}

fn calls_with_prefix(rig: &Rig, prefix: &str) -> Vec<String> {
    rig.fake
        .calls()
        .into_iter()
        .filter(|call| call.starts_with(prefix))
        .collect()
}

#[gpui::test]
fn picked_archives_go_to_the_port_with_their_origin(cx: &mut TestAppContext) {
    let rig = rig(FakeInstall::new(Vec::new(), []), cx);
    rig.model.update(cx, |model, cx| {
        model.submit_picked(
            vec![
                PathBuf::from("/d/a.torchsnap"),
                PathBuf::from("/d/b.TORCHSNAP"),
            ],
            InstallOrigin::SettingsDrop,
            cx,
        );
    });
    cx.run_until_parked();
    assert_eq!(
        calls_with_prefix(&rig, "submit"),
        ["submit SettingsDrop /d/a.torchsnap /d/b.TORCHSNAP"]
    );
    assert!(rig.model.read_with(cx, |model, _| model.error().is_none()));
}

#[gpui::test]
fn a_drop_with_a_file_that_is_no_archive_is_rejected_whole(cx: &mut TestAppContext) {
    let rig = rig(FakeInstall::new(Vec::new(), []), cx);
    rig.model.update(cx, |model, cx| {
        model.submit_picked(
            vec![
                PathBuf::from("/d/a.torchsnap"),
                PathBuf::from("/d/notes.txt"),
            ],
            InstallOrigin::SettingsDrop,
            cx,
        );
    });
    cx.run_until_parked();
    assert!(
        calls_with_prefix(&rig, "submit").is_empty(),
        "nothing queued"
    );
    let message = rig
        .model
        .read_with(cx, |model, _| model.error().map(|e| e.message.clone()));
    assert_eq!(
        message.as_deref(),
        Some("Only .torchsnap files can be installed as gadgets.")
    );
}

#[gpui::test]
fn an_empty_drop_does_nothing(cx: &mut TestAppContext) {
    let rig = rig(FakeInstall::new(Vec::new(), []), cx);
    rig.model.update(cx, |model, cx| {
        model.submit_picked(Vec::new(), InstallOrigin::SettingsDrop, cx)
    });
    cx.run_until_parked();
    assert!(rig.fake.calls().is_empty());
    assert!(rig.model.read_with(cx, |model, _| model.error().is_none()));
}

#[gpui::test]
fn opened_files_are_queued_and_other_paths_are_left_to_the_port(cx: &mut TestAppContext) {
    let rig = rig(FakeInstall::new(Vec::new(), []), cx);
    rig.model.update(cx, |model, cx| {
        model.submit_opened(
            vec![
                PathBuf::from("/d/a.torchsnap"),
                PathBuf::from("/d/notes.txt"),
            ],
            InstallOrigin::OsOpenFile,
            cx,
        );
    });
    cx.run_until_parked();
    assert_eq!(
        calls_with_prefix(&rig, "submit"),
        ["submit OsOpenFile /d/a.torchsnap /d/notes.txt"]
    );
    assert!(rig.model.read_with(cx, |model, _| model.error().is_none()));
}

#[gpui::test]
fn confirming_and_dismissing_go_to_the_port(cx: &mut TestAppContext) {
    let rig = rig(FakeInstall::new(vec![request("r1")], []), cx);
    rig.model.update(cx, |model, cx| {
        model.confirm(&InstallRequestId::new("r1"), cx)
    });
    rig.model.update(cx, |model, cx| {
        model.dismiss(&InstallRequestId::new("r2"), cx)
    });
    cx.run_until_parked();
    // The calls run side by side on the pool, so their order is open.
    let mut calls = rig.fake.calls();
    calls.sort();
    assert_eq!(calls, ["confirm r1", "dismiss r2"]);
}

#[gpui::test]
fn a_refused_confirm_leaves_no_banner_because_the_request_shows_it(cx: &mut TestAppContext) {
    let rig = rig(FakeInstall::new(vec![request("r1")], []), cx);
    rig.fake
        .script_failure("confirm", PortError::new("The gadget was not installed"));
    rig.model.update(cx, |model, cx| {
        model.confirm(&InstallRequestId::new("r1"), cx)
    });
    cx.run_until_parked();
    assert!(rig.model.read_with(cx, |model, _| model.error().is_none()));
}

#[gpui::test]
fn a_restart_asks_the_port_and_then_announces_that_the_app_should_quit(cx: &mut TestAppContext) {
    let rig = rig(FakeInstall::new(Vec::new(), []), cx);
    let quits = Rc::new(Cell::new(0));
    let counter = quits.clone();
    let _quit = cx.update(|cx| {
        cx.subscribe(&rig.model, move |_, _: &RestartStarted, _| {
            counter.set(counter.get() + 1);
        })
    });
    rig.model.update(cx, |model, cx| model.restart(cx));
    assert!(rig.model.read_with(cx, |model, _| model.is_restarting()));
    cx.run_until_parked();
    assert_eq!(rig.fake.calls(), ["restart "]);
    assert_eq!(quits.get(), 1);
}

#[gpui::test]
fn a_failed_restart_shows_its_reason_and_allows_another_try(cx: &mut TestAppContext) {
    let rig = rig(FakeInstall::new(Vec::new(), []), cx);
    rig.fake.script_failure(
        "restart",
        PortError::caused_by(
            "Torchsnap did not restart",
            SharedError::msg("not in an app bundle"),
        ),
    );
    rig.model.update(cx, |model, cx| model.restart(cx));
    cx.run_until_parked();
    let (message, restarting) = rig.model.read_with(cx, |model, _| {
        (
            model.error().map(|e| e.message.clone()),
            model.is_restarting(),
        )
    });
    assert_eq!(message.as_deref(), Some("Torchsnap did not restart"));
    assert!(!restarting);
}

#[gpui::test]
fn a_second_restart_press_while_one_runs_is_ignored(cx: &mut TestAppContext) {
    let rig = rig(FakeInstall::new(Vec::new(), []), cx);
    rig.model.update(cx, |model, cx| {
        model.restart(cx);
        model.restart(cx);
    });
    cx.run_until_parked();
    assert_eq!(calls_with_prefix(&rig, "restart"), ["restart "]);
}

#[gpui::test]
fn the_request_under_review_is_the_first_of_the_queue(cx: &mut TestAppContext) {
    let rig = rig(FakeInstall::new(vec![request("r1"), request("r2")], []), cx);
    let first = rig
        .model
        .read_with(cx, |model, _| model.under_review().map(|r| r.id.clone()));
    assert_eq!(first, Some(InstallRequestId::new("r1")));
    rig.fake.set_queue(vec![request("r2")]);
    cx.run_until_parked();
    let first = rig
        .model
        .read_with(cx, |model, _| model.under_review().map(|r| r.id.clone()));
    assert_eq!(first, Some(InstallRequestId::new("r2")));
}
