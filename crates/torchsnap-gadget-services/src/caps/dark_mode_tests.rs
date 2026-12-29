// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::host_api::host::testing::RecordingHost;

fn answer(receiver: oneshot::Receiver<Result<(), HostError>>) -> Result<(), HostError> {
    torchsnap_base::runtime::block_on(receiver).expect("the host answers")
}

#[test]
fn get_answers_what_the_computer_says() {
    let host = Arc::new(RecordingHost::default());
    let cap = DarkModeCap::new(host.clone());

    for state in [Some(true), Some(false), None] {
        *host.dark_mode.lock().expect("not poisoned") = state;
        assert_eq!(cap.get(), state);
    }
}

#[test]
fn a_set_reaches_the_host_with_its_value() {
    let host = Arc::new(RecordingHost::default());
    let cap = DarkModeCap::new(host.clone());

    for enabled in [true, false] {
        answer(cap.start_set(enabled).expect("starts")).expect("the host makes it");
    }

    assert_eq!(
        host.calls(),
        ["start_set_dark_mode true", "start_set_dark_mode false"]
    );
}

#[test]
fn a_failure_of_the_system_arrives_with_its_words() {
    let host = Arc::new(RecordingHost::default());
    *host.system_action_error.lock().expect("not poisoned") = Some("refused".to_owned());

    let receiver = DarkModeCap::new(host).start_set(true).expect("starts");

    let error = answer(receiver).expect_err("the system refused");
    assert_eq!(error.reported(), "refused");
}

#[test]
fn a_second_set_is_refused_until_the_system_answered_the_first() {
    let host = Arc::new(RecordingHost::default());
    host.hold_system_actions.store(true, Ordering::SeqCst);
    let cap = DarkModeCap::new(host.clone());
    // Dropped at once, as when the gadget stops waiting.
    drop(cap.start_set(true).expect("starts"));

    let error = cap.start_set(false).expect_err("still changing");
    assert_eq!(error.to_string(), "a dark mode change is still running");

    let held = host
        .held_system_actions
        .lock()
        .expect("not poisoned")
        .pop()
        .expect("held");
    held.send(Ok(())).expect("still waited for");
    // The task that clears the mark runs on the runtime.
    while cap.changing.load(Ordering::SeqCst) {
        std::thread::yield_now();
    }
    cap.start_set(false).expect("free again");
}
