// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::HashMap;
use std::io::Read;

use torchsnap_gadget_sdk::sql_storage::{SqlError, SqlHandle, SqlValue};
use torchsnap_gadget_sdk::testing::Fakes;

use super::*;
use crate::describe::{Excerpt, describe};
use crate::record::record;
use crate::test_support::*;

/// Six commands of a shell history, oldest first.
const RESUME: [&str; 6] = [
    "claude --resume c764a17e-1fc7",
    "claude --resume 0ba724c1-569c",
    "claude --resume ba3edf90-f34c",
    "claude --resume 979713a6-1365",
    "claude --resume 84f2311c-502b",
    "claude --resume 90c805ea-38cb",
];

fn resume_history() -> SqlHandle {
    let db = database();
    for (at, command) in (NOW..).zip(RESUME) {
        copy_text(&db, at, command);
    }
    db
}

/// The titles of [`RESUME`] as the list shows them, newest first.
fn resume_newest_first() -> Vec<String> {
    RESUME.iter().rev().map(|c| (*c).to_owned()).collect()
}

fn entries(db: &SqlHandle) -> i64 {
    number(db, "SELECT count(*) FROM clipboard_entries")
}

/// A copy of two formats.
fn captioned(label: &str) -> Vec<ClipItem> {
    vec![
        content(ClipFormat::Image, format!("png {label}").as_bytes()),
        text(label),
    ]
}

/// Asserts that the entry is listed and every format of [`captioned`]
/// reads back.
fn assert_whole(db: &SqlHandle, id: &str, label: &str) {
    let entry = entry(db, id).expect("loads").expect("the entry exists");
    assert_eq!(entry.formats.len(), 2);
    assert_eq!(
        blob_of(db, id, ClipFormat::Image),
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
            (item.format(), bytes)
        })
        .collect()
}

/// Asserts [`assert_whole`] and that a paste gets every format of the entry.
fn assert_pastable(db: &SqlHandle, id: &str, label: &str) {
    assert_whole(db, id, label);
    let pasted = pasted(db, id);
    assert_eq!(pasted.len(), 2);
    assert!(pasted.contains(&(ClipFormat::Image, format!("png {label}").into_bytes())));
    assert!(pasted.contains(&(ClipFormat::Text, label.as_bytes().to_vec())));
}

fn assert_gone(db: &SqlHandle, id: &str) {
    assert_eq!(entry(db, id).expect("loads"), None);
    for format in [ClipFormat::Image, ClipFormat::Text] {
        assert_eq!(blob_of(db, id, format), None, "{format:?}");
    }
}

fn injected() -> SqlError {
    SqlError::Other("injected".to_owned())
}

/// Runs `act` on a database `prepare` makes, failing its first statement,
/// then its second and so on until it succeeds, and calls `check` after each
/// failure.
fn fail_each_statement<S>(
    prepare: impl Fn() -> (SqlHandle, S),
    act: impl Fn(&SqlHandle, &S) -> Result<(), String>,
    check: impl Fn(&SqlHandle, &S),
) {
    for passes in 0.. {
        let (db, state) = prepare();
        Fakes::current().fail_sql_after(passes, injected());
        match act(&db, &state) {
            Ok(()) => {
                // Success means the failure waits for a statement that never
                // came. One that was swallowed leaves none waiting.
                db.query("SELECT 1", &[])
                    .expect_err("the change swallowed a failure");
                assert!(passes > 0, "no statement ran");
                return;
            }
            Err(error) => {
                assert!(error.ends_with("injected"), "statement {passes}: {error}");
                check(&db, &state);
            }
        }
    }
}

/// One entry of two formats, and its id.
fn one_captioned() -> (SqlHandle, String) {
    let db = database();
    let id = copy(&db, NOW - 40 * DAY, &captioned("apple"));
    (db, id)
}

/// The whole storage time, part by part, as the gadget runs it.
fn delete_expired_in_parts(db: &SqlHandle, days: u64, now: i64, part: i64) -> Result<(), String> {
    while delete_expired_part(db, days, now, part)? == part.unsigned_abs() {}
    Ok(())
}

fn delete_expired(db: &SqlHandle, days: u64, now: i64) -> Result<(), String> {
    delete_expired_in_parts(db, days, now, ENTRIES_PER_PART)
}

// =========================================================
// The search
// =========================================================

/// Rows and blob keys of a written database hold these names.
#[test]
fn every_format_keeps_the_name_the_database_has_for_it() {
    for (format, name) in [
        (ClipFormat::Text, "text"),
        (ClipFormat::Files, "files"),
        (ClipFormat::Html, "html"),
        (ClipFormat::Rtf, "rtf"),
        (ClipFormat::Image, "image"),
    ] {
        assert_eq!(format_name(format), name);
        assert_eq!(format_from_name(name), Some(format));
    }
    assert_eq!(format_from_name("pdf"), None);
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

/// The words index keeps no positions, so a term that it splits into two words
/// would fail there.
#[test]
fn terms_of_one_or_two_characters_find_their_entries_in_any_script() {
    let db = database();
    for body in ["की किताब", "กินข้าว", "to go"] {
        copy_text(&db, NOW, body);
    }

    for (term, body) in [
        ("क", "की किताब"),
        ("की", "की किताब"),
        ("กิ", "กินข้าว"),
        ("g", "to go"),
        ("to", "to go"),
    ] {
        assert_eq!(found(&db, term), [body], "{term:?}");
    }
}

#[test]
fn listing_every_entry_reads_the_index_of_the_numbers_alone() {
    let db = database();

    let plan: Vec<String> = db
        .query(
            &format!("EXPLAIN QUERY PLAN {ALL_SEQS}"),
            &[SqlValue::from(MAX_KEYS)],
        )
        .expect("the plan is read")
        .iter()
        .filter_map(|row| row.text(3).map(str::to_owned))
        .collect();

    assert_eq!(
        plan,
        ["SCAN clipboard_entries USING COVERING INDEX clipboard_entries_seq"]
    );
}

/// SQLite may hand the hits of the word index to the trigram index one by
/// one, which takes tens of seconds in a large history. Its plan then sorts
/// the result itself.
#[test]
fn a_search_of_long_and_short_terms_sorts_nothing_itself() {
    let db = database();

    let plan: Vec<String> = db
        .query(
            &format!("EXPLAIN QUERY PLAN {BOTH_KINDS}"),
            &[
                SqlValue::from("\"git\""),
                SqlValue::from("\"co\"*"),
                SqlValue::from(MAX_KEYS),
            ],
        )
        .expect("the plan is read")
        .iter()
        .filter_map(|row| row.text(3).map(str::to_owned))
        .collect();

    assert!(!plan.is_empty());
    assert!(
        plan.iter().all(|step| !step.contains("TEMP B-TREE")),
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
        |db, ()| record(db, &captioned("apple"), None, NOW),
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
fn a_failed_clear_keeps_the_entries_pastable() {
    fail_each_statement(
        one_captioned,
        |db, _| clear(db),
        |db, id| {
            assert_pastable(db, id, "apple");
            // The delete trigger is there again.
            remove(db, id).expect("removes");
            assert_in_step(db);
        },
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

#[test]
fn clearing_deletes_all_blobs_and_the_history_goes_on() {
    let db = database();
    let first = copy(&db, NOW, &captioned("apple"));
    let second = copy(&db, NOW, &captioned("banana"));

    clear(&db).expect("clear runs");

    assert_gone(&db, &first);
    assert_gone(&db, &second);
    assert_eq!(entries(&db), 0);
    assert_in_step(&db);

    let third = copy(&db, NOW, &captioned("cherry"));
    assert_whole(&db, &third, "cherry");
    remove(&db, &third).expect("removes through the trigger");
    assert_gone(&db, &third);
    assert_in_step(&db);
}

#[test]
fn clearing_deletes_more_entries_than_one_part_takes() {
    let db = database();
    let ids: Vec<String> = (0..5)
        .map(|n| copy(&db, NOW + n, &captioned(&format!("entry {n}"))))
        .collect();

    clear_in_parts(&db, 2).expect("clear runs");

    assert_eq!(entries(&db), 0);
    for id in ids {
        assert_gone(&db, &id);
    }
    assert_in_step(&db);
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

    // The look-up is the first statement, the write the second.
    Fakes::current().fail_sql_after(1, injected());
    let error = record(&db, &[text("apple")], None, NOW + 1).expect_err("the write fails");

    assert!(
        error.starts_with("move the entry with the same content to the front: "),
        "{error}"
    );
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
    vec![content(ClipFormat::Image, &vec![number; 100 * 1024])]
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
        assert_eq!(blob_of(&db, id, ClipFormat::Image), None);
    }
    for id in stayed {
        assert!(blob_of(&db, id, ClipFormat::Image).is_some());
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
                &[content(ClipFormat::Image, &vec![n; 120 * 1024])],
            )
        })
        .collect();

    // Beside this copy not one of the three has room.
    let large = copy(
        &db,
        NOW,
        &[content(ClipFormat::Image, &vec![7; 400 * 1024])],
    );

    assert_eq!(entries(&db), 1);
    assert_eq!(newest(&db), large);
    for id in stored {
        assert_eq!(blob_of(&db, &id, ClipFormat::Image), None);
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
        &[content(ClipFormat::Image, &vec![7; 700 * 1024])],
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
        &[content(ClipFormat::Image, &vec![7; 700 * 1024])],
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
// What a removal leaves in the indexes
// =========================================================

const INDEXES: [&str; 2] = ["clipboard_words", "clipboard_fragments"];

/// A word in a script no other text of these tests has. FTS5 stores a term
/// without the beginning it shares with the term before it, so the bytes of
/// an ordinary word can be missing from an index that holds the word.
const MARKER: &str = "жщю";

/// Which of [`INDEXES`] hold the bytes of [`MARKER`].
fn indexes_holding_the_marker(db: &SqlHandle) -> Vec<&'static str> {
    INDEXES
        .into_iter()
        .filter(|index| {
            db.query(&format!("SELECT block FROM {index}_data"), &[])
                .expect("read the index")
                .iter()
                .filter_map(|row| row.blob(0))
                .any(|block| {
                    block
                        .windows(MARKER.len())
                        .any(|window| window == MARKER.as_bytes())
                })
        })
        .collect()
}

fn marked_history() -> (SqlHandle, String) {
    let db = database();
    copy_text(&db, NOW - 40 * DAY, "apple");
    let marked = copy_text(&db, NOW, MARKER);
    copy_text(&db, NOW, "cherry");
    assert_eq!(indexes_holding_the_marker(&db), INDEXES);
    (db, marked)
}

#[test]
fn a_removal_takes_the_words_out_of_both_indexes() {
    let (db, marked) = marked_history();

    remove(&db, &marked).expect("removes");

    assert_eq!(indexes_holding_the_marker(&db), [""; 0]);
    assert_in_step(&db);
}

#[test]
fn an_entry_that_moved_leaves_no_words_behind_when_removed() {
    let moves: [fn(&SqlHandle, &str); 2] = [
        |db, _| {
            copy_text(db, NOW + 1, MARKER);
        },
        |db, id| bring_to_front(db, id, NOW + 1).expect("moves"),
    ];
    for move_to_front in moves {
        let (db, marked) = marked_history();

        move_to_front(&db, &marked);
        remove(&db, &marked).expect("removes");

        assert_eq!(indexes_holding_the_marker(&db), [""; 0]);
    }
}

/// A change to a history, given the id of its entry "apple".
type Change = fn(&SqlHandle, &str) -> Result<(), String>;

/// Overwriting is slow, so it is on only while a change needs it: the storage
/// time deletes the fast way, also after a change that failed.
#[test]
fn a_change_that_overwrites_leaves_the_fast_way_for_the_rest() {
    let changes: [Change; 3] = [
        |db, _| record(db, &[text("apple")], None, NOW),
        |db, apple| bring_to_front(db, apple, NOW),
        |db, apple| remove(db, apple),
    ];
    // The entries are inserted past `record`, which sets the switch: an
    // index that never had it set keeps it on after a rollback, one that did
    // reads the stored setting again.
    let prepare = || {
        let apple = copy_text(&database(), NOW, "apple");
        let db = database();
        for (id, at, body) in [
            (apple.as_str(), NOW - 40 * DAY, "apple"),
            ("marked", NOW, MARKER),
        ] {
            let description = describe(&Excerpt {
                text: Some(body.to_owned()),
                ..Excerpt::default()
            });
            let entry = NewEntry {
                id,
                copied_at: at,
                source_app: None,
                description: &description,
            };
            insert(&db, &entry, &[text(body)]).expect("insert the entry");
        }
        assert_eq!(indexes_holding_the_marker(&db), INDEXES);
        (db, apple)
    };
    // Deletes the marked entry as the storage time does and tells whether
    // its words stayed, which is what the fast way does.
    let deleted_the_fast_way = |db: &SqlHandle| {
        db.execute(
            "UPDATE clipboard_entries SET copied_at = 0 WHERE title = ?1",
            &[SqlValue::from(MARKER)],
        )
        .expect("age the marked entry");
        delete_expired(db, 30, DAY * 31).expect("cleanup runs");
        assert_eq!(found(db, MARKER), [""; 0]);
        assert_eq!(indexes_holding_the_marker(db), INDEXES);
    };

    for change in changes {
        let (db, apple) = prepare();
        change(&db, &apple).expect("the change runs");
        deleted_the_fast_way(&db);

        fail_each_statement(
            prepare,
            |db, apple| change(db, apple),
            |db, _| deleted_the_fast_way(db),
        );
    }
}

#[test]
fn optimize_takes_the_words_of_expired_entries_out_of_both_indexes() {
    let (db, _) = marked_history();
    delete_expired(&db, 1, NOW + 2 * DAY).expect("cleanup runs");
    assert_eq!(indexes_holding_the_marker(&db), INDEXES);

    optimize(&db).expect("optimizes");

    assert_eq!(indexes_holding_the_marker(&db), [""; 0]);
}

// =========================================================
// The search
// =========================================================

#[test]
fn search_with_hyphenated_flag_matches() {
    let db = resume_history();

    assert_eq!(found(&db, "claude --resume"), resume_newest_first());
}

#[test]
fn search_while_typing_a_flag_keeps_matching() {
    let db = resume_history();

    // Each of these is a keystroke on the way to "claude --resume".
    // None of them may error or drop a result.
    for prefix in [
        "c",
        "claude",
        "claude ",
        "claude -",
        "claude --",
        "claude --res",
    ] {
        assert_eq!(found(&db, prefix), resume_newest_first(), "{prefix:?}");
    }
}

#[test]
fn search_by_uuid_fragment_matches() {
    let db = resume_history();

    assert_eq!(found(&db, "979713a6-1365"), [RESUME[3]]);
}

/// Stores `text` alone and returns whether each query finds it.
fn assert_each_finds(copied: &str, queries: &[&str]) {
    let db = database();
    copy_text(&db, NOW, copied);
    for query in queries {
        assert_eq!(found(&db, query).len(), 1, "query {query:?}");
    }
}

#[test]
fn search_with_url_punctuation_matches() {
    assert_each_finds(
        "https://example.com/foo/bar",
        &["https://example.com", "example.com", "example.com/foo"],
    );
}

#[test]
fn search_with_code_punctuation_matches() {
    assert_each_finds(
        "fn main() { let x = 1; }",
        &["fn main()", "main() {", "x = 1"],
    );
}

#[test]
fn search_with_unbalanced_quote_matches() {
    assert_each_finds("quoted text", &["\"quoted"]);
}

#[test]
fn search_for_an_fts_keyword_matches_the_literal_word() {
    let db = database();
    copy_text(&db, NOW, "this AND that");
    copy_text(&db, NOW, "unrelated entry");

    assert_eq!(found(&db, "AND"), ["this AND that"]);
}

#[test]
fn multiple_terms_are_anded() {
    let db = database();
    copy_text(&db, NOW, "alpha beta");
    copy_text(&db, NOW, "alpha gamma");
    copy_text(&db, NOW, "gamma beta");

    assert_eq!(found(&db, "alpha beta"), ["alpha beta"]);
    assert_eq!(found(&db, "alpha delta"), [""; 0]);
    // A long and a short term, which are looked up in different indexes.
    assert_eq!(found(&db, "alpha be"), ["alpha beta"]);
}

/// An accent can be a mark of its own behind its letter, as in the paths of
/// copied files on macOS.
#[test]
fn text_with_accents_as_marks_of_their_own_is_found() {
    let db = database();
    let body = "Die Cafe\u{301}s in Zu\u{308}rich:\n    let lage = 1;";
    copy_text(&db, NOW, body);

    for term in ["Cafés", "Zürich", "üri", "let lage"] {
        assert_eq!(found(&db, term).len(), 1, "{term:?}");
    }
}

/// A file name pasted from macOS has its accents as marks of their own.
#[test]
fn a_query_with_accents_as_marks_of_their_own_finds_both_forms() {
    let db = database();
    copy_text(&db, NOW, "the Cafés of Ångström");
    copy_text(&db, NOW + 1, "the Cafe\u{301}s of A\u{30a}ngstro\u{308}m");

    // Long terms and short ones, which the two indexes look up.
    for query in [
        "Cafe\u{301}s",
        "fe\u{301}s",
        "A\u{30a}ngstro\u{308}m",
        "A\u{30a}",
    ] {
        assert_eq!(found(&db, query).len(), 2, "{query:?}");
    }
}

#[test]
fn search_is_case_insensitive() {
    assert_each_finds(
        "ClipboardManager",
        &[
            "clipboardmanager",
            "CLIPBOARDMANAGER",
            "ClipboardManager",
            "cl",
            "CL",
        ],
    );
}

#[test]
fn search_matches_diacritics_case_and_accent_insensitively() {
    assert_each_finds(
        "Grüße aus München",
        &["München", "munchen", "MÜNCHEN", "mü", "MU"],
    );
}

#[test]
fn a_file_name_in_decomposed_form_is_found() {
    let db = database();
    // As macOS writes a file name: the letter and then its accent.
    copy(
        &db,
        NOW,
        &[content(
            ClipFormat::Files,
            "/tmp/u\u{308}bersicht.pdf".as_bytes(),
        )],
    );

    for query in ["übersicht", "bersicht", "üb", "ubersicht"] {
        assert_eq!(found(&db, query).len(), 1, "query {query:?}");
    }
}

#[test]
fn search_with_no_match_returns_empty() {
    let db = resume_history();

    assert_eq!(found(&db, "nonexistentterm"), [""; 0]);
}

#[test]
fn empty_query_returns_the_full_history() {
    let db = resume_history();

    assert_eq!(found(&db, ""), resume_newest_first());
}

#[test]
fn separator_only_query_returns_the_full_history() {
    let db = resume_history();

    for query in ["-", "---", "://", "   "] {
        assert_eq!(found(&db, query), resume_newest_first(), "{query:?}");
    }
}

#[test]
fn a_part_inside_a_word_is_found_from_three_characters() {
    let db = database();
    copy_text(&db, NOW, "ClipboardManager");

    assert_eq!(found(&db, "clip"), ["ClipboardManager"]);
    assert_eq!(found(&db, "boa"), ["ClipboardManager"]);
    assert_eq!(found(&db, "cl"), ["ClipboardManager"]);
    assert_eq!(found(&db, "bo"), [""; 0]);
}

#[test]
fn folders_the_word_files_and_the_text_of_markup_are_found() {
    let db = database();
    copy(
        &db,
        NOW,
        &[content(
            ClipFormat::Files,
            b"/tmp/invoices/a.pdf\0/tmp/b.pdf",
        )],
    );
    copy(
        &db,
        NOW,
        &[content(ClipFormat::Html, b"<p>quarterly <b>report</b></p>")],
    );

    assert_eq!(found(&db, "invoices"), ["2 files: a.pdf, b.pdf"]);
    assert_eq!(found(&db, "files"), ["2 files: a.pdf, b.pdf"]);
    assert_eq!(found(&db, "quarterly report"), ["HTML"]);
}

// ---- order: most recent first, never relevance ----------

/// A query of each index alone, and one that needs both.
const QUERIES: [&str; 3] = ["resume", "re", "resume re"];

#[test]
fn search_results_are_ordered_most_recent_first() {
    let db = resume_history();

    for query in QUERIES {
        assert_eq!(found(&db, query), resume_newest_first(), "{query:?}");
    }
}

#[test]
fn unfiltered_results_are_ordered_most_recent_first() {
    let db = resume_history();

    assert_eq!(found(&db, ""), resume_newest_first());
}

#[test]
fn recency_beats_relevance() {
    let db = database();
    // The short entry is the stronger match by relevance but the older one.
    copy_text(&db, NOW, "resume");
    copy_text(&db, NOW + 1, "a much longer entry with resume inside");

    for query in QUERIES {
        assert_eq!(
            found(&db, query),
            ["a much longer entry with resume inside", "resume"],
            "{query:?}"
        );
    }
}

#[test]
fn the_search_finds_the_right_entries_after_deletes_and_a_vacuum() {
    let db = database();
    let apple = copy_text(&db, NOW, "apple");
    copy_text(&db, NOW, "banana");
    copy_text(&db, NOW, "cherry");
    remove(&db, &apple).expect("deletes");

    optimize(&db).expect("optimizes");
    vacuum(&db).expect("vacuums");

    for (long, short, expected) in [
        ("cherry", "ch", &["cherry"][..]),
        ("banana", "ba", &["banana"]),
        ("apple", "ap", &[]),
    ] {
        assert_eq!(found(&db, long), expected);
        assert_eq!(found(&db, short), expected);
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
        "look up an entry with the same content",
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
        "delete the expired entries",
        delete_expired(&database_without("clipboard_content"), 30, NOW),
    );
    assert_failed_at(
        "clear the clipboard history",
        clear(&database_without("clipboard_content")),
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
fn every_format_comes_back_as_it_was_stored() {
    let db = database();
    let contents: [(ClipFormat, &[u8]); 5] = [
        (ClipFormat::Text, "grüße".as_bytes()),
        (ClipFormat::Html, b"<b>x</b>"),
        (ClipFormat::Rtf, b"{\\rtf1 x}"),
        (ClipFormat::Files, b"/tmp/a.txt\0/tmp/line\nbreak"),
        (ClipFormat::Image, b"png"),
    ];

    let id = copy(
        &db,
        NOW,
        &contents.map(|(format, bytes)| content(format, bytes)),
    );

    let mut stored = entry(&db, &id).expect("loads").expect("exists").formats;
    stored.sort_by_key(|(format, _)| format_name(*format));
    let mut expected = contents.map(|(format, bytes)| (format, bytes.len() as u64));
    expected.sort_by_key(|(format, _)| format_name(*format));
    assert_eq!(stored, expected);
    for (format, bytes) in contents {
        assert_eq!(
            blob_of(&db, &id, format).as_deref(),
            Some(bytes),
            "{format:?}"
        );
    }
    let mut pasted_formats = pasted(&db, &id);
    pasted_formats.sort_by_key(|(format, _)| format_name(*format));
    let mut wanted = contents.map(|(format, bytes)| (format, bytes.to_vec()));
    wanted.sort_by_key(|(format, _)| format_name(*format));
    assert_eq!(pasted_formats, wanted);
    let files = stored_contents(&db, &id)
        .expect("the entry can be pasted")
        .into_iter()
        .find(|item| item.format() == ClipFormat::Files)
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
        HashMap::from([(ClipFormat::Text, 2), (ClipFormat::Image, 1)])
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
