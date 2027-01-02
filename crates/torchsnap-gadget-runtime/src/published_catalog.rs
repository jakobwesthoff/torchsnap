// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// A gadget's published catalog
//
// A gadget publishes its always-on entries through the `catalog`
// import whenever they change, and the host matches them against every
// query without calling the gadget. Each instance has a store of its own,
// so the list dies with the instance, and a late publish from an
// instance that is going away reaches only its own, orphaned store.
//
// A list that was taken is announced to the host, which matches the
// catalogs again when a search is on screen.
//
// A publish runs inside a guest call, under that call's time limit, so
// it only validates and converts the tree. Icons are resolved when the
// host first reads the list after a publish, on the thread that matches
// the query: an app icon can mean a LaunchServices lookup and a cache
// write.
// =========================================================

use std::sync::{Arc, RwLock};
use torchsnap_ui_kit::Icon;

use torchsnap_gadget_manifest::ItemId;
use torchsnap_gadget_ui::wire::TreeJson;
use torchsnap_gadget_ui_host::Refusal;
use torchsnap_gadget_ui_host::model::{Caps, validate_catalog};

use torchsnap_base::console::{Level, Log, OpId};
use torchsnap_gadget_services::host_api::commands::types::CatalogEntry;
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;
use torchsnap_gadget_services::host_api::gadget_contract::GadgetEffectSink;

/// A catalog entry as the gadget sent it, its icon not checked yet.
pub type SentEntry = CatalogEntry<Icon>;

/// The target of every record about a gadget's catalog.
const TARGET: &str = "gadget.catalog";

/// The entries a gadget published last, and what the host has read of
/// them.
#[derive(Default)]
struct Published {
    /// Counts the accepted publishes, so a reader can tell whether the
    /// list it resolved is still the current one.
    generation: u64,
    /// The entries as the gadget sent them, icons unresolved.
    raw: Arc<[SentEntry]>,
    /// The list as it was last read.
    resolved: Option<Resolved>,
    /// The generation whose icon warnings were written, so a list that is
    /// resolved again does not repeat them.
    warned: Option<u64>,
}

/// A published list with its icons resolved.
#[derive(Clone)]
struct Resolved {
    /// The publish this list was resolved for.
    generation: u64,
    entries: Arc<[CatalogEntry]>,
    /// Where the entries stand whose icon is missing and may be there at a
    /// later read.
    missing: Arc<[usize]>,
}

/// The catalog of one gadget instance.
pub struct PublishedCatalog {
    state: RwLock<Published>,
    console: Log,
    /// Who hears that the list reads differently.
    sink: Arc<dyn GadgetEffectSink>,
}

/// What the host did with one publish, as the gadget is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishOutcome {
    /// The catalog was taken. A refused one leaves the previous entries.
    pub accepted: bool,
    /// Why the catalog was refused.
    pub reason: Option<String>,
}

/// Turn a published tree into catalog entries. The tree passes the same
/// validator as the rows of a search answer, with the caps of a catalog.
/// An entry's score and highlights are dropped, since the host scores and
/// highlights a catalog entry against each query itself. Icons stay as
/// the gadget sent them.
pub fn catalog_entries_from_tree(tree: &TreeJson) -> Result<Vec<SentEntry>, Refusal> {
    let entries = validate_catalog(tree, &Caps::CATALOG)?
        .into_items()
        .into_iter()
        .map(|item| {
            let item = item.into_parts();
            CatalogEntry {
                id: ItemId::from(item.key),
                title: item.title,
                subtitle: item.subtitle,
                icon: item.icon,
                keywords: item.keywords,
                actions: item.actions,
            }
        })
        .collect();
    Ok(entries)
}

impl PublishedCatalog {
    /// An empty catalog whose records go to `console` and whose changes
    /// `sink` hears of.
    pub fn new(console: Log, sink: Arc<dyn GadgetEffectSink>) -> Self {
        Self {
            state: RwLock::default(),
            console,
            sink,
        }
    }

    /// An empty catalog whose changes nobody hears of.
    #[cfg(test)]
    pub(crate) fn unheard(console: Log) -> Self {
        let links = torchsnap_gadget_services::host_api::gadget_contract::HostLinks::unheard(
            &torchsnap_gadget_manifest::test_support::gid("unheard"),
            console.clone(),
        );
        Self::new(console, links.effects)
    }

    /// Tell the host that the list reads differently now, so it matches the
    /// query on screen again.
    pub fn changed(&self) {
        self.sink.catalog_changed();
    }

    /// Replace the whole list with the entries of `tree`. A tree the
    /// validator refuses leaves the list as it was: one bad publish must
    /// not make every entry of the gadget vanish. `op` is the guest call
    /// the publish came from, for its records. The answer is what the
    /// gadget is told of it.
    pub fn replace(&self, tree: &TreeJson, op: Option<OpId>) -> PublishOutcome {
        let log = self.console.with_op(op);
        match catalog_entries_from_tree(tree) {
            Ok(entries) => {
                let count = entries.len();
                {
                    let mut state = self.state.write().unwrap_or_else(|e| e.into_inner());
                    state.generation += 1;
                    state.raw = Arc::from(entries);
                    state.resolved = None;
                }
                self.changed();
                let noun = if count == 1 { "entry" } else { "entries" };
                torchsnap_base::record!(
                    log,
                    Debug,
                    TARGET,
                    entries = count;
                    "Published {count} catalog {noun}"
                );
                PublishOutcome {
                    accepted: true,
                    reason: None,
                }
            }
            Err(refusal) => {
                log.write(
                    Level::Warn,
                    TARGET,
                    format!("Refused the catalog, so the previous entries stay: {refusal}"),
                    Vec::new(),
                    None,
                );
                PublishOutcome {
                    accepted: false,
                    reason: Some(refusal.to_string()),
                }
            }
        }
    }

    /// The current list with its icons resolved. `resolve` answers one
    /// entry for each it is given, with the warnings about the icons it
    /// dropped, which are written once per published list. The first read
    /// after a publish gives it the whole list. A later one gives it only
    /// the entries whose icon is still missing, see [`is_missing`], so the
    /// host looks again for those alone.
    /// `resolve` runs with no lock held, so a publish inside a guest call
    /// never waits for icon I/O, and a list taken here stays as it is when
    /// a publish follows.
    pub fn snapshot(
        &self,
        resolve: impl FnOnce(&[SentEntry]) -> (Vec<CatalogEntry>, Vec<String>),
    ) -> Arc<[CatalogEntry]> {
        let (generation, raw, kept) = {
            let state = self.state.read().unwrap_or_else(|e| e.into_inner());
            let kept = state
                .resolved
                .as_ref()
                .filter(|kept| kept.generation == state.generation)
                .cloned();
            (state.generation, Arc::clone(&state.raw), kept)
        };
        match kept {
            Some(kept) if kept.missing.is_empty() => kept.entries,
            Some(kept) => self.look_again(kept, &raw, resolve),
            None => self.resolve_all(generation, &raw, resolve),
        }
    }

    fn resolve_all(
        &self,
        generation: u64,
        raw: &[SentEntry],
        resolve: impl FnOnce(&[SentEntry]) -> (Vec<CatalogEntry>, Vec<String>),
    ) -> Arc<[CatalogEntry]> {
        let (entries, warnings) = resolve(raw);
        let missing: Vec<usize> = raw
            .iter()
            .zip(&entries)
            .enumerate()
            .filter(|(_, (sent, read))| is_missing(sent, read))
            .map(|(at, _)| at)
            .collect();
        let resolved = Resolved {
            generation,
            entries: Arc::from(entries),
            missing: Arc::from(missing),
        };
        let entries = Arc::clone(&resolved.entries);

        // A publish that came in meanwhile keeps its newer list
        // unresolved, and the warnings about the older one are dropped
        // with it.
        if self.keep(resolved) {
            for warning in warnings {
                self.console
                    .write(Level::Warn, TARGET, warning, Vec::new(), None);
            }
        }
        entries
    }

    /// Resolve the missing icons of `kept` once more. The list is copied
    /// only when one of them is no longer missing.
    fn look_again(
        &self,
        kept: Resolved,
        raw: &[SentEntry],
        resolve: impl FnOnce(&[SentEntry]) -> (Vec<CatalogEntry>, Vec<String>),
    ) -> Arc<[CatalogEntry]> {
        let sent: Vec<SentEntry> = kept.missing.iter().map(|&at| raw[at].clone()).collect();
        // The warnings of these entries were written when the list was
        // first read.
        let (read, _) = resolve(&sent);
        if sent
            .iter()
            .zip(&read)
            .all(|(sent, read)| is_missing(sent, read))
        {
            return kept.entries;
        }

        let mut entries = kept.entries.to_vec();
        let mut missing = Vec::new();
        for ((&at, sent), read) in kept.missing.iter().zip(&sent).zip(read) {
            if is_missing(sent, &read) {
                missing.push(at);
            }
            entries[at].icon = read.icon;
        }
        let resolved = Resolved {
            generation: kept.generation,
            entries: Arc::from(entries),
            missing: Arc::from(missing),
        };
        let entries = Arc::clone(&resolved.entries);
        self.keep(resolved);
        entries
    }

    /// Keep `resolved` for the next read, unless a publish replaced the
    /// list it was made of. Two readers that resolved one list at once
    /// both store theirs; the next read looks for what either of them
    /// missed. The answer is whether this is the first read of the list
    /// that was kept.
    fn keep(&self, resolved: Resolved) -> bool {
        let mut state = self.state.write().unwrap_or_else(|e| e.into_inner());
        if state.generation != resolved.generation {
            return false;
        }
        let first = state.warned != Some(resolved.generation);
        state.warned = Some(resolved.generation);
        state.resolved = Some(resolved);
        first
    }
}

/// Whether the icon the gadget sent is not there yet and may be at a later
/// read. The icon of an application may not be in the icon cache yet. A
/// glyph stands in for the picture of a launchable until it is drawn, and
/// one the gate dropped stays dropped.
fn is_missing(sent: &SentEntry, read: &CatalogEntry) -> bool {
    match sent.icon {
        Some(Icon::App(_)) => read.icon.is_none(),
        Some(Icon::Launchable(_)) => matches!(read.icon, Some(EntryIcon::Hero(_))),
        _ => false,
    }
}

#[cfg(test)]
#[path = "published_catalog_tests.rs"]
mod tests;
