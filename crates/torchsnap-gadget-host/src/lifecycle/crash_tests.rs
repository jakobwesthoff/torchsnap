// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::lifecycle::SlotChange;
use crate::lifecycle::quit::disable_slots;
use crate::test_support::recording_gadget::{RecordingGadget, fixture};
use serde_json::json;
use std::sync::atomic::Ordering;
use torchsnap_base::console::Collector;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::host_api::gadget_status::{HostNoteKind, notes_of};

// ---------------------------------------------------
// A crashed gadget is started again
// ---------------------------------------------------

#[test]
fn the_first_three_crashes_ask_for_a_restart() {
    let mut f = fixture(RecordingGadget::default(), true).already_running();
    f.status.set_problem(&gid("recorder"), Some("stale".into()));

    for _ in 0..3 {
        f.crash("unreachable");
        f.restart();
    }

    assert!(f.slot.is_enabled());
    assert_eq!(f.enables(), 3);
    assert_eq!(f.disables(), 0, "a crashed instance is already gone");
    assert!(f.status.crashes().is_empty(), "no notice");
    assert!(f.status.problems().is_empty());
    assert_eq!(f.take_shortcut_signals(), 0, "the shortcuts stay");
}

#[test]
fn crashes_older_than_an_hour_do_not_count() {
    let mut f = fixture(RecordingGadget::default(), true);
    f.use_up_restarts();
    f.clock.advance(std::time::Duration::from_secs(60 * 60));

    assert!(!f.crash_answer("unreachable"));

    f.restart();
    assert!(f.slot.is_enabled());
}

#[test]
fn crashes_just_under_an_hour_old_count() {
    let mut f = fixture(RecordingGadget::default(), true);
    f.use_up_restarts();
    f.clock.advance(std::time::Duration::from_secs(60 * 60 - 1));

    assert!(f.crash_answer("unreachable"));

    f.restart();
    assert_eq!(f.enables(), 0, "no restart");
}

#[test]
fn turning_the_gadget_on_again_starts_the_count_of_crashes_at_zero() {
    let mut f = fixture(RecordingGadget::default(), true);
    f.use_up_restarts();
    f.crash("unreachable");
    f.slot.submit(SlotChange::Enabled, json!(true));

    assert!(!f.crash_answer("unreachable"), "it is started again");

    f.restart();
    assert!(f.slot.is_enabled());
}

#[test]
fn a_restart_takes_a_new_place_in_the_start_order_and_ends_the_start_notes() {
    let mut f = fixture(RecordingGadget::default(), true);
    f.slot.start();
    let first_place = f.slot.start_order.load(Ordering::SeqCst);
    let console = Collector::new(false).log();
    for kind in [HostNoteKind::Pictures, HostNoteKind::SqlWorker] {
        f.status
            .set_host_note(&gid("recorder"), kind, "note".into(), &console);
    }

    f.crash("unreachable");
    f.restart();

    assert!(f.slot.start_order.load(Ordering::SeqCst) > first_place);
    assert_eq!(
        notes_of(&f.status, &gid("recorder")),
        [(HostNoteKind::SqlWorker, "note".to_owned())]
    );
}

#[test]
fn a_gadget_turned_off_before_its_restart_stays_off() {
    let mut f = fixture(RecordingGadget::default(), true).already_running();
    f.crash("unreachable");
    f.slot.submit(SlotChange::Enabled, json!(false));

    f.restart();

    assert_eq!(f.enables(), 0);
    assert_eq!(f.disables(), 0);
    assert!(!f.slot.is_enabled());
}

#[test]
fn a_gadget_turned_off_and_on_before_its_restart_starts_once() {
    let mut f = fixture(RecordingGadget::default(), true).already_running();
    f.crash("unreachable");
    f.slot.submit(SlotChange::Enabled, json!(false));
    f.slot.submit(SlotChange::Enabled, json!(true));

    f.restart();

    assert_eq!(f.enables(), 1);
}

#[test]
fn a_restart_that_arrives_during_the_quit_starts_nothing() {
    let mut f = fixture(RecordingGadget::default(), true).already_running();
    f.crash("unreachable");
    disable_slots(std::slice::from_ref(&*f.slot));

    f.restart();

    assert_eq!(f.enables(), 0);
}

#[test]
fn a_restart_that_fails_shows_as_a_failed_start() {
    let mut f = fixture(
        RecordingGadget {
            fail_enable: true,
            ..RecordingGadget::default()
        },
        true,
    )
    .already_running();
    f.crash("unreachable");

    f.restart();

    assert!(!f.slot.is_enabled());
    assert_eq!(f.status.enable_failures().len(), 1);
    assert_eq!(f.take_shortcut_signals(), 1, "its shortcuts are dropped");
}

#[test]
fn a_crash_while_the_gadget_still_starts_is_followed_by_a_restart() {
    let (gadget, gate) = RecordingGadget::default().with_enable_gate();
    let mut f = fixture(gadget, true);
    let start = f.start_on_thread();
    gate.wait_until_started();
    f.crash("unreachable");
    gate.release();
    start.join().expect("the start ends");

    f.restart();

    assert_eq!(f.enables(), 2);
    assert!(f.slot.running.load(Ordering::SeqCst));
}

// ---------------------------------------------------
// A crashed gadget is turned off after its restarts
// ---------------------------------------------------

#[test]
fn a_fourth_crash_within_the_hour_turns_the_gadget_off() {
    let mut f = fixture(RecordingGadget::default(), true);

    f.use_up_restarts();

    f.crash("call the gadget's search(): wasm trap: unreachable");

    assert!(!f.slot.is_enabled());
    assert_eq!(
        f.status.crashes().get("recorder").map(String::as_str),
        Some("call the gadget's search(): wasm trap: unreachable")
    );
    assert_eq!(f.take_shortcut_signals(), 1, "its shortcuts are dropped");
}

#[test]
fn a_gadget_turned_off_by_its_crashes_gives_up_its_place_in_the_start_order() {
    let mut f = fixture(RecordingGadget::default(), true);
    f.slot.start();
    assert_ne!(f.slot.start_order.load(Ordering::SeqCst), 0);
    f.use_up_restarts();

    f.crash("unreachable");
    f.restart();

    assert_eq!(f.slot.start_order.load(Ordering::SeqCst), 0);
    assert_eq!(f.enables(), 1, "it is not started again");
}

#[test]
fn a_change_queued_by_the_last_crash_starts_nothing_after_a_retry() {
    let mut f = fixture(RecordingGadget::default(), true);
    f.use_up_restarts();
    f.crash("unreachable");

    f.slot.submit(SlotChange::Enabled, json!(true));
    f.restart();

    assert_eq!(f.enables(), 1, "the Retry started it, and nothing else");
}

#[test]
fn the_hook_answers_whether_it_turned_the_gadget_off() {
    let f = fixture(RecordingGadget::default(), true);

    for _ in 0..3 {
        assert!(!f.crash_answer("unreachable"), "it is started again");
    }
    assert!(
        f.crash_answer("unreachable"),
        "the fourth crash turns it off"
    );
    assert!(!f.crash_answer("unreachable"), "it is already off");
    let mut quitting = fixture(RecordingGadget::default(), true);
    quitting.use_up_restarts();
    disable_slots(std::slice::from_ref(&*quitting.slot));
    assert!(
        !quitting.crash_answer("unreachable"),
        "a crash during the quit turns nothing off"
    );
}

#[test]
fn turning_a_crashed_gadget_off_calls_no_disable_and_drops_the_note() {
    let mut f = fixture(RecordingGadget::default(), true);
    f.use_up_restarts();
    f.crash("unreachable");

    f.slot.submit(SlotChange::Enabled, json!(false));

    assert_eq!(f.disables(), 0, "the crashed instance is already gone");
    assert!(f.status.crashes().is_empty());
}

#[test]
fn a_crash_of_a_gadget_the_user_turned_off_records_nothing() {
    let mut f = fixture(RecordingGadget::default(), false);

    f.crash("unreachable");

    assert!(f.restarts.try_recv().is_err(), "no restart is asked for");
    assert!(f.status.crashes().is_empty());
}

#[test]
fn switching_a_crashed_gadget_on_clears_the_note_and_starts_it_again() {
    let mut f = fixture(RecordingGadget::default(), true);
    f.use_up_restarts();
    f.crash("unreachable");

    f.slot.submit(SlotChange::Enabled, json!(true));

    assert!(f.slot.is_enabled());
    assert_eq!(f.enables(), 1);
    assert!(f.status.crashes().is_empty());
}

mod through_a_host {
    use crate::test_support::host_fixture::registered_from;
    use crate::test_support::host_fixture::*;
    use std::sync::Arc;
    use torchsnap_gadget_manifest::test_support::gid;
    use torchsnap_gadget_services::gadget_source::source::DirectorySource;
    use torchsnap_gadget_services::host_api::clipboard::{
        ClipContent, ClipboardChange, ContentOrigin,
    };

    #[test]
    fn a_registered_gadget_that_crashes_is_off_noted_by_the_host_and_keeps_its_switch() {
        let mut fixture = fixture();
        let probe = register_crasher(&mut fixture);
        fixture
            .store
            .set("enabled.crasher", serde_json::json!(true));

        probe.use_up_restarts();
        assert!(probe.crash("wasm trap: unreachable"));

        assert_eq!(
            fixture
                .host
                .status
                .crashes()
                .get("crasher")
                .map(String::as_str),
            Some("wasm trap: unreachable")
        );
        assert!(!fixture.host.slots.iter().any(|slot| slot.is_enabled()));
        assert_eq!(
            fixture.store.get("enabled.crasher"),
            Some(serde_json::json!(true))
        );
        assert!(fixture.host.status.enable_failures().is_empty());
    }

    #[test]
    fn a_crashed_gadget_is_started_again_by_the_host() {
        let mut fixture = fixture();
        let probe = register_crasher(&mut fixture);
        fixture
            .store
            .set("enabled.crasher", serde_json::json!(true));
        let _host = started(fixture);
        let wait = std::time::Duration::from_secs(10);
        probe
            .enabled
            .recv_timeout(wait)
            .expect("the launch starts it");

        assert!(!probe.crash("wasm trap: unreachable"));

        probe.enabled.recv_timeout(wait).expect("it starts again");
    }

    #[test]
    fn a_gadget_that_crashed_is_started_again_when_the_host_starts_again() {
        let mut first = fixture();
        let crashed = register_crasher(&mut first);
        first.store.set("enabled.crasher", serde_json::json!(true));
        crashed.use_up_restarts();
        assert!(crashed.crash("wasm trap: unreachable"));

        // The next run reads the settings file, saved as any later change
        // would save it.
        let Fixture {
            dir, host, store, ..
        } = first;
        store.save().expect("the settings file can be written");
        drop((host, store));
        let mut second = fixture_in(dir);
        let again = register_crasher(&mut second);
        let _host = started(second);

        again
            .enabled
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the launch starts it again");
        again.use_up_restarts();
        assert!(
            again.crash("wasm trap: unreachable"),
            "four crashes turn it off in this run too"
        );
    }

    #[test]
    fn a_retry_after_the_fourth_crash_starts_the_gadget_and_counts_from_zero() {
        let mut fixture = fixture();
        let probe = register_crasher(&mut fixture);
        fixture
            .store
            .set("enabled.crasher", serde_json::json!(true));
        probe.use_up_restarts();
        assert!(probe.crash("wasm trap: unreachable"));

        fixture
            .host
            .retry_enable(&gid("crasher"))
            .expect("the switch is still on");

        assert_eq!(probe.enables(), 1);
        assert!(fixture.host.status.crashes().is_empty());
        for _ in 0..3 {
            assert!(
                !probe.crash("wasm trap: unreachable"),
                "it is started again"
            );
        }
        assert!(probe.crash("wasm trap: unreachable"));
    }

    // ---- a gadget that hears of copies ----------------------

    /// The committed fixture that reports what it hears of the clipboard.
    const CLIPBOARD_FIXTURE: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../torchsnap-gadget-runtime/tests/fixtures/clipboard-watch-gadget"
    );

    /// Ends a test that hangs; never reached otherwise.
    const HANGING: std::time::Duration = std::time::Duration::from_secs(10);

    #[test]
    fn a_crashed_gadget_that_was_started_again_hears_the_next_copy() {
        let source = DirectorySource::open(CLIPBOARD_FIXTURE).expect("the fixture opens");
        let (mut fixture, _collector) = registered_from(Arc::new(source));
        // Wires the sink that takes what the gadget reports.
        fixture.host.initialize();
        let services = Arc::clone(&fixture.services);
        let host = TestHost {
            host: Arc::new(fixture.host),
            dir: fixture.dir,
        };
        host.start_gadgets();
        assert!(services.wait_until_watching(true, HANGING));

        let copy = |text: &str| {
            services.copy(ClipboardChange {
                contents: vec![ClipContent::Text(text.to_owned())],
                origin: ContentOrigin::default(),
            });
        };
        let id = gid("clipboard-watch-gadget");
        let mut statuses = host.status.subscribe();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("a runtime");

        host.settings_action(&id, "trap", None)
            .expect("the action runs");
        copy("fatal");
        // The gadget reports each copy it takes. Until it was started again,
        // nobody subscribes, so the copy is made until one is heard of.
        let give_up = std::time::Instant::now() + HANGING;
        loop {
            copy("after");
            let heard = runtime.block_on(async {
                let reported = statuses.wait_for(|statuses| {
                    statuses
                        .get(&id)
                        .is_some_and(|status| status.problem.as_deref() == Some("Text=after;"))
                });
                tokio::time::timeout(std::time::Duration::from_millis(50), reported)
                    .await
                    .is_ok()
            });
            if heard {
                break;
            }
            assert!(std::time::Instant::now() < give_up, "no copy was heard of");
        }
    }
}
