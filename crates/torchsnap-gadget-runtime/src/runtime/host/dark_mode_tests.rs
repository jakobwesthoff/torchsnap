// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use super::super::test_support::{edit_caps, failures, stamp_aged, state_with_console};
use super::*;
use crate::runtime::clock::FakeClock;
use crate::runtime::requests::{Completion, RequestAccess, RequestOwner, RequestTable};
use torchsnap_base::console::Collector;
use torchsnap_gadget_services::caps::DarkModeCap;
use torchsnap_gadget_services::host_api::host::testing::RecordingHost;

struct Harness {
    state: GadgetState,
    host: Arc<RecordingHost>,
    collector: Collector,
    completions: mpsc::Receiver<Completion>,
}

/// A granted gadget in a call that may start requests and follows no user
/// action, such as a timer's.
fn harness() -> Harness {
    let collector = Collector::new(true);
    let host = Arc::new(RecordingHost::default());
    let (completed, completions) = mpsc::channel();
    let mut state = state_with_console(&collector);
    state.call_stamp = None;
    state.request_access = RequestAccess {
        start: true,
        take: true,
        cancel: true,
    };
    state.current_owner = Some(RequestOwner::Gadget);
    state.requests = Arc::new(RequestTable::new(
        Arc::new(AtomicU64::new(0)),
        FakeClock::new(),
        move |completion| {
            torchsnap_base::best_effort::discard(completed.send(completion), "the test is over");
        },
    ));
    edit_caps(&mut state, |caps| {
        caps.dark_mode = Some(Arc::new(DarkModeCap::new(host.clone())));
    });
    Harness {
        state,
        host,
        collector,
        completions,
    }
}

impl Harness {
    fn completion(&self) -> Completion {
        self.completions
            .recv_timeout(Duration::from_secs(10))
            .expect("a completion should arrive")
    }
}

#[test]
fn get_answers_what_the_computer_says() {
    let mut harness = harness();
    *harness.host.dark_mode.lock().expect("not poisoned") = Some(true);

    assert_eq!(Host::get(&mut harness.state), Some(true));
}

#[test]
fn a_set_needs_no_user_action() {
    let mut harness = harness();

    let id = Host::start_set(&mut harness.state, true).expect("starts");

    let completion = harness.completion();
    assert_eq!(completion.id, id);
    assert!(completion.stamp.is_none(), "nothing to lend");
    assert_eq!(harness.host.calls(), ["start_set_dark_mode true"]);
    assert!(matches!(
        Host::take_set(&mut harness.state, id),
        Some(Ok(()))
    ));
    assert!(Host::take_set(&mut harness.state, id).is_none());
}

/// After a key press the gadget may close the launcher or show a message
/// once the system answered.
#[test]
fn a_set_after_a_user_action_lends_its_stamp_to_the_completion() {
    let mut harness = harness();
    harness.state.call_stamp = Some(stamp_aged(Duration::ZERO));

    Host::start_set(&mut harness.state, false).expect("starts");

    assert!(harness.completion().stamp.is_some());
}

#[test]
fn a_second_set_of_a_running_change_is_busy() {
    let mut harness = harness();
    harness
        .host
        .hold_system_actions
        .store(true, Ordering::SeqCst);
    Host::start_set(&mut harness.state, true).expect("starts");

    let error = Host::start_set(&mut harness.state, false).expect_err("still changing");

    assert!(
        matches!(&error, StartError::Busy(why) if why == "a dark mode change is still running"),
        "{error:?}"
    );
}

#[test]
fn a_failed_change_reaches_the_gadget_in_the_systems_words_and_is_recorded() {
    let mut harness = harness();
    *harness
        .host
        .system_action_error
        .lock()
        .expect("not poisoned") = Some("not allowed".to_owned());

    let id = Host::start_set(&mut harness.state, true).expect("starts");
    harness.completion();

    let outcome = Host::take_set(&mut harness.state, id).expect("an outcome");
    assert!(
        matches!(&outcome, Err(DarkModeError::Failed(why)) if why == "not allowed"),
        "{outcome:?}"
    );
    assert!(
        failures(&harness.collector, TARGET)
            .iter()
            .any(|record| record.message == "Could not complete dark-mode set: not allowed")
    );
}

#[test]
fn a_call_that_starts_no_requests_cannot_change_dark_mode() {
    let mut harness = harness();
    harness.state.request_access = RequestAccess::NONE;

    assert!(matches!(
        Host::start_set(&mut harness.state, true),
        Err(StartError::NotInCall)
    ));
    assert!(harness.host.calls().is_empty());
}
