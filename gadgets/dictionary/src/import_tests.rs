// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The word lists here are written for the tests in Ding's format.

use std::cell::Cell;
use std::io::Write;
use std::path::Path;

use flate2::Compression;
use flate2::write::GzEncoder;
use torchsnap_gadget_sdk::sql_storage::{self, SqlHandle};
use torchsnap_gadget_sdk::testing;

use super::*;
use crate::parser::parse_line;
use crate::source;

// =========================================================
// Helpers
// =========================================================

/// A clock that moves by `tick` each time it is read, so a test decides
/// how many batches fit into a step without waiting.
struct TickingClock {
    now: Cell<Duration>,
    tick: Duration,
}

impl TickingClock {
    fn frozen() -> Self {
        Self::every(Duration::ZERO)
    }

    fn every(tick: Duration) -> Self {
        Self {
            now: Cell::new(Duration::ZERO),
            tick,
        }
    }
}

impl Clock for TickingClock {
    fn now(&self) -> Duration {
        self.now.set(self.now.get() + self.tick);
        self.now.get()
    }
}

/// A fresh in-memory database with the gadget's migration applied.
fn database() -> SqlHandle {
    let fakes = testing::fakes();
    fakes
        .load_manifest(Path::new(env!("CARGO_MANIFEST_DIR")))
        .expect("the gadget's manifest and migration load");
    sql_storage::connection()
}

fn entry_line(number: usize) -> String {
    format!("Wort{number} {{n}} | Wörter{number} {{pl}} :: word{number} | words{number}")
}

fn entry_lines(count: usize) -> Vec<String> {
    (0..count).map(entry_line).collect()
}

/// A word list with a header whose Stats line is true for the lines.
fn word_list(lines: &[String]) -> String {
    let parts: usize = lines
        .iter()
        .map(|line| parse_line(line).expect("the test line parses").part_count())
        .sum();
    format!(
        "# Version: test 2026-01-01\n# License: GPL Version 2 or later\n# Stats: {parts} entries ({} main + 0 additional)\n{}\n",
        lines.len(),
        lines.join("\n")
    )
}

fn info() -> SourceInfo {
    SourceInfo {
        name: "de-en.txt".to_owned(),
        size: 1234,
        imported_at: 1_700_000_000,
    }
}

fn import_of(text: &str) -> Import<TickingClock> {
    Import::new(
        source::open(text.as_bytes().to_vec()),
        TickingClock::frozen(),
        info(),
    )
}

/// SQLite refuses `BEGIN` inside a transaction, so this finds out whether
/// a step left one open.
fn assert_no_transaction_is_open(db: &impl Sql) {
    db.execute("BEGIN", &[])
        .expect("no transaction is open after a step");
    db.execute("ROLLBACK", &[]).expect("the probe rolls back");
}

/// Runs steps to the end and returns the outcome and the number of steps.
fn run<C: Clock>(import: &mut Import<C>, db: &impl Sql) -> (Outcome, usize) {
    for steps in 1..100_000 {
        let outcome = import.step(db);
        assert_no_transaction_is_open(db);
        if !matches!(outcome, Outcome::Working(_)) {
            return (outcome, steps);
        }
    }
    panic!("the import does not end");
}

fn import_all(db: &impl Sql, text: &str) -> Outcome {
    run(&mut import_of(text), db).0
}

fn scalar(db: &impl Sql, sql: &str, params: &[SqlValue]) -> i64 {
    match db.query(sql, params).expect("the query runs")[0][0] {
        SqlValue::Integer(number) => number,
        ref other => panic!("not a number: {other:?}"),
    }
}

fn count(db: &impl Sql, table: &str, generation: i64) -> i64 {
    scalar(
        db,
        &format!("SELECT COUNT(*) FROM {table} WHERE gen = ?"),
        &[SqlValue::Integer(generation)],
    )
}

fn total(db: &impl Sql, table: &str) -> i64 {
    scalar(db, &format!("SELECT COUNT(*) FROM {table}"), &[])
}

fn gzip(text: &str) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(text.as_bytes())
        .expect("the encoder takes the text");
    encoder.finish().expect("the encoder finishes")
}

fn finished(outcome: Outcome) -> Summary {
    match outcome {
        Outcome::Finished(summary) => summary,
        other => panic!("the import did not finish: {other:?}"),
    }
}

fn failed(outcome: Outcome) -> ImportError {
    match outcome {
        Outcome::Failed(error) => error,
        other => panic!("the import did not fail: {other:?}"),
    }
}

/// A database that fails the n-th statement that starts with a prefix.
struct FailingAt {
    inner: SqlHandle,
    prefix: &'static str,
    skip: Cell<usize>,
    error: SqlError,
}

impl FailingAt {
    fn new(inner: SqlHandle, prefix: &'static str, skip: usize, error: SqlError) -> Self {
        Self {
            inner,
            prefix,
            skip: Cell::new(skip),
            error,
        }
    }
}

impl Sql for FailingAt {
    fn execute(&self, sql: &str, params: &[SqlValue]) -> Result<u64, SqlError> {
        if sql.starts_with(self.prefix) {
            if self.skip.get() == 0 {
                return Err(self.error.clone());
            }
            self.skip.set(self.skip.get() - 1);
        }
        Sql::execute(&self.inner, sql, params)
    }

    fn query(&self, sql: &str, params: &[SqlValue]) -> Result<Vec<Vec<SqlValue>>, SqlError> {
        Sql::query(&self.inner, sql, params)
    }

    fn vacuum(&self) -> Result<(), SqlError> {
        Sql::vacuum(&self.inner)
    }
}

// =========================================================
// A whole import
// =========================================================

#[test]
fn imports_a_word_list_into_a_first_generation() {
    let db = database();
    let lines = entry_lines(20);
    let summary = finished(import_all(&db, &word_list(&lines)));

    assert_eq!(summary.generation, 1);
    assert_eq!(summary.counts.lines, 20);
    assert_eq!(summary.counts.parts, 40);
    assert_eq!(summary.counts.malformed, 0);
    assert_eq!(summary.warning, None);
    assert_eq!(count(&db, "entry", 1), 20);
    // Two parts on two sides, one synonym each.
    assert_eq!(count(&db, "term", 1), 80);
    assert_eq!(summary.counts.terms, 80);
}

#[test]
fn records_the_facts_of_the_import_in_meta() {
    let db = database();
    finished(import_all(&db, &word_list(&entry_lines(5))));
    let meta = |key| meta_get(&db, key).expect("meta reads");
    assert_eq!(meta(META_ACTIVE_GEN).as_deref(), Some("1"));
    assert_eq!(meta(META_VERSION).as_deref(), Some("test 2026-01-01"));
    assert_eq!(
        meta(META_LICENSE).as_deref(),
        Some("GPL Version 2 or later")
    );
    assert_eq!(meta(META_ENTRIES).as_deref(), Some("10"));
    assert_eq!(meta(META_HEADWORDS).as_deref(), Some("5"));
    assert_eq!(meta(META_FILE_NAME).as_deref(), Some("de-en.txt"));
    assert_eq!(meta(META_FILE_SIZE).as_deref(), Some("1234"));
    assert_eq!(meta(META_IMPORTED_AT).as_deref(), Some("1700000000"));
    assert_eq!(meta(META_STATE), None, "the running marker is cleared");
    assert_eq!(meta(META_ATTEMPTS), None);
    assert_eq!(meta(META_FAILURE), None);
}

#[test]
fn stores_the_sides_of_an_entry_as_shown() {
    let db = database();
    let text =
        word_list(&["Haus  {n} (Gebäude) | Häuser {pl} :: house (building) | houses".to_owned()]);
    finished(import_all(&db, &text));
    let rows = db
        .query("SELECT line, de, en FROM entry", &[])
        .expect("reads");
    assert_eq!(
        rows,
        [vec![
            SqlValue::Integer(4),
            SqlValue::Text("Haus {n} (Gebäude) | Häuser {pl}".to_owned()),
            SqlValue::Text("house (building) | houses".to_owned()),
        ]]
    );
}

#[test]
fn stores_terms_by_key_with_their_kind_part_language_and_flags() {
    let db = database();
    let text = word_list(&["sich freuen {vr} | Fighten <Fiten> :: to be glad | fights".to_owned()]);
    finished(import_all(&db, &text));
    let rows = db
        .query(
            "SELECT kind, key, part, lang, synonym, synonyms, flags FROM term ORDER BY lang, part, key",
            &[],
        )
        .expect("reads");
    let int = SqlValue::Integer;
    let text = |value: &str| SqlValue::Text(value.to_owned());
    assert_eq!(
        rows,
        [
            vec![
                int(2),
                text("freuen"),
                int(0),
                int(0),
                int(0),
                int(1),
                int(8)
            ],
            vec![
                int(1),
                text("fighten"),
                int(1),
                int(0),
                int(0),
                int(1),
                int(0)
            ],
            vec![
                int(1),
                text("fiten"),
                int(1),
                int(0),
                int(0),
                int(1),
                int(1)
            ],
            vec![
                int(2),
                text("be glad"),
                int(0),
                int(1),
                int(0),
                int(1),
                int(8)
            ],
            vec![
                int(1),
                text("fights"),
                int(1),
                int(1),
                int(0),
                int(1),
                int(0)
            ],
        ]
    );
}

#[test]
fn stores_the_words_after_the_first_of_a_multi_word_term() {
    let db = database();
    let text = word_list(&["Haus der Kunst :: house of art".to_owned()]);
    finished(import_all(&db, &text));
    let rows = db
        .query(
            "SELECT key, lang, position FROM word ORDER BY lang, position",
            &[],
        )
        .expect("reads");
    let int = SqlValue::Integer;
    let text = |value: &str| SqlValue::Text(value.to_owned());
    assert_eq!(
        rows,
        [
            vec![text("der"), int(0), int(1)],
            vec![text("kunst"), int(0), int(2)],
            vec![text("of"), int(1), int(1)],
            vec![text("art"), int(1), int(2)],
        ]
    );
}

#[test]
fn a_gzip_archive_imports_like_the_plain_text() {
    let text = word_list(&entry_lines(30));
    let plain = database();
    let plain_summary = finished(import_all(&plain, &text));

    let archived = database();
    let mut import = Import::new(source::open(gzip(&text)), TickingClock::frozen(), info());
    let archived_summary = finished(run(&mut import, &archived).0);
    assert_eq!(archived_summary, plain_summary);
}

#[test]
fn the_last_line_without_a_newline_counts() {
    let db = database();
    let lines = entry_lines(3);
    let text = word_list(&lines);
    let summary = finished(import_all(&db, text.trim_end()));
    assert_eq!(summary.counts.lines, 3);
}

#[test]
fn a_file_with_windows_line_breaks_imports() {
    let db = database();
    let text = word_list(&entry_lines(4)).replace('\n', "\r\n");
    let summary = finished(import_all(&db, &text));
    assert_eq!(summary.counts.lines, 4);
    assert_eq!(count(&db, "term", 1), 16);
}

#[test]
fn comment_and_blank_lines_between_entries_are_skipped() {
    let db = database();
    let text = format!("{}\n# a comment\n\n", word_list(&entry_lines(3)));
    let summary = finished(import_all(&db, &text));
    assert_eq!(summary.counts.lines, 3);
    assert_eq!(summary.counts.malformed, 0);
}

#[test]
fn a_list_without_a_stats_line_imports_without_that_check() {
    let db = database();
    let text = format!(
        "# Version: v\n# License: l\n{}\n",
        entry_lines(3).join("\n")
    );
    assert_eq!(finished(import_all(&db, &text)).counts.lines, 3);
}

// =========================================================
// Steps
// =========================================================

#[test]
fn a_step_ends_when_the_budget_is_used_and_commits_what_it_wrote() {
    let db = database();
    let lines = entry_lines(1200);
    let text = word_list(&lines);
    let mut import = Import::new(
        source::open(text.into_bytes()),
        TickingClock::every(Duration::from_millis(60)),
        info(),
    );
    let mut steps = 0;
    let mut saw_partial = false;
    loop {
        let outcome = import.step(&db);
        steps += 1;
        assert_no_transaction_is_open(&db);
        match outcome {
            Outcome::Working(progress) => {
                if progress.phase == Phase::Import && progress.counts.lines > 0 {
                    saw_partial = true;
                    let written = total(&db, "entry");
                    assert!(written > 0 && written < 1200, "{written} entries");
                    assert_eq!(meta_get(&db, META_ACTIVE_GEN).expect("reads"), None);
                    assert_eq!(
                        meta_get(&db, META_STATE).expect("reads").as_deref(),
                        Some("running")
                    );
                }
            }
            Outcome::Finished(summary) => {
                assert_eq!(summary.counts.lines, 1200);
                break;
            }
            Outcome::Failed(error) => panic!("{error}"),
        }
    }
    assert!(saw_partial);
    assert!(steps > 5, "the import took {steps} steps");
    assert_eq!(count(&db, "entry", 1), 1200);
}

#[test]
fn a_frozen_clock_does_the_whole_import_in_one_import_step() {
    let db = database();
    let (outcome, steps) = run(&mut import_of(&word_list(&entry_lines(50))), &db);
    finished(outcome);
    // Start, Prepare, Import, Switch and Finish.
    assert_eq!(steps, 5);
}

#[test]
fn the_timings_count_statements_and_split_the_time() {
    let db = database();
    let mut import = Import::new(
        source::open(word_list(&entry_lines(30)).into_bytes()),
        TickingClock::every(Duration::from_millis(1)),
        info(),
    );
    finished(run(&mut import, &db).0);
    let timings = import.timings();
    assert!(timings.statements > 3, "{}", timings.statements);
    assert!(timings.sql > Duration::ZERO);
    assert!(timings.longest_step > Duration::ZERO);
}

// =========================================================
// Re-import and generations
// =========================================================

#[test]
fn a_second_import_writes_the_next_generation_and_removes_the_first() {
    let db = database();
    finished(import_all(&db, &word_list(&entry_lines(10))));
    let summary = finished(import_all(&db, &word_list(&entry_lines(12))));

    assert_eq!(summary.generation, 2);
    assert_eq!(
        meta_get(&db, META_ACTIVE_GEN).expect("reads").as_deref(),
        Some("2")
    );
    for table in ["entry", "term", "word"] {
        assert_eq!(count(&db, table, 1), 0, "{table} of the first generation");
    }
    assert_eq!(count(&db, "entry", 2), 12);
    assert_eq!(total(&db, "entry"), 12);
    assert_eq!(total(&db, "term"), 48);
}

#[test]
fn the_first_generation_stays_live_until_the_switch() {
    let db = database();
    finished(import_all(&db, &word_list(&entry_lines(10))));
    let mut import = Import::new(
        source::open(word_list(&entry_lines(900)).into_bytes()),
        TickingClock::every(Duration::from_millis(60)),
        info(),
    );
    loop {
        let outcome = import.step(&db);
        let Outcome::Working(progress) = outcome else {
            break;
        };
        if progress.phase == Phase::Switch {
            break;
        }
        assert_eq!(
            meta_get(&db, META_ACTIVE_GEN).expect("reads").as_deref(),
            Some("1"),
            "the old generation is live in phase {:?}",
            progress.phase
        );
        assert_eq!(count(&db, "entry", 1), 10);
    }
}

#[test]
fn entry_ids_are_unique_across_generations() {
    let db = database();
    finished(import_all(&db, &word_list(&entry_lines(5))));
    let first_max = scalar(&db, "SELECT MAX(id) FROM entry", &[]);
    let mut import = import_of(&word_list(&entry_lines(5)));
    loop {
        match import.step(&db) {
            Outcome::Working(progress) if progress.phase == Phase::Switch => break,
            Outcome::Working(_) => {}
            other => panic!("{other:?}"),
        }
    }
    let second_min = scalar(&db, "SELECT MIN(id) FROM entry WHERE gen = 2", &[]);
    assert!(second_min > first_max, "{second_min} after {first_max}");
}

#[test]
fn a_finished_or_failed_import_removes_the_progress_record() {
    let db = database();
    let progress = crate::status::Progress {
        phase: crate::status::Phase::Import,
        done: 1,
        total: Some(2),
    };
    crate::status::write_progress(&db, &progress).expect("writes");
    finished(import_all(&db, &word_list(&entry_lines(3))));
    assert_eq!(
        crate::status::read_status(&db).expect("reads").progress,
        None
    );

    crate::status::write_progress(&db, &progress).expect("writes");
    failed(import_all(&db, "not a word list\n"));
    assert_eq!(
        crate::status::read_status(&db).expect("reads").progress,
        None
    );
}

#[test]
fn the_progress_names_the_lines_the_header_promises() {
    let db = database();
    let mut import = import_of(&word_list(&entry_lines(7)));
    let mut expected = None;
    loop {
        match import.step(&db) {
            Outcome::Working(progress) => expected = progress.expected_lines.or(expected),
            Outcome::Finished(_) => break,
            Outcome::Failed(error) => panic!("{error}"),
        }
    }
    assert_eq!(expected, Some(7));
}

#[test]
fn a_failed_second_import_keeps_the_first_generation_intact() {
    let db = database();
    finished(import_all(&db, &word_list(&entry_lines(10))));
    let before = (total(&db, "entry"), total(&db, "term"), total(&db, "word"));

    let error = failed(import_all(
        &db,
        "# Version: v\n# License: l\nnot an entry\n",
    ));
    assert!(matches!(error, ImportError::NotAWordList(_)), "{error:?}");
    assert_eq!(
        (total(&db, "entry"), total(&db, "term"), total(&db, "word")),
        before
    );
    assert_eq!(
        meta_get(&db, META_ACTIVE_GEN).expect("reads").as_deref(),
        Some("1")
    );
    assert_eq!(meta_get(&db, META_STATE).expect("reads"), None);
    assert!(
        last_failure(&db)
            .expect("reads")
            .expect("a failure is recorded")
            .contains("not a Ding word list")
    );
}

#[test]
fn a_failed_import_removes_the_rows_it_wrote() {
    let db = database();
    // The header promises one more line than the file has, which the
    // acceptance rule finds only after every row is written.
    let text = word_list(&entry_lines(600)).replace("(600 main", "(601 main");
    let error = failed(import_all(&db, &text));
    assert!(matches!(error, ImportError::Incomplete(_)), "{error:?}");
    for table in ["entry", "term", "word"] {
        assert_eq!(total(&db, table), 0, "{table} is empty after the failure");
    }
}

#[test]
fn a_full_database_fails_the_import_and_keeps_the_old_data() {
    let handle = database();
    finished(import_all(&handle, &word_list(&entry_lines(10))));
    let before = total(&handle, "term");
    let db = FailingAt::new(handle, "INSERT OR IGNORE INTO term", 1, SqlError::Full);

    let mut import = Import::new(
        source::open(word_list(&entry_lines(800)).into_bytes()),
        TickingClock::frozen(),
        info(),
    );
    let (outcome, _) = run(&mut import, &db);

    assert_eq!(failed(outcome), ImportError::Full);
    assert_eq!(total(&db, "term"), before);
    assert_eq!(count(&db, "entry", 2), 0);
    assert_eq!(
        meta_get(&db, META_ACTIVE_GEN).expect("reads").as_deref(),
        Some("1")
    );
    assert_eq!(meta_get(&db, META_STATE).expect("reads"), None);
    assert!(
        last_failure(&db)
            .expect("reads")
            .expect("a failure is recorded")
            .contains("full")
    );
}

#[test]
fn another_database_error_fails_the_import_with_its_text() {
    let handle = database();
    let db = FailingAt::new(
        handle,
        "INSERT INTO entry",
        0,
        SqlError::Other("disk on fire".to_owned()),
    );
    let outcome = run(&mut import_of(&word_list(&entry_lines(5))), &db).0;
    let error = failed(outcome);
    assert!(error.to_string().contains("disk on fire"), "{error}");
    assert_eq!(total(&db, "entry"), 0);
}

#[test]
fn a_failure_while_starting_cleans_nothing() {
    let handle = database();
    finished(import_all(&handle, &word_list(&entry_lines(10))));
    // The first query of an import reads the active generation. If that
    // fails, the active generation is unknown, and clearing "everything
    // above 0" would delete the live data.
    struct FailingQuery(SqlHandle);
    impl Sql for FailingQuery {
        fn execute(&self, sql: &str, params: &[SqlValue]) -> Result<u64, SqlError> {
            Sql::execute(&self.0, sql, params)
        }
        fn query(&self, _: &str, _: &[SqlValue]) -> Result<Vec<Vec<SqlValue>>, SqlError> {
            Err(SqlError::Busy)
        }
        fn vacuum(&self) -> Result<(), SqlError> {
            Ok(())
        }
    }
    let db = FailingQuery(handle);
    let outcome = run(&mut import_of(&word_list(&entry_lines(3))), &db).0;
    assert!(matches!(failed(outcome), ImportError::Database(_)));
    assert_eq!(total(&db.0, "entry"), 10);
}

// =========================================================
// Cancel and interruption
// =========================================================

fn run_until_rows_exist(import: &mut Import<TickingClock>, db: &impl Sql) {
    loop {
        match import.step(db) {
            Outcome::Working(progress)
                if progress.phase == Phase::Import && progress.counts.lines > 0 =>
            {
                return;
            }
            Outcome::Working(_) => {}
            other => panic!("{other:?}"),
        }
    }
}

fn slow_import(lines: usize) -> Import<TickingClock> {
    Import::new(
        source::open(word_list(&entry_lines(lines)).into_bytes()),
        TickingClock::every(Duration::from_millis(60)),
        info(),
    )
}

#[test]
fn an_import_dropped_between_steps_leaves_the_live_data_and_a_marker() {
    let db = database();
    finished(import_all(&db, &word_list(&entry_lines(10))));
    let mut import = slow_import(900);
    run_until_rows_exist(&mut import, &db);
    drop(import);

    assert_no_transaction_is_open(&db);
    assert_eq!(count(&db, "entry", 1), 10);
    assert!(count(&db, "entry", 2) > 0, "the cancelled import left rows");
    assert_eq!(
        meta_get(&db, META_ACTIVE_GEN).expect("reads").as_deref(),
        Some("1")
    );
    assert_eq!(
        meta_get(&db, META_STATE).expect("reads").as_deref(),
        Some("running")
    );
}

#[test]
fn a_new_import_removes_the_leftovers_of_a_dropped_one() {
    let db = database();
    let mut cancelled = slow_import(900);
    run_until_rows_exist(&mut cancelled, &db);
    drop(cancelled);
    assert!(total(&db, "entry") > 0);

    let summary = finished(import_all(&db, &word_list(&entry_lines(40))));

    assert_eq!(summary.generation, 1);
    assert_eq!(total(&db, "entry"), 40);
    assert_eq!(total(&db, "term"), 160);
    assert_eq!(meta_get(&db, META_STATE).expect("reads"), None);
}

#[test]
fn a_dropped_import_over_live_data_is_cleaned_before_the_next_one_writes() {
    let db = database();
    finished(import_all(&db, &word_list(&entry_lines(10))));
    let mut cancelled = slow_import(900);
    run_until_rows_exist(&mut cancelled, &db);
    drop(cancelled);

    let summary = finished(import_all(&db, &word_list(&entry_lines(15))));

    assert_eq!(summary.generation, 2);
    assert_eq!(total(&db, "entry"), 15);
    assert_eq!(count(&db, "entry", 2), 15);
}

#[test]
fn recovery_restarts_once_and_then_gives_up() {
    let db = database();
    assert_eq!(recovery(&db).expect("reads"), Recovery::Nothing);

    let mut first = slow_import(900);
    run_until_rows_exist(&mut first, &db);
    drop(first);
    assert_eq!(recovery(&db).expect("reads"), Recovery::Restart);

    let mut second = slow_import(900);
    run_until_rows_exist(&mut second, &db);
    drop(second);
    assert_eq!(recovery(&db).expect("reads"), Recovery::Interrupted);

    finished(import_all(&db, &word_list(&entry_lines(5))));
    assert_eq!(recovery(&db).expect("reads"), Recovery::Nothing);
}

#[test]
fn an_import_killed_before_its_first_commit_leaves_no_marker() {
    let db = database();
    let mut import = slow_import(900);
    // Start and Prepare run, and the Import phase has not begun.
    for _ in 0..2 {
        assert!(matches!(import.step(&db), Outcome::Working(_)));
    }
    drop(import);
    assert_eq!(recovery(&db).expect("reads"), Recovery::Nothing);
    assert_eq!(total(&db, "entry"), 0);
}

// =========================================================
// Acceptance
// =========================================================

fn assert_not_a_word_list(text: &str, fragment: &str) {
    let db = database();
    let error = failed(import_all(&db, text));
    assert!(
        matches!(error, ImportError::NotAWordList(_)),
        "{error:?} for {text:?}"
    );
    assert!(error.to_string().contains(fragment), "{error}");
    assert_eq!(total(&db, "entry"), 0);
    assert_eq!(meta_get(&db, META_ACTIVE_GEN).expect("reads"), None);
}

#[test]
fn a_text_without_the_version_line_is_refused() {
    assert_not_a_word_list(
        &format!("# License: l\n{}\n", entry_lines(3).join("\n")),
        "Version and License",
    );
}

#[test]
fn a_text_without_the_license_line_is_refused() {
    assert_not_a_word_list(
        &format!("# Version: v\n{}\n", entry_lines(3).join("\n")),
        "Version and License",
    );
}

#[test]
fn a_header_without_entries_is_refused() {
    assert_not_a_word_list("# Version: v\n# License: l\n", "no entries");
}

#[test]
fn an_empty_file_is_refused() {
    assert_not_a_word_list("", "Version and License");
}

#[test]
fn a_binary_file_is_refused() {
    let db = database();
    let bytes: Vec<u8> = (0..5000_u32).map(|n| (n % 251) as u8).collect();
    let mut import = Import::new(source::open(bytes), TickingClock::frozen(), info());
    let error = failed(run(&mut import, &db).0);
    assert!(
        matches!(
            error,
            ImportError::NotAWordList(_) | ImportError::TooManyMalformed { .. }
        ),
        "{error:?}"
    );
}

#[test]
fn one_malformed_line_in_a_hundred_refuses_the_file() {
    let db = database();
    let mut lines = entry_lines(99);
    lines.push("no separator here".to_owned());
    let text = format!("# Version: v\n# License: l\n{}\n", lines.join("\n"));
    let error = failed(import_all(&db, &text));
    match error {
        ImportError::TooManyMalformed {
            malformed,
            total,
            first,
        } => {
            assert_eq!((malformed, total), (1, 100));
            assert!(first.contains("line 102"), "{first}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn one_malformed_line_in_two_hundred_is_skipped() {
    let db = database();
    let mut lines = entry_lines(199);
    lines.push("no separator here".to_owned());
    let text = format!("# Version: v\n# License: l\n{}\n", lines.join("\n"));
    let summary = finished(import_all(&db, &text));
    assert_eq!(summary.counts.lines, 199);
    assert_eq!(summary.counts.malformed, 1);
    assert_eq!(count(&db, "entry", 1), 199);
}

#[test]
fn a_line_with_unequal_parts_is_malformed() {
    let db = database();
    let mut lines = entry_lines(299);
    lines.push("a | b :: c".to_owned());
    let text = format!("# Version: v\n# License: l\n{}\n", lines.join("\n"));
    assert_eq!(finished(import_all(&db, &text)).counts.malformed, 1);
}

#[test]
fn a_line_of_invalid_utf8_is_malformed() {
    let db = database();
    let mut bytes = b"# Version: v\n# License: l\n".to_vec();
    for line in entry_lines(299) {
        bytes.extend_from_slice(line.as_bytes());
        bytes.push(b'\n');
    }
    bytes.extend_from_slice(b"Ker\xFFl :: x\n");
    let mut import = Import::new(source::open(bytes), TickingClock::frozen(), info());
    let summary = finished(run(&mut import, &db).0);
    assert_eq!(summary.counts.malformed, 1);
}

#[test]
fn a_header_that_promises_more_lines_than_the_file_has_is_incomplete() {
    let db = database();
    let lines = entry_lines(10);
    let text = word_list(&lines).replace("(10 main", "(11 main");
    match failed(import_all(&db, &text)) {
        ImportError::Incomplete(why) => assert!(why.contains("11") && why.contains("10"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(total(&db, "entry"), 0);
}

#[test]
fn a_header_that_promises_more_translations_than_the_file_has_is_incomplete() {
    let db = database();
    let text = word_list(&entry_lines(10)).replace("20 entries", "21 entries");
    match failed(import_all(&db, &text)) {
        ImportError::Incomplete(why) => assert!(why.contains("21") && why.contains("20"), "{why}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_file_cut_in_the_middle_is_refused() {
    let db = database();
    let text = word_list(&entry_lines(200));
    let cut = &text[..text.len() / 2];
    let error = failed(import_all(&db, cut));
    assert!(matches!(error, ImportError::Incomplete(_)), "{error:?}");
}

#[test]
fn a_truncated_archive_fails_with_a_read_error() {
    let db = database();
    let mut archive = gzip(&word_list(&entry_lines(500)));
    archive.truncate(archive.len() / 2);
    let mut import = Import::new(source::open(archive), TickingClock::frozen(), info());
    let error = failed(run(&mut import, &db).0);
    assert!(matches!(error, ImportError::Read(_)), "{error:?}");
    assert_eq!(total(&db, "entry"), 0);
}

#[test]
fn text_past_the_cap_is_not_a_word_list() {
    let db = database();
    let text = word_list(&entry_lines(500));
    let mut import = Import::new(
        source::open_capped(text.into_bytes(), 2000),
        TickingClock::frozen(),
        info(),
    );
    let error = failed(run(&mut import, &db).0);
    assert!(matches!(error, ImportError::NotAWordList(_)), "{error:?}");
    assert_eq!(total(&db, "entry"), 0);
}

// =========================================================
// Clean-up
// =========================================================

fn drain(db: &impl Sql, which: Leftovers) -> usize {
    let mut calls = 0;
    while clean_up(db, which).expect("the clean-up runs") > 0 {
        calls += 1;
        assert!(calls < 1000);
    }
    calls
}

#[test]
fn clean_up_removes_a_generation_in_chunks_of_at_most_the_chunk_size() {
    let db = database();
    // 3000 lines make 12000 terms and 3000 entries.
    finished(import_all(&db, &word_list(&entry_lines(3000))));
    let terms = total(&db, "term");
    assert!(terms > 2 * CLEAN_UP_ROWS);

    // The entries have single-word keys, so the word table is empty and
    // the first chunk comes from the term table.
    let first = clean_up(&db, Leftovers::Above(0)).expect("the clean-up runs");
    assert_eq!(first as i64, CLEAN_UP_ROWS);
    let calls = 1 + drain(&db, Leftovers::Above(0));
    assert!(calls as i64 >= terms / CLEAN_UP_ROWS, "{calls} calls");
    for table in ["entry", "term", "word"] {
        assert_eq!(total(&db, table), 0, "{table}");
    }
}

#[test]
fn clean_up_below_keeps_the_generation_named_and_the_ones_above() {
    let db = database();
    finished(import_all(&db, &word_list(&entry_lines(10))));
    let mut second = import_of(&word_list(&entry_lines(10)));
    loop {
        match second.step(&db) {
            Outcome::Working(progress) if progress.phase == Phase::Switch => break,
            Outcome::Working(_) => {}
            other => panic!("{other:?}"),
        }
    }
    // Generation 2 is complete but not switched to. Cleaning below it
    // removes generation 1 only.
    drain(&db, Leftovers::Below(2));
    assert_eq!(count(&db, "entry", 1), 0);
    assert_eq!(count(&db, "term", 1), 0);
    assert_eq!(count(&db, "entry", 2), 10);
    assert_eq!(count(&db, "term", 2), 40);
}

#[test]
fn clean_up_above_keeps_the_generation_named_and_the_ones_below() {
    let db = database();
    finished(import_all(&db, &word_list(&entry_lines(10))));
    let mut second = import_of(&word_list(&entry_lines(10)));
    loop {
        match second.step(&db) {
            Outcome::Working(progress) if progress.phase == Phase::Switch => break,
            Outcome::Working(_) => {}
            other => panic!("{other:?}"),
        }
    }
    drain(&db, Leftovers::Above(1));
    assert_eq!(count(&db, "entry", 1), 10);
    assert_eq!(count(&db, "term", 1), 40);
    assert_eq!(total(&db, "entry"), 10);
    assert_eq!(total(&db, "term"), 40);
    assert_eq!(total(&db, "word"), count(&db, "word", 1));
}

#[test]
fn clean_up_of_an_empty_database_removes_nothing() {
    let db = database();
    assert_eq!(clean_up(&db, Leftovers::Above(0)).expect("runs"), 0);
    assert_eq!(clean_up(&db, Leftovers::Below(5)).expect("runs"), 0);
}

#[test]
fn a_clean_up_in_the_finish_phase_ends_in_steps() {
    let db = database();
    finished(import_all(&db, &word_list(&entry_lines(3000))));
    let mut second = Import::new(
        source::open(word_list(&entry_lines(10)).into_bytes()),
        TickingClock::every(Duration::from_millis(60)),
        info(),
    );
    let (outcome, steps) = run(&mut second, &db);
    finished(outcome);
    assert!(steps > 4, "{steps}");
    assert_eq!(total(&db, "entry"), 10);
}

// =========================================================
// Recovery of the status
// =========================================================

#[test]
fn a_missing_failure_record_reads_as_none() {
    let db = database();
    assert_eq!(last_failure(&db).expect("reads"), None);
}

// =========================================================
// Statement sizes
// =========================================================

/// The most rows of a table that one statement may carry before SQLite
/// refuses it for its instruction count.
fn most_rows_per_statement(db: &SqlHandle, template: &Template) -> usize {
    let row = |rows: usize| -> (String, Vec<SqlValue>) {
        let params = (0..rows)
            .flat_map(|index| {
                (0..template.parameters).map(move |column| {
                    if column == 0 && template.prefix.contains("INTO entry") {
                        SqlValue::Integer(index as i64 + 1)
                    } else {
                        SqlValue::Integer(0)
                    }
                })
            })
            .collect();
        (template.statement(rows), params)
    };
    let fits = |rows: usize| {
        let (sql, params) = row(rows);
        db.execute("BEGIN", &[]).expect("begins");
        let result = db.execute(&sql, &params);
        db.execute("ROLLBACK", &[]).expect("rolls back");
        result.is_ok()
    };
    let (mut low, mut high) = (1, 2);
    while high < 5000 && fits(high) {
        low = high;
        high *= 2;
    }
    while high - low > 1 {
        let middle = (low + high) / 2;
        if fits(middle) {
            low = middle;
        } else {
            high = middle;
        }
    }
    low
}

#[test]
fn statement_sizes_stay_under_the_instruction_limit() {
    let db = database();
    let templates = Templates::new(1);
    for (name, template) in [
        ("entry", &templates.entry),
        ("term", &templates.term),
        ("word", &templates.word),
    ] {
        let most = most_rows_per_statement(&db, template);
        println!(
            "{name}: configured {} rows, at most {most}",
            template.rows_per_statement
        );
        // The host's limit varies by a few instructions with SQLite's
        // allocator, so the configured size keeps a wide margin.
        assert!(
            template.rows_per_statement * 100 <= most * 60,
            "{name}: {} rows are too close to the {most} that compile",
            template.rows_per_statement
        );
    }
}

// =========================================================
// Deactivation
// =========================================================

#[test]
fn deactivating_clears_the_facts_and_leaves_the_rows_for_the_clean_up() {
    let db = database();
    finished(import_all(&db, &word_list(&entry_lines(10))));
    deactivate(&db).expect("deactivates");
    assert_eq!(total(&db, "meta"), 0);
    assert_eq!(total(&db, "entry"), 10);
    drain(&db, Leftovers::Below(i64::MAX));
    assert_eq!(total(&db, "entry"), 0);
    assert_eq!(total(&db, "term"), 0);
}
