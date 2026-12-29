// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::atomic::Ordering;

use super::*;
use crate::host_api::host::testing::RecordingHost;

fn cap(host: &Arc<RecordingHost>, granted: &[LaunchableKind]) -> LaunchablesCap {
    LaunchablesCap::new(host.clone(), granted.iter().copied().collect())
}

fn start(
    cap: &LaunchablesCap,
    kind: LaunchableKind,
) -> Result<oneshot::Receiver<ListOutcome>, LaunchablesCapError> {
    cap.start_list(kind, Box::new(|| {}))
}

fn answer(receiver: oneshot::Receiver<ListOutcome>) -> ListOutcome {
    torchsnap_base::runtime::block_on(receiver).expect("the host answers")
}

/// Each kind with the other one.
const KINDS: [(LaunchableKind, LaunchableKind); 2] = [
    (LaunchableKind::Application, LaunchableKind::SettingsPane),
    (LaunchableKind::SettingsPane, LaunchableKind::Application),
];

#[test]
fn a_list_of_a_granted_kind_answers_what_the_host_found() {
    let host = Arc::new(RecordingHost::default());
    let found = HostLaunchable {
        id: "id".into(),
        name: "Notes".into(),
        keywords: vec!["text".into()],
        path: None,
        icon: "reference".into(),
    };
    host.launchables
        .lock()
        .expect("not poisoned")
        .push(found.clone());
    let cap = cap(&host, &[LaunchableKind::Application]);

    let listed = answer(start(&cap, LaunchableKind::Application).expect("starts"));

    assert_eq!(listed.expect("the host lists"), [found]);
    assert_eq!(host.calls(), ["start_list_launchables application"]);
}

#[test]
fn a_kind_without_its_grant_neither_lists_nor_opens() {
    for (granted, refused) in KINDS {
        let host = Arc::new(RecordingHost::default());
        let cap = cap(&host, &[granted]);
        let denied = format!("{} not granted", refused.name());

        let listed = start(&cap, refused).expect_err("not granted");
        let opened = cap
            .open(refused, "id", &OpenLimit::none())
            .expect_err("not granted");

        for error in [listed, opened] {
            assert!(
                matches!(&error, LaunchablesCapError::Denied(_)),
                "{error:?}"
            );
            assert_eq!(error.guest_message(), denied);
        }
        assert!(host.calls().is_empty(), "the host was not asked");
    }
}

#[test]
fn an_open_of_a_granted_kind_reaches_the_host_with_the_id() {
    let host = Arc::new(RecordingHost::default());
    let cap = cap(&host, &[LaunchableKind::SettingsPane]);

    cap.open(LaunchableKind::SettingsPane, "abc", &OpenLimit::none())
        .expect("opens");

    assert_eq!(host.calls(), ["open_launchable settings-pane abc"]);
}

#[test]
fn a_failed_open_carries_the_hosts_words() {
    let host = Arc::new(RecordingHost::default());
    *host.launchables_error.lock().expect("not poisoned") = Some("no such thing".to_owned());
    let cap = cap(&host, &[LaunchableKind::Application]);

    let error = cap
        .open(LaunchableKind::Application, "abc", &OpenLimit::none())
        .expect_err("the host refuses");

    assert_eq!(error.guest_message(), "no such thing");
}

#[test]
fn a_second_list_of_a_kind_is_refused_until_the_host_answered_the_first() {
    let host = Arc::new(RecordingHost::default());
    host.hold_launchables.store(true, Ordering::SeqCst);
    let cap = cap(
        &host,
        &[LaunchableKind::Application, LaunchableKind::SettingsPane],
    );
    // Dropped at once, as when the gadget stops waiting.
    drop(start(&cap, LaunchableKind::Application).expect("starts"));

    let error = start(&cap, LaunchableKind::Application).expect_err("still listing");
    assert_eq!(
        error.guest_message(),
        "a list of the application kind is still running"
    );
    // The other kind has a mark of its own.
    drop(start(&cap, LaunchableKind::SettingsPane).expect("starts"));

    let held = host
        .held_launchables
        .lock()
        .expect("not poisoned")
        .remove(0);
    held.send(Ok(Vec::new())).expect("still waited for");
    // The task that clears the mark runs on the runtime.
    while lock(&cap.listing).contains(&LaunchableKind::Application) {
        std::thread::yield_now();
    }
    start(&cap, LaunchableKind::Application).expect("free again");
}

#[test]
fn a_list_the_host_drops_reports_it_and_frees_its_kind() {
    let host = Arc::new(RecordingHost::default());
    host.hold_launchables.store(true, Ordering::SeqCst);
    let cap = cap(&host, &[LaunchableKind::Application]);
    let delivered = start(&cap, LaunchableKind::Application).expect("starts");

    // As a list whose thread panics leaves it.
    drop(
        host.held_launchables
            .lock()
            .expect("not poisoned")
            .remove(0),
    );

    torchsnap_base::runtime::block_on(delivered).expect_err("no answer");
    start(&cap, LaunchableKind::Application).expect("free again");
}

#[test]
fn an_icon_is_drawn_with_the_grant_of_any_kind_and_of_none_without_one() {
    let host = Arc::new(RecordingHost::default());
    host.launchable_icons
        .lock()
        .expect("not poisoned")
        .insert("reference".into(), EntryIcon::Hero("rocket-launch".into()));

    for (kind, _) in KINDS {
        let cap = cap(&host, &[kind]);
        assert_eq!(
            cap.icon("reference"),
            Some(EntryIcon::Hero("rocket-launch".into()))
        );
        assert_eq!(cap.icon("never handed out"), None);
    }
    assert_eq!(cap(&host, &[]).icon("reference"), None);
}
