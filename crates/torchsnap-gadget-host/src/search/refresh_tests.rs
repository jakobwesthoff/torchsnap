// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Mutex;
use torchsnap_gadget_manifest::test_support::gid;

use super::*;
use torchsnap_gadget_runtime::runtime::clock::FakeClock;
use torchsnap_gadget_runtime::runtime::lane::TimerCancel;

fn rows_of(id: &str) -> ResultSource {
    ResultSource::Gadget { id: gid(id) }
}

type TimerJob = Box<dyn FnOnce() + Send>;

/// Timers the test fires by hand.
#[derive(Default)]
struct ManualTimers {
    jobs: Mutex<Vec<(Duration, TimerJob)>>,
}

impl Timers for ManualTimers {
    fn after(&self, delay: Duration, job: Box<dyn FnOnce() + Send>) -> TimerCancel {
        self.jobs.lock().expect("not poisoned").push((delay, job));
        TimerCancel::none()
    }
}

impl ManualTimers {
    fn delays(&self) -> Vec<Duration> {
        self.jobs
            .lock()
            .expect("not poisoned")
            .iter()
            .map(|(delay, _)| *delay)
            .collect()
    }

    fn fire_all(&self) {
        let jobs: Vec<_> = self.jobs.lock().expect("not poisoned").drain(..).collect();
        for (_, job) in jobs {
            job();
        }
    }
}

struct Rig {
    gate: Arc<RefreshGate>,
    clock: Arc<FakeClock>,
    timers: Arc<ManualTimers>,
    runs: Arc<Mutex<Vec<ResultSource>>>,
}

fn rig() -> Rig {
    let clock = FakeClock::new();
    let timers = Arc::new(ManualTimers::default());
    let runs = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&runs);
    let gate = RefreshGate::new(
        clock.clone(),
        timers.clone(),
        Arc::new(move |source| recorded.lock().expect("not poisoned").push(source)),
    );
    Rig {
        gate,
        clock,
        timers,
        runs,
    }
}

impl Rig {
    fn runs(&self) -> Vec<String> {
        self.runs
            .lock()
            .expect("not poisoned")
            .iter()
            .map(|source| match source {
                ResultSource::Gadget { id } => id.to_string(),
                ResultSource::Catalog => "catalogs".to_owned(),
            })
            .collect()
    }
}

#[test]
fn the_first_ask_runs_at_once() {
    let rig = rig();

    rig.gate.ask(&rows_of("weather"));

    assert_eq!(rig.runs(), ["weather"]);
    assert!(rig.timers.delays().is_empty());
}

#[test]
fn an_ask_inside_the_window_waits_for_its_end_and_later_asks_fold_into_it() {
    let rig = rig();
    rig.gate.ask(&rows_of("weather"));
    rig.clock.advance(Duration::from_millis(100));

    rig.gate.ask(&rows_of("weather"));
    rig.gate.ask(&rows_of("weather"));

    assert_eq!(rig.runs(), ["weather"], "nothing runs inside the window");
    assert_eq!(
        rig.timers.delays(),
        [Duration::from_millis(150)],
        "one timer, for what is left of the window"
    );

    rig.clock.advance(Duration::from_millis(150));
    rig.timers.fire_all();

    assert_eq!(rig.runs(), ["weather", "weather"], "the two asks ran once");
}

#[test]
fn an_ask_after_the_window_runs_at_once() {
    let rig = rig();
    rig.gate.ask(&rows_of("weather"));
    rig.clock.advance(REFRESH_WINDOW);

    rig.gate.ask(&rows_of("weather"));

    assert_eq!(rig.runs(), ["weather", "weather"]);
}

#[test]
fn gadgets_do_not_share_a_window() {
    let rig = rig();

    rig.gate.ask(&rows_of("weather"));
    rig.gate.ask(&rows_of("stocks"));

    assert_eq!(rig.runs(), ["weather", "stocks"]);
}

#[test]
fn an_ask_while_the_gadget_answers_a_keystroke_runs_after_the_answer() {
    let rig = rig();
    let keystroke = rig.gate.keystroke(&rows_of("weather"));

    rig.gate.ask(&rows_of("weather"));
    assert!(rig.runs().is_empty(), "not while the keystroke search runs");

    drop(keystroke);
    assert_eq!(rig.runs(), ["weather"]);
}

#[test]
fn a_held_ask_that_meets_an_open_window_after_the_keystroke_waits_for_the_window() {
    let rig = rig();
    rig.gate.ask(&rows_of("weather"));
    rig.clock.advance(Duration::from_millis(50));
    let keystroke = rig.gate.keystroke(&rows_of("weather"));
    rig.gate.ask(&rows_of("weather"));

    drop(keystroke);

    assert_eq!(rig.runs(), ["weather"]);
    assert_eq!(rig.timers.delays(), [Duration::from_millis(200)]);
    rig.clock.advance(Duration::from_millis(200));
    rig.timers.fire_all();
    assert_eq!(rig.runs(), ["weather", "weather"]);
}

#[test]
fn a_window_that_ends_during_a_keystroke_search_waits_for_the_search() {
    let rig = rig();
    rig.gate.ask(&rows_of("weather"));
    rig.clock.advance(Duration::from_millis(100));
    rig.gate.ask(&rows_of("weather"));
    let keystroke = rig.gate.keystroke(&rows_of("weather"));
    rig.clock.advance(Duration::from_millis(150));

    rig.timers.fire_all();
    assert_eq!(rig.runs(), ["weather"], "the keystroke search still runs");

    drop(keystroke);
    assert_eq!(rig.runs(), ["weather", "weather"]);
}

#[test]
fn a_keystroke_search_without_an_ask_runs_nothing() {
    let rig = rig();

    drop(rig.gate.keystroke(&rows_of("weather")));

    assert!(rig.runs().is_empty());
}

/// A timer that outlives its gadget's state finds nothing to run.
#[test]
fn a_window_that_ends_for_an_unknown_gadget_runs_nothing() {
    let rig = rig();

    rig.gate.window_ended(&rows_of("nobody"));

    assert!(rig.runs().is_empty());
    assert!(rig.timers.delays().is_empty());
    assert!(rig.gate.lock().is_empty(), "no state was made for it");
}

/// The guard of a gadget without state ends without a run and without
/// counting a search down below zero.
#[test]
fn a_keystroke_guard_of_an_unknown_gadget_ends_quietly() {
    let rig = rig();

    drop(KeystrokeSearch {
        gate: Arc::clone(&rig.gate),
        source: rows_of("nobody"),
    });

    assert!(rig.runs().is_empty());
    assert!(rig.gate.lock().is_empty(), "no state was made for it");
}

fn a_sink() -> Arc<dyn ResultSink> {
    Arc::new(|_message| Ok(()))
}

/// What the answer of an older search says about a gadget is no part
/// of the search on screen.
#[test]
fn an_answer_of_another_search_is_not_recorded() {
    let hub = RefreshHub::new();
    let store = crate::search::EntryStore::new();
    let older = store.begin_search();
    let newer = store.begin_search();
    hub.begin(newer, a_sink());

    hub.record(older, &rows_of("weather"), "paris", None);
    assert!(hub.ticket(&rows_of("weather")).is_none());

    hub.record(newer, &rows_of("weather"), "paris", Some("w"));
    let (_, searched) = hub
        .ticket(&rows_of("weather"))
        .expect("the current search counts");
    assert_eq!(
        searched,
        Searched {
            query: "paris".to_owned(),
            prefix: Some("w".to_owned()),
        }
    );
}

/// Without a search on screen, an answer has nothing to belong to.
#[test]
fn an_answer_without_a_search_on_screen_is_not_recorded() {
    let hub = RefreshHub::new();
    let generation = crate::search::EntryStore::new().begin_search();

    hub.record(generation, &rows_of("weather"), "paris", None);

    assert!(hub.ticket(&rows_of("weather")).is_none());
}

/// A gadget's refresh that has no host to run through, because none
/// was bound or it is gone, uses up its window and runs nothing.
#[test]
fn a_refresh_without_a_live_host_is_dropped() {
    let unbound = RefreshHub::new();
    unbound.ask(&rows_of("weather"));
    let gone = RefreshHub::new();
    gone.bind(Weak::new());
    gone.ask(&rows_of("weather"));

    for hub in [&unbound, &gone] {
        let sources = hub.gate.lock();
        let state = &sources[&rows_of("weather")];
        assert!(state.last_run.is_some(), "the ask took its run");
        assert!(!state.held, "the ask is not held for later");
    }
}

mod through_a_host {
    use crate::search;
    use crate::test_support::host_fixture::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use torchsnap_gadget_manifest::test_support::gid;
    use torchsnap_gadget_manifest::{EntryRef, ItemId};
    use torchsnap_gadget_services::host_api::commands::types::{
        ActionAnswer, Effect, ResultSource, SearchMessage,
    };
    use torchsnap_gadget_services::host_api::gadget_contract::Gadget;
    use torchsnap_gadget_services::host_api::host::testing::RecordingHost;
    use torchsnap_gadget_services::host_api::sinks::ResultSink;
    use torchsnap_ui_kit::Slot;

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
    fn refreshing_host_whose_gadget(
        query: &str,
        prepare: impl FnOnce(&RefreshGadget),
    ) -> RefreshRig {
        let mut fixture = fixture();
        let (gadget, sink_slot) = RefreshGadget::new();
        prepare(&gadget);
        fixture.add_gadget_keeping_sink(Arc::clone(&gadget) as Arc<dyn Gadget>, &sink_slot);
        let services = Arc::clone(&fixture.services);
        fixture.host.initialize();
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
        fixture.add_gadget_keeping_sink(Arc::clone(&gadget) as Arc<dyn Gadget>, &sink_slot);
        fixture.host.initialize();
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
        let (host, _gadget, _sink_slot, _sink, received, arrived, _) = refreshing_host("r:weather");
        arrived.try_iter().for_each(drop);
        let answer = host
            .effects()
            .answer_action(&gid("refresher"), outcome_of(vec![Effect::RerunQuery]));

        assert_eq!(
            answer,
            ActionAnswer::KeepOpen,
            "the launcher has nothing to do"
        );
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
        let (host, _gadget, _sink_slot, _sink, received, arrived, _) = refreshing_host("r:weather");
        arrived.try_iter().for_each(drop);

        host.effects()
            .run_shortcut(&gid("refresher"), outcome_of(vec![Effect::RerunQuery]));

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
    fn wait_for_catalogs(
        received: &Received,
        arrived: &std::sync::mpsc::Receiver<()>,
        count: usize,
    ) {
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
            let (host, _gadget, _, _sink, received, _arrived, _services) =
                host_with_a_catalog(query);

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
        fixture.add_gadget_keeping_sink(Arc::clone(&gadget) as Arc<dyn Gadget>, &sink_slot);
        fixture.host.initialize();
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
        let (host, gadget, _, _sink, received, _arrived, _services) =
            host_with_a_catalog("weather");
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
            arrived.recv_timeout(search::REFRESH_WINDOW * 2).is_err(),
            "no third run: {:?}",
            titles(&received)
        );
    }
}
