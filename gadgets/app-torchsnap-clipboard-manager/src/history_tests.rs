// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::HashMap;
use std::io::Read;
use torchsnap_gadget_sdk::blobs::Blob;
use torchsnap_gadget_sdk::images::ImageFormat;

use torchsnap_gadget_sdk::sql_storage::{SqlHandle, SqlValue};
use torchsnap_gadget_sdk::testing::Fakes;

use super::*;
use crate::index::matching_seqs;
use crate::record::record;
use crate::test_support::*;

fn entries(db: &SqlHandle) -> i64 {
    number(db, "SELECT count(*) FROM clipboard_entries")
}

/// A copy of two formats.
fn captioned(label: &str) -> Vec<ClipItem> {
    vec![
        content(
            ClipFormat::Image(ImageFormat::Png),
            format!("png {label}").as_bytes(),
        ),
        text(label),
    ]
}

/// Asserts that the entry is listed and every format of [`captioned`]
/// reads back.
fn assert_whole(db: &SqlHandle, id: &str, label: &str) {
    let entry = entry(db, id).expect("loads").expect("the entry exists");
    assert_eq!(entry.formats.len(), 2);
    assert_eq!(
        blob_of(db, id, ClipFormat::Image(ImageFormat::Png)),
        Some(format!("png {label}").into_bytes())
    );
    assert_eq!(
        blob_of(db, id, ClipFormat::Text),
        Some(label.as_bytes().to_vec())
    );
    assert_eq!(found(db, label), [label]);
    assert_in_step(db);
}

/// What a paste of the entry gets: each format with its bytes.
fn pasted(db: &SqlHandle, id: &str) -> Vec<(ClipFormat, Vec<u8>)> {
    stored_contents(db, id)
        .expect("the entry can be pasted")
        .iter()
        .map(|item| {
            let mut bytes = Vec::new();
            item.content()
                .reader()
                .read_to_end(&mut bytes)
                .expect("read the content");
            (item.format().clone(), bytes)
        })
        .collect()
}

/// Asserts [`assert_whole`] and that a paste gets every format of the entry.
fn assert_pastable(db: &SqlHandle, id: &str, label: &str) {
    assert_whole(db, id, label);
    let pasted = pasted(db, id);
    assert_eq!(pasted.len(), 2);
    assert!(pasted.contains(&(
        ClipFormat::Image(ImageFormat::Png),
        format!("png {label}").into_bytes()
    )));
    assert!(pasted.contains(&(ClipFormat::Text, label.as_bytes().to_vec())));
}

fn assert_gone(db: &SqlHandle, id: &str) {
    assert_eq!(entry(db, id).expect("loads"), None);
    for format in [ClipFormat::Image(ImageFormat::Png), ClipFormat::Text] {
        assert_eq!(blob_of(db, id, format.clone()), None, "{format:?}");
    }
}

/// One entry of two formats, and its id.
fn one_captioned() -> (SqlHandle, String) {
    let db = database();
    let id = copy(&db, NOW - 40 * DAY, &captioned("apple"));
    (db, id)
}

// =========================================================
// The names and indexes of the schema
// =========================================================

/// Rows and blob keys of a written database hold these names.
#[test]
fn every_format_keeps_the_name_the_database_has_for_it() {
    for (format, name) in [
        (Kind::Text, "text"),
        (Kind::Files, "files"),
        (Kind::Html, "html"),
        (Kind::Rtf, "rtf"),
        (Kind::Image, "image"),
    ] {
        assert_eq!(kind_name(format), name);
        assert_eq!(kind_from_name(name), Some(format));
    }
    assert_eq!(kind_from_name("pdf"), None);
}

#[test]
fn an_entry_without_a_copy_time_is_refused() {
    let db = database();

    let refused = db.execute(
        "INSERT INTO clipboard_entries (id, copied_at, primary_format, title)
         VALUES ('a', NULL, 'text', 'a')",
        &[],
    );

    let message = format!("{:?}", refused.expect_err("the insert is refused"));
    assert!(message.contains("copied_at"), "{message}");
}

#[test]
fn the_statistics_count_the_formats_from_the_index_alone() {
    let db = database();

    let plan: Vec<String> = db
        .query(&format!("EXPLAIN QUERY PLAN {FORMAT_COUNTS}"), &[])
        .expect("the plan is read")
        .iter()
        .filter_map(|row| row.text(3).map(str::to_owned))
        .collect();

    assert!(
        plan.iter()
            .any(|step| step.contains("USING COVERING INDEX clipboard_entries_seq")),
        "{plan:?}"
    );
}

// =========================================================
// The storage time
// =========================================================

#[test]
fn retention_deletes_entries_older_than_the_period_only() {
    let db = database();
    copy_text(&db, NOW, "from long ago");
    db.execute("UPDATE clipboard_entries SET copied_at = 1577836800", &[])
        .expect("age the entry");
    copy_text(&db, NOW, "from just now");

    delete_expired(&db, 30, NOW).expect("cleanup runs");

    assert_eq!(found(&db, ""), ["from just now"]);
}

#[test]
fn retention_of_zero_days_keeps_todays_entries() {
    let db = database();
    copy_text(&db, NOW - 2 * DAY, "from the day before yesterday");
    copy_text(&db, NOW - DAY + 1, "from today");

    delete_expired(&db, 0, NOW).expect("cleanup runs");

    assert_eq!(found(&db, ""), ["from today"]);
}

#[test]
fn a_storage_time_longer_than_the_clock_deletes_nothing() {
    let db = database();
    copy_text(&db, 0, "from the start of the clock");

    delete_expired(&db, u64::MAX, NOW).expect("cleanup runs");

    assert_eq!(entries(&db), 1);
}

#[test]
fn more_expired_entries_than_one_part_takes_go_in_one_run() {
    let db = database();
    let old: Vec<String> = (0..5)
        .map(|n| copy(&db, NOW - 40 * DAY, &captioned(&format!("old {n}"))))
        .collect();
    let new = copy(&db, NOW, &captioned("new"));

    delete_expired_in_parts(&db, 30, NOW, 2).expect("cleanup runs");

    assert_eq!(entries(&db), 1);
    for id in old {
        assert_gone(&db, &id);
    }
    assert_whole(&db, &new, "new");
}

// =========================================================
// A failure leaves no half of a change
// =========================================================

#[test]
fn a_failed_store_leaves_no_entry_content_or_blob() {
    fail_each_statement(
        || {
            let db = database();
            copy_text(&db, NOW, "kept");
            (db, ())
        },
        |db, ()| record(db, &captioned("apple"), None, NOW).map(drop),
        |db, ()| {
            assert_eq!(found(db, ""), ["kept"]);
            assert_eq!(number(db, "SELECT count(*) FROM clipboard_content"), 1);
            assert_in_step(db);
            // A blob left behind would hold its key.
            let id = copy(db, NOW, &captioned("apple"));
            assert_whole(db, &id, "apple");
        },
    );
}

#[test]
fn a_failed_delete_keeps_the_entry_pastable() {
    fail_each_statement(
        one_captioned,
        |db, id| remove(db, id),
        |db, id| assert_pastable(db, id, "apple"),
    );
}

#[test]
fn a_failed_retention_cleanup_keeps_the_entries_pastable() {
    fail_each_statement(
        one_captioned,
        |db, _| delete_expired(db, 30, NOW),
        |db, id| assert_pastable(db, id, "apple"),
    );
}

// =========================================================
// Blobs follow their entries
// =========================================================

#[test]
fn retention_deletes_the_blobs_of_expired_entries_only() {
    let db = database();
    let old = copy(&db, NOW - 40 * DAY, &captioned("old"));
    let new = copy(&db, NOW, &captioned("new"));

    delete_expired(&db, 30, NOW).expect("cleanup runs");

    assert_gone(&db, &old);
    assert_whole(&db, &new, "new");
}

#[test]
fn deleting_an_entry_deletes_its_blobs() {
    let db = database();
    let gone = copy(&db, NOW, &captioned("apple"));
    let kept = copy(&db, NOW, &captioned("banana"));

    remove(&db, &gone).expect("delete runs");

    assert_gone(&db, &gone);
    assert_whole(&db, &kept, "banana");
}

/// Deletes the entries of the stored request in parts of `part`.
fn delete_requested(db: &SqlHandle, part: i64) {
    let before = requested_clear(db)
        .expect("the request is read")
        .expect("a clear was asked for");
    while delete_part(db, before, part).expect("a part goes") == part.unsigned_abs() {}
}

#[test]
fn a_cleared_history_leaves_no_text_and_goes_on() {
    let db = database();
    // The last one has a copy time ahead of the clock.
    let ids: Vec<String> = [0, 1, 2, 3, 1_000 * DAY]
        .into_iter()
        .enumerate()
        .map(|(n, later)| copy(&db, NOW + later, &captioned(&format!("{MARKER} {n}"))))
        .collect();

    request_clear(&db).expect("the request is stored");
    delete_requested(&db, 2);

    assert_eq!(entries(&db), 0);
    for id in &ids {
        assert_gone(&db, id);
    }
    // A term of two characters asks the index of words, one of three the other.
    for term in ["жщ", MARKER] {
        let listed = matching_seqs(&db, term).expect("the search runs");
        assert_eq!(listed.len(), ids.len(), "the parts leave the indexes alone");
    }

    finish_clear(&db).expect("the clear ends");

    assert_eq!(requested_clear(&db), Ok(None));
    assert_eq!(indexes_holding_the_marker(&db), Vec::<&str>::new());
    assert_in_step(&db);

    let next = copy(&db, NOW, &captioned("cherry"));
    assert_whole(&db, &next, "cherry");
    remove(&db, &next).expect("removes through the trigger");
    assert_gone(&db, &next);
    assert_in_step(&db);
}

#[test]
fn entries_moved_or_removed_during_a_clear_leave_the_indexes_in_step() {
    let db = database();
    let ids: Vec<String> = ["apple", "banana", "cherry", "damson"]
        .into_iter()
        .zip(NOW..)
        .map(|(body, at)| copy(&db, at, &captioned(body)))
        .collect();
    request_clear(&db).expect("the request is stored");
    let before = requested_clear(&db).expect("read").expect("asked for");
    delete_part(&db, before, 1).expect("a part goes");

    bring_to_front(&db, &ids[1], NOW + 10).expect("moves");
    remove(&db, &ids[2]).expect("removes");
    delete_requested(&db, 1);
    finish_clear(&db).expect("the clear ends");

    assert_eq!(found(&db, ""), ["banana"]);
    assert_whole(&db, &ids[1], "banana");
}

#[test]
fn a_copy_removed_during_a_clear_leaves_no_words() {
    let db = database();
    copy_text(&db, NOW, "apple");
    request_clear(&db).expect("the request is stored");
    let later = copy_text(&db, NOW + 1, MARKER);

    remove(&db, &later).expect("removes");

    assert_eq!(indexes_holding_the_marker(&db), Vec::<&str>::new());
}

/// With every entry gone, a new copy gets the number of a deleted one, whose
/// text is still in the indexes.
#[test]
fn a_copy_made_after_the_last_part_can_be_removed_before_the_end() {
    let db = database();
    copy_text(&db, NOW, "apple");
    request_clear(&db).expect("the request is stored");
    delete_requested(&db, 2);

    let banana = copy(&db, NOW + 1, &captioned("banana"));
    assert_eq!(found(&db, "banana"), ["banana"]);
    remove(&db, &banana).expect("removes");
    let cherry = copy(&db, NOW + 2, &captioned("cherry"));
    finish_clear(&db).expect("the clear ends");

    assert_whole(&db, &cherry, "cherry");
    assert_eq!(found(&db, "apple"), Vec::<String>::new());
    assert_eq!(found(&db, ""), ["cherry"]);
}

#[test]
fn a_failed_end_of_a_clear_keeps_the_request() {
    fail_each_statement(
        || {
            let db = database();
            copy_text(&db, NOW, "apple");
            request_clear(&db).expect("the request is stored");
            delete_requested(&db, 2);
            (db, ())
        },
        |db, ()| finish_clear(db),
        |db, ()| {
            assert_eq!(requested_clear(db), Ok(Some(NOW + 1)));
            finish_clear(db).expect("the end runs again");
            assert_in_step(db);
        },
    );
}

#[test]
fn a_failed_part_of_a_clear_keeps_its_entries_pastable() {
    fail_each_statement(
        || {
            let (db, id) = one_captioned();
            request_clear(&db).expect("the request is stored");
            (db, id)
        },
        |db, _| delete_part(db, NOW, 2).map(drop),
        |db, id| assert_pastable(db, id, "apple"),
    );
}

// =========================================================
// A copy that is in the history already
// =========================================================

#[test]
fn a_repeated_copy_moves_to_the_front_and_writes_no_blob() {
    let db = database();
    let first = copy_text(&db, NOW, "resume one");
    copy_text(&db, NOW + 1, "resume two");
    copy_text(&db, NOW + 2, "resume three");
    let order = ["resume one", "resume three", "resume two"];
    let listed = |db: &SqlHandle| ["", "resume", "re"].map(|query| found(db, query));
    assert_eq!(listed(&db), [[order[1], order[2], order[0]]; 3]);

    // A second blob under the entry's key would fail the copy.
    let again = copy_text(&db, NOW + 3, "resume one");

    assert_eq!(again, first);
    assert_eq!(listed(&db), [order; 3]);
    assert_eq!(number(&db, "SELECT count(*) FROM clipboard_content"), 3);
    let entry = entry(&db, &first).expect("loads").expect("exists");
    assert_eq!(entry.copied_at, NOW + 3);
    assert_in_step(&db);
}

#[test]
fn an_entry_brought_to_the_front_keeps_its_app() {
    let db = database();
    record(&db, &[text("apple")], Some("org.example.Editor"), NOW).expect("records");
    let apple = newest(&db);
    copy_text(&db, NOW + 1, "banana");

    bring_to_front(&db, &apple, NOW + 2).expect("moves");

    assert_eq!(found(&db, ""), ["apple", "banana"]);
    let entry = entry(&db, &apple).expect("loads").expect("exists");
    assert_eq!(entry.copied_at, NOW + 2);
    assert_eq!(front_app(&db), "org.example.Editor");
    assert_in_step(&db);
}

#[test]
fn a_paste_of_the_front_entry_leaves_the_indexes_on_the_fast_way() {
    let db = database();
    let apple = copy_text(&db, NOW, "apple");

    // The look-up and the update of the row. Switching the indexes to
    // overwriting would take more statements.
    Fakes::current().fail_sql_after(2, injected());
    bring_to_front(&db, &apple, NOW + 1).expect("moves");

    db.query("SELECT 1", &[])
        .expect_err("a third statement did not run");
    let entry = entry(&db, &apple).expect("loads").expect("exists");
    assert_eq!(entry.copied_at, NOW + 1);
}

#[test]
fn a_failed_move_is_told_apart_from_a_failed_look_up() {
    let db = database();
    record(&db, &[text("apple")], None, NOW).expect("records");

    // The newest entry is read first, then the look-up and the write.
    for (passes, operation) in [
        (1, "look up an entry with the same content"),
        (2, "move the entry with the same content to the front"),
    ] {
        Fakes::current().fail_sql_after(passes, injected());
        let error = record(&db, &[text("apple")], None, NOW + 1).expect_err("it fails");

        assert!(error.starts_with(&format!("{operation}: ")), "{error}");
    }
}

/// The terms of the indexes as they are stored, which a rewrite of an entry
/// changes. The records up to id 10 are FTS5's own about the index, which
/// also change when a setting does.
fn index_blocks(db: &SqlHandle) -> Vec<Vec<u8>> {
    INDEXES
        .into_iter()
        .flat_map(|index| {
            db.query(
                &format!("SELECT block FROM {index}_data WHERE id > 10 ORDER BY id"),
                &[],
            )
            .expect("read the index")
            .iter()
            .filter_map(|row| row.blob(0).map(<[u8]>::to_vec))
            .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn an_entry_at_the_front_already_keeps_its_number_and_the_indexes() {
    let again: [fn(&SqlHandle, &str); 2] = [
        |db, _| {
            copy_text(db, NOW + 9, "cherry");
        },
        |db, id| bring_to_front(db, id, NOW + 9).expect("moves"),
    ];
    // Behind a gap in the numbers and alone in the history.
    for removed in [&["banana"] as &[&str], &["apple", "banana"]] {
        for move_to_front in again {
            let db = database();
            let ids: Vec<String> = ["apple", "banana", "cherry"]
                .map(|body| copy_text(&db, NOW, body))
                .into();
            for (id, body) in ids.iter().zip(["apple", "banana", "cherry"]) {
                if removed.contains(&body) {
                    remove(&db, id).expect("removes");
                }
            }
            let seq = number(&db, "SELECT max(seq) FROM clipboard_entries");
            let blocks = index_blocks(&db);

            move_to_front(&db, &ids[2]);

            assert_eq!(number(&db, "SELECT max(seq) FROM clipboard_entries"), seq);
            assert_eq!(index_blocks(&db), blocks, "without {removed:?}");
            let entry = entry(&db, &ids[2]).expect("loads").expect("exists");
            assert_eq!(entry.copied_at, NOW + 9);
            assert_in_step(&db);
        }
    }
}

#[test]
fn only_an_entry_that_moves_switches_the_indexes_to_overwriting() {
    let db = database();
    // FTS5 writes the setting down when it is first changed.
    let switched = |db: &SqlHandle| {
        number(
            db,
            "SELECT count(*) FROM clipboard_words_config WHERE k = 'secure-delete'",
        )
    };

    record(&db, &[text("apple")], None, NOW).expect("records");
    record(&db, &[text("apple")], Some("org.example.Editor"), NOW + 9).expect("records");

    assert_eq!(
        switched(&db),
        0,
        "a new copy and one at the front take nothing out"
    );
    let front = entry(&db, &newest(&db)).expect("loads").expect("exists");
    assert_eq!(front.copied_at, NOW + 9);
    assert_eq!(front_app(&db), "org.example.Editor");
    assert_eq!(number(&db, "SELECT seq FROM clipboard_entries"), 1);

    copy_text(&db, NOW, "banana");
    copy_text(&db, NOW, "apple");

    assert_eq!(switched(&db), 1, "a move takes the old place out");
    assert_eq!(found(&db, ""), ["apple", "banana"]);
}

/// The app the entry at the front names, or `none`.
fn front_app(db: &SqlHandle) -> String {
    column(
        db,
        "SELECT ifnull(source_app, 'none') FROM clipboard_entries ORDER BY seq DESC LIMIT 1",
    )
    .remove(0)
}

#[test]
fn an_entry_names_the_app_of_its_last_copy() {
    let db = database();

    record(&db, &[text("apple")], None, NOW).expect("records");
    assert_eq!(front_app(&db), "none");

    record(&db, &[text("apple")], Some("org.example.Editor"), NOW).expect("records");
    assert_eq!(front_app(&db), "org.example.Editor");
}

// =========================================================
// A full database
// =========================================================

/// The bound of these tests. The blobs stop 1 MiB short of it, which the
/// host keeps free for deleting.
const SMALL: &str = "1536 KiB";

/// A picture of 100 KiB, which no index holds.
fn picture(number: u8) -> Vec<ClipItem> {
    vec![content(
        ClipFormat::Image(ImageFormat::Png),
        &vec![number; 100 * 1024],
    )]
}

#[test]
fn a_full_database_drops_its_oldest_entries_and_keeps_the_new_one() {
    let db = small_database(SMALL);

    let ids: Vec<String> = (0..8)
        .map(|n| copy(&db, NOW + i64::from(n), &picture(n)))
        .collect();

    let kept = entries(&db);
    assert!((2..6).contains(&kept), "{kept} entries in {SMALL}");
    let (dropped, stayed) = ids.split_at(ids.len() - usize::try_from(kept).expect("a count"));
    for id in dropped {
        assert_eq!(blob_of(&db, id, ClipFormat::Image(ImageFormat::Png)), None);
    }
    for id in stayed {
        assert!(blob_of(&db, id, ClipFormat::Image(ImageFormat::Png)).is_some());
    }
    assert_in_step(&db);
}

#[test]
fn a_copy_larger_than_everything_stored_drops_all_of_it() {
    let db = small_database(SMALL);
    let stored: Vec<String> = (0..3)
        .map(|n| {
            copy(
                &db,
                NOW + i64::from(n),
                &[content(
                    ClipFormat::Image(ImageFormat::Png),
                    &vec![n; 120 * 1024],
                )],
            )
        })
        .collect();

    // Beside this copy not one of the three has room.
    let large = copy(
        &db,
        NOW,
        &[content(
            ClipFormat::Image(ImageFormat::Png),
            &vec![7; 400 * 1024],
        )],
    );

    assert_eq!(entries(&db), 1);
    assert_eq!(newest(&db), large);
    for id in stored {
        assert_eq!(blob_of(&db, &id, ClipFormat::Image(ImageFormat::Png)), None);
    }
    assert_in_step(&db);
}

#[test]
fn a_copy_that_never_fits_brings_the_dropped_entries_back() {
    let db = small_database(SMALL);
    let apple = copy(&db, NOW, &captioned("apple"));
    let banana = copy(&db, NOW + 1, &captioned("banana"));

    let error = record(
        &db,
        &[content(
            ClipFormat::Image(ImageFormat::Png),
            &vec![7; 700 * 1024],
        )],
        None,
        NOW,
    )
    .expect_err("the copy is larger than the database");

    assert!(
        error.starts_with("insert the content of the image format: "),
        "{error}"
    );
    assert_eq!(entries(&db), 2);
    assert_whole(&db, &apple, "apple");
    assert_whole(&db, &banana, "banana");
}

/// A full disk ends the transaction, and the host then refuses the delete
/// that should make room. The warning has to name the first cause.
#[test]
fn a_delete_that_cannot_make_room_is_reported_after_the_full_database() {
    let db = small_database(SMALL);
    copy(&db, NOW, &captioned("apple"));
    db.execute(
        "CREATE TRIGGER keep BEFORE DELETE ON clipboard_entries
         BEGIN SELECT RAISE(ABORT, 'injected'); END",
        &[],
    )
    .expect("create the trigger");

    let error = record(
        &db,
        &[content(
            ClipFormat::Image(ImageFormat::Png),
            &vec![7; 700 * 1024],
        )],
        None,
        NOW,
    )
    .expect_err("no entry can make room");

    assert!(
        error.starts_with("insert the content of the image format: ")
            && error.contains("; delete the oldest entry: ")
            && error.ends_with("injected"),
        "{error}"
    );
}

#[test]
fn expired_texts_leave_a_full_database() {
    // As small as the reserve of 1 MiB allows, so that few texts fill it.
    let db = small_database("1280 KiB");
    let mut ids = Vec::new();
    while entries(&db) == i64::try_from(ids.len()).expect("a count") {
        let body = format!("{} {}", ids.len(), "apple banana cherry ".repeat(100));
        ids.push(copy_text(&db, NOW - 40 * DAY + 1, &body));
        assert!(ids.len() < 500, "the database never filled up");
    }

    delete_expired(&db, 30, NOW).expect("cleanup runs");

    assert_eq!(entries(&db), 0);
    for id in ids {
        assert_eq!(blob_of(&db, &id, ClipFormat::Text), None);
    }
    assert_in_step(&db);
}

// =========================================================
// A failing database
// =========================================================

/// A database whose `table` is gone.
fn database_without(table: &str) -> SqlHandle {
    let db = database();
    db.execute(&format!("DROP TABLE {table}"), &[])
        .expect("drop the table");
    db
}

/// Asserts that the error names `operation` first and carries SQLite's own
/// complaint about the missing table.
fn assert_failed_at<T: std::fmt::Debug>(operation: &str, result: Result<T, String>) {
    let error = result.expect_err("the table is gone");
    assert!(
        error.starts_with(&format!("{operation}: ")),
        "expected the error to start with `{operation}`: {error}"
    );
    assert!(error.contains("no such table"), "{error}");
}

#[test]
fn a_failing_statement_names_what_it_was_part_of() {
    assert_failed_at(
        "select the history entries",
        matching_seqs(&database_without("clipboard_entries"), ""),
    );
    assert_failed_at(
        "select the history entries matching the search",
        matching_seqs(&database_without("clipboard_fragments"), "abc"),
    );
    assert_failed_at(
        "load the clipboard entry",
        entry(&database_without("clipboard_entries"), "e1"),
    );
    assert_failed_at(
        "look up the newest entry",
        record(
            &database_without("clipboard_entries"),
            &[text("hello")],
            None,
            NOW,
        ),
    );
    assert_failed_at(
        "insert the content of the text format",
        record(
            &database_without("clipboard_content"),
            &[text("hello")],
            None,
            NOW,
        ),
    );
    assert_failed_at(
        "delete the clipboard entry",
        remove(&database_without("clipboard_content"), "e1"),
    );
    assert_failed_at(
        "delete the oldest entries",
        delete_expired(&database_without("clipboard_content"), 30, NOW),
    );
    assert_failed_at(
        "store the request",
        request_clear(&database_without("clipboard_clear")),
    );
    assert_failed_at(
        "read the request",
        requested_clear(&database_without("clipboard_clear")),
    );
    assert_failed_at(
        "rebuild the search index",
        finish_clear(&database_without("clipboard_fragments")),
    );
    assert_failed_at(
        "count the entries per format",
        statistics(&database_without("clipboard_entries")),
    );
    assert_failed_at(
        "sum the size of the content",
        statistics(&database_without("clipboard_content")),
    );
    assert_failed_at(
        "bump the timestamp of the entry",
        bring_to_front(&database_without("clipboard_entries"), "e1", NOW),
    );
}

#[test]
fn a_content_query_that_fails_fails_the_entry() {
    let db = database();
    let id = copy_text(&db, NOW, "hello");
    // The lookup of the entry itself must still work, so only the content
    // table goes.
    db.execute("DROP TABLE clipboard_content", &[])
        .expect("drop the table");

    assert_failed_at("load the formats of the entry", entry(&db, &id));
}

// =========================================================
// The schema and what an entry holds
// =========================================================

#[test]
fn the_database_refuses_an_unknown_format() {
    let db = database();
    let id = copy_text(&db, NOW, "apple");
    let insert = |format: &str| {
        db.execute(
            "INSERT INTO clipboard_content (entry_id, format, size_bytes) VALUES (?1, ?2, 1)",
            &[SqlValue::from(id.as_str()), SqlValue::from(format)],
        )
    };

    insert("pdf").expect_err("an unknown format");
    insert("html").expect("a known one");
    db.execute("UPDATE clipboard_entries SET primary_format = 'pdf'", &[])
        .expect_err("an unknown primary format");
}

#[test]
fn every_picture_format_keeps_the_name_the_database_has_for_it() {
    for (format, name) in [
        (ImageFormat::Png, "png"),
        (ImageFormat::Jpeg, "jpeg"),
        (ImageFormat::Webp, "webp"),
        (ImageFormat::Gif, "gif"),
        (ImageFormat::Tiff, "tiff"),
        (ImageFormat::Bmp, "bmp"),
        (
            ImageFormat::Other("image/heic".to_owned()),
            "other:image/heic",
        ),
        (ImageFormat::Other("png".to_owned()), "other:png"),
    ] {
        assert_eq!(picture_name(&format), name);
        assert_eq!(picture_from_name(name), Some(format));
    }
    assert_eq!(picture_from_name("image/heic"), None);
}

#[test]
fn a_picture_is_pasted_in_the_format_it_was_copied_in() {
    let db = database();
    let format = ClipFormat::Image(ImageFormat::Other("image/heic".to_owned()));
    let id = copy(&db, NOW, &[content(format.clone(), b"picture")]);

    assert_eq!(pasted(&db, &id), [(format, b"picture".to_vec())]);
}

#[test]
fn every_format_comes_back_as_it_was_stored() {
    let db = database();
    let contents: [(ClipFormat, &[u8]); 5] = [
        (ClipFormat::Text, "grüße".as_bytes()),
        (ClipFormat::Html, b"<b>x</b>"),
        (ClipFormat::Rtf, b"{\\rtf1 x}"),
        (ClipFormat::Files, b"/tmp/a.txt\0/tmp/line\nbreak"),
        (ClipFormat::Image(ImageFormat::Png), b"png"),
    ];

    let id = copy(
        &db,
        NOW,
        &contents
            .clone()
            .map(|(format, bytes)| content(format, bytes)),
    );

    let mut stored = entry(&db, &id).expect("loads").expect("exists").formats;
    stored.sort_by_key(|(format, _)| kind_name(Kind::of(format)));
    let mut expected = contents
        .clone()
        .map(|(format, bytes)| (format, bytes.len() as u64));
    expected.sort_by_key(|(format, _)| kind_name(Kind::of(format)));
    assert_eq!(stored, expected);
    for (format, bytes) in contents.clone() {
        assert_eq!(
            blob_of(&db, &id, format.clone()).as_deref(),
            Some(bytes),
            "{format:?}"
        );
    }
    let mut pasted_formats = pasted(&db, &id);
    pasted_formats.sort_by_key(|(format, _)| kind_name(Kind::of(format)));
    let mut wanted = contents.map(|(format, bytes)| (format, bytes.to_vec()));
    wanted.sort_by_key(|(format, _)| kind_name(Kind::of(format)));
    assert_eq!(pasted_formats, wanted);
    let files = stored_contents(&db, &id)
        .expect("the entry can be pasted")
        .into_iter()
        .find(|item| *item.format() == ClipFormat::Files)
        .expect("the files are pasted");
    assert_eq!(
        files.read_paths().expect("a list of paths"),
        ["/tmp/a.txt", "/tmp/line\nbreak"]
    );
}

#[test]
fn the_statistics_count_each_entry_once_by_its_primary_format() {
    let db = database();
    copy_text(&db, NOW, "apple");
    copy_text(&db, NOW, "banana");
    copy(&db, NOW, &captioned("caption"));

    let stats = statistics(&db).expect("counts");

    assert_eq!(stats.total_entries, 3);
    assert_eq!(
        stats.entries_by_format,
        HashMap::from([(Kind::Text, 2), (Kind::Image, 1)])
    );
    // "apple", "banana", then "png caption" and "caption".
    assert_eq!(stats.total_size_bytes, 5 + 6 + 11 + 7);
}

#[test]
fn an_empty_history_has_empty_statistics() {
    let stats = statistics(&database()).expect("counts");

    assert_eq!(
        stats,
        Statistics {
            total_entries: 0,
            entries_by_format: HashMap::new(),
            total_size_bytes: 0,
        }
    );
}

// =========================================================
// Previews
// =========================================================

/// Records a picture and stores a preview for it.
fn previewed(db: &SqlHandle, now: i64, bytes: &[u8]) -> String {
    let id = copy(
        db,
        now,
        &[content(ClipFormat::Image(ImageFormat::Png), bytes)],
    );
    let stored = insert_preview(db, &id, &Blob::from_bytes(b"small"));
    assert_eq!(stored, Ok(true));
    id
}

#[test]
fn a_preview_is_stored_beside_the_picture() {
    let db = database();

    let id = previewed(&db, NOW, b"photo");

    assert_eq!(
        blob_keys(&db),
        [format!("{id}/image"), format!("{id}/preview")]
    );
}

#[test]
fn a_preview_of_an_entry_that_is_gone_is_not_stored() {
    let db = database();

    let stored = insert_preview(&db, "gone", &Blob::from_bytes(b"small"));

    assert_eq!(stored, Ok(false));
    assert_eq!(blob_keys(&db), Vec::<String>::new());
}

#[test]
fn removing_an_entry_deletes_its_preview() {
    let db = database();
    let id = previewed(&db, NOW, b"photo");

    remove(&db, &id).expect("removed");

    assert_eq!(blob_keys(&db), Vec::<String>::new());
}

/// The storage time and "Clear history" delete the same way.
#[test]
fn deleting_the_oldest_entries_deletes_their_previews() {
    let db = database();
    previewed(&db, NOW, b"photo");

    delete_part(&db, i64::MAX, 1).expect("deleted");

    assert_eq!(blob_keys(&db), Vec::<String>::new());
}

/// A database of [`SMALL`] size holds a few contents of this many bytes.
const LARGE: usize = 100 * 1024;

#[test]
fn a_full_database_makes_room_for_a_preview() {
    let db = small_database(SMALL);
    let mut newest = String::new();
    for byte in 0..8 {
        newest = copy(
            &db,
            NOW + i64::from(byte),
            &[content(ClipFormat::Image(ImageFormat::Png), &[byte; LARGE])],
        );
    }
    let held = number(&db, "SELECT count(*) FROM clipboard_entries");
    assert!(held < 8, "the database is full: {held} entries");

    let stored = insert_preview(&db, &newest, &Blob::from_bytes(&[9; 3 * LARGE]));

    assert_eq!(stored, Ok(true));
    assert!(number(&db, "SELECT count(*) FROM clipboard_entries") < held);
}

#[test]
fn a_preview_that_would_push_out_its_own_entry_is_not_stored() {
    let db = small_database(SMALL);
    let oldest = copy(
        &db,
        NOW,
        &[content(
            ClipFormat::Image(ImageFormat::Png),
            &[1; 3 * LARGE],
        )],
    );
    copy_text(&db, NOW + 1, "newer");

    let stored = insert_preview(&db, &oldest, &Blob::from_bytes(&[2; 4 * LARGE]));

    assert_eq!(stored, Ok(false));
    assert_eq!(number(&db, "SELECT count(*) FROM clipboard_entries"), 2);
    assert!(!blob_keys(&db).contains(&format!("{oldest}/preview")));
}
