// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The built Torchsnap Commands gadget on a host: what running one of its
//! rows asks of the app, and a quit that reaches the gadget while its own
//! call still runs.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::built_gadget::*;
use std::sync::Arc;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::host_api::commands::types::ActionAnswer;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_ui_kit::Slot;

const COMMANDS: Built = Built {
    id: "app-torchsnap-builtin-commands",
    wasm: "commands_gadget.wasm",
};

#[test]
fn each_row_of_the_built_gadget_asks_the_app_for_its_command_and_dismisses() {
    let Some(running) = running(COMMANDS) else {
        return;
    };
    let rows = [
        ("settings", "settings", "show_settings None"),
        ("updates", "check-for-updates", "check_for_updates"),
        ("developer", "devtools", "show_devtools"),
        ("quit", "quit", "quit"),
    ];
    for (query, item, call) in rows {
        let entry = row(&running.host, COMMANDS, query, item);

        assert_eq!(
            run_row(&running.host, &entry),
            ActionAnswer::Dismiss,
            "{item}"
        );

        assert_eq!(
            running.services.calls().last().map(String::as_str),
            Some(call),
            "{item}"
        );
    }
    assert_eq!(problems(&running.collector), Vec::<String>::new());
    running.host.disable_all();
}

#[test]
fn a_quit_that_arrives_while_the_quit_row_still_runs_neither_hangs_nor_crashes() {
    let Some(running) = running(COMMANDS) else {
        return;
    };
    let entry = row(&running.host, COMMANDS, "quit", "quit");

    // The app posts its quit to the main thread, which turns the gadgets
    // off while this call may still run. The hook holds the call open
    // until the turn-off has had time to reach the gadget.
    let host = Arc::clone(&running.host.host);
    let (done_sender, done) = std::sync::mpsc::channel();
    let done = Arc::new(Mutex::new(done));
    let while_running = Arc::clone(&done);
    *running.services.on_quit.lock().expect("not poisoned") = Some(Box::new(move || {
        let host = Arc::clone(&host);
        let done_sender = done_sender.clone();
        std::thread::spawn(move || {
            host.disable_all();
            torchsnap_base::best_effort::discard(
                done_sender.send(()),
                "the test gave up waiting and dropped the receiver",
            );
        });
        let early = while_running
            .lock()
            .expect("not poisoned")
            .recv_timeout(Duration::from_millis(500));
        assert_eq!(
            early,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout),
            "the quit waits for the running call"
        );
    }));

    let stamp = UserStamp {
        value: 1,
        user_event_at: Instant::now(),
    };
    let answer = running.host.execute(&entry, Slot::Primary, Some(stamp));

    // The turn-off closes the gadget's lane, so the row's caller is told
    // so. The app has closed its windows by then, so nobody reads it.
    assert_eq!(
        answer.map_err(|error| error.to_string()),
        Err("The gadget was turned off".to_owned())
    );
    assert_eq!(running.services.calls(), ["quit"]);
    done.lock()
        .expect("not poisoned")
        .recv_timeout(WAIT)
        .expect("the quit ends once the call returned");
    // A call the quit cuts short is recorded like any other. That tells of a
    // lost action, and only the quit row itself has nothing to lose.
    assert_eq!(
        problems(&running.collector),
        ["Could not run the entry quit: The gadget was turned off"]
    );
    let status = running
        .host
        .status()
        .borrow()
        .get(&gid(COMMANDS.id))
        .cloned();
    assert_eq!(status.and_then(|status| status.not_running), None);
}
