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
use torchsnap_gadget_sdk::jobs::{EndReason, Phase as JobPhase};
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::testing::{self, TestGadget};

use crate::Dictionary;
use crate::status::{Activity, ImportSource, read_status};
use crate::tasks::DOWNLOAD_URL;
use crate::test_support::*;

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

fn status() -> crate::status::Status {
    read_status(&sql_storage::connection()).expect("reads")
}

fn ended_with_failure() -> String {
    match job_status().expect("the job has a status").phase {
        JobPhase::Ended(EndReason::Failed(reason)) => reason,
        other => panic!("the job did not fail: {other:?}"),
    }
}

// =========================================================
// A picked file
// =========================================================

#[test]
fn picking_a_file_starts_the_import_and_its_first_chunk_runs_at_once() {
    let mut gadget = started();
    pick(&mut gadget, "de-en.txt", numbered_list(300).as_bytes(), 1);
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
    pick(&mut gadget, "de-en.txt", text.as_bytes(), 1);
    run_import(&mut gadget, MANY_CHUNKS);
    assert_eq!(active_generation().as_deref(), Some("1"));
    assert_eq!(count("entry"), lines as i64);
}

#[test]
fn a_pick_whose_copy_is_gone_records_why_nothing_was_imported() {
    let mut gadget = started();
    let record = serde_json::json!({"name": "de-en.txt", "size": 10, "picked_at": 1});
    testing::Fakes::current().set_setting("data-file", &record.to_string());
    drop(testing::update(
        &mut gadget,
        GadgetEvent::SettingChanged {
            key: "data-file".to_owned(),
            value: record,
        },
    ));
    run_import(&mut gadget, MANY_CHUNKS);
    assert_eq!(active_generation(), None);
    assert!(ended_with_failure().contains("cannot be opened"));
    assert!(failure().expect("recorded").contains("cannot be opened"));
}

#[test]
fn a_file_that_is_no_word_list_keeps_the_old_data_and_records_the_failure() {
    let mut gadget = started();
    pick(&mut gadget, "de-en.txt", numbered_list(10).as_bytes(), 1);
    run_import(&mut gadget, MANY_CHUNKS);

    pick(&mut gadget, "other.txt", b"just some text\n", 2);
    run_import(&mut gadget, MANY_CHUNKS);

    assert_eq!(active_generation().as_deref(), Some("1"));
    assert!(
        failure()
            .expect("recorded")
            .contains("not a Ding word list")
    );
}

#[test]
fn a_setting_that_is_no_pick_starts_no_import() {
    let mut gadget = started();
    for value in [
        serde_json::json!(5),
        serde_json::json!("de-en.txt"),
        serde_json::json!(null),
    ] {
        drop(testing::update(
            &mut gadget,
            GadgetEvent::SettingChanged {
                key: "data-file".to_owned(),
                value,
            },
        ));
    }
    assert!(testing::pending().is_empty());
    assert_eq!(job_status(), None);
}

#[test]
fn another_setting_starts_no_import() {
    let mut gadget = started();
    drop(testing::update(
        &mut gadget,
        GadgetEvent::SettingChanged {
            key: "other".to_owned(),
            value: serde_json::json!({"name": "x", "size": 1, "picked_at": 1}),
        },
    ));
    assert!(testing::pending().is_empty());
}

// =========================================================
// A re-import
// =========================================================

#[test]
fn a_re_import_leaves_no_old_rows_and_no_free_pages() {
    let mut gadget = started();
    pick(&mut gadget, "de-en.txt", numbered_list(400).as_bytes(), 1);
    finish_tasks(&mut gadget);
    assert_eq!(active_generation().as_deref(), Some("1"));
    let first_rows = count("term");

    pick(&mut gadget, "de-en.txt", numbered_list(400).as_bytes(), 2);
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
fn removing_the_file_removes_the_data() {
    let mut gadget = started();
    pick(&mut gadget, "de-en.txt", numbered_list(120).as_bytes(), 1);
    run_import(&mut gadget, MANY_CHUNKS);
    assert_eq!(active_generation().as_deref(), Some("1"));

    remove_file(&mut gadget);
    finish_tasks(&mut gadget);
    assert_eq!(active_generation(), None);
    for table in ["entry", "term", "word", "meta"] {
        assert_eq!(count(table), 0, "{table}");
    }
}

#[test]
fn the_remove_action_removes_the_data_too() {
    let mut gadget = started();
    pick(&mut gadget, "de-en.txt", numbered_list(30).as_bytes(), 1);
    run_import(&mut gadget, MANY_CHUNKS);
    settings_action(&mut gadget, "remove");
    finish_tasks(&mut gadget);
    assert_eq!(count("entry"), 0);
}

#[test]
fn removing_from_an_empty_dictionary_removes_nothing_and_ends() {
    let mut gadget = started();
    remove_file(&mut gadget);
    finish_tasks(&mut gadget);
    assert_eq!(active_generation(), None);
}

#[test]
fn removing_stops_a_running_import_and_waits_for_its_clean_up() {
    let mut gadget = started();
    testing::Fakes::current().clock_step(Duration::from_millis(150));
    pick(&mut gadget, "big.txt", numbered_list(2000).as_bytes(), 1);
    run_import(&mut gadget, 3);
    assert!(count("entry") > 0);

    testing::Fakes::current().clock_step(Duration::ZERO);
    remove_file(&mut gadget);
    finish_tasks(&mut gadget);
    assert_eq!(active_generation(), None);
    assert_eq!(count("entry"), 0);
    assert_eq!(count("term"), 0);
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
    assert!(failure().expect("recorded").contains("The download failed"));
    assert_eq!(status().activity, Activity::Idle);
}

#[test]
fn a_download_that_is_no_word_list_keeps_the_old_data() {
    let mut gadget = started();
    pick(&mut gadget, "de-en.txt", numbered_list(10).as_bytes(), 1);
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
    pick(&mut gadget, "de-en.txt", numbered_list(15).as_bytes(), 1);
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
fn a_retry_after_a_failed_file_import_reads_the_file_again() {
    let mut gadget = started();
    pick(&mut gadget, "de-en.txt", b"not a word list\n", 1);
    run_import(&mut gadget, MANY_CHUNKS);
    assert!(failure().is_some());
    testing::Fakes::current().put_file(PICKED_COPY, numbered_list(12).as_bytes());
    drop(testing::update(
        &mut gadget,
        GadgetEvent::Msg(crate::Msg::Retry),
    ));
    run_import(&mut gadget, MANY_CHUNKS);
    assert_eq!(count("entry"), 12);
    assert_eq!(failure(), None);
}

#[test]
fn a_retry_without_a_chosen_file_records_why_nothing_happened() {
    let mut gadget = started();
    drop(testing::update(
        &mut gadget,
        GadgetEvent::Msg(crate::Msg::Retry),
    ));
    assert_eq!(failure().as_deref(), Some("No file is chosen"));
}

#[test]
fn an_action_the_gadget_does_not_declare_shows_a_message() {
    let mut gadget = started();
    let cmd = testing::update(&mut gadget, GadgetEvent::SettingsAction("nope".to_owned()));
    assert!(matches!(cmd.effects().as_slice(), [Effect::ShowMessage(_)]));
}
