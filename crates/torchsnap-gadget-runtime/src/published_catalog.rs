// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// A gadget's published catalog
//
// A WASM gadget publishes its always-on entries through the `catalog`
// import whenever they change, and the host matches them against every
// query without calling the gadget. Each instance has a store of its own,
// so the list dies with the instance, and a late publish from an
// instance that is going away reaches only its own, orphaned store.
//
// A publish runs inside a guest call, under that call's time limit, so
// it only validates and converts the tree. Icons are resolved when the
// host first reads the list after a publish, on the thread that matches
// the query: an app icon can mean a LaunchServices lookup and a cache
// write.
// =========================================================

use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use torchsnap_gadget_manifest::ItemId;
use torchsnap_gadget_ui::wire::TreeJson;
use torchsnap_gadget_ui_host::Refusal;
use torchsnap_gadget_ui_host::model::{Caps, validate_catalog};

use super::ui_tree::{UiRecordLimiter, entry_actions, entry_icon, repair_record};
use torchsnap_console::{Level, Log, OpId};
use torchsnap_host_api::commands::types::{CatalogEntry, EntryIcon};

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
    raw: Arc<[CatalogEntry]>,
    /// The entries with their icons resolved, and the generation they
    /// were resolved for.
    resolved: Option<(u64, Arc<[CatalogEntry]>)>,
    /// The generation whose icon warnings were written, so a list that is
    /// resolved again does not repeat them.
    warned: Option<u64>,
}

/// The catalog of one gadget instance.
pub struct PublishedCatalog {
    state: RwLock<Published>,
    console: Log,
    /// Keeps the records of refused publishes to one per second: a gadget
    /// can publish many times within one call.
    refusals: Mutex<UiRecordLimiter>,
    /// The same for the repairs of accepted publishes.
    repairs: Mutex<UiRecordLimiter>,
    now: Box<dyn Fn() -> Instant + Send + Sync>,
}

/// What the host did with one publish, as the gadget is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishOutcome {
    /// The catalog was taken. A refused one leaves the previous entries.
    pub accepted: bool,
    /// How many items past the cap of the list were cut.
    pub cut: u32,
    /// Why the catalog was refused.
    pub reason: Option<String>,
}

/// A tree turned into catalog entries, with the line that says what the
/// validator repaired on the way.
#[derive(Debug)]
pub struct ConvertedCatalog {
    pub entries: Vec<CatalogEntry>,
    pub repairs: Option<String>,
    /// How many entries past the row limit the validator cut.
    pub cut: usize,
}

/// Turn a published tree into catalog entries. The tree passes the same
/// validator, with the same caps, as the rows of a search answer. An
/// entry's score and highlights are dropped, since the host scores and
/// highlights a catalog entry against each query itself. Icons stay as
/// the gadget sent them.
pub fn catalog_entries_from_tree(tree: &TreeJson) -> Result<ConvertedCatalog, Refusal> {
    let checked = validate_catalog(tree, &Caps::HOST)?;
    let repairs = repair_record("catalog", &checked);
    let cut = checked.value.cut();
    let entries = checked
        .value
        .into_items()
        .into_iter()
        .map(|item| {
            let item = item.into_parts();
            CatalogEntry {
                id: ItemId::from(item.key),
                title: item.title,
                subtitle: item.subtitle,
                icon: item.icon.and_then(entry_icon),
                keywords: item.keywords,
                actions: entry_actions(item.actions),
            }
        })
        .collect();
    Ok(ConvertedCatalog {
        entries,
        repairs,
        cut,
    })
}

impl PublishedCatalog {
    /// An empty catalog whose records go to `console`.
    pub fn new(console: Log) -> Self {
        Self::with_clock(console, Instant::now)
    }

    /// [`PublishedCatalog::new`] with the clock the record limits read.
    pub fn with_clock(console: Log, now: impl Fn() -> Instant + Send + Sync + 'static) -> Self {
        Self {
            state: RwLock::default(),
            console,
            refusals: Mutex::default(),
            repairs: Mutex::default(),
            now: Box::new(now),
        }
    }

    /// Replace the whole list with the entries of `tree`. A tree the
    /// validator refuses leaves the list as it was: one bad publish must
    /// not make every entry of the gadget vanish. `op` is the guest call
    /// the publish came from, for its records. The answer is what the
    /// gadget is told of it.
    pub fn replace(&self, tree: &TreeJson, op: Option<OpId>) -> PublishOutcome {
        let log = self.console.with_op(op);
        match catalog_entries_from_tree(tree) {
            Ok(converted) => {
                let count = converted.entries.len();
                let cut = converted.cut;
                {
                    let mut state = self.state.write().unwrap_or_else(|e| e.into_inner());
                    state.generation += 1;
                    state.raw = Arc::from(converted.entries);
                    state.resolved = None;
                }
                log.write(
                    Level::Debug,
                    TARGET,
                    format!("published {count} catalog entries"),
                    Vec::new(),
                    None,
                );
                if let Some(repairs) = converted.repairs
                    && self.allowed(&self.repairs)
                {
                    log.write(Level::Warn, TARGET, repairs, Vec::new(), None);
                }
                PublishOutcome {
                    accepted: true,
                    cut: u32::try_from(cut).unwrap_or(u32::MAX),
                    reason: None,
                }
            }
            Err(refusal) => {
                if self.allowed(&self.refusals) {
                    log.write(
                        Level::Warn,
                        TARGET,
                        format!("refused the catalog tree, the previous entries stay: {refusal}"),
                        Vec::new(),
                        None,
                    );
                }
                PublishOutcome {
                    accepted: false,
                    cut: 0,
                    reason: Some(refusal.to_string()),
                }
            }
        }
    }

    fn allowed(&self, limiter: &Mutex<UiRecordLimiter>) -> bool {
        limiter
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .allow((self.now)())
    }

    /// The current list with its icons resolved. `resolve` runs on the
    /// first read after a publish and returns the warnings about the icons
    /// it dropped, which are written once per published list. A list in
    /// which an app icon did not resolve is not kept, so the next read
    /// asks the icon cache again. `resolve` runs with no lock held, so a
    /// publish inside a guest call never waits for icon I/O, and a list
    /// taken here stays as it is when a publish follows.
    pub fn snapshot(
        &self,
        resolve: impl FnOnce(&mut [CatalogEntry]) -> Vec<String>,
    ) -> Arc<[CatalogEntry]> {
        let (generation, raw) = {
            let state = self.state.read().unwrap_or_else(|e| e.into_inner());
            if let Some((generation, resolved)) = &state.resolved
                && *generation == state.generation
            {
                return Arc::clone(resolved);
            }
            (state.generation, Arc::clone(&state.raw))
        };

        let mut entries = raw.to_vec();
        let warnings = resolve(&mut entries);
        let missed_an_app_icon = raw.iter().zip(&entries).any(|(sent, read)| {
            matches!(sent.icon, Some(EntryIcon::AppIcon(_))) && read.icon.is_none()
        });
        let resolved: Arc<[CatalogEntry]> = Arc::from(entries);

        // Two readers that resolved the same list at once both store it;
        // the icon cache gives both the same answer. A publish that came
        // in meanwhile keeps its newer list unresolved, and the warnings
        // about the older one are dropped with it.
        let write_warnings = {
            let mut state = self.state.write().unwrap_or_else(|e| e.into_inner());
            let current = state.generation == generation;
            if current && !missed_an_app_icon {
                state.resolved = Some((generation, Arc::clone(&resolved)));
            }
            let first_warnings = current && state.warned != Some(generation);
            if first_warnings {
                state.warned = Some(generation);
            }
            first_warnings
        };
        if write_warnings {
            for warning in warnings {
                self.console
                    .write(Level::Warn, TARGET, warning, Vec::new(), None);
            }
        }
        resolved
    }
}

#[cfg(test)]
#[path = "published_catalog_tests.rs"]
mod tests;
