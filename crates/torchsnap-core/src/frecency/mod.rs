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

use std::collections::HashMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::settings::SettingsStore;
use anyhow::{Context, Result};
use serde::Serialize;

use crate::settings::notifier::{SettingsNotifier, SettingsWatch};
use crate::storage::{SqlStorage, SqlValue};

// =========================================================
// Constants
// =========================================================

/// Maximum number of events retained per (gadget_id, item_id).
const MAX_EVENTS_PER_ITEM: i64 = 30;

/// Events older than this are deleted on startup.
const MAX_AGE_MS: i64 = 90 * 24 * 60 * 60 * 1000; // 90 days

/// Maximum items in a single SQL IN clause. Larger sets are
/// chunked into multiple queries.
const IN_CLAUSE_CHUNK_SIZE: usize = 500;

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
pub(crate) fn is_view_item(item_id: &str) -> bool {
    item_id.starts_with("view:")
}

/// Types that can receive a frecency score bonus.
///
/// Implemented by `SourcedEntry` and `ScoredEntry` so that
/// `FrecencyStore::apply_scores` works generically over both.
pub trait FrecencyTarget {
    /// The item ID used to look up the frecency score.
    fn item_id(&self) -> &str;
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
    pub item_id: String,
    pub score: u32,
}

// =========================================================
// FrecencyStats — admin statistics
// =========================================================

/// Aggregate statistics about stored frecency data. Returned
/// for the settings UI.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrecencyStats {
    pub total_events: u64,
    pub unique_items: u64,
    pub events_by_gadget: HashMap<String, u64>,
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

        let frecency = Self { db, enabled };

        // Startup age sweep: delete events older than 90 days.
        frecency.sweep_old_events()?;

        Ok(frecency)
    }

    // -------------------------------------------------------
    // Public API
    // -------------------------------------------------------

    /// Record a selection event for the given (gadget_id, item_id).
    ///
    /// No-op when frecency is disabled. After inserting, prunes
    /// events beyond the per-item cap.
    ///
    /// **Note for gadget authors:** The host already calls this in
    /// `GadgetHost::execute()`. Gadgets should only call `record()`
    /// directly (via `GadgetFrecency`) for custom UI interactions
    /// that bypass `execute()`.
    pub fn record(&self, gadget_id: &str, item_id: &str) {
        if !self.is_enabled() {
            return;
        }

        let now = now_ms();

        // INSERT OR IGNORE handles the (practically impossible)
        // same-millisecond collision gracefully.
        if let Err(error) = self.db.execute(
            "INSERT OR IGNORE INTO frecency_events (gadget_id, item_id, timestamp) \
             VALUES (?, ?, ?)",
            &[
                SqlValue::from(gadget_id),
                SqlValue::from(item_id),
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
                SqlValue::from(gadget_id),
                SqlValue::from(item_id),
                SqlValue::from(gadget_id),
                SqlValue::from(item_id),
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
    pub fn score(&self, gadget_id: &str, item_id: &str) -> u32 {
        if !self.is_enabled() {
            return 0;
        }

        let now = now_ms();
        let timestamps = self
            .db
            .query_map(
                "SELECT timestamp FROM frecency_events \
                 WHERE gadget_id = ? AND item_id = ?",
                &[SqlValue::from(gadget_id), SqlValue::from(item_id)],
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
    /// view item's. Chunks the IN clause at 500 items defensively.
    pub fn scores(&self, gadget_id: &str, item_ids: &[&str]) -> HashMap<String, u32> {
        let item_ids: Vec<&str> = item_ids
            .iter()
            .copied()
            .filter(|item_id| !is_view_item(item_id))
            .collect();
        if !self.is_enabled() || item_ids.is_empty() {
            return HashMap::new();
        }

        let now = now_ms();
        let mut result = HashMap::new();

        for chunk in item_ids.chunks(IN_CLAUSE_CHUNK_SIZE) {
            let rows = self.fetch_timestamps(gadget_id, chunk);
            for (item_id, timestamps) in &rows {
                let score = compute_score(timestamps, now);
                if score > 0 {
                    result.insert(item_id.clone(), score);
                }
            }
        }

        result
    }

    /// Batch-fetch frecency scores and apply them as additive
    /// bonuses to a mutable slice of results.
    pub fn apply_scores(&self, gadget_id: &str, results: &mut [impl FrecencyTarget]) {
        if !self.is_enabled() || results.is_empty() {
            return;
        }

        let ids: Vec<&str> = results.iter().map(|r| r.item_id()).collect();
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
        gadget_id: &str,
        view: Option<&str>,
        limit: usize,
    ) -> Vec<FrecencyItem> {
        if !self.is_enabled() {
            return Vec::new();
        }

        let now = now_ms();

        let rows = self
            .db
            .query_map(
                "SELECT item_id, timestamp FROM frecency_events WHERE gadget_id = ?",
                &[SqlValue::from(gadget_id)],
                |row| Ok((row.get::<String>(0)?, row.get::<i64>(1)?)),
            )
            .unwrap_or_else(|error| {
                log::warn!("frecency: read the events of a gadget: {error:#}");
                Vec::new()
            });

        // Group timestamps by item_id.
        let view_prefix = view.map(|name| format!("view:{name}:"));
        let mut grouped: HashMap<String, Vec<i64>> = HashMap::new();
        for (item_id, ts) in rows {
            let key = match &view_prefix {
                Some(prefix) => item_id.strip_prefix(prefix.as_str()).map(str::to_owned),
                None => (!is_view_item(&item_id)).then_some(item_id),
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

        let events_by_gadget: HashMap<String, u64> = gadget_rows
            .into_iter()
            .map(|(id, count)| (id, count as u64))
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
    pub fn forget_gadget(app_data_dir: &Path, gadget_id: &str) -> Result<()> {
        let db_path = app_data_dir.join("frecency.sqlite3");
        if !db_path.exists() {
            return Ok(());
        }
        let db = SqlStorage::open(db_path, schema::MIGRATIONS).context("open frecency database")?;
        db.execute(
            "DELETE FROM frecency_events WHERE gadget_id = ?",
            &[SqlValue::from(gadget_id)],
        )
        .context("delete the frecency events of the gadget")?;
        Ok(())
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

    /// Startup sweep: delete events older than 90 days.
    fn sweep_old_events(&self) -> Result<()> {
        let cutoff = now_ms() - MAX_AGE_MS;
        self.db
            .execute(
                "DELETE FROM frecency_events WHERE timestamp < ?",
                &[SqlValue::from(cutoff)],
            )
            .context("sweep old frecency events")?;
        Ok(())
    }

    /// Fetch all timestamps for a set of item_ids within a single
    /// gadget, grouped by item_id. Used internally by `scores()`.
    fn fetch_timestamps(&self, gadget_id: &str, item_ids: &[&str]) -> HashMap<String, Vec<i64>> {
        let id_list: Vec<SqlValue> = item_ids.iter().map(|id| SqlValue::from(*id)).collect();

        let rows = self
            .db
            .query_map(
                "SELECT item_id, timestamp FROM frecency_events \
                 WHERE gadget_id = ? AND item_id IN (?)",
                &[SqlValue::from(gadget_id), SqlValue::List(id_list)],
                |row| Ok((row.get::<String>(0)?, row.get::<i64>(1)?)),
            )
            .unwrap_or_else(|error| {
                log::warn!("frecency: read the events of the items: {error:#}");
                Vec::new()
            });

        let mut grouped: HashMap<String, Vec<i64>> = HashMap::new();
        for (item_id, ts) in rows {
            grouped.entry(item_id).or_default().push(ts);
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

/// Current time as milliseconds since Unix epoch.
fn now_ms() -> i64 {
    millis_since_epoch(SystemTime::now())
}

/// `time` in milliseconds since the Unix epoch. A clock set before 1970
/// reads as time 0: every event then looks brand new, which is the
/// harmless way to be wrong, and the ranking recovers once the clock is
/// right.
fn millis_since_epoch(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
impl FrecencyStore {
    /// A store backed by a temp directory, with frecency always
    /// enabled (no real settings store needed). Keep the directory
    /// alive as long as the store.
    pub(crate) fn for_tests() -> (FrecencyStore, tempfile::TempDir) {
        let dir = tempfile::tempdir().expect("create temp dir");
        let db_path = dir.path().join("frecency.sqlite3");
        let db = SqlStorage::open(db_path, schema::MIGRATIONS).expect("open test db");

        let notifier = SettingsNotifier::new();
        let enabled =
            notifier.watch_with_initial::<bool>("frecency.enabled", serde_json::Value::Bool(true));

        (FrecencyStore { db, enabled }, dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_store() -> (FrecencyStore, tempfile::TempDir) {
        FrecencyStore::for_tests()
    }

    #[test]
    fn forgetting_a_gadget_deletes_its_events_and_only_those() {
        let (store, dir) = test_store();
        store.record("weather", "item-1");
        store.record("calc", "item-2");
        drop(store);

        FrecencyStore::forget_gadget(dir.path(), "weather").expect("forgets");

        let reopened = SqlStorage::open(dir.path().join("frecency.sqlite3"), schema::MIGRATIONS)
            .expect("reopens");
        let gadgets = reopened
            .query_map("SELECT gadget_id FROM frecency_events", &[], |row| {
                row.get::<String>(0)
            })
            .expect("reads");
        assert_eq!(gadgets, ["calc"]);
    }

    #[test]
    fn forgetting_a_gadget_without_a_database_does_nothing() {
        let dir = tempfile::tempdir().expect("tempdir");
        FrecencyStore::forget_gadget(dir.path(), "weather").expect("nothing to forget");
        assert!(!dir.path().join("frecency.sqlite3").exists());
    }

    #[test]
    fn record_and_score() {
        let (store, _dir) = test_store();
        store.record("test-gadget", "item-1");
        let score = store.score("test-gadget", "item-1");
        // Single recent event: weight 100
        assert_eq!(score, 100);
    }

    #[test]
    fn score_missing_item_is_zero() {
        let (store, _dir) = test_store();
        assert_eq!(store.score("test-gadget", "nonexistent"), 0);
    }

    #[test]
    fn multiple_events_accumulate() {
        let (store, _dir) = test_store();
        for _ in 0..5 {
            store.record("test-gadget", "item-1");
            // Insert with different timestamps by directly writing.
        }
        // All events are within 4 hours, so each gets weight 100.
        // Due to INSERT OR IGNORE and millisecond precision, some
        // events might collide — but at least one should succeed.
        let score = store.score("test-gadget", "item-1");
        assert!(score >= 100);
    }

    #[test]
    fn batch_scores() {
        let (store, _dir) = test_store();
        store.record("p", "a");
        store.record("p", "b");

        let scores = store.scores("p", &["a", "b", "c"]);
        assert_eq!(scores.get("a"), Some(&100));
        assert_eq!(scores.get("b"), Some(&100));
        assert!(!scores.contains_key("c"));
    }

    #[test]
    fn top_items_sorted() {
        let (store, _dir) = test_store();

        // Insert events with distinct timestamps to avoid INSERT
        // OR IGNORE collisions from same-millisecond record() calls.
        let now = now_ms();
        for i in 0..3 {
            crate::best_effort::discard(
                store.db.execute(
                    "INSERT OR IGNORE INTO frecency_events (gadget_id, item_id, timestamp) \
                 VALUES (?, ?, ?)",
                    &[
                        SqlValue::from("p"),
                        SqlValue::from("a"),
                        SqlValue::from(now - 100 + i as i64),
                    ],
                ),
                "the test looks at the side effect, not at the result",
            );
        }
        crate::best_effort::discard(
            store.db.execute(
                "INSERT OR IGNORE INTO frecency_events (gadget_id, item_id, timestamp) \
             VALUES (?, ?, ?)",
                &[
                    SqlValue::from("p"),
                    SqlValue::from("b"),
                    SqlValue::from(now),
                ],
            ),
            "the test looks at the side effect, not at the result",
        );

        let top = store.top_items("p", None, 10);
        assert!(!top.is_empty());
        // "a" should be first since it has more events (3 vs 1).
        assert_eq!(top[0].item_id, "a");
    }

    /// The ids of `items`, sorted.
    fn ids(items: Vec<FrecencyItem>) -> Vec<String> {
        let mut ids: Vec<String> = items.into_iter().map(|item| item.item_id).collect();
        ids.sort();
        ids
    }

    #[test]
    fn top_items_read_the_result_list_or_one_view() {
        let (store, _dir) = test_store();
        for id in [
            "x",
            "view:picker:a",
            "view:other:b",
            "VIEW:picker:z",
            "View:x",
        ] {
            store.record("p", id);
        }

        // The result list is every id that does not start with `view:`,
        // byte for byte: other cases of the prefix are ids of the list.
        assert_eq!(
            ids(store.top_items("p", None, 10)),
            ["VIEW:picker:z", "View:x", "x"]
        );
        // A view's items come by the key its tree gave them.
        assert_eq!(ids(store.top_items("p", Some("picker"), 10)), ["a"]);
        assert_eq!(ids(store.top_items("p", Some("other"), 10)), ["b"]);
        // The name is no pattern and no case-insensitive match.
        assert!(store.top_items("p", Some("pi_ker"), 10).is_empty());
        assert!(store.top_items("p", Some("pi%"), 10).is_empty());
        assert!(store.top_items("p", Some("PICKER"), 10).is_empty());
    }

    /// A result row that takes a frecency bonus.
    struct Row {
        id: &'static str,
        bonus: u32,
    }

    impl FrecencyTarget for Row {
        fn item_id(&self) -> &str {
            self.id
        }

        fn boost_score(&mut self, bonus: u32) {
            self.bonus += bonus;
        }
    }

    // The items of a view are stored as `view:<view>:<key>`. A result row
    // whose own key is that text would take the bonus of the view's item.
    #[test]
    fn a_result_row_in_the_prefix_of_the_views_takes_no_bonus_from_a_view_item() {
        let (store, _dir) = test_store();
        record_events(&store, "p", "view:picker:a", 5);
        record_events(&store, "p", "plain", 5);
        let mut rows = [
            Row {
                id: "view:picker:a",
                bonus: 0,
            },
            Row {
                id: "plain",
                bonus: 0,
            },
        ];

        store.apply_scores("p", &mut rows);

        assert_eq!(rows[0].bonus, 0, "the row is not the view's item");
        assert!(rows[1].bonus > 0, "an ordinary row keeps its bonus");
        let scored = store.scores("p", &["view:picker:a", "plain"]);
        assert!(!scored.contains_key("view:picker:a"), "{scored:?}");
        assert!(scored.contains_key("plain"), "{scored:?}");
    }

    /// `n` events of `item` for `gadget`, a millisecond apart, so the item
    /// scores by its count.
    fn record_events(store: &FrecencyStore, gadget: &str, item: &str, n: i64) {
        let now = now_ms();
        for k in 0..n {
            crate::best_effort::discard(
                store.db.execute(
                    "INSERT OR IGNORE INTO frecency_events (gadget_id, item_id, timestamp) \
                     VALUES (?, ?, ?)",
                    &[
                        SqlValue::from(gadget),
                        SqlValue::from(item),
                        SqlValue::from(now - k),
                    ],
                ),
                "the test looks at the side effect, not at the result",
            );
        }
    }

    /// The rows of the other group score higher, so a limit that cuts the
    /// list before the scope is applied would leave nothing of the asked
    /// group; every run sees the same order.
    #[test]
    fn the_limit_counts_after_the_scope_filter() {
        let (store, _dir) = test_store();
        for id in ["view:o:1", "view:o:2", "view:o:3"] {
            record_events(&store, "q", id, 5);
        }
        record_events(&store, "q", "y", 1);
        record_events(&store, "q", "z", 1);

        assert_eq!(store.top_items("q", None, 1).len(), 1);
        assert_eq!(
            ids(store.top_items("q", None, 5)),
            ["y", "z"],
            "the rows of the view are not the result list's"
        );
        let view = store.top_items("q", Some("o"), 2);
        assert_eq!(view.len(), 2, "{view:?}");
        let [only] = store.top_items("q", None, 1).try_into().expect("one item");
        assert!(["y", "z"].contains(&only.item_id.as_str()), "{only:?}");
    }

    #[test]
    fn a_clock_before_the_epoch_reads_as_time_zero() {
        let before_epoch = UNIX_EPOCH - std::time::Duration::from_secs(5);

        assert_eq!(millis_since_epoch(before_epoch), 0);
    }

    #[test]
    fn a_clock_after_the_epoch_reads_in_milliseconds() {
        assert_eq!(
            millis_since_epoch(UNIX_EPOCH + std::time::Duration::from_millis(1_500)),
            1_500
        );
    }

    #[test]
    fn stats_counts() {
        let (store, _dir) = test_store();
        store.record("p1", "a");
        store.record("p1", "b");
        store.record("p2", "c");

        let stats = store.stats().expect("stats");
        assert!(stats.total_events >= 3);
        assert!(stats.unique_items >= 3);
        assert!(stats.events_by_gadget.contains_key("p1"));
        assert!(stats.events_by_gadget.contains_key("p2"));
        assert!(stats.oldest_event.is_some());
    }

    #[test]
    fn clear_all_removes_everything() {
        let (store, _dir) = test_store();
        store.record("p", "a");
        store.clear_all().expect("clear");

        let stats = store.stats().expect("stats");
        assert_eq!(stats.total_events, 0);
    }

    #[test]
    fn disabled_store_is_noop() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let db_path = dir.path().join("frecency.sqlite3");
        let db = SqlStorage::open(db_path, schema::MIGRATIONS).expect("open test db");

        let notifier = SettingsNotifier::new();
        let enabled =
            notifier.watch_with_initial::<bool>("frecency.enabled", serde_json::Value::Bool(false));

        let store = FrecencyStore { db, enabled };

        store.record("p", "a");
        assert_eq!(store.score("p", "a"), 0);
        assert!(store.top_items("p", None, 10).is_empty());
    }

    #[test]
    fn bucket_weights_are_correct() {
        // < 4 hours
        assert_eq!(bucket_weight(0), 100);
        assert_eq!(bucket_weight(FOUR_HOURS_MS - 1), 100);
        // < 1 day
        assert_eq!(bucket_weight(FOUR_HOURS_MS), 70);
        assert_eq!(bucket_weight(ONE_DAY_MS - 1), 70);
        // < 1 week
        assert_eq!(bucket_weight(ONE_DAY_MS), 50);
        assert_eq!(bucket_weight(ONE_WEEK_MS - 1), 50);
        // < 1 month
        assert_eq!(bucket_weight(ONE_WEEK_MS), 30);
        assert_eq!(bucket_weight(ONE_MONTH_MS - 1), 30);
        // > 1 month
        assert_eq!(bucket_weight(ONE_MONTH_MS), 10);
        assert_eq!(bucket_weight(ONE_MONTH_MS * 2), 10);
    }

    #[test]
    fn per_item_cap_prunes_oldest() {
        let (store, _dir) = test_store();

        // Insert MAX_EVENTS_PER_ITEM + 5 events with distinct timestamps.
        // We insert directly to control timestamps.
        let count = MAX_EVENTS_PER_ITEM as usize + 5;
        let base_ts = now_ms() - 1000;
        for i in 0..count {
            crate::best_effort::discard(
                store.db.execute(
                    "INSERT OR IGNORE INTO frecency_events (gadget_id, item_id, timestamp) \
                 VALUES (?, ?, ?)",
                    &[
                        SqlValue::from("p"),
                        SqlValue::from("item"),
                        SqlValue::from(base_ts + i as i64),
                    ],
                ),
                "the test looks at the side effect, not at the result",
            );
        }

        // Trigger pruning by recording one more event.
        store.record("p", "item");

        // Should have at most MAX_EVENTS_PER_ITEM events.
        let timestamps = store
            .db
            .query_map(
                "SELECT timestamp FROM frecency_events WHERE gadget_id = ? AND item_id = ?",
                &[SqlValue::from("p"), SqlValue::from("item")],
                |row| row.get::<i64>(0),
            )
            .expect("query timestamps");

        assert!(
            timestamps.len() <= MAX_EVENTS_PER_ITEM as usize,
            "expected at most {} events, got {}",
            MAX_EVENTS_PER_ITEM,
            timestamps.len()
        );
    }

    // ---- failing database --------------------------------

    fn store_without_events_table() -> (FrecencyStore, tempfile::TempDir) {
        let (store, dir) = test_store();
        store
            .db
            .execute("DROP TABLE frecency_events", &[])
            .expect("drop the table");
        (store, dir)
    }

    /// The warnings `body` logged, as one string per record.
    fn warnings_of(body: impl FnOnce()) -> Vec<String> {
        crate::log_capture::capture(body)
            .into_iter()
            .filter(|record| record.level == log::Level::Warn)
            .map(|record| record.message)
            .collect()
    }

    #[test]
    fn a_usage_event_that_cannot_be_written_logs_both_statements() {
        let (store, _dir) = store_without_events_table();

        let warnings = warnings_of(|| store.record("gadget", "item"));

        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(
            warnings[0].starts_with(
                "frecency: record a usage event: execute SQL statement: no such table"
            ),
            "{}",
            warnings[0]
        );
        assert!(
            warnings[1].starts_with(
                "frecency: prune the usage events: execute SQL statement: no such table"
            ),
            "{}",
            warnings[1]
        );
    }

    #[test]
    fn scores_that_cannot_be_read_log_the_failed_query_and_read_as_zero() {
        let (store, _dir) = store_without_events_table();

        let mut single = 1;
        let mut batch = HashMap::new();
        let mut for_gadget = Vec::new();
        let warnings = warnings_of(|| {
            single = store.score("gadget", "item");
            batch = store.scores("gadget", &["a", "b"]);
            for_gadget = store.top_items("gadget", None, 5);
        });

        assert_eq!(single, 0);
        assert!(batch.is_empty());
        assert!(for_gadget.is_empty());
        assert_eq!(warnings.len(), 3, "{warnings:?}");
        for (warning, what) in warnings.iter().zip([
            "read the events of an item",
            "read the events of the items",
            "read the events of a gadget",
        ]) {
            assert!(
                warning.starts_with(&format!(
                    "frecency: {what}: prepare SQL query: no such table"
                )),
                "{warning}"
            );
        }
    }
}
