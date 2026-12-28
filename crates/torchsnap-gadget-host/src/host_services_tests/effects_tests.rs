// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The effects of an executed action.

use super::super::tests::{MockGadget, scored_entry};
use super::super::*;
use super::support::*;
use torchsnap_gadget_manifest::test_support::{entry as address, gid};
use torchsnap_gadget_services::host_api::commands::types::NativeOutcome;
use torchsnap_ui_kit::Actions;

// =========================================================
// Effects of an executed action
// =========================================================

#[test]
fn an_effect_dropped_for_want_of_a_stamp_is_named_in_the_console() {
    let (mut fixture, _seen, sink) = stamp_fixture();
    let collector = Collector::new(true);
    fixture.host.set_console(collector.log());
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
/// with `outcome`. Returns the calls the host services saw, the
/// effects the launcher receives and the records written.
fn execute_with(
    outcome: NativeOutcome,
) -> (
    Vec<String>,
    Vec<Effect>,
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
    fixture
        .host
        .entry_store
        .insert(generation, &gid("gadget-a"), &[entry]);

    let effects = fixture
        .host
        .execute(&address("gadget-a", "e1"), Slot::Primary, None)
        .expect("executes");
    // The collector's first record announces the console itself.
    let records = collector.records().into_iter().skip(1).collect();
    (fixture.services.calls(), effects, records)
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
    fixture
        .host
        .entry_store
        .insert(generation, &gid("gadget-a"), &[entry]);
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
        .filter(|record| record.message.contains("not recorded for frecency"))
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
        records
            .iter()
            .all(|record| !record.message.contains("not recorded for frecency")),
        "{records:#?}"
    );
}

#[test]
fn executing_an_entry_that_is_not_in_the_store_writes_one_error_about_the_gadget() {
    let mut fixture = fixture();
    fixture.add_gadget(Arc::new(MockGadget::new("gadget-a")));
    let collector = Collector::new(true);
    fixture.host.set_console(collector.log());

    let effects = fixture
        .host
        .execute(&address("gadget-a", "missing"), Slot::Primary, None)
        .expect("executes");

    assert_eq!(effects, []);
    let records: Vec<_> = collector.records().into_iter().skip(1).collect();
    assert_eq!(records.len(), 1, "{records:#?}");
    assert_eq!(records[0].level, torchsnap_base::console::Level::Error);
    assert_eq!(records[0].gadget.as_deref(), Some("gadget-a"));
    assert_eq!(records[0].target, "gadget.execute");
    assert!(
        records[0].message.contains("'missing'"),
        "{}",
        records[0].message
    );
}

#[test]
fn a_quit_outcome_quits_the_host_and_dismisses_the_launcher() {
    let (calls, effects, records) = execute_with(NativeOutcome::quit());

    assert_eq!(calls, vec!["quit"]);
    assert_eq!(effects, [Effect::Dismiss]);
    assert_eq!(records.len(), 0, "{records:#?}");
}

#[test]
fn a_show_settings_outcome_opens_settings_without_a_section() {
    let (calls, effects, _) = execute_with(NativeOutcome::show_settings());

    assert_eq!(calls, vec!["show_settings None"]);
    assert_eq!(effects, [Effect::Dismiss]);
}

#[test]
fn a_check_for_updates_outcome_starts_an_update_check() {
    let (calls, effects, _) = execute_with(NativeOutcome::check_for_updates());

    assert_eq!(calls, vec!["check_for_updates"]);
    assert_eq!(effects, [Effect::Dismiss]);
}

#[test]
fn a_show_devtools_outcome_opens_the_developer_tools() {
    let (calls, effects, _) = execute_with(NativeOutcome::show_devtools());

    assert_eq!(calls, vec!["show_devtools"]);
    assert_eq!(effects, [Effect::Dismiss]);
}

#[test]
fn an_open_settings_effect_opens_the_section_of_the_gadget_and_dismisses() {
    let (calls, effects, records) = execute_with(NativeOutcome::open_settings());

    assert_eq!(calls, vec!["show_settings Some(\"gadget-a\")"]);
    assert_eq!(effects, [Effect::Dismiss]);
    assert_eq!(records.len(), 0, "{records:#?}");
}

#[test]
fn a_dismiss_outcome_asks_nothing_of_the_host() {
    let (calls, effects, records) = execute_with(NativeOutcome::dismiss());

    assert!(calls.is_empty());
    assert_eq!(effects, [Effect::Dismiss]);
    assert_eq!(records.len(), 0, "{records:#?}");
}

#[test]
fn an_outcome_without_effects_reaches_the_launcher_as_an_empty_list() {
    let (calls, effects, records) = execute_with(NativeOutcome::none());

    assert!(calls.is_empty());
    assert_eq!(effects, []);
    assert_eq!(records.len(), 0, "{records:#?}");
}

#[test]
fn a_result_action_keeps_open_view_and_show_message_for_the_launcher() {
    for kept in [
        vec![open_view("history")],
        vec![Effect::ShowMessage("done".into())],
    ] {
        let (calls, effects, records) = execute_with(outcome_of(kept.clone()));

        assert!(calls.is_empty());
        assert_eq!(effects, kept);
        assert_eq!(records.len(), 0, "{records:#?}");
    }
}

#[test]
fn many_messages_of_a_result_action_reach_the_launcher_as_the_first_with_one_record() {
    let mut answer = vec![Effect::ShowMessage("first".into())];
    answer.extend(std::iter::repeat_n(Effect::ShowMessage("more".into()), 999));

    let (_, effects, records) = execute_with(outcome_of(answer));

    assert_eq!(effects, [Effect::ShowMessage("first".into())]);
    assert_one_drop_warn(&records, "show-message", "result");
    assert!(records[0].message.contains("999"), "{}", records[0].message);
}

#[test]
fn a_message_beside_a_dismiss_or_a_view_is_dropped_with_one_record() {
    let message = || Effect::ShowMessage("lost".into());
    for (answer, launcher_gets) in [
        (vec![message(), Effect::Dismiss], vec![Effect::Dismiss]),
        (vec![Effect::Dismiss, message()], vec![Effect::Dismiss]),
        (vec![open_view("v"), message()], vec![open_view("v")]),
        (vec![message(), Effect::OpenSettings], vec![Effect::Dismiss]),
    ] {
        let (_, effects, records) = execute_with(outcome_of(answer.clone()));

        assert_eq!(effects, launcher_gets, "{answer:?}");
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
        let (calls, effects, records) = execute_with(outcome_of(vec![effect]));

        assert!(calls.is_empty(), "{name}");
        assert_eq!(effects, [], "{name}");
        assert_one_drop_warn(&records, name, "result");
    }
}

#[test]
fn a_result_action_keeps_the_order_of_what_it_keeps() {
    let (_, effects, records) = execute_with(outcome_of(vec![
        open_view("v"),
        Effect::CloseView,
        Effect::Dismiss,
    ]));

    assert_eq!(effects, [open_view("v"), Effect::Dismiss]);
    assert_one_drop_warn(&records, "close", "result");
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

#[test]
fn the_host_share_runs_before_the_effects_and_both_reach_their_targets() {
    let outcome = NativeOutcome {
        effects: Vec::new(),
        host: Some(HostEffect::ShowDevtools),
        op: None,
    };
    let (calls, effects, _) = execute_with(outcome);

    assert_eq!(calls, vec!["show_devtools"]);
    assert_eq!(effects, [Effect::Dismiss]);
}
