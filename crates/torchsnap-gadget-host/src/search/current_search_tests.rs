// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::test_support::mock_gadget::{keep_answer, scored_entry, unheard_sink};
use std::sync::atomic::AtomicUsize;
use torchsnap_gadget_manifest::test_support::{entry as address, gid};
use torchsnap_gadget_services::host_api::commands::types::{InlineOffer, ScoredEntry};
use torchsnap_gadget_services::host_api::sinks::SinkClosed;
use torchsnap_ui_kit::Actions;
use torchsnap_ui_kit::components::horizontal_divider;

/// A row whose primary action runs `command`.
fn row(id: &str, command: &str) -> ScoredEntry {
    ScoredEntry {
        actions: Actions::new().primary("Open", command.to_owned()),
        ..scored_entry(id, 1)
    }
}

/// The command of the primary action of the row, if the search holds it.
fn run(current: &CurrentSearch, gadget: &str, id: &str) -> Option<String> {
    current.command(&address(gadget, id), Slot::Primary).ok()
}

/// Puts the inline view `(calc, answer, serial)` on the screen of the search
/// of `generation`. Its primary action runs `command`.
fn show(current: &CurrentSearch, generation: SearchGeneration, serial: u64, command: &str) {
    let offer = InlineOffer {
        owner: gid("calc"),
        key: "answer".to_owned(),
        title: "answer".to_owned(),
        score: 1,
        actions: Actions::new().primary("Do", command.to_owned()),
        content: horizontal_divider(),
        icons: Default::default(),
        markdown: Default::default(),
        images: Default::default(),
    };
    current.of(generation, |on_screen| {
        on_screen.inline.shown = Some((serial, Arc::new(offer)));
    });
}

fn run_inline(current: &CurrentSearch, serial: u64) -> Result<String, InlineUnresolved> {
    current.inline_command(&gid("calc"), "answer", serial, Slot::Primary)
}

/// A sink that counts the messages it is handed, all of which it refuses
/// when `closed`.
fn counting_sink(closed: bool) -> (Arc<dyn ResultSink>, Arc<AtomicUsize>) {
    let sent = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&sent);
    let sink: Arc<dyn ResultSink> = Arc::new(move |_message: SearchMessage| {
        counted.fetch_add(1, Ordering::SeqCst);
        if closed { Err(SinkClosed) } else { Ok(()) }
    });
    (sink, sent)
}

#[test]
fn a_new_search_forgets_the_rows_of_the_one_before() {
    let current = CurrentSearch::default();
    let generation = current.begin(unheard_sink());
    keep_answer(&current, generation, "gadget-a", row("e1", "e1"));
    assert_eq!(run(&current, "gadget-a", "e1").as_deref(), Some("e1"));

    current.begin(unheard_sink());

    assert!(run(&current, "gadget-a", "e1").is_none());
}

#[test]
fn only_the_search_begun_last_is_current() {
    let current = CurrentSearch::default();
    let first = current.begin(unheard_sink());
    assert!(current.is_current(first));

    let second = current.begin(unheard_sink());

    assert_ne!(first, second);
    assert!(!current.is_current(first));
    assert!(current.is_current(second));
}

#[test]
fn rows_of_an_older_search_are_dropped() {
    let current = CurrentSearch::default();
    let older = current.begin(unheard_sink());
    current.begin(unheard_sink());

    keep_answer(&current, older, "gadget-a", row("e1", "e1"));

    assert!(run(&current, "gadget-a", "e1").is_none());
    assert!(current.of(older, |_| ()).is_none());
}

// Two searches that overlap: the first answers, the second begins, then a slow
// gadget's answer to the first arrives after its answer to the second.
#[test]
fn overlapping_searches_keep_only_the_newer_results() {
    let current = CurrentSearch::default();
    let first = current.begin(unheard_sink());
    keep_answer(&current, first, "catalog", row("old-catalog", "old"));
    let second = current.begin(unheard_sink());
    keep_answer(&current, second, "gadget-a", row("shared", "new"));
    keep_answer(&current, first, "gadget-a", row("shared", "old"));

    assert_eq!(run(&current, "gadget-a", "shared").as_deref(), Some("new"));
    assert!(run(&current, "catalog", "old-catalog").is_none());
}

#[test]
fn a_new_search_and_an_old_generation_drop_the_inline() {
    let current = CurrentSearch::default();
    let older = current.begin(unheard_sink());
    show(&current, older, 7, "copy");
    let newer = current.begin(unheard_sink());
    assert_eq!(run_inline(&current, 7), Err(InlineUnresolved::Stale));

    show(&current, older, 8, "late");
    assert_eq!(
        run_inline(&current, 8),
        Err(InlineUnresolved::Stale),
        "the older search's inline arrived too late"
    );

    show(&current, newer, 9, "now");
    assert_eq!(run_inline(&current, 9), Ok("now".to_owned()));
}

#[test]
fn a_newer_winner_replaces_the_one_on_screen() {
    let current = CurrentSearch::default();
    let generation = current.begin(unheard_sink());
    show(&current, generation, 7, "old");
    show(&current, generation, 8, "new");

    assert_eq!(run_inline(&current, 7), Err(InlineUnresolved::Stale));
    assert_eq!(run_inline(&current, 8), Ok("new".to_owned()));
}

#[test]
fn clearing_the_inline_forgets_it_only_for_its_own_search() {
    let current = CurrentSearch::default();
    let older = current.begin(unheard_sink());
    let newer = current.begin(unheard_sink());
    show(&current, newer, 7, "copy");
    let clear = |generation| {
        current.of(generation, |on_screen| on_screen.inline.shown = None);
    };

    clear(older);
    assert_eq!(
        run_inline(&current, 7),
        Ok("copy".to_owned()),
        "an older search's clear arrives too late"
    );

    clear(newer);
    assert_eq!(run_inline(&current, 7), Err(InlineUnresolved::Stale));
}

#[test]
fn a_row_with_the_inlines_key_is_a_different_entry() {
    let current = CurrentSearch::default();
    let generation = current.begin(unheard_sink());
    keep_answer(&current, generation, "calc", row("answer", "row-command"));
    show(&current, generation, 7, "inline-command");

    assert_eq!(
        run(&current, "calc", "answer").as_deref(),
        Some("row-command")
    );
    assert_eq!(run_inline(&current, 7), Ok("inline-command".to_owned()));
}

#[test]
fn the_title_of_a_row_is_read_while_its_search_is_on_screen() {
    let current = CurrentSearch::default();
    let generation = current.begin(unheard_sink());
    keep_answer(&current, generation, "gadget-a", row("e1", "e1"));

    assert_eq!(
        current.title(&address("gadget-a", "e1")).as_deref(),
        Some("e1")
    );
    current.begin(unheard_sink());
    assert_eq!(current.title(&address("gadget-a", "e1")), None);
}

/// What the answer of an older search says about a source is no part of the
/// search on screen.
#[test]
fn an_answer_of_another_search_is_not_recorded() {
    let current = CurrentSearch::default();
    let weather = ResultSource::Gadget { id: gid("weather") };
    let older = current.begin(unheard_sink());
    let newer = current.begin(unheard_sink());

    current.record(older, &weather, "paris", None);
    assert!(current.ticket(&weather).is_none());

    current.record(newer, &weather, "paris", Some("w"));
    let ticket = current.ticket(&weather).expect("the current search counts");
    assert_eq!(ticket.generation, newer);
    assert_eq!(
        ticket.searched,
        Searched {
            query: "paris".to_owned(),
            prefix: Some("w".to_owned()),
        }
    );
}

/// Without a search on screen, an answer has nothing to belong to, and
/// nothing is run for one.
#[test]
fn before_the_first_search_nothing_is_recorded_or_shown() {
    let current = CurrentSearch::default();

    current.record(
        SearchGeneration::default(),
        &ResultSource::Catalog,
        "paris",
        None,
    );

    assert!(current.ticket(&ResultSource::Catalog).is_none());
    current.while_shown(|_| panic!("no search is shown"));
}

#[test]
fn an_ended_search_keeps_its_rows_and_is_sent_nothing_more() {
    let current = CurrentSearch::default();
    let (sink, sent) = counting_sink(false);
    let generation = current.begin(Arc::clone(&sink));
    current.record(generation, &ResultSource::Catalog, "paris", None);
    keep_answer(&current, generation, "gadget-a", row("e1", "e1"));

    current.end(&sink);

    assert!(current.ticket(&ResultSource::Catalog).is_none());
    current.while_shown(|_| panic!("the search ended"));
    current.of(generation, |on_screen| {
        on_screen.send(SearchMessage::Inline(None));
    });
    assert_eq!(sent.load(Ordering::SeqCst), 0);
    assert_eq!(run(&current, "gadget-a", "e1").as_deref(), Some("e1"));
}

#[test]
fn ending_an_older_search_leaves_the_one_on_screen() {
    let current = CurrentSearch::default();
    let (older, _) = counting_sink(false);
    current.begin(Arc::clone(&older));
    let (newer, sent) = counting_sink(false);
    current.begin(newer);

    current.end(&older);
    current.while_shown(|on_screen| on_screen.send(SearchMessage::Inline(None)));

    assert_eq!(sent.load(Ordering::SeqCst), 1);
}

#[test]
fn a_closed_sink_ends_the_search() {
    let current = CurrentSearch::default();
    let (sink, sent) = counting_sink(true);
    let generation = current.begin(sink);
    current.record(generation, &ResultSource::Catalog, "paris", None);

    for _ in 0..2 {
        current.of(generation, |on_screen| {
            on_screen.send(SearchMessage::Inline(None));
        });
    }

    assert_eq!(sent.load(Ordering::SeqCst), 1);
    assert!(current.ticket(&ResultSource::Catalog).is_none());
}

#[test]
fn every_inline_view_gets_a_serial_of_its_own_across_searches() {
    let current = CurrentSearch::default();
    let first = current.next_inline_serial();
    current.begin(unheard_sink());

    assert!(current.next_inline_serial() > first);
}
