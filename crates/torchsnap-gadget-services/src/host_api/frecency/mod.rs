// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Frecency System
//
// Tracks frequency + recency of user selections to boost
// commonly-used items in search results. Every selection
// records a timestamped event; scores are computed from
// Firefox-style bucketed decay weights.
//
// Architecture:
// - FrecencyStore: central store wrapping SqlStorage, shared
//   via Arc across the gadget host and the app.
// - GadgetFrecency: gadget-scoped wrapper that binds the
//   gadget_id, following the GadgetSettings pattern.
// - FrecencyTarget: trait for types that can receive a score
//   bonus (SourcedEntry, ScoredEntry).
// =========================================================

mod gadget_frecency;
mod schema;

pub use gadget_frecency::GadgetFrecency;

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result};
use torchsnap_base::recurring::{AfterRun, Placement, RecurringRun, RecurringWork};
use torchsnap_base::settings::SettingsStore;
use torchsnap_base::time::now_unix_ms;
use torchsnap_gadget_manifest::{EntryRef, GadgetId, ItemId};

use torchsnap_base::settings::notifier::{SettingsNotifier, SettingsWatch};
use torchsnap_storage::{SqlStorage, SqlValue};

// =========================================================
// Constants
// =========================================================

/// Maximum number of events retained per (gadget_id, item_id).
const MAX_EVENTS_PER_ITEM: i64 = 30;

/// Events older than this are deleted by the age sweep.
const MAX_AGE_MS: i64 = 90 * 24 * 60 * 60 * 1000; // 90 days

/// How often the age sweep repeats while the app runs.
const AGE_SWEEP_INTERVAL: Duration = Duration::from_secs(30 * 60);

/// Maximum items in a single SQL IN clause. Larger sets are
/// chunked into multiple queries.
const MAX_IN_CLAUSE_ITEMS: usize = 500;

// =========================================================
// Decay Buckets
//
// Firefox-style bucketed weights. More recent events
// contribute more to the score.
// =========================================================

const FOUR_HOURS_MS: i64 = 4 * 60 * 60 * 1000;
const ONE_DAY_MS: i64 = 24 * 60 * 60 * 1000;
const ONE_WEEK_MS: i64 = 7 * ONE_DAY_MS;
const ONE_MONTH_MS: i64 = 30 * ONE_DAY_MS;

fn bucket_weight(age_ms: i64) -> u32 {
    if age_ms < FOUR_HOURS_MS {
        100
    } else if age_ms < ONE_DAY_MS {
        70
    } else if age_ms < ONE_WEEK_MS {
        50
    } else if age_ms < ONE_MONTH_MS {
        30
    } else {
        10
    }
}

// =========================================================
// FrecencyTarget — trait for score application
// =========================================================

/// Whether `item_id` is a view's item, stored as `view:<view>:<key>`. The
/// prefix is reserved for them, byte for byte, so a key of the result list
/// never starts with it.
pub fn is_view_item(item_id: &str) -> bool {
    item_id.starts_with("view:")
}

/// Types that can receive a frecency score bonus.
///
/// Implemented by `SourcedEntry` and `ScoredEntry` so that
/// `FrecencyStore::apply_scores` works generically over both.
pub trait FrecencyTarget {
    /// The item ID used to look up the frecency score.
    fn item_id(&self) -> &ItemId;
    /// Add a bonus to this item's search score.
    fn boost_score(&mut self, bonus: u32);
}

// =========================================================
// FrecencyItem — top-N result
// =========================================================

/// A single item with its computed frecency score, returned
/// by `top_items()` for empty-query cases (e.g., emoji picker).
#[derive(Debug, Clone)]
pub struct FrecencyItem {
    pub item_id: ItemId,
    pub score: u32,
}

// =========================================================
// FrecencyStats — admin statistics
// =========================================================

/// Aggregate statistics about stored frecency data. Returned
/// for the settings UI.
#[derive(Debug, Clone)]
pub struct FrecencyStats {
    pub total_events: u64,
    pub unique_items: u64,
    pub events_by_gadget: HashMap<GadgetId, u64>,
    /// Millisecond timestamp of the oldest event, or `None` if
    /// the database is empty.
    pub oldest_event: Option<i64>,
}

// =========================================================
// FrecencyStore
// =========================================================

/// Central frecency tracking store. Thread-safe, shareable
/// via `Arc`. Used by `GadgetHost` directly — gadgets get
/// [`GadgetFrecency`] instead.
pub struct FrecencyStore {
    db: SqlStorage,
    enabled: SettingsWatch<bool>,
    /// The registered age sweep, present after `start_age_sweep`.
    age_sweep: Mutex<Option<RecurringRun>>,
}

impl FrecencyStore {
    /// Open (or create) the frecency database, run migrations,
    /// and perform the startup age sweep.
    pub fn open(
        app_data_dir: &Path,
        notifier: &SettingsNotifier,
        store: &dyn SettingsStore,
    ) -> Result<Self> {
        let db_path = app_data_dir.join("frecency.sqlite3");
        let db = SqlStorage::open(db_path, schema::MIGRATIONS).context("open frecency database")?;

        // Seed the settings watch with the current store value.
        let initial = store
            .get("frecency.enabled")
            .unwrap_or(serde_json::Value::Bool(true));
        let enabled = notifier.watch_with_initial::<bool>("frecency.enabled", initial);

        let frecency = Self {
            db,
            enabled,
            age_sweep: Mutex::new(None),
        };

        // Startup age sweep: delete events older than 90 days.
        frecency.sweep_old_events()?;

        Ok(frecency)
    }

    /// Repeat the age sweep every `AGE_SWEEP_INTERVAL` on the store's slot,
    /// for an app that runs for weeks. The sweep of `open` covers the start.
    /// The job holds the store weakly, so it does not keep it alive.
    pub fn start_age_sweep(self: &Arc<Self>, work: &RecurringWork) {
        let store = Arc::downgrade(self);
        let job = work.register(
            "frecency-age-sweep",
            AGE_SWEEP_INTERVAL,
            Placement::Spread {
                soon_after_start: false,
            },
            move || {
                let Some(store) = store.upgrade() else {
                    return AfterRun::Stop;
                };
                if let Err(error) = store.sweep_old_events() {
                    log::warn!("frecency: sweep the old events: {error:#}");
                }
                AfterRun::Again
            },
        );
        *self
            .age_sweep
            .lock()
            .expect("the sweep lock is never poisoned") = Some(job);
    }

    // -------------------------------------------------------
    // Public API
    // -------------------------------------------------------

    /// Record a selection event for `entry`.
    ///
    /// No-op when frecency is disabled. After inserting, prunes
    /// events beyond the per-item cap.
    ///
    /// **Note for gadget authors:** The host already calls this in
    /// `GadgetHost::execute()`. Gadgets should only call `record()`
    /// directly (via `GadgetFrecency`) for custom UI interactions
    /// that bypass `execute()`.
    pub fn record(&self, entry: &EntryRef) {
        if !self.is_enabled() {
            return;
        }

        let now = now_unix_ms();

        // INSERT OR IGNORE handles the (practically impossible)
        // same-millisecond collision gracefully.
        if let Err(error) = self.db.execute(
            "INSERT OR IGNORE INTO frecency_events (gadget_id, item_id, timestamp) \
             VALUES (?, ?, ?)",
            &[
                SqlValue::from(entry.gadget.as_str()),
                SqlValue::from(entry.item.as_str()),
                SqlValue::from(now),
            ],
        ) {
            log::warn!("frecency: record a usage event: {error:#}");
        }

        // Prune oldest events beyond the per-item cap.
        if let Err(error) = self.db.execute(
            "DELETE FROM frecency_events \
             WHERE gadget_id = ? AND item_id = ? AND timestamp NOT IN (\
                 SELECT timestamp FROM frecency_events \
                 WHERE gadget_id = ? AND item_id = ? \
                 ORDER BY timestamp DESC LIMIT ?\
             )",
            &[
                SqlValue::from(entry.gadget.as_str()),
                SqlValue::from(entry.item.as_str()),
                SqlValue::from(entry.gadget.as_str()),
                SqlValue::from(entry.item.as_str()),
                SqlValue::from(MAX_EVENTS_PER_ITEM),
            ],
        ) {
            log::warn!("frecency: prune the usage events: {error:#}");
        }
    }

    /// Compute the frecency score for a single item.
    /// Returns 0 when disabled or when no events exist.
    // Single-item counterpart to `scores` (the batch form used by
    // `apply_scores` and called from `GadgetHost`); exposed through
    // `GadgetFrecency::score` for native gadgets scoring one item at
    // a time, which has no in-repo caller.
    #[allow(dead_code)]
    pub fn score(&self, entry: &EntryRef) -> u32 {
        if !self.is_enabled() {
            return 0;
        }

        let now = now_unix_ms();
        let timestamps = self
            .db
            .query_map(
                "SELECT timestamp FROM frecency_events \
                 WHERE gadget_id = ? AND item_id = ?",
                &[
                    SqlValue::from(entry.gadget.as_str()),
                    SqlValue::from(entry.item.as_str()),
                ],
                |row| row.get::<i64>(0),
            )
            .unwrap_or_else(|error| {
                log::warn!("frecency: read the events of an item: {error:#}");
                Vec::new()
            });

        compute_score(&timestamps, now)
    }

    /// Batch-compute frecency scores for multiple items.
    ///
    /// Returns a map from item_id to score. Items with no events
    /// are omitted from the map, and so are ids in the prefix of the views:
    /// a result row cannot be a view's item, and its bonus would be the
    /// view item's. Up to 500 ids are asked for by name; for more, one
    /// read of all the gadget's events costs less than asking in parts.
    pub fn scores(&self, gadget_id: &GadgetId, item_ids: &[&ItemId]) -> HashMap<ItemId, u32> {
        let item_ids: Vec<&ItemId> = item_ids
            .iter()
            .copied()
            .filter(|item_id| !is_view_item(item_id.as_str()))
            .collect();
        if !self.is_enabled() || item_ids.is_empty() {
            return HashMap::new();
        }

        let now = now_unix_ms();
        let rows = if item_ids.len() > MAX_IN_CLAUSE_ITEMS {
            let asked: HashSet<&ItemId> = item_ids.iter().copied().collect();
            let mut rows = self.fetch_timestamps(gadget_id, None);
            rows.retain(|item_id, _| asked.contains(item_id));
            rows
        } else {
            self.fetch_timestamps(gadget_id, Some(&item_ids))
        };

        rows.into_iter()
            .map(|(item_id, timestamps)| (item_id, compute_score(&timestamps, now)))
            .filter(|(_, score)| *score > 0)
            .collect()
    }

    /// Batch-fetch frecency scores and apply them as additive
    /// bonuses to a mutable slice of results.
    pub fn apply_scores(&self, gadget_id: &GadgetId, results: &mut [impl FrecencyTarget]) {
        if !self.is_enabled() || results.is_empty() {
            return;
        }

        let ids: Vec<&ItemId> = results.iter().map(|r| r.item_id()).collect();
        let scores = self.scores(gadget_id, &ids);

        for result in results.iter_mut() {
            if let Some(&bonus) = scores.get(result.item_id()) {
                result.boost_score(bonus);
            }
        }
    }

    /// Return the top-N most frequently/recently used items for
    /// a gadget. Used for empty-query cases like the emoji picker.
    ///
    /// Fetches all events for the gadget, groups by item_id,
    /// computes scores, and returns the top N sorted descending.
    ///
    /// `view` picks the items: `None` reads the result list's, the ids
    /// that do not start with `view:`; `Some(name)` reads those of the
    /// view `name`, stored as `view:<name>:<key>`, and returns each by its
    /// `<key>`. The match is byte for byte and runs here, not in SQL,
    /// since `LIKE` ignores case and reads `_` and `%` as patterns. The
    /// limit counts after the filter.
    pub fn top_items(
        &self,
        gadget_id: &GadgetId,
        view: Option<&str>,
        limit: usize,
    ) -> Vec<FrecencyItem> {
        if !self.is_enabled() {
            return Vec::new();
        }

        let now = now_unix_ms();

        let rows = self
            .db
            .query_map(
                "SELECT item_id, timestamp FROM frecency_events WHERE gadget_id = ?",
                &[SqlValue::from(gadget_id.as_str())],
                |row| Ok((row.get::<String>(0)?, row.get::<i64>(1)?)),
            )
            .unwrap_or_else(|error| {
                log::warn!("frecency: read the events of a gadget: {error:#}");
                Vec::new()
            });

        // Group timestamps by item_id.
        let view_prefix = view.map(|name| format!("view:{name}:"));
        let mut grouped: HashMap<ItemId, Vec<i64>> = HashMap::new();
        for (item_id, ts) in rows {
            let key = match &view_prefix {
                Some(prefix) => item_id.strip_prefix(prefix.as_str()).map(ItemId::from),
                None => (!is_view_item(&item_id)).then(|| ItemId::from(item_id)),
            };
            if let Some(key) = key {
                grouped.entry(key).or_default().push(ts);
            }
        }

        // Score each item and collect.
        let mut items: Vec<FrecencyItem> = grouped
            .into_iter()
            .map(|(item_id, timestamps)| FrecencyItem {
                score: compute_score(&timestamps, now),
                item_id,
            })
            .filter(|item| item.score > 0)
            .collect();

        // Sort descending by score, take top N.
        items.sort_by_key(|item| std::cmp::Reverse(item.score));
        items.truncate(limit);
        items
    }

    /// Whether frecency tracking is currently enabled.
    pub fn is_enabled(&self) -> bool {
        self.enabled.get()
    }

    /// Compute aggregate statistics for the settings UI.
    pub fn stats(&self) -> Result<FrecencyStats> {
        let total_events: u64 = self
            .db
            .query_map("SELECT COUNT(*) FROM frecency_events", &[], |row| {
                row.get::<i64>(0)
            })
            .context("count total events")?
            .first()
            .copied()
            .unwrap_or(0) as u64;

        let unique_items: u64 = self
            .db
            .query_map(
                "SELECT COUNT(DISTINCT gadget_id || '::' || item_id) FROM frecency_events",
                &[],
                |row| row.get::<i64>(0),
            )
            .context("count unique items")?
            .first()
            .copied()
            .unwrap_or(0) as u64;

        let gadget_rows = self
            .db
            .query_map(
                "SELECT gadget_id, COUNT(*) FROM frecency_events GROUP BY gadget_id",
                &[],
                |row| Ok((row.get::<String>(0)?, row.get::<i64>(1)?)),
            )
            .context("count events by gadget")?;

        // A row whose gadget id breaks the id rule is logged and left out of
        // the per-gadget counts.
        let events_by_gadget: HashMap<GadgetId, u64> = gadget_rows
            .into_iter()
            .filter_map(|(id, count)| match GadgetId::new(&id) {
                Ok(id) => Some((id, count as u64)),
                Err(error) => {
                    log::warn!("frecency: skip the events of the gadget id `{id}`: {error}");
                    None
                }
            })
            .collect();

        let oldest_event: Option<i64> = self
            .db
            .query_map("SELECT MIN(timestamp) FROM frecency_events", &[], |row| {
                row.get::<Option<i64>>(0)
            })
            .context("find oldest event")?
            .into_iter()
            .next()
            .flatten();

        Ok(FrecencyStats {
            total_events,
            unique_items,
            events_by_gadget,
            oldest_event,
        })
    }

    /// Deletes every usage event of `gadget_id` from the frecency database
    /// under `app_data_dir`, if there is one. It runs when an uninstall
    /// finishes, before the store opens, so a gadget installed later under
    /// the same id starts without the old usage.
    pub fn forget_gadget(app_data_dir: &Path, gadget_id: &GadgetId) -> Result<()> {
        let db_path = app_data_dir.join("frecency.sqlite3");
        if !db_path.exists() {
            return Ok(());
        }
        let db = SqlStorage::open(db_path, schema::MIGRATIONS).context("open frecency database")?;
        db.execute(
            "DELETE FROM frecency_events WHERE gadget_id = ?",
            &[SqlValue::from(gadget_id.as_str())],
        )
        .context("delete the frecency events of the gadget")?;
        Ok(())
    }

    /// Gives the usage events of each old id of `renames` to its new id
    /// in the frecency database under `app_data_dir`, if there is one, and
    /// returns the old ids that held events. It runs when the start moves
    /// the state of the renamed gadgets, before the store opens. An event
    /// both ids hold, the same item at the same moment, is kept once, and
    /// the renames apply together or not at all.
    pub fn rename_gadgets(
        app_data_dir: &Path,
        renames: &[(GadgetId, GadgetId)],
    ) -> Result<Vec<GadgetId>> {
        let db_path = app_data_dir.join("frecency.sqlite3");
        if !db_path.exists() {
            return Ok(Vec::new());
        }
        let db = SqlStorage::open(db_path, schema::MIGRATIONS).context("open frecency database")?;
        db.transaction(|tx| {
            let mut renamed = Vec::new();
            for (old, new) in renames {
                // The primary key is (gadget, item, timestamp), so an event
                // the new id already holds would collide. `OR IGNORE` leaves
                // it under the old id, and the delete after it drops that
                // copy.
                let given = tx
                    .execute(
                        "UPDATE OR IGNORE frecency_events SET gadget_id = ? WHERE gadget_id = ?",
                        &[SqlValue::from(new.as_str()), SqlValue::from(old.as_str())],
                    )
                    .context("give the frecency events to the new id")?;
                let dropped = tx
                    .execute(
                        "DELETE FROM frecency_events WHERE gadget_id = ?",
                        &[SqlValue::from(old.as_str())],
                    )
                    .context("delete the frecency events left under the old id")?;
                if given + dropped > 0 {
                    renamed.push(old.clone());
                }
            }
            Ok(renamed)
        })
    }

    /// Delete all frecency data.
    pub fn clear_all(&self) -> Result<()> {
        self.db
            .execute("DELETE FROM frecency_events", &[])
            .context("clear frecency events")?;
        Ok(())
    }

    // -------------------------------------------------------
    // Internal helpers
    // -------------------------------------------------------

    /// Age sweep: delete events older than 90 days.
    fn sweep_old_events(&self) -> Result<()> {
        let cutoff = now_unix_ms() - MAX_AGE_MS;
        self.db
            .execute(
                "DELETE FROM frecency_events WHERE timestamp < ?",
                &[SqlValue::from(cutoff)],
            )
            .context("sweep old frecency events")?;
        Ok(())
    }

    /// The timestamps of `item_ids` within a single gadget, or of every
    /// item of the gadget for `None`, grouped by item id. Used by
    /// `scores()`.
    fn fetch_timestamps(
        &self,
        gadget_id: &GadgetId,
        item_ids: Option<&[&ItemId]>,
    ) -> HashMap<ItemId, Vec<i64>> {
        let gadget = SqlValue::from(gadget_id.as_str());
        let (sql, parameters) = match item_ids {
            Some(item_ids) => {
                let id_list = item_ids
                    .iter()
                    .map(|id| SqlValue::from(id.as_str()))
                    .collect();
                (
                    "SELECT item_id, timestamp FROM frecency_events \
                     WHERE gadget_id = ? AND item_id IN (?)",
                    vec![gadget, SqlValue::List(id_list)],
                )
            }
            None => (
                "SELECT item_id, timestamp FROM frecency_events WHERE gadget_id = ?",
                vec![gadget],
            ),
        };

        let rows = self
            .db
            .query_map(sql, &parameters, |row| {
                Ok((row.get::<String>(0)?, row.get::<i64>(1)?))
            })
            .unwrap_or_else(|error| {
                log::warn!("frecency: read the events of the items: {error:#}");
                Vec::new()
            });

        let mut grouped: HashMap<ItemId, Vec<i64>> = HashMap::new();
        for (item_id, ts) in rows {
            grouped.entry(ItemId::from(item_id)).or_default().push(ts);
        }
        grouped
    }
}

// =========================================================
// Score Computation
// =========================================================

/// Compute a frecency score from raw timestamps using
/// Firefox-style bucketed decay.
fn compute_score(timestamps: &[i64], now: i64) -> u32 {
    timestamps
        .iter()
        .map(|&ts| {
            let age = now - ts;
            bucket_weight(age)
        })
        .sum()
}

// =========================================================
// Tests
// =========================================================

#[cfg(any(test, feature = "test-support"))]
impl FrecencyStore {
    /// A store backed by a temp directory, with frecency always
    /// enabled (no real settings store needed). Keep the directory
    /// alive as long as the store.
    pub fn for_tests() -> (FrecencyStore, tempfile::TempDir) {
        let dir = tempfile::tempdir().expect("create temp dir");
        let db_path = dir.path().join("frecency.sqlite3");
        let db = SqlStorage::open(db_path, schema::MIGRATIONS).expect("open test db");

        let notifier = SettingsNotifier::new();
        let enabled =
            notifier.watch_with_initial::<bool>("frecency.enabled", serde_json::Value::Bool(true));

        (
            FrecencyStore {
                db,
                enabled,
                age_sweep: Mutex::new(None),
            },
            dir,
        )
    }
}

#[cfg(test)]
mod tests;
