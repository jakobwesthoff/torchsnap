// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::search::run::process_gadget_response;
use crate::test_support::host_fixture::*;
use crate::test_support::mock_gadget::MockGadget;
use crate::test_support::mock_gadget::{rows_only, scored_entry};
use crate::{GadgetHost, Route};
use std::sync::{Arc, LazyLock, Mutex};
use torchsnap_base::console::Collector;
use torchsnap_gadget_manifest::test_support::entry as address;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_manifest::{GadgetId, ItemId};
use torchsnap_gadget_services::host_api::commands::types::{
    ActionAnswer, ActionOutcome, CatalogEntry, Effect, GadgetResponse, InlineAnswer, InlineOffer,
    NothingRan, SearchMessage,
};
use torchsnap_gadget_services::host_api::gadget_contract::Gadget;
use torchsnap_gadget_services::host_api::search_order::SearchOrder;
use torchsnap_gadget_services::host_api::sinks::ResultSink;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_ui_kit::{Actions, Slot};

// =======================================================
// process_gadget_response() tests
// =======================================================

#[test]
fn results_response_extracts_entries() {
    let response = rows_only(vec![scored_entry("a", 100), scored_entry("b", 50)]);
    let entries = process_gadget_response(response, &gid("test-gadget"));
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].inner.id, "a");
    assert_eq!(entries[1].inner.id, "b");
    assert_eq!(entries[0].source, "test-gadget");
}

#[test]
fn empty_results_yields_empty_entries() {
    let response = rows_only(vec![]);
    let entries = process_gadget_response(response, &gid("p"));
    assert!(entries.is_empty());
}

#[test]
fn source_id_propagated_to_entries() {
    let response = rows_only(vec![scored_entry("x", 1)]);
    let entries = process_gadget_response(response, &gid("my-gadget"));
    assert_eq!(entries[0].source, "my-gadget");
}

/// A host with one running gadget `notes` that answers every search with
/// a row, and the gadget.
fn host_with_a_notes_gadget(gadget: MockGadget) -> (Fixture, Arc<MockGadget>) {
    let mut fixture = fixture();
    let gadget = Arc::new(gadget.with_search_response(rows_only(vec![scored_entry("row", 100)])));
    fixture.add_gadget(Arc::clone(&gadget) as Arc<dyn Gadget>);
    fixture.host.initialize();
    fixture.host.slots[0].mark_running();
    (fixture, gadget)
}

// =========================================================
// A gadget that panics while it is searched
// =========================================================

/// A started host over `gadgets`, all running, with the collector its
/// console writes to.
fn running_host(gadgets: Vec<MockGadget>) -> (Fixture, Collector) {
    let mut fixture = fixture();
    let collector = Collector::new(true);
    fixture.host.set_console(collector.log());
    for gadget in gadgets {
        fixture.add_gadget(Arc::new(gadget));
    }
    fixture.host.initialize();
    for slot in &fixture.host.slots {
        slot.mark_running();
    }
    (fixture, collector)
}

/// The gadget and message of every error record about a search.
fn search_errors(collector: &Collector) -> Vec<(Option<String>, String)> {
    collector
        .records()
        .into_iter()
        .filter(|record| {
            record.target == "gadget.search"
                && record.level == torchsnap_base::console::Level::Error
        })
        .map(|record| {
            (
                record.gadget.as_deref().map(str::to_owned),
                record.message.to_string(),
            )
        })
        .collect()
}

fn panic_record(gadget: &str, call: &str) -> (Option<String>, String) {
    (
        Some(gadget.to_owned()),
        format!("Torchsnap panicked in a call of the gadget, {call}(): gadget bug in {call}"),
    )
}

fn answering(id: &str) -> MockGadget {
    MockGadget::new(id).with_search_response(rows_only(vec![scored_entry(id, 100)]))
}

#[test]
fn a_panic_behind_a_prefix_ends_the_search_without_rows() {
    let (fixture, collector) = running_host(vec![
        answering("broken")
            .with_prefixes(&["b "])
            .panicking_from_search(1),
    ]);

    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("b milk", sink));

    assert_eq!(titles(&received), ["results ", "done"]);
    assert_eq!(
        search_errors(&collector),
        [panic_record("broken", "search")]
    );
}

#[test]
fn a_panic_of_one_gadget_keeps_the_rows_of_the_others() {
    let (fixture, collector) = running_host(vec![
        answering("broken")
            .with_inline_permission()
            .panicking_from_search(1),
        answering("sound"),
    ]);

    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("milk", sink));

    assert_eq!(titles(&received), ["results ", "results sound", "done"]);
    assert!(messages_of(&received).contains(&"inline none".to_owned()));
    assert_eq!(
        search_errors(&collector),
        [panic_record("broken", "search")]
    );
}

#[test]
fn a_panic_in_entries_keeps_the_catalog_of_the_others() {
    let catalog_entry = |title: &str| CatalogEntry {
        id: ItemId::new(title),
        title: title.to_owned(),
        subtitle: None,
        icon: None,
        keywords: vec![],
        actions: Actions::new(),
    };
    let (fixture, collector) = running_host(vec![
        MockGadget::new("broken").panicking_in_entries(),
        MockGadget::new("sound").with_catalog_entries(vec![catalog_entry("milk")]),
    ]);

    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("milk", sink));

    assert_eq!(titles(&received), ["results milk", "done"]);
    assert_eq!(
        search_errors(&collector),
        [panic_record("broken", "entries")]
    );
}

#[test]
fn a_panic_in_a_refresh_leaves_the_shown_rows() {
    let (fixture, collector) = running_host(vec![answering("broken").panicking_from_search(2)]);
    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("milk", sink));

    torchsnap_base::runtime::block_on(fixture.host.refresh_run(&gadget_rows("broken")));

    assert_eq!(titles(&received), ["results ", "results broken", "done"]);
    assert_eq!(
        search_errors(&collector),
        [panic_record("broken", "search")]
    );
}

// =========================================================
// What a search answer without rows means
// =========================================================

/// The messages a search sends to the launcher when the one gadget
/// answers `response`.
fn messages_for_answer(response: GadgetResponse) -> Vec<String> {
    let mut fixture = fixture();
    fixture.add_gadget(
        Arc::new(MockGadget::new("answerer").with_search_response(response)) as Arc<dyn Gadget>,
    );
    fixture.host.initialize();
    let host = Arc::new(fixture.host);
    host.refresh.bind(Arc::downgrade(&host));
    host.slots[0].mark_running();
    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(host.search("anything", sink));
    titles(&received)
}

#[test]
fn a_gadget_with_no_rows_tree_sends_no_batch() {
    let messages = messages_for_answer(GadgetResponse {
        inline: None,
        results: None,
    });
    assert_eq!(messages, ["results ", "done"], "the catalog batch and done");
}

#[test]
fn a_gadget_with_an_empty_rows_tree_sends_the_batch_that_evicts() {
    let messages = messages_for_answer(rows_only(vec![]));
    assert_eq!(messages, ["results ", "results ", "done"]);
}

#[test]
fn a_gadget_with_rows_next_to_an_inline_answer_sends_its_rows() {
    let messages = messages_for_answer(GadgetResponse {
        inline: None,
        results: Some(vec![entry_of("a")]),
    });
    assert_eq!(messages, ["results ", "results a", "done"]);
}

// =========================================================
// The order of a gadget's search calls
// =========================================================

/// A gadget that claims `o:` and writes down the order of every search
/// call it gets.
struct OrderRecorder {
    orders: Mutex<Vec<torchsnap_gadget_services::host_api::search_order::SearchOrder>>,
}

impl Gadget for OrderRecorder {
    fn id(&self) -> &GadgetId {
        static ID: LazyLock<GadgetId> = LazyLock::new(|| gid("recorder"));
        &ID
    }

    fn search_prefixes(&self) -> Arc<[String]> {
        Arc::from(["o:".to_owned()])
    }

    fn search(
        &self,
        _query: &str,
        _matched_prefix: Option<&str>,
        order: torchsnap_gadget_services::host_api::search_order::SearchOrder,
    ) -> Option<GadgetResponse> {
        self.orders.lock().expect("not poisoned").push(order);
        Some(rows_only(Vec::new()))
    }

    fn execute(&self, _command: &str, _stamp: Option<UserStamp>) -> anyhow::Result<ActionOutcome> {
        Ok(ActionOutcome::none())
    }
}

#[test]
fn every_search_call_of_the_host_comes_later_in_its_order_than_the_one_before() {
    let recorder = Arc::new(OrderRecorder {
        orders: Mutex::default(),
    });
    let mut fixture = fixture();
    fixture.add_gadget(Arc::clone(&recorder) as Arc<dyn Gadget>);
    fixture.host.initialize();
    let host = Arc::new(fixture.host);
    host.refresh.bind(Arc::downgrade(&host));
    host.slots[0].mark_running();

    let _ = search_messages(&host, "plain");
    torchsnap_base::runtime::block_on(host.refresh_run(&gadget_rows("recorder")));
    let _ = search_messages(&host, "o:prefixed");
    torchsnap_base::runtime::block_on(host.refresh_run(&gadget_rows("recorder")));

    let keys: Vec<_> = recorder
        .orders
        .lock()
        .expect("not poisoned")
        .iter()
        .copied()
        .collect();
    assert_eq!(keys.len(), 4, "{keys:?}");
    assert!(keys.windows(2).all(|pair| pair[0] < pair[1]), "{keys:?}");
    assert_eq!(
        keys[0].generation, keys[1].generation,
        "a refresh belongs to its search"
    );
    assert_eq!(
        keys[2].generation, keys[3].generation,
        "a refresh belongs to its search"
    );
}

// =========================================================
// Who a search asks
// =========================================================

#[test]
fn an_inline_answer_for_a_search_that_is_over_sends_nothing() {
    let fixture = fixture();
    let (older_sink, older, _older_arrived) = collecting_sink();
    let (newer_sink, newer, _newer_arrived) = collecting_sink();
    let generation = fixture.host.current.begin(older_sink);
    fixture.host.current.begin(newer_sink);

    fixture.host.update_inline(
        generation,
        &gid("a"),
        Some(InlineAnswer::Refused("too wide".into())),
        false,
    );
    fixture.host.finish_inline(generation);

    assert!(messages_of(&older).is_empty());
    assert!(messages_of(&newer).is_empty());
}

#[test]
fn a_note_into_a_closed_sink_ends_the_search() {
    let fixture = fixture();
    let sent = Arc::new(Mutex::new(0));
    let counted = Arc::clone(&sent);
    let closed: Arc<dyn ResultSink> = Arc::new(
        move |_message: SearchMessage| -> Result<(), torchsnap_gadget_services::host_api::sinks::SinkClosed> {
            *counted.lock().expect("not poisoned") += 1;
            Err(torchsnap_gadget_services::host_api::sinks::SinkClosed)
        },
    );
    let generation = fixture.host.current.begin(closed);

    fixture.host.update_inline(
        generation,
        &gid("a"),
        Some(InlineAnswer::Refused("too wide".into())),
        false,
    );
    fixture.host.finish_inline(generation);

    assert_eq!(
        *sent.lock().expect("not poisoned"),
        1,
        "nothing is sent to the sink once it was found closed"
    );
}

#[test]
fn a_query_routed_to_a_view_calls_no_search() {
    let mut fixture = fixture();
    let gadget = Arc::new(
        MockGadget::new("notes")
            .with_prefixes(&["vs "])
            .with_views(&[("list", Some("v "))])
            .with_search_response(rows_only(vec![scored_entry("row", 100)])),
    );
    fixture.add_gadget(Arc::clone(&gadget) as Arc<dyn Gadget>);
    fixture.host.initialize();
    fixture.host.slots[0].mark_running();

    assert_eq!(
        fixture.host.route("v milk"),
        Route::View {
            gadget: gid("notes"),
            view: "list".into(),
            prefix: "v ".into(),
        }
    );
    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("v milk", Arc::clone(&sink)));
    assert_eq!(gadget.searches(), 0);
    assert_eq!(titles(&received), ["done"]);

    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("vs milk", sink));
    assert_eq!(gadget.searches(), 1);
    assert_eq!(titles(&received), ["results row", "done"]);
}

#[test]
fn the_root_search_asks_a_gadget_that_says_nothing_about_it() {
    let (fixture, gadget) =
        host_with_a_notes_gadget(MockGadget::new("notes").with_prefixes(&["n "]));

    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("milk", sink));

    assert_eq!(gadget.searches(), 1);
    assert_eq!(titles(&received), ["results ", "results row", "done"]);
}

#[test]
fn the_root_search_leaves_a_gadget_whose_manifest_says_root_false() {
    let (fixture, gadget) = host_with_a_notes_gadget(
        MockGadget::new("notes")
            .with_prefixes(&["n "])
            .leaving_the_root_search(),
    );

    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("milk", sink));

    assert_eq!(
        gadget.searches(),
        0,
        "no call for a keystroke without a prefix"
    );
    assert_eq!(titles(&received), ["results ", "done"]);
}

#[test]
fn a_prefix_still_reaches_a_gadget_that_left_the_root_search() {
    let (fixture, gadget) = host_with_a_notes_gadget(
        MockGadget::new("notes")
            .with_prefixes(&["n "])
            .leaving_the_root_search(),
    );

    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("n milk", sink));

    assert_eq!(gadget.searches(), 1);
    assert_eq!(titles(&received), ["results row", "done"]);
}

#[test]
fn behind_a_prefix_rows_of_equal_score_keep_the_gadgets_order_with_their_frecency_bonus() {
    let mut fixture = fixture();
    let gadget = Arc::new(
        MockGadget::new("notes")
            .with_prefixes(&["n "])
            .with_search_response(rows_only(vec![
                scored_entry("zeta", 0),
                scored_entry("alpha", 0),
                scored_entry("yak", 0),
                scored_entry("beta", 0),
            ])),
    );
    fixture.add_gadget(Arc::clone(&gadget) as Arc<dyn Gadget>);
    fixture.host.initialize();
    fixture.host.slots[0].mark_running();
    // One use each, moments ago, gives both the same bonus.
    fixture.host.frecency.record(&address("notes", "yak"));
    fixture.host.frecency.record(&address("notes", "beta"));

    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("n milk", sink));

    assert_eq!(titles(&received), ["results yak,beta,zeta,alpha", "done"]);
}

#[test]
fn a_gadget_that_left_the_root_search_does_not_hold_back_the_others() {
    let mut fixture = fixture();
    let quiet = Arc::new(
        MockGadget::new("quiet")
            .with_inline_permission()
            .leaving_the_root_search()
            .with_search_response(rows_only(vec![scored_entry("quiet", 100)])),
    );
    let loud = Arc::new(
        MockGadget::new("loud").with_search_response(rows_only(vec![scored_entry("loud", 100)])),
    );
    fixture.add_gadget(Arc::clone(&quiet) as Arc<dyn Gadget>);
    fixture.add_gadget(Arc::clone(&loud) as Arc<dyn Gadget>);
    fixture.host.initialize();
    for slot in &fixture.host.slots {
        slot.mark_running();
    }

    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(fixture.host.search("milk", sink));

    assert_eq!(quiet.searches(), 0);
    assert_eq!(loud.searches(), 1);
    assert!(titles(&received).contains(&"results loud".to_owned()));
    assert!(
        titles(&received).contains(&"done".to_owned()),
        "the search ends although the left-out gadget may offer an inline view"
    );
}

mod records {
    use crate::test_support::host_fixture::*;
    use crate::test_support::mock_gadget::{MockGadget, rows_only, scored_entry};
    use std::sync::Arc;
    use torchsnap_base::console::{Collector, Level};
    use torchsnap_gadget_manifest::test_support::entry as address;
    use torchsnap_gadget_manifest::test_support::gid;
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
            slot.mark_running();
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
        let (fixture, collector) =
            host_of(vec![answering("a", runnable("https://a.test/p?key=1"))]);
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
}

// =========================================================
// A search that a later one overtook
// =========================================================

/// A search as the launcher starts one: at the keystroke, and run whenever
/// the runtime gets to it.
fn start<'host>(
    host: &'host GadgetHost,
    query: &'host str,
    sink: Arc<dyn ResultSink>,
) -> impl std::future::Future<Output = ()> + 'host {
    let search = host.begin_search(sink);
    host.run_search(search, query)
}

/// A gadget that names its one row and its inline view after the query, so
/// the answers of two searches can be told apart. Every action of both closes
/// the launcher.
struct EchoGadget;

impl Gadget for EchoGadget {
    fn id(&self) -> &GadgetId {
        static ID: LazyLock<GadgetId> = LazyLock::new(|| gid("echo"));
        &ID
    }

    fn may_offer_inline(&self) -> bool {
        true
    }

    fn search(
        &self,
        query: &str,
        _matched_prefix: Option<&str>,
        _order: SearchOrder,
    ) -> Option<GadgetResponse> {
        let inline = InlineOffer {
            owner: gid("echo"),
            key: query.to_owned(),
            title: query.to_owned(),
            score: 1,
            actions: Actions::new().primary("Run", query.to_owned()),
            content: torchsnap_ui_kit::components::horizontal_divider(),
            icons: Default::default(),
            markdown: Default::default(),
            images: Default::default(),
        };
        Some(GadgetResponse {
            inline: Some(InlineAnswer::Offer(Box::new(inline))),
            results: Some(vec![entry_of(query)]),
        })
    }

    fn execute(&self, _command: &str, _stamp: Option<UserStamp>) -> anyhow::Result<ActionOutcome> {
        Ok(outcome_of(vec![Effect::Dismiss]))
    }
}

/// The runtime decides which of two searches it drives first. The one
/// started later is the one the launcher shows, so its rows and its inline
/// view must run.
#[test]
fn a_search_started_later_stays_on_screen_when_the_earlier_one_runs_after_it() {
    let mut fixture = fixture();
    fixture.add_gadget(Arc::new(EchoGadget));
    fixture.host.initialize();
    fixture.host.slots[0].mark_running();
    let host = &fixture.host;
    let (earlier_sink, _earlier_received, _earlier_arrived) = collecting_sink();
    let (later_sink, later_received, _later_arrived) = collecting_sink();

    let earlier = start(host, "mil", earlier_sink);
    let later = start(host, "milk", later_sink);
    torchsnap_base::runtime::block_on(later);
    torchsnap_base::runtime::block_on(earlier);

    assert_eq!(
        host.execute(&address("echo", "milk"), Slot::Primary, None)
            .expect("executes"),
        ActionAnswer::Dismiss,
        "the row of the later search runs"
    );
    let serial = last_inline_serial_of(&later_received);
    assert_eq!(
        host.execute_inline(&gid("echo"), "milk", serial, Slot::Primary, None)
            .expect("executes"),
        ActionAnswer::Dismiss,
        "the inline view of the later search runs"
    );
}

/// The serial of the inline view a search sent last.
fn last_inline_serial_of(received: &Received) -> u64 {
    received
        .lock()
        .expect("not poisoned")
        .iter()
        .rev()
        .find_map(|message| match message {
            SearchMessage::Inline(Some(view)) => Some(view.serial),
            _ => None,
        })
        .expect("the search sent an inline view")
}

/// A host whose one gadget is an [`EchoGadget`], shared and running.
fn echo_host() -> TestHost {
    let mut fixture = fixture();
    fixture.add_gadget(Arc::new(EchoGadget));
    fixture.host.initialize();
    let host = Arc::new(fixture.host);
    host.refresh.bind(Arc::downgrade(&host));
    host.slots[0].mark_running();
    host.slots[0].note_start();
    TestHost {
        host,
        dir: fixture.dir,
    }
}

/// The catalog batch goes out before the gadgets are asked, so the sink of
/// the earlier search begins the later one while the earlier one runs.
#[test]
fn a_search_overtaken_while_it_runs_leaves_nothing_on_the_later_ones_screen() {
    let host = echo_host();
    let (later_sink, later_received, _later_arrived) = collecting_sink();
    let later = Arc::new(Mutex::new(None));
    let received: Received = Arc::default();
    let earlier_sink: Arc<dyn ResultSink> = {
        let (kept, begun) = (Arc::clone(&received), Arc::clone(&later));
        let host = Arc::downgrade(&host.host);
        Arc::new(move |message: SearchMessage| {
            let first = kept.lock().expect("not poisoned").is_empty();
            kept.lock().expect("not poisoned").push(message);
            if first && let Some(host) = host.upgrade() {
                *begun.lock().expect("not poisoned") =
                    Some(host.begin_search(Arc::clone(&later_sink)));
            }
            Ok(())
        })
    };

    torchsnap_base::runtime::block_on(host.search("mil", earlier_sink));

    assert_eq!(
        host.execute(&address("echo", "mil"), Slot::Primary, None)
            .expect("executes"),
        ActionAnswer::NothingRan(NothingRan::Gone),
        "the row of the overtaken search is not kept"
    );
    assert_eq!(
        messages_of(&received),
        ["results ", "results mil", "done"],
        "no inline view of the overtaken search"
    );
    assert!(messages_of(&later_received).is_empty());

    let later = later.lock().expect("not poisoned").take().expect("begun");
    torchsnap_base::runtime::block_on(host.run_search(later, "milk"));
    assert_eq!(
        messages_of(&later_received),
        ["results ", "results milk", "inline echo/milk", "done"]
    );
}

/// Behind a prefix or not, what the overtaken search asked is not what a
/// refresh of the search on screen asks.
#[test]
fn a_refresh_asks_what_the_later_search_asked_when_the_earlier_one_ran_after_it() {
    for (earlier_query, later_query) in [("mil", "milk"), ("o:mil", "o:milk")] {
        let mut fixture = fixture();
        fixture.add_gadget(Arc::new(
            MockGadget::new("echo")
                .with_prefixes(&["o:"])
                .with_search_response(rows_only(vec![entry_of("row")])),
        ));
        fixture.host.initialize();
        fixture.host.slots[0].mark_running();
        let host = &fixture.host;
        let (earlier_sink, earlier_received, _earlier_arrived) = collecting_sink();
        let (later_sink, later_received, _later_arrived) = collecting_sink();

        let earlier = host.begin_search(earlier_sink);
        let later = host.begin_search(later_sink);
        torchsnap_base::runtime::block_on(host.run_search(later, later_query));
        torchsnap_base::runtime::block_on(host.run_search(earlier, earlier_query));
        let sent_to_the_earlier = messages_of(&earlier_received);
        torchsnap_base::runtime::block_on(host.refresh_run(&gadget_rows("echo")));

        let ticket = host
            .current
            .ticket(&gadget_rows("echo"))
            .expect("the later search asked the gadget");
        assert_eq!(ticket.searched.query, "milk", "{later_query}");
        assert_eq!(
            messages_of(&later_received).last().map(String::as_str),
            Some("refreshed echo row"),
            "{later_query}"
        );
        assert_eq!(messages_of(&earlier_received), sent_to_the_earlier);
    }
}

#[test]
fn a_gadget_turned_off_between_the_beginning_and_the_run_of_a_search_is_not_asked() {
    let mut fixture = fixture();
    let gadget = Arc::new(
        MockGadget::new("echo")
            .with_inline_permission()
            .with_search_response(rows_only(vec![entry_of("row")])),
    );
    fixture.add_gadget(Arc::clone(&gadget) as Arc<dyn Gadget>);
    fixture.host.initialize();
    let host = Arc::new(fixture.host);
    host.refresh.bind(Arc::downgrade(&host));
    host.slots[0].mark_running();
    host.slots[0].note_start();
    let (sink, received, _arrived) = collecting_sink();

    let search = host.begin_search(sink);
    host.apply_setting_change("enabled.echo", serde_json::json!(false));
    assert!(
        messages_of(&received).is_empty(),
        "nothing to withdraw before the search ran"
    );
    torchsnap_base::runtime::block_on(host.run_search(search, "milk"));

    assert_eq!(gadget.searches(), 0);
    assert_eq!(messages_of(&received), ["results ", "inline none", "done"]);
}

/// The launcher can drop a search's handle before its task ran.
#[test]
fn a_search_that_ended_before_it_ran_is_neither_refreshed_nor_told_of_an_inline_view() {
    let host = echo_host();
    let (sink, received, _arrived) = collecting_sink();

    let search = host.begin_search(Arc::clone(&sink));
    host.end_search(&sink);
    torchsnap_base::runtime::block_on(host.run_search(search, "milk"));
    torchsnap_base::runtime::block_on(host.refresh_run(&gadget_rows("echo")));

    assert_eq!(messages_of(&received), ["results ", "results milk", "done"]);
}
