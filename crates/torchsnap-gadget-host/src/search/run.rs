// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The course of one search: who is asked, and what the launcher gets.

use crate::search::RowOrder;
use crate::search::prefixes::{find_prefix_match, route_of};
use crate::{GadgetHost, Route};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use tokio::task::JoinSet;
use torchsnap_base::console::{Level, Log, Operation, urls_without_secrets};
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_services::host_api::commands::types::{
    GadgetResponse, Hits, ResultSource, SearchMessage, SourcedEntry,
};
use torchsnap_gadget_services::host_api::search_order::{SearchGeneration, SearchOrder};
use torchsnap_gadget_services::host_api::sinks::ResultSink;

/// A search that has begun and has yet to run.
#[must_use = "a search that is begun and not run sends the launcher nothing"]
pub struct BegunSearch {
    generation: SearchGeneration,
    sink: Arc<dyn ResultSink>,
}

impl GadgetHost {
    /// Make a new search the one on screen: what the host held about the one
    /// before is forgotten. [`Self::run_search`] does the searching and sends
    /// what it finds to `sink`.
    ///
    /// Call it where the order of the searches is known, on the thread that
    /// takes the keystrokes. A runtime drives the futures it is given in any
    /// order.
    pub fn begin_search(&self, sink: Arc<dyn ResultSink>) -> BegunSearch {
        BegunSearch {
            generation: self.current.begin(Arc::clone(&sink)),
            sink,
        }
    }

    /// Search all gadgets against the given query, streaming
    /// results to the launcher as they become available. A search that a
    /// later one overtook runs to its end, and nothing of it is kept.
    ///
    /// Catalog results are sent first (sync, fast). Query gadgets
    /// are dispatched concurrently on the blocking thread pool and
    /// their results stream to the launcher as each gadget
    /// completes.
    pub async fn run_search(&self, search: BegunSearch, query: &str) {
        let BegunSearch { generation, sink } = search;
        let on_results: &dyn ResultSink = &*sink;

        // Opened here, so its duration is the search's. Nothing is kept
        // while nobody takes a Debug record, as a search runs per keystroke.
        let record = || {
            self.console
                .wants(Level::Debug)
                .then(|| self.console.op("host.search"))
        };

        if query.is_empty() {
            torchsnap_base::best_effort::discard(
                on_results.send(SearchMessage::Done),
                "the receiver may be gone",
            );
            return;
        }

        // =======================================================
        // Prefix routing: longest match wins. Exclusive — only
        // the matched gadget runs, no catalogs, no fan-out.
        // =======================================================

        // A query behind a view prefix belongs to the view the launcher
        // shows; no gadget searches it.
        if matches!(route_of(&self.slots, query), Route::View { .. }) {
            torchsnap_base::best_effort::discard(
                on_results.send(SearchMessage::Done),
                "the receiver may be gone",
            );
            return;
        }

        if let Some((gadget, prefix)) = find_prefix_match(&self.slots, query) {
            // Note: prefix match already checked is_enabled() internally
            let stripped = query[prefix.len()..].to_string();
            let source = gadget.id().clone();
            let prefix_owned = prefix;
            let gadget = Arc::clone(gadget);

            let prefix_for_search = prefix_owned.clone();
            // Held until the search sent `Done`: the gadget's answer is the
            // whole search, so a refresh of it comes after the search ends
            // and cannot overtake its batch or its end.
            let result_source = ResultSource::Gadget { id: source.clone() };
            let keystroke = self.refresh.keystroke(&result_source);
            let searched_text = stripped.clone();
            let order = self.search_order(generation);
            let console = self.console.clone();
            let searched_gadget = source.clone();
            let record = record();
            let response = torchsnap_base::runtime::spawn_blocking(move || {
                call_in_search(&console, &searched_gadget, "search", || {
                    gadget.search(&stripped, Some(&prefix_for_search), order)
                })
            })
            .await
            .expect("the prefix search task catches a panic in the gadget's call")
            .flatten();

            let mut inline = None;
            let entries = match response {
                Some(mut response) => {
                    inline = response.inline.take();
                    self.ranked_rows(generation, &source, response, RowOrder::OfTheGadget)
                }
                None => Arc::new(Hits::answered(Vec::new())),
            };

            let rows = entries.len();
            torchsnap_base::best_effort::discard(
                on_results.send(SearchMessage::SearchResults {
                    source: result_source.clone(),
                    entries,
                }),
                "the receiver may be gone",
            );
            self.update_inline(generation, &source, inline, false);
            self.current.record(
                generation,
                &result_source,
                &searched_text,
                Some(&prefix_owned),
            );
            self.finish_inline(generation);
            torchsnap_base::best_effort::discard(
                on_results.send(SearchMessage::Done),
                "the receiver may be gone",
            );
            drop(keystroke);
            if let Some(record) = record {
                finish_search_record(record, query, Some(&prefix_owned), 1, rows);
            }
            return;
        }

        // =======================================================
        // No prefix: catalog search + concurrent query gadgets.
        // =======================================================

        // Phase 1: catalog search (sync, CPU-bound). Send results
        // to the launcher immediately.
        //
        // Held until the batch is sent: a catalog that changes meanwhile is
        // matched again after it, and not dropped for want of a record.
        let record = record();
        let keystroke = self.refresh.keystroke(&ResultSource::Catalog);
        let catalog_results = Arc::new(self.match_catalogs(query).await);
        let mut rows = catalog_results.len();

        // Always emit — the launcher uses the catalog batch as
        // the canonical "new generation, recompute" signal, so
        // an empty catalog must still cross the wire.
        self.current.insert(
            generation,
            ResultSource::Catalog,
            Arc::clone(&catalog_results),
        );
        torchsnap_base::best_effort::discard(
            on_results.send(SearchMessage::SearchResults {
                source: ResultSource::Catalog,
                entries: catalog_results,
            }),
            "the receiver may be gone",
        );
        self.current
            .record(generation, &ResultSource::Catalog, query, None);
        drop(keystroke);

        // Phase 2: query gadgets — spawn concurrently, deliver
        // results to the launcher as each gadget completes.
        let mut join_set = JoinSet::new();
        // Each gadget is held out of refreshing until its batch is sent.
        let mut keystrokes = HashMap::new();
        // Only these gadgets can offer an inline view, so the launcher
        // hears that none comes once they answered, not once the slowest
        // gadget did.
        let mut inline_pending = 0usize;

        for slot in &self.slots {
            // A gadget that answers only through its prefixes and views
            // takes no part in the search without a prefix: it gets no
            // call, and nothing waits for it.
            if !slot.is_enabled() || !slot.gadget.answers_root_query() {
                continue;
            }

            let source = slot.gadget.id().clone();
            let result_source = ResultSource::Gadget { id: source.clone() };
            keystrokes.insert(source.clone(), self.refresh.keystroke(&result_source));
            let gadget = Arc::clone(&slot.gadget);
            let query = query.to_string();
            let may_offer = gadget.may_offer_inline();
            inline_pending += usize::from(may_offer);

            let order = self.search_order(generation);
            let console = self.console.clone();
            join_set.spawn_blocking(move || {
                let response = call_in_search(&console, &source, "search", || {
                    gadget.search(&query, None, order)
                })
                .flatten();
                (source, may_offer, response)
            });
        }
        if inline_pending == 0 {
            self.finish_inline(generation);
        }

        let asked = join_set.len();

        // Drain the JoinSet — each completed task yields one
        // gadget's results, preserving incremental delivery.
        while let Some(result) = join_set.join_next().await {
            let (source, may_offer, response) =
                result.expect("a query search task catches a panic in the gadget's call");
            // Recorded whatever it answered: a gadget that skipped the search
            // (busy or starting) answers nothing and asks for this search
            // again once it can answer.
            let result_source = ResultSource::Gadget { id: source.clone() };
            self.current.record(generation, &result_source, query, None);

            let Some(mut response) = response else {
                keystrokes.remove(&source);
                if may_offer {
                    self.inline_answered(&mut inline_pending, generation);
                }
                continue;
            };
            let inline = response.inline.take();

            // A gadget with no rows tree takes no part in the list: no
            // batch, so nothing it sent before is evicted or replaced.
            if sends_a_batch(&response) {
                let entries = self.ranked_rows(generation, &source, response, RowOrder::Merged);
                rows += entries.len();

                // Always emit; a gadget going from results to empty
                // relies on this message to evict its prior entries.
                torchsnap_base::best_effort::discard(
                    on_results.send(SearchMessage::SearchResults {
                        source: ResultSource::Gadget { id: source.clone() },
                        entries,
                    }),
                    "the receiver may be gone",
                );
            }
            self.update_inline(generation, &source, inline, false);
            if may_offer {
                self.inline_answered(&mut inline_pending, generation);
            }
            keystrokes.remove(&source);
        }

        self.finish_inline(generation);
        torchsnap_base::best_effort::discard(
            on_results.send(SearchMessage::Done),
            "the receiver may be gone",
        );
        if let Some(record) = record {
            finish_search_record(record, query, None, asked, rows);
        }
    }

    /// Where a search call the host makes now for `generation` stands
    /// among its calls, so a gadget skips the older of two that wait for it.
    pub(super) fn search_order(&self, generation: SearchGeneration) -> SearchOrder {
        SearchOrder {
            generation,
            sequence: self.next_search_sequence.fetch_add(1, Ordering::SeqCst),
        }
    }

    /// The search that owns `sink` is over: its handle was dropped. A
    /// gadget's refresh no longer reaches the sink.
    pub fn end_search(&self, sink: &Arc<dyn ResultSink>) {
        self.current.end(sink);
    }

    /// One more gadget of the fan-out that may offer an inline view
    /// answered. After the last of them, the launcher gets the definitive
    /// word on the inline view, if no other message gave it yet.
    fn inline_answered(&self, pending: &mut usize, generation: SearchGeneration) {
        *pending -= 1;
        if *pending == 0 {
            self.finish_inline(generation);
        }
    }

    /// The rows of one gadget's answer: checked, named after the gadget,
    /// scored with frecency, sorted and kept for a later action.
    pub(super) fn ranked_rows(
        &self,
        generation: SearchGeneration,
        source: &GadgetId,
        response: GadgetResponse,
        order: RowOrder,
    ) -> Arc<Hits> {
        let mut entries = process_gadget_response(response, source);
        self.frecency.apply_scores(source, &mut entries);
        match order {
            RowOrder::OfTheGadget => {
                entries.sort_by_key(|entry| std::cmp::Reverse(entry.inner.score));
            }
            RowOrder::Merged => entries.sort_by(|a, b| a.cmp_sort_key(b)),
        }
        let hits = Arc::new(Hits::answered(entries));
        self.current.insert(
            generation,
            ResultSource::Gadget { id: source.clone() },
            Arc::clone(&hits),
        );
        hits
    }
}

/// Whether an answer carries a batch of rows for the launcher. A gadget
/// that sends no rows tree takes no part in the list: no batch evicts or
/// replaces anything, so on a refresh its rows stay. A rows tree with no
/// items is a batch that evicts.
pub(super) fn sends_a_batch(response: &GadgetResponse) -> bool {
    response.results.is_some()
}

/// Run one call of a search into `gadget`. A panic of it is recorded
/// on the gadget's console and answers `None`: the gadget has no part in
/// this search, and the other gadgets' answers reach the launcher.
pub(super) fn call_in_search<T>(
    console: &Log,
    gadget: &GadgetId,
    call: &str,
    work: impl FnOnce() -> T,
) -> Option<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        torchsnap_base::panics::recovering(work)
    }))
    .map_err(|payload| {
        torchsnap_base::record!(
            console.for_gadget(gadget.as_str()),
            Error,
            "gadget.search", call = call;
            "Torchsnap panicked in a call of the gadget, {call}(): {}",
            torchsnap_base::panics::panic_message(payload.as_ref())
        );
    })
    .ok()
}

/// The rows of a `GadgetResponse`, each tagged with the gadget that
/// answered.
fn process_gadget_response(response: GadgetResponse, source: &GadgetId) -> Vec<SourcedEntry> {
    response
        .results
        .unwrap_or_default()
        .into_iter()
        .map(|r| SourcedEntry::new(source.clone(), r))
        .collect()
}

/// End the one record of a search: what was typed and what came of it.
/// A URL in the typed text is cut as everywhere in a record.
fn finish_search_record(
    record: Operation,
    query: &str,
    prefix: Option<&str>,
    gadgets: usize,
    rows: usize,
) {
    record.field("query", urls_without_secrets(query));
    if let Some(prefix) = prefix {
        record.field("prefix", prefix);
    }
    record.field("gadgets", gadgets);
    record.field("rows", rows);
    let plural = if gadgets == 1 { "" } else { "s" };
    record.finish_at(Level::Debug, format!("Searched {gadgets} gadget{plural}"));
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;
