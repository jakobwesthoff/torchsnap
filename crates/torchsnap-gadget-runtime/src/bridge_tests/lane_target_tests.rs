// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The lane's target and the links into the lane.

use super::super::*;
use super::support::*;
use crate::dropped_effects::NO_MEANING;
use crate::runtime::lane::{Event, LaneTarget, Queued, ViewDrops};
use torchsnap_base::console::testing::collecting_console;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::caps::ClipboardWatchCap;
use torchsnap_gadget_services::clipboard_watch::ClipboardWatchService;
use torchsnap_gadget_services::host_api::clipboard::{ClipContent, ClipboardChange, ContentOrigin};
use torchsnap_gadget_services::host_api::host::SystemServices;
use torchsnap_gadget_services::host_api::host::testing::RecordingHost;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_gadget_ui::Effect;

// =========================================================
// The lane's target over a real instance
// =========================================================

/// An update whose effects are `effects`.
fn update_of(effects: Vec<crate::bindings::torchsnap::gadget::ui_types::Effect>) -> GuestUpdate {
    GuestUpdate {
        update: crate::bindings::exports::torchsnap::gadget::gadget_events::GadgetUpdate {
            effects,
            subscriptions: Vec::new(),
            wake: Vec::new(),
            wake_gadget: false,
        },
        op: None,
    }
}

fn fresh_stamp() -> UserStamp {
    UserStamp {
        value: 1,
        user_event_at: std::time::Instant::now(),
    }
}

#[test]
fn an_update_the_gadget_answers_with_an_error_settles_its_copies() {
    let (bridge, collector) = collecting_bridge("minimal-gadget");
    let host = Arc::new(RecordingHost::default());
    let service = ClipboardWatchService::new(Arc::clone(&host) as Arc<dyn SystemServices>);
    let cap = Arc::new(ClipboardWatchCap::new(service, gid("minimal-gadget")));
    let (tell, told) = std::sync::mpsc::channel();
    let _subscription = cap.subscribe(
        torchsnap_gadget_services::host_api::gadget_contract::HostLinks::unheard(
            &gid("minimal-gadget"),
            torchsnap_base::console::testing::quiet_console(),
        )
        .notes,
        Arc::new(move |number| tell.send(number).expect("the test listens")),
    );
    assert!(host.wait_until_watching(true, std::time::Duration::from_secs(10)));
    host.copy(ClipboardChange {
        contents: vec![ClipContent::Text("x".to_owned())],
        origin: ContentOrigin::default(),
    });
    let number = told.try_recv().expect("the subscriber is told");
    let rig = target_rig_over(Arc::new(bridge), collector, true, Some(Arc::clone(&cap)));
    let queued = |event| Queued { event, stamp: None };

    // The fixture declares no shortcut, so it answers this one with an error.
    let called = rig.target.update(&[
        queued(Event::ClipboardChanged(number)),
        queued(Event::Shortcut("x".to_owned())),
    ]);

    assert!(called.result.is_err(), "the gadget answers with an error");
    assert!(cap.take().is_none(), "the copy is settled");
}

#[test]
fn a_view_call_the_gadget_answers_with_an_error_is_the_sessions_error() {
    let rig = target_rig("minimal-gadget", true);
    let request = torchsnap_gadget_services::host_api::views::OpenView {
        surface: Default::default(),
        view: "list".into(),
        argument: None,
        query: String::new(),
        stamp: None,
        rebuild: false,
        remembered: None,
    };

    let outcome = rig.target.open_session(
        torchsnap_gadget_services::host_api::views::SessionId(7),
        &request,
    );

    assert_eq!(
        outcome.reply.err().as_deref(),
        Some("the fixture has no views")
    );
    assert!(!outcome.wake_gadget, "an error wakes nobody");
}

#[test]
fn a_stats_call_that_traps_answers_with_the_trap_and_the_slot_hears_which_call_it_was() {
    let rig = target_rig("trapping-calls-gadget", true);
    let instance = rig.bridge.current_instance().expect("enabled");
    instance
        .update(&[act("trap")])
        .expect_err("the call traps and poisons the store");

    let answer = rig.target.stats("anything");

    let Err(text) = answer else {
        panic!("the poisoned store cannot answer");
    };
    assert_eq!(text, "wasm trap: cannot enter component instance");
    assert_eq!(
        rig.failures(),
        ["call the gadget's stats(): wasm trap: cannot enter component instance"]
    );
}

#[test]
fn the_effects_of_a_background_call_with_no_meaning_there_are_counted_and_the_rest_honoured() {
    use crate::bindings::torchsnap::gadget::ui_types::Effect as Wit;
    let rig = target_rig("minimal-gadget", true);
    let update = update_of(vec![
        Wit::CloseView,
        Wit::Select(crate::bindings::torchsnap::gadget::ui_types::SelectTarget {
            stop_key_path: None,
            key: "row".into(),
        }),
        Wit::CloseView,
        Wit::RerunQuery,
    ]);

    rig.target.settle(&[setting_event()], None, &Ok(update));

    let warned: Vec<String> = rig
        .records("gadget.effect")
        .into_iter()
        .map(|(_, message)| message)
        .collect();
    assert_eq!(
        warned,
        [
            format!(
                "Dropped the {} effect of a background call, 2 in all: they have no meaning there",
                Effect::CloseView.name()
            ),
            format!(
                "Dropped the {} effect of a background call, 1 in all: they have no meaning there",
                Effect::Select("row".into()).name()
            ),
        ]
    );
    let record = rig
        .collector
        .records()
        .into_iter()
        .find(|record| record.target == "gadget.effect")
        .expect("a record");
    let field = |wanted: &str| {
        record
            .fields
            .iter()
            .find(|(key, _)| key == wanted)
            .map(|(_, value)| value.to_string())
            .unwrap_or_else(|| panic!("the record has the field {wanted}"))
    };
    assert_eq!(field("effect"), Effect::CloseView.name());
    assert_eq!(field("count"), "2");
    assert_eq!(rig.honoured(), vec![(None, vec![Effect::RerunQuery])]);
}

/// One of each effect a gadget can answer with.
fn one_of_each() -> GuestUpdate {
    use crate::bindings::torchsnap::gadget::ui_types::{Effect as Wit, SelectTarget, ViewRequest};
    update_of(vec![
        Wit::Dismiss,
        Wit::CloseView,
        Wit::OpenView(ViewRequest {
            view: "list".into(),
            argument: None,
            query: None,
        }),
        Wit::OpenSettings,
        Wit::Fail("No disk".into()),
        Wit::SetQuery("q".into()),
        Wit::Select(SelectTarget {
            stop_key_path: None,
            key: "row".into(),
        }),
        Wit::RerunQuery,
        Wit::ReportProblem("lost".into()),
        Wit::ClearProblem,
    ])
}

fn gadget_wide() -> Vec<Effect> {
    vec![
        Effect::RerunQuery,
        Effect::ReportProblem("lost".into()),
        Effect::ClearProblem,
    ]
}

#[test]
fn a_background_call_without_a_stamp_may_ask_only_for_its_gadget() {
    let rig = target_rig("minimal-gadget", true);

    rig.target
        .settle(&[setting_event()], None, &Ok(one_of_each()));

    assert_eq!(rig.honoured(), vec![(None, gadget_wide())]);
}

#[test]
fn a_background_call_under_a_live_stamp_may_also_dismiss_and_fail() {
    let rig = target_rig("minimal-gadget", true);
    // Too old to open or copy something, young enough to dismiss and fail.
    let stamp = UserStamp {
        value: 1,
        user_event_at: std::time::Instant::now()
            .checked_sub(std::time::Duration::from_secs(5 * 60))
            .expect("the clock has run for longer than five minutes"),
    };
    let events = [Queued {
        event: Event::Completed(3),
        stamp: Some(stamp),
    }];

    rig.target.settle(&events, None, &Ok(one_of_each()));

    let mut allowed = vec![Effect::Dismiss, Effect::Fail("No disk".into())];
    allowed.extend(gadget_wide());
    assert_eq!(rig.honoured(), vec![(Some(stamp), allowed)]);
    let dropped = |name: &str| {
        (
            Level::Warn,
            format!(
                "Dropped the {name} effect of a background call, 1 in all: they have no \
                 meaning there"
            ),
        )
    };
    assert_eq!(
        rig.records("gadget.effect"),
        [
            dropped("close-view"),
            dropped("open-view"),
            dropped("open-settings"),
            dropped("set-query"),
            dropped("select"),
        ]
    );
}

/// The stamp of an interaction just past [`UserStamp::TTL`].
fn expired_stamp() -> UserStamp {
    let lifetime = UserStamp::TTL + std::time::Duration::from_secs(1);
    UserStamp {
        value: 1,
        user_event_at: std::time::Instant::now()
            .checked_sub(lifetime)
            .expect("the clock has run for longer than a stamp lives"),
    }
}

#[test]
fn a_background_call_under_an_expired_stamp_may_neither_dismiss_nor_fail() {
    use crate::bindings::torchsnap::gadget::ui_types::Effect as Wit;
    let rig = target_rig("minimal-gadget", true);
    let events = [Queued {
        event: Event::Completed(3),
        stamp: Some(expired_stamp()),
    }];

    rig.target.settle(
        &events,
        None,
        &Ok(update_of(vec![
            Wit::Dismiss,
            Wit::Fail("No disk".into()),
            Wit::RerunQuery,
        ])),
    );

    assert_eq!(rig.honoured(), vec![(None, vec![Effect::RerunQuery])]);
    let warn = |text: &str| (Level::Warn, text.to_owned());
    assert_eq!(
        rig.records("gadget.effect"),
        [
            warn(
                "Dropped the dismiss effect of a background call, 1 in all: they have no \
                 meaning there"
            ),
            warn(
                "Dropped the fail effect of a background call, 1 in all: they have no \
                 meaning there. It said: No disk"
            ),
        ]
    );
}

#[test]
fn a_late_answer_under_an_expired_stamp_may_neither_dismiss_nor_fail() {
    use crate::bindings::torchsnap::gadget::ui_types::Effect as Wit;
    let rig = target_rig("minimal-gadget", true);
    let events = [Queued {
        event: Event::Action("go".into()),
        stamp: Some(expired_stamp()),
    }];

    // More than one of a kind is named once.
    rig.target.settle_late(
        &events,
        None,
        Ok(update_of(vec![
            Wit::Dismiss,
            Wit::Fail("No disk".into()),
            Wit::Dismiss,
            Wit::RerunQuery,
        ])),
        std::time::Duration::from_secs(5),
    );

    assert_eq!(rig.honoured(), vec![(None, vec![Effect::RerunQuery])]);
    assert_eq!(
        rig.records("gadget.lane"),
        [(
            Level::Warn,
            "Finished an action after 5.0 s, when its caller had stopped waiting; \
             applied: rerun-query; dropped: dismiss, fail; the dropped message said: No disk"
                .to_owned()
        )]
    );
}

#[test]
fn effects_to_honour_after_the_gadget_was_torn_down_leave_a_debug_record() {
    use crate::bindings::torchsnap::gadget::ui_types::Effect as Wit;
    let rig = target_rig("minimal-gadget", false);

    rig.target.settle(
        &[setting_event()],
        None,
        &Ok(update_of(vec![Wit::RerunQuery])),
    );

    assert_eq!(
        rig.records("gadget.lane"),
        [(
            Level::Debug,
            "the gadget was torn down before its effects were applied".to_owned()
        )]
    );
}

#[test]
fn a_late_answer_names_the_call_it_belongs_to() {
    let rig = target_rig("minimal-gadget", true);
    let took = std::time::Duration::from_millis(3_200);
    let call = |event| Queued { event, stamp: None };
    let cases = [
        (Event::Action("go".into()), "an action"),
        (Event::Shortcut("open".into()), "a shortcut"),
        (Event::SettingsAction("item".into()), "a settings action"),
        (
            Event::Setting {
                key: "k".into(),
                value: "1".into(),
            },
            "a call",
        ),
    ];

    for (event, what) in cases {
        rig.target
            .settle_late(&[call(event)], None, Err("too slow".into()), took);

        let last = rig.records("gadget.lane").pop().expect("a record");
        assert_eq!(
            last,
            (
                Level::Warn,
                format!(
                    "Could not finish {what} after 3.2 s, when its caller had stopped \
                     waiting: too slow"
                )
            )
        );
    }
}

#[test]
fn a_late_answer_applies_what_has_meaning_and_names_what_it_dropped() {
    use crate::bindings::torchsnap::gadget::ui_types::Effect as Wit;
    let rig = target_rig("minimal-gadget", true);
    let stamp = fresh_stamp();
    let events = [Queued {
        event: Event::Action("go".into()),
        stamp: Some(stamp),
    }];
    let took = std::time::Duration::from_millis(12_340);

    rig.target.settle_late(
        &events,
        None,
        Ok(update_of(vec![Wit::Dismiss, Wit::CloseView])),
        took,
    );

    assert_eq!(
        rig.records("gadget.lane"),
        [(
            Level::Warn,
            format!(
                "Finished an action after 12.3 s, when its caller had stopped waiting; \
                     applied: {}; dropped: {}",
                Effect::Dismiss.name(),
                Effect::CloseView.name()
            )
        )]
    );
    assert_eq!(rig.honoured(), vec![(Some(stamp), vec![Effect::Dismiss])]);
}

#[test]
fn a_late_answer_records_what_a_dropped_message_said() {
    use crate::bindings::torchsnap::gadget::ui_types::Effect as Wit;
    let rig = target_rig("minimal-gadget", true);
    // Without the user's stamp nobody sees a message.
    let events = [Queued {
        event: Event::Shortcut("open".into()),
        stamp: None,
    }];

    rig.target.settle_late(
        &events,
        None,
        Ok(update_of(vec![Wit::Fail(
            "No answer from https://host.test/a?key=s3cret".into(),
        )])),
        std::time::Duration::from_secs(5),
    );

    assert_eq!(
        rig.records("gadget.lane"),
        [(
            Level::Warn,
            "Finished a shortcut after 5.0 s, when its caller had stopped waiting; \
             applied: none; dropped: fail; the dropped message said: \
             No answer from https://host.test/a"
                .to_owned()
        )]
    );
}

/// The message and the field `name` of the one record of `target`.
fn message_and_field(rig: &TargetRig, target: &str, name: &str) -> (String, String) {
    let record = record_saying(&rig.collector, target, "");
    let field = record
        .fields
        .iter()
        .find_map(|(key, value)| match value {
            torchsnap_base::console::Value::Text(text) if key == name => Some(text.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("the record has the text field {name}"));
    (record.message.clone(), field)
}

#[test]
fn a_late_failure_is_recorded_without_the_secrets_of_a_url_in_its_reason() {
    let rig = target_rig("minimal-gadget", true);

    rig.target.settle_late(
        &[act("go")],
        None,
        Err("No answer from https://host.test/a?key=s3cret".into()),
        std::time::Duration::from_secs(5),
    );

    assert_eq!(
        message_and_field(&rig, "gadget.lane", "reason"),
        (
            "Could not finish an action after 5.0 s, when its caller had stopped waiting: \
             No answer from https://host.test/a"
                .to_owned(),
            "No answer from https://host.test/a".to_owned()
        )
    );
}

#[test]
fn a_background_failure_is_recorded_without_the_secrets_of_a_url_in_its_reason() {
    let rig = target_rig("minimal-gadget", true);

    rig.target.settle(
        &[setting_event()],
        None,
        &Err("No answer from https://host.test/a?key=s3cret".into()),
    );

    let (message, error) = message_and_field(&rig, "gadget.lane", "error");
    assert!(
        message.ends_with(": No answer from https://host.test/a"),
        "{message}"
    );
    assert_eq!(error, "No answer from https://host.test/a");
}

#[test]
fn a_late_answer_with_nothing_to_apply_hands_nothing_on() {
    use crate::bindings::torchsnap::gadget::ui_types::Effect as Wit;
    let rig = target_rig("minimal-gadget", true);
    let events = [Queued {
        event: Event::Shortcut("open".into()),
        stamp: None,
    }];

    rig.target.settle_late(
        &events,
        None,
        Ok(update_of(vec![Wit::CloseView])),
        std::time::Duration::from_secs(5),
    );

    assert_eq!(
        rig.records("gadget.lane"),
        [(
            Level::Warn,
            format!(
                "Finished a shortcut after 5.0 s, when its caller had stopped waiting; \
                     applied: none; dropped: {}",
                Effect::CloseView.name()
            )
        )]
    );
    assert!(rig.honoured().is_empty(), "no empty list reaches the slot");
}

#[test]
fn a_late_answer_after_the_gadget_was_torn_down_leaves_a_debug_record() {
    use crate::bindings::torchsnap::gadget::ui_types::Effect as Wit;
    let rig = target_rig("minimal-gadget", false);
    let events = [Queued {
        event: Event::Action("go".into()),
        stamp: Some(fresh_stamp()),
    }];

    rig.target.settle_late(
        &events,
        None,
        Ok(update_of(vec![Wit::Dismiss])),
        std::time::Duration::from_secs(1),
    );

    let debug: Vec<String> = rig
        .records("gadget.lane")
        .into_iter()
        .filter(|(level, _)| *level == Level::Debug)
        .map(|(_, message)| message)
        .collect();
    assert_eq!(
        debug,
        ["the gadget was torn down before its effects were applied"]
    );
}

#[test]
fn a_message_of_a_gadget_torn_down_meanwhile_is_recorded_with_its_text() {
    use crate::bindings::torchsnap::gadget::ui_types::Effect as Wit;
    let message = || {
        update_of(vec![
            Wit::Dismiss,
            Wit::Fail("No answer from https://host.test/a?key=s3cret".into()),
        ])
    };
    let warned = |rig: &TargetRig| rig.records("gadget.effect");
    let expected = |call: &str| {
        [(
            Level::Warn,
            format!(
                "Dropped the fail effect of {call}, 1 in all: the gadget was torn \
                 down before its effects were applied. It said: No answer from https://host.test/a"
            ),
        )]
    };

    let rig = target_rig("minimal-gadget", false);
    let completed = [Queued {
        event: Event::Completed(3),
        stamp: Some(fresh_stamp()),
    }];
    rig.target.settle(&completed, None, &Ok(message()));
    assert_eq!(warned(&rig), expected("a background call"));

    let rig = target_rig("minimal-gadget", false);
    let action = [Queued {
        event: Event::Action("go".into()),
        stamp: Some(fresh_stamp()),
    }];
    rig.target.settle_late(
        &action,
        None,
        Ok(message()),
        std::time::Duration::from_secs(1),
    );
    assert_eq!(warned(&rig), expected("a late answer"));
}

#[test]
fn a_dropped_completion_cancels_its_request() {
    use crate::runtime::requests::{Kind, Outcome, RequestOwner, Stop, Work};
    let rig = target_rig("minimal-gadget", true);
    let id = rig
        .table
        .start(
            Work::new(Kind::Sleep, std::future::pending::<Outcome>(), Stop::Drop),
            None,
            RequestOwner::Gadget,
        )
        .expect("the table takes the request");
    assert_eq!(rig.table.open_requests(), 1);

    rig.target.drop_completion(id);

    assert_eq!(rig.table.open_requests(), 0);
}

#[test]
fn the_effects_of_a_view_reach_the_slot_without_a_stamp_or_a_debug_record_when_it_is_gone() {
    let rig = target_rig("minimal-gadget", true);
    rig.target
        .honour_view_effects(vec![Effect::RerunQuery, Effect::Dismiss]);
    assert_eq!(
        rig.honoured(),
        vec![(None, vec![Effect::RerunQuery, Effect::Dismiss])]
    );

    let gone = target_rig("minimal-gadget", false);
    gone.target.honour_view_effects(vec![Effect::RerunQuery]);
    assert_eq!(
        gone.records("gadget.lane"),
        [(
            Level::Debug,
            "the gadget was torn down before its effects were applied".to_owned()
        )]
    );
}

#[test]
fn a_close_the_guest_never_finishes_reports_the_failure_to_the_slot() {
    let bridge = views_bridge_under(crate::runtime::limits::GuestLimits {
        quick: std::time::Duration::from_millis(200),
        tick: std::time::Duration::from_millis(5),
        ..Default::default()
    });
    let (id, _received) = open_list(&bridge);
    let lane = bridge.lane().expect("lane");
    Gadget::view_sessions(&*bridge).expect("sessions").send(
        id,
        torchsnap_gadget_services::host_api::views::UiEvent::Action("\"StickOnClose\"".into()),
        None,
    );
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
    let rig = target_rig_over(
        Arc::clone(&bridge),
        torchsnap_base::console::Collector::new(true),
        true,
        None,
    );

    rig.target.close_session(id);

    assert_eq!(rig.failures().len(), 1, "the cut close reached the slot");
    Gadget::disable(&*bridge);
}

// =========================================================
// The link from the timers and requests to the lane
// =========================================================

#[test]
fn a_tick_ends_its_timer_when_the_lane_is_unbound_or_closed() {
    let (bridge, _collector) = collecting_bridge("minimal-gadget");
    let lane = bridge.lane().expect("an enabled gadget has a lane");
    let link = LaneLink::default();
    assert!(!link.tick("poll"), "no lane is bound yet");

    link.bind(&lane);
    assert!(link.tick("poll"), "an open lane takes the tick");
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
    Gadget::disable(&bridge);

    assert!(lane.is_closed());
    assert!(!link.tick("poll"), "a closed lane ends the timer");
}

#[test]
fn a_completion_for_a_lane_that_was_never_bound_is_dropped() {
    use crate::runtime::requests::{Completion, RequestOwner};

    LaneLink::default().completed(Completion {
        id: 1,
        owner: RequestOwner::Gadget,
        stamp: None,
    });
}

fn session_thread(number: u64) -> torchsnap_base::console::ThreadKey {
    torchsnap_base::console::ThreadKey::new(torchsnap_base::console::ThreadKind::Session, number)
}

/// The threads of the records `target` wrote to the console whose message
/// holds `part`.
fn threads_of_records(
    collector: &torchsnap_base::console::Collector,
    target: &str,
    part: &str,
) -> Vec<Vec<torchsnap_base::console::ThreadKey>> {
    collector
        .records()
        .iter()
        .filter(|record| record.target == target && record.message.contains(part))
        .map(|record| record.threads.clone())
        .collect()
}

/// The open, the updates and the close of a view are in the thread of its
/// session, so two sessions of one view are told apart by their threads.
#[test]
fn the_open_the_updates_and_the_close_of_a_session_are_in_its_thread() {
    let (bridge, collector) = collecting_bridge("views-gadget");
    let lane = bridge.lane().expect("lane");
    let sessions = Gadget::view_sessions(&bridge).expect("sessions");
    let (first, _first_received) = open_list(&bridge);
    sessions.send(
        first,
        torchsnap_gadget_services::host_api::views::UiEvent::Query("x".into()),
        None,
    );
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
    sessions.close(first);
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
    let (second, _second_received) = open_list(&bridge);
    assert_ne!(first, second);
    sessions.close(second);
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    let first_thread = session_thread(first.0);
    let second_thread = session_thread(second.0);
    let opens = threads_of_records(&collector, "gadget.ui.open", "");
    assert_eq!(opens, [[first_thread.clone()], [second_thread.clone()]]);
    let updates = threads_of_records(&collector, "gadget.ui.update", "");
    assert!(!updates.is_empty());
    assert!(
        updates
            .iter()
            .any(|threads| threads == std::slice::from_ref(&first_thread))
    );
    assert!(updates.iter().all(|threads| threads.len() == 1));
    let closes = threads_of_records(&collector, "gadget.ui.close", "");
    assert_eq!(closes, [[first_thread], [second_thread]]);
}

/// An operation of the rig's console that a call could have run under.
fn some_call(
    rig: &TargetRig,
) -> (
    torchsnap_base::console::Operation,
    torchsnap_base::console::OpId,
) {
    let call = rig.collector.log().op("gadget.update");
    let id = call
        .id()
        .expect("an enabled console numbers its operations");
    (call, id)
}

/// The records of `target` the rig's console collected.
fn collected(rig: &TargetRig, target: &str) -> Vec<Arc<torchsnap_base::console::Record>> {
    rig.collector
        .records()
        .into_iter()
        .filter(|record| record.target == target)
        .collect()
}

#[test]
fn the_records_of_a_failed_tick_and_of_a_failed_setting_join_the_call() {
    let rig = target_rig("minimal-gadget", true);
    let (call, op) = some_call(&rig);
    let tick = [Queued {
        event: Event::Tick("nightly".into()),
        stamp: None,
    }];

    rig.target
        .settle(&tick, Some(op), &Err("the disk is full".into()));
    rig.target
        .settle(&[setting_event()], Some(op), &Err("it failed".into()));
    call.finish("done");

    let lane = collected(&rig, "gadget.lane");
    assert_eq!(
        lane.iter().map(|record| record.op).collect::<Vec<_>>(),
        [Some(op), Some(op)]
    );
}

#[test]
fn the_drops_of_the_effects_of_a_tick_join_the_call() {
    use crate::bindings::torchsnap::gadget::ui_types::Effect as Wit;
    let rig = target_rig("minimal-gadget", true);
    let (call, op) = some_call(&rig);
    let tick = [Queued {
        event: Event::Tick("nightly".into()),
        stamp: None,
    }];

    rig.target.settle(
        &tick,
        Some(op),
        &Ok(update_of(vec![Wit::CloseView, Wit::RerunQuery])),
    );
    call.finish("done");

    let dropped = collected(&rig, "gadget.effect");
    assert_eq!(dropped.len(), 1, "{dropped:?}");
    assert_eq!(dropped[0].op, Some(op));
    assert_eq!(rig.honoured(), vec![(None, vec![Effect::RerunQuery])]);
}

#[test]
fn the_records_of_a_late_answer_join_the_call() {
    use crate::bindings::torchsnap::gadget::ui_types::Effect as Wit;
    let rig = target_rig("minimal-gadget", true);
    let (call, op) = some_call(&rig);
    let action = [Queued {
        event: Event::Action("go".into()),
        stamp: Some(fresh_stamp()),
    }];
    let took = std::time::Duration::from_secs(2);

    rig.target
        .settle_late(&action, Some(op), Err("too slow".into()), took);
    rig.target.settle_late(
        &action,
        Some(op),
        Ok(update_of(vec![Wit::Dismiss, Wit::CloseView])),
        took,
    );
    call.finish("done");

    let lane = collected(&rig, "gadget.lane");
    assert_eq!(lane.len(), 2, "{lane:?}");
    assert!(lane.iter().all(|record| record.op == Some(op)), "{lane:?}");
    let honoured: Vec<_> = rig
        .honoured()
        .into_iter()
        .flat_map(|(_, effects)| effects)
        .collect();
    assert_eq!(honoured, [Effect::Dismiss]);
}

#[test]
fn a_call_without_an_operation_writes_its_records_without_one() {
    let rig = target_rig("minimal-gadget", true);
    let tick = [Queued {
        event: Event::Tick("nightly".into()),
        stamp: None,
    }];

    rig.target
        .settle(&tick, None, &Err("the disk is full".into()));

    assert_eq!(collected(&rig, "gadget.lane")[0].op, None);
}

#[test]
fn the_effect_drops_of_a_view_call_join_its_operation() {
    use crate::bindings::torchsnap::gadget::ui_types::{Effect as Wit, Extension, ViewUpdate};
    let rig = target_rig("minimal-gadget", true);
    let (call, op) = some_call(&rig);
    let update = ViewUpdate {
        render: None,
        images: Vec::new(),
        effects: vec![Wit::Extension(Extension {
            kind: "later".into(),
            args: Vec::new(),
        })],
        subscriptions: Vec::new(),
        wake: Vec::new(),
        wake_gadget: false,
    };

    let outcome = rig.target.session_outcome(
        torchsnap_gadget_services::host_api::views::SessionId(1),
        crate::runtime::instance::Traced {
            result: Ok(Ok(update)),
            op: Some(op),
        },
    );
    call.finish("done");

    assert_eq!(
        outcome.op,
        Some(op),
        "what the lane writes about this answer joins its operation"
    );
    let dropped = collected(&rig, "gadget.effect");
    assert_eq!(dropped.len(), 1, "{dropped:?}");
    assert_eq!(dropped[0].op, Some(op));
}

#[test]
fn the_dropped_effects_of_a_view_call_are_one_record_per_kind() {
    let rig = target_rig("minimal-gadget", true);
    let (call, op) = some_call(&rig);
    let session = torchsnap_gadget_services::host_api::views::SessionId(1);
    let drops = ViewDrops {
        call: "rebuild",
        why: NO_MEANING,
        dropped: vec![Effect::Dismiss, Effect::Dismiss],
    };

    rig.target.view_effects_dropped(session, Some(op), &drops);
    call.finish("done");

    assert!(collected(&rig, "gadget.lane").is_empty());
    let records = collected(&rig, "gadget.effect");
    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(
        records[0].message,
        "Dropped the dismiss effect of a view's rebuild, 2 in all: they have no meaning there"
    );
    assert_eq!(records[0].op, Some(op));
    assert_eq!(records[0].threads, [session_thread(session.0)]);
}

#[test]
fn the_call_of_a_timer_tick_is_in_the_thread_of_its_key() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (context, collector) = collecting_console();
    let bridge = async_bridge_in(tmp.path(), context).0;
    let lane = bridge.lane().expect("enabled");

    lane.enqueue(Queued {
        event: Event::Tick("fast".into()),
        stamp: None,
    });
    log_after_idle(&bridge);

    let call = record_saying(&collector, "gadget.update", "Handled ");
    assert_eq!(call.threads, [timer_thread("fast")]);
}

#[test]
fn two_ticks_of_a_timer_share_its_thread_and_another_timer_has_its_own() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (context, collector) = collecting_console();
    let bridge = async_bridge_in(tmp.path(), context).0;
    let lane = bridge.lane().expect("enabled");

    for key in ["fast", "fast", "slow"] {
        lane.enqueue(Queued {
            event: Event::Tick(key.into()),
            stamp: None,
        });
        log_after_idle(&bridge);
    }

    let threads: Vec<_> = collector
        .records()
        .iter()
        .filter(|record| record.target == "gadget.update")
        .filter(|record| {
            record
                .threads
                .iter()
                .any(|thread| thread.kind == torchsnap_base::console::ThreadKind::Timer)
        })
        .map(|record| record.threads.clone())
        .collect();
    assert_eq!(
        threads,
        [
            vec![timer_thread("fast")],
            vec![timer_thread("fast")],
            vec![timer_thread("slow")]
        ]
    );
}

#[test]
fn a_call_with_no_timer_event_is_in_no_thread() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (context, collector) = collecting_console();
    let bridge = async_bridge_in(tmp.path(), context).0;

    Gadget::setting_changed(&bridge, "theme", serde_json::json!("dark"));
    log_after_idle(&bridge);

    let call = record_saying(&collector, "gadget.update", "Handled ");
    assert_eq!(call.threads, []);
}

#[test]
fn the_warning_for_a_timer_tick_the_gadget_could_not_take_is_in_the_thread_of_the_timer() {
    let rig = target_rig("minimal-gadget", true);
    let tick = Queued {
        event: Event::Tick("fast".into()),
        stamp: None,
    };

    rig.target
        .settle(&[tick], None, &Err("it failed".to_owned()));

    let warned = collected(&rig, "gadget.lane");
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert_eq!(warned[0].threads, [timer_thread("fast")]);
}

#[test]
fn a_warning_about_a_session_is_in_its_thread_and_any_other_is_in_none() {
    let rig = target_rig("minimal-gadget", true);

    rig.target.warn_session(
        torchsnap_gadget_services::host_api::views::SessionId(4),
        "about a view",
    );
    rig.target.warn("about the gadget");

    let threads: Vec<_> = collected(&rig, "gadget.lane")
        .iter()
        .map(|record| (record.message.clone(), record.threads.clone()))
        .collect();
    assert_eq!(
        threads,
        [
            (
                "about a view".to_owned(),
                vec![crate::session_types::session_thread(
                    torchsnap_gadget_services::host_api::views::SessionId(4)
                )]
            ),
            ("about the gadget".to_owned(), vec![]),
        ]
    );
}

// =========================================================
// A notify that reaches no view
// =========================================================

/// Most notifies come while no view is open, so their record is on Trace. A
/// notify that names a view says which one.
#[test]
fn a_notify_that_reaches_no_view_writes_a_trace_record() {
    let (bridge, collector) = collecting_bridge("minimal-gadget");
    let lane = bridge.lane().expect("an enabled gadget has a lane");

    lane.notify(None, "changed");
    lane.notify(
        Some(torchsnap_gadget_services::host_api::views::SessionId(99)),
        "changed",
    );

    let told: Vec<_> = collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.lane")
        .collect();
    assert_eq!(told.len(), 2, "{told:#?}");
    assert!(
        told.iter()
            .all(|record| record.level == torchsnap_base::console::Level::Trace),
        "{told:#?}"
    );
    assert!(told[0].fields.is_empty(), "{told:#?}");
    assert_eq!(
        told[1].fields,
        [(
            "session".to_owned(),
            torchsnap_base::console::Value::Int(99)
        )]
    );
    Gadget::disable(&bridge);
}
