// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of a native gadget's view lane, over the test-only notes view.

use std::time::Duration;

use super::*;
use crate::console::Collector;
use crate::views::native::tests::{Notes, NotesMsg, NotesView, action, request};
use crate::views::{UiEvent, ViewHost, ViewMessage};

type Messages = tokio::sync::mpsc::UnboundedReceiver<ViewMessage>;

/// The next message of a session, waited for at most ten seconds.
fn next(messages: &mut Messages) -> ViewMessage {
    crate::runtime::block_on(async {
        tokio::time::timeout(Duration::from_secs(10), messages.recv())
            .await
            .expect("a message comes")
            .expect("the lane keeps the channel open")
    })
}

fn tree_keys(message: &ViewMessage) -> Option<Vec<String>> {
    let ViewMessage::Update { tree, .. } = message else {
        panic!("an update, got {message:?}");
    };
    tree.as_ref().map(|tree| {
        tree.collection()
            .expect("a list")
            .items()
            .iter()
            .filter_map(|slot| slot.item())
            .map(|item| item.key().to_owned())
            .collect()
    })
}

struct Rig {
    views: NativeViews,
    host: Arc<ViewHost<NotesView>>,
    notes: Arc<Notes>,
    collector: Collector,
}

fn rig() -> Rig {
    let notes = Notes::with(&["milk", "bread"]);
    let host = Arc::new(ViewHost::<NotesView>::new(Arc::clone(&notes)));
    let collector = Collector::new(true);
    let views = NativeViews::new(
        Arc::clone(&host) as Arc<dyn ErasedUi>,
        "notes",
        collector.log().for_gadget("notes"),
    );
    views.start();
    Rig {
        views,
        host,
        notes,
        collector,
    }
}

fn open(rig: &Rig) -> (SessionId, Messages) {
    let (sink, mut messages) = tokio::sync::mpsc::unbounded_channel();
    let id = rig
        .views
        .sessions()
        .expect("a started gadget has sessions")
        .open(request("notes", ""), sink)
        .expect("opens");
    assert_eq!(
        tree_keys(&next(&mut messages)),
        Some(vec!["milk".to_owned(), "bread".to_owned()])
    );
    (id, messages)
}

#[test]
fn a_started_native_gadget_describes_its_views_and_a_stopped_one_none() {
    let rig = rig();
    assert_eq!(rig.views.views().len(), 1);
    assert_eq!(rig.views.views()[0].name, "notes");

    rig.views.stop(Instant::now() + Duration::from_secs(5));
    assert!(rig.views.views().is_empty());
    assert!(rig.views.sessions().is_none());
}

#[test]
fn a_native_view_runs_the_same_loop() {
    let rig = rig();
    let (id, mut messages) = open(&rig);
    let sessions = rig.views.sessions().expect("sessions");
    rig.notes.take_log();

    sessions.send(id, UiEvent::Query("b".into()), None);
    assert_eq!(
        tree_keys(&next(&mut messages)),
        Some(vec!["bread".to_owned()])
    );

    sessions.send(id, action(&NotesMsg::Listen), None);
    assert_eq!(
        tree_keys(&next(&mut messages)),
        None,
        "an unchanged tree is not sent again"
    );
    let log = rig.notes.take_log();
    assert_eq!(
        log,
        ["update:Query(\"b\")", "view", "update:Msg(Listen)", "view"]
    );
}

#[test]
fn notify_all_reaches_every_session_of_a_native_view_from_another_thread() {
    let rig = rig();
    let (_id, mut messages) = open(&rig);
    rig.notes.notes.lock().unwrap().push("butter".into());

    let host = Arc::clone(&rig.host);
    std::thread::spawn(move || host.notify_all(&NotesMsg::Changed))
        .join()
        .expect("the notifier ends");

    assert_eq!(
        tree_keys(&next(&mut messages)),
        Some(vec![
            "milk".to_owned(),
            "bread".to_owned(),
            "butter".to_owned()
        ])
    );
    assert!(
        rig.notes
            .take_log()
            .contains(&"update:Msg(Changed)".to_owned())
    );
}

#[test]
fn a_panic_in_a_native_view_ends_its_session_as_failed() {
    let rig = rig();
    let (id, mut messages) = open(&rig);
    rig.views
        .sessions()
        .expect("sessions")
        .send(id, action(&NotesMsg::Panic), None);

    assert!(matches!(
        next(&mut messages),
        ViewMessage::Ended {
            reason: crate::views::EndReason::Failed,
            ..
        }
    ));
    let (_again, _messages) = open(&rig);
}

#[test]
fn a_dropped_task_of_a_native_view_is_written_to_the_console() {
    let rig = rig();
    let (id, mut messages) = open(&rig);
    rig.views
        .sessions()
        .expect("sessions")
        .send(id, action(&NotesMsg::Spawn), None);
    next(&mut messages);

    let warned = rig
        .collector
        .records()
        .iter()
        .any(|record| record.message.contains("a native view runs no tasks yet"));
    assert!(warned);
}

#[test]
fn stop_ends_the_sessions_and_closes_each_opened_view_once() {
    let rig = rig();
    let (_id, mut messages) = open(&rig);
    rig.notes.take_log();

    rig.views.stop(Instant::now() + Duration::from_secs(5));
    rig.views.stop(Instant::now() + Duration::from_secs(5));

    assert!(matches!(
        next(&mut messages),
        ViewMessage::Ended {
            reason: crate::views::EndReason::Disabled,
            ..
        }
    ));
    assert_eq!(rig.notes.take_log(), ["close"]);
}

#[test]
fn quit_ends_the_sessions_first_and_closes_the_views_in_the_stop() {
    let rig = rig();
    let (_id, mut messages) = open(&rig);
    rig.notes.take_log();

    rig.views.begin_shutdown();
    assert!(matches!(next(&mut messages), ViewMessage::Ended { .. }));
    assert!(rig.notes.take_log().is_empty(), "no close before the stop");

    rig.views.stop(Instant::now() + Duration::from_secs(5));
    assert_eq!(rig.notes.take_log(), ["close"]);
}

#[test]
fn a_restarted_native_gadget_goes_on_counting_session_ids() {
    let rig = rig();
    let (first, _messages) = open(&rig);
    rig.views.stop(Instant::now() + Duration::from_secs(5));
    rig.views.start();
    let (second, _messages) = open(&rig);
    assert!(second > first, "{second:?} after {first:?}");
}

fn warned(rig: &Rig, text: &str) -> bool {
    rig.collector
        .records()
        .iter()
        .any(|record| record.message.contains(text))
}

#[test]
fn a_stop_while_a_views_call_runs_closes_nothing_and_says_the_call_still_runs() {
    let rig = rig();
    let (id, _messages) = open(&rig);
    let (entered, release) = rig.notes.hold_next_update();
    rig.views
        .sessions()
        .expect("sessions")
        .send(id, UiEvent::Query("m".into()), None);
    entered
        .recv_timeout(Duration::from_secs(10))
        .expect("the update runs");
    rig.notes.take_log();

    assert!(!rig.views.stop(Instant::now()), "the call still runs");

    release.send(()).expect("the update waits");
    assert!(!rig.notes.take_log().contains(&"close".to_owned()));
    assert!(warned(&rig, "did not finish its call in time"));
}

#[test]
fn a_view_whose_close_panics_leaves_a_warning_and_the_stop_ends() {
    let rig = rig();
    let (sink, mut messages) = tokio::sync::mpsc::unbounded_channel();
    rig.views
        .sessions()
        .expect("sessions")
        .open(request("notes", "panic-close"), sink)
        .expect("opens");
    next(&mut messages);

    assert!(rig.views.stop(Instant::now() + Duration::from_secs(5)));

    assert!(rig.notes.take_log().contains(&"close".to_owned()));
    assert!(warned(&rig, "panicked in its close"));
}

#[test]
fn a_native_gadget_s_views_may_open_any_link_the_link_rule_passes() {
    let dir = tempfile::tempdir().expect("tempdir");
    let services = Arc::new(crate::host::testing::RecordingHost::rooted_at(dir.path()));
    let views = super::NativeViews::new(
        Arc::new(crate::views::ViewHost::<
            crate::views::native::tests::NotesView,
        >::new(crate::views::native::tests::Notes::with(&[]))),
        "notes",
        crate::console::Collector::new(true).log(),
    );
    views.set_link_opener(services.clone());
    let opener = views.opener.lock().unwrap().clone().expect("an opener");
    assert!(opener.permits_url("http://example.com"));
    assert!(opener.permits_url("https://example.com"));
    assert!(!opener.permits_url("file:///etc/passwd"));
}
