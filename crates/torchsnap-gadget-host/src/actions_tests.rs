// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::actions::{records_use, resolve_and_record_use};
use crate::search::CurrentSearch;
use crate::test_support::host_fixture::*;
use crate::test_support::mock_gadget::MockGadget;
use crate::test_support::mock_gadget::{
    keep_answer, scored_entry, search_with_entry, unheard_sink,
};
use std::sync::Arc;
use torchsnap_base::console::{Collector, Value};
use torchsnap_gadget_manifest::test_support::entry as address;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_manifest::{EntryRef, ItemId};
use torchsnap_gadget_services::host_api::commands::types::{ActionAnswer, Effect, NothingRan};
use torchsnap_gadget_services::host_api::frecency::FrecencyStore;
use torchsnap_ui_kit::{Actions, Slot};

// ---- resolve_and_record_use -------------------------------

fn search_with_settings_entry() -> CurrentSearch {
    search_with_entry(
        Actions::new()
            .primary("Join", "join".to_string())
            .open_settings("settings".to_string()),
    )
}

/// The score of one row of a result list, 0 when it has none.
fn score_of(frecency: &FrecencyStore, row: &EntryRef) -> u32 {
    let scores = frecency.scores(&row.gadget, &[&row.item]);
    scores.get(&row.item).copied().unwrap_or(0)
}

#[test]
fn running_an_action_records_a_use() {
    let (frecency, _dir) = FrecencyStore::for_tests();
    let current = search_with_settings_entry();

    let command = resolve_and_record_use(
        &current,
        &frecency,
        &address("gadget-a", "e1"),
        Slot::Primary,
    );

    assert_eq!(command, Ok("join".to_string()));
    assert!(score_of(&frecency, &address("gadget-a", "e1")) > 0);
}

// The prefix `view:` belongs to the items of views, which the host
// records as `view:<view>:<key>`, so a result row whose key starts with
// it is not recorded: it would count for an item of a view of that name.
#[test]
fn a_result_row_in_the_prefix_of_the_views_is_not_recorded() {
    let (frecency, _dir) = FrecencyStore::for_tests();
    let current = CurrentSearch::default();
    let generation = current.begin(unheard_sink());
    let mut entry = scored_entry("view:picker:a", 1);
    entry.actions = Actions::new().primary("Join", "join".to_string());
    keep_answer(&current, generation, "gadget-a", entry);

    let command = resolve_and_record_use(
        &current,
        &frecency,
        &address("gadget-a", "view:picker:a"),
        Slot::Primary,
    );

    assert_eq!(command, Ok("join".to_string()), "the action still runs");
    assert!(
        frecency
            .top_items(&gid("gadget-a"), Some("picker"), 1)
            .is_empty()
    );
    assert!(!records_use(&ItemId::new("view:picker:a")));
    assert!(records_use(&ItemId::new("picker:a")));
    assert!(
        records_use(&ItemId::new("View:a")),
        "the prefix is matched byte for byte"
    );
}

// Frecency ranks what the user runs. An id the current search did
// not return, or a slot the entry leaves empty, ran nothing.
#[test]
fn an_unresolved_action_records_nothing() {
    let (frecency, _dir) = FrecencyStore::for_tests();
    let current = search_with_settings_entry();

    let unknown = resolve_and_record_use(
        &current,
        &frecency,
        &address("gadget-a", "ghost"),
        Slot::Primary,
    );
    let empty = resolve_and_record_use(
        &current,
        &frecency,
        &address("gadget-a", "e1"),
        Slot::Delete,
    );

    assert_eq!(unknown, Err(NothingRan::Gone));
    assert_eq!(empty, Err(NothingRan::EmptySlot));
    assert_eq!(score_of(&frecency, &address("gadget-a", "ghost")), 0);
    assert_eq!(score_of(&frecency, &address("gadget-a", "e1")), 0);
}

// Opening an entry's settings inspects it rather than using it.
#[test]
fn opening_settings_records_nothing() {
    let (frecency, _dir) = FrecencyStore::for_tests();
    let current = search_with_settings_entry();

    let command = resolve_and_record_use(
        &current,
        &frecency,
        &address("gadget-a", "e1"),
        Slot::OpenSettings,
    );

    assert_eq!(command, Ok("settings".to_string()));
    assert_eq!(score_of(&frecency, &address("gadget-a", "e1")), 0);
}

#[test]
fn an_action_in_an_empty_slot_writes_one_error_naming_the_slot() {
    let (answer, records) = executing(MockGadget::new("gadget-a"), "e1", Slot::Secondary);

    assert_eq!(
        answer.expect("nothing failed"),
        ActionAnswer::NothingRan(NothingRan::EmptySlot)
    );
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

/// Execute `slot` of the entry `item_id` of `gadget-a`, a row with a
/// primary and an open-settings action, and return the records written.
fn records_of_executing(item_id: &str, slot: Slot) -> Vec<Arc<torchsnap_base::console::Record>> {
    let (answer, records) = executing(MockGadget::new("gadget-a"), item_id, slot);
    answer.expect("executes");
    records
}

/// [`records_of_executing`] for a `gadget` of its own, with what the host
/// answered.
fn executing(
    gadget: MockGadget,
    item_id: &str,
    slot: Slot,
) -> (
    anyhow::Result<ActionAnswer>,
    Vec<Arc<torchsnap_base::console::Record>>,
) {
    let mut fixture = fixture();
    fixture.add_gadget(Arc::new(gadget));
    let collector = Collector::new(true);
    fixture.host.set_console(collector.log());
    let generation = fixture.host.current.begin(unheard_sink());
    let mut entry = scored_entry(item_id, 1);
    entry.actions = Actions::new()
        .primary("Do", "do-it".to_string())
        .open_settings("settings".to_string());
    keep_answer(&fixture.host.current, generation, "gadget-a", entry);
    let answer = fixture
        .host
        .execute(&address("gadget-a", item_id), slot, None);
    (answer, collector.records().into_iter().skip(1).collect())
}

#[test]
fn a_failed_action_is_not_recorded_as_run() {
    let gadget = MockGadget::new("gadget-a")
        .with_execute_response(outcome_of(vec![Effect::ShowMessage("no network".into())]));

    let (_, records) = executing(gadget, "e1", Slot::Primary);

    assert!(
        records
            .iter()
            .all(|record| !record.message.starts_with("Ran ")),
        "{records:#?}"
    );
}

/// The records of a failed run, apart from those of other targets.
fn failures(
    records: &[Arc<torchsnap_base::console::Record>],
) -> Vec<Arc<torchsnap_base::console::Record>> {
    records
        .iter()
        .filter(|record| record.target == "gadget.execute")
        .cloned()
        .collect()
}

#[test]
fn a_failed_action_writes_one_warning_with_the_entry_the_slot_and_the_reason() {
    let call = Collector::new(true).log().op("gadget.update");
    let mut outcome = outcome_of(vec![Effect::ShowMessage("no network".into())]);
    outcome.op = call.id();
    let gadget = MockGadget::new("gadget-a").with_execute_response(outcome);

    let (answer, records) = executing(gadget, "e1", Slot::Primary);

    assert_eq!(
        answer.expect_err("a message is the failure").to_string(),
        "no network"
    );
    assert_eq!(records.len(), 1, "{records:#?}");
    let record = &records[0];
    assert_eq!(record.level, torchsnap_base::console::Level::Warn);
    assert_eq!(record.gadget.as_deref(), Some("gadget-a"));
    assert_eq!(record.target, "gadget.execute");
    assert_eq!(record.message, "Could not run the entry e1: no network");
    let field = |name: &str, text: &str| (name.to_owned(), Value::Text(text.to_owned()));
    assert_eq!(
        record.fields,
        [
            field("entry", "e1"),
            field("slot", "Primary"),
            field("reason", "no network")
        ]
    );
    assert!(call.id().is_some(), "the console numbers its operations");
    assert_eq!(
        record.op,
        call.id(),
        "the record joins the call that answered"
    );
}

#[test]
fn an_action_of_a_gadget_that_is_off_or_unknown_writes_one_warning() {
    for (registered, reason) in [
        ("gadget-a", "gadget `gadget-a` is disabled"),
        ("other", "unknown gadget source: gadget-a"),
    ] {
        let mut fixture = fixture();
        fixture.add_gadget(Arc::new(MockGadget::new(registered)));
        fixture.host.slots[0].mark_enabled(false);
        let collector = Collector::new(true);
        fixture.host.set_console(collector.log());
        let generation = fixture.host.current.begin(unheard_sink());
        let mut entry = scored_entry("e1", 1);
        entry.actions = Actions::new().primary("Do", "do-it".to_string());
        keep_answer(&fixture.host.current, generation, "gadget-a", entry);

        fixture
            .host
            .execute(&address("gadget-a", "e1"), Slot::Primary, None)
            .expect_err("no gadget takes the call");

        let written = failures(&collector.records());
        assert_eq!(written.len(), 1, "{written:#?}");
        assert_eq!(written[0].level, torchsnap_base::console::Level::Warn);
        assert_eq!(
            written[0].message,
            format!("Could not run the entry e1: {reason}")
        );
    }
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

    assert_eq!(answer, ActionAnswer::NothingRan(NothingRan::Gone));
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
fn the_record_of_a_failed_action_leaves_out_the_queries_of_the_entry_and_the_reason() {
    let gadget =
        MockGadget::new("gadget-a").with_execute_response(outcome_of(vec![Effect::ShowMessage(
            format!("open URL: {KEY_WITH_TOKEN}"),
        )]));

    let (_, records) = executing(gadget, KEY_WITH_TOKEN, Slot::Primary);

    assert_names_the_entry_without_the_query(&records, "Could not run the entry ");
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

#[test]
fn an_action_hands_the_stamp_of_its_key_press_to_the_gadget() {
    let (fixture, seen, _sink) = stamp_fixture();
    let generation = fixture.host.current.begin(unheard_sink());
    let mut entry = scored_entry("e1", 1);
    entry.actions = Actions::new().primary("Do", "do-it".to_string());
    keep_answer(&fixture.host.current, generation, "stamper", entry);

    fixture
        .host
        .execute(
            &address("stamper", "e1"),
            Slot::Primary,
            Some(stamp_of(7, std::time::Duration::ZERO)),
        )
        .expect("executes");

    assert_eq!(
        *seen.lock().expect("not poisoned"),
        ["execute do-it Some(7)"]
    );
    fixture.host.disable_all();
}
