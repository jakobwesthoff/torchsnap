// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The built System Commands gadget on a host: an action is started once,
//! the launcher hears of its end only when the system answered, and a
//! computer that offers nothing gets no rows.

use std::sync::atomic::Ordering;

use super::built_gadget::*;
use crate::test_support::host_fixture::*;
use torchsnap_gadget_manifest::permissions::SystemAction;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::host_api::commands::types::{ActionAnswer, SearchMessage};
use torchsnap_gadget_services::host_api::host::{HostError, LauncherRequest};

const SYSTEM_COMMANDS: Built = Built {
    id: "app-torchsnap-system-commands",
    wasm: "system_commands_gadget.wasm",
};

/// Whether the gadget asked `request` of the launcher under the stamp of
/// [`run_row`]'s key press.
fn asked(running: &Running, request: LauncherRequest) -> bool {
    running.services.wait_for_call(
        &format!("ask_launcher {} 1 [{request:?}]", SYSTEM_COMMANDS.id),
        WAIT,
    )
}

#[test]
fn the_launcher_closes_once_the_system_accepted_the_action() {
    let Some(running) = running(SYSTEM_COMMANDS) else {
        return;
    };
    let entry = row(&running.host, SYSTEM_COMMANDS, "sleep", "sleep");

    assert_eq!(run_row(&running.host, &entry), ActionAnswer::KeepOpen);

    assert!(
        asked(&running, LauncherRequest::Dismiss),
        "{:?}",
        running.services.calls()
    );
    assert_eq!(
        running.services.calls()[0],
        "start_system_action sleep",
        "{:?}",
        running.services.calls()
    );
    assert_eq!(problems(&running.collector), Vec::<String>::new());
    running.host.disable_all();
}

/// A row starts the action it names, which takes the gadget's grant of
/// that action and the host's mapping of it.
#[test]
fn each_action_row_starts_its_action() {
    use SystemAction::*;

    let Some(running) = running(SYSTEM_COMMANDS) else {
        return;
    };
    // Each action with a query that finds its row, and the row's id.
    let rows = [
        (LockScreen, "lock", "lock-screen"),
        (Sleep, "sleep", "sleep"),
        (Restart, "restart", "restart"),
        (ShutDown, "shutdown", "shutdown"),
        (LogOut, "log out", "log-out"),
        (EmptyTrash, "trash", "empty-trash"),
        (StartScreenSaver, "screen saver", "start-screen-saver"),
        (EjectDisc, "eject", "eject-disc"),
    ];
    assert_eq!(rows.map(|(action, ..)| action), SystemAction::ALL);

    for (action, query, item) in rows {
        let entry = row(&running.host, SYSTEM_COMMANDS, query, item);

        assert_eq!(run_row(&running.host, &entry), ActionAnswer::KeepOpen);

        assert!(
            running
                .services
                .wait_for_call(&format!("start_system_action {}", action.name()), WAIT),
            "{item}: {:?}",
            running.services.calls()
        );
    }
    assert_eq!(problems(&running.collector), Vec::<String>::new());
    running.host.disable_all();
}

#[test]
fn the_dark_mode_row_sets_the_other_mode() {
    let Some(running) = running(SYSTEM_COMMANDS) else {
        return;
    };
    *running.services.dark_mode.lock().expect("not poisoned") = Some(true);
    let entry = row(&running.host, SYSTEM_COMMANDS, "dark", "toggle-appearance");

    assert_eq!(run_row(&running.host, &entry), ActionAnswer::KeepOpen);

    assert!(
        asked(&running, LauncherRequest::Dismiss),
        "{:?}",
        running.services.calls()
    );
    assert_eq!(running.services.calls()[0], "start_set_dark_mode false");
    running.host.disable_all();
}

#[test]
fn a_failed_action_shows_its_message() {
    let Some(running) = running(SYSTEM_COMMANDS) else {
        return;
    };
    *running
        .services
        .system_action_error
        .lock()
        .expect("not poisoned") = Some("the system refused".to_owned());
    let entry = row(&running.host, SYSTEM_COMMANDS, "sleep", "sleep");

    assert_eq!(run_row(&running.host, &entry), ActionAnswer::KeepOpen);

    assert!(
        asked(
            &running,
            LauncherRequest::Fail("Could not run Sleep: the system refused".into())
        ),
        "{:?}",
        running.services.calls()
    );
    running.host.disable_all();
}

/// The system can wait for the user's consent for longer than a call of a
/// gadget may run. No call waits with it: the gadget answers the next row
/// meanwhile and stays on.
#[test]
fn an_action_that_waits_for_the_user_holds_no_call_of_the_gadget() {
    let Some(running) = running(SYSTEM_COMMANDS) else {
        return;
    };
    running
        .services
        .hold_system_actions
        .store(true, Ordering::SeqCst);
    let sleep = row(&running.host, SYSTEM_COMMANDS, "sleep", "sleep");
    assert_eq!(run_row(&running.host, &sleep), ActionAnswer::KeepOpen);

    running
        .services
        .hold_system_actions
        .store(false, Ordering::SeqCst);
    let lock = row(&running.host, SYSTEM_COMMANDS, "lock", "lock-screen");
    assert_eq!(run_row(&running.host, &lock), ActionAnswer::KeepOpen);
    assert!(
        asked(&running, LauncherRequest::Dismiss),
        "{:?}",
        running.services.calls()
    );

    let waiting: Vec<_> = std::mem::take(
        &mut *running
            .services
            .held_system_actions
            .lock()
            .expect("not poisoned"),
    );
    let [sleeping] = <[_; 1]>::try_from(waiting).expect("the sleep still waits");
    sleeping
        .send(Ok::<(), HostError>(()))
        .expect("the host still waits for it");

    let status = running
        .host
        .status()
        .borrow()
        .get(&gid(SYSTEM_COMMANDS.id))
        .cloned();
    assert_eq!(status.and_then(|status| status.not_running), None);
    assert_eq!(problems(&running.collector), Vec::<String>::new());
    running.host.disable_all();
}

#[test]
fn a_computer_that_offers_nothing_gets_the_gadget_without_rows() {
    let Some((mut fixture, collector, _files)) = registered(SYSTEM_COMMANDS) else {
        return;
    };
    fixture
        .services
        .system_actions
        .lock()
        .expect("not poisoned")
        .clear();
    *fixture.services.dark_mode.lock().expect("not poisoned") = None;
    fixture.host.initialize();
    // On this thread, so the gadget runs once the call returns.
    fixture.host.slots[0].start();

    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("sleep", sink));

    let rows: usize = received
        .lock()
        .expect("not poisoned")
        .iter()
        .map(|message| match message {
            SearchMessage::SearchResults { entries, .. } => entries.len(),
            _ => 0,
        })
        .sum();
    assert_eq!(rows, 0);
    assert_eq!(problems(&collector), Vec::<String>::new());
    let status = fixture
        .host
        .status()
        .borrow()
        .get(&gid(SYSTEM_COMMANDS.id))
        .cloned();
    assert_eq!(status.and_then(|status| status.not_running), None);
    fixture.host.disable_all();
}
