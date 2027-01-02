// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The records of what a user did: a search and the entry they ran.

use crate::test_support::host_fixture::*;
use crate::test_support::mock_gadget::MockGadget;
use crate::test_support::mock_gadget::rows_only;
use crate::test_support::mock_gadget::scored_entry;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use torchsnap_base::console::{Collector, Level};
use torchsnap_gadget_manifest::test_support::{entry as address, gid};
use torchsnap_gadget_services::host_api::commands::types::ScoredEntry;
use torchsnap_ui_kit::{Actions, Slot};

/// A started host over `gadgets`, all running, with the collector its
/// console writes to.
fn host_of(gadgets: Vec<MockGadget>) -> (Fixture, Collector) {
    let mut fixture = fixture();
    let collector = Collector::new(true);
    fixture.host.set_console(collector.log());
    for gadget in gadgets {
        fixture.add_gadget(Arc::new(gadget));
    }
    fixture.host.initialize();
    for slot in &fixture.host.slots {
        slot.running.store(true, Ordering::SeqCst);
    }
    (fixture, collector)
}

fn runnable(id: &str) -> ScoredEntry {
    let mut row = scored_entry(id, 100);
    row.actions = Actions::new().primary("Run", "run".to_owned());
    row
}

fn answering(id: &str, row: ScoredEntry) -> MockGadget {
    MockGadget::new(id).with_search_response(rows_only(vec![row]))
}

/// The level, message and fields of a record.
type Found = (Level, String, Vec<(String, String)>);

/// Every record of `target` that starts with `start`.
fn records(collector: &Collector, target: &str, start: &str) -> Vec<Found> {
    collector
        .records()
        .iter()
        .filter(|record| record.target == target && record.message.starts_with(start))
        .map(|record| {
            let fields = record
                .fields
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect();
            (record.level, record.message.to_string(), fields)
        })
        .collect()
}

fn fields(of: &[(&str, &str)]) -> Vec<(String, String)> {
    of.iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

#[test]
fn a_search_writes_the_typed_text_and_what_it_found() {
    let (fixture, collector) = host_of(vec![
        answering("a", runnable("a")),
        answering("b", runnable("b")),
    ]);

    let (sink, _received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("milk", sink));

    assert_eq!(
        records(&collector, "host.search", ""),
        [(
            Level::Debug,
            "Searched 2 gadgets".to_owned(),
            fields(&[("query", "milk"), ("gadgets", "2"), ("rows", "2")])
        )]
    );
}

#[test]
fn a_search_behind_a_prefix_names_the_prefix_and_cuts_a_url() {
    let (fixture, collector) = host_of(vec![
        answering("a", runnable("a")).with_prefixes(&["b "]),
        answering("other", runnable("other")),
    ]);

    let (sink, _received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("b https://a.test/?key=1", sink));

    assert_eq!(
        records(&collector, "host.search", ""),
        [(
            Level::Debug,
            "Searched 1 gadget".to_owned(),
            fields(&[
                ("query", "\"b https://a.test/\""),
                ("prefix", "\"b \""),
                ("gadgets", "1"),
                ("rows", "1")
            ])
        )]
    );
}

#[test]
fn an_empty_search_writes_no_record() {
    let (fixture, collector) = host_of(vec![answering("a", runnable("a"))]);

    let (sink, _received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("", sink));

    assert!(records(&collector, "host.search", "").is_empty());
}

#[test]
fn running_an_entry_names_its_title_without_the_query_of_a_url() {
    let (fixture, collector) = host_of(vec![answering("a", runnable("https://a.test/p?key=1"))]);
    let (sink, _received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("a", sink));

    fixture
        .host
        .execute(&address("a", "https://a.test/p?key=1"), Slot::Primary, None)
        .expect("runs");

    assert_eq!(
        records(&collector, "gadget.execute", "Ran "),
        [(
            Level::Debug,
            "Ran the entry https://a.test/p".to_owned(),
            fields(&[("entry", "https://a.test/p"), ("slot", "Primary")])
        )]
    );
    assert_eq!(
        collector
            .records()
            .iter()
            .find(|record| record.message.starts_with("Ran "))
            .and_then(|record| record.gadget.as_deref()),
        Some(gid("a").as_str())
    );
}
