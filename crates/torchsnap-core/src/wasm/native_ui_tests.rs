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
fn a_failing_run_task_of_a_native_view_is_written_to_the_console() {
    let rig = rig();
    let (id, mut messages) = open(&rig);
    let mut records = rig.collector.subscribe().expect("collecting");

    rig.views.sessions().expect("sessions").send(
        id,
        action(&NotesMsg::RunFails("sync".into())),
        None,
    );
    next(&mut messages);

    let warning = crate::runtime::block_on(async {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let batch = records.next(64).await.ok()?;
                if let Some(record) = batch
                    .records
                    .iter()
                    .find(|record| record.message.contains("The task `sync` of the view notes"))
                {
                    return Some(record.message.clone());
                }
            }
        })
        .await
        .expect("a record comes")
    })
    .expect("the collector keeps its ring");
    assert!(warning.ends_with("failed: the work failed"), "{warning}");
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

// ----- tasks -----

use crate::views::native::tests::PlannedTask;

fn sessions(rig: &Rig) -> Arc<dyn ViewSessions> {
    rig.views.sessions().expect("a started gadget has sessions")
}

/// The first message after `messages` whose list holds `key`.
fn until_item(messages: &mut Messages, key: &str) -> ViewMessage {
    for _ in 0..20 {
        let message = next(messages);
        if tree_keys(&message).is_some_and(|keys| keys.iter().any(|shown| shown == key)) {
            return message;
        }
    }
    panic!("no tree with the item {key} came");
}

fn start_task(rig: &Rig, session: SessionId, key: &str, output: NotesMsg) -> PlannedTask {
    let planned = rig.notes.plan_task(output);
    sessions(rig)
        .send(session, action(&NotesMsg::Hold(key.into())), None)
        .expect("the session is open");
    planned
}

#[test]
fn a_native_task_runs_and_its_message_reaches_the_view_through_the_lane() {
    let rig = rig();
    let (id, mut messages) = open(&rig);
    let planned = start_task(&rig, id, "k", NotesMsg::Add("eggs".into()));
    next(&mut messages);

    planned.release.send(()).unwrap();

    let shown = until_item(&mut messages, "eggs");
    let ViewMessage::Update { stamp, .. } = shown else {
        panic!("an update");
    };
    assert_eq!(stamp, None, "a native task's output carries no stamp");
}

#[test]
fn a_native_task_panic_ends_the_session_failed_through_the_lane() {
    let rig = rig();
    let (id, mut messages) = open(&rig);
    let planned = rig.notes.plan_task(NotesMsg::Tick);
    sessions(&rig)
        .send(id, action(&NotesMsg::Boom("boom".into())), None)
        .expect("open");
    next(&mut messages);

    planned.release.send(()).unwrap();

    assert!(matches!(
        next(&mut messages),
        ViewMessage::Ended {
            reason: EndReason::Failed,
            ..
        }
    ));
}

#[test]
fn shutting_the_views_down_aborts_their_tasks() {
    let rig = rig();
    let (id, mut messages) = open(&rig);
    let planned = start_task(&rig, id, "k", NotesMsg::Tick);
    next(&mut messages);
    planned
        .started
        .recv_timeout(Duration::from_secs(10))
        .expect("the task started");

    rig.views.begin_shutdown();

    assert_eq!(
        planned.dropped.recv_timeout(Duration::from_secs(10)),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected),
        "the task was dropped"
    );
}

#[test]
fn stopping_the_views_aborts_their_tasks_at_once() {
    let rig = rig();
    let (id, mut messages) = open(&rig);
    let planned = start_task(&rig, id, "k", NotesMsg::Tick);
    next(&mut messages);
    planned
        .started
        .recv_timeout(Duration::from_secs(10))
        .expect("the task started");

    assert!(rig.views.stop(Instant::now() + Duration::from_secs(5)));

    assert_eq!(
        planned.dropped.recv_timeout(Duration::from_secs(10)),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected),
        "the task was dropped"
    );
}

#[test]
fn stop_aborts_the_tasks_of_a_view_whose_call_outlasts_the_deadline() {
    let rig = rig();
    let (id, mut messages) = open(&rig);
    let (entered, release) = rig.notes.hold_next_update();
    let planned = rig.notes.plan_task(NotesMsg::Tick);
    sessions(&rig)
        .send(id, action(&NotesMsg::Hold("k".into())), None)
        .expect("the session is open");
    entered
        .recv_timeout(Duration::from_secs(10))
        .expect("the update runs");

    // The deadline has passed, so the stop leaves the running call behind.
    assert!(!rig.views.stop(Instant::now()));
    release.send(()).unwrap();

    assert_eq!(
        planned.dropped.recv_timeout(Duration::from_secs(10)),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected),
        "the task the call started after the stop was aborted at once"
    );
    let _ = &mut messages;
}
