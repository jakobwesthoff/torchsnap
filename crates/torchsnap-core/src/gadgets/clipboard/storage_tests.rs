// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::gadgets::clipboard::schema::MIGRATION_001;

/// Build a `SharedState` backed by a temp directory. The
/// TempDir is returned so the caller keeps it alive for the
/// duration of the test.
fn test_state() -> (SharedState, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("create temp dir");
    let sql = SqlStorage::open(dir.path().join("clipboard.sqlite3"), &[MIGRATION_001])
        .expect("open test db");
    let files = FileStorage::new(dir.path().join("files"));
    let state = SharedState { sql, files };
    (state, dir)
}

/// Store a text entry and pin its `captured_at` so ordering
/// assertions do not depend on insertion timing, which has only
/// millisecond resolution and would otherwise tie.
fn store_text(state: &SharedState, id: &str, text: &str, captured_at: &str) {
    let formats = vec![CapturedFormat {
        format: "text".to_owned(),
        data: text.as_bytes().to_vec(),
    }];
    state
        .store_entry(id, text, &formats)
        .expect("store test entry");
    state
        .sql
        .execute(
            "UPDATE clipboard_entries SET captured_at = ?2 WHERE id = ?1",
            &[SqlValue::from(id), SqlValue::from(captured_at)],
        )
        .expect("pin captured_at");
}

/// Store the six `claude --resume` entries from a real history,
/// oldest first, so both ordering and matching can be asserted.
fn store_resume_history(state: &SharedState) {
    let entries = [
        (
            "e1",
            "claude --resume c764a17e-1fc7-4737-b98a-c9a4aa3eddd0",
            "2026-08-17T16:10:07.754Z",
        ),
        (
            "e2",
            "claude --resume 0ba724c1-569c-453b-8a23-83309bfdcb4f",
            "2026-08-19T11:58:52.990Z",
        ),
        (
            "e3",
            "claude --resume ba3edf90-f34c-4097-be05-45a96255bd36",
            "2026-09-01T11:21:37.250Z",
        ),
        (
            "e4",
            "claude --resume 979713a6-1365-4f40-92fd-ba04599f175f",
            "2026-09-03T09:39:32.556Z",
        ),
        (
            "e5",
            "claude --resume 84f2311c-502b-4957-ab88-cee40d5be444",
            "2026-09-03T09:40:35.523Z",
        ),
        (
            "e6",
            "claude --resume 90c805ea-38cb-4a1b-893a-5fc7880de861",
            "2026-09-03T09:41:27.710Z",
        ),
    ];
    for (id, text, captured_at) in entries {
        store_text(state, id, text, captured_at);
    }
}

fn ids(entries: &[ClipboardListEntry]) -> Vec<&str> {
    entries.iter().map(|e| e.id.as_str()).collect()
}

// -----------------------------------------------------
// Retention
// -----------------------------------------------------

fn store_now(state: &SharedState, id: &str, text: &str) {
    let formats = vec![CapturedFormat {
        format: "text".to_owned(),
        data: text.as_bytes().to_vec(),
    }];
    state
        .store_entry(id, text, &formats)
        .expect("store test entry");
}

#[test]
fn retention_deletes_entries_older_than_the_period_only() {
    let (state, _dir) = test_state();
    store_text(&state, "old", "from long ago", "2020-01-01T00:00:00.000Z");
    store_now(&state, "new", "from just now");

    state.delete_expired_entries(30).expect("cleanup runs");

    let remaining = state.search_history(None).expect("history loads");
    assert_eq!(ids(&remaining), vec!["new"]);
}

#[test]
fn retention_of_zero_days_keeps_todays_entries() {
    let (state, _dir) = test_state();
    store_now(&state, "new", "from just now");

    state.delete_expired_entries(0).expect("cleanup runs");

    let remaining = state.search_history(None).expect("history loads");
    assert_eq!(ids(&remaining), vec!["new"]);
}

// -----------------------------------------------------
// Rows and files stay consistent when an operation fails
// -----------------------------------------------------

fn image(data: &[u8]) -> CapturedFormat {
    CapturedFormat {
        format: "image".to_owned(),
        data: data.to_vec(),
    }
}

fn store_image(state: &SharedState, id: &str, data: &[u8]) {
    state
        .store_entry(id, "Image (1×1)", &[image(data)])
        .expect("store image entry");
}

fn stored_files(state: &SharedState) -> usize {
    state.files.entries().count()
}

fn pasted_formats(state: &SharedState, id: &str) -> Vec<(String, Vec<u8>)> {
    state
        .load_captured_formats(id)
        .expect("formats load")
        .into_iter()
        .map(|f| (f.format, f.data))
        .collect()
}

/// Make every delete of an entry fail, as a full disk or a locked
/// database would.
fn block_entry_deletes(state: &SharedState) {
    state
        .sql
        .execute(
            "CREATE TRIGGER block_delete BEFORE DELETE ON clipboard_entries
                 BEGIN SELECT RAISE(ABORT, 'blocked'); END",
            &[],
        )
        .expect("create blocking trigger");
}

#[test]
fn a_failed_file_write_stores_no_entry() {
    let (state, dir) = test_state();
    std::fs::write(
        dir.path().join("files"),
        b"a file where the directory belongs",
    )
    .expect("block the file storage");

    let result = state.store_entry("e1", "Image (1×1)", &[image(b"png")]);

    assert!(result.is_err());
    assert!(ids(&state.search_history(None).expect("history loads")).is_empty());
}

#[test]
fn a_failed_file_write_removes_the_files_already_written() {
    let (state, dir) = test_state();
    let image_shard = StorageKey::new("e1-image")[..2].to_owned();
    let text_shard = StorageKey::new("e1-text")[..2].to_owned();
    assert_ne!(image_shard, text_shard, "the test needs separate shards");
    std::fs::create_dir_all(dir.path().join("files")).expect("create file storage");
    std::fs::write(dir.path().join("files").join(&text_shard), b"blocker")
        .expect("block the text shard");
    let large_text = CapturedFormat {
        format: "text".to_owned(),
        data: vec![b'x'; INLINE_STORAGE_MAX_BYTES + 1],
    };

    let result = state.store_entry("e1", "xxx", &[image(b"png"), large_text]);

    assert!(result.is_err());
    assert_eq!(stored_files(&state), 0);
}

#[test]
fn a_failed_delete_keeps_the_entry_pastable() {
    let (state, _dir) = test_state();
    store_image(&state, "e1", b"png");
    block_entry_deletes(&state);

    assert!(state.delete_entry("e1").is_err());

    assert_eq!(
        pasted_formats(&state, "e1"),
        [("image".to_owned(), b"png".to_vec())]
    );
}

#[test]
fn a_failed_clear_keeps_the_entries_pastable() {
    let (state, _dir) = test_state();
    store_image(&state, "e1", b"png");
    block_entry_deletes(&state);

    assert!(state.clear_all().is_err());

    assert_eq!(
        pasted_formats(&state, "e1"),
        [("image".to_owned(), b"png".to_vec())]
    );
}

#[test]
fn a_failed_retention_cleanup_keeps_the_entries_pastable() {
    let (state, _dir) = test_state();
    store_image(&state, "old", b"png");
    state
        .sql
        .execute(
            "UPDATE clipboard_entries SET captured_at = '2020-01-01T00:00:00.000Z'",
            &[],
        )
        .expect("age the entry");
    block_entry_deletes(&state);

    assert!(state.delete_expired_entries(30).is_err());

    assert_eq!(
        pasted_formats(&state, "old"),
        [("image".to_owned(), b"png".to_vec())]
    );
}

#[test]
fn orphan_files_are_removed_and_other_files_kept() {
    let (state, dir) = test_state();
    store_image(&state, "kept", b"png");
    let orphan_png = StorageKey::new("gone-image");
    let orphan_bin = StorageKey::new("gone-text");
    state
        .files
        .store(&orphan_png, b"png", "png")
        .expect("store orphan");
    state
        .files
        .store(&orphan_bin, b"bin", "bin")
        .expect("store orphan");
    // Files the clipboard never writes: a name that is no storage
    // key, and a key in a shard directory it does not belong to.
    let files_dir = dir.path().join("files");
    let stray_shard = files_dir.join("zz");
    std::fs::create_dir_all(&stray_shard).expect("create stray shard");
    std::fs::write(stray_shard.join("x.tmp"), b"stray").expect("write stray file");
    let misplaced = StorageKey::new("misplaced");
    std::fs::write(
        stray_shard.join(format!("{}.png", &*misplaced)),
        b"misplaced",
    )
    .expect("write misplaced file");

    let removed = state.remove_orphan_files().expect("sweep runs");

    assert_eq!(removed, 2);
    assert!(
        state
            .files
            .load(&orphan_png, "png")
            .expect("loads")
            .is_none()
    );
    assert!(
        state
            .files
            .load(&orphan_bin, "bin")
            .expect("loads")
            .is_none()
    );
    assert_eq!(
        pasted_formats(&state, "kept"),
        [("image".to_owned(), b"png".to_vec())]
    );
    assert!(stray_shard.join("x.tmp").exists());
    assert!(stray_shard.join(format!("{}.png", &*misplaced)).exists());
}

#[test]
fn opening_the_state_removes_orphan_files() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let orphan = StorageKey::new("gone-image");
    FileStorage::new(dir.path().join("files"))
        .store(&orphan, b"png", "png")
        .expect("store orphan");

    let state = SharedState::open(dir.path()).expect("state opens");

    assert!(state.files.load(&orphan, "png").expect("loads").is_none());
    assert!(dir.path().join("sql").join("clipboard.sqlite3").exists());
}

#[cfg(unix)]
use torchsnap_test_support::ReadOnlyDir;

#[cfg(unix)]
#[test]
fn opening_the_state_survives_a_sweep_that_fails() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let files = FileStorage::new(dir.path().join("files"));
    let orphan = StorageKey::new("gone-image");
    files.store(&orphan, b"png", "png").expect("store orphan");
    let shard = files
        .resolve(&orphan, "png")
        .parent()
        .expect("shard")
        .to_owned();
    let _read_only = ReadOnlyDir::new(shard);

    let state = SharedState::open(dir.path()).expect("state opens despite the sweep");

    assert!(state.files.load(&orphan, "png").expect("loads").is_some());
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_deleted_does_not_keep_its_entry() {
    let (state, _dir) = test_state();
    store_image(&state, "e1", b"png");
    let key = StorageKey::new("e1-image");
    let shard = state
        .files
        .resolve(&key, "png")
        .parent()
        .expect("shard")
        .to_owned();
    let _read_only = ReadOnlyDir::new(shard);

    state.delete_entry("e1").expect("delete runs");

    assert!(ids(&state.search_history(None).expect("history loads")).is_empty());
    assert!(state.files.load(&key, "png").expect("loads").is_some());
}

#[test]
fn opening_the_state_reports_a_database_that_cannot_be_opened() {
    let dir = tempfile::tempdir().expect("create temp dir");
    std::fs::write(
        dir.path().join("sql"),
        b"a file where the directory belongs",
    )
    .expect("block the database directory");

    assert!(SharedState::open(dir.path()).is_err());
}

// -----------------------------------------------------
// Files follow their entries
// -----------------------------------------------------

#[test]
fn retention_deletes_the_files_of_expired_entries_only() {
    let (state, _dir) = test_state();
    store_image(&state, "old", b"old png");
    store_image(&state, "new", b"new png");
    state
        .sql
        .execute(
            "UPDATE clipboard_entries SET captured_at = '2020-01-01T00:00:00.000Z'
                 WHERE id = 'old'",
            &[],
        )
        .expect("age the entry");

    state.delete_expired_entries(30).expect("cleanup runs");

    assert_eq!(stored_files(&state), 1);
    assert_eq!(
        pasted_formats(&state, "new"),
        [("image".to_owned(), b"new png".to_vec())]
    );
}

#[test]
fn deleting_an_entry_deletes_its_files() {
    let (state, _dir) = test_state();
    store_image(&state, "e1", b"png");
    store_image(&state, "e2", b"other png");

    state.delete_entry("e1").expect("delete runs");

    assert_eq!(stored_files(&state), 1);
    assert_eq!(
        ids(&state.search_history(None).expect("history loads")),
        ["e2"]
    );
}

#[test]
fn clearing_deletes_all_files() {
    let (state, _dir) = test_state();
    store_image(&state, "e1", b"png");
    store_image(&state, "e2", b"other png");

    state.clear_all().expect("clear runs");

    assert_eq!(stored_files(&state), 0);
    assert!(ids(&state.search_history(None).expect("history loads")).is_empty());
}

#[test]
fn a_duplicate_bumps_the_existing_entry_without_writing_files() {
    let (state, _dir) = test_state();
    store_image(&state, "e1", b"png");

    let created = state
        .store_entry("e2", "Image (1×1)", &[image(b"png")])
        .expect("store duplicate");

    assert!(!created);
    assert_eq!(stored_files(&state), 1);
    assert_eq!(
        ids(&state.search_history(None).expect("history loads")),
        ["e1"]
    );
}

// -----------------------------------------------------
// Queries that previously failed with an FTS5 syntax error
// -----------------------------------------------------

#[test]
fn search_with_hyphenated_flag_matches() {
    let (state, _dir) = test_state();
    store_resume_history(&state);

    let results = state
        .search_history(Some("claude --resume"))
        .expect("hyphenated query must not be an FTS5 syntax error");
    assert_eq!(results.len(), 6);
}

#[test]
fn search_while_typing_a_flag_keeps_matching() {
    let (state, _dir) = test_state();
    store_resume_history(&state);

    // Each of these is a keystroke on the way to "claude --resume".
    // None of them may error or drop to zero results.
    for prefix in [
        "c",
        "claude",
        "claude ",
        "claude -",
        "claude --",
        "claude --res",
    ] {
        let results = state
            .search_history(Some(prefix))
            .unwrap_or_else(|e| panic!("query {prefix:?} failed: {e}"));
        assert_eq!(results.len(), 6, "query {prefix:?} lost results");
    }
}

#[test]
fn search_by_uuid_fragment_matches() {
    let (state, _dir) = test_state();
    store_resume_history(&state);

    let results = state
        .search_history(Some("979713a6-1365"))
        .expect("uuid fragment must not be an FTS5 syntax error");
    assert_eq!(ids(&results), vec!["e4"]);
}

#[test]
fn search_with_url_punctuation_matches() {
    let (state, _dir) = test_state();
    store_text(
        &state,
        "u1",
        "https://example.com/foo/bar",
        "2026-09-01T10:00:00.000Z",
    );

    for query in ["https://example.com", "example.com", "example.com/foo"] {
        let results = state
            .search_history(Some(query))
            .unwrap_or_else(|e| panic!("query {query:?} failed: {e}"));
        assert_eq!(ids(&results), vec!["u1"], "query {query:?}");
    }
}

#[test]
fn search_with_code_punctuation_matches() {
    let (state, _dir) = test_state();
    store_text(
        &state,
        "c1",
        "fn main() { let x = 1; }",
        "2026-09-01T10:00:00.000Z",
    );

    for query in ["fn main()", "main() {", "x = 1"] {
        let results = state
            .search_history(Some(query))
            .unwrap_or_else(|e| panic!("query {query:?} failed: {e}"));
        assert_eq!(ids(&results), vec!["c1"], "query {query:?}");
    }
}

#[test]
fn search_with_unbalanced_quote_matches() {
    let (state, _dir) = test_state();
    store_text(&state, "q1", "quoted text", "2026-09-01T10:00:00.000Z");

    let results = state
        .search_history(Some("\"quoted"))
        .expect("unbalanced quote must not be an FTS5 syntax error");
    assert_eq!(ids(&results), vec!["q1"]);
}

#[test]
fn search_for_an_fts_keyword_matches_the_literal_word() {
    let (state, _dir) = test_state();
    store_text(&state, "k1", "this AND that", "2026-09-01T10:00:00.000Z");
    store_text(&state, "k2", "unrelated entry", "2026-09-01T11:00:00.000Z");

    let results = state
        .search_history(Some("AND"))
        .expect("keyword must not be an FTS5 syntax error");
    assert_eq!(ids(&results), vec!["k1"]);
}

// -----------------------------------------------------
// Result ordering: most recent first, never relevance
// -----------------------------------------------------

#[test]
fn search_results_are_ordered_most_recent_first() {
    let (state, _dir) = test_state();
    store_resume_history(&state);

    let results = state.search_history(Some("resume")).expect("search");
    assert_eq!(ids(&results), vec!["e6", "e5", "e4", "e3", "e2", "e1"]);
}

#[test]
fn unfiltered_results_are_ordered_most_recent_first() {
    let (state, _dir) = test_state();
    store_resume_history(&state);

    let results = state.search_history(None).expect("search");
    assert_eq!(ids(&results), vec!["e6", "e5", "e4", "e3", "e2", "e1"]);
}

#[test]
fn recency_beats_relevance() {
    let (state, _dir) = test_state();
    // The short entry is the stronger bm25 match (higher term
    // density, shorter document) but the older one, so ordering
    // by relevance would put it first.
    store_text(&state, "short", "resume", "2026-08-01T10:00:00.000Z");
    store_text(
        &state,
        "long",
        "a much longer entry that also mentions resume somewhere inside it",
        "2026-09-01T10:00:00.000Z",
    );

    let results = state.search_history(Some("resume")).expect("search");
    assert_eq!(ids(&results), vec!["long", "short"]);
}

#[test]
fn bumping_a_duplicate_moves_it_to_the_top_of_search_results() {
    let (state, _dir) = test_state();
    store_text(&state, "old", "resume one", "2026-08-01T10:00:00.000Z");
    store_text(&state, "new", "resume two", "2026-09-01T10:00:00.000Z");

    // Re-copying "resume one" bumps the existing entry rather than
    // inserting a new one, which must reorder search results too.
    let formats = vec![CapturedFormat {
        format: "text".to_owned(),
        data: b"resume one".to_vec(),
    }];
    let created = state
        .store_entry("ignored", "resume one", &formats)
        .expect("bump existing entry");
    assert!(!created, "identical content must bump, not insert");

    let results = state.search_history(Some("resume")).expect("search");
    assert_eq!(ids(&results), vec!["old", "new"]);
}

// -----------------------------------------------------
// Empty and separator-only queries
// -----------------------------------------------------

#[test]
fn empty_query_returns_the_full_history() {
    let (state, _dir) = test_state();
    store_resume_history(&state);

    assert_eq!(state.search_history(Some("")).expect("search").len(), 6);
}

#[test]
fn separator_only_query_returns_the_full_history() {
    let (state, _dir) = test_state();
    store_resume_history(&state);

    for query in ["-", "---", "://", "   "] {
        let results = state
            .search_history(Some(query))
            .unwrap_or_else(|e| panic!("query {query:?} failed: {e}"));
        assert_eq!(results.len(), 6, "query {query:?}");
    }
}

// -----------------------------------------------------
// Matching semantics
// -----------------------------------------------------

#[test]
fn search_is_case_insensitive() {
    let (state, _dir) = test_state();
    store_text(&state, "m1", "ClipboardManager", "2026-09-01T10:00:00.000Z");

    for query in ["clipboardmanager", "CLIPBOARDMANAGER", "ClipboardManager"] {
        let results = state
            .search_history(Some(query))
            .unwrap_or_else(|e| panic!("query {query:?} failed: {e}"));
        assert_eq!(ids(&results), vec!["m1"], "query {query:?}");
    }
}

#[test]
fn search_matches_token_prefixes_but_not_infixes() {
    let (state, _dir) = test_state();
    store_text(&state, "m1", "ClipboardManager", "2026-09-01T10:00:00.000Z");

    assert_eq!(
        ids(&state.search_history(Some("clip")).expect("search")),
        vec!["m1"]
    );
    // Documents the standing limitation: FTS5 indexes whole tokens,
    // so a fragment from the middle of a word does not match.
    assert!(
        state
            .search_history(Some("board"))
            .expect("search")
            .is_empty()
    );
}

#[test]
fn multiple_terms_are_anded() {
    let (state, _dir) = test_state();
    store_text(&state, "a1", "alpha beta", "2026-09-01T10:00:00.000Z");
    store_text(&state, "a2", "alpha gamma", "2026-09-01T11:00:00.000Z");

    assert_eq!(
        ids(&state.search_history(Some("alpha beta")).expect("search")),
        vec!["a1"]
    );
    assert!(
        state
            .search_history(Some("alpha delta"))
            .expect("search")
            .is_empty()
    );
}

#[test]
fn search_matches_diacritics_case_and_accent_insensitively() {
    let (state, _dir) = test_state();
    store_text(
        &state,
        "d1",
        "Grüße aus München",
        "2026-09-01T10:00:00.000Z",
    );

    for query in ["München", "munchen", "MÜNCHEN"] {
        let results = state
            .search_history(Some(query))
            .unwrap_or_else(|e| panic!("query {query:?} failed: {e}"));
        assert_eq!(ids(&results), vec!["d1"], "query {query:?}");
    }
}

#[test]
fn search_with_no_match_returns_empty() {
    let (state, _dir) = test_state();
    store_resume_history(&state);

    assert!(
        state
            .search_history(Some("nonexistentterm"))
            .expect("search")
            .is_empty()
    );
}

// ---- failing database --------------------------------

fn text_format(text: &str) -> CapturedFormat {
    CapturedFormat {
        format: "text".to_owned(),
        data: text.as_bytes().to_vec(),
    }
}

/// A state whose `table` is gone, so every statement that reads or
/// writes it fails.
fn state_without(table: &str) -> (SharedState, tempfile::TempDir) {
    let (state, dir) = test_state();
    state
        .sql
        .execute(&format!("DROP TABLE {table}"), &[])
        .expect("drop the table");
    (state, dir)
}

/// Asserts that `error` names `operation` first and carries the
/// database's own complaint about the missing table.
fn assert_failed_at(operation: &str, error: anyhow::Error) {
    let chain = format!("{error:#}");
    assert!(
        chain.starts_with(&format!("{operation}: ")),
        "expected the chain to start with `{operation}`: {chain}"
    );
    assert!(chain.contains("no such table"), "{chain}");
}

#[test]
fn a_failing_history_search_names_the_search() {
    let (state, _dir) = state_without("clipboard_content");

    assert_failed_at(
        "select the history entries",
        state.search_history(None).expect_err("the table is gone"),
    );
    assert_failed_at(
        "select the history entries matching the search",
        state
            .search_history(Some("abc"))
            .expect_err("the table is gone"),
    );
}

#[test]
fn a_failing_entry_lookup_names_the_entry_load() {
    let (state, _dir) = state_without("clipboard_entries");

    assert_failed_at(
        "load the clipboard entry",
        state.load_full_entry("e1").expect_err("the table is gone"),
    );
}

#[test]
fn a_failing_store_names_the_statement_that_failed() {
    let (state, _dir) = state_without("clipboard_entries");
    assert_failed_at(
        "look up an entry with the same content",
        state
            .store_entry("e1", "text", &[text_format("hello")])
            .expect_err("the table is gone"),
    );

    let (state, _dir) = state_without("clipboard_display");
    assert_failed_at(
        "insert the display text",
        state
            .store_entry("e1", "text", &[text_format("hello")])
            .expect_err("the table is gone"),
    );

    let (state, _dir) = state_without("clipboard_content");
    assert_failed_at(
        "insert the content of the text format",
        state
            .store_entry("e1", "text", &[text_format("hello")])
            .expect_err("the table is gone"),
    );
}

#[test]
fn a_failing_delete_names_what_it_was_deleting() {
    let (state, _dir) = state_without("clipboard_content");

    assert_failed_at(
        "delete the clipboard entry",
        state.delete_entry("e1").expect_err("the table is gone"),
    );
    assert_failed_at(
        "delete the expired entries",
        state
            .delete_expired_entries(30)
            .expect_err("the table is gone"),
    );
    assert_failed_at(
        "clear the clipboard history",
        state.clear_all().expect_err("the table is gone"),
    );
    assert_failed_at(
        "list the file keys the database references",
        state.remove_orphan_files().expect_err("the table is gone"),
    );
}

#[test]
fn a_failing_statistics_query_names_the_figure_it_computes() {
    let (state, _dir) = state_without("clipboard_entries");
    assert_failed_at(
        "count the entries",
        state.stats().expect_err("the table is gone"),
    );

    let (state, _dir) = state_without("clipboard_content");
    assert_failed_at(
        "count the entries per format",
        state.stats().expect_err("the table is gone"),
    );
}

#[test]
fn a_failing_touch_names_the_timestamp_bump() {
    let (state, _dir) = state_without("clipboard_entries");

    assert_failed_at(
        "bump the timestamp of the entry",
        state.touch_entry("e1").expect_err("the table is gone"),
    );
}

#[test]
fn a_content_query_that_fails_logs_the_cause_and_loads_the_entry_without_formats() {
    let (state, _dir) = test_state();
    store_text(&state, "e1", "hello", "2024-01-01T00:00:00.000Z");
    // The lookup of the entry itself must still work, so only the
    // content table goes.
    state
        .sql
        .execute("DROP TABLE clipboard_content", &[])
        .expect("drop the table");

    let mut entry = None;
    let records = torchsnap_test_support::log_capture::capture(|| {
        entry = state.load_full_entry("e1").expect("the entry loads");
    });

    let entry = entry.expect("the entry exists");
    assert!(entry.formats.is_empty());
    let warnings: Vec<_> = records
        .iter()
        .filter(|record| record.level == log::Level::Warn)
        .map(|record| record.message.as_str())
        .collect();
    assert_eq!(warnings.len(), 1, "{records:?}");
    assert!(
        warnings[0].starts_with(
            "clipboard: load the formats of entry e1: prepare SQL query: no such table"
        ),
        "{}",
        warnings[0]
    );
}
