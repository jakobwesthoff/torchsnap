// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The gadget on the SDK's fakes: what its events start, the download, the
//! removal and the retry. The import job itself is in `import_job_tests.rs`.
//! The word lists are written for the tests in Ding's format.

use std::io::Write;
use std::time::Duration;

use flate2::Compression;
use flate2::write::GzEncoder;
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::testing::{self, TestGadget};

use crate::Dictionary;
use crate::import::status::{Activity, ImportSource, read_status};
use crate::import::tasks::DOWNLOAD_URL;
use crate::sql::SqlError;
use crate::test_support::*;
use torchsnap_gadget_sdk::filesystem::PickError;

const MANY_CHUNKS: usize = 100_000;

fn gzip(text: &str) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(text.as_bytes())
        .expect("the encoder takes the text");
    encoder.finish().expect("the encoder finishes")
}

fn settings_action(gadget: &mut TestGadget<Dictionary>, id: &str) {
    drop(testing::update(
        gadget,
        GadgetEvent::SettingsAction(id.to_owned()),
    ));
}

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

fn download_answers(gadget: &mut TestGadget<Dictionary>, body: Vec<u8>) {
    drop(testing::answer_http(
        gadget,
        DOWNLOAD_URL,
        testing::http_ok(body),
    ));
}

fn status() -> crate::import::status::Status {
    read_status(&sql_storage::connection()).expect("reads")
}

// =========================================================
// A picked file
// =========================================================

#[test]
fn picking_a_file_starts_the_import_and_its_first_chunk_runs_at_once() {
    let mut gadget = started();
    pick(&mut gadget, "de-en.txt", numbered_list(300).as_bytes());
    // The task ran to its first sleep and nothing is live yet.
    assert_eq!(testing::pending().len(), 1);
    assert_eq!(active_generation(), None);
    assert!(matches!(status().activity, Activity::Importing(_)));

    run_import(&mut gadget, MANY_CHUNKS);
    assert_eq!(active_generation().as_deref(), Some("1"));
    let status = status();
    assert_eq!(status.installed.expect("installed").file_name, "de-en.txt");
    assert_eq!(status.activity, Activity::Idle);
    assert_eq!(status.source, Some(ImportSource::File));
}

#[test]
fn a_plain_file_longer_than_the_whole_file_read_imports() {
    let mut gadget = started();
    // Entries of about a kilobyte each, so the text passes 16 MiB, which
    // `filesystem::read` refuses.
    let comment = "x".repeat(1000);
    let lines = 17_500;
    let entries: Vec<String> = (0..lines)
        .map(|n| format!("Wort{n:05} {{n}} ({comment}) :: word{n:05}"))
        .collect();
    let text = format!(
        "# Version: test\n# License: GPL\n# Stats: {lines} entries ({lines} main + 0 additional)\n{}\n",
        entries.join("\n")
    );
    assert!(text.len() > 16 * 1024 * 1024);
    pick(&mut gadget, "de-en.txt", text.as_bytes());
    run_import(&mut gadget, MANY_CHUNKS);
    assert_eq!(active_generation().as_deref(), Some("1"));
    assert_eq!(count("entry"), lines as i64);
}

#[test]
fn a_file_that_is_no_word_list_keeps_the_old_data_and_records_the_failure() {
    let mut gadget = started();
    pick(&mut gadget, "de-en.txt", numbered_list(10).as_bytes());
    run_import(&mut gadget, MANY_CHUNKS);

    pick(&mut gadget, "other.txt", b"just some text\n");
    run_import(&mut gadget, MANY_CHUNKS);

    assert_eq!(active_generation().as_deref(), Some("1"));
    assert!(
        failure()
            .expect("recorded")
            .contains("not a Ding word list")
    );
}

#[test]
fn the_record_of_an_import_without_data_names_the_failure_in_its_words() {
    let mut gadget = started();
    let fakes = testing::Fakes::current();

    pick(&mut gadget, "other.txt", b"just some text\n");
    let _ = fakes.take_messages(torchsnap_gadget_sdk::logging::Level::Warn);
    finish_tasks(&mut gadget);

    assert_eq!(
        fakes.take_messages(torchsnap_gadget_sdk::logging::Level::Warn),
        [format!(
            "Ended the dictionary import without data: {}",
            failure().expect("recorded")
        )]
    );
}

#[test]
fn the_import_action_opens_the_file_panel_for_txt_and_gz_and_starts_no_job() {
    let mut gadget = started();

    press_import(&mut gadget);

    let waiting = testing::pending();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].kind, testing::RequestKind::Pick);
    assert_eq!(waiting[0].target, "txt, gz");
    assert_eq!(job_status(), None, "nothing is imported before a choice");
    assert_eq!(status().activity, Activity::Idle);
}

#[test]
fn the_size_of_the_chosen_file_is_the_size_the_record_of_the_import_keeps() {
    let mut gadget = started();
    let text = numbered_list(30);
    pick(&mut gadget, "words.txt", text.as_bytes());
    run_import(&mut gadget, MANY_CHUNKS);

    let installed = status().installed.expect("installed");
    assert_eq!(installed.file_name, "words.txt");
    assert_eq!(installed.file_size, text.len() as u64);
}

#[test]
fn a_cancelled_panel_changes_nothing() {
    let mut gadget = started();
    pick(&mut gadget, "de-en.txt", numbered_list(10).as_bytes());
    run_import(&mut gadget, MANY_CHUNKS);
    let before = (active_generation(), count("entry"), failure());

    press_import(&mut gadget);
    drop(testing::answer_pick(&mut gadget, 0, Ok(None)));

    assert_eq!((active_generation(), count("entry"), failure()), before);
    assert!(testing::pending().is_empty());
    assert_eq!(status().activity, Activity::Idle);
}

#[test]
fn a_cancelled_panel_does_not_cancel_a_running_download() {
    let mut gadget = started();
    settings_action(&mut gadget, "download");

    press_import(&mut gadget);
    drop(testing::answer_pick(&mut gadget, 0, Ok(None)));

    assert_eq!(status().activity, Activity::Downloading);
    assert_eq!(testing::pending().len(), 1, "the download still waits");
}

#[test]
fn a_file_of_another_kind_records_the_hosts_sentence_and_keeps_the_old_data() {
    let mut gadget = started();
    pick(&mut gadget, "de-en.txt", numbered_list(10).as_bytes());
    run_import(&mut gadget, MANY_CHUNKS);

    press_import(&mut gadget);
    drop(testing::answer_pick(
        &mut gadget,
        0,
        Ok(Some(testing::ChosenFile::new("notes.pdf", "x"))),
    ));

    assert_eq!(
        failure().as_deref(),
        Some("notes.pdf is not a .txt or .gz file")
    );
    assert_eq!(active_generation().as_deref(), Some("1"));
    assert_eq!(count("entry"), 10);
}

#[test]
fn a_panel_that_fails_records_why_no_file_came() {
    let mut gadget = started();

    press_import(&mut gadget);
    drop(testing::answer_pick(
        &mut gadget,
        0,
        Err(PickError::Other("no display".to_owned())),
    ));

    assert_eq!(
        failure().as_deref(),
        Some("Could not import the file: no display")
    );
    assert_eq!(job_status(), None);
}

#[test]
fn a_second_press_while_the_panel_is_open_waits_for_the_first_panel() {
    let mut gadget = started();
    press_import(&mut gadget);

    press_import(&mut gadget);

    assert_eq!(testing::pending().len(), 1, "one panel, one listener");
    assert_eq!(failure(), None);
    drop(testing::answer_pick(
        &mut gadget,
        0,
        Ok(Some(testing::ChosenFile::new(
            "de-en.txt",
            numbered_list(8).as_bytes(),
        ))),
    ));
    run_import(&mut gadget, MANY_CHUNKS);
    assert_eq!(count("entry"), 8, "the choice in the first panel counts");
}

#[test]
fn the_panel_can_open_again_once_the_user_answered() {
    let mut gadget = started();
    press_import(&mut gadget);
    drop(testing::answer_pick(&mut gadget, 0, Ok(None)));

    press_import(&mut gadget);

    assert_eq!(testing::pending().len(), 1);
}

#[test]
fn a_panel_still_open_after_the_gadget_restarted_says_to_choose_the_file_there() {
    let mut gadget = started();
    press_import(&mut gadget);
    testing::restart(&mut gadget).expect("the gadget restarts");

    press_import(&mut gadget);

    assert_eq!(
        failure().as_deref(),
        Some("The file panel is open already. Choose the file there.")
    );
}

// =========================================================
// A re-import
// =========================================================

#[test]
fn a_re_import_leaves_no_old_rows_and_no_free_pages() {
    let mut gadget = started();
    pick(&mut gadget, "de-en.txt", numbered_list(400).as_bytes());
    finish_tasks(&mut gadget);
    assert_eq!(active_generation().as_deref(), Some("1"));
    let first_rows = count("term");

    pick(&mut gadget, "de-en.txt", numbered_list(400).as_bytes());
    finish_tasks(&mut gadget);

    assert_eq!(active_generation().as_deref(), Some("2"));
    for table in ["entry", "term", "word"] {
        assert_eq!(count_of(table, 1), 0, "{table} of the old generation");
    }
    assert_eq!(count("term"), first_rows);
    assert_eq!(
        free_pages(),
        0,
        "the vacuum after the re-import gave the pages of the old generation back"
    );
}

// =========================================================
// Removal
// =========================================================

#[test]
fn the_remove_action_removes_the_data() {
    let mut gadget = started();
    pick(&mut gadget, "de-en.txt", numbered_list(30).as_bytes());
    run_import(&mut gadget, MANY_CHUNKS);
    settings_action(&mut gadget, "remove");
    finish_tasks(&mut gadget);
    assert_eq!(count("entry"), 0);
}

#[test]
fn removing_from_an_empty_dictionary_removes_nothing_and_ends() {
    let mut gadget = started();
    settings_action(&mut gadget, "remove");
    finish_tasks(&mut gadget);
    assert_eq!(active_generation(), None);
}

#[test]
fn removing_stops_a_running_import_and_waits_for_its_clean_up() {
    let mut gadget = started();
    testing::Fakes::current().clock_step(Duration::from_millis(150));
    pick(&mut gadget, "big.txt", numbered_list(2000).as_bytes());
    run_import(&mut gadget, 3);
    assert!(count("entry") > 0);

    testing::Fakes::current().clock_step(Duration::ZERO);
    settings_action(&mut gadget, "remove");
    finish_tasks(&mut gadget);
    assert_eq!(active_generation(), None);
    assert_eq!(count("entry"), 0);
    assert_eq!(count("term"), 0);
}

/// Runs an import of a long list for a few chunks, so a removal has to wait
/// for its clean-up.
fn import_partly(gadget: &mut TestGadget<Dictionary>) {
    testing::Fakes::current().clock_step(Duration::from_millis(150));
    pick(gadget, "big.txt", numbered_list(2000).as_bytes());
    run_import(gadget, 3);
    testing::Fakes::current().clock_step(Duration::ZERO);
    assert!(matches!(status().activity, Activity::Importing(_)));
}

#[test]
fn a_file_import_replaces_a_removal_that_still_waits() {
    let mut gadget = started();
    import_partly(&mut gadget);
    settings_action(&mut gadget, "remove");

    pick(&mut gadget, "de-en.txt", numbered_list(40).as_bytes());
    finish_tasks(&mut gadget);

    assert_eq!(active_generation().as_deref(), Some("1"));
    assert_eq!(count("entry"), 40);
}

#[test]
fn a_download_replaces_a_removal_that_still_waits() {
    let mut gadget = started();
    import_partly(&mut gadget);
    settings_action(&mut gadget, "remove");

    settings_action(&mut gadget, "download");
    assert_eq!(status().activity, Activity::Downloading);
    download_answers(&mut gadget, gzip(&numbered_list(40)));
    finish_tasks(&mut gadget);

    assert_eq!(active_generation().as_deref(), Some("1"));
    assert_eq!(count("entry"), 40);
    assert_eq!(status().source, Some(ImportSource::Download));
}

#[test]
fn an_import_clears_what_a_removal_cut_between_two_chunks_left() {
    let mut gadget = started();
    pick(&mut gadget, "de-en.txt", numbered_list(30).as_bytes());
    finish_tasks(&mut gadget);
    // Each step of the removal ends after one delete, so its first leaves
    // rows behind.
    testing::Fakes::current().clock_step(Duration::from_millis(150));
    settings_action(&mut gadget, "remove");
    testing::Fakes::current().clock_step(Duration::ZERO);
    assert_eq!(active_generation(), None);
    assert_eq!((count("word"), count("entry")), (0, 30));

    pick(&mut gadget, "de-en.txt", numbered_list(40).as_bytes());
    finish_tasks(&mut gadget);

    assert_eq!(active_generation().as_deref(), Some("1"));
    assert_eq!(count("entry"), 40);
}

#[test]
fn a_removed_dictionary_stays_removed_when_the_next_import_fails() {
    let mut gadget = started();
    pick(&mut gadget, "de-en.txt", numbered_list(30).as_bytes());
    finish_tasks(&mut gadget);
    import_partly(&mut gadget);

    settings_action(&mut gadget, "remove");
    assert_eq!(status().installed, None, "it is gone at once");
    pick(&mut gadget, "other.txt", b"just some text\n");
    finish_tasks(&mut gadget);

    assert_eq!(status().installed, None);
    assert!(
        failure()
            .expect("recorded")
            .contains("not a Ding word list")
    );
    for table in ["entry", "term", "word"] {
        assert_eq!(count(table), 0, "{table}");
    }
}

#[test]
fn a_removal_the_database_refuses_keeps_the_dictionary() {
    let mut gadget = started();
    pick(&mut gadget, "de-en.txt", numbered_list(30).as_bytes());
    finish_tasks(&mut gadget);
    testing::Fakes::current().fail_next_sql(SqlError::Other("disk on fire".to_owned()));

    settings_action(&mut gadget, "remove");
    finish_tasks(&mut gadget);

    assert_eq!(active_generation().as_deref(), Some("1"));
    assert_eq!(count("entry"), 30);
}

// =========================================================
// The download
// =========================================================

#[test]
fn the_download_action_asks_the_server_for_the_archive() {
    let mut gadget = started();
    settings_action(&mut gadget, "download");
    assert_eq!(testing::Fakes::current().http_urls(), [DOWNLOAD_URL]);
    assert_eq!(status().activity, Activity::Downloading);
}

#[test]
fn a_status_write_that_fails_leaves_a_warning_in_the_log() {
    let mut gadget = started();
    testing::Fakes::current().take_logs();
    // The first statement of the download action records its source.
    testing::Fakes::current().fail_next_sql(SqlError::Other("disk on fire".to_owned()));

    settings_action(&mut gadget, "download");

    let logs = testing::Fakes::current().take_logs();
    assert!(
        logs.iter()
            .any(|record| record.message.contains("disk on fire")
                && record.message.contains("where the import takes its text")),
        "{logs:?}"
    );
}

#[test]
fn the_download_waits_up_to_the_longest_time_the_host_allows() {
    let mut gadget = started();
    settings_action(&mut gadget, "download");
    let requests = testing::Fakes::current().http_requests();
    assert_eq!(requests[0].timeout, Some(Duration::from_secs(300)));
}

#[test]
fn the_downloaded_archive_imports_straight_from_the_response() {
    let mut gadget = started();
    settings_action(&mut gadget, "download");
    download_answers(&mut gadget, gzip(&numbered_list(40)));
    // The archive is here and the import job started.
    assert!(matches!(status().activity, Activity::Importing(_)));
    run_import(&mut gadget, MANY_CHUNKS);

    assert_eq!(active_generation().as_deref(), Some("1"));
    let status = status();
    assert_eq!(
        status.installed.expect("installed").file_name,
        "de-en.txt.gz"
    );
    assert_eq!(status.source, Some(ImportSource::Download));
    assert_eq!(status.activity, Activity::Idle);
}

#[test]
fn a_server_error_fails_the_download_with_its_status() {
    let mut gadget = started();
    settings_action(&mut gadget, "download");
    drop(testing::answer_http(
        &mut gadget,
        DOWNLOAD_URL,
        Ok(http::HttpResponse::new(503, b"busy".to_vec())),
    ));
    finish_tasks(&mut gadget);
    assert_eq!(active_generation(), None);
    assert!(failure().expect("recorded").contains("503"));
    assert_eq!(status().activity, Activity::Idle);
}

#[test]
fn a_connection_that_fails_fails_the_download_with_the_reason() {
    let mut gadget = started();
    settings_action(&mut gadget, "download");
    drop(testing::answer_http(
        &mut gadget,
        DOWNLOAD_URL,
        Err(http::HttpError::TimedOut),
    ));
    finish_tasks(&mut gadget);
    assert!(
        failure()
            .expect("recorded")
            .contains("Could not download the word list")
    );
    assert_eq!(status().activity, Activity::Idle);
}

#[test]
fn a_download_ends_although_the_database_refuses_a_write() {
    let mut gadget = started();
    settings_action(&mut gadget, "download");
    testing::Fakes::current().fail_next_sql(SqlError::Other("disk on fire".to_owned()));
    drop(testing::answer_http(
        &mut gadget,
        DOWNLOAD_URL,
        Err(http::HttpError::TimedOut),
    ));
    assert_eq!(status().activity, Activity::Idle);
}

#[test]
fn a_download_that_is_no_word_list_keeps_the_old_data() {
    let mut gadget = started();
    pick(&mut gadget, "de-en.txt", numbered_list(10).as_bytes());
    run_import(&mut gadget, MANY_CHUNKS);
    settings_action(&mut gadget, "download");
    download_answers(&mut gadget, b"<html>not found</html>".to_vec());
    run_import(&mut gadget, MANY_CHUNKS);
    assert_eq!(active_generation().as_deref(), Some("1"));
    assert!(
        failure()
            .expect("recorded")
            .contains("not a Ding word list")
    );
}

#[test]
fn picking_a_file_during_the_download_replaces_it() {
    let mut gadget = started();
    settings_action(&mut gadget, "download");
    pick(&mut gadget, "de-en.txt", numbered_list(15).as_bytes());
    run_import(&mut gadget, MANY_CHUNKS);
    finish_tasks(&mut gadget);
    assert_eq!(count("entry"), 15);
}

#[test]
fn a_gadget_that_stops_during_the_download_starts_without_the_download_state() {
    let mut gadget = started();
    settings_action(&mut gadget, "download");
    assert_eq!(status().activity, Activity::Downloading);
    testing::restart(&mut gadget).expect("the gadget restarts");
    assert_eq!(status().activity, Activity::Idle);
}

// =========================================================
// Retry
// =========================================================

#[test]
fn a_retry_after_a_failed_download_downloads_again() {
    let mut gadget = started();
    settings_action(&mut gadget, "download");
    drop(testing::answer_http(
        &mut gadget,
        DOWNLOAD_URL,
        Err(http::HttpError::TimedOut),
    ));
    finish_tasks(&mut gadget);
    drop(testing::update(
        &mut gadget,
        GadgetEvent::Msg(crate::Msg::Retry),
    ));
    assert_eq!(testing::Fakes::current().http_urls().len(), 2);
}

#[test]
fn a_retry_after_a_failed_file_import_opens_the_file_panel_again() {
    let mut gadget = started();
    pick(&mut gadget, "de-en.txt", b"not a word list\n");
    run_import(&mut gadget, MANY_CHUNKS);
    assert!(failure().is_some());
    drop(testing::update(
        &mut gadget,
        GadgetEvent::Msg(crate::Msg::Retry),
    ));
    drop(testing::answer_pick(
        &mut gadget,
        0,
        Ok(Some(testing::ChosenFile::new(
            "de-en.txt",
            numbered_list(12).as_bytes(),
        ))),
    ));
    run_import(&mut gadget, MANY_CHUNKS);
    assert_eq!(count("entry"), 12);
    assert_eq!(failure(), None);
}

#[test]
fn a_retry_without_an_earlier_import_opens_the_file_panel() {
    let mut gadget = started();
    drop(testing::update(
        &mut gadget,
        GadgetEvent::Msg(crate::Msg::Retry),
    ));
    assert_eq!(testing::pending().len(), 1);
    assert_eq!(testing::pending()[0].kind, testing::RequestKind::Pick);
}

#[test]
fn an_action_the_gadget_does_not_declare_shows_a_message() {
    let mut gadget = started();
    let cmd = testing::update(&mut gadget, GadgetEvent::SettingsAction("nope".to_owned()));
    assert!(matches!(cmd.effects().as_slice(), [Effect::Fail(_)]));
}
