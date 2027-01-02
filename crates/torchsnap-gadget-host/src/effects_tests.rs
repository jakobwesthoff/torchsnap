// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::effects::UserCall;
use crate::test_support::host_fixture::*;
use crate::test_support::mock_gadget::{MockGadget, keep_answer, scored_entry, unheard_sink};
use std::collections::BTreeMap;
use std::sync::Arc;
use torchsnap_base::console::Collector;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_manifest::test_support::entry as address;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::host_api::commands::types::{
    ActionAnswer, ActionOutcome, Effect, ViewRequest,
};
use torchsnap_gadget_services::host_api::gadget_contract::GadgetMessage;
use torchsnap_gadget_services::host_api::gadget_status::GadgetStatus;
use torchsnap_ui_kit::{Actions, Slot};

// =========================================================
// Effects of an executed action
// =========================================================

#[test]
fn an_effect_dropped_for_want_of_a_stamp_is_named_in_the_console() {
    let collector = Collector::new(true);
    let (mut fixture, _seen, sink) = stamp_fixture_logging_to(collector.log());
    let sink = started_sink(&mut fixture, &sink);

    sink.apply(
        &gid("stamper"),
        None,
        vec![Effect::Dismiss, Effect::ShowMessage("lone".into())],
    );

    let dropped: Vec<String> = collector
        .records()
        .iter()
        .filter(|record| record.target == "gadget.effect")
        .map(|record| record.message.clone())
        .collect();
    assert_eq!(dropped.len(), 2, "{dropped:?}");
    assert!(dropped[0].contains("the dismiss effect"), "{dropped:?}");
    assert!(
        dropped[1].contains("the show-message effect"),
        "{dropped:?}"
    );
}

/// Run the primary action of an entry of a gadget that answers
/// with `outcome`. Returns the calls the host services saw, what the
/// launcher is told and the records written.
fn execute_with(
    outcome: ActionOutcome,
) -> (
    Vec<String>,
    Result<ActionAnswer, String>,
    Vec<Arc<torchsnap_base::console::Record>>,
) {
    let mut fixture = fixture();
    fixture.add_gadget(Arc::new(
        MockGadget::new("gadget-a").with_execute_response(outcome),
    ));
    let collector = Collector::new(true);
    fixture.host.set_console(collector.log());
    let generation = fixture.host.current.begin(unheard_sink());
    let mut entry = scored_entry("e1", 1);
    entry.actions = Actions::new().primary("Do", "do-it".to_string());
    keep_answer(&fixture.host.current, generation, "gadget-a", entry);

    let answer = fixture
        .host
        .execute(&address("gadget-a", "e1"), Slot::Primary, None)
        .map_err(|error| format!("{error:#}"));
    // The collector's first record announces the console itself, and the
    // records of the run say nothing about the effects.
    let records = collector
        .records()
        .into_iter()
        .skip(1)
        .filter(|record| record.target != "gadget.execute")
        .collect();
    (fixture.services.calls(), answer, records)
}

/// Assert that exactly one warn about `gadget-a` names `effect` and
/// `entry_point`.
fn assert_one_drop_warn(
    records: &[Arc<torchsnap_base::console::Record>],
    effect: &str,
    entry_point: &str,
) {
    assert_eq!(records.len(), 1, "{records:#?}");
    assert_eq!(records[0].level, torchsnap_base::console::Level::Warn);
    assert_eq!(records[0].gadget.as_deref(), Some("gadget-a"));
    assert_eq!(records[0].target, "gadget.effect");
    assert!(
        records[0].message.contains(effect) && records[0].message.contains(entry_point),
        "{}",
        records[0].message
    );
}

#[test]
fn an_open_settings_effect_opens_the_section_of_the_gadget_and_dismisses() {
    let (calls, answer, records) = execute_with(ActionOutcome::open_settings());

    assert_eq!(calls, vec!["show_settings Some(\"gadget-a\")"]);
    assert_eq!(answer, Ok(ActionAnswer::Dismiss));
    assert_eq!(records.len(), 0, "{records:#?}");
}

#[test]
fn a_dismiss_outcome_asks_nothing_of_the_host() {
    let (calls, answer, records) = execute_with(ActionOutcome::dismiss());

    assert!(calls.is_empty());
    assert_eq!(answer, Ok(ActionAnswer::Dismiss));
    assert_eq!(records.len(), 0, "{records:#?}");
}

#[test]
fn an_outcome_without_effects_keeps_the_launcher_open() {
    let (calls, answer, records) = execute_with(ActionOutcome::none());

    assert!(calls.is_empty());
    assert_eq!(answer, Ok(ActionAnswer::KeepOpen));
    assert_eq!(records.len(), 0, "{records:#?}");
}

/// The answer that opens the view `name`.
fn opens(name: &str) -> Result<ActionAnswer, String> {
    Ok(ActionAnswer::OpenView(ViewRequest::named(name)))
}

#[test]
fn a_result_action_answers_with_its_view_or_its_message_as_the_failure() {
    for (effects, expected) in [
        (vec![open_view("history")], opens("history")),
        (vec![Effect::ShowMessage("done".into())], Err("done".into())),
        // A refresh is no answer to the launcher, so the footer is left
        // for the message.
        (
            vec![Effect::ShowMessage("x".into()), Effect::RerunQuery],
            Err("x".into()),
        ),
    ] {
        let (calls, answer, records) = execute_with(outcome_of(effects.clone()));

        assert!(calls.is_empty());
        assert_eq!(answer, expected, "{effects:?}");
        assert_eq!(records.len(), 0, "{records:#?}");
    }
}

#[test]
fn a_blank_message_of_a_result_action_still_gives_its_failure_a_text() {
    let (_, answer, _) = execute_with(outcome_of(vec![Effect::ShowMessage(" \n".into())]));

    assert_eq!(answer, Err("The gadget did not say why".into()));
}

#[test]
fn the_message_of_a_failed_call_is_known_as_the_gadgets_own_words() {
    let fixture = fixture();
    let error = fixture
        .host
        .effects()
        .finish(
            &gid("gadget-a"),
            UserCall::Shortcut("open"),
            Ok(outcome_of(vec![Effect::ShowMessage("no network".into())])),
        )
        .expect_err("a message is the failure");

    let message = error.downcast_ref::<GadgetMessage>();
    assert_eq!(message.map(|said| said.0.as_str()), Some("no network"));
}

#[test]
fn many_messages_of_a_result_action_answer_with_the_first_and_one_record() {
    let mut effects = vec![Effect::ShowMessage("first".into())];
    effects.extend(std::iter::repeat_n(Effect::ShowMessage("more".into()), 999));

    let (_, answer, records) = execute_with(outcome_of(effects));

    assert_eq!(answer, Err("first".into()));
    assert_one_drop_warn(&records, "show-message", "result");
    assert!(records[0].message.contains("999"), "{}", records[0].message);
}

#[test]
fn a_message_beside_a_dismiss_or_a_view_is_dropped_with_one_record() {
    let message = || Effect::ShowMessage("lost".into());
    for (effects, expected) in [
        (vec![message(), Effect::Dismiss], Ok(ActionAnswer::Dismiss)),
        (vec![Effect::Dismiss, message()], Ok(ActionAnswer::Dismiss)),
        (vec![open_view("v"), message()], opens("v")),
        (vec![message(), open_view("v")], opens("v")),
        (
            vec![message(), Effect::OpenSettings],
            Ok(ActionAnswer::Dismiss),
        ),
    ] {
        let (_, answer, records) = execute_with(outcome_of(effects.clone()));

        assert_eq!(answer, expected, "{effects:?}");
        assert_one_drop_warn(&records, "show-message", "result");
    }
}

#[test]
fn the_record_of_dropped_messages_holds_the_first_text_nobody_saw() {
    let message = |text: &str| Effect::ShowMessage(text.into());
    let secret = "No answer from https://host.test/a?key=s3cret";
    for (effects, count) in [
        (vec![message(secret), Effect::Dismiss, message("later")], 2),
        (vec![message(secret), open_view("v")], 1),
        // The first message is the failure the user reads.
        (vec![message("shown"), message(secret), message("later")], 2),
    ] {
        let (_, _, records) = execute_with(outcome_of(effects.clone()));

        assert_one_drop_warn(&records, "show-message", "result");
        let text = &records[0].message;
        assert!(text.contains(&format!("{count} in all")), "{text}");
        assert!(
            text.ends_with("It said: No answer from https://host.test/a"),
            "{effects:?}: {text}"
        );
    }
}

#[test]
fn a_result_action_drops_each_effect_it_cannot_honour_with_one_warn() {
    for effect in [
        Effect::CloseView,
        Effect::SetQuery("q".into()),
        Effect::Select("k".into()),
        Effect::Extension {
            kind: "x".into(),
            args: Vec::new(),
        },
    ] {
        let name = effect.name();
        let (calls, answer, records) = execute_with(outcome_of(vec![effect]));

        assert!(calls.is_empty(), "{name}");
        assert_eq!(answer, Ok(ActionAnswer::KeepOpen), "{name}");
        assert_one_drop_warn(&records, name, "result");
    }
}

#[test]
fn a_view_request_wins_over_a_dismiss_in_either_order() {
    for effects in [
        vec![open_view("v"), Effect::CloseView, Effect::Dismiss],
        vec![Effect::Dismiss, Effect::CloseView, open_view("v")],
    ] {
        let (_, answer, records) = execute_with(outcome_of(effects.clone()));

        assert_eq!(answer, opens("v"), "{effects:?}");
        assert_one_drop_warn(&records, "close", "result");
    }
}

#[test]
fn every_effect_the_launcher_cannot_show_is_logged_even_after_a_view_request() {
    let (_, answer, records) = execute_with(outcome_of(vec![
        open_view("history"),
        Effect::ShowMessage("done".into()),
        Effect::Extension {
            kind: "x".into(),
            args: Vec::new(),
        },
    ]));

    assert_eq!(answer, opens("history"));
    assert_eq!(records.len(), 2, "{records:#?}");
    assert!(records[0].message.contains("extension"), "{records:#?}");
    assert!(records[1].message.contains("show-message"), "{records:#?}");
}

#[test]
fn many_effects_the_launcher_cannot_show_write_one_warn_per_kind_with_the_count() {
    let mut effects = vec![Effect::ShowMessage("first".into())];
    effects.extend(std::iter::repeat_n(
        Effect::Extension {
            kind: "x".into(),
            args: Vec::new(),
        },
        1_000,
    ));
    effects.extend(std::iter::repeat_n(Effect::ShowMessage("more".into()), 3));

    let (_, answer, records) = execute_with(outcome_of(effects));

    assert_eq!(answer, Err("first".into()));
    assert_eq!(records.len(), 2, "{records:#?}");
    assert!(
        records[0].message.contains("1000") && records[0].message.contains("extension"),
        "{records:#?}"
    );
    assert!(
        records[1].message.contains('3') && records[1].message.contains("show-message"),
        "{records:#?}"
    );
}

#[test]
fn a_second_view_request_of_an_action_is_dropped_with_one_record() {
    let (_, answer, records) = execute_with(outcome_of(vec![open_view("v"), open_view("w")]));

    assert_eq!(answer, opens("v"), "the first view asked for wins");
    assert_one_drop_warn(&records, "open-view", "result");
}

#[test]
fn the_drop_records_of_a_result_action_join_the_operation_of_the_call_that_answered() {
    let call = Collector::new(true).log().op("gadget.update");
    let op = call.id();
    assert!(op.is_some(), "an enabled console numbers its operations");
    let mut outcome = outcome_of(vec![Effect::CloseView]);
    outcome.op = op;

    let (_, _, records) = execute_with(outcome);

    let drops: Vec<_> = records
        .iter()
        .filter(|record| record.target == "gadget.effect")
        .collect();
    assert_eq!(drops.len(), 1, "{drops:?}");
    assert_eq!(drops[0].op, op);
}

// =========================================================
// Problems a gadget reports
// =========================================================

#[test]
fn a_reported_problem_is_kept_for_settings_and_announced_and_goes_no_further() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);
    let mut status = fixture.host.status();

    sink.apply(
        &gid("stamper"),
        None,
        vec![Effect::ReportProblem("token expired".into())],
    );

    assert!(woke(&mut status), "settings follow the status");
    assert_eq!(
        fixture
            .host
            .status
            .problems()
            .get("stamper")
            .map(String::as_str),
        Some("token expired")
    );
    assert!(
        !launcher_was_asked(&fixture),
        "the launcher is not asked to do anything"
    );
}

#[test]
fn a_reported_problem_is_cleaned_and_cut_at_500_characters() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);

    sink.apply(
        &gid("stamper"),
        None,
        vec![Effect::ReportProblem(format!(
            "x\u{202e}y{}",
            "z".repeat(600)
        ))],
    );

    let kept = fixture
        .host
        .status
        .problems()
        .remove("stamper")
        .expect("kept");
    assert_eq!(kept.chars().count(), 500);
    assert!(kept.starts_with("xyz"), "{kept}");
}

#[test]
fn a_reported_problem_without_words_still_shows_a_text() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);

    sink.apply(
        &gid("stamper"),
        None,
        vec![Effect::ReportProblem("  \n".into())],
    );

    assert_eq!(
        fixture
            .host
            .status
            .problems()
            .get("stamper")
            .map(String::as_str),
        Some("The gadget did not say what is wrong")
    );
}

/// Whether the host woke the subscribers of its status since the last
/// call.
fn woke(status: &mut tokio::sync::watch::Receiver<BTreeMap<GadgetId, GadgetStatus>>) -> bool {
    let changed = status.has_changed().expect("the host lives");
    status.mark_unchanged();
    changed
}

fn launcher_was_asked(fixture: &Fixture) -> bool {
    fixture
        .services
        .calls()
        .iter()
        .any(|call| call.starts_with("apply_gadget_effects"))
}

#[test]
fn a_cleared_problem_is_removed_and_announced_and_goes_no_further() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);
    sink.apply(
        &gid("stamper"),
        None,
        vec![Effect::ReportProblem("token expired".into())],
    );
    let mut status = fixture.host.status();

    sink.apply(&gid("stamper"), None, vec![Effect::ClearProblem]);

    assert_eq!(fixture.host.status.problems().get("stamper"), None);
    assert!(woke(&mut status));
    assert!(
        !launcher_was_asked(&fixture),
        "{:?}",
        fixture.services.calls()
    );
}

#[test]
fn clearing_without_a_problem_announces_nothing() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);
    let mut status = fixture.host.status();

    sink.apply(&gid("stamper"), None, vec![Effect::ClearProblem]);

    assert!(!woke(&mut status));
    assert!(
        !launcher_was_asked(&fixture),
        "{:?}",
        fixture.services.calls()
    );
}

#[test]
fn a_report_and_a_clear_in_one_answer_apply_in_their_order() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);

    sink.apply(
        &gid("stamper"),
        None,
        vec![Effect::ReportProblem("lost".into()), Effect::ClearProblem],
    );
    assert_eq!(fixture.host.status.problems().get("stamper"), None);

    sink.apply(
        &gid("stamper"),
        None,
        vec![Effect::ClearProblem, Effect::ReportProblem("lost".into())],
    );
    assert_eq!(
        fixture
            .host
            .status
            .problems()
            .get("stamper")
            .map(String::as_str),
        Some("lost")
    );
}

#[test]
fn the_other_effects_of_a_background_call_still_reach_the_host_services() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);

    sink.apply(
        &gid("stamper"),
        None,
        vec![Effect::ReportProblem("lost".into()), Effect::OpenSettings],
    );

    assert!(
        fixture
            .services
            .calls()
            .contains(&"apply_gadget_effects stamper None [\"open-settings\"]".to_string()),
        "{:?}",
        fixture.services.calls()
    );
}

#[test]
fn a_crash_drops_the_problem_note_of_the_gadget() {
    let mut fixture = fixture();
    let probe = register_crasher(&mut fixture);
    fixture
        .store
        .set("enabled.crasher", serde_json::json!(true));
    fixture
        .host
        .status
        .set_problem(&gid("crasher"), Some("lost".into()));

    assert!(
        !probe.crash("wasm trap: unreachable"),
        "it is started again"
    );

    assert!(fixture.host.status.problems().is_empty());
}

/// A host over a gadget whose action answers `outcome`, after the
/// action ran.
fn executed_fixture(outcome: ActionOutcome) -> Fixture {
    executed_fixture_after(outcome, |_| {})
}

/// [`executed_fixture`] with `prepare` run on the host before the
/// action.
fn executed_fixture_after(outcome: ActionOutcome, prepare: impl FnOnce(&Fixture)) -> Fixture {
    let mut fixture = fixture();
    fixture.add_gadget(Arc::new(
        MockGadget::new("gadget-a").with_execute_response(outcome),
    ));
    let generation = fixture.host.current.begin(unheard_sink());
    let mut entry = scored_entry("e1", 1);
    entry.actions = Actions::new().primary("Do", "do-it".to_string());
    keep_answer(&fixture.host.current, generation, "gadget-a", entry);
    prepare(&fixture);
    fixture
        .host
        .execute(&address("gadget-a", "e1"), Slot::Primary, None)
        .expect("executes");
    fixture
}

#[test]
fn an_action_that_reports_a_problem_leaves_a_note() {
    let fixture = executed_fixture(outcome_of(vec![Effect::ReportProblem("lost".into())]));

    assert_eq!(
        fixture
            .host
            .status
            .problems()
            .get("gadget-a")
            .map(String::as_str),
        Some("lost")
    );
}

#[test]
fn a_shortcut_that_reports_a_problem_leaves_a_note() {
    let (_calls, _records, fixture) =
        press_shortcut_answering_in(outcome_of(vec![Effect::ReportProblem("lost".into())]));

    assert_eq!(
        fixture
            .host
            .status
            .problems()
            .get("things")
            .map(String::as_str),
        Some("lost")
    );
}

#[test]
fn an_action_that_clears_its_problem_removes_the_note() {
    let fixture = executed_fixture_after(outcome_of(vec![Effect::ClearProblem]), |fixture| {
        fixture
            .host
            .status
            .set_problem(&gid("gadget-a"), Some("lost".into()));
    });

    assert_eq!(fixture.host.status.problems().get("gadget-a"), None);
}

#[test]
fn a_shortcut_that_clears_its_problem_removes_the_note() {
    let (_calls, _records, fixture) =
        press_shortcut_answering_after(outcome_of(vec![Effect::ClearProblem]), |fixture| {
            fixture
                .host
                .status
                .set_problem(&gid("things"), Some("lost".into()));
        });

    assert_eq!(fixture.host.status.problems().get("things"), None);
}

#[test]
fn the_effects_of_a_background_call_reach_the_host_with_a_live_stamp() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    fixture.host.initialize();
    let sink = sink
        .lock()
        .expect("not poisoned")
        .clone()
        .expect("the host gave the gadget a sink");

    sink.apply(
        &gid("stamper"),
        Some(stamp_of(7, std::time::Duration::from_secs(1))),
        vec![Effect::Dismiss],
    );

    assert_eq!(
        fixture.services.calls().last().cloned(),
        Some("apply_gadget_effects stamper Some(7) [\"dismiss\"]".to_string())
    );
}

#[test]
fn a_stamp_older_than_its_lifetime_reaches_the_host_as_none() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    fixture.host.initialize();
    let sink = sink
        .lock()
        .expect("not poisoned")
        .clone()
        .expect("the host gave the gadget a sink");

    sink.apply(
        &gid("stamper"),
        Some(stamp_of(
            7,
            torchsnap_gadget_services::host_api::user_stamp::UserStamp::TTL
                + std::time::Duration::from_secs(1),
        )),
        vec![Effect::Dismiss, Effect::ShowMessage("late".into())],
    );

    assert!(
        !fixture
            .services
            .calls()
            .iter()
            .any(|call| call.starts_with("apply_gadget_effects")),
        "an expired stamp honours neither dismiss nor show-message: {:?}",
        fixture.services.calls()
    );
}

#[test]
fn an_expired_stamp_still_lets_the_other_effects_through() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);

    sink.apply(
        &gid("stamper"),
        Some(stamp_of(
            7,
            torchsnap_gadget_services::host_api::user_stamp::UserStamp::TTL
                + std::time::Duration::from_secs(1),
        )),
        vec![
            Effect::ShowMessage("late".into()),
            Effect::OpenSettings,
            Effect::Dismiss,
        ],
    );

    assert_eq!(
        fixture.services.calls().last().cloned(),
        Some("apply_gadget_effects stamper None [\"open-settings\"]".to_string())
    );
}

#[test]
fn a_message_without_any_stamp_is_dropped_like_a_dismiss() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let sink = started_sink(&mut fixture, &sink);

    sink.apply(
        &gid("stamper"),
        None,
        vec![Effect::ShowMessage("lone".into())],
    );

    assert!(
        !fixture
            .services
            .calls()
            .iter()
            .any(|call| call.starts_with("apply_gadget_effects")),
        "{:?}",
        fixture.services.calls()
    );
}
