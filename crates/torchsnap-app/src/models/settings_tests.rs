// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;
use serde_json::json;
use torchsnap_base::settings::keys::{FrecencyEnabled, UpdatesSkippedVersion};

use super::*;
use crate::shell::registry;
use crate::shell::spec::{OpenRequest, Presentation, WindowId, WindowSpec};
use crate::test_support::settings::FakeSettings;

/// The model over `fake`, its writes on the test executor, and every
/// event it emits.
struct Rig {
    model: Entity<SettingsModel>,
    changed: Arc<std::sync::Mutex<Vec<String>>>,
    failed: Arc<std::sync::Mutex<Vec<SettingsSaveFailed>>>,
    saved: Arc<std::sync::Mutex<usize>>,
    _subscriptions: Vec<gpui::Subscription>,
}

fn rig(fake: &Arc<FakeSettings>, cx: &mut TestAppContext) -> Rig {
    rig_on(fake, BlockingPool::TEST_EXECUTOR, cx)
}

fn rig_on(fake: &Arc<FakeSettings>, pool: BlockingPool, cx: &mut TestAppContext) -> Rig {
    let port: Arc<dyn SettingsPort> = fake.clone();
    let changed = Arc::new(std::sync::Mutex::new(Vec::new()));
    let failed = Arc::new(std::sync::Mutex::new(Vec::new()));
    let saved = Arc::new(std::sync::Mutex::new(0));
    cx.update(|cx| {
        let model = cx.new(|cx| SettingsModel::with_pool(port, pool, cx));
        let on_change = changed.clone();
        let on_failure = failed.clone();
        let on_saved = saved.clone();
        let subscriptions = vec![
            cx.subscribe(&model, move |_, event: &SettingChanged, _| {
                on_change
                    .lock()
                    .expect("no panics while held")
                    .push(event.key.clone());
            }),
            cx.subscribe(&model, move |_, event: &SettingsSaveFailed, _| {
                on_failure
                    .lock()
                    .expect("no panics while held")
                    .push(event.clone());
            }),
            cx.subscribe(&model, move |_, _: &SettingsSaved, _| {
                *on_saved.lock().expect("no panics while held") += 1;
            }),
        ];
        Rig {
            model,
            changed,
            failed,
            saved,
            _subscriptions: subscriptions,
        }
    })
}

impl Rig {
    fn changed(&self) -> Vec<String> {
        self.changed.lock().expect("no panics while held").clone()
    }

    fn failed(&self) -> Vec<SettingsSaveFailed> {
        self.failed.lock().expect("no panics while held").clone()
    }

    fn saved(&self) -> usize {
        *self.saved.lock().expect("no panics while held")
    }

    fn failure(&self, cx: &mut TestAppContext) -> Option<PortError> {
        self.model
            .read_with(cx, |model, _| model.save_failure().cloned())
    }

    fn set_raw(&self, key: &str, value: Value, cx: &mut TestAppContext) {
        self.model
            .update(cx, |model, cx| model.set_raw(key, value, cx));
    }

    fn raw(&self, key: &str, cx: &mut TestAppContext) -> Option<Value> {
        self.model
            .read_with(cx, |model, _| model.get_raw(key).cloned())
    }

    fn is_writing(&self, cx: &mut TestAppContext) -> bool {
        self.model.read_with(cx, |model, _| model.is_writing())
    }
}

/// Whether the model awaits no echo of any write.
fn pending_is_empty(rig: &Rig, cx: &mut TestAppContext) -> bool {
    rig.model.read_with(cx, |model, _| model.pending.is_empty())
}

/// Lets the quiet period pass and every drain and echo finish.
fn settle(cx: &mut TestAppContext) {
    cx.executor().advance_clock(QUIET_PERIOD);
    cx.run_until_parked();
}

#[gpui::test]
fn a_set_shows_at_once_and_reaches_the_store_after_the_quiet_period(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);

    rig.set_raw(
        "gadgets.app-torchsnap-calculator.retention_days",
        json!(7),
        cx,
    );
    assert_eq!(
        rig.raw("gadgets.app-torchsnap-calculator.retention_days", cx),
        Some(json!(7))
    );
    assert_eq!(
        rig.changed(),
        ["gadgets.app-torchsnap-calculator.retention_days"]
    );
    cx.run_until_parked();
    assert!(
        fake.writes().is_empty(),
        "nothing written before the quiet period"
    );

    settle(cx);
    assert_eq!(
        fake.stored("gadgets.app-torchsnap-calculator.retention_days"),
        Some(json!(7))
    );
    assert!(!rig.is_writing(cx));
}

#[gpui::test]
fn two_sets_of_one_key_end_on_the_second_value_with_two_emits(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([("random_mascots", json!(true))]);
    let rig = rig(&fake, cx);

    rig.set_raw("random_mascots", json!(false), cx);
    rig.set_raw("random_mascots", json!(true), cx);
    rig.set_raw("random_mascots", json!(false), cx);
    settle(cx);

    assert_eq!(rig.changed().len(), 3);
    assert_eq!(rig.raw("random_mascots", cx), Some(json!(false)));
    assert_eq!(fake.stored("random_mascots"), Some(json!(false)));
    assert_eq!(
        fake.writes(),
        [vec![("random_mascots".to_owned(), json!(false))]],
        "one write with the final value"
    );
}

#[gpui::test]
fn the_echo_of_our_write_emits_nothing(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    rig.set_raw("mascot_mode", json!("off"), cx);
    rig.set_raw("mascot_mode", json!("sidekick"), cx);
    settle(cx);
    assert_eq!(rig.changed(), ["mascot_mode", "mascot_mode"]);
}

#[gpui::test]
fn the_echo_of_an_older_write_does_not_undo_a_newer_value(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    // Both writes land before the pump reads the first echo.
    rig.model.update(cx, |model, cx| {
        model.set_raw("mascot_mode", json!("off"), cx);
        model.flush_blocking().expect("saves");
        model.set_raw("mascot_mode", json!("sidekick"), cx);
        model.flush_blocking().expect("saves");
    });
    cx.run_until_parked();
    assert_eq!(rig.raw("mascot_mode", cx), Some(json!("sidekick")));
    assert_eq!(rig.changed(), ["mascot_mode", "mascot_mode"]);
}

#[gpui::test]
fn a_foreign_change_while_our_write_is_pending_is_applied_after_it(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    // The gadget host changes the key right after our write landed,
    // before our echo was read.
    fake.after_next_write(|fake| {
        fake.foreign_change("enabled.app-torchsnap-calculator", json!(true))
    });

    rig.set_raw("enabled.app-torchsnap-calculator", json!(false), cx);
    settle(cx);

    assert_eq!(
        rig.raw("enabled.app-torchsnap-calculator", cx),
        Some(json!(true))
    );
    assert_eq!(
        rig.changed(),
        [
            "enabled.app-torchsnap-calculator",
            "enabled.app-torchsnap-calculator"
        ]
    );
}

/// Writes `ours` to "k" while another writer stores `foreign` between the
/// write's set and its announcement, so the announcement of our write
/// carries `foreign`. `through_quit` writes on the quit path instead of
/// the drain.
fn write_while_another_writer_stores(
    rig: &Rig,
    fake: &Arc<FakeSettings>,
    ours: &'static str,
    foreign: &'static str,
    through_quit: bool,
    cx: &mut TestAppContext,
) {
    fake.between_set_and_announce_of_next_write(move |fake| {
        fake.foreign_change("k", json!(foreign));
    });
    rig.set_raw("k", json!(ours), cx);
    if through_quit {
        rig.model
            .update(cx, |model, _| model.flush_blocking())
            .expect("saves");
        cx.run_until_parked();
    } else {
        settle(cx);
    }
}

/// Two writes of ours each announce the value another writer stored
/// between their set and their announcement. Neither announcement carries
/// the value we wrote, yet both belong to our writes and end their wait.
#[gpui::test]
fn announcements_of_drains_that_carry_a_foreign_value_end_their_wait(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    write_while_another_writer_stores(&rig, &fake, "b", "a", false, cx);
    write_while_another_writer_stores(&rig, &fake, "c", "x", false, cx);
    assert!(pending_is_empty(&rig, cx), "both writes were announced");
}

#[gpui::test]
fn announcements_of_the_quit_write_that_carry_a_foreign_value_end_their_wait(
    cx: &mut TestAppContext,
) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    write_while_another_writer_stores(&rig, &fake, "b", "a", true, cx);
    write_while_another_writer_stores(&rig, &fake, "c", "x", true, cx);
    assert!(pending_is_empty(&rig, cx), "both writes were announced");
}

/// The value of our first write, stored by someone else later, is a change
/// from elsewhere and shows.
#[gpui::test]
fn a_foreign_change_to_the_value_of_an_earlier_write_of_ours_is_applied(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    write_while_another_writer_stores(&rig, &fake, "b", "a", false, cx);
    write_while_another_writer_stores(&rig, &fake, "c", "x", false, cx);
    assert_eq!(rig.raw("k", cx), Some(json!("x")), "the store holds x");

    fake.foreign_change("k", json!("b"));
    cx.run_until_parked();

    assert_eq!(rig.raw("k", cx), Some(json!("b")));
}

#[gpui::test]
fn a_foreign_change_to_the_value_of_an_earlier_quit_write_of_ours_is_applied(
    cx: &mut TestAppContext,
) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    write_while_another_writer_stores(&rig, &fake, "b", "a", true, cx);
    write_while_another_writer_stores(&rig, &fake, "c", "x", true, cx);
    assert_eq!(rig.raw("k", cx), Some(json!("x")), "the store holds x");

    fake.foreign_change("k", json!("b"));
    cx.run_until_parked();

    assert_eq!(rig.raw("k", cx), Some(json!("b")));
}

/// A tag of another component's write, such as the update machine's, names
/// nothing the model awaits, even while it awaits tags of its own.
#[gpui::test]
fn an_announcement_under_a_tag_the_model_never_issued_is_a_change_from_elsewhere(
    cx: &mut TestAppContext,
) {
    let fake = FakeSettings::new([]);
    let rig = rig_on(&fake, BlockingPool::DEFERRED, cx);
    rig.model.update(cx, |model, cx| {
        model.set_raw("k", json!(1), cx);
        model.flush(cx);
    });

    fake.echo_of(WriteTag::mint(), "k", json!(5));
    cx.run_until_parked();

    assert_eq!(rig.raw("k", cx), Some(json!(5)));
    assert!(
        !pending_is_empty(&rig, cx),
        "our own write is still awaited"
    );
    crate::test_support::pools::run_deferred_jobs();
    cx.run_until_parked();
    assert!(pending_is_empty(&rig, cx));
}

/// Another writer stores a value without announcing it between our set
/// and our announcement. Our announcement is the only news of it, and it
/// is the newest echo, so the mirror ends on the store's value.
#[gpui::test]
fn the_newest_echo_brings_a_silent_foreign_value_into_the_mirror(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    fake.between_set_and_announce_of_next_write(|fake| fake.set_silently("k", json!("x")));

    rig.set_raw("k", json!("b"), cx);
    settle(cx);

    assert_eq!(fake.stored("k"), Some(json!("x")));
    assert_eq!(rig.raw("k", cx), Some(json!("x")));
    assert!(pending_is_empty(&rig, cx));
}

/// The wait for our write's announcement ends with that announcement, not
/// with another writer's change to the same value.
#[gpui::test]
fn a_foreign_change_to_the_value_we_wrote_does_not_end_the_wait_for_our_echo(
    cx: &mut TestAppContext,
) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    let tag = rig.model.update(cx, |model, cx| {
        model.set_raw("k", json!("b"), cx);
        model.take_queue().1
    });

    fake.foreign_change("k", json!("b"));
    cx.run_until_parked();
    assert!(!pending_is_empty(&rig, cx), "our own echo is still to come");

    fake.echo_of(tag, "k", json!("b"));
    cx.run_until_parked();
    assert!(pending_is_empty(&rig, cx));
}

#[gpui::test]
fn a_foreign_change_after_a_lagged_echo_is_applied(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    fake.swallow_next_announcements();
    rig.set_raw("k", json!(1), cx);
    settle(cx);
    // The echo of our write was lost; the subscriber only hears of it.
    fake.lag(1);
    cx.run_until_parked();

    fake.foreign_change("k", json!(2));
    cx.run_until_parked();
    assert_eq!(rig.raw("k", cx), Some(json!(2)));
    fake.foreign_change("k", json!(1));
    cx.run_until_parked();

    assert_eq!(rig.raw("k", cx), Some(json!(1)));
    assert_eq!(rig.changed(), ["k", "k", "k"]);
    assert!(pending_is_empty(&rig, cx));
}

#[gpui::test]
fn a_foreign_change_after_a_failed_drain_is_applied(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    rig.model.update(cx, |model, cx| {
        model.set_raw("k", json!(1), cx);
        // The drain's pool job panicked: nothing was written and no
        // echo will come.
        let (batch, tag) = model.take_queue();
        model.drain_finished(
            batch,
            tag,
            Err(crate::bridge::main_thread::BridgeError::TaskFailed),
            cx,
        );
    });

    fake.foreign_change("k", json!(2));
    cx.run_until_parked();
    assert_eq!(rig.raw("k", cx), Some(json!(2)));
    fake.foreign_change("k", json!(1));
    cx.run_until_parked();

    assert_eq!(rig.raw("k", cx), Some(json!(1)));
    assert_eq!(rig.changed(), ["k", "k", "k"]);
    assert_eq!(rig.failed().len(), 1);
    assert!(pending_is_empty(&rig, cx));
}

#[gpui::test]
fn a_foreign_change_between_take_queue_and_our_write_does_not_stick(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    // Someone else writes x just before our v1 reaches the store. The
    // store ends on v1, so the mirror has to end there too.
    fake.before_next_write(|fake| fake.foreign_change("k", json!("x")));

    rig.set_raw("k", json!("v1"), cx);
    settle(cx);

    assert_eq!(fake.stored("k"), Some(json!("v1")));
    assert_eq!(rig.raw("k", cx), Some(json!("v1")));
    // Our set, the foreign x, and the echo that puts v1 back.
    assert_eq!(rig.changed(), ["k", "k", "k"]);
}

#[gpui::test]
fn the_echoes_of_older_writes_are_dropped_by_tag_with_repeated_values(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    // Three writes land before the pump reads the first echo: A, B, A.
    rig.model.update(cx, |model, cx| {
        for value in ["A", "B", "A"] {
            model.set_raw("k", json!(value), cx);
            model.flush_blocking().expect("saves");
        }
    });
    cx.run_until_parked();

    assert_eq!(rig.raw("k", cx), Some(json!("A")));
    assert_eq!(rig.changed(), ["k", "k", "k"]);
    assert!(pending_is_empty(&rig, cx));
}

#[gpui::test]
fn a_lag_clears_what_the_running_drain_awaits(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    // The job writes, but its echo never comes: the drain still awaits it.
    fake.swallow_next_announcements();
    rig.model.update(cx, |model, cx| {
        model.set_raw("k", json!(1), cx);
        model.flush(cx);
    });
    cx.run_until_parked();
    assert_eq!(fake.stored("k"), Some(json!(1)));
    assert!(!pending_is_empty(&rig, cx), "the echo is still awaited");

    fake.lag(1);
    cx.run_until_parked();

    assert_eq!(rig.raw("k", cx), Some(json!(1)));
    assert_eq!(rig.changed(), ["k"], "the reload finds the value stored");
    assert!(pending_is_empty(&rig, cx));
}

#[gpui::test]
fn a_lag_before_the_drains_job_wrote_reverts_the_value_until_the_echo(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    // The job runs only when the test says so, after the lag.
    let rig = rig_on(&fake, BlockingPool::DEFERRED, cx);
    rig.model.update(cx, |model, cx| {
        model.set_raw("k", json!(1), cx);
        model.flush(cx);
    });
    fake.lag(1);
    cx.run_until_parked();
    assert_eq!(rig.raw("k", cx), None, "the reload read a store without it");

    crate::test_support::pools::run_deferred_jobs();
    cx.run_until_parked();

    assert_eq!(rig.raw("k", cx), Some(json!(1)));
    // Our set, the revert by the reload, and the echo that puts it back.
    assert_eq!(rig.changed(), ["k", "k", "k"]);
    assert!(pending_is_empty(&rig, cx));
}

#[gpui::test]
fn the_echo_of_a_delete_is_swallowed(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([("k", json!(1))]);
    let rig = rig(&fake, cx);
    rig.set_raw("k", Value::Null, cx);
    settle(cx);

    assert_eq!(rig.raw("k", cx), None);
    assert_eq!(rig.changed(), ["k"]);
}

#[gpui::test]
fn a_foreign_change_of_another_key_is_applied_and_emitted(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    fake.foreign_change("frecency.enabled", json!(false));
    cx.run_until_parked();
    assert_eq!(rig.raw("frecency.enabled", cx), Some(json!(false)));
    assert_eq!(rig.changed(), ["frecency.enabled"]);
}

#[gpui::test]
fn a_foreign_change_of_a_queued_key_loses_to_our_queued_value(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    rig.set_raw("mascot_mode", json!("off"), cx);
    fake.foreign_change("mascot_mode", json!("center"));
    cx.run_until_parked();
    assert_eq!(rig.raw("mascot_mode", cx), Some(json!("off")));

    settle(cx);
    assert_eq!(fake.stored("mascot_mode"), Some(json!("off")));
    assert_eq!(rig.raw("mascot_mode", cx), Some(json!("off")));
}

#[gpui::test]
fn a_hundred_rapid_writes_end_on_the_last_value_with_few_saves(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    for value in 1..=100 {
        rig.set_raw("website_metadata.cache_ttl_days", json!(value), cx);
        if value == 50 {
            // A drain in the middle of the burst.
            settle(cx);
        }
    }
    settle(cx);
    assert_eq!(
        fake.stored("website_metadata.cache_ttl_days"),
        Some(json!(100))
    );
    assert_eq!(
        rig.raw("website_metadata.cache_ttl_days", cx),
        Some(json!(100))
    );
    assert_eq!(fake.writes().len(), 2);
}

#[gpui::test]
fn a_set_during_a_running_drain_is_written_after_it(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    rig.model.update(cx, |model, cx| {
        model.set_raw("a", json!(1), cx);
        model.flush(cx);
        assert!(model.drain.is_some());
        // The drain is spawned but has not run: a second key arrives.
        model.set_raw("b", json!(2), cx);
        model.flush(cx);
    });
    cx.run_until_parked();
    assert_eq!(
        fake.writes(),
        [
            vec![("a".to_owned(), json!(1))],
            vec![("b".to_owned(), json!(2))],
        ]
    );
}

#[gpui::test]
fn a_failed_save_keeps_the_mirror_and_emits_the_event_only(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([("frecency.enabled", json!(true))]);
    fake.fail_saves();
    let rig = rig(&fake, cx);

    rig.model
        .update(cx, |model, cx| model.set::<FrecencyEnabled>(false, cx));
    settle(cx);

    assert!(
        !rig.model
            .read_with(cx, |model, _| model.get::<FrecencyEnabled>())
    );
    assert_eq!(rig.changed(), ["frecency.enabled"]);
    assert_eq!(rig.failed().len(), 1);
    assert_eq!(rig.failed()[0].keys, ["frecency.enabled"]);
    assert_eq!(rig.failed()[0].error.detail().as_deref(), Some("disk full"));
}

#[gpui::test]
fn a_write_the_pool_lost_fails_with_the_background_task_text(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([("frecency.enabled", json!(true))]);
    let rig = rig_on(&fake, BlockingPool::FAILING, cx);

    rig.model
        .update(cx, |model, cx| model.set::<FrecencyEnabled>(false, cx));
    settle(cx);

    assert_eq!(rig.failed().len(), 1);
    assert_eq!(rig.failed()[0].error.message, "Could not save the settings");
    assert_eq!(
        rig.failed()[0].error.to_string(),
        "Could not save the settings: a background task failed"
    );
}

#[gpui::test]
fn flush_writes_without_waiting_for_the_quiet_period(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    rig.set_raw("control_channel.enabled", json!(true), cx);
    rig.model.update(cx, |model, cx| model.flush(cx));
    cx.run_until_parked();
    assert_eq!(fake.stored("control_channel.enabled"), Some(json!(true)));
}

/// An empty window the registry can open and close, as the settings
/// window is.
struct Blank;

impl gpui::Render for Blank {
    fn render(&mut self, _: &mut gpui::Window, _: &mut Context<Self>) -> impl gpui::IntoElement {
        gpui::Empty
    }
}

impl WindowSpec for Blank {
    const ID: WindowId = WindowId::Settings;
    const PRESENTATION: Presentation = Presentation::Activate;
    type Params = ();

    fn params(request: OpenRequest) -> Option<Self::Params> {
        matches!(request, OpenRequest::Settings { .. }).then_some(())
    }
    fn options(_: &Self::Params, _: &gpui::App) -> gpui::WindowOptions {
        gpui::WindowOptions::default()
    }
    fn build(_: Self::Params, _: &mut gpui::Window, _: &mut Context<Self>) -> Self {
        Self
    }
    fn reopen(&mut self, _: Self::Params, _: &mut gpui::Window, _: &mut Context<Self>) {}
    fn snapshot(&self, _: &gpui::App) -> serde_json::Value {
        serde_json::Value::Null
    }
}

#[gpui::test]
fn a_closing_window_writes_without_waiting_for_the_quiet_period(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(crate::shell::surface::Surface::gpui()));
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    cx.update(registry::register::<Blank>);
    crate::shell::testing::open(OpenRequest::Settings { section: None }, cx)
        .expect("the window opens");
    rig.set_raw(
        "gadgets.app-torchsnap-calculator.history_enabled",
        json!(false),
        cx,
    );

    cx.update(|cx| registry::force_close(WindowId::Settings, cx));
    cx.run_until_parked();

    assert_eq!(
        fake.stored("gadgets.app-torchsnap-calculator.history_enabled"),
        Some(json!(false))
    );
}

#[gpui::test]
fn flush_blocking_writes_the_queue_on_the_calling_thread(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    rig.set_raw("control_channel.enabled", json!(true), cx);
    let result = rig.model.update(cx, |model, _| model.flush_blocking());
    assert_eq!(result, Ok(()));
    assert_eq!(fake.stored("control_channel.enabled"), Some(json!(true)));
    // The echo of that write is still swallowed.
    cx.run_until_parked();
    assert_eq!(rig.changed(), ["control_channel.enabled"]);
}

#[gpui::test]
fn an_unset_option_removes_the_key(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([("updates.skipped_version", json!("0.17.0"))]);
    let rig = rig(&fake, cx);
    rig.model
        .update(cx, |model, cx| model.set::<UpdatesSkippedVersion>(None, cx));
    settle(cx);
    assert_eq!(fake.stored("updates.skipped_version"), None);
    assert_eq!(
        rig.model
            .read_with(cx, |model, _| model.get::<UpdatesSkippedVersion>()),
        None
    );
}

#[gpui::test]
fn a_wrong_typed_value_reads_as_the_default(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([("frecency.enabled", json!("yes"))]);
    let rig = rig(&fake, cx);
    assert!(
        rig.model
            .read_with(cx, |model, _| model.get::<FrecencyEnabled>())
    );
}

#[gpui::test]
fn a_lag_reloads_every_entry_and_announces_the_differences(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([("a", json!(1)), ("b", json!(1))]);
    let rig = rig(&fake, cx);
    fake.set_silently("b", json!(2));
    fake.set_silently("c", json!(3));
    fake.lag(4);
    cx.run_until_parked();
    assert_eq!(rig.raw("b", cx), Some(json!(2)));
    assert_eq!(rig.raw("c", cx), Some(json!(3)));
    assert_eq!(rig.changed(), ["b", "c"]);
}

#[gpui::test]
fn the_pump_ends_with_the_model(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    cx.run_until_parked();
    assert_eq!(fake.listening(), 1);
    drop(rig);
    // GPUI releases a dropped entity when it next flushes its effects.
    cx.update(|_| {});
    cx.run_until_parked();
    assert_eq!(fake.listening(), 0);
}

// ---- a failed save is state, not only an event ----

#[gpui::test]
fn a_failed_drain_leaves_the_failure_readable(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    assert_eq!(rig.failure(cx), None);
    fake.fail_saves();

    rig.set_raw("frecency.enabled", json!(false), cx);
    settle(cx);

    let failure = rig.failure(cx).expect("the failed save is kept");
    assert_eq!(
        failure.to_string(),
        "Could not save the settings: disk full"
    );
    assert_eq!(rig.saved(), 0);
}

#[gpui::test]
fn a_later_successful_drain_clears_the_failure_and_says_so(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    fake.fail_saves();
    rig.set_raw("a", json!(1), cx);
    settle(cx);
    fake.heal_saves();

    rig.set_raw("b", json!(2), cx);
    settle(cx);

    assert_eq!(rig.failure(cx), None);
    assert_eq!(rig.saved(), 1);
    rig.set_raw("c", json!(3), cx);
    settle(cx);
    assert_eq!(rig.saved(), 1, "an ordinary save says nothing");
}

#[gpui::test]
fn a_save_without_an_earlier_failure_announces_no_saved(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    rig.set_raw("a", json!(1), cx);
    settle(cx);
    assert_eq!(rig.saved(), 0);
    assert_eq!(rig.failure(cx), None);
}

#[gpui::test]
fn retry_saves_again_with_an_empty_write_and_clears_the_failure(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    fake.fail_saves();
    rig.set_raw("a", json!(1), cx);
    settle(cx);
    fake.heal_saves();

    rig.model.update(cx, |model, cx| model.retry_save(cx));
    cx.run_until_parked();

    assert_eq!(rig.failure(cx), None);
    assert_eq!(rig.saved(), 1);
    assert_eq!(fake.writes().last(), Some(&Vec::new()));
    assert_eq!(fake.writes().len(), 2);
}

#[gpui::test]
fn a_retry_that_fails_again_keeps_the_failure_and_stops_after_one_attempt(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    fake.fail_saves();
    rig.set_raw("a", json!(1), cx);
    settle(cx);

    rig.model.update(cx, |model, cx| model.retry_save(cx));
    settle(cx);

    assert!(rig.failure(cx).is_some());
    assert_eq!(fake.writes().len(), 2, "one attempt per Retry");
    assert_eq!(rig.failed().len(), 2);
}

#[gpui::test]
fn a_retry_without_a_failure_writes_nothing(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    rig.model.update(cx, |model, cx| model.retry_save(cx));
    settle(cx);
    assert!(fake.writes().is_empty());
}

#[gpui::test]
fn a_retry_pressed_during_a_running_drain_runs_once_that_drain_ends(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    fake.fail_saves();
    rig.set_raw("a", json!(1), cx);
    settle(cx);
    // The next drain fails, and the disk is back right after it.
    fake.after_next_write(|fake| fake.heal_saves());
    rig.model.update(cx, |model, cx| {
        model.set_raw("b", json!(2), cx);
        model.flush(cx);
        assert!(model.drain.is_some());
        model.retry_save(cx);
    });
    cx.run_until_parked();

    assert_eq!(rig.failure(cx), None);
    assert_eq!(fake.writes().last(), Some(&Vec::new()));
    assert_eq!(rig.saved(), 1);
}

// ---- the state a window shows of a Retry ----

fn save_state(rig: &Rig, cx: &mut TestAppContext) -> SaveState {
    rig.model.read_with(cx, |model, _| model.save_state())
}

/// A failed save of `a`, its drain run on the `Deferred` pool.
fn failed_on_deferred(fake: &Arc<FakeSettings>, cx: &mut TestAppContext) -> Rig {
    let rig = rig_on(fake, BlockingPool::DEFERRED, cx);
    fake.fail_saves();
    rig.model.update(cx, |model, cx| {
        model.set_raw("a", json!(1), cx);
        model.flush(cx);
    });
    crate::test_support::pools::run_deferred_jobs();
    cx.run_until_parked();
    rig
}

#[gpui::test]
fn a_retry_runs_until_its_write_ends_and_counts_when_it_fails(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = failed_on_deferred(&fake, cx);
    let failed = save_state(&rig, cx);
    assert!(!failed.retrying);
    assert_eq!(failed.alerts, 0);
    // Each failed write is an error of its own with the same text.
    let message = |save: &SaveState| save.failure.as_ref().map(ToString::to_string);

    for attempt in 1..=2 {
        rig.model.update(cx, |model, cx| model.retry_save(cx));
        cx.run_until_parked();
        let running = save_state(&rig, cx);
        assert!(running.retrying, "attempt {attempt} runs");
        assert_eq!(message(&running), message(&failed), "the failure stays");

        crate::test_support::pools::run_deferred_jobs();
        cx.run_until_parked();
        let after = save_state(&rig, cx);
        assert!(!after.retrying, "attempt {attempt} ended");
        assert_eq!(after.alerts, attempt, "each failed Retry counts");
        assert_eq!(message(&after), message(&failed));
    }
}

#[gpui::test]
fn a_retry_that_succeeds_ends_without_counting(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = failed_on_deferred(&fake, cx);
    fake.heal_saves();

    rig.model.update(cx, |model, cx| model.retry_save(cx));
    assert!(save_state(&rig, cx).retrying);
    crate::test_support::pools::run_deferred_jobs();
    cx.run_until_parked();

    assert_eq!(save_state(&rig, cx), SaveState::default());
}

#[gpui::test]
fn a_retry_pressed_during_a_drain_runs_through_the_attempt_after_it(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = failed_on_deferred(&fake, cx);
    rig.model.update(cx, |model, cx| {
        model.set_raw("b", json!(2), cx);
        model.flush(cx);
        model.retry_save(cx);
    });
    assert!(save_state(&rig, cx).retrying);

    // The running drain fails, and the Retry's own attempt starts.
    crate::test_support::pools::run_deferred_jobs();
    cx.run_until_parked();
    let between = save_state(&rig, cx);
    assert!(between.retrying, "the Retry's attempt has not run");
    assert_eq!(between.alerts, 0);

    crate::test_support::pools::run_deferred_jobs();
    cx.run_until_parked();
    let after = save_state(&rig, cx);
    assert!(!after.retrying);
    assert_eq!(after.alerts, 1, "one Retry, one failure");
    assert_eq!(fake.writes().len(), 3);
}

#[gpui::test]
fn a_retry_pressed_during_a_drain_that_succeeds_ends_with_it(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = failed_on_deferred(&fake, cx);
    fake.heal_saves();
    rig.model.update(cx, |model, cx| {
        model.set_raw("b", json!(2), cx);
        model.flush(cx);
        model.retry_save(cx);
    });
    assert!(save_state(&rig, cx).retrying);

    crate::test_support::pools::run_deferred_jobs();
    cx.run_until_parked();

    assert_eq!(save_state(&rig, cx), SaveState::default());
    assert_eq!(fake.writes().len(), 2, "the save made the Retry moot");
}

#[gpui::test]
fn the_quit_write_ends_a_running_retry(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = failed_on_deferred(&fake, cx);
    rig.model.update(cx, |model, cx| model.retry_save(cx));
    assert!(save_state(&rig, cx).retrying);

    rig.model.update(cx, |model, _| {
        model.flush_blocking().expect_err("the disk is still full");
    });

    assert!(!save_state(&rig, cx).retrying);
}

#[gpui::test]
fn a_retry_tells_the_observers_that_it_runs_and_that_it_ended(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = failed_on_deferred(&fake, cx);
    let seen = std::rc::Rc::new(RefCell::new(Vec::new()));
    let _observer = cx.update(|cx| {
        let seen = seen.clone();
        cx.observe(&rig.model, move |model, cx| {
            seen.borrow_mut().push(model.read(cx).save_state().retrying);
        })
    });

    rig.model.update(cx, |model, cx| model.retry_save(cx));
    cx.run_until_parked();
    crate::test_support::pools::run_deferred_jobs();
    cx.run_until_parked();

    // The failure is the same as before, so only the Retry's own state
    // changes tell a window to draw again.
    assert_eq!(*seen.borrow(), [true, false]);
}

// ---- announcing a failure that shows again ----

/// Times on the test clock, counted from where the clock stood when the
/// test started. The model reads the clock when a drain ends, so a change
/// is timed by the end of its drain, a quiet period after the set.
struct Clock {
    start: std::time::Instant,
}

impl Clock {
    fn start(cx: &mut TestAppContext) -> Self {
        Self {
            start: cx.executor().now(),
        }
    }

    fn advance_to(&self, at: Duration, cx: &mut TestAppContext) {
        let now = cx.executor().now();
        let wait = (self.start + at)
            .checked_duration_since(now)
            .expect("the test's times go forward");
        cx.executor().advance_clock(wait);
    }

    /// Sets `key` to `value` so that its drain ends at `at`. One set per
    /// drain: a second set would restart the quiet period.
    fn change_at(&self, rig: &Rig, at: Duration, key: &str, value: Value, cx: &mut TestAppContext) {
        self.advance_to(at - QUIET_PERIOD, cx);
        rig.set_raw(key, value, cx);
        settle(cx);
    }
}

fn alerts(rig: &Rig, cx: &mut TestAppContext) -> u64 {
    save_state(rig, cx).alerts
}

/// A rig whose saves fail, and the time its first failure ended.
fn failing_from_t0(
    fake: &Arc<FakeSettings>,
    clock: &Clock,
    cx: &mut TestAppContext,
) -> (Rig, Duration) {
    let rig = rig(fake, cx);
    fake.fail_saves();
    let t0 = QUIET_PERIOD;
    clock.change_at(&rig, t0, "a", json!(1), cx);
    assert!(rig.failure(cx).is_some());
    assert_eq!(alerts(&rig, cx), 0, "appearing is the first announcement");
    (rig, t0)
}

#[gpui::test]
fn an_ordinary_save_that_fails_again_after_the_interval_is_announced_again(
    cx: &mut TestAppContext,
) {
    let fake = FakeSettings::new([]);
    let clock = Clock::start(cx);
    let (rig, t0) = failing_from_t0(&fake, &clock, cx);

    clock.change_at(&rig, t0 + REALERT_DELAY, "b", json!(1), cx);

    assert_eq!(alerts(&rig, cx), 1);
}

#[gpui::test]
fn ordinary_saves_that_fail_again_within_the_interval_are_announced_once(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let clock = Clock::start(cx);
    let (rig, t0) = failing_from_t0(&fake, &clock, cx);
    let seconds = Duration::from_secs;

    for (step, key) in [(7, "b"), (14, "c"), (21, "d"), (28, "e")] {
        clock.change_at(&rig, t0 + seconds(step), key, json!(1), cx);
        assert_eq!(alerts(&rig, cx), 0, "{step} s after the first failure");
    }
    clock.change_at(&rig, t0 + seconds(30), "f", json!(1), cx);
    assert_eq!(alerts(&rig, cx), 1, "30 s after the first failure");
    for (step, key) in [(31, "g"), (32, "h")] {
        clock.change_at(&rig, t0 + seconds(step), key, json!(1), cx);
        assert_eq!(alerts(&rig, cx), 1, "{step} s after the first failure");
    }
}

#[gpui::test]
fn the_interval_starts_at_the_first_failure(cx: &mut TestAppContext) {
    // Two rigs, since the second change of one rig cannot end a
    // millisecond after the first: its set starts a quiet period.
    for (after, expected) in [
        (REALERT_DELAY - Duration::from_millis(1), 0),
        (REALERT_DELAY, 1),
    ] {
        let fake = FakeSettings::new([]);
        let clock = Clock::start(cx);
        let (rig, t0) = failing_from_t0(&fake, &clock, cx);

        clock.change_at(&rig, t0 + after, "b", json!(1), cx);

        assert_eq!(
            alerts(&rig, cx),
            expected,
            "{after:?} after the first failure"
        );
    }
}

#[gpui::test]
fn the_interval_restarts_with_a_failed_retry(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let clock = Clock::start(cx);
    let (rig, t0) = failing_from_t0(&fake, &clock, cx);
    let seconds = Duration::from_secs;

    clock.advance_to(t0 + seconds(30), cx);
    rig.model.update(cx, |model, cx| model.retry_save(cx));
    cx.run_until_parked();
    assert_eq!(alerts(&rig, cx), 1, "the failed Retry");
    clock.change_at(&rig, t0 + seconds(31), "b", json!(1), cx);
    assert_eq!(alerts(&rig, cx), 1, "1 s after the failed Retry");
    clock.change_at(&rig, t0 + seconds(60), "c", json!(1), cx);
    assert_eq!(alerts(&rig, cx), 2, "30 s after the failed Retry");
}

#[gpui::test]
fn a_save_that_works_forgets_the_interval(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let clock = Clock::start(cx);
    let (rig, t0) = failing_from_t0(&fake, &clock, cx);
    let seconds = Duration::from_secs;
    fake.heal_saves();
    clock.change_at(&rig, t0 + seconds(10), "b", json!(1), cx);
    assert!(rig.failure(cx).is_none());
    fake.fail_saves();

    // A new first failure, which starts the interval again.
    clock.change_at(&rig, t0 + seconds(20), "c", json!(1), cx);
    clock.change_at(&rig, t0 + seconds(35), "d", json!(1), cx);
    assert_eq!(alerts(&rig, cx), 0, "15 s after the new first failure");
    clock.change_at(&rig, t0 + seconds(50), "e", json!(1), cx);
    assert_eq!(alerts(&rig, cx), 1, "30 s after the new first failure");
}

#[gpui::test]
fn a_drain_that_fails_while_a_retry_waits_is_not_announced_on_its_own(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = failed_on_deferred(&fake, cx);
    cx.executor().advance_clock(REALERT_DELAY);
    rig.model.update(cx, |model, cx| {
        model.set_raw("b", json!(2), cx);
        model.flush(cx);
        model.retry_save(cx);
    });

    // The running drain fails while the Retry waits for its own attempt.
    crate::test_support::pools::run_deferred_jobs();
    cx.run_until_parked();
    let between = save_state(&rig, cx);
    assert!(between.retrying);
    assert_eq!(between.alerts, 0, "the Retry's end is announced instead");

    crate::test_support::pools::run_deferred_jobs();
    cx.run_until_parked();
    assert_eq!(alerts(&rig, cx), 1, "the failed Retry");
}

#[gpui::test]
fn an_alert_for_the_same_error_tells_the_observers(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let clock = Clock::start(cx);
    let rig = rig(&fake, cx);
    // Without a cause every failed save is the same error, so the
    // failure itself changes nothing a window would draw again for.
    fake.fail_saves_without_cause();
    let t0 = QUIET_PERIOD;
    clock.change_at(&rig, t0, "a", json!(1), cx);
    let seen = std::rc::Rc::new(RefCell::new(Vec::new()));
    let _observer = cx.update(|cx| {
        let seen = seen.clone();
        cx.observe(&rig.model, move |model, cx| {
            seen.borrow_mut().push(model.read(cx).save_state().alerts);
        })
    });

    clock.change_at(&rig, t0 + REALERT_DELAY, "b", json!(1), cx);

    assert_eq!(seen.borrow().last(), Some(&1), "seen: {:?}", seen.borrow());
}

#[gpui::test]
fn a_window_closing_does_not_retry_a_failed_save(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    fake.fail_saves();
    rig.set_raw("a", json!(1), cx);
    settle(cx);

    rig.model.update(cx, |model, cx| model.flush(cx));
    settle(cx);

    assert_eq!(fake.writes().len(), 1);
}

#[gpui::test]
fn flush_blocking_retries_after_a_failed_drain(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    fake.fail_saves();
    rig.set_raw("a", json!(1), cx);
    settle(cx);
    fake.heal_saves();

    let result = rig.model.update(cx, |model, _| model.flush_blocking());

    assert!(result.is_ok());
    assert_eq!(fake.writes().len(), 2, "the quit saves the kept values");
    assert_eq!(rig.failure(cx), None);
}

#[gpui::test]
fn flush_blocking_reports_a_disk_that_stays_broken(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    fake.fail_saves();
    rig.set_raw("a", json!(1), cx);
    settle(cx);

    let result = rig.model.update(cx, |model, _| model.flush_blocking());

    assert!(result.is_err());
    assert!(rig.failure(cx).is_some());
}

#[gpui::test]
fn flush_blocking_writes_the_values_of_a_drain_that_has_not_run_yet(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    rig.model.update(cx, |model, cx| {
        model.set_raw("a", json!(1), cx);
        model.flush(cx);
        // The drain is spawned, the queue is empty, nothing written.
        assert!(fake.writes().is_empty());
        model.flush_blocking().expect("saves");
    });
    assert_eq!(
        fake.stored("a"),
        Some(json!(1)),
        "the quit does not leave the value to a job that may never run"
    );
}

#[gpui::test]
fn a_drain_that_runs_after_the_quit_does_not_write_over_it(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    // The job runs after the quit even though the model dropped the
    // task that awaits it, as core's pool runs a job it has not
    // started yet.
    let rig = rig_on(&fake, BlockingPool::DEFERRED, cx);
    rig.model.update(cx, |model, cx| {
        model.set_raw("k", json!("v1"), cx);
        model.flush(cx);
        model.set_raw("k", json!("v2"), cx);
        model.flush_blocking().expect("saves");
    });
    crate::test_support::pools::run_deferred_jobs();
    cx.run_until_parked();

    assert_eq!(fake.stored("k"), Some(json!("v2")));
    assert_eq!(
        fake.writes(),
        [vec![("k".to_owned(), json!("v2"))]],
        "the late drain writes nothing"
    );
}

#[gpui::test]
fn the_quit_writes_the_values_of_a_lost_drain_that_has_not_ended_yet(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig_on(&fake, BlockingPool::FAILING, cx);
    rig.model.update(cx, |model, cx| {
        model.set_raw("k", json!(1), cx);
        model.flush(cx);
        model.flush_blocking().expect("saves");
    });
    assert_eq!(fake.stored("k"), Some(json!(1)));
}

#[gpui::test]
fn a_quit_leaves_no_retry_behind(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    fake.fail_saves();
    rig.set_raw("a", json!(1), cx);
    settle(cx);
    rig.model.update(cx, |model, cx| {
        model.set_raw("b", json!(2), cx);
        model.flush(cx);
        // A Retry waits for the running drain, which the quit drops.
        model.retry_save(cx);
    });
    fake.heal_saves();
    rig.model
        .update(cx, |model, _| model.flush_blocking())
        .expect("saves");
    cx.run_until_parked();
    let before = fake.writes().len();

    // A later drain that fails must not start the Retry from before
    // the quit as well.
    fake.fail_saves();
    rig.set_raw("c", json!(3), cx);
    settle(cx);

    assert_eq!(fake.writes().len(), before + 1, "the drain alone");
}

// =========================================================
// Quit after a drain job that has written
// =========================================================

/// Starts a drain of `key = value` on the `Deferred` pool and runs its
/// job, so the store holds the value while the model has not yet
/// handled the job's completion.
fn drain_whose_job_ran(rig: &Rig, key: &str, value: Value, cx: &mut TestAppContext) {
    rig.model.update(cx, |model, cx| {
        model.set_raw(key, value, cx);
        model.flush(cx);
    });
    crate::test_support::pools::run_deferred_jobs();
}

fn quit(rig: &Rig, cx: &mut TestAppContext) -> Result<(), PortError> {
    rig.model.update(cx, |model, _| model.flush_blocking())
}

#[gpui::test]
fn a_quit_after_the_drain_saved_keeps_a_write_from_elsewhere(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig_on(&fake, BlockingPool::DEFERRED, cx);
    drain_whose_job_ran(&rig, "k", json!("A"), cx);
    fake.foreign_change("k", json!("B"));

    quit(&rig, cx).expect("saves");

    assert_eq!(
        fake.stored("k"),
        Some(json!("B")),
        "the quit does not put the drain's older value back"
    );
}

#[gpui::test]
fn a_quit_after_the_drain_saved_writes_only_the_queue(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig_on(&fake, BlockingPool::DEFERRED, cx);
    drain_whose_job_ran(&rig, "k", json!("A"), cx);
    rig.set_raw("c", json!(1), cx);

    quit(&rig, cx).expect("saves");

    assert_eq!(
        fake.writes().last(),
        Some(&vec![("c".to_owned(), json!(1))]),
        "the drain's value is on disk already"
    );
}

#[gpui::test]
fn a_quit_after_the_drain_saved_still_awaits_the_echo_of_its_values(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig_on(&fake, BlockingPool::DEFERRED, cx);
    drain_whose_job_ran(&rig, "k", json!("A"), cx);
    fake.foreign_change("k", json!("B"));
    rig.set_raw("k", json!("C"), cx);
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let record = seen.clone();
    let _subscription = cx.update(|cx| {
        cx.subscribe(&rig.model, move |model, _: &SettingChanged, cx| {
            let value = model.read(cx).get_raw("k").cloned();
            record.lock().expect("no panics while held").push(value);
        })
    });

    quit(&rig, cx).expect("saves");
    cx.run_until_parked();

    // The job's echo (A) is ours and changes nothing; the write from
    // elsewhere (B) shows; our newest value (C) ends it. An echo that
    // is no longer awaited would show A first.
    assert_eq!(
        *seen.lock().expect("no panics while held"),
        [Some(json!("B")), Some(json!("C"))]
    );
    assert!(pending_is_empty(&rig, cx));
}

#[gpui::test]
fn a_quit_after_a_failed_save_keeps_a_write_from_elsewhere(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig_on(&fake, BlockingPool::DEFERRED, cx);
    fake.fail_saves();
    drain_whose_job_ran(&rig, "k", json!("A"), cx);
    fake.heal_saves();
    fake.foreign_change("k", json!("B"));
    assert!(rig.failure(cx).is_none(), "the completion has not run");

    quit(&rig, cx).expect("saves");

    assert_eq!(fake.stored("k"), Some(json!("B")));
}

#[gpui::test]
fn a_quit_after_a_failed_save_saves_the_store_again(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig_on(&fake, BlockingPool::DEFERRED, cx);
    fake.fail_saves();
    drain_whose_job_ran(&rig, "k", json!("A"), cx);
    fake.heal_saves();
    assert!(rig.failure(cx).is_none(), "the completion has not run");

    quit(&rig, cx).expect("saves");

    assert_eq!(
        fake.writes().last(),
        Some(&Vec::new()),
        "an empty write saves the whole store, which holds the failed value"
    );
    assert!(rig.failure(cx).is_none());
}

#[gpui::test]
fn a_quit_after_a_second_failed_save_keeps_a_write_from_elsewhere(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig_on(&fake, BlockingPool::DEFERRED, cx);
    fake.fail_saves();
    drain_whose_job_ran(&rig, "a", json!(1), cx);
    cx.run_until_parked();
    assert!(rig.failure(cx).is_some(), "the first failure stands");
    drain_whose_job_ran(&rig, "k", json!("A"), cx);
    fake.heal_saves();
    fake.foreign_change("k", json!("B"));

    quit(&rig, cx).expect("saves");

    assert_eq!(fake.stored("k"), Some(json!("B")));
    assert_eq!(fake.writes().last(), Some(&Vec::new()));
    assert!(rig.failure(cx).is_none());
}

#[gpui::test]
fn a_quit_after_a_retry_that_saved_writes_nothing_more(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig_on(&fake, BlockingPool::DEFERRED, cx);
    fake.fail_saves();
    drain_whose_job_ran(&rig, "k", json!("A"), cx);
    cx.run_until_parked();
    assert!(rig.failure(cx).is_some());
    fake.heal_saves();
    rig.model.update(cx, |model, cx| model.retry_save(cx));
    crate::test_support::pools::run_deferred_jobs();
    let before = fake.writes().len();

    quit(&rig, cx).expect("saves");

    assert_eq!(fake.writes().len(), before, "the retry saved the store");
    assert!(rig.failure(cx).is_none());
}

#[gpui::test]
fn a_quit_while_the_next_drain_has_not_run_writes_its_values(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig_on(&fake, BlockingPool::DEFERRED, cx);
    drain_whose_job_ran(&rig, "k1", json!(1), cx);
    cx.run_until_parked();
    rig.model.update(cx, |model, cx| {
        model.set_raw("k2", json!(2), cx);
        model.flush(cx);
    });

    quit(&rig, cx).expect("saves");

    assert_eq!(fake.stored("k2"), Some(json!(2)));
    assert_eq!(
        fake.writes().last(),
        Some(&vec![("k2".to_owned(), json!(2))])
    );
}

#[gpui::test]
fn the_late_job_of_an_earlier_drain_does_not_vouch_for_the_running_one(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig_on(&fake, BlockingPool::DEFERRED, cx);
    drain_whose_job_ran(&rig, "k1", json!(1), cx);
    cx.run_until_parked();
    rig.model.update(cx, |model, cx| {
        model.set_raw("k2", json!(2), cx);
        model.flush(cx);
        // What a job of drain 1 does when it runs after its drain was
        // given up: it records its outcome under its own number.
        let mut state = lock_state(&model.write_state);
        state.job_drain = model.drain_count - 1;
        state.job = JobOutcome::Saved;
    });

    quit(&rig, cx).expect("saves");

    assert_eq!(fake.stored("k2"), Some(json!(2)));
}

#[gpui::test]
fn a_second_quit_after_a_failed_one_still_saves(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig_on(&fake, BlockingPool::DEFERRED, cx);
    drain_whose_job_ran(&rig, "k", json!("A"), cx);
    cx.run_until_parked();
    fake.fail_saves();
    rig.set_raw("c", json!(1), cx);
    quit(&rig, cx).expect_err("the disk is broken");
    let before = fake.writes().len();

    quit(&rig, cx).expect_err("the disk is still broken");

    assert_eq!(
        fake.writes().len(),
        before + 1,
        "the outcome of the finished drain is not read"
    );
    assert!(rig.failure(cx).is_some());
}

#[gpui::test]
fn a_lost_drain_keeps_the_echo_of_an_earlier_write_apart(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    let written_under = rig.model.update(cx, |model, cx| {
        model.set_raw("k", json!("v1"), cx);
        let (_written, written_under) = model.take_queue();
        // The earlier drain's job wrote v1, so the store holds it when
        // the next drain is handed out.
        fake.set_silently("k", json!("v1"));
        model.set_raw("k", json!("v2"), cx);
        let (lost, tag) = model.take_queue();
        model.drain_finished(
            lost,
            tag,
            Err(crate::bridge::main_thread::BridgeError::TaskFailed),
            cx,
        );
        written_under
    });
    // The echo of the earlier write arrives after the lost drain.
    fake.echo_of(written_under, "k", json!("v1"));
    cx.run_until_parked();

    assert_eq!(rig.raw("k", cx), Some(json!("v2")), "our newer value stays");
    rig.model
        .update(cx, |model, _| model.flush_blocking())
        .expect("saves");
    assert_eq!(fake.stored("k"), Some(json!("v2")));
}

#[gpui::test]
fn a_value_from_elsewhere_during_a_lost_drain_is_not_sent_as_ours(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    let (lost, tag) = rig.model.update(cx, |model, cx| {
        model.set_raw("k", json!(1), cx);
        model.take_queue()
    });
    fake.foreign_change("k", json!(2));
    cx.run_until_parked();
    // A newer value is on its way through the pump.
    fake.set_silently("k", json!(3));
    rig.model.update(cx, |model, cx| {
        model.drain_finished(
            lost,
            tag,
            Err(crate::bridge::main_thread::BridgeError::TaskFailed),
            cx,
        );
    });

    rig.model
        .update(cx, |model, _| model.flush_blocking())
        .expect("saves");

    assert_eq!(fake.stored("k"), Some(json!(3)));
}

#[gpui::test]
fn a_retry_during_a_drain_that_fails_again_makes_one_more_attempt(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    fake.fail_saves();
    rig.set_raw("a", json!(1), cx);
    settle(cx);
    rig.model.update(cx, |model, cx| {
        model.set_raw("b", json!(2), cx);
        model.flush(cx);
        model.retry_save(cx);
    });
    cx.run_until_parked();

    assert_eq!(fake.writes().len(), 3, "first, the drain, one retry");
    assert!(rig.failure(cx).is_some());
}

#[gpui::test]
fn a_retry_during_a_drain_that_succeeds_makes_no_extra_write(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig(&fake, cx);
    fake.fail_saves();
    rig.set_raw("a", json!(1), cx);
    settle(cx);
    rig.model.update(cx, |model, cx| {
        model.set_raw("b", json!(2), cx);
        model.flush(cx);
        model.retry_save(cx);
    });
    fake.heal_saves();
    cx.run_until_parked();

    assert_eq!(fake.writes().len(), 2, "the drain alone");
    assert_eq!(rig.failure(cx), None);
}

#[gpui::test]
fn the_values_of_a_lost_drain_are_written_by_the_next_blocking_flush(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig_on(&fake, BlockingPool::FAILING, cx);
    rig.set_raw("k", json!(1), cx);
    settle(cx);
    assert!(fake.writes().is_empty(), "the job never reached the store");
    assert_eq!(rig.failed().len(), 1, "one attempt, no restart loop");

    rig.model
        .update(cx, |model, _| model.flush_blocking())
        .expect("saves");

    assert_eq!(fake.writes(), [vec![("k".to_owned(), json!(1))]]);
}

#[gpui::test]
fn a_newer_value_of_ours_replaces_the_lost_one(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig_on(&fake, BlockingPool::FAILING, cx);
    rig.set_raw("k", json!("v1"), cx);
    settle(cx);

    rig.set_raw("k", json!("v2"), cx);
    rig.model
        .update(cx, |model, _| model.flush_blocking())
        .expect("saves");

    assert_eq!(fake.writes(), [vec![("k".to_owned(), json!("v2"))]]);
}

#[gpui::test]
fn a_change_from_elsewhere_wins_over_the_value_of_a_lost_drain(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig_on(&fake, BlockingPool::FAILING, cx);
    rig.set_raw("k", json!(1), cx);
    settle(cx);

    fake.foreign_change("k", json!(2));
    cx.run_until_parked();
    rig.model
        .update(cx, |model, _| model.flush_blocking())
        .expect("saves");

    assert_eq!(fake.stored("k"), Some(json!(2)));
    assert_eq!(rig.raw("k", cx), Some(json!(2)));
}

#[gpui::test]
fn a_reload_drops_the_values_of_a_lost_drain_and_the_store_wins(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig_on(&fake, BlockingPool::FAILING, cx);
    rig.set_raw("k", json!(1), cx);
    settle(cx);

    fake.lag(1);
    cx.run_until_parked();
    rig.model
        .update(cx, |model, _| model.flush_blocking())
        .expect("saves");

    assert_eq!(rig.raw("k", cx), None);
    assert_eq!(fake.stored("k"), None);
}

#[gpui::test]
fn the_restart_after_a_lost_drain_carries_its_values(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([]);
    let rig = rig_on(&fake, BlockingPool::FAILING, cx);
    rig.model.update(cx, |model, cx| {
        model.set_raw("a", json!(1), cx);
        let (batch, tag) = model.take_queue();
        model.set_raw("b", json!(2), cx);
        model.drain_finished(
            batch,
            tag,
            Err(crate::bridge::main_thread::BridgeError::TaskFailed),
            cx,
        );
    });
    cx.run_until_parked();

    let failed = rig.failed();
    assert_eq!(failed.len(), 2);
    assert_eq!(failed[1].keys, ["a", "b"]);
}

// =========================================================
// Quit after a lost drain, with a write from elsewhere that the
// model has not heard of yet
// =========================================================

/// Hands `key = value` to a drain whose job is lost, and lets the model
/// end it: the value waits in `unsent`.
fn lose_drain(rig: &Rig, key: &str, value: Value, cx: &mut TestAppContext) {
    rig.set_raw(key, value, cx);
    settle(cx);
}

/// Whether any write to the store carried `key`.
fn wrote(fake: &FakeSettings, key: &str) -> bool {
    fake.writes()
        .iter()
        .flatten()
        .any(|(written, _)| written == key)
}

#[gpui::test]
fn a_quit_keeps_a_newer_write_from_elsewhere_over_the_value_of_a_lost_drain(
    cx: &mut TestAppContext,
) {
    let fake = FakeSettings::new([("k", json!("O"))]);
    let rig = rig_on(&fake, BlockingPool::FAILING, cx);
    lose_drain(&rig, "k", json!("A"), cx);
    // Stored by the update machine, say; its announcement has not
    // reached the model.
    fake.set_silently("k", json!("B"));

    quit(&rig, cx).expect("saves");

    assert_eq!(fake.stored("k"), Some(json!("B")));
    assert!(!wrote(&fake, "k"), "{:?}", fake.writes());
}

#[gpui::test]
fn a_quit_writes_the_value_of_a_lost_drain_the_store_never_got(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([("k", json!("O"))]);
    let rig = rig_on(&fake, BlockingPool::FAILING, cx);
    lose_drain(&rig, "k", json!("A"), cx);

    quit(&rig, cx).expect("saves");

    assert_eq!(fake.stored("k"), Some(json!("A")));
}

#[gpui::test]
fn a_quit_accepts_a_lost_drain_whose_value_the_store_holds_already(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([("k", json!("O"))]);
    let rig = rig_on(&fake, BlockingPool::FAILING, cx);
    lose_drain(&rig, "k", json!("A"), cx);
    // The job set the value and died in the save.
    fake.set_silently("k", json!("A"));

    quit(&rig, cx).expect("saves");

    assert_eq!(fake.stored("k"), Some(json!("A")));
    assert_eq!(rig.failure(cx), None);
}

#[gpui::test]
fn a_quit_judges_each_key_of_a_lost_drain_on_its_own(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([("a", json!("O")), ("b", json!("O"))]);
    let rig = rig_on(&fake, BlockingPool::FAILING, cx);
    rig.set_raw("a", json!("A"), cx);
    rig.set_raw("b", json!("B"), cx);
    settle(cx);
    fake.set_silently("a", json!("elsewhere"));

    quit(&rig, cx).expect("saves");

    assert_eq!(fake.stored("a"), Some(json!("elsewhere")));
    assert_eq!(fake.stored("b"), Some(json!("B")));
}

#[gpui::test]
fn a_quit_keeps_a_value_from_elsewhere_over_the_lost_removal_of_a_key(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([("k", json!("X"))]);
    let rig = rig_on(&fake, BlockingPool::FAILING, cx);
    lose_drain(&rig, "k", Value::Null, cx);
    fake.set_silently("k", json!("Y"));

    quit(&rig, cx).expect("saves");

    assert_eq!(fake.stored("k"), Some(json!("Y")));
    assert!(!wrote(&fake, "k"), "{:?}", fake.writes());
}

#[gpui::test]
fn a_quit_keeps_a_removal_from_elsewhere_over_the_value_of_a_lost_drain(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([("k", json!("X"))]);
    let rig = rig_on(&fake, BlockingPool::FAILING, cx);
    lose_drain(&rig, "k", json!("A"), cx);
    fake.remove_silently("k");

    quit(&rig, cx).expect("saves");

    assert_eq!(fake.stored("k"), None);
    assert!(!wrote(&fake, "k"), "{:?}", fake.writes());
}

#[gpui::test]
fn a_value_set_again_after_a_lost_drain_gets_the_baseline_of_its_own_drain(
    cx: &mut TestAppContext,
) {
    let fake = FakeSettings::new([("k", json!("O"))]);
    let rig = rig_on(&fake, BlockingPool::FAILING, cx);
    lose_drain(&rig, "k", json!("A"), cx);
    fake.set_silently("k", json!("B"));
    // A newer change of the user replaces the lost value; its drain
    // is lost as well. The store held B when it was handed out.
    lose_drain(&rig, "k", json!("C"), cx);

    quit(&rig, cx).expect("saves");

    assert_eq!(fake.stored("k"), Some(json!("C")));
}

#[gpui::test]
fn a_lost_value_keeps_its_baseline_when_a_later_drain_carries_it_again(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([("k", json!("O"))]);
    let rig = rig_on(&fake, BlockingPool::FAILING, cx);
    lose_drain(&rig, "k", json!("A"), cx);
    fake.set_silently("k", json!("B"));
    // Another key's change starts a drain that carries k = A again
    // and is lost too.
    lose_drain(&rig, "m", json!(1), cx);

    quit(&rig, cx).expect("saves");

    assert_eq!(fake.stored("k"), Some(json!("B")));
    assert!(!wrote(&fake, "k"), "{:?}", fake.writes());
    assert_eq!(fake.stored("m"), Some(json!(1)));
}

/// A drain whose job entered `port.write` and died there, before the
/// model heard of it.
fn drain_whose_job_died_in_the_write(rig: &Rig, fake: &FakeSettings, cx: &mut TestAppContext) {
    fake.before_next_write(|_| panic!("the job dies inside the write"));
    rig.model.update(cx, |model, cx| {
        model.set_raw("k", json!("A"), cx);
        model.flush(cx);
    });
    let ran = std::panic::catch_unwind(crate::test_support::pools::run_deferred_jobs);
    assert!(ran.is_err(), "the job panics");
}

#[gpui::test]
fn a_quit_keeps_a_newer_write_from_elsewhere_over_a_job_that_died_in_the_write(
    cx: &mut TestAppContext,
) {
    let fake = FakeSettings::new([("k", json!("O"))]);
    let rig = rig_on(&fake, BlockingPool::DEFERRED, cx);
    drain_whose_job_died_in_the_write(&rig, &fake, cx);
    fake.set_silently("k", json!("B"));

    quit(&rig, cx).expect("saves");

    assert_eq!(fake.stored("k"), Some(json!("B")));
    assert!(!wrote(&fake, "k"), "{:?}", fake.writes());
}

#[gpui::test]
fn a_quit_writes_the_value_of_a_job_that_died_before_the_store_got_it(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([("k", json!("O"))]);
    let rig = rig_on(&fake, BlockingPool::DEFERRED, cx);
    drain_whose_job_died_in_the_write(&rig, &fake, cx);

    quit(&rig, cx).expect("saves");

    assert_eq!(fake.stored("k"), Some(json!("A")));
}

#[gpui::test]
fn a_quit_saves_the_store_after_a_job_died_in_the_write_when_every_value_is_stale(
    cx: &mut TestAppContext,
) {
    let fake = FakeSettings::new([("k", json!("O"))]);
    let rig = rig_on(&fake, BlockingPool::DEFERRED, cx);
    drain_whose_job_died_in_the_write(&rig, &fake, cx);
    fake.set_silently("k", json!("B"));

    quit(&rig, cx).expect("saves");

    // The dead job may have set values in memory and died in the save,
    // so the quit saves the store although it has nothing to carry.
    assert_eq!(fake.writes(), [Vec::<(String, Value)>::new()]);
}

#[gpui::test]
fn a_quit_writes_again_the_value_of_a_job_that_died_after_the_store_got_it(
    cx: &mut TestAppContext,
) {
    let fake = FakeSettings::new([("k", json!("O"))]);
    let rig = rig_on(&fake, BlockingPool::DEFERRED, cx);
    fake.after_next_write(|_| panic!("the job dies in the save"));
    rig.model.update(cx, |model, cx| {
        model.set_raw("k", json!("A"), cx);
        model.flush(cx);
    });
    let ran = std::panic::catch_unwind(crate::test_support::pools::run_deferred_jobs);
    assert!(ran.is_err(), "the job panics");

    quit(&rig, cx).expect("saves");

    assert_eq!(
        fake.writes(),
        [
            vec![("k".to_owned(), json!("A"))],
            vec![("k".to_owned(), json!("A"))]
        ],
        "the job's write, then the quit's"
    );
    assert_eq!(rig.failure(cx), None);
}

/// Loses the drain of `key = value` the way a panicking job does and
/// lets the model end it.
fn lose_drain_directly(rig: &Rig, key: &str, value: Value, cx: &mut TestAppContext) {
    rig.model.update(cx, |model, cx| {
        model.set_raw(key, value, cx);
        let (batch, tag) = model.take_queue();
        model.drain_finished(
            batch,
            tag,
            Err(crate::bridge::main_thread::BridgeError::TaskFailed),
            cx,
        );
    });
}

#[gpui::test]
fn a_later_drain_does_not_carry_a_lost_value_over_a_newer_write_from_elsewhere(
    cx: &mut TestAppContext,
) {
    let fake = FakeSettings::new([("k", json!("O"))]);
    let rig = rig(&fake, cx);
    lose_drain_directly(&rig, "k", json!("A"), cx);
    fake.set_silently("k", json!("B"));

    rig.set_raw("m", json!(1), cx);
    settle(cx);

    assert_eq!(fake.stored("k"), Some(json!("B")));
    assert!(!wrote(&fake, "k"), "{:?}", fake.writes());
    assert_eq!(fake.stored("m"), Some(json!(1)));
}

#[gpui::test]
fn a_later_drain_still_carries_a_lost_value_the_store_never_got(cx: &mut TestAppContext) {
    let fake = FakeSettings::new([("k", json!("O"))]);
    let rig = rig(&fake, cx);
    lose_drain_directly(&rig, "k", json!("A"), cx);

    rig.set_raw("m", json!(1), cx);
    settle(cx);

    assert_eq!(fake.stored("k"), Some(json!("A")));
}

#[gpui::test]
fn a_quit_keeps_a_write_from_elsewhere_over_a_lost_value_a_waiting_job_carries(
    cx: &mut TestAppContext,
) {
    let fake = FakeSettings::new([("k", json!("O"))]);
    let rig = rig_on(&fake, BlockingPool::FAILING, cx);
    lose_drain(&rig, "k", json!("A"), cx);
    rig.model.update(cx, |model, cx| {
        model.set_raw("m", json!(1), cx);
        // The drain carries k = A again and its job has not run.
        model.flush(cx);
    });
    fake.set_silently("k", json!("B"));

    quit(&rig, cx).expect("saves");

    assert_eq!(fake.stored("k"), Some(json!("B")));
    assert!(!wrote(&fake, "k"), "{:?}", fake.writes());
    assert_eq!(fake.stored("m"), Some(json!(1)));
}

#[gpui::test]
fn a_quit_writes_a_fresh_value_whose_job_has_not_run_over_a_write_from_elsewhere(
    cx: &mut TestAppContext,
) {
    let fake = FakeSettings::new([("k", json!("O"))]);
    let rig = rig_on(&fake, BlockingPool::FAILING, cx);
    rig.model.update(cx, |model, cx| {
        model.set_raw("k", json!("A"), cx);
        model.flush(cx);
    });
    fake.set_silently("k", json!("B"));

    quit(&rig, cx).expect("saves");

    // The user's latest value wins over what is stored, as the queue
    // does at quit; only a job that died inside the write is judged
    // against the store.
    assert_eq!(fake.stored("k"), Some(json!("A")));
}

#[gpui::test]
fn a_quit_right_after_a_drain_carried_a_lost_value_keeps_the_write_from_elsewhere(
    cx: &mut TestAppContext,
) {
    let fake = FakeSettings::new([("k", json!("O"))]);
    let rig = rig_on(&fake, BlockingPool::FAILING, cx);
    lose_drain(&rig, "k", json!("A"), cx);
    fake.set_silently("k", json!("B"));

    rig.model.update(cx, |model, cx| {
        model.set_raw("m", json!(1), cx);
        model.flush(cx);
        model.flush_blocking().expect("saves");
    });

    assert_eq!(fake.stored("k"), Some(json!("B")));
    assert_eq!(fake.stored("m"), Some(json!(1)));
}
