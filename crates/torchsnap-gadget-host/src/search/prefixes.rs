// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Who owns a prefix and where a query goes.

use crate::GadgetHost;
use crate::lifecycle::GadgetSlot;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_services::host_api::gadget_contract::{Gadget, PrefixClaim};

/// Where a query goes: to every gadget, or behind a prefix to one gadget's
/// `search` or to one of its views.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// No prefix matched: every active gadget is asked.
    Plain,
    /// Behind `prefix`, the gadget's `search` answers alone.
    Search { gadget: GadgetId, prefix: String },
    /// Behind `prefix`, the launcher shows the gadget's view `view`, and
    /// no gadget's `search` runs.
    View {
        gadget: GadgetId,
        view: String,
        prefix: String,
    },
}

/// What a claimed prefix leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PrefixTarget {
    Search,
    View(String),
}

impl GadgetHost {
    /// Where `query` goes: plain, behind a gadget's search prefix, or
    /// behind a view prefix. In memory, no gadget is called.
    pub fn route(&self, query: &str) -> Route {
        route_of(&self.slots, query)
    }

    /// The prefixes the gadget `id` claims while it runs, each with the
    /// gadget that owns it instead when this one lost it. Read by the
    /// Settings gadget pages.
    pub fn prefixes(&self, id: &GadgetId) -> Vec<PrefixClaim> {
        prefix_claims(&self.slots, id)
    }
}

/// The slot whose prefix is the longest match for `query`, the prefix and
/// what it leads to. Disabled gadgets are skipped.
fn best_prefix(slots: &[GadgetSlot], query: &str) -> Option<(usize, String, PrefixTarget)> {
    prefix_owners(slots)
        .into_iter()
        .filter(|(prefix, _)| query.starts_with(prefix.as_str()))
        .max_by_key(|(prefix, _)| prefix.len())
        .map(|(prefix, (owner, target))| (owner, prefix, target))
}

/// Find the gadget whose prefix is the longest match for `query`, whether
/// the prefix leads to its `search` or to one of its views. Returns `None`
/// when no prefix matches.
pub(crate) fn find_prefix_match<'a>(
    slots: &'a [GadgetSlot],
    query: &str,
) -> Option<(&'a Arc<dyn Gadget>, String)> {
    best_prefix(slots, query).map(|(owner, prefix, _)| (&slots[owner].gadget, prefix))
}

/// Where `query` goes.
pub(crate) fn route_of(slots: &[GadgetSlot], query: &str) -> Route {
    match best_prefix(slots, query) {
        None => Route::Plain,
        Some((owner, prefix, PrefixTarget::Search)) => Route::Search {
            gadget: slots[owner].gadget.id().clone(),
            prefix,
        },
        Some((owner, prefix, PrefixTarget::View(view))) => Route::View {
            gadget: slots[owner].gadget.id().clone(),
            view,
            prefix,
        },
    }
}

/// Every prefix a gadget claims, its search prefixes first, with what each
/// leads to.
fn claimed_prefixes(slot: &GadgetSlot) -> Vec<(String, PrefixTarget)> {
    let search = slot
        .gadget
        .search_prefixes()
        .iter()
        .map(|prefix| (prefix.clone(), PrefixTarget::Search))
        .collect::<Vec<_>>();
    let views = slot.gadget.views();
    let views = views.iter().filter_map(|view| {
        view.prefix
            .clone()
            .map(|prefix| (prefix, PrefixTarget::View(view.name.clone())))
    });
    search.into_iter().chain(views).collect()
}

/// The slot that owns each prefix some active gadget claims, and what the
/// prefix leads to there. Two gadgets can claim the same prefix, as a
/// search prefix or a view prefix alike: a gadget that ships with the app
/// wins, else the one that started first. The loser keeps its other
/// prefixes.
fn prefix_owners(
    slots: &[GadgetSlot],
) -> std::collections::BTreeMap<String, (usize, PrefixTarget)> {
    // Smaller wins: bundled before user, then earlier start, then slot
    // order. A slot whose start has not been noted yet counts as the
    // latest one.
    let rank = |index: usize| {
        let slot = &slots[index];
        let bundled = slot.is_bundled();
        let order = match slot.start_order.load(Ordering::SeqCst) {
            0 => u64::MAX,
            order => order,
        };
        (!bundled, order, index)
    };

    let mut owners: std::collections::BTreeMap<String, (usize, PrefixTarget)> =
        std::collections::BTreeMap::new();
    for (index, slot) in slots.iter().enumerate() {
        if !slot.is_active() {
            continue;
        }
        for (prefix, target) in claimed_prefixes(slot) {
            match owners.get(&prefix) {
                Some(&(owner, _)) if rank(owner) <= rank(index) => {}
                _ => {
                    owners.insert(prefix, (index, target));
                }
            }
        }
    }
    owners
}

/// The prefixes the gadget `id` claims while it runs, its search prefixes
/// first, each with the gadget that owns it instead when this one lost it.
pub(crate) fn prefix_claims(slots: &[GadgetSlot], id: &GadgetId) -> Vec<PrefixClaim> {
    let Some(own) = slots.iter().position(|slot| slot.gadget.id() == id) else {
        return Vec::new();
    };
    if !slots[own].is_active() {
        return Vec::new();
    }
    let owners = prefix_owners(slots);
    let views = slots[own].gadget.views();
    let title_of = |name: &str| {
        views
            .iter()
            .find(|view| view.name == name)
            .and_then(|view| view.title.clone())
    };
    claimed_prefixes(&slots[own])
        .into_iter()
        .map(|(prefix, target)| PrefixClaim {
            lost_to: owners
                .get(&prefix)
                .filter(|&&(owner, _)| owner != own)
                .map(|&(owner, _)| slots[owner].gadget.id().clone()),
            prefix,
            view_title: match &target {
                PrefixTarget::Search => None,
                PrefixTarget::View(view) => title_of(view),
            },
            view: match target {
                PrefixTarget::Search => None,
                PrefixTarget::View(view) => Some(view),
            },
        })
        .collect()
}

#[cfg(test)]
#[path = "prefixes_tests.rs"]
mod tests;
