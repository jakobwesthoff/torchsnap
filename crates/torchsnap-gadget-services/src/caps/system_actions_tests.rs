// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::host_api::host::testing::RecordingHost;

fn cap(
    host: &Arc<RecordingHost>,
    granted: impl IntoIterator<Item = SystemAction>,
) -> SystemActionsCap {
    SystemActionsCap::new(host.clone(), granted.into_iter().collect())
}

fn answer(receiver: oneshot::Receiver<SystemActionOutcome>) -> SystemActionOutcome {
    torchsnap_base::runtime::block_on(receiver).expect("the host answers")
}

#[test]
fn each_action_starts_with_its_own_grant() {
    for action in SystemAction::ALL {
        let host = Arc::new(RecordingHost::default());

        let receiver = cap(&host, [action]).start(action).expect("granted");

        answer(receiver).expect("the host takes it on");
        assert_eq!(
            host.calls(),
            [format!("start_system_action {}", action.name())]
        );
    }
}

#[test]
fn an_action_is_refused_when_only_the_others_are_granted() {
    for action in SystemAction::ALL {
        let host = Arc::new(RecordingHost::default());
        let others = SystemAction::ALL
            .into_iter()
            .filter(|other| *other != action);

        let error = cap(&host, others).start(action).expect_err("not granted");

        assert_eq!(
            error.guest_message(),
            format!("{} not granted", action.name())
        );
        assert!(host.calls().is_empty(), "{:?}", host.calls());
    }
}

#[test]
fn available_lists_what_the_computer_offers_granted_or_not() {
    let host = Arc::new(RecordingHost::default());
    *host.system_actions.lock().expect("not poisoned") =
        vec![SystemAction::Sleep, SystemAction::LogOut];

    assert_eq!(
        cap(&host, []).available(),
        [SystemAction::Sleep, SystemAction::LogOut]
    );
}

#[test]
fn an_action_the_computer_does_not_offer_fails_without_reaching_the_host() {
    let host = Arc::new(RecordingHost::default());
    *host.system_actions.lock().expect("not poisoned") = Vec::new();

    let error = cap(&host, [SystemAction::Sleep])
        .start(SystemAction::Sleep)
        .expect_err("not offered");

    assert_eq!(error.guest_message(), "this computer does not offer sleep");
    assert!(host.calls().is_empty(), "{:?}", host.calls());
}

#[test]
fn a_failure_of_the_system_arrives_with_its_words() {
    let host = Arc::new(RecordingHost::default());
    *host.system_action_error.lock().expect("not poisoned") = Some("refused".to_owned());

    let receiver = cap(&host, [SystemAction::Sleep])
        .start(SystemAction::Sleep)
        .expect("starts");

    let error = answer(receiver).expect_err("the system refused");
    assert_eq!(error.reported(), "refused");
}

#[test]
fn an_action_that_still_runs_cannot_start_again_until_the_system_answers() {
    let host = Arc::new(RecordingHost::default());
    host.hold_system_actions
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let cap = cap(&host, [SystemAction::Sleep, SystemAction::Restart]);
    // Dropped at once, as when the gadget stops waiting.
    drop(cap.start(SystemAction::Sleep).expect("starts"));

    let error = cap.start(SystemAction::Sleep).expect_err("still running");
    assert_eq!(error.guest_message(), "sleep is still running");
    let other = cap.start(SystemAction::Restart).expect("another action");

    let mut held = std::mem::take(&mut *host.held_system_actions.lock().expect("not poisoned"));
    for sender in held.drain(..) {
        sender.send(Ok(())).expect("still waited for");
    }
    answer(other).expect("answered");
    // The task that clears the mark runs on the runtime; its receiver for
    // `Sleep` is gone, so wait for the mark itself.
    while lock(&cap.running).contains(&SystemAction::Sleep) {
        std::thread::yield_now();
    }
    cap.start(SystemAction::Sleep).expect("free again");
}
