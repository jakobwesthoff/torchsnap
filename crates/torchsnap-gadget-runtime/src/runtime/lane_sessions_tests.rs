// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::runtime::clock::Clock as _;
use torchsnap_gadget_services::host_api::views::SessionReply;
use torchsnap_ui_kit::Slot;

fn quiet() -> ViewSink {
    tokio::sync::mpsc::unbounded_channel().0
}

fn request() -> OpenView {
    OpenView {
        surface: Default::default(),
        view: "list".into(),
        argument: None,
        query: String::new(),
        stamp: None,
        rebuild: false,
        remembered: None,
    }
}

fn ok() -> SessionOutcome {
    SessionOutcome {
        reply: Ok(SessionReply {
            tree: TreeReply::Same,
            effects: Vec::new(),
            subscriptions: Vec::new(),
            ..SessionReply::default()
        }),
        wake_gadget: false,
        op: None,
    }
}

/// Sessions with session 1 open and its open finished.
fn one_open() -> Sessions {
    let mut sessions = Sessions::default();
    sessions
        .open(SessionId(1), request(), quiet())
        .expect("opens");
    let work = sessions.take_work(SessionId(1)).expect("the open");
    sessions.finish(SessionId(1), &work, Ok(Some(ok())), false);
    sessions
}

fn pending(sessions: &mut Sessions) -> Vec<(UiEvent, u64)> {
    match sessions.take_work(SessionId(1)) {
        Some(SessionWork::Update { events, .. }) => events
            .into_iter()
            .map(|queued| {
                (
                    queued.event.into_ui().expect("a launcher event"),
                    queued.seq,
                )
            })
            .collect(),
        other => panic!("expected an update, got {other:?}"),
    }
}

fn query(text: &str) -> UiEvent {
    UiEvent::Query(text.into())
}

fn tick(key: &str) -> UiEvent {
    UiEvent::Tick(key.into())
}

#[test]
fn two_query_changes_merge_in_place_with_the_newer_seq() {
    let mut sessions = one_open();
    let id = SessionId(1);
    sessions.send(id, query("a"), None);
    sessions.send(id, tick("t"), None);
    sessions.send(id, query("ab"), None);

    assert_eq!(pending(&mut sessions), [(query("ab"), 3), (tick("t"), 2)]);
}

#[test]
fn an_event_after_a_barrier_appends() {
    for barrier in [UiEvent::Action("go".into()), UiEvent::Message("m".into())] {
        let mut sessions = one_open();
        let id = SessionId(1);
        sessions.send(id, query("a"), None);
        sessions.send(id, barrier.clone(), None);
        sessions.send(id, query("b"), None);

        let events: Vec<UiEvent> = pending(&mut sessions).into_iter().map(|e| e.0).collect();
        assert_eq!(
            events,
            [query("a"), barrier.clone(), query("b")],
            "{barrier:?}"
        );
    }
}

#[test]
fn ticks_and_settings_merge_per_key_and_selections_merge() {
    let mut sessions = one_open();
    let id = SessionId(1);
    for event in [
        tick("x"),
        tick("y"),
        tick("x"),
        UiEvent::Setting {
            key: "units".into(),
            value: "1".into(),
        },
        UiEvent::Selected(Some(torchsnap_gadget_ui::Selection::new("rows", "a"))),
        UiEvent::Setting {
            key: "units".into(),
            value: "2".into(),
        },
        UiEvent::Selected(None),
    ] {
        sessions.send(id, event, None);
    }

    let events: Vec<UiEvent> = pending(&mut sessions).into_iter().map(|e| e.0).collect();
    assert_eq!(
        events,
        [
            tick("x"),
            tick("y"),
            UiEvent::Setting {
                key: "units".into(),
                value: "2".into()
            },
            UiEvent::Selected(None),
        ]
    );
}

#[test]
fn the_view_sees_the_newest_value_before_an_action_and_none_from_after_it() {
    let mut sessions = one_open();
    let id = SessionId(1);
    sessions.send(id, query("a"), None);
    sessions.send(id, query("ab"), None);
    sessions.send(id, UiEvent::Action("copy".into()), None);
    sessions.send(id, query("abc"), None);

    let events: Vec<UiEvent> = pending(&mut sessions).into_iter().map(|e| e.0).collect();
    assert_eq!(
        events,
        [query("ab"), UiEvent::Action("copy".into()), query("abc")]
    );
}

#[test]
fn an_unstamped_replacement_keeps_the_stamp_of_the_keystroke() {
    let stamp = |value| UserStamp {
        value,
        user_event_at: std::time::Instant::now(),
    };
    let mut sessions = one_open();
    let id = SessionId(1);
    sessions.send(id, query("a"), Some(stamp(4)));
    sessions.send(id, query("ab"), None);
    sessions.send(id, tick("t"), Some(stamp(9)));
    sessions.send(id, tick("t"), Some(stamp(7)));

    let Some(SessionWork::Update { events, .. }) = sessions.take_work(id) else {
        panic!("an update");
    };
    let kept: Vec<(UiEvent, Option<u64>)> = events
        .into_iter()
        .map(|queued| {
            (
                queued.event.into_ui().expect("a launcher event"),
                queued.stamp.map(|stamp| stamp.value),
            )
        })
        .collect();
    assert_eq!(kept, [(query("ab"), Some(4)), (tick("t"), Some(9))]);
}

#[test]
fn nine_sessions_refuse_the_ninth_open() {
    let mut sessions = Sessions::default();
    for id in 1..=MAX_SESSIONS as u64 {
        sessions
            .open(SessionId(id), request(), quiet())
            .expect("opens");
        let work = sessions.take_work(SessionId(id)).expect("the open");
        sessions.finish(SessionId(id), &work, Ok(Some(ok())), false);
        // Closing, its close call not run yet: still counted.
        sessions.close(SessionId(id));
    }

    assert_eq!(
        sessions.open(SessionId(9), request(), quiet()),
        Err(OpenRefused::TooMany {
            limit: MAX_SESSIONS
        })
    );
}

#[test]
fn a_second_launcher_session_of_one_gadget_is_refused_while_the_first_lives() {
    let mut sessions = Sessions::default();
    sessions
        .open(SessionId(1), request(), quiet())
        .expect("opens");
    assert_eq!(
        sessions.open(SessionId(2), request(), quiet()),
        Err(OpenRefused::AlreadyOpen),
        "while opening"
    );
    let work = sessions.take_work(SessionId(1)).expect("the open");
    assert_eq!(
        sessions.open(SessionId(2), request(), quiet()),
        Err(OpenRefused::AlreadyOpen),
        "while its open runs"
    );
    sessions.finish(SessionId(1), &work, Ok(Some(ok())), false);
    sessions.close(SessionId(1));
    sessions
        .open(SessionId(2), request(), quiet())
        .expect("the first one is closing");
}

#[test]
fn a_closed_session_takes_no_event() {
    let mut sessions = one_open();
    sessions.close(SessionId(1));
    assert_eq!(sessions.send(SessionId(1), query("a"), None), None);
    assert_eq!(sessions.send(SessionId(5), query("a"), None), None);
}

// ----- action tables ------------------------------------------------

use std::sync::Arc;

/// A view with an actionable beside a list, a row with two slots, an
/// overlay with a dismiss command and a markdown link. `tag` goes into
/// every command, so trees of two gadgets tell their commands apart.
fn tree(tag: &str) -> Arc<torchsnap_gadget_services::host_api::views::ViewTree> {
    use serde_json::json;
    let actionable = |key: &str, actions: serde_json::Value| {
        json!({ "actionable": { "key": key, "label": key, "actions": actions,
            "child": { "text": { "text": key } } } })
    };
    crate::test_trees::view_tree(&json!({ "div": { "children": [
        actionable("result", json!({ "primary": { "command": format!("{tag}:copy-result") } })),
        crate::test_trees::list("history", 1, 0, vec![actionable("h1", json!({
            "primary": { "command": format!("{tag}:copy-h1") },
            "open_settings": { "command": format!("{tag}:settings") }
        }))]),
        actionable("help", json!({ "primary": { "command": format!("{tag}:help") } })),
        { "overlay": { "label": "Sure?", "dismiss": format!("{tag}:dismiss"),
            "child": actionable("ok", json!({ "primary": { "command": format!("{tag}:ok") } })) } },
        { "markdown": { "source": "[docs](https://example.com/docs)" } }
    ] } }))
}

/// The paths of [`tree`]: the actionable beside the list, the row, the
/// actionable after the list, the overlay and the markdown.
const RESULT: &str = "/#0/result";
const ROW: &str = "/#0/history/h1";
const HELP: &str = "/#0/help";
const OVERLAY: &str = "/#0/#3";
const MARKDOWN: &str = "/#0/#4";

fn valid(tag: &str) -> SessionOutcome {
    SessionOutcome {
        reply: Ok(SessionReply {
            tree: TreeReply::Valid(tree(tag)),
            effects: Vec::new(),
            subscriptions: Vec::new(),
            ..SessionReply::default()
        }),
        wake_gadget: false,
        op: None,
    }
}

fn stamp(value: u64) -> UserStamp {
    UserStamp {
        value,
        user_event_at: std::time::Instant::now(),
    }
}

/// Session 1 open with the first tree of `tag` as version 1.
fn with_tree(tag: &str) -> Sessions {
    let mut sessions = Sessions::default();
    sessions
        .open(SessionId(1), request(), quiet())
        .expect("opens");
    let work = sessions.take_work(SessionId(1)).expect("the open");
    sessions.finish(SessionId(1), &work, Ok(Some(valid(tag))), false);
    sessions
}

/// Run one update of session 1 that answers with a new tree.
fn next_tree(sessions: &mut Sessions, tag: &str) {
    sessions.send(SessionId(1), query("x"), None);
    let work = sessions.take_work(SessionId(1)).expect("an update");
    sessions.finish(SessionId(1), &work, Ok(Some(valid(tag))), false);
}

fn paths() -> (String, String, String) {
    (RESULT.to_owned(), ROW.to_owned(), HELP.to_owned())
}

#[test]
fn an_activation_queues_the_action_as_a_stamped_barrier() {
    let mut sessions = with_tree("a");
    let (inline, item, _) = paths();

    let activated = sessions
        .activate(SessionId(1), 1, &item, Slot::Primary, stamp(5))
        .expect("the item's action");
    assert_eq!(
        activated,
        Activated {
            view: "list".into(),
            item_key: Some("h1".into()),
            seq: 1
        }
    );
    let inline_run = sessions
        .activate(SessionId(1), 1, &inline, Slot::Primary, stamp(6))
        .expect("the action beside the list");
    assert_eq!(inline_run.item_key, None, "outside a row it names no item");

    let Some(SessionWork::Update { events, .. }) = sessions.take_work(SessionId(1)) else {
        panic!("an update");
    };
    let queued: Vec<(UiEvent, Option<u64>)> = events
        .into_iter()
        .map(|queued| {
            (
                queued.event.into_ui().expect("a launcher event"),
                queued.stamp.map(|stamp| stamp.value),
            )
        })
        .collect();
    assert_eq!(
        queued,
        [
            (UiEvent::Action("a:copy-h1".into()), Some(5)),
            (UiEvent::Action("a:copy-result".into()), Some(6))
        ]
    );
}

#[test]
fn an_action_after_the_list_runs_at_its_path_and_names_no_item() {
    let mut sessions = with_tree("a");
    let (_, _, help) = paths();

    let activated = sessions
        .activate(SessionId(1), 1, &help, Slot::Primary, stamp(1))
        .expect("the action after the list");
    assert_eq!(activated.item_key, None);
}

#[test]
fn a_dismiss_queues_the_overlay_s_command_as_a_stamped_action() {
    let mut sessions = with_tree("a");

    assert_eq!(
        sessions.dismiss(SessionId(1), 1, ROW, stamp(1)),
        None,
        "no overlay there"
    );
    let seq = sessions
        .dismiss(SessionId(1), 1, OVERLAY, stamp(4))
        .expect("the overlay's dismiss");

    let Some(SessionWork::Update { events, .. }) = sessions.take_work(SessionId(1)) else {
        panic!("an update");
    };
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].seq, seq);
    assert_eq!(events[0].stamp.map(|stamp| stamp.value), Some(4));
    assert_eq!(
        events[0].event.clone().into_ui(),
        Some(UiEvent::Action("a:dismiss".into()))
    );
}

#[test]
fn a_dismiss_of_a_version_no_longer_held_is_dropped() {
    let mut sessions = with_tree("a");
    next_tree(&mut sessions, "b");
    sessions.report_painted(SessionId(1), 2);
    assert_eq!(sessions.dismiss(SessionId(1), 1, OVERLAY, stamp(1)), None);
    assert!(
        sessions
            .dismiss(SessionId(1), 2, OVERLAY, stamp(2))
            .is_some()
    );
}

#[test]
fn a_link_is_found_by_its_markdown_s_path_and_number() {
    let sessions = with_tree("a");
    assert_eq!(
        sessions
            .link(SessionId(1), 1, MARKDOWN, 0)
            .map(|link| link.url().to_owned()),
        Ok("https://example.com/docs".to_owned())
    );
    assert_eq!(
        sessions.link(SessionId(1), 1, MARKDOWN, 1),
        Err(LinkRefused::NoSuchLink)
    );
    assert_eq!(
        sessions.link(SessionId(1), 2, MARKDOWN, 0),
        Err(LinkRefused::NoSuchLink),
        "a version not sent yet"
    );
}

#[test]
fn an_activation_of_a_version_no_longer_held_is_dropped() {
    let mut sessions = with_tree("a");
    next_tree(&mut sessions, "b");
    sessions.report_painted(SessionId(1), 2);
    let (_, item, _) = paths();

    assert_eq!(
        sessions.activate(SessionId(1), 1, &item, Slot::Primary, stamp(1)),
        None
    );
    assert!(
        sessions
            .activate(SessionId(1), 2, &item, Slot::Primary, stamp(2))
            .is_some()
    );
    assert_eq!(
        sessions.activate(SessionId(1), 3, &item, Slot::Primary, stamp(3)),
        None,
        "a version not sent yet"
    );
}

#[test]
fn a_burst_of_trees_before_a_paint_keeps_the_painted_table() {
    let mut sessions = with_tree("a");
    sessions.report_painted(SessionId(1), 1);
    for _ in 0..10 {
        next_tree(&mut sessions, "b");
    }
    let (_, item, _) = paths();

    assert!(
        sessions
            .activate(SessionId(1), 1, &item, Slot::Primary, stamp(1))
            .is_some(),
        "the painted version stays"
    );
    assert!(
        sessions
            .activate(SessionId(1), 11, &item, Slot::Primary, stamp(2))
            .is_some(),
        "the newest stays"
    );
    assert_eq!(
        sessions.activate(SessionId(1), 2, &item, Slot::Primary, stamp(3)),
        None,
        "the oldest unpainted one went"
    );
    let held = sessions.slots[&SessionId(1)].tables.versions.len();
    assert_eq!(held, MAX_TABLES);
}

#[test]
fn an_activation_of_a_closed_or_opening_session_is_dropped() {
    let (_, item, _) = paths();
    let mut sessions = with_tree("a");
    sessions.close(SessionId(1));
    assert_eq!(
        sessions.activate(SessionId(1), 1, &item, Slot::Primary, stamp(1)),
        None
    );

    let mut opening = Sessions::default();
    opening
        .open(SessionId(1), request(), quiet())
        .expect("opens");
    assert_eq!(
        opening.activate(SessionId(1), 1, &item, Slot::Primary, stamp(1)),
        None
    );
}

#[test]
fn an_activation_of_an_absent_path_or_slot_is_dropped() {
    let mut sessions = with_tree("a");
    let (inline, item, _) = paths();

    assert_eq!(
        sessions.activate(SessionId(1), 1, "/nowhere", Slot::Primary, stamp(1)),
        None
    );
    assert_eq!(
        sessions.activate(SessionId(1), 1, &inline, Slot::Delete, stamp(1)),
        None,
        "the inline has no delete action"
    );
    assert_eq!(
        sessions.activate(SessionId(7), 1, &item, Slot::Primary, stamp(1)),
        None,
        "a made-up session"
    );
}

#[test]
fn two_gadgets_with_the_same_path_run_their_own_commands() {
    let (_, item, _) = paths();
    let mut first = with_tree("first");
    let mut second = with_tree("second");
    first.activate(SessionId(1), 1, &item, Slot::Primary, stamp(1));
    second.activate(SessionId(1), 1, &item, Slot::Primary, stamp(1));

    let command = |sessions: &mut Sessions| match sessions.take_work(SessionId(1)) {
        Some(SessionWork::Update { events, .. }) => {
            events[0].event.clone().into_ui().expect("a launcher event")
        }
        other => panic!("an update, got {other:?}"),
    };
    assert_eq!(command(&mut first), UiEvent::Action("first:copy-h1".into()));
    assert_eq!(
        command(&mut second),
        UiEvent::Action("second:copy-h1".into())
    );
}

/// The `gadget_initiated` of the message a finished call publishes.
fn initiated(sessions: &mut Sessions, events: Vec<(UiEvent, Option<UserStamp>)>) -> bool {
    for (event, stamp) in events {
        sessions.send(SessionId(1), event, stamp);
    }
    let work = sessions.take_work(SessionId(1)).expect("an update");
    let finished = sessions.finish(SessionId(1), &work, Ok(Some(valid("a"))), false);
    match finished.message {
        Some((
            _,
            ViewMessage::Update {
                gadget_initiated, ..
            },
        )) => gadget_initiated,
        other => panic!("an update, got {other:?}"),
    }
}

fn selected(key: &str) -> UiEvent {
    UiEvent::Selected(Some(torchsnap_gadget_ui::Selection::new("rows", key)))
}

#[test]
fn a_call_is_the_gadgets_own_when_its_batch_holds_an_event_no_user_input_caused() {
    let mut sessions = with_tree("a");
    let setting = UiEvent::Setting {
        key: "units".into(),
        value: "\"metric\"".into(),
    };
    let cases = [
        (query("a"), Some(stamp(1)), false, "typing"),
        (query("b"), None, true, "a set-query echo"),
        (selected("h1"), Some(stamp(2)), false, "the user's move"),
        (
            selected("h2"),
            None,
            false,
            "the launcher's report of a move",
        ),
        (
            UiEvent::Action("x".into()),
            Some(stamp(3)),
            false,
            "an action",
        ),
        (tick("t"), None, true, "a timer"),
        (setting, None, true, "a setting change"),
        (UiEvent::Message("synced".into()), None, true, "a notify"),
    ];
    for (event, stamp, expected, what) in cases {
        assert_eq!(
            initiated(&mut sessions, vec![(event, stamp)]),
            expected,
            "{what}"
        );
    }
}

#[test]
fn a_completion_takes_no_seq_and_lends_the_call_its_stamp() {
    let mut sessions = with_tree("a");
    let inherited = stamp(5);
    assert!(sessions.completed(SessionId(1), 7, Some(inherited)));

    let work = sessions.take_work(SessionId(1)).expect("an update");
    let SessionWork::Update { events, .. } = &work else {
        panic!("an update, got {work:?}");
    };
    assert_eq!(events.len(), 1);
    assert_eq!((events[0].seq, events[0].stamp), (0, Some(inherited)));
    let finished = sessions.finish(SessionId(1), &work, Ok(Some(valid("b"))), false);
    match finished.message {
        Some((
            _,
            ViewMessage::Update {
                covered,
                stamp: told,
                ..
            },
        )) => {
            assert_eq!(covered, 0);
            assert_eq!(
                told,
                Some(inherited),
                "the call carries the inherited stamp"
            );
        }
        other => panic!("an update, got {other:?}"),
    }
}

/// The `gadget_initiated` of the message a call publishes that holds
/// only a completion carrying `inherited`.
fn completion_initiated(inherited: Option<UserStamp>) -> bool {
    let mut sessions = with_tree("a");
    assert!(sessions.completed(SessionId(1), 7, inherited));
    let work = sessions.take_work(SessionId(1)).expect("an update");
    let finished = sessions.finish(SessionId(1), &work, Ok(Some(valid("b"))), false);
    match finished.message {
        Some((
            _,
            ViewMessage::Update {
                gadget_initiated, ..
            },
        )) => gadget_initiated,
        other => panic!("an update, got {other:?}"),
    }
}

#[test]
fn a_stamped_completion_is_the_users_change_not_the_gadgets() {
    assert!(!completion_initiated(Some(stamp(5))));
}

#[test]
fn an_unstamped_completion_is_the_gadgets_own_change() {
    assert!(completion_initiated(None));
}

#[test]
fn a_completion_is_a_barrier_for_the_coalescing_of_queries() {
    let mut sessions = one_open();
    sessions.send(SessionId(1), query("a"), None);
    assert!(sessions.completed(SessionId(1), 7, None));
    sessions.send(SessionId(1), query("b"), None);

    let Some(SessionWork::Update { events, .. }) = sessions.take_work(SessionId(1)) else {
        panic!("an update");
    };

    let seen: Vec<(QueuedEvent, u64)> = events
        .into_iter()
        .map(|queued| (queued.event, queued.seq))
        .collect();
    assert_eq!(
        seen,
        [
            (QueuedEvent::Ui(query("a")), 1),
            (QueuedEvent::Completed(7), 0),
            (QueuedEvent::Ui(query("b")), 2)
        ]
    );
}

#[test]
fn a_session_takes_a_completion_while_it_opens_runs_or_is_open_and_not_after() {
    let mut sessions = Sessions::default();
    sessions
        .open(SessionId(1), request(), quiet())
        .expect("opens");
    assert!(sessions.completed(SessionId(1), 1, None), "opening");
    let work = sessions.take_work(SessionId(1)).expect("the open");
    assert!(sessions.completed(SessionId(1), 2, None), "the open runs");
    sessions.finish(SessionId(1), &work, Ok(Some(ok())), false);
    assert!(sessions.completed(SessionId(1), 3, None), "open");

    sessions.close(SessionId(1));

    assert!(!sessions.completed(SessionId(1), 4, None), "closing");
    assert!(!sessions.completed(SessionId(2), 5, None), "unknown");
}

#[test]
fn a_batch_that_mixes_the_users_events_with_the_gadgets_is_the_gadgets() {
    let mut sessions = with_tree("a");
    assert!(initiated(
        &mut sessions,
        vec![(selected("h1"), Some(stamp(1))), (tick("t"), None)]
    ));
    assert!(initiated(
        &mut sessions,
        vec![
            (query("a"), Some(stamp(2))),
            (UiEvent::Message("m".into()), None)
        ]
    ));
}

#[test]
fn an_echo_that_replaces_the_users_query_makes_the_call_the_gadgets() {
    let mut sessions = with_tree("a");
    assert!(initiated(
        &mut sessions,
        vec![(query("a"), Some(stamp(1))), (query("b"), None)]
    ));
    // The other way round the user's text replaces the echo, which
    // still came from the gadget.
    assert!(initiated(
        &mut sessions,
        vec![(query("c"), None), (query("d"), Some(stamp(2)))]
    ));
}

#[test]
fn a_native_task_done_joins_the_session_as_a_barrier_of_the_hosts_without_a_stamp() {
    let mut sessions = one_open();
    sessions.send(SessionId(1), query("a"), None);
    assert!(sessions.task_done(SessionId(1), 5));
    sessions.send(SessionId(1), query("b"), None);

    let Some(SessionWork::Update { events, .. }) = sessions.take_work(SessionId(1)) else {
        panic!("an update");
    };

    let seen: Vec<(QueuedEvent, Option<UserStamp>, u64)> = events
        .into_iter()
        .map(|queued| (queued.event, queued.stamp, queued.seq))
        .collect();
    assert_eq!(
        seen,
        [
            (QueuedEvent::Ui(query("a")), None, 1),
            (QueuedEvent::TaskDone(5), None, 0),
            (QueuedEvent::Ui(query("b")), None, 2)
        ]
    );
}

#[test]
fn a_native_task_done_is_the_gadgets_own_change() {
    let mut sessions = with_tree("a");
    assert!(sessions.task_done(SessionId(1), 5));
    let work = sessions.take_work(SessionId(1)).expect("an update");
    let finished = sessions.finish(SessionId(1), &work, Ok(Some(valid("b"))), false);
    let Some((
        _,
        ViewMessage::Update {
            gadget_initiated, ..
        },
    )) = finished.message
    else {
        panic!("an update");
    };
    assert!(gadget_initiated);
}

#[test]
fn a_session_takes_a_task_event_only_while_it_lives() {
    let mut sessions = one_open();
    assert!(sessions.task_done(SessionId(1), 1));
    sessions.close(SessionId(1));

    assert!(!sessions.task_done(SessionId(1), 2), "closing");
    assert!(!sessions.task_done(SessionId(9), 3), "unknown");
}

#[test]
fn a_task_that_panics_ends_an_open_session_as_a_host_panic_does() {
    let mut sessions = one_open();
    sessions.send(SessionId(1), query("a"), None);

    let Some((_, ViewMessage::Ended { session, reason })) = sessions.task_failed(SessionId(1))
    else {
        panic!("the session ended");
    };

    assert_eq!((session, reason), (SessionId(1), EndReason::Failed));
    assert!(
        !sessions.task_done(SessionId(1), 1),
        "it takes no event any more"
    );
    assert_eq!(
        sessions.take_marks(),
        [Mark::Closed(SessionId(1))],
        "the target hears the session ended"
    );
    assert!(matches!(
        sessions.take_work(SessionId(1)),
        Some(SessionWork::Close)
    ));
}

#[test]
fn a_task_that_panics_while_the_open_runs_ends_the_session_when_the_open_returns() {
    let mut sessions = Sessions::default();
    let (sink, mut receiver) = tokio::sync::mpsc::unbounded_channel();
    sessions.open(SessionId(1), request(), sink).expect("opens");
    let work = sessions.take_work(SessionId(1)).expect("the open");

    assert!(
        sessions.task_failed(SessionId(1)).is_none(),
        "the open is in the guest"
    );
    let finished = sessions.finish(SessionId(1), &work, Ok(Some(ok())), false);

    let Some((_, ViewMessage::Ended { reason, .. })) = finished.message else {
        panic!("the session ended, got {:?}", finished.message);
    };
    assert_eq!(reason, EndReason::Failed);
    assert!(receiver.try_recv().is_err(), "the lane sends the message");
    assert!(matches!(
        sessions.take_work(SessionId(1)),
        Some(SessionWork::Close)
    ));
}

#[test]
fn a_task_panic_of_a_closing_or_unknown_session_changes_nothing() {
    let mut sessions = one_open();
    sessions.close(SessionId(1));
    sessions.take_marks();

    assert!(sessions.task_failed(SessionId(1)).is_none());
    assert!(sessions.task_failed(SessionId(9)).is_none());
    assert!(sessions.take_marks().is_empty());
}

#[test]
fn no_open_is_the_gadgets_own_change() {
    for (rebuild, stamped) in [(false, true), (false, false), (true, false)] {
        let mut sessions = Sessions::default();
        let mut open = request();
        open.rebuild = rebuild;
        open.stamp = stamped.then(|| stamp(1));
        sessions.open(SessionId(1), open, quiet()).expect("opens");
        let work = sessions.take_work(SessionId(1)).expect("the open");
        let finished = sessions.finish(SessionId(1), &work, Ok(Some(valid("a"))), false);
        let Some((
            _,
            ViewMessage::Update {
                gadget_initiated,
                entry,
                ..
            },
        )) = finished.message
        else {
            panic!("an update");
        };
        assert!(!gadget_initiated, "rebuild {rebuild}, stamped {stamped}");
        assert_eq!(
            entry,
            if rebuild {
                UpdateEntry::Rebuild
            } else {
                UpdateEntry::OpenUser
            }
        );
    }
}

// ---- footer lines ----

fn update_saying(session: u64, failed: Option<&str>, messages: &[&str]) -> ViewMessage {
    ViewMessage::Update {
        session: SessionId(session),
        version: 1,
        tree: None,
        refused: None,
        failed: failed.map(str::to_owned),
        subscribes_selection: false,
        covered: 0,
        effects: messages
            .iter()
            .map(|text| Effect::ShowMessage((*text).to_owned()))
            .chain([Effect::CloseView])
            .collect(),
        stamp: None,
        entry: UpdateEntry::Update,
        gadget_initiated: false,
        images: ViewImages::default(),
    }
}

fn lines(message: &ViewMessage) -> (Option<String>, Vec<String>, usize) {
    let ViewMessage::Update {
        failed, effects, ..
    } = message
    else {
        panic!("an update");
    };
    let shown = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::ShowMessage(text) => Some(text.clone()),
            _ => None,
        })
        .collect();
    (failed.clone(), shown, effects.len())
}

#[test]
fn a_session_earns_one_footer_line_per_note_window() {
    let clock = crate::runtime::clock::FakeClock::new();
    let notes = GadgetNotes::new(Arc::clone(&clock) as Arc<dyn crate::runtime::clock::Clock>);

    let mut first = update_saying(1, None, &["saved", "and again"]);
    limit_lines(&notes, &mut HeldLines::default(), clock.now(), &mut first);
    assert_eq!(
        lines(&first),
        (None, vec!["saved".to_owned()], 2),
        "the second message of the window goes, the close stays"
    );

    let mut failed = update_saying(1, Some("no disk"), &[]);
    limit_lines(&notes, &mut HeldLines::default(), clock.now(), &mut failed);
    assert_eq!(lines(&failed), (None, Vec::new(), 1), "held back");

    let mut other = update_saying(2, Some("no disk"), &[]);
    limit_lines(&notes, &mut HeldLines::default(), clock.now(), &mut other);
    assert_eq!(
        lines(&other).0.as_deref(),
        Some("no disk"),
        "another session has a window of its own"
    );

    clock.advance(crate::gadget_notes::NOTE_WINDOW);
    let mut later = update_saying(1, Some("no disk"), &["later"]);
    limit_lines(&notes, &mut HeldLines::default(), clock.now(), &mut later);
    assert_eq!(
        lines(&later),
        (Some("no disk".to_owned()), Vec::new(), 1),
        "the failure takes the new window first"
    );
}

/// A view that talks on every keystroke gets one record per window,
/// not one per held line; the lines held after it are counted into the
/// next record.
#[test]
fn held_back_lines_are_recorded_once_per_window() {
    let clock = crate::runtime::clock::FakeClock::new();
    let notes = GadgetNotes::new(Arc::clone(&clock) as Arc<dyn crate::runtime::clock::Clock>);
    let mut held = HeldLines::default();

    let mut first = update_saying(1, None, &["one", "two", "three"]);
    let recorded = limit_lines(&notes, &mut held, clock.now(), &mut first);
    assert_eq!(
        recorded.as_deref(),
        Some("Held back a view's footer line (one per 2 s): two")
    );

    clock.advance(crate::gadget_notes::NOTE_WINDOW);
    let mut later = update_saying(1, None, &["four", "five"]);
    let recorded = limit_lines(&notes, &mut held, clock.now(), &mut later);
    assert_eq!(
        recorded.as_deref(),
        Some(
            "Held back a view's footer line (one per 2 s): five; \
                 1 more held back since the last record"
        )
    );
}

/// Lines held after the last record of a burst are named when the
/// session ends, and the session leaves the table.
#[test]
fn the_lines_held_since_the_last_record_are_named_when_the_session_ends() {
    let clock = crate::runtime::clock::FakeClock::new();
    let notes = GadgetNotes::new(Arc::clone(&clock) as Arc<dyn crate::runtime::clock::Clock>);
    let mut held = HeldLines::default();
    let mut burst = update_saying(1, None, &["one", "two", "three", "four"]);
    limit_lines(&notes, &mut held, clock.now(), &mut burst);

    let ended = held.end(SessionId(1));

    assert_eq!(
        ended.as_deref(),
        Some("2 more footer lines of a view were held back before it ended")
    );
    assert_eq!(held.end(SessionId(1)), None, "the session left the table");
}

#[test]
fn a_session_that_held_nothing_since_its_record_ends_without_one() {
    let clock = crate::runtime::clock::FakeClock::new();
    let notes = GadgetNotes::new(Arc::clone(&clock) as Arc<dyn crate::runtime::clock::Clock>);
    let mut held = HeldLines::default();
    let mut burst = update_saying(1, None, &["one", "two"]);
    limit_lines(&notes, &mut held, clock.now(), &mut burst);

    assert_eq!(held.end(SessionId(1)), None);
}

/// The gadget going off names each session's lines with the session, so
/// the console can write them in the session's thread.
#[test]
fn ending_every_session_names_each_one_that_held_lines() {
    let clock = crate::runtime::clock::FakeClock::new();
    let notes = GadgetNotes::new(Arc::clone(&clock) as Arc<dyn crate::runtime::clock::Clock>);
    let mut held = HeldLines::default();
    let mut talkative = update_saying(2, None, &["one", "two", "three"]);
    limit_lines(&notes, &mut held, clock.now(), &mut talkative);
    let mut quiet = update_saying(1, None, &["one", "two"]);
    limit_lines(&notes, &mut held, clock.now(), &mut quiet);

    let ended = held.end_all();

    assert_eq!(
        ended,
        [(
            SessionId(2),
            "1 more footer line of a view was held back before it ended".to_owned()
        )]
    );
    assert!(held.end_all().is_empty(), "the sessions left the table");
}

#[test]
fn a_held_back_failure_line_writes_no_record() {
    let clock = crate::runtime::clock::FakeClock::new();
    let notes = GadgetNotes::new(Arc::clone(&clock) as Arc<dyn crate::runtime::clock::Clock>);
    let mut held = HeldLines::default();
    let mut shown = update_saying(1, None, &["saved"]);
    limit_lines(&notes, &mut held, clock.now(), &mut shown);

    let mut failed = update_saying(1, Some("no disk"), &[]);
    let recorded = limit_lines(&notes, &mut held, clock.now(), &mut failed);

    assert_eq!(recorded, None, "the failed call wrote its own record");
}

// ----- the collection excerpt ------------------------------------------

use serde_json::Value;
use torchsnap_gadget_services::host_api::views::{
    CollectionExcerpt, HostView, RememberedItem, ViewTree,
};

/// An excerpt of the list keyed `letters`.
fn excerpt(start: u32, count: u32) -> CollectionExcerpt {
    excerpt_of("letters", start, count)
}

/// An excerpt of the list whose key path is `key_path`.
fn excerpt_of(key_path: &str, start: u32, count: u32) -> CollectionExcerpt {
    CollectionExcerpt {
        key_path: key_path.to_owned(),
        start,
        count,
        selected: None,
        visible: start..start + count.min(8),
    }
}

/// A list keyed `key` holding `delivered` rows from `offset` of `total`,
/// each keyed `l<index>`.
fn letters(key: &str, total: u32, offset: u32, delivered: u32) -> Value {
    let rows = (offset..offset + delivered)
        .map(|index| crate::test_trees::entry(&format!("l{index}")))
        .collect();
    crate::test_trees::list(key, total, offset, rows)
}

/// A view of the list keyed `letters` holding `delivered` rows from
/// `offset` of `total`, as an excerpt arrives.
fn excerpt_tree(total: u32, offset: u32, delivered: u32) -> Arc<ViewTree> {
    crate::test_trees::view_tree(&letters("letters", total, offset, delivered))
}

fn reply_with(tree: Arc<ViewTree>) -> SessionOutcome {
    SessionOutcome {
        reply: Ok(SessionReply {
            tree: TreeReply::Valid(tree),
            effects: Vec::new(),
            subscriptions: Vec::new(),
            ..SessionReply::default()
        }),
        wake_gadget: false,
        op: None,
    }
}

/// Take session 1's update and return what it tells the view.
fn take_host(sessions: &mut Sessions) -> (Vec<UiEvent>, HostView, SessionWork) {
    match sessions.take_work(SessionId(1)) {
        Some(work @ SessionWork::Update { .. }) => {
            let SessionWork::Update { events, host, .. } = &work else {
                unreachable!("matched above");
            };
            let events = events
                .iter()
                .filter_map(|queued| queued.event.clone().into_ui())
                .collect();
            let host = host.clone();
            (events, host, work)
        }
        other => panic!("expected an update, got {other:?}"),
    }
}

#[test]
fn an_excerpt_ask_is_work_of_its_own_and_rides_on_the_update() {
    let mut sessions = one_open();
    assert!(sessions.want_excerpt(SessionId(1), excerpt(5_000, 60)));
    let (events, host, _) = take_host(&mut sessions);
    assert!(events.is_empty(), "a call without events");
    assert_eq!(host.excerpts.first().cloned(), Some(excerpt(5_000, 60)));
}

#[test]
fn every_later_update_carries_the_current_excerpt() {
    let mut sessions = one_open();
    sessions.want_excerpt(SessionId(1), excerpt(5_000, 60));
    let (_, _, work) = take_host(&mut sessions);
    sessions.finish(
        SessionId(1),
        &work,
        Ok(Some(reply_with(excerpt_tree(10_000, 5_000, 60)))),
        false,
    );
    sessions.send(SessionId(1), tick("t"), None);
    let (events, host, _) = take_host(&mut sessions);
    assert_eq!(events, [tick("t")]);
    assert_eq!(
        host.excerpts.first().map(|excerpt| excerpt.start),
        Some(5_000)
    );
}

#[test]
fn an_ask_for_the_excerpt_last_sent_is_no_work_but_its_selection_rides_on() {
    let mut sessions = one_open();
    sessions.want_excerpt(SessionId(1), excerpt(5_000, 60));
    let (_, _, work) = take_host(&mut sessions);
    sessions.finish(
        SessionId(1),
        &work,
        Ok(Some(reply_with(excerpt_tree(10_000, 5_000, 60)))),
        false,
    );
    let mut selected = excerpt(5_000, 60);
    selected.selected = Some("l5010".into());
    assert!(!sessions.want_excerpt(SessionId(1), selected.clone()));
    assert!(sessions.take_work(SessionId(1)).is_none());

    sessions.send(SessionId(1), tick("t"), None);
    let (_, host, _) = take_host(&mut sessions);
    assert_eq!(host.excerpts.first().cloned(), Some(selected));
}

#[test]
fn a_query_in_the_batch_drops_the_excerpt_and_judges_nothing() {
    let mut sessions = one_open();
    sessions.send(SessionId(1), query("l"), None);
    assert!(sessions.want_excerpt(SessionId(1), excerpt(3_000, 60)));
    let (_, host, work) = take_host(&mut sessions);
    assert_eq!(
        host.excerpts.first().cloned(),
        None,
        "a new query starts at the top"
    );
    let finished = sessions.finish(
        SessionId(1),
        &work,
        Ok(Some(reply_with(excerpt_tree(10, 0, 10)))),
        false,
    );
    assert!(finished.warnings.is_empty(), "{:?}", finished.warnings);
    assert!(
        sessions.want_excerpt(SessionId(1), excerpt(3_000, 60)),
        "the ask came before the query's tree, so it counts later"
    );
}

#[test]
fn a_lines_text_is_cleaned_and_other_messages_pass_untouched() {
    let notes = GadgetNotes::new(crate::runtime::clock::FakeClock::new());
    let mut message = update_saying(1, None, &["two\u{202e}words"]);
    limit_lines(
        &notes,
        &mut HeldLines::default(),
        std::time::Instant::now(),
        &mut message,
    );
    assert_eq!(lines(&message).1, ["twowords"], "the bidi control goes");

    let mut ended = ViewMessage::Ended {
        session: SessionId(1),
        reason: EndReason::Failed,
    };
    limit_lines(
        &notes,
        &mut HeldLines::default(),
        std::time::Instant::now(),
        &mut ended,
    );
    assert!(matches!(ended, ViewMessage::Ended { .. }));
}

#[test]
fn an_excerpt_that_came_back_short_is_not_asked_again() {
    let mut sessions = one_open();
    sessions.want_excerpt(SessionId(1), excerpt(0, 210));
    let (_, _, work) = take_host(&mut sessions);
    sessions.finish(
        SessionId(1),
        &work,
        Ok(Some(reply_with(excerpt_tree(1_000, 0, 100)))),
        false,
    );
    assert!(!sessions.want_excerpt(SessionId(1), excerpt(0, 210)));
    assert!(
        sessions.want_excerpt(SessionId(1), excerpt(100, 210)),
        "the next ask starts after what came"
    );
}

#[test]
fn an_empty_excerpt_writes_one_cut_record_per_query() {
    let empty = |sessions: &mut Sessions, start: u32| {
        sessions.want_excerpt(SessionId(1), excerpt(start, 50));
        let (_, _, work) = take_host(sessions);
        sessions
            .finish(
                SessionId(1),
                &work,
                Ok(Some(reply_with(excerpt_tree(1_000, start, 0)))),
                false,
            )
            .warnings
    };
    let mut sessions = one_open();
    let first = empty(&mut sessions, 0);
    assert_eq!(first.len(), 1, "{first:?}");
    assert!(first[0].contains("came back empty"), "{}", first[0]);
    assert!(empty(&mut sessions, 50).is_empty(), "once per query");

    sessions.send(SessionId(1), query("x"), None);
    let (_, _, work) = take_host(&mut sessions);
    sessions.finish(SessionId(1), &work, Ok(Some(ok())), false);
    assert_eq!(empty(&mut sessions, 100).len(), 1, "a new query logs again");
}

#[test]
fn the_end_of_the_list_and_an_empty_list_are_not_short() {
    let mut sessions = one_open();
    sessions.want_excerpt(SessionId(1), excerpt(9_990, 50));
    let (_, _, work) = take_host(&mut sessions);
    let finished = sessions.finish(
        SessionId(1),
        &work,
        Ok(Some(reply_with(excerpt_tree(10_000, 9_990, 10)))),
        false,
    );
    assert!(finished.warnings.is_empty());
    sessions.send(SessionId(1), tick("t"), None);
    let (_, host, work) = take_host(&mut sessions);
    assert_eq!(
        host.excerpts.first().map(|excerpt| excerpt.start),
        Some(9_990)
    );
    let empty = sessions.finish(
        SessionId(1),
        &work,
        Ok(Some(reply_with(excerpt_tree(0, 0, 0)))),
        false,
    );
    assert!(empty.warnings.is_empty(), "nothing was expected");
}

#[test]
fn a_tree_at_another_offset_is_not_judged_against_the_ask() {
    let mut sessions = one_open();
    sessions.want_excerpt(SessionId(1), excerpt(5_000, 60));
    let (_, _, work) = take_host(&mut sessions);
    let finished = sessions.finish(
        SessionId(1),
        &work,
        Ok(Some(reply_with(excerpt_tree(10_000, 0, 0)))),
        false,
    );
    assert!(finished.warnings.is_empty());
    assert!(
        !sessions.want_excerpt(SessionId(1), excerpt(5_000, 60)),
        "sent"
    );
}

#[test]
fn a_failed_call_asks_nothing_more_and_the_same_ask_runs_again() {
    let mut sessions = one_open();
    sessions.want_excerpt(SessionId(1), excerpt(5_000, 60));
    let (_, _, work) = take_host(&mut sessions);
    let failed = SessionOutcome {
        reply: Err("the view failed".into()),
        wake_gadget: false,
        op: None,
    };
    sessions.finish(SessionId(1), &work, Ok(Some(failed)), false);
    assert!(
        sessions.take_work(SessionId(1)).is_none(),
        "a failing view is not called again and again"
    );
    assert!(sessions.want_excerpt(SessionId(1), excerpt(5_000, 60)));
}

#[test]
fn an_excerpt_ask_needs_an_open_session() {
    let mut sessions = Sessions::default();
    sessions
        .open(SessionId(1), request(), quiet())
        .expect("opens");
    assert!(
        !sessions.want_excerpt(SessionId(1), excerpt(0, 50)),
        "opening"
    );
    let work = sessions.take_work(SessionId(1)).expect("the open");
    assert!(
        !sessions.want_excerpt(SessionId(1), excerpt(0, 50)),
        "running"
    );
    sessions.finish(SessionId(1), &work, Ok(Some(ok())), false);
    sessions.close(SessionId(1));
    assert!(
        !sessions.want_excerpt(SessionId(1), excerpt(0, 50)),
        "closing"
    );
    assert!(
        !sessions.want_excerpt(SessionId(7), excerpt(0, 50)),
        "unknown"
    );
}

#[test]
fn the_remembered_key_rides_on_the_open() {
    let mut sessions = Sessions::default();
    let mut open = request();
    let remembered = RememberedItem {
        key_path: "letters".into(),
        key: "l7000".into(),
    };
    open.remembered = Some(remembered.clone());
    sessions.open(SessionId(1), open, quiet()).expect("opens");
    let Some(SessionWork::Open(request)) = sessions.take_work(SessionId(1)) else {
        panic!("the open");
    };
    assert_eq!(request.remembered, Some(remembered));
}

/// A view of two lists side by side, `left` and `right`, each holding
/// `delivered` rows from `offset` of 1 000.
fn two_lists(left: (u32, u32), right: (u32, u32)) -> Arc<ViewTree> {
    crate::test_trees::view_tree(&serde_json::json!({ "div": { "children": [
        letters("left", 1_000, left.0, left.1),
        letters("right", 1_000, right.0, right.1)
    ] } }))
}

#[test]
fn the_excerpts_of_two_lists_ride_together_in_key_path_order() {
    let mut sessions = one_open();
    assert!(sessions.want_excerpt(SessionId(1), excerpt_of("right", 100, 50)));
    assert!(sessions.want_excerpt(SessionId(1), excerpt_of("left", 0, 50)));
    let (_, host, _) = take_host(&mut sessions);
    assert_eq!(
        host.excerpts,
        [excerpt_of("left", 0, 50), excerpt_of("right", 100, 50)]
    );
}

#[test]
fn each_excerpt_is_judged_against_its_own_list() {
    let mut sessions = one_open();
    sessions.want_excerpt(SessionId(1), excerpt_of("left", 0, 50));
    sessions.want_excerpt(SessionId(1), excerpt_of("right", 0, 50));
    let (_, _, work) = take_host(&mut sessions);
    sessions.finish(
        SessionId(1),
        &work,
        Ok(Some(reply_with(two_lists((0, 50), (0, 20))))),
        false,
    );
    assert!(
        !sessions.want_excerpt(SessionId(1), excerpt_of("left", 0, 50)),
        "the left excerpt came back whole and was sent"
    );
    assert!(
        !sessions.want_excerpt(SessionId(1), excerpt_of("right", 0, 50)),
        "the right excerpt came back short, so asking again brings the same"
    );
    assert!(sessions.want_excerpt(SessionId(1), excerpt_of("right", 20, 50)));
}

#[test]
fn the_excerpt_of_a_list_the_newest_tree_lacks_is_forgotten() {
    let mut sessions = one_open();
    sessions.want_excerpt(SessionId(1), excerpt_of("left", 0, 50));
    sessions.want_excerpt(SessionId(1), excerpt_of("right", 0, 50));
    let (_, _, work) = take_host(&mut sessions);
    sessions.finish(
        SessionId(1),
        &work,
        Ok(Some(reply_with(crate::test_trees::view_tree(&letters(
            "left", 1_000, 0, 50,
        ))))),
        false,
    );
    sessions.send(SessionId(1), tick("t"), None);
    let (_, host, _) = take_host(&mut sessions);
    assert_eq!(host.excerpts, [excerpt_of("left", 0, 50)]);
}

// ----- the image store -------------------------------------------------

/// A view showing one image per key.
fn picture_tree(keys: &[&str]) -> Arc<ViewTree> {
    let images: Vec<Value> = keys
        .iter()
        .map(
            |key| serde_json::json!({ "image": { "source": { "key": key }, "alt": "decorative" } }),
        )
        .collect();
    crate::test_trees::view_tree(&serde_json::json!({ "div": { "children": images } }))
}

/// A reply with a tree naming `keys` (or no tree), bringing `images`.
fn pictures(tree_keys: Option<&[&str]>, images: Vec<(&str, Arc<[u8]>)>) -> SessionOutcome {
    SessionOutcome {
        reply: Ok(SessionReply {
            tree: match tree_keys {
                Some(keys) => TreeReply::Valid(picture_tree(keys)),
                None => TreeReply::Same,
            },
            images: images
                .into_iter()
                .map(|(key, bytes)| (ImageSource::Key(key.into()), Picture::Held(bytes)))
                .collect(),
            ..SessionReply::default()
        }),
        wake_gadget: false,
        op: None,
    }
}

fn held_of(picture: &Picture) -> &Arc<[u8]> {
    picture.held().expect("the session holds the bytes")
}

fn mib(count: usize) -> Arc<[u8]> {
    Arc::from(vec![1u8; count * 1024 * 1024])
}

/// Run one update of session 1 with `outcome`; its message's images.
fn images_after(
    sessions: &mut Sessions,
    outcome: SessionOutcome,
) -> torchsnap_gadget_services::host_api::views::ViewImages {
    sessions.send(SessionId(1), tick("t"), None);
    let work = sessions.take_work(SessionId(1)).expect("an update");
    match sessions
        .finish(SessionId(1), &work, Ok(Some(outcome)), false)
        .message
    {
        Some((_, ViewMessage::Update { images, .. })) => images,
        other => panic!("an update, got {other:?}"),
    }
}

fn keys_of(images: &torchsnap_gadget_services::host_api::views::ViewImages) -> Vec<String> {
    let mut keys: Vec<String> = images
        .keys()
        .map(|key| match key {
            ImageSource::Key(key) | ImageSource::Asset(key) | ImageSource::Blob(key) => key.clone(),
        })
        .collect();
    keys.sort();
    keys
}

#[test]
fn the_bytes_a_tree_names_are_kept_and_published_with_every_update() {
    let mut sessions = one_open();
    let shown = images_after(
        &mut sessions,
        pictures(Some(&["a", "b"]), vec![("a", mib(1)), ("b", mib(1))]),
    );
    assert_eq!(keys_of(&shown), ["a", "b"]);
    let later = images_after(&mut sessions, pictures(None, Vec::new()));
    assert_eq!(keys_of(&later), ["a", "b"], "held across calls");
}

#[test]
fn every_update_hands_on_the_same_bytes_of_a_picture_it_keeps() {
    // The launcher knows a decoded picture by its bytes' allocation, so
    // an unchanged picture must not arrive as new bytes.
    let mut sessions = one_open();
    let first = images_after(&mut sessions, pictures(Some(&["a"]), vec![("a", mib(1))]));
    let later = images_after(&mut sessions, pictures(None, Vec::new()));
    let key = ImageSource::Key("a".into());
    assert!(Arc::ptr_eq(held_of(&first[&key]), held_of(&later[&key])));
}

#[test]
fn stored_pictures_take_no_room_of_the_live_budget() {
    let mut sessions = one_open();
    let keys = ["a", "b", "c", "d"];
    let tree = crate::test_trees::view_tree(&serde_json::json!({ "div": { "children":
        keys.map(|key| serde_json::json!(
            { "image": { "source": { "blob": key }, "alt": "decorative" } }
        ))
    } }));
    // 100 MiB together, three times the budget.
    let stored = keys.map(|key| {
        let blob: Arc<dyn torchsnap_base::blob::Blob> =
            Arc::new(crate::view_images::SizedBlob(25 * 1024 * 1024));
        (ImageSource::Blob(key.into()), Picture::Stored(blob))
    });
    let mut outcome = pictures(None, Vec::new());
    let reply = outcome.reply.as_mut().expect("the call answered");
    reply.tree = TreeReply::Valid(tree);
    reply.images = stored.to_vec();

    let shown = images_after(&mut sessions, outcome);

    assert_eq!(keys_of(&shown), keys);
}

#[test]
fn bytes_of_a_key_no_tree_names_are_dropped() {
    let mut sessions = one_open();
    let shown = images_after(&mut sessions, pictures(Some(&["a"]), vec![("x", mib(1))]));
    assert!(shown.is_empty());
}

#[test]
fn bytes_that_arrive_without_a_new_tree_are_kept_for_the_tree_shown() {
    let mut sessions = one_open();
    images_after(&mut sessions, pictures(Some(&["a"]), Vec::new()));
    let later = images_after(&mut sessions, pictures(None, vec![("a", mib(1))]));
    assert_eq!(keys_of(&later), ["a"]);
}

#[test]
fn the_store_stays_within_the_live_budget_until_a_paint_frees_it() {
    let mut sessions = one_open();
    let four = mib(4);
    let mut last = None;
    for n in 0..20 {
        let key = format!("k{n}");
        last = Some(images_after(
            &mut sessions,
            pictures(Some(&[key.as_str()]), vec![(key.as_str(), four.clone())]),
        ));
    }
    let held = last.expect("twenty updates");
    let bytes: usize = held.values().map(|picture| held_of(picture).len()).sum();
    assert!(bytes as u64 <= MAX_LIVE_IMAGE_BYTES, "{bytes} bytes held");
    assert_eq!(held.len(), 8, "eight keys of 4 MiB fill 32 MiB");
    assert!(
        !held.contains_key(&ImageSource::Key("k19".into())),
        "refused"
    );

    // The launcher painted the newest tree: the older keys go, and the
    // refused key becomes missing for the view to send again.
    sessions.report_painted(SessionId(1), 20);
    let (_, host, _) = take_host(&mut sessions);
    assert_eq!(host.images_missing, ["k19"]);
}

#[test]
fn a_paint_drops_bytes_only_older_trees_named() {
    let mut sessions = one_open();
    images_after(&mut sessions, pictures(Some(&["a"]), vec![("a", mib(1))]));
    images_after(&mut sessions, pictures(Some(&["b"]), vec![("b", mib(1))]));
    assert!(!sessions.report_painted(SessionId(1), 1));
    let shown = images_after(&mut sessions, pictures(None, Vec::new()));
    assert_eq!(keys_of(&shown), ["a", "b"], "version 1 is still held");
    sessions.report_painted(SessionId(1), 2);
    let shown = images_after(&mut sessions, pictures(None, Vec::new()));
    assert_eq!(keys_of(&shown), ["b"]);
}

#[test]
fn a_missing_key_waits_for_the_paint_and_is_listed_once() {
    let mut sessions = one_open();
    images_after(
        &mut sessions,
        pictures(Some(&["big"]), vec![("big", mib(4))]),
    );
    // The next tree names eight 4 MiB keys of its own. The old key
    // still counts until the launcher paints the new tree, so the last
    // new key does not fit.
    let keys: Vec<String> = (0..8).map(|n| format!("k{n}")).collect();
    let names: Vec<&str> = keys.iter().map(String::as_str).collect();
    let images = keys.iter().map(|key| (key.as_str(), mib(4))).collect();
    images_after(&mut sessions, pictures(Some(&names), images));
    assert!(
        sessions.take_work(SessionId(1)).is_none(),
        "nothing is listed before the launcher painted the newest tree"
    );
    assert!(
        sessions.report_painted(SessionId(1), 2),
        "the paint makes work"
    );
    let (_, host, work) = take_host(&mut sessions);
    assert_eq!(host.images_missing, ["k7"]);
    sessions.finish(
        SessionId(1),
        &work,
        Ok(Some(pictures(None, Vec::new()))),
        false,
    );
    assert!(sessions.take_work(SessionId(1)).is_none(), "listed once");
}

#[test]
fn a_missing_key_that_cannot_fit_now_makes_no_work() {
    let mut sessions = one_open();
    let keys: Vec<String> = (0..9).map(|n| format!("k{n}")).collect();
    let names: Vec<&str> = keys.iter().map(String::as_str).collect();
    let images = keys.iter().map(|key| (key.as_str(), mib(4))).collect();
    images_after(&mut sessions, pictures(Some(&names), images));
    assert!(
        !sessions.report_painted(SessionId(1), 1),
        "eight keys of the shown tree still fill the budget"
    );
}

#[test]
fn a_bytes_key_and_an_asset_of_the_same_name_are_two_images() {
    let mut sessions = one_open();
    let both = crate::test_trees::view_tree(&serde_json::json!({ "div": { "children": [
        { "image": { "source": { "key": "asset:a.png" }, "alt": "decorative" } },
        { "image": { "source": { "asset": "a.png" }, "alt": "decorative" } }
    ] } }));
    let outcome = SessionOutcome {
        reply: Ok(SessionReply {
            tree: TreeReply::Valid(both),
            images: vec![
                (
                    ImageSource::Key("asset:a.png".into()),
                    Picture::Held(Arc::from(&b"bytes"[..])),
                ),
                (
                    ImageSource::Asset("a.png".into()),
                    Picture::Held(Arc::from(&b"file"[..])),
                ),
            ],
            ..SessionReply::default()
        }),
        wake_gadget: false,
        op: None,
    };
    let shown = images_after(&mut sessions, outcome);
    assert_eq!(
        &**held_of(&shown[&ImageSource::Key("asset:a.png".into())]),
        b"bytes"
    );
    assert_eq!(
        &**held_of(&shown[&ImageSource::Asset("a.png".into())]),
        b"file"
    );
}

#[test]
fn a_picture_a_newer_tree_names_again_survives_the_paint_of_that_tree() {
    let mut sessions = one_open();
    images_after(&mut sessions, pictures(Some(&["a"]), vec![("a", mib(1))]));
    // Version 2 names the held key and sends no bytes for it.
    images_after(&mut sessions, pictures(Some(&["a"]), Vec::new()));

    sessions.report_painted(SessionId(1), 2);

    let shown = images_after(&mut sessions, pictures(None, Vec::new()));
    assert_eq!(keys_of(&shown), ["a"]);
}

#[test]
fn equal_bytes_sent_again_for_a_held_key_keep_the_held_allocation() {
    let mut sessions = one_open();
    let first = images_after(&mut sessions, pictures(Some(&["a"]), vec![("a", mib(1))]));
    let again = images_after(&mut sessions, pictures(None, vec![("a", mib(1))]));

    let key = ImageSource::Key("a".into());
    assert!(Arc::ptr_eq(held_of(&first[&key]), held_of(&again[&key])));
}

#[test]
fn other_bytes_sent_for_a_held_key_replace_the_held_ones() {
    let mut sessions = one_open();
    let first = images_after(&mut sessions, pictures(Some(&["a"]), vec![("a", mib(1))]));
    let other: Arc<[u8]> = Arc::from(vec![2u8; 1024 * 1024]);

    let later = images_after(&mut sessions, pictures(None, vec![("a", other.clone())]));

    let key = ImageSource::Key("a".into());
    assert!(Arc::ptr_eq(held_of(&later[&key]), &other));
    assert_eq!(
        &**held_of(&first[&key]),
        &*mib(1),
        "the earlier snapshot is untouched"
    );
}

#[test]
fn a_replacement_keeps_the_key_through_the_paint_of_the_tree_that_named_it() {
    let mut sessions = one_open();
    images_after(&mut sessions, pictures(Some(&["a"]), vec![("a", mib(1))]));
    let other: Arc<[u8]> = Arc::from(vec![2u8; 1024 * 1024]);
    images_after(&mut sessions, pictures(None, vec![("a", other.clone())]));

    sessions.report_painted(SessionId(1), 1);

    let shown = images_after(&mut sessions, pictures(None, Vec::new()));
    assert!(Arc::ptr_eq(
        held_of(&shown[&ImageSource::Key("a".into())]),
        &other
    ));
}

#[test]
fn a_replacement_counts_for_its_own_size_not_on_top_of_the_old_bytes() {
    let mut sessions = one_open();
    // 28 MiB held, and 4 MiB more under the key `b`: the budget is full.
    images_after(
        &mut sessions,
        pictures(Some(&["a", "b"]), vec![("a", mib(28)), ("b", mib(4))]),
    );
    let other: Arc<[u8]> = Arc::from(vec![2u8; 28 * 1024 * 1024]);

    let later = images_after(&mut sessions, pictures(None, vec![("a", other.clone())]));

    assert!(Arc::ptr_eq(
        held_of(&later[&ImageSource::Key("a".into())]),
        &other
    ));
}

#[test]
fn a_replacement_that_does_not_fit_drops_the_old_picture_and_is_missing() {
    let mut sessions = one_open();
    images_after(
        &mut sessions,
        pictures(Some(&["a", "b"]), vec![("a", mib(4)), ("b", mib(28))]),
    );
    let other: Arc<[u8]> = Arc::from(vec![2u8; 4 * 1024 * 1024 + 1]);

    let later = images_after(&mut sessions, pictures(None, vec![("a", other)]));

    assert_eq!(keys_of(&later), ["b"], "no stale picture is shown");
    assert!(
        sessions.slots[&SessionId(1)]
            .images
            .missing
            .contains_key("a"),
        "the view is asked for it again once there is room"
    );
}

// ----- phases the table answers nothing in ----------------------------

/// Whether session 1 is in the phase `test` names.
fn phase_is(sessions: &Sessions, test: fn(&Phase) -> bool) -> bool {
    test(&sessions.slots[&SessionId(1)].phase)
}

#[test]
fn a_paint_of_an_unknown_session_makes_no_work() {
    let mut sessions = Sessions::default();

    assert!(!sessions.report_painted(SessionId(1), 1));
}

#[test]
fn a_second_close_leaves_a_closing_session_closing_and_tells_nothing() {
    let mut sessions = one_open();
    sessions.close(SessionId(1));
    assert_eq!(sessions.take_marks(), [Mark::Closed(SessionId(1))]);

    sessions.close(SessionId(1));

    assert!(phase_is(&sessions, |phase| matches!(phase, Phase::Closing)));
    assert!(sessions.take_marks().is_empty());
}

#[test]
fn a_close_while_the_close_call_runs_changes_nothing() {
    let mut sessions = one_open();
    sessions.close(SessionId(1));
    sessions.take_marks();
    assert!(matches!(
        sessions.take_work(SessionId(1)),
        Some(SessionWork::Close)
    ));

    sessions.close(SessionId(1));

    assert!(phase_is(&sessions, |phase| matches!(
        phase,
        Phase::CloseRunning
    )));
    assert!(sessions.take_marks().is_empty());
}

#[test]
fn a_second_close_while_the_open_runs_keeps_the_session_closed_while_running() {
    let mut sessions = Sessions::default();
    sessions
        .open(SessionId(1), request(), quiet())
        .expect("opens");
    sessions.take_work(SessionId(1)).expect("the open");
    sessions.close(SessionId(1));
    sessions.take_marks();

    sessions.close(SessionId(1));

    assert!(phase_is(&sessions, |phase| matches!(
        phase,
        Phase::ClosedWhileRunning
    )));
    assert!(sessions.take_marks().is_empty());
}

#[test]
fn a_close_of_an_orphaned_session_changes_nothing() {
    let mut sessions = Sessions::default();
    sessions
        .open(SessionId(1), request(), quiet())
        .expect("opens");
    sessions.take_work(SessionId(1)).expect("the open");
    sessions.close_all(EndReason::Disabled);
    assert!(phase_is(&sessions, |phase| matches!(
        phase,
        Phase::Orphaned
    )));

    sessions.close(SessionId(1));

    assert!(phase_is(&sessions, |phase| matches!(
        phase,
        Phase::Orphaned
    )));
    assert!(sessions.take_marks().is_empty());
}

#[test]
fn a_notify_to_one_session_reaches_it_while_it_takes_calls_and_not_after() {
    let mut sessions = Sessions::default();
    sessions
        .open(SessionId(1), request(), quiet())
        .expect("opens");
    let queued = Notified {
        queued: 1,
        ..Notified::default()
    };
    assert_eq!(
        sessions.notify(Some(SessionId(1)), "opening", false),
        queued,
        "an open that waits for its turn"
    );
    let work = sessions.take_work(SessionId(1)).expect("the open");
    assert_eq!(
        sessions.notify(Some(SessionId(1)), "running", false),
        queued,
        "an open that runs"
    );
    sessions.finish(SessionId(1), &work, Ok(Some(ok())), false);
    assert_eq!(
        sessions.notify(Some(SessionId(1)), "open", false),
        queued,
        "an open session"
    );
    assert_eq!(
        sessions.notify(Some(SessionId(2)), "other", false),
        Notified::default(),
        "another session"
    );

    sessions.close(SessionId(1));

    assert_eq!(
        sessions.notify(Some(SessionId(1)), "closing", false),
        Notified::default()
    );
}

#[test]
fn a_call_that_ends_after_its_slot_left_the_table_reports_nothing_for_a_host_panic() {
    let mut sessions = Sessions::default();
    sessions
        .open(SessionId(1), request(), quiet())
        .expect("opens");
    let work = sessions.take_work(SessionId(1)).expect("the open");
    sessions.slots.remove(&SessionId(1));

    let finished = sessions.finish(SessionId(1), &work, Err(()), false);

    assert!(finished.message.is_none());
    assert!(!finished.wake);
    assert!(finished.wake_sessions.is_empty());
    assert!(finished.warnings.is_empty());
}

#[test]
fn a_call_that_ends_after_its_slot_left_the_table_still_passes_on_its_wakes() {
    let mut sessions = Sessions::default();
    sessions
        .open(SessionId(1), request(), quiet())
        .expect("opens");
    let work = sessions.take_work(SessionId(1)).expect("the open");
    sessions.slots.remove(&SessionId(1));
    let woken: Vec<SessionId> = (2..2 + MAX_WOKEN as u64 + 3).map(SessionId).collect();
    let outcome = SessionOutcome {
        reply: Ok(SessionReply {
            wake: woken.clone(),
            ..SessionReply::default()
        }),
        wake_gadget: true,
        op: None,
    };

    let finished = sessions.finish(SessionId(1), &work, Ok(Some(outcome)), false);

    assert!(finished.message.is_none());
    assert!(finished.wake);
    assert_eq!(finished.wake_sessions, woken[..MAX_WOKEN]);
}

#[test]
fn only_an_open_session_takes_a_woken_mark_or_a_floor_timer() {
    let mut sessions = Sessions::default();
    assert!(!sessions.mark_woken(SessionId(1)), "unknown");
    assert!(!sessions.arm_wake_timer(SessionId(1)), "unknown");
    sessions
        .open(SessionId(1), request(), quiet())
        .expect("opens");
    assert!(!sessions.mark_woken(SessionId(1)), "opening");
    assert!(!sessions.arm_wake_timer(SessionId(1)), "opening");
    let work = sessions.take_work(SessionId(1)).expect("the open");
    sessions.finish(SessionId(1), &work, Ok(Some(ok())), false);

    assert!(sessions.arm_wake_timer(SessionId(1)), "open");
    assert!(
        !sessions.arm_wake_timer(SessionId(1)),
        "one timer runs already"
    );
    assert!(sessions.mark_woken(SessionId(1)), "open");

    sessions.close(SessionId(1));

    assert!(!sessions.mark_woken(SessionId(1)), "closing");
    assert!(!sessions.arm_wake_timer(SessionId(1)), "closing");
}

fn settings_request() -> OpenView {
    OpenView {
        surface: Surface::Settings,
        ..request()
    }
}

#[test]
fn a_settings_session_opens_beside_a_live_launcher_session() {
    let mut sessions = Sessions::default();
    sessions
        .open(SessionId(1), request(), quiet())
        .expect("the launcher's view");
    sessions
        .open(SessionId(2), settings_request(), quiet())
        .expect("a settings page's view item");
    assert_eq!(
        sessions.open(SessionId(3), request(), quiet()),
        Err(OpenRefused::AlreadyOpen),
        "a second launcher session is still refused"
    );
}

#[test]
fn a_launcher_session_opens_beside_live_settings_sessions() {
    let mut sessions = Sessions::default();
    sessions
        .open(SessionId(1), settings_request(), quiet())
        .expect("a settings page's view item");
    sessions
        .open(SessionId(2), request(), quiet())
        .expect("the launcher's view");
}

#[test]
fn a_page_shows_several_view_items_at_once() {
    let mut sessions = Sessions::default();
    for id in 1..=3 {
        sessions
            .open(SessionId(id), settings_request(), quiet())
            .expect("one session per view item");
    }
}

#[test]
fn settings_sessions_count_against_the_cap_of_sessions() {
    let mut sessions = Sessions::default();
    for id in 0..MAX_SESSIONS as u64 {
        sessions
            .open(SessionId(id), settings_request(), quiet())
            .expect("under the cap");
    }
    assert_eq!(
        sessions.open(SessionId(99), settings_request(), quiet()),
        Err(OpenRefused::TooMany {
            limit: MAX_SESSIONS
        })
    );
    assert_eq!(
        sessions.open(SessionId(100), request(), quiet()),
        Err(OpenRefused::TooMany {
            limit: MAX_SESSIONS
        }),
        "the cap holds for the launcher's view too"
    );
}
