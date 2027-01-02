// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use super::super::test_support::{
    OP, assert_needs_a_recent_user_action, edit_caps, failures, stamp_aged, state_with_console,
};
use super::*;
use crate::runtime::clock::FakeClock;
use crate::runtime::requests::{Completion, RequestAccess, RequestOwner, RequestTable};
use torchsnap_base::console::{Collector, ToValue as _};
use torchsnap_gadget_services::caps::SystemActionsCap;
use torchsnap_gadget_services::host_api::host::testing::RecordingHost;

struct Harness {
    state: GadgetState,
    host: Arc<RecordingHost>,
    clock: Arc<FakeClock>,
    collector: Collector,
    completions: mpsc::Receiver<Completion>,
}

/// A state in a call that may start requests and follows a user action,
/// whose manifest names `granted`.
fn harness(granted: impl IntoIterator<Item = SystemAction>) -> Harness {
    let collector = Collector::new(true);
    let host = Arc::new(RecordingHost::default());
    let clock = FakeClock::new();
    let (completed, completions) = mpsc::channel();
    let mut state = state_with_console(&collector);
    state.call_stamp = Some(stamp_aged(Duration::ZERO));
    state.request_access = RequestAccess {
        start: true,
        take: true,
        cancel: true,
    };
    state.current_owner = Some(RequestOwner::Gadget);
    state.requests = Arc::new(RequestTable::new(
        Arc::new(AtomicU64::new(0)),
        clock.clone(),
        move |completion| {
            torchsnap_base::best_effort::discard(completed.send(completion), "the test is over");
        },
    ));
    let granted: BTreeSet<SystemAction> = granted.into_iter().collect();
    edit_caps(&mut state, |caps| {
        caps.system_actions = Some(Arc::new(SystemActionsCap::new(host.clone(), granted)));
    });
    Harness {
        state,
        host,
        clock,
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

    fn start(&mut self, action: GuestAction) -> Result<RequestId, StartError> {
        Host::start(&mut self.state, action)
    }
}

#[test]
fn an_action_starts_for_a_recent_user_action_only() {
    let Harness { state, host, .. } = harness([SystemAction::Sleep]);

    assert_needs_a_recent_user_action(state, |state| {
        matches!(
            Host::start(state, GuestAction::Sleep),
            Err(StartError::Denied(why)) if why == "needs a user action"
        )
    });

    assert!(!host.calls().is_empty());
}

#[test]
fn an_action_without_its_grant_is_denied_and_recorded() {
    let mut harness = harness([SystemAction::Sleep]);

    let error = harness
        .start(GuestAction::Restart)
        .expect_err("only `sleep` is granted");

    assert!(
        matches!(&error, StartError::Denied(why) if why == "restart not granted"),
        "{error:?}"
    );
    assert!(harness.host.calls().is_empty());
    let records = failures(&harness.collector, TARGET);
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].message,
        "Could not complete system-actions start: permission denied: restart not granted"
    );
    assert_eq!(
        records[0].fields,
        [
            ("service", "system-actions"),
            ("call", "start"),
            ("reason", "permission denied: restart not granted"),
        ]
        .map(|(name, value)| (name.to_owned(), value.to_value()))
    );
    assert_eq!(records[0].op, Some(OP));
}

#[test]
fn an_action_the_computer_does_not_offer_is_an_error_of_the_start() {
    let mut harness = harness([SystemAction::EjectDisc]);
    harness
        .host
        .system_actions
        .lock()
        .expect("not poisoned")
        .clear();

    let error = harness
        .start(GuestAction::EjectDisc)
        .expect_err("not offered");

    assert!(
        matches!(&error, StartError::Other(why) if why == "this computer does not offer eject-disc"),
        "{error:?}"
    );
}

#[test]
fn a_second_start_of_a_running_action_is_busy() {
    let mut harness = harness([SystemAction::Sleep]);
    harness
        .host
        .hold_system_actions
        .store(true, Ordering::SeqCst);
    harness.start(GuestAction::Sleep).expect("starts");

    let error = harness
        .start(GuestAction::Sleep)
        .expect_err("still running");

    assert!(
        matches!(&error, StartError::Busy(why) if why == "sleep is still running"),
        "{error:?}"
    );
}

#[test]
fn available_lists_what_the_computer_offers() {
    let mut harness = harness([SystemAction::Sleep]);
    *harness.host.system_actions.lock().expect("not poisoned") =
        vec![SystemAction::Sleep, SystemAction::LogOut];

    assert!(matches!(
        Host::available(&mut harness.state).as_slice(),
        [GuestAction::Sleep, GuestAction::LogOut]
    ));
}

/// The action may wait for a person for longer than a guest call may run,
/// and its completion still carries the stamp that lets the gadget show a
/// message or dismiss the launcher.
#[test]
fn an_outcome_that_arrives_after_the_call_limit_keeps_the_stamp_of_its_start() {
    let mut harness = harness([SystemAction::LockScreen]);
    harness
        .host
        .hold_system_actions
        .store(true, Ordering::SeqCst);
    let id = harness.start(GuestAction::LockScreen).expect("starts");

    harness.clock.advance(Duration::from_secs(121));
    let answer = harness
        .host
        .held_system_actions
        .lock()
        .expect("not poisoned")
        .pop()
        .expect("held");
    answer.send(Ok(())).expect("still waited for");

    let completion = harness.completion();
    assert_eq!(completion.id, id);
    assert!(completion.stamp.is_some());
    assert!(matches!(Host::take(&mut harness.state, id), Some(Ok(()))));
    assert!(Host::take(&mut harness.state, id).is_none());
}

#[test]
fn a_failed_action_reaches_the_gadget_in_the_systems_words_and_is_recorded() {
    let mut harness = harness([SystemAction::EmptyTrash]);
    *harness
        .host
        .system_action_error
        .lock()
        .expect("not poisoned") = Some("the Finder refused".to_owned());

    let id = harness.start(GuestAction::EmptyTrash).expect("starts");
    harness.completion();

    let outcome = Host::take(&mut harness.state, id).expect("an outcome");
    assert!(
        matches!(&outcome, Err(SystemActionError::Failed(why)) if why == "the Finder refused"),
        "{outcome:?}"
    );
    assert!(
        failures(&harness.collector, TARGET)
            .iter()
            .any(|record| record.message
                == "Could not complete system-actions empty-trash: the Finder refused")
    );
}

#[test]
fn a_call_that_starts_no_requests_cannot_start_an_action() {
    let mut harness = harness([SystemAction::Sleep]);
    harness.state.request_access = RequestAccess::NONE;

    assert!(matches!(
        harness.start(GuestAction::Sleep),
        Err(StartError::NotInCall)
    ));
    assert!(harness.host.calls().is_empty());
}
