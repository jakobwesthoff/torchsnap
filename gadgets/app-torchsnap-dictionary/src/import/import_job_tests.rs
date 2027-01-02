// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The import job through the gadget on the SDK's fakes. The word lists are
//! written for the tests in Ding's format.

use std::io::Write;
use std::time::Duration;

use flate2::Compression;
use flate2::write::GzEncoder;
use torchsnap_gadget_sdk::jobs::{EndReason, Phase as JobPhase};
use torchsnap_gadget_sdk::testing::{self, TestGadget};

use super::*;
use torchsnap_gadget_sdk::sql_storage::SqlHandle;

use crate::Dictionary;
use crate::import::{CLEAN_UP_ROWS, META_VERSION, clean_up, deactivate};
use crate::sql::meta_get;
use crate::test_support::*;

const MANY_CHUNKS: usize = 100_000;

/// Lets the sleeps of the tasks pass until nothing waits any more.
fn finish_tasks(gadget: &mut TestGadget<Dictionary>) {
    for _ in 0..MANY_CHUNKS {
        if testing::pending().is_empty() {
            return;
        }
        drop(testing::elapse(gadget, Duration::from_millis(50)));
    }
    panic!("the tasks do not end");
}

fn gzip(text: &str) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(text.as_bytes())
        .expect("the encoder takes the text");
    encoder.finish().expect("the encoder finishes")
}

/// Picks `text` and runs the import to its end.
fn import(gadget: &mut TestGadget<Dictionary>, text: &str) {
    pick(gadget, "de-en.txt", text.as_bytes());
    run_import(gadget, MANY_CHUNKS);
}

/// The host stops the instance: what it holds in memory is gone, and the
/// gadget starts again.
fn stop_the_instance(gadget: &mut TestGadget<Dictionary>) {
    crate::import::import_job::forget_live();
    testing::restart(gadget).expect("the gadget restarts");
}

fn ended_with(status: Option<torchsnap_gadget_sdk::jobs::JobStatus>) -> EndReason {
    match status.expect("the job has a status").phase {
        JobPhase::Ended(reason) => reason,
        other => panic!("the job did not end: {other:?}"),
    }
}

fn is_done() -> bool {
    job_status().is_some_and(|status| matches!(status.phase, JobPhase::Done))
}

// =========================================================
// A whole import
// =========================================================

#[test]
fn imports_a_word_list_into_a_first_generation() {
    let mut gadget = started();
    import(&mut gadget, &numbered_list(20));

    assert!(is_done());
    assert_eq!(active_generation().as_deref(), Some("1"));
    assert_eq!(count_of("entry", 1), 20);
    // Two parts on two sides, one synonym each.
    assert_eq!(count_of("term", 1), 80);
}

#[test]
fn records_the_facts_of_the_import_in_meta() {
    let mut gadget = started();
    pick(&mut gadget, "de-en.txt", numbered_list(5).as_bytes());
    run_import(&mut gadget, MANY_CHUNKS);
    let meta = |key| meta_get(&sql_storage::connection(), key).expect("meta reads");
    assert_eq!(meta(META_ACTIVE_GEN).as_deref(), Some("1"));
    assert_eq!(meta(META_VERSION).as_deref(), Some("devel 2026-12-03"));
    assert_eq!(
        meta(META_LICENSE).as_deref(),
        Some("GPL Version 2 or later; GNU General Public License")
    );
    assert_eq!(meta(META_ENTRIES).as_deref(), Some("10"));
    assert_eq!(meta(META_HEADWORDS).as_deref(), Some("5"));
    assert_eq!(meta(META_FILE_NAME).as_deref(), Some("de-en.txt"));
    assert_eq!(
        meta(META_FILE_SIZE).as_deref(),
        Some(numbered_list(5).len().to_string().as_str())
    );
    assert!(meta(META_IMPORTED_AT).is_some());
    assert_eq!(meta(META_FAILURE), None);
}

#[test]
fn stores_the_sides_of_an_entry_as_shown() {
    let mut gadget = started();
    let text = word_list(&["Haus  {n} (Gebäude) | Häuser {pl} :: house (building) | houses"]);
    import(&mut gadget, &text);
    let rows = sql_storage::connection()
        .query("SELECT line, de, en FROM entry", &[])
        .expect("reads")
        .into_iter()
        .map(|row| row.0)
        .collect::<Vec<_>>();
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
    let mut gadget = started();
    let text = word_list(&["sich freuen {vr} | Fighten <Fiten> :: to be glad | fights"]);
    import(&mut gadget, &text);
    let rows = sql_storage::connection()
        .query(
            "SELECT kind, key, part, lang, synonym, synonyms, flags FROM term ORDER BY lang, part, key",
            &[],
        )
        .expect("reads")
        .into_iter()
        .map(|row| row.0)
        .collect::<Vec<_>>();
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
                int(0)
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
                int(0)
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
    let mut gadget = started();
    import(&mut gadget, &word_list(&["Haus der Kunst :: house of art"]));
    let rows = sql_storage::connection()
        .query(
            "SELECT key, lang, position FROM word ORDER BY lang, position",
            &[],
        )
        .expect("reads")
        .into_iter()
        .map(|row| row.0)
        .collect::<Vec<_>>();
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
    let text = numbered_list(30);
    let mut plain = started();
    import(&mut plain, &text);
    let plain_counts = (count("entry"), count("term"), count("word"));

    let mut archived = started();
    pick(&mut archived, "de-en.txt.gz", &gzip(&text));
    run_import(&mut archived, MANY_CHUNKS);
    assert_eq!((count("entry"), count("term"), count("word")), plain_counts);
}

#[test]
fn the_last_line_without_a_newline_counts() {
    let mut gadget = started();
    import(&mut gadget, numbered_list(3).trim_end());
    assert_eq!(count("entry"), 3);
}

#[test]
fn a_file_with_windows_line_breaks_imports() {
    let mut gadget = started();
    import(&mut gadget, &numbered_list(4).replace('\n', "\r\n"));
    assert_eq!(count("entry"), 4);
    assert_eq!(count("term"), 16);
}

#[test]
fn comment_and_blank_lines_between_entries_are_skipped() {
    let mut gadget = started();
    let text = format!("{}\n# a comment\n\n", numbered_list(3));
    import(&mut gadget, &text);
    assert_eq!(count("entry"), 3);
}

#[test]
fn a_list_without_a_stats_line_imports_without_that_check() {
    let mut gadget = started();
    let lines: Vec<String> = (0..3).map(|n| format!("Wort{n} :: word{n}")).collect();
    let text = format!("# Version: v\n# License: l\n{}\n", lines.join("\n"));
    import(&mut gadget, &text);
    assert_eq!(count("entry"), 3);
}

// =========================================================
// Chunks
// =========================================================

#[test]
fn a_chunk_ends_when_the_slice_is_used_and_commits_what_it_wrote() {
    let mut gadget = started();
    testing::Fakes::current().clock_step(Duration::from_millis(150));
    pick(&mut gadget, "de-en.txt", numbered_list(2400).as_bytes());

    let mut chunks = 0;
    let mut saw_partial = false;
    while !is_done() && chunks < MANY_CHUNKS {
        run_import(&mut gadget, 1);
        chunks += 1;
        let status = job_status().expect("the job has a status");
        if status.progress.done > 0 && matches!(status.phase, JobPhase::Running) {
            let written = count("entry");
            if written > 0 && written < 2400 {
                saw_partial = true;
                assert_eq!(
                    active_generation(),
                    None,
                    "nothing is live before the switch"
                );
            }
        }
    }
    assert!(saw_partial);
    assert!(chunks > 5, "the import took {chunks} chunks");
    assert_eq!(count_of("entry", 1), 2400);
}

#[test]
fn the_status_reports_the_lines_read_of_the_lines_the_header_promises() {
    let mut gadget = started();
    testing::Fakes::current().clock_step(Duration::from_millis(150));
    pick(&mut gadget, "de-en.txt", numbered_list(2400).as_bytes());
    run_import(&mut gadget, 4);
    let progress = job_status().expect("status").progress;
    assert_eq!(progress.total, Some(2400));
    assert!(
        progress.done > 0 && progress.done < 2400,
        "{}",
        progress.done
    );
    let detail = progress.detail.expect("a detail line");
    assert!(detail.ends_with("of 2,400 headwords"), "{detail}");
}

#[test]
fn a_finished_import_has_done_all_its_work() {
    let mut gadget = started();
    import(&mut gadget, &numbered_list(10));
    let status = job_status().expect("status");
    assert_eq!(status.phase, JobPhase::Done);
    assert_eq!(status.progress.done, 10);
}

// =========================================================
// Generations
// =========================================================

#[test]
fn a_second_import_writes_the_next_generation_and_removes_the_first() {
    let mut gadget = started();
    import(&mut gadget, &numbered_list(10));
    pick(&mut gadget, "again.txt", numbered_list(12).as_bytes());
    run_import(&mut gadget, MANY_CHUNKS);

    assert_eq!(active_generation().as_deref(), Some("2"));
    for table in ["entry", "term", "word"] {
        assert_eq!(count_of(table, 1), 0, "{table} of the first generation");
    }
    assert_eq!(count_of("entry", 2), 12);
    assert_eq!(count("entry"), 12);
    assert_eq!(count("term"), 48);
}

/// The pages the database holds free.
fn free_pages() -> i64 {
    sql_storage::connection()
        .query("SELECT freelist_count FROM pragma_freelist_count", &[])
        .expect("the free pages read")[0]
        .integer(0)
        .expect("a count")
}

#[test]
fn a_re_import_gives_the_pages_of_the_old_generation_back_to_the_file() {
    let mut gadget = started();
    import(&mut gadget, &numbered_list(300));
    pick(&mut gadget, "again.txt", numbered_list(300).as_bytes());
    run_import(&mut gadget, MANY_CHUNKS);
    finish_tasks(&mut gadget);
    assert_eq!(free_pages(), 0);
}

#[test]
fn the_first_import_leaves_the_file_alone() {
    let mut gadget = started();
    import(&mut gadget, &numbered_list(300));
    finish_tasks(&mut gadget);
    assert!(testing::pending().is_empty());
}

#[test]
fn the_first_generation_stays_live_until_the_switch() {
    let mut gadget = started();
    import(&mut gadget, &numbered_list(10));
    testing::Fakes::current().clock_step(Duration::from_millis(150));
    pick(&mut gadget, "again.txt", numbered_list(1800).as_bytes());
    while !is_done() {
        run_import(&mut gadget, 1);
        let status = job_status().expect("status");
        if matches!(status.phase, JobPhase::Running)
            && count_of("entry", 2) > 0
            && count_of("entry", 2) < 1800
        {
            assert_eq!(active_generation().as_deref(), Some("1"));
            assert_eq!(count_of("entry", 1), 10);
        }
    }
}

#[test]
fn entry_ids_are_unique_across_generations() {
    let mut gadget = started();
    import(&mut gadget, &numbered_list(5));
    let first_max = sql_storage::connection()
        .query("SELECT MAX(id) FROM entry", &[])
        .expect("reads")[0]
        .integer(0)
        .expect("a number");
    testing::Fakes::current().clock_step(Duration::from_millis(150));
    pick(&mut gadget, "again.txt", numbered_list(5).as_bytes());
    run_import(&mut gadget, 2);
    let rows = sql_storage::connection()
        .query("SELECT MIN(id) FROM entry WHERE gen = 2", &[])
        .expect("reads");
    let Some(second_min) = rows[0].integer(0) else {
        panic!("the second generation has rows after two chunks");
    };
    assert!(second_min > first_max, "{second_min} after {first_max}");
}

#[test]
fn a_failed_second_import_keeps_the_first_generation_intact() {
    let mut gadget = started();
    import(&mut gadget, &numbered_list(10));
    let before = (count("entry"), count("term"), count("word"));

    pick(
        &mut gadget,
        "bad.txt",
        b"# Version: v\n# License: l\nnot an entry\n",
    );
    run_import(&mut gadget, MANY_CHUNKS);

    let EndReason::Failed(reason) = ended_with(job_status()) else {
        panic!("the import failed");
    };
    assert!(reason.contains("it has no entries"), "{reason}");
    assert_eq!((count("entry"), count("term"), count("word")), before);
    assert_eq!(active_generation().as_deref(), Some("1"));
    assert!(
        failure()
            .expect("recorded")
            .contains("not a Ding word list")
    );
}

#[test]
fn a_failed_import_removes_the_rows_it_wrote() {
    let mut gadget = started();
    // The header promises one more line than the file has, which the
    // acceptance rule finds only after every row is written.
    let text = numbered_list(600).replace("(600 main", "(601 main");
    import(&mut gadget, &text);
    assert!(matches!(ended_with(job_status()), EndReason::Failed(_)));
    for table in ["entry", "term", "word"] {
        assert_eq!(count(table), 0, "{table} is empty after the failure");
    }
}

#[test]
fn a_database_that_fails_mid_import_leaves_rows_a_new_import_removes() {
    let mut gadget = started();
    testing::Fakes::current().clock_step(Duration::from_millis(150));
    pick(&mut gadget, "de-en.txt", numbered_list(1800).as_bytes());
    run_import(&mut gadget, 2);
    assert!(count("entry") > 0);

    testing::Fakes::current().fail_next_sql(SqlError::Other("disk on fire".to_owned()));
    // Not `run_import`, whose own status read would take the failure.
    drop(testing::elapse(&mut gadget, Duration::from_millis(50)));
    // The database itself failed, so no clean-up could run: the task ended
    // and the rows stay for the next import to remove.
    assert!(testing::pending().is_empty());
    assert_eq!(active_generation(), None);
    assert!(count("entry") > 0);

    testing::Fakes::current().clock_step(Duration::ZERO);
    pick(&mut gadget, "de-en.txt", numbered_list(40).as_bytes());
    run_import(&mut gadget, MANY_CHUNKS);
    assert_eq!(count("entry"), 40);
    assert_eq!(count("term"), 160);
}

/// A second import whose Finish chunk fails on a statement, run to its end.
/// The switch has committed by then, so the new data is live.
fn import_whose_finish_fails() -> TestGadget<Dictionary> {
    let mut gadget = started();
    import(&mut gadget, &numbered_list(10));
    pick(&mut gadget, "again.txt", numbered_list(12).as_bytes());
    // One chunk at a time until the switch has committed: the next chunk
    // is the Finish phase.
    for _ in 0..MANY_CHUNKS {
        if active_generation().as_deref() == Some("2") {
            break;
        }
        run_import(&mut gadget, 1);
    }
    assert_eq!(active_generation().as_deref(), Some("2"));
    assert!(
        count_of("entry", 1) > 0,
        "the old generation waits for Finish"
    );

    // The chunk opens its transaction with a statement of its own, which
    // passes; the first statement of the Finish phase fails.
    testing::Fakes::current().fail_sql_after(1, SqlError::Other("disk on fire".to_owned()));
    // Not `run_import`, whose own status read would take the failure.
    drop(testing::elapse(&mut gadget, Duration::from_millis(50)));
    run_import(&mut gadget, MANY_CHUNKS);
    gadget
}

#[test]
fn a_failure_while_finishing_removes_the_old_generation() {
    let _gadget = import_whose_finish_fails();
    for table in ["entry", "term", "word"] {
        assert_eq!(count_of(table, 1), 0, "{table} of the old generation");
    }
}

#[test]
fn a_failure_while_finishing_keeps_the_new_data_and_records_no_failure() {
    let _gadget = import_whose_finish_fails();
    assert_eq!(active_generation().as_deref(), Some("2"));
    assert_eq!(count_of("entry", 2), 12, "the new data stays installed");
    assert_eq!(failure(), None, "the data is installed, so nothing failed");
}

// =========================================================
// Acceptance
// =========================================================

fn assert_refused(text: &str, fragment: &str) {
    let mut gadget = started();
    import(&mut gadget, text);
    let EndReason::Failed(reason) = ended_with(job_status()) else {
        panic!("the import failed");
    };
    assert!(reason.contains(fragment), "{reason} for {text:?}");
    assert_eq!(count("entry"), 0);
    assert_eq!(active_generation(), None);
}

#[test]
fn a_text_without_the_version_line_is_refused() {
    assert_refused(
        &format!("# License: l\n{}\n", "Wort :: word\n".repeat(3)),
        "Version and License",
    );
}

#[test]
fn a_text_without_the_license_line_is_refused() {
    assert_refused(
        &format!("# Version: v\n{}\n", "Wort :: word\n".repeat(3)),
        "Version and License",
    );
}

#[test]
fn a_header_without_entries_is_refused() {
    assert_refused("# Version: v\n# License: l\n", "no entries");
}

#[test]
fn an_empty_file_is_refused() {
    assert_refused("", "Version and License");
}

#[test]
fn a_binary_file_is_refused() {
    let mut gadget = started();
    let bytes: Vec<u8> = (0..5000_u32).map(|n| (n % 251) as u8).collect();
    pick(&mut gadget, "de-en.txt", &bytes);
    run_import(&mut gadget, MANY_CHUNKS);
    assert!(matches!(ended_with(job_status()), EndReason::Failed(_)));
    assert_eq!(count("entry"), 0);
}

#[test]
fn one_malformed_line_in_a_hundred_refuses_the_file() {
    let mut lines: Vec<String> = (0..99).map(|n| format!("Wort{n} :: word{n}")).collect();
    lines.push("no separator here".to_owned());
    let text = format!("# Version: v\n# License: l\n{}\n", lines.join("\n"));
    assert_refused(&text, "1 of 100 lines are no entries");
    assert_refused(&text, "line 102");
}

#[test]
fn one_malformed_line_in_two_hundred_is_skipped() {
    let mut gadget = started();
    let mut lines: Vec<String> = (0..199).map(|n| format!("Wort{n} :: word{n}")).collect();
    lines.push("no separator here".to_owned());
    let text = format!("# Version: v\n# License: l\n{}\n", lines.join("\n"));
    import(&mut gadget, &text);
    assert_eq!(count("entry"), 199);
}

#[test]
fn a_line_with_unequal_parts_is_malformed() {
    let mut gadget = started();
    let mut lines: Vec<String> = (0..299).map(|n| format!("Wort{n} :: word{n}")).collect();
    lines.push("a | b :: c".to_owned());
    let text = format!("# Version: v\n# License: l\n{}\n", lines.join("\n"));
    import(&mut gadget, &text);
    assert_eq!(count("entry"), 299);
}

#[test]
fn a_line_of_invalid_utf8_is_malformed() {
    let mut gadget = started();
    let mut bytes = b"# Version: v\n# License: l\n".to_vec();
    for n in 0..299 {
        bytes.extend_from_slice(format!("Wort{n} :: word{n}\n").as_bytes());
    }
    bytes.extend_from_slice(b"Ker\xFFl :: x\n");
    pick(&mut gadget, "de-en.txt", &bytes);
    run_import(&mut gadget, MANY_CHUNKS);
    assert_eq!(count("entry"), 299);
}

#[test]
fn a_header_that_promises_more_lines_than_the_file_has_is_incomplete() {
    let text = numbered_list(10).replace("(10 main", "(11 main");
    assert_refused(&text, "promises 11 entries and the file holds 10");
}

#[test]
fn a_header_that_promises_more_translations_than_the_file_has_is_incomplete() {
    let text = numbered_list(10).replace("20 entries", "21 entries");
    assert_refused(&text, "promises 21 translations and the file holds 20");
}

#[test]
fn a_file_cut_in_the_middle_is_refused() {
    let text = numbered_list(200);
    assert_refused(&text[..text.len() / 2], "incomplete");
}

#[test]
fn a_truncated_archive_fails_with_a_read_error() {
    let mut gadget = started();
    let mut archive = gzip(&numbered_list(500));
    archive.truncate(archive.len() / 2);
    pick(&mut gadget, "de-en.txt.gz", &archive);
    run_import(&mut gadget, MANY_CHUNKS);
    let EndReason::Failed(reason) = ended_with(job_status()) else {
        panic!("the import failed");
    };
    assert!(
        reason.contains("Could not read the word list: "),
        "{reason}"
    );
    assert_eq!(count("entry"), 0);
}

// =========================================================
// Stopping the gadget during an import
// =========================================================

#[test]
fn an_import_the_gadget_stopped_in_too_often_is_given_up_and_cleaned() {
    let mut gadget = started();
    testing::Fakes::current().clock_step(Duration::from_millis(150));
    pick(&mut gadget, "de-en.txt", numbered_list(1800).as_bytes());
    run_import(&mut gadget, 2);
    assert!(count("entry") > 0);

    // The gadget stopped at this chunk once before and came back to it:
    // another stop at the same chunk is one too many.
    sql_storage::connection()
        .execute(
            "UPDATE _torchsnap_jobs SET attempts = 1 WHERE key = 'import'",
            &[],
        )
        .expect("the status row is marked");
    stop_the_instance(&mut gadget);
    run_import(&mut gadget, MANY_CHUNKS);

    assert_eq!(
        ended_with(job_status()),
        EndReason::Interrupted { attempts: 2 }
    );
    assert_eq!(count("entry"), 0);
    assert_eq!(
        failure().as_deref(),
        Some("The last import was interrupted")
    );
}

#[test]
fn a_download_cut_during_its_import_ends_with_a_reason_that_asks_for_a_new_download() {
    let mut gadget = started();
    testing::Fakes::current().clock_step(Duration::from_millis(150));
    drop(testing::update(
        &mut gadget,
        GadgetEvent::SettingsAction("download".to_owned()),
    ));
    drop(testing::answer_http(
        &mut gadget,
        crate::import::tasks::DOWNLOAD_URL,
        testing::http_ok(gzip(&numbered_list(1800))),
    ));
    run_import(&mut gadget, 2);
    assert!(count("entry") > 0);

    stop_the_instance(&mut gadget);
    run_import(&mut gadget, MANY_CHUNKS);

    let EndReason::Failed(reason) = ended_with(job_status()) else {
        panic!("the resumed import failed");
    };
    assert!(reason.contains("Download it again"), "{reason}");
    assert_eq!(count("entry"), 0);
}

#[test]
fn a_file_import_cut_during_its_import_ends_with_a_reason_that_asks_for_the_file_again() {
    let mut gadget = started();
    testing::Fakes::current().clock_step(Duration::from_millis(150));
    pick(&mut gadget, "de-en.txt", numbered_list(1800).as_bytes());
    run_import(&mut gadget, 2);
    assert!(count("entry") > 0);

    stop_the_instance(&mut gadget);
    run_import(&mut gadget, MANY_CHUNKS);

    let EndReason::Failed(reason) = ended_with(job_status()) else {
        panic!("the resumed import failed");
    };
    assert_eq!(reason, "The import was interrupted. Import the file again.");
    assert_eq!(count("entry"), 0);
    assert_eq!(
        failure().as_deref(),
        Some("The import was interrupted. Import the file again.")
    );
}

#[test]
fn a_replacing_file_import_cut_during_its_import_keeps_the_old_data() {
    let mut gadget = started();
    import(&mut gadget, &numbered_list(10));
    let before = (count("entry"), count("term"), count("word"));
    testing::Fakes::current().clock_step(Duration::from_millis(150));
    pick(&mut gadget, "again.txt", numbered_list(1800).as_bytes());
    run_import(&mut gadget, 2);

    stop_the_instance(&mut gadget);
    run_import(&mut gadget, MANY_CHUNKS);

    assert_eq!((count("entry"), count("term"), count("word")), before);
    assert_eq!(active_generation().as_deref(), Some("1"));
}

#[test]
fn a_cancelled_import_removes_its_rows_and_records_nothing() {
    let mut gadget = started();
    testing::Fakes::current().clock_step(Duration::from_millis(150));
    pick(&mut gadget, "de-en.txt", numbered_list(1800).as_bytes());
    run_import(&mut gadget, 2);
    assert!(count("entry") > 0);

    drop(testing::update(
        &mut gadget,
        GadgetEvent::SettingsAction("remove".to_owned()),
    ));
    testing::Fakes::current().clock_step(Duration::ZERO);
    run_import(&mut gadget, MANY_CHUNKS);

    assert_eq!(count("entry"), 0);
    assert_eq!(ended_with(job_status()), EndReason::Cancelled);
    assert_eq!(failure(), None);
}

#[test]
fn an_import_that_replaces_a_running_one_reads_its_own_text() {
    let mut gadget = started();
    testing::Fakes::current().clock_step(Duration::from_millis(150));
    pick(&mut gadget, "big.txt", numbered_list(1800).as_bytes());
    run_import(&mut gadget, 3);
    testing::Fakes::current().clock_step(Duration::ZERO);
    pick(&mut gadget, "small.txt", numbered_list(20).as_bytes());
    run_import(&mut gadget, MANY_CHUNKS);
    assert_eq!(count("entry"), 20);
    assert_eq!(active_generation().as_deref(), Some("1"));
}

// =========================================================
// The size of a unit of work
// =========================================================

/// Every `execute_batch` call has a fixed cost, so a step writes few and
/// large batches. In the measurement through the real runtime, 500 term
/// rows per batch took 63 s for the first import, 1,000 took 51 s and
/// 2,000 took 42 s, while the longest step stayed between 125 and 146 ms.
#[test]
fn a_step_writes_batches_of_two_thousand_term_rows() {
    let mut gadget = started();
    pick(&mut gadget, "de-en.txt", numbered_list(2000).as_bytes());
    run_import(&mut gadget, MANY_CHUNKS);

    let largest = testing::Fakes::current()
        .sql_batch_calls()
        .into_iter()
        .max()
        .expect("the import wrote batches");
    // A batch ends with the line that filled it, which adds a few rows.
    assert!(
        (2000..2050).contains(&largest),
        "the largest batch has {largest} rows"
    );
}

// =========================================================
// Clean-up of generations
// =========================================================

fn drain(db: &SqlHandle, which: Leftovers) -> usize {
    let mut calls = 0;
    while clean_up(db, which).expect("the clean-up runs") > 0 {
        calls += 1;
        assert!(calls < 1000);
    }
    calls
}

fn fixture(lines: usize) -> sql_storage::SqlHandle {
    testing::fakes()
        .load_manifest(std::path::Path::new(env!("CARGO_MANIFEST_DIR")))
        .expect("the manifest loads");
    let db = sql_storage::connection();
    let entries: Vec<String> = (0..lines)
        .map(|n| format!("Wort{n:05} {{n}} | Wörter{n:05} {{pl}} :: word{n:05} | words{n:05}"))
        .collect();
    let refs: Vec<&str> = entries.iter().map(String::as_str).collect();
    import_into(&db, &refs);
    db
}

#[test]
fn clean_up_removes_a_generation_in_chunks_of_at_most_the_chunk_size() {
    let db = fixture(3000);
    let terms = count("term");
    assert!(terms > 2 * CLEAN_UP_ROWS);

    // The entries have single-word keys, so the word table is empty and
    // the first chunk comes from the term table.
    let first = clean_up(&db, Leftovers::Above(0)).expect("the clean-up runs");
    assert_eq!(first as i64, CLEAN_UP_ROWS);
    let calls = 1 + drain(&db, Leftovers::Above(0));
    assert!(calls as i64 >= terms / CLEAN_UP_ROWS, "{calls} calls");
    for table in ["entry", "term", "word"] {
        assert_eq!(count(table), 0, "{table}");
    }
}

#[test]
fn clean_up_below_keeps_the_generation_named_and_the_ones_above() {
    let db = fixture(10);
    // A second generation, as an import that has not switched yet leaves it.
    db.execute(
        "INSERT INTO entry (id, gen, line, de, en) VALUES (100000, 2, 4, 'Wort', 'word')",
        &[],
    )
    .expect("inserts");
    drain(&db, Leftovers::Below(2));
    assert_eq!(count_of("entry", 1), 0);
    assert_eq!(count_of("term", 1), 0);
    assert_eq!(count_of("entry", 2), 1);
}

#[test]
fn clean_up_above_keeps_the_generation_named_and_the_ones_below() {
    let db = fixture(10);
    db.execute(
        "INSERT INTO entry (id, gen, line, de, en) VALUES (100000, 2, 4, 'Wort', 'word')",
        &[],
    )
    .expect("inserts");
    drain(&db, Leftovers::Above(1));
    assert_eq!(count_of("entry", 1), 10);
    assert_eq!(count_of("term", 1), 40);
    assert_eq!(count("entry"), 10);
}

#[test]
fn clean_up_of_an_empty_database_removes_nothing() {
    testing::fakes()
        .load_manifest(std::path::Path::new(env!("CARGO_MANIFEST_DIR")))
        .expect("the manifest loads");
    let db = sql_storage::connection();
    assert_eq!(clean_up(&db, Leftovers::Above(0)).expect("runs"), 0);
    assert_eq!(clean_up(&db, Leftovers::Below(5)).expect("runs"), 0);
}

#[test]
fn deactivating_clears_the_facts_and_leaves_the_rows_for_the_clean_up() {
    let db = fixture(10);
    deactivate(&db).expect("deactivates");
    assert_eq!(count("meta"), 0);
    assert_eq!(count("entry"), 10);
    drain(&db, Leftovers::Below(i64::MAX));
    assert_eq!(count("entry"), 0);
    assert_eq!(count("term"), 0);
}

/// A full store reads as such in the import's own words, and every other
/// failure of the store carries the host's text.
#[test]
fn a_failure_of_the_store_reads_in_the_import_s_words() {
    let full = crate::import::ImportError::from(SqlError::Full(
        "execute: execute SQL statement: database or disk is full".into(),
    ));
    let busy = crate::import::ImportError::from(SqlError::Busy(
        "execute: execute SQL statement: database is locked".into(),
    ));

    assert_eq!(full.to_string(), "The dictionary store is full");
    assert_eq!(
        busy.to_string(),
        "Could not store the dictionary: \
         execute: execute SQL statement: database is locked"
    );
}
