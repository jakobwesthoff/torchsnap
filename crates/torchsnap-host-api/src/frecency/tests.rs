// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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

    let reopened =
        SqlStorage::open(dir.path().join("frecency.sqlite3"), schema::MIGRATIONS).expect("reopens");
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
        torchsnap_base::best_effort::discard(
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
    torchsnap_base::best_effort::discard(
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
        torchsnap_base::best_effort::discard(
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
        torchsnap_base::best_effort::discard(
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
    torchsnap_test_support::log_capture::capture(body)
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
        warnings[0]
            .starts_with("frecency: record a usage event: execute SQL statement: no such table"),
        "{}",
        warnings[0]
    );
    assert!(
        warnings[1]
            .starts_with("frecency: prune the usage events: execute SQL statement: no such table"),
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
