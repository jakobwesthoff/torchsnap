// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Searching a gadget again.

use super::super::*;
use super::support::*;
use std::sync::Mutex;
use torchsnap_gadget_manifest::ItemId;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::host_api::host::testing::RecordingHost;

// =========================================================
// Refreshing a gadget's search results
// =========================================================

/// A [`collecting_sink`] that holds the search at its word that no inline
/// view comes, until a refresh arrived or `hold` is over. A search sends
/// that word in its last steps, so a refresh that could overtake the
/// search's `Done` does, every time.
fn sink_that_waits_at_the_inline_word(
    hold: std::time::Duration,
) -> (Arc<dyn ResultSink>, Received, std::sync::mpsc::Receiver<()>) {
    let received: Received = Arc::default();
    let kept = Arc::clone(&received);
    let (arrived_tx, arrived_rx) = std::sync::mpsc::channel();
    let (refreshed_tx, refreshed_rx) = std::sync::mpsc::channel();
    let refreshed_rx = Mutex::new(refreshed_rx);
    let sink: Arc<dyn ResultSink> = Arc::new(
        move |message: SearchMessage| -> Result<(), torchsnap_gadget_services::host_api::sinks::SinkClosed> {
            let refreshed = matches!(message, SearchMessage::Refreshed { .. });
            let no_inline = matches!(message, SearchMessage::Inline(None));
            kept.lock().expect("not poisoned").push(message);
            torchsnap_base::best_effort::discard(
                arrived_tx.send(()),
                "the test may stop listening",
            );
            if refreshed {
                torchsnap_base::best_effort::discard(
                    refreshed_tx.send(()),
                    "the search may have stopped waiting",
                );
            }
            if no_inline {
                // Nothing to do when the hold runs out: it means no refresh
                // came while the search was held.
                torchsnap_base::best_effort::discard(
                    refreshed_rx
                        .lock()
                        .expect("not poisoned")
                        .recv_timeout(hold),
                    "no refresh came while the search was held",
                );
            }
            Ok(())
        },
    );
    (sink, received, arrived_rx)
}

/// The host of [`refreshing_host`], its gadget and the gadget's sink
/// slot, the search's sink, what the sink received, a signal per
/// message and the host services.
type RefreshRig = (
    TestHost,
    Arc<RefreshGadget>,
    SinkSlot,
    Arc<dyn ResultSink>,
    Received,
    std::sync::mpsc::Receiver<()>,
    Arc<RecordingHost>,
);

/// A started host over a [`RefreshGadget`], after a search for `query`.
fn refreshing_host(query: &str) -> RefreshRig {
    refreshing_host_whose_gadget(query, |_| {})
}

/// [`refreshing_host`], with `prepare` run on the gadget before the
/// search.
fn refreshing_host_whose_gadget(query: &str, prepare: impl FnOnce(&RefreshGadget)) -> RefreshRig {
    let mut fixture = fixture();
    let (gadget, sink_slot) = RefreshGadget::new();
    prepare(&gadget);
    fixture.add_gadget(Arc::clone(&gadget) as Arc<dyn Gadget>);
    let services = Arc::clone(&fixture.services);
    fixture.host.initialize_and_start();
    let host = Arc::new(fixture.host);
    host.refresh.bind(Arc::downgrade(&host));
    host.slots[0].running.store(true, Ordering::SeqCst);
    let (sink, received, arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(host.search(query, Arc::clone(&sink)));
    let host = TestHost {
        host,
        dir: fixture.dir,
    };
    (host, gadget, sink_slot, sink, received, arrived, services)
}

#[test]
fn a_refresh_answers_the_prefix_search_again_and_sends_the_new_entries() {
    let (host, gadget, _, _sink, received, _arrived, _services) = refreshing_host("r:weather");
    assert_eq!(titles(&received), ["results answer 1", "done"]);

    torchsnap_base::runtime::block_on(host.refresh_run(&gadget_rows("refresher")));

    assert_eq!(
        titles(&received).last().map(String::as_str),
        Some("refreshed refresher answer 2")
    );
    assert_eq!(
        gadget.asked.lock().expect("not poisoned").last(),
        Some(&("weather".to_owned(), Some("r:".to_owned()))),
        "it asks what the keystroke asked"
    );
}

#[test]
fn a_refresh_after_a_fan_out_search_asks_the_whole_query_without_a_prefix() {
    let (host, gadget, _, _sink, received, _arrived, _services) = refreshing_host("weather");

    torchsnap_base::runtime::block_on(host.refresh_run(&gadget_rows("refresher")));

    assert!(
        titles(&received)
            .iter()
            .any(|line| line == "refreshed refresher answer 2"),
        "{:?}",
        titles(&received)
    );
    assert_eq!(
        gadget.asked.lock().expect("not poisoned").last(),
        Some(&("weather".to_owned(), None))
    );
}

/// A gadget that skipped the keystroke's search (it was busy) answers
/// nothing; the refresh it asks for once its call ended still runs.
#[test]
fn a_gadget_that_answered_nothing_is_searched_again_on_its_refresh() {
    let (host, _gadget, _, _sink, received, _arrived, _services) =
        refreshing_host_whose_gadget("weather", |gadget| gadget.answer_nothing_to(1));
    let before = titles(&received);
    assert!(
        !before.iter().any(|line| line.contains("answer")),
        "{before:?}"
    );

    torchsnap_base::runtime::block_on(host.refresh_run(&gadget_rows("refresher")));

    assert_eq!(
        titles(&received).last().map(String::as_str),
        Some("refreshed refresher answer 2")
    );
}

#[test]
fn a_refresh_that_answers_nothing_again_sends_nothing() {
    let (host, _gadget, _, _sink, received, _arrived, _services) =
        refreshing_host_whose_gadget("weather", |gadget| gadget.answer_nothing_to(2));
    let before = titles(&received);

    torchsnap_base::runtime::block_on(host.refresh_run(&gadget_rows("refresher")));

    assert_eq!(titles(&received), before, "no batch, so nothing is evicted");
}

#[test]
fn a_refresh_of_a_gadget_the_search_did_not_ask_is_dropped() {
    let (host, gadget, _, _sink, received, _arrived, _services) = refreshing_host("r:weather");

    torchsnap_base::runtime::block_on(host.refresh_run(&gadget_rows("somebody-else")));

    assert_eq!(gadget.calls(), 1);
    assert_eq!(titles(&received), ["results answer 1", "done"]);
}

#[test]
fn a_refresh_after_a_newer_search_began_is_dropped() {
    let (host, gadget, _, _sink, received, _arrived, _services) = refreshing_host("r:weather");
    host.entry_store.begin_search();

    torchsnap_base::runtime::block_on(host.refresh_run(&gadget_rows("refresher")));

    assert_eq!(gadget.calls(), 1, "the gadget is not even asked");
    assert_eq!(titles(&received), ["results answer 1", "done"]);
}

#[test]
fn a_refresh_whose_search_moved_on_while_the_gadget_answered_is_dropped() {
    let (host, gadget, _, _sink, received, _arrived, _services) = refreshing_host("r:weather");
    let (entered, release) = gadget.hold_next_search();
    let refreshing = {
        let host = Arc::clone(&host);
        std::thread::spawn(move || {
            torchsnap_base::runtime::block_on(host.refresh_run(&gadget_rows("refresher")))
        })
    };
    entered
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the refresh asks the gadget");

    host.entry_store.begin_search();
    release.send(()).expect("the search waits");
    refreshing.join().expect("the refresh ends");

    assert_eq!(titles(&received), ["results answer 1", "done"]);
}

#[test]
fn a_refresh_for_a_gadget_that_is_off_is_dropped() {
    let (host, gadget, _, _sink, received, _arrived, _services) = refreshing_host("r:weather");
    host.slots[0].enabled.store(false, Ordering::SeqCst);

    torchsnap_base::runtime::block_on(host.refresh_run(&gadget_rows("refresher")));

    assert_eq!(gadget.calls(), 1);
    assert_eq!(titles(&received), ["results answer 1", "done"]);
}

#[test]
fn a_refresh_after_the_search_ended_is_dropped() {
    let (host, gadget, _, sink, received, _arrived, _services) = refreshing_host("r:weather");

    host.end_search(&sink);
    torchsnap_base::runtime::block_on(host.refresh_run(&gadget_rows("refresher")));

    assert_eq!(gadget.calls(), 1);
    assert_eq!(titles(&received), ["results answer 1", "done"]);
}

#[test]
fn a_refresh_into_a_closed_sink_ends_the_search() {
    let mut fixture = fixture();
    let (gadget, _sink_slot) = RefreshGadget::new();
    fixture.add_gadget(Arc::clone(&gadget) as Arc<dyn Gadget>);
    let host = Arc::new(fixture.host);
    host.refresh.bind(Arc::downgrade(&host));
    host.slots[0].running.store(true, Ordering::SeqCst);
    let open = Arc::new(AtomicBool::new(true));
    let still_open = Arc::clone(&open);
    let sink: Arc<dyn ResultSink> = Arc::new(
        move |_message: SearchMessage| -> Result<(), torchsnap_gadget_services::host_api::sinks::SinkClosed> {
            if still_open.load(Ordering::SeqCst) {
                Ok(())
            } else {
                Err(torchsnap_gadget_services::host_api::sinks::SinkClosed)
            }
        },
    );
    torchsnap_base::runtime::block_on(host.search("r:weather", sink));
    open.store(false, Ordering::SeqCst);

    torchsnap_base::runtime::block_on(host.refresh_run(&gadget_rows("refresher")));
    torchsnap_base::runtime::block_on(host.refresh_run(&gadget_rows("refresher")));

    assert_eq!(gadget.calls(), 2, "the second refresh finds no search");
}

#[test]
fn a_rerun_query_effect_of_a_background_call_refreshes_and_goes_no_further() {
    let (_host, _gadget, sink_slot, _sink, received, arrived, services) =
        refreshing_host("r:weather");
    arrived.try_iter().for_each(drop);
    let effect_sink = sink_slot
        .lock()
        .expect("not poisoned")
        .clone()
        .expect("the host gave the gadget a sink");

    effect_sink.apply(&gid("refresher"), None, vec![Effect::RerunQuery]);

    arrived
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the refresh arrives");
    assert_eq!(
        titles(&received).last().map(String::as_str),
        Some("refreshed refresher answer 2")
    );
    assert!(
        !services
            .calls()
            .iter()
            .any(|call| call.starts_with("apply_gadget_effects")),
        "{:?}",
        services.calls()
    );
}

#[test]
fn a_refresh_asked_while_the_gadget_answers_a_keystroke_arrives_after_the_keystroke_batch() {
    let mut fixture = fixture();
    let (gadget, sink_slot) = RefreshGadget::new();
    fixture.add_gadget(Arc::clone(&gadget) as Arc<dyn Gadget>);
    fixture.host.initialize_and_start();
    let host = Arc::new(fixture.host);
    host.refresh.bind(Arc::downgrade(&host));
    host.slots[0].running.store(true, Ordering::SeqCst);
    // The refresh starts on a runtime task of its own, so only a held
    // search shows whether it may start before the search sent `Done`.
    let (sink, received, arrived) =
        sink_that_waits_at_the_inline_word(std::time::Duration::from_millis(500));
    let (entered, release) = gadget.hold_next_search();
    let searching = {
        let host = Arc::clone(&host);
        let sink = Arc::clone(&sink);
        std::thread::spawn(move || {
            torchsnap_base::runtime::block_on(host.search("r:weather", sink))
        })
    };
    entered
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the keystroke search started");
    let effect_sink = sink_slot
        .lock()
        .expect("not poisoned")
        .clone()
        .expect("the host gave the gadget a sink");

    effect_sink.apply(&gid("refresher"), None, vec![Effect::RerunQuery]);
    release.send(()).expect("the search waits");
    searching.join().expect("the search ends");
    while titles(&received).len() < 3 {
        arrived
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the refresh arrives");
    }

    assert_eq!(
        titles(&received),
        ["results answer 1", "done", "refreshed refresher answer 2"]
    );
}

#[test]
fn an_action_that_asks_for_a_refresh_refreshes() {
    let (host, _gadget, _sink_slot, _sink, received, arrived, services) =
        refreshing_host("r:weather");
    arrived.try_iter().for_each(drop);
    host.slots[0].gadget.set_effect_sink(Arc::new(ServicesSink {
        services: Arc::clone(&services) as Arc<dyn HostServices>,
        status: Arc::clone(&host.status),
        refresh: Arc::clone(&host.refresh),
        console: host.console().clone(),
    }));

    let leftover = apply_effects(
        &*services,
        &host.status,
        &host.refresh,
        &Collector::new(false).log(),
        &gid("refresher"),
        EntryPoint::Result,
        vec![Effect::RerunQuery],
    );

    assert!(leftover.is_empty(), "the launcher has nothing to do");
    arrived
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the refresh arrives");
    assert_eq!(
        titles(&received).last().map(String::as_str),
        Some("refreshed refresher answer 2")
    );
}

#[test]
fn a_shortcut_that_asks_for_a_refresh_refreshes() {
    let (host, _gadget, _sink_slot, _sink, received, arrived, services) =
        refreshing_host("r:weather");
    arrived.try_iter().for_each(drop);

    let leftover = apply_effects(
        &*services,
        &host.status,
        &host.refresh,
        &Collector::new(false).log(),
        &gid("refresher"),
        EntryPoint::Shortcut,
        vec![Effect::RerunQuery],
    );

    assert!(leftover.is_empty(), "no launcher is open for a shortcut");
    arrived
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the refresh arrives");
    assert_eq!(
        titles(&received).last().map(String::as_str),
        Some("refreshed refresher answer 2")
    );
}

// =========================================================
// A catalog that changed
// =========================================================

/// [`refreshing_host`] whose gadget publishes a catalog of one entry.
fn host_with_a_catalog(query: &str) -> RefreshRig {
    refreshing_host_whose_gadget(query, |gadget| gadget.set_catalog(&["weather now"]))
}

/// Tells the host, as the gadget does, that its catalog reads differently.
fn announce(sink_slot: &SinkSlot) {
    sink_slot
        .lock()
        .expect("not poisoned")
        .as_ref()
        .expect("the host gave the gadget a sink")
        .catalog_changed();
}

/// The batches of the catalogs a refresh sent.
fn refreshed_catalogs(received: &Received) -> Vec<String> {
    titles(received)
        .into_iter()
        .filter(|line| line.starts_with("refreshed catalogs"))
        .collect()
}

/// Waits for the next refresh of the catalogs.
fn wait_for_catalogs(received: &Received, arrived: &std::sync::mpsc::Receiver<()>, count: usize) {
    while refreshed_catalogs(received).len() < count {
        arrived
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the catalogs are matched again");
    }
}

#[test]
fn a_changed_catalog_is_matched_again_for_the_query_on_screen() {
    let (host, gadget, sink_slot, _sink, received, arrived, _services) =
        host_with_a_catalog("weather");

    gadget.set_catalog(&["weather now", "weather later"]);
    announce(&sink_slot);
    wait_for_catalogs(&received, &arrived, 1);

    assert_eq!(
        refreshed_catalogs(&received),
        ["refreshed catalogs weather later,weather now"]
    );
    assert_eq!(
        host.entry_store.command(
            &EntryRef::new(gid("refresher"), ItemId::new("weather later")),
            Slot::Primary
        ),
        Ok("open".to_owned()),
        "a row of the new batch can be run"
    );
}

#[test]
fn a_changed_catalog_is_not_matched_behind_a_prefix_or_for_an_empty_query() {
    for query in ["r:weather", ""] {
        let (host, _gadget, _, _sink, received, _arrived, _services) = host_with_a_catalog(query);

        torchsnap_base::runtime::block_on(host.refresh_run(&ResultSource::Catalog));

        assert!(
            refreshed_catalogs(&received).is_empty(),
            "{query:?}: {:?}",
            titles(&received)
        );
    }
}

#[test]
fn a_changed_catalog_is_not_matched_without_a_search() {
    let mut fixture = fixture();
    let (gadget, sink_slot) = RefreshGadget::new();
    gadget.set_catalog(&["weather now"]);
    fixture.add_gadget(Arc::clone(&gadget) as Arc<dyn Gadget>);
    fixture.host.initialize_and_start();
    let host = Arc::new(fixture.host);
    let (console_sink, received, _arrived) = collecting_sink();
    host.refresh.bind(Arc::downgrade(&host));
    host.slots[0].running.store(true, Ordering::SeqCst);

    announce(&sink_slot);
    torchsnap_base::runtime::block_on(host.refresh_run(&ResultSource::Catalog));
    host.end_search(&console_sink);

    assert!(titles(&received).is_empty());
}

/// A publish while the keystroke's catalog match runs has no record to go
/// by yet. It is held until the batch is sent.
#[test]
fn a_catalog_that_changes_during_its_match_is_matched_again_after_the_batch() {
    let (host, gadget, sink_slot, sink, received, arrived, _services) =
        host_with_a_catalog("other");
    received.lock().expect("not poisoned").clear();
    let (entered, release) = gadget.hold_next_catalog_read();
    let searching = {
        let host = Arc::clone(&host.host);
        std::thread::spawn(move || {
            torchsnap_base::runtime::block_on(host.search("weather", sink));
        })
    };
    entered
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the search reads the catalog");

    gadget.set_catalog(&["weather later"]);
    announce(&sink_slot);
    release.send(()).expect("the read waits");
    searching.join().expect("the search ends");
    wait_for_catalogs(&received, &arrived, 1);

    let lines = titles(&received);
    let catalog_lines: Vec<&str> = lines
        .iter()
        .filter(|line| *line == "results weather now" || line.starts_with("refreshed catalogs"))
        .map(String::as_str)
        .collect();
    assert_eq!(
        catalog_lines,
        ["results weather now", "refreshed catalogs weather later"]
    );
}

#[test]
fn a_catalog_match_the_search_moved_on_from_sends_nothing() {
    let (host, gadget, _, _sink, received, _arrived, _services) = host_with_a_catalog("weather");
    let (entered, release) = gadget.hold_next_catalog_read();
    let refreshing = {
        let host = Arc::clone(&host.host);
        std::thread::spawn(move || {
            torchsnap_base::runtime::block_on(host.refresh_run(&ResultSource::Catalog));
        })
    };
    entered
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the refresh reads the catalog");

    host.entry_store.begin_search();
    release.send(()).expect("the read waits");
    refreshing.join().expect("the refresh ends");

    assert!(refreshed_catalogs(&received).is_empty());
}

#[test]
fn catalogs_that_change_in_quick_succession_are_matched_twice() {
    let (_host, _gadget, sink_slot, _sink, received, arrived, _services) =
        host_with_a_catalog("weather");

    for _ in 0..5 {
        announce(&sink_slot);
    }
    wait_for_catalogs(&received, &arrived, 2);

    assert!(
        arrived
            .recv_timeout(search_refresh::REFRESH_WINDOW * 2)
            .is_err(),
        "no third run: {:?}",
        titles(&received)
    );
}
