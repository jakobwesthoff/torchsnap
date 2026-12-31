// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use torchsnap_gadget_sdk::clipboard::ClipFormat;
use torchsnap_gadget_sdk::sql_storage::{SqlHandle, SqlValue};
use torchsnap_gadget_sdk::{limits, ui};

use super::*;
use crate::describe::{Excerpt, describe};
use crate::history::{NewEntry, bring_to_front, insert, remove, vacuum};
use crate::record::record;
use crate::test_support::INDEXES;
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

#[test]
fn a_list_of_the_most_entries_is_no_higher_than_the_host_takes() {
    let height = MAX_KEYS as f64 * f64::from(ui::EntrySize::Compact.height());

    assert!(
        height <= f64::from(limits::MAX_COLLECTION_POINTS),
        "{MAX_KEYS} rows are {height} points high"
    );
}

// =========================================================
// What a removal leaves in the indexes
// =========================================================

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
