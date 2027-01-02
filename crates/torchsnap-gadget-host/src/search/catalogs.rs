// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Matching the catalogs the gadgets published against a query.

use crate::GadgetHost;
use crate::search::run::call_in_search;
use std::sync::Arc;
use torchsnap_base::console::Log;
use torchsnap_gadget_manifest::ItemId;
use torchsnap_gadget_services::host_api::commands::types::{CatalogHit, Hits};
use torchsnap_gadget_services::host_api::frecency::{FrecencyStore, FrecencyTarget};
use torchsnap_gadget_services::host_api::gadget_contract::Gadget;

impl GadgetHost {
    /// The catalog rows of the running gadgets for `query`, matched on the
    /// blocking pool.
    pub(super) async fn match_catalogs(&self, query: &str) -> Hits {
        let gadgets: Vec<Arc<dyn Gadget>> = self
            .slots
            .iter()
            .filter(|s| s.is_active())
            .map(|s| Arc::clone(&s.gadget))
            .collect();
        let frecency = self.frecency.clone();
        let query = query.to_owned();
        let console = self.console.clone();
        torchsnap_base::runtime::spawn_blocking(move || {
            Self::search_catalogs_static(&console, &gadgets, &frecency, &query)
        })
        .await
        .expect("the catalog search task catches a panic in each gadget's call")
    }

    /// Catalog search as a static method so it can run on
    /// `spawn_blocking` without borrowing `&self`.
    ///
    /// Calls `entries()` on every gadget, which answers with the list it
    /// published last, without a call into the guest.
    ///
    /// The entries are matched with `ui::Matcher`, the matcher a gadget
    /// ranks its own rows with, so the scores of both sort together. An
    /// entry's texts are its title and its keywords: each scores on its
    /// own and the best wins; when none holds every word of the query,
    /// the texts joined score once more.
    pub(crate) fn search_catalogs_static(
        console: &Log,
        gadgets: &[Arc<dyn Gadget>],
        frecency: &FrecencyStore,
        query: &str,
    ) -> Hits {
        let matcher = torchsnap_gadget_ui::ui::Matcher::new(query);
        let mut lists = Vec::new();
        let mut ranked: Vec<CatalogHit> = Vec::new();

        for gadget in gadgets {
            // Disabled gadgets are already filtered out by the caller.
            let source = gadget.id().clone();

            // Track where this gadget's hits start so we can
            // apply frecency scores to just this slice afterwards.
            let gadget_start = ranked.len();

            let Some(entries) = call_in_search(console, &source, "entries", || gadget.entries())
            else {
                continue;
            };
            let list = index_u32(lists.len());
            let mut texts: Vec<&str> = Vec::new();

            for (at, entry) in entries.iter().enumerate() {
                texts.clear();
                texts.push(&entry.title);
                texts.extend(entry.keywords.iter().map(String::as_str));
                let Some(score) = matcher.score(&texts) else {
                    continue;
                };
                ranked.push(CatalogHit {
                    list,
                    entry: index_u32(at),
                    score,
                });
            }
            drop(texts);

            // Apply frecency bonuses to this gadget's hits.
            let mut used: Vec<UsedHit<'_>> = ranked[gadget_start..]
                .iter_mut()
                .map(|hit| UsedHit {
                    id: &entries[hit.entry as usize].id,
                    score: &mut hit.score,
                })
                .collect();
            frecency.apply_scores(&source, &mut used);
            drop(used);

            lists.push((source, entries));
        }

        // Sort catalog hits by the composite key of `cmp_sort_key` before
        // they go to the launcher.
        ranked.sort_by(|a, b| {
            let (a_source, a_entries) = &lists[a.list as usize];
            let (b_source, b_entries) = &lists[b.list as usize];
            b.score
                .cmp(&a.score)
                .then_with(|| a_source.cmp(b_source))
                .then_with(|| {
                    a_entries[a.entry as usize]
                        .id
                        .cmp(&b_entries[b.entry as usize].id)
                })
        });

        Hits::matched(matcher, lists, ranked)
    }
}

/// A position in a list of a search, as a [`CatalogHit`] holds it.
fn index_u32(at: usize) -> u32 {
    u32::try_from(at).expect("a catalog holds far fewer entries than a u32 counts")
}

/// A catalog hit as the frecency bonus sees it.
struct UsedHit<'a> {
    id: &'a ItemId,
    score: &'a mut u32,
}

impl FrecencyTarget for UsedHit<'_> {
    fn item_id(&self) -> &ItemId {
        self.id
    }
    fn boost_score(&mut self, bonus: u32) {
        *self.score = self.score.saturating_add(bonus);
    }
}

#[cfg(test)]
#[path = "catalogs_tests.rs"]
mod tests;
