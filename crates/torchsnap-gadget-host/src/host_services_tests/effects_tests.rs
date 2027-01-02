// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The effects of an executed action.

use crate::test_support::host_fixture::*;
use crate::test_support::mock_gadget::MockGadget;
use crate::test_support::mock_gadget::keep_answer;
use crate::test_support::mock_gadget::scored_entry;
use std::sync::Arc;
use torchsnap_base::console::Collector;
use torchsnap_gadget_manifest::test_support::{entry as address, gid};
use torchsnap_gadget_services::host_api::commands::types::{
    ActionAnswer, ActionOutcome, Effect, ViewRequest,
};
use torchsnap_ui_kit::Actions;
use torchsnap_ui_kit::Slot;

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

#[test]
fn an_action_in_an_empty_slot_writes_one_error_naming_the_slot() {
    let records = records_of_executing("e1", Slot::Secondary);

    assert_eq!(records.len(), 1, "{records:#?}");
    assert_eq!(records[0].level, torchsnap_base::console::Level::Error);
    assert_eq!(records[0].gadget.as_deref(), Some("gadget-a"));
    assert_eq!(records[0].target, "gadget.execute");
    assert!(
        records[0].message.contains("no action in slot Secondary"),
        "{}",
        records[0].message
    );
}

/// Run the primary action of an entry of a gadget that answers
/// with `outcome`. Returns the calls the host services saw, what the
/// launcher is told and the records written.
fn execute_with(
    outcome: ActionOutcome,
) -> (
    Vec<String>,
    ActionAnswer,
    Vec<Arc<torchsnap_base::console::Record>>,
) {
    let mut fixture = fixture();
    fixture.add_gadget(Arc::new(
        MockGadget::new("gadget-a").with_execute_response(outcome),
    ));
    let collector = Collector::new(true);
    fixture.host.set_console(collector.log());
    let generation = fixture.host.entry_store.begin_search();
    let mut entry = scored_entry("e1", 1);
    entry.actions = Actions::new().primary("Do", "do-it".to_string());
    keep_answer(&fixture.host.entry_store, generation, "gadget-a", entry);

    let answer = fixture
        .host
        .execute(&address("gadget-a", "e1"), Slot::Primary, None)
        .expect("executes");
    // The collector's first record announces the console itself, and the
    // record of the run says nothing about the effects.
    let records = collector
        .records()
        .into_iter()
        .skip(1)
        .filter(|record| !record.message.starts_with("Ran the entry "))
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

/// Execute `slot` of the entry `item_id` of `gadget-a`, a row with a
/// primary and an open-settings action, and return the records written.
fn records_of_executing(item_id: &str, slot: Slot) -> Vec<Arc<torchsnap_base::console::Record>> {
    let mut fixture = fixture();
    fixture.add_gadget(Arc::new(MockGadget::new("gadget-a")));
    let collector = Collector::new(true);
    fixture.host.set_console(collector.log());
    let generation = fixture.host.entry_store.begin_search();
    let mut entry = scored_entry(item_id, 1);
    entry.actions = Actions::new()
        .primary("Do", "do-it".to_string())
        .open_settings("settings".to_string());
    keep_answer(&fixture.host.entry_store, generation, "gadget-a", entry);
    fixture
        .host
        .execute(&address("gadget-a", item_id), slot, None)
        .expect("executes");
    collector.records().into_iter().skip(1).collect()
}

#[test]
fn running_a_row_in_the_prefix_of_the_views_warns_that_it_is_not_recorded() {
    let records = records_of_executing("view:picker:a", Slot::Primary);

    let warns: Vec<_> = records
        .iter()
        .filter(|record| {
            record
                .message
                .contains("Did not record the use of the entry")
        })
        .collect();
    assert_eq!(warns.len(), 1, "{records:#?}");
    assert_eq!(warns[0].level, torchsnap_base::console::Level::Warn);
}

// Opening the settings of a row inspects it and records no use, so the
// note that the row is not recorded would describe something that did
// not happen.
#[test]
fn opening_the_settings_of_a_row_in_the_prefix_of_the_views_warns_of_nothing() {
    let records = records_of_executing("view:picker:a", Slot::OpenSettings);

    assert!(
        records.iter().all(|record| !record
            .message
            .contains("Did not record the use of the entry")),
        "{records:#?}"
    );
}

#[test]
fn executing_an_entry_that_is_not_in_the_store_writes_one_debug_record_about_the_gadget() {
    let mut fixture = fixture();
    fixture.add_gadget(Arc::new(MockGadget::new("gadget-a")));
    let collector = Collector::new(true);
    fixture.host.set_console(collector.log());

    let answer = fixture
        .host
        .execute(&address("gadget-a", "missing"), Slot::Primary, None)
        .expect("executes");

    assert_eq!(answer, ActionAnswer::KeepOpen);
    let records: Vec<_> = collector.records().into_iter().skip(1).collect();
    assert_eq!(records.len(), 1, "{records:#?}");
    assert_eq!(records[0].level, torchsnap_base::console::Level::Debug);
    assert_eq!(records[0].gadget.as_deref(), Some("gadget-a"));
    assert_eq!(records[0].target, "gadget.execute");
    assert!(
        records[0].message.contains("the entry missing "),
        "{}",
        records[0].message
    );
}

#[test]
fn an_open_settings_effect_opens_the_section_of_the_gadget_and_dismisses() {
    let (calls, answer, records) = execute_with(ActionOutcome::open_settings());

    assert_eq!(calls, vec!["show_settings Some(\"gadget-a\")"]);
    assert_eq!(answer, ActionAnswer::Dismiss);
    assert_eq!(records.len(), 0, "{records:#?}");
}

#[test]
fn a_dismiss_outcome_asks_nothing_of_the_host() {
    let (calls, answer, records) = execute_with(ActionOutcome::dismiss());

    assert!(calls.is_empty());
    assert_eq!(answer, ActionAnswer::Dismiss);
    assert_eq!(records.len(), 0, "{records:#?}");
}

#[test]
fn an_outcome_without_effects_keeps_the_launcher_open() {
    let (calls, answer, records) = execute_with(ActionOutcome::none());

    assert!(calls.is_empty());
    assert_eq!(answer, ActionAnswer::KeepOpen);
    assert_eq!(records.len(), 0, "{records:#?}");
}

/// The answer that opens the view `name`.
fn opens(name: &str) -> ActionAnswer {
    ActionAnswer::OpenView(ViewRequest::named(name))
}

#[test]
fn a_result_action_answers_with_its_view_or_its_message_as_the_failure() {
    for (effects, expected) in [
        (vec![open_view("history")], opens("history")),
        (
            vec![Effect::ShowMessage("done".into())],
            ActionAnswer::Failed("done".into()),
        ),
        // A refresh is no answer to the launcher, so the footer is left
        // for the message.
        (
            vec![Effect::ShowMessage("x".into()), Effect::RerunQuery],
            ActionAnswer::Failed("x".into()),
        ),
    ] {
        let (calls, answer, records) = execute_with(outcome_of(effects.clone()));

        assert!(calls.is_empty());
        assert_eq!(answer, expected, "{effects:?}");
        assert_eq!(records.len(), 0, "{records:#?}");
    }
}

#[test]
fn many_messages_of_a_result_action_answer_with_the_first_and_one_record() {
    let mut effects = vec![Effect::ShowMessage("first".into())];
    effects.extend(std::iter::repeat_n(Effect::ShowMessage("more".into()), 999));

    let (_, answer, records) = execute_with(outcome_of(effects));

    assert_eq!(answer, ActionAnswer::Failed("first".into()));
    assert_one_drop_warn(&records, "show-message", "result");
    assert!(records[0].message.contains("999"), "{}", records[0].message);
}

#[test]
fn a_message_beside_a_dismiss_or_a_view_is_dropped_with_one_record() {
    let message = || Effect::ShowMessage("lost".into());
    for (effects, expected) in [
        (vec![message(), Effect::Dismiss], ActionAnswer::Dismiss),
        (vec![Effect::Dismiss, message()], ActionAnswer::Dismiss),
        (vec![open_view("v"), message()], opens("v")),
        (vec![message(), open_view("v")], opens("v")),
        (vec![message(), Effect::OpenSettings], ActionAnswer::Dismiss),
    ] {
        let (_, answer, records) = execute_with(outcome_of(effects.clone()));

        assert_eq!(answer, expected, "{effects:?}");
        assert_one_drop_warn(&records, "show-message", "result");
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
        assert_eq!(answer, ActionAnswer::KeepOpen, "{name}");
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

    assert_eq!(answer, ActionAnswer::Failed("first".into()));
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

// A key of a row can be the address the row opens, so a record that names
// the entry must leave out what may be a token.

const KEY_WITH_TOKEN: &str = "https://torchsnap.app/?token=secret";

/// The record that starts with `start` names the address of the entry and
/// not its query.
fn assert_names_the_entry_without_the_query(
    records: &[Arc<torchsnap_base::console::Record>],
    start: &str,
) {
    let record = records
        .iter()
        .find(|record| record.message.starts_with(start))
        .unwrap_or_else(|| panic!("no record starts with {start}: {records:#?}"));
    assert!(
        record.message.contains("https://torchsnap.app/"),
        "{}",
        record.message
    );
    assert!(!format!("{record:?}").contains("secret"), "{record:?}");
}

#[test]
fn the_record_of_a_use_not_recorded_leaves_out_the_query_of_the_entry() {
    let records = records_of_executing(&format!("view:{KEY_WITH_TOKEN}"), Slot::Primary);

    assert_names_the_entry_without_the_query(&records, "Did not record the use of the entry ");
}

#[test]
fn the_record_of_a_slot_without_an_action_leaves_out_the_query_of_the_entry() {
    let records = records_of_executing(KEY_WITH_TOKEN, Slot::Delete);

    assert_names_the_entry_without_the_query(&records, "Ran nothing: the entry ");
}

#[test]
fn the_record_of_an_entry_that_is_gone_leaves_out_the_query_of_its_key() {
    let mut fixture = fixture();
    fixture.add_gadget(Arc::new(MockGadget::new("gadget-a")));
    let collector = Collector::new(true);
    fixture.host.set_console(collector.log());

    fixture
        .host
        .execute(&address("gadget-a", KEY_WITH_TOKEN), Slot::Primary, None)
        .expect("executes");

    assert_names_the_entry_without_the_query(&collector.records(), "Ran nothing: the entry ");
}
