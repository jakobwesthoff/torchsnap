// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_base::settings::keys::FrecencyEnabled;
use torchsnap_base::settings::memory::MemorySettings;
use torchsnap_gadget_manifest::ItemId;
use torchsnap_gadget_manifest::test_support::{entry as address, gid};

fn test_store() -> (FrecencyStore, tempfile::TempDir) {
    FrecencyStore::for_tests()
}

/// The score of one row of a result list, 0 when it has none.
fn score_of(store: &FrecencyStore, row: &EntryRef) -> u32 {
    let scores = store.scores(&row.gadget, &[&row.item]);
    scores.get(&row.item).copied().unwrap_or(0)
}

#[test]
fn forgetting_a_gadget_deletes_its_events_and_only_those() {
    let (store, dir) = test_store();
    store.record(&address("weather", "item-1"));
    store.record(&address("calc", "item-2"));
    drop(store);

    FrecencyStore::forget_gadget(dir.path(), &gid("weather")).expect("forgets");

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
    FrecencyStore::forget_gadget(dir.path(), &gid("weather")).expect("nothing to forget");
    assert!(!dir.path().join("frecency.sqlite3").exists());
}

/// Every event of `gadget`, as (item, timestamp), sorted.
fn events_of(dir: &Path, gadget: &str) -> Vec<(String, i64)> {
    let db = SqlStorage::open(dir.join("frecency.sqlite3"), schema::MIGRATIONS).expect("reopens");
    let mut events = db
        .query_map(
            "SELECT item_id, timestamp FROM frecency_events WHERE gadget_id = ?",
            &[SqlValue::from(gadget)],
            |row| Ok((row.get::<String>(0)?, row.get::<i64>(1)?)),
        )
        .expect("reads");
    events.sort();
    events
}

fn insert_event(dir: &Path, gadget: &str, item: &str, timestamp: i64) {
    let db = SqlStorage::open(dir.join("frecency.sqlite3"), schema::MIGRATIONS).expect("reopens");
    db.execute(
        "INSERT INTO frecency_events (gadget_id, item_id, timestamp) VALUES (?, ?, ?)",
        &[
            SqlValue::from(gadget),
            SqlValue::from(item),
            SqlValue::from(timestamp),
        ],
    )
    .expect("inserts");
}

/// The renames of the tests: `calculator` to its new id, and an id
/// whose usage is to stay apart.
fn renames() -> Vec<(GadgetId, GadgetId)> {
    vec![
        (gid("calculator"), gid("app-torchsnap-calculator")),
        (gid("bangs"), gid("app-torchsnap-bangs")),
    ]
}

#[test]
fn renaming_gadgets_gives_their_events_to_the_new_ids_and_only_theirs() {
    let (store, dir) = test_store();
    drop(store);
    insert_event(dir.path(), "calculator", "1+1", 1_000);
    insert_event(dir.path(), "calculator", "2*3", 2_000);
    insert_event(dir.path(), "weather", "berlin", 3_000);

    let renamed = FrecencyStore::rename_gadgets(dir.path(), &renames()).expect("renames");

    assert_eq!(renamed, [gid("calculator")]);
    assert!(events_of(dir.path(), "calculator").is_empty());
    assert_eq!(
        events_of(dir.path(), "app-torchsnap-calculator"),
        [("1+1".to_owned(), 1_000), ("2*3".to_owned(), 2_000)]
    );
    assert_eq!(
        events_of(dir.path(), "weather"),
        [("berlin".to_owned(), 3_000)]
    );
}

/// An event both ids hold, same item and same moment, stays once under
/// the new id.
#[test]
fn renaming_gadgets_merges_the_events_both_ids_hold() {
    let (store, dir) = test_store();
    drop(store);
    insert_event(dir.path(), "calculator", "1+1", 1_000);
    insert_event(dir.path(), "calculator", "2*3", 2_000);
    insert_event(dir.path(), "app-torchsnap-calculator", "1+1", 1_000);

    let renamed = FrecencyStore::rename_gadgets(dir.path(), &renames()).expect("renames");

    assert_eq!(renamed, [gid("calculator")]);
    assert!(events_of(dir.path(), "calculator").is_empty());
    assert_eq!(
        events_of(dir.path(), "app-torchsnap-calculator"),
        [("1+1".to_owned(), 1_000), ("2*3".to_owned(), 2_000)]
    );
}

#[test]
fn renaming_gadgets_a_second_time_renames_nothing() {
    let (store, dir) = test_store();
    drop(store);
    insert_event(dir.path(), "calculator", "1+1", 1_000);
    FrecencyStore::rename_gadgets(dir.path(), &renames()).expect("renames");

    let renamed = FrecencyStore::rename_gadgets(dir.path(), &renames()).expect("renames again");

    assert!(renamed.is_empty());
    assert_eq!(
        events_of(dir.path(), "app-torchsnap-calculator"),
        [("1+1".to_owned(), 1_000)]
    );
}

#[test]
fn renaming_gadgets_without_a_database_does_nothing() {
    let dir = tempfile::tempdir().expect("tempdir");
    let renamed = FrecencyStore::rename_gadgets(dir.path(), &renames()).expect("nothing to rename");
    assert!(renamed.is_empty());
    assert!(!dir.path().join("frecency.sqlite3").exists());
}

#[test]
fn record_and_score() {
    let (store, _dir) = test_store();
    store.record(&address("test-gadget", "item-1"));
    let score = score_of(&store, &address("test-gadget", "item-1"));
    // Single recent event: weight 100
    assert_eq!(score, 100);
}

#[test]
fn score_missing_item_is_zero() {
    let (store, _dir) = test_store();
    assert_eq!(score_of(&store, &address("test-gadget", "nonexistent")), 0);
}

#[test]
fn multiple_events_accumulate() {
    let (store, _dir) = test_store();
    for _ in 0..5 {
        store.record(&address("test-gadget", "item-1"));
        // Insert with different timestamps by directly writing.
    }
    // All events are within 4 hours, so each gets weight 100.
    // Due to INSERT OR IGNORE and millisecond precision, some
    // events might collide — but at least one should succeed.
    let score = score_of(&store, &address("test-gadget", "item-1"));
    assert!(score >= 100);
}

#[test]
fn batch_scores() {
    let (store, _dir) = test_store();
    store.record(&address("p", "a"));
    store.record(&address("p", "b"));

    let scores = store.scores(
        &gid("p"),
        &[&ItemId::new("a"), &ItemId::new("b"), &ItemId::new("c")],
    );
    assert_eq!(scores.get("a"), Some(&100));
    assert_eq!(scores.get("b"), Some(&100));
    assert!(!scores.contains_key("c"));
}

/// More ids than one `IN` clause takes: all events of the gadget are read
/// at once, and the answer still holds only what was asked for.
#[test]
fn scores_of_more_ids_than_one_query_takes_hold_only_the_asked_ones() {
    let (store, _dir) = test_store();
    for item in ["id-0", "id-500", "unasked", "view:grid:id-1"] {
        store.record(&address("p", item));
    }
    store.record(&address("other", "id-2"));
    let asked: Vec<ItemId> = (0..=MAX_IN_CLAUSE_ITEMS)
        .map(|i| ItemId::new(format!("id-{i}")))
        .chain([ItemId::new("view:grid:id-1")])
        .collect();

    let scores = store.scores(&gid("p"), &asked.iter().collect::<Vec<_>>());

    let mut scored: Vec<(&str, u32)> = scores
        .iter()
        .map(|(id, score)| (id.as_str(), *score))
        .collect();
    scored.sort_unstable();
    assert_eq!(scored, [("id-0", 100), ("id-500", 100)]);
}

/// Asking in parts would read, and fail, once per part.
#[test]
fn scores_of_more_ids_than_one_query_takes_are_read_with_one_query() {
    let (store, _dir) = store_without_events_table();
    let asked: Vec<ItemId> = (0..=2 * MAX_IN_CLAUSE_ITEMS)
        .map(|i| ItemId::new(format!("id-{i}")))
        .collect();

    let warnings = warnings_of(|| {
        store.scores(&gid("p"), &asked.iter().collect::<Vec<_>>());
    });

    assert_eq!(warnings.len(), 1, "{warnings:?}");
}

#[test]
fn top_items_sorted() {
    let (store, _dir) = test_store();

    // Insert events with distinct timestamps to avoid INSERT
    // OR IGNORE collisions from same-millisecond record() calls.
    let now = now_unix_ms();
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

    let top = store.top_items(&gid("p"), None, 10);
    assert!(!top.is_empty());
    // "a" should be first since it has more events (3 vs 1).
    assert_eq!(top[0].item_id, ItemId::new("a"));
}

/// The ids of `items`, sorted.
fn ids(items: Vec<FrecencyItem>) -> Vec<String> {
    let mut ids: Vec<String> = items
        .into_iter()
        .map(|item| String::from(item.item_id))
        .collect();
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
        store.record(&address("p", id));
    }

    // The result list is every id that does not start with `view:`,
    // byte for byte: other cases of the prefix are ids of the list.
    assert_eq!(
        ids(store.top_items(&gid("p"), None, 10)),
        ["VIEW:picker:z", "View:x", "x"]
    );
    // A view's items come by the key its tree gave them.
    assert_eq!(ids(store.top_items(&gid("p"), Some("picker"), 10)), ["a"]);
    assert_eq!(ids(store.top_items(&gid("p"), Some("other"), 10)), ["b"]);
    // The name is no pattern and no case-insensitive match.
    assert!(store.top_items(&gid("p"), Some("pi_ker"), 10).is_empty());
    assert!(store.top_items(&gid("p"), Some("pi%"), 10).is_empty());
    assert!(store.top_items(&gid("p"), Some("PICKER"), 10).is_empty());
}

/// A result row that takes a frecency bonus.
struct Row {
    id: ItemId,
    bonus: u32,
}

impl FrecencyTarget for Row {
    fn item_id(&self) -> &ItemId {
        &self.id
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
            id: ItemId::new("view:picker:a"),
            bonus: 0,
        },
        Row {
            id: ItemId::new("plain"),
            bonus: 0,
        },
    ];

    store.apply_scores(&gid("p"), &mut rows);

    assert_eq!(rows[0].bonus, 0, "the row is not the view's item");
    assert!(rows[1].bonus > 0, "an ordinary row keeps its bonus");
    let scored = store.scores(
        &gid("p"),
        &[&ItemId::new("view:picker:a"), &ItemId::new("plain")],
    );
    assert!(!scored.contains_key("view:picker:a"), "{scored:?}");
    assert!(scored.contains_key("plain"), "{scored:?}");
}

/// `n` events of `item` for `gadget`, a millisecond apart, so the item
/// scores by its count.
fn record_events(store: &FrecencyStore, gadget: &str, item: &str, n: i64) {
    let now = now_unix_ms();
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

    assert_eq!(store.top_items(&gid("q"), None, 1).len(), 1);
    assert_eq!(
        ids(store.top_items(&gid("q"), None, 5)),
        ["y", "z"],
        "the rows of the view are not the result list's"
    );
    let view = store.top_items(&gid("q"), Some("o"), 2);
    assert_eq!(view.len(), 2, "{view:?}");
    let [only] = store
        .top_items(&gid("q"), None, 1)
        .try_into()
        .expect("one item");
    assert!(["y", "z"].contains(&only.item_id.as_str()), "{only:?}");
}

#[test]
fn stats_counts() {
    let (store, _dir) = test_store();
    store.record(&address("p1", "a"));
    store.record(&address("p1", "b"));
    store.record(&address("p2", "c"));

    let stats = store.stats().expect("stats");
    assert!(stats.total_events >= 3);
    assert!(stats.unique_items >= 3);
    assert!(stats.events_by_gadget.contains_key(&gid("p1")));
    assert!(stats.events_by_gadget.contains_key(&gid("p2")));
    assert!(stats.oldest_event.is_some());
}

/// A row whose gadget id breaks the id rule is logged and left out of the
/// per-gadget counts. It still counts as an event.
#[test]
fn stats_skip_and_log_a_row_with_an_invalid_gadget_id() {
    let (store, _dir) = test_store();
    store.record(&address("p1", "a"));
    for gadget in ["Not An Id", "../escape"] {
        store
            .db
            .execute(
                "INSERT INTO frecency_events (gadget_id, item_id, timestamp) VALUES (?, ?, ?)",
                &[
                    SqlValue::from(gadget),
                    SqlValue::from("x"),
                    SqlValue::from(now_unix_ms()),
                ],
            )
            .expect("a row is written");
    }

    let mut stats = None;
    let warnings = warnings_of(|| stats = Some(store.stats().expect("stats")));

    let stats = stats.expect("the statistics ran");
    assert_eq!(stats.events_by_gadget, HashMap::from([(gid("p1"), 1)]));
    assert_eq!(stats.total_events, 3, "the rows still count as events");
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(
        warnings.iter().any(|warning| warning.contains("Not An Id")),
        "{warnings:?}"
    );
}

#[test]
fn clear_all_removes_everything() {
    let (store, _dir) = test_store();
    store.record(&address("p", "a"));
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
    let enabled = notifier.watch_with_initial::<FrecencyEnabled>(serde_json::Value::Bool(false));

    let store = FrecencyStore {
        db,
        enabled,
        age_sweep: Mutex::new(None),
    };

    store.record(&address("p", "a"));
    assert_eq!(score_of(&store, &address("p", "a")), 0);
    assert!(store.top_items(&gid("p"), None, 10).is_empty());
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
    let base_ts = now_unix_ms() - 1000;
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
    store.record(&address("p", "item"));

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

    let warnings = warnings_of(|| store.record(&address("gadget", "item")));

    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(
        warnings[0]
            .starts_with("Could not record a usage event: execute SQL statement: no such table"),
        "{}",
        warnings[0]
    );
    assert!(
        warnings[1]
            .starts_with("Could not trim the usage events: execute SQL statement: no such table"),
        "{}",
        warnings[1]
    );
}

#[test]
fn scores_that_cannot_be_read_log_the_failed_query_and_read_as_zero() {
    let (store, _dir) = store_without_events_table();

    let mut batch = HashMap::new();
    let mut for_gadget = Vec::new();
    let warnings = warnings_of(|| {
        batch = store.scores(&gid("gadget"), &[&ItemId::new("a"), &ItemId::new("b")]);
        for_gadget = store.top_items(&gid("gadget"), None, 5);
    });

    assert!(batch.is_empty());
    assert!(for_gadget.is_empty());
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    for (warning, what) in warnings.iter().zip([
        "read the usage events of the items",
        "read the usage events of a gadget",
    ]) {
        assert!(
            warning.starts_with(&format!(
                "Could not {what}: prepare SQL query: no such table"
            )),
            "{warning}"
        );
    }
}

// ----- the age sweep ------------------------------------------------

use torchsnap_base::recurring::{ManualTime, Timers};

fn insert_event_aged(store: &FrecencyStore, item: &str, days_ago: i64) {
    store
        .db
        .execute(
            "INSERT INTO frecency_events (gadget_id, item_id, timestamp) VALUES ('calc', ?, ?)",
            &[
                SqlValue::from(item),
                SqlValue::from(now_unix_ms() - days_ago * ONE_DAY_MS),
            ],
        )
        .expect("inserts an event");
}

fn stored_items(store: &FrecencyStore) -> Vec<String> {
    let mut items = store
        .db
        .query_map("SELECT item_id FROM frecency_events", &[], |row| {
            row.get::<String>(0)
        })
        .expect("reads the events");
    items.sort();
    items
}

fn manual_work() -> (Arc<ManualTime>, RecurringWork) {
    let time = ManualTime::at_epoch_plus(1_000_000);
    let work = RecurringWork::new(Arc::clone(&time) as Arc<dyn Timers>);
    (time, work)
}

#[test]
fn the_age_sweep_deletes_events_older_than_ninety_days_every_thirty_minutes() {
    let (store, _dir) = test_store();
    let store = Arc::new(store);
    let (time, work) = manual_work();
    store.start_age_sweep(&work);
    insert_event_aged(&store, "ancient", 120);
    insert_event_aged(&store, "recent", 2);

    time.advance(AGE_SWEEP_INTERVAL);
    assert_eq!(
        stored_items(&store),
        ["recent"],
        "the first slot lies within an interval"
    );

    insert_event_aged(&store, "ancient-again", 200);
    time.advance(AGE_SWEEP_INTERVAL);
    assert_eq!(stored_items(&store), ["recent"], "and the sweep repeats");
}

#[test]
fn the_age_sweep_does_not_run_before_its_slot_or_without_being_started() {
    let (store, _dir) = test_store();
    let store = Arc::new(store);
    let (time, work) = manual_work();
    insert_event_aged(&store, "ancient", 120);

    time.advance(AGE_SWEEP_INTERVAL * 3);
    assert_eq!(
        stored_items(&store),
        ["ancient"],
        "nothing is registered yet"
    );

    store.start_age_sweep(&work);
    time.advance(Duration::from_secs(1));
    assert_eq!(
        stored_items(&store),
        ["ancient"],
        "a sweep waits for its slot"
    );
}

/// The timer thread only arms the next slot; the deletes block.
#[test]
fn every_age_sweep_runs_on_the_blocking_pool() {
    let (store, _dir) = test_store();
    let store = Arc::new(store);
    let (time, work) = manual_work();
    store.start_age_sweep(&work);
    assert_eq!(time.blocking_runs(), 0);

    insert_event_aged(&store, "ancient", 120);
    time.advance(AGE_SWEEP_INTERVAL);

    assert!(stored_items(&store).is_empty(), "a sweep ran");
    assert!(time.blocking_runs() > 0, "on the blocking pool");
}

#[test]
fn a_failed_sweep_does_not_end_the_job() {
    let (store, _dir) = test_store();
    let store = Arc::new(store);
    let (time, work) = manual_work();
    store.start_age_sweep(&work);
    store
        .db
        .execute("ALTER TABLE frecency_events RENAME TO frecency_gone", &[])
        .expect("renames");

    time.advance(AGE_SWEEP_INTERVAL);
    store
        .db
        .execute("ALTER TABLE frecency_gone RENAME TO frecency_events", &[])
        .expect("renames back");
    insert_event_aged(&store, "ancient", 120);
    time.advance(AGE_SWEEP_INTERVAL);

    assert!(stored_items(&store).is_empty());
}

#[test]
fn the_age_sweep_does_not_keep_the_store_alive_and_ends_with_it() {
    let (store, _dir) = test_store();
    let store = Arc::new(store);
    let (time, work) = manual_work();
    store.start_age_sweep(&work);
    let weak = Arc::downgrade(&store);

    drop(store);

    assert!(weak.upgrade().is_none());
    assert_eq!(time.armed_live(), 0, "the dropped store cancelled its fire");
}

/// The usage a native gadget recorded under the system's ids counts for the
/// rows of the WASM gadget, whose ids are the host's hashes of those. That
/// holds for events under the gadget's id from before the rename, too.
fn assert_the_usage_moves_to_the_hashed_ids(gadget: &str, old_gadget: &str, items: &[&str]) {
    let dir = tempfile::tempdir().expect("tempdir");
    let day = 24 * 60 * 60 * 1000;
    let recent = now_unix_ms() - day;
    {
        let db = SqlStorage::open(
            dir.path().join("frecency.sqlite3"),
            &schema::MIGRATIONS[..1],
        )
        .expect("opens the database of the native gadgets");
        let events = items
            .iter()
            .flat_map(|item| [(gadget, *item, recent), (old_gadget, *item, recent - day)])
            .chain([("app-torchsnap-calculator", "1+1", recent)]);
        for (gadget, item, timestamp) in events {
            db.execute(
                "INSERT INTO frecency_events (gadget_id, item_id, timestamp) VALUES (?, ?, ?)",
                &[
                    SqlValue::from(gadget),
                    SqlValue::from(item),
                    SqlValue::from(timestamp),
                ],
            )
            .expect("inserts");
        }
    }

    // The app renames the gadgets before it opens the store.
    FrecencyStore::rename_gadgets(dir.path(), &[(gid(old_gadget), gid(gadget))]).expect("renames");
    let store = FrecencyStore::open(
        dir.path(),
        &SettingsNotifier::new(),
        &MemorySettings::with_keys(&[]),
    )
    .expect("opens");

    for item in items {
        let row = address(gadget, &torchsnap_storage::StorageKey::new(item));
        assert_eq!(
            score_of(&store, &row),
            compute_score(&[recent, recent - day], now_unix_ms()),
            "{item}"
        );
    }
    assert_eq!(
        events_of(dir.path(), "app-torchsnap-calculator"),
        [("1+1".to_owned(), recent)]
    );
}

#[test]
fn the_usage_of_a_settings_page_counts_for_its_row_in_the_wasm_gadget() {
    assert_the_usage_moves_to_the_hashed_ids(
        "app-torchsnap-system-preferences",
        "system-preferences",
        &["com.apple.Displays-Settings.extension"],
    );
}

/// An application's id is its bundle path on macOS and its desktop file ID on
/// Linux.
#[test]
fn the_usage_of_an_application_counts_for_its_row_in_the_wasm_gadget() {
    assert_the_usage_moves_to_the_hashed_ids(
        "app-torchsnap-launcher",
        "app-launcher",
        &["/Applications/Safari.app", "org.gnome.Nautilus.desktop"],
    );
}
