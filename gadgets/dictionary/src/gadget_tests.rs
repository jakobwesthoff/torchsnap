// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The gadget on the SDK's fakes: the import from a picked file and from
//! the download, and the removal. The word lists are written for the tests
//! in Ding's format.

use std::io::Write;
use std::time::Duration;

use flate2::Compression;
use flate2::write::GzEncoder;
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::testing::{self, TestGadget};

use crate::Dictionary;
use crate::import::{META_ACTIVE_GEN, META_FAILURE};
use crate::sql::meta_get;
use crate::status::{ImportSource, Phase, read_status};
use crate::tasks::DOWNLOAD_URL;

/// Where the host keeps the copy of the file the user picked.
const PICKED_COPY: &str = "/data/files/data-file";

fn word_list(lines: usize) -> String {
    let entries: Vec<String> = (0..lines)
        .map(|n| format!("Haus{n:03} {{n}} | Häuser{n:03} {{pl}} :: house{n:03} | houses{n:03}"))
        .collect();
    format!(
        "# Version: test\n# License: GPL\n# Stats: {} entries ({lines} main + 0 additional)\n{}\n",
        lines * 2,
        entries.join("\n")
    )
}

fn gzip(text: &str) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(text.as_bytes())
        .expect("the encoder takes the text");
    encoder.finish().expect("the encoder finishes")
}

fn started() -> TestGadget<Dictionary> {
    testing::start_with::<Dictionary>(|fakes| fakes.set_path_variable("gadget-data", "/data"))
        .expect("the gadget starts")
}

/// What the host does when the user picks `bytes` in the file item: it
/// copies the file and writes the record.
fn pick(gadget: &mut TestGadget<Dictionary>, name: &str, bytes: &[u8], picked_at: i64) {
    testing::Fakes::current().put_file(PICKED_COPY, bytes);
    let record = serde_json::json!({
        "name": name,
        "size": bytes.len(),
        "picked_at": picked_at,
    });
    testing::Fakes::current().set_setting("data-file", &record.to_string());
    drop(testing::update(
        gadget,
        GadgetEvent::SettingChanged {
            key: "data-file".to_owned(),
            value: record,
        },
    ));
}

/// What the host does when the user removes the file: the setting is the
/// empty string.
fn remove_file(gadget: &mut TestGadget<Dictionary>) {
    testing::Fakes::current().set_setting("data-file", "\"\"");
    drop(testing::update(
        gadget,
        GadgetEvent::SettingChanged {
            key: "data-file".to_owned(),
            value: serde_json::Value::String(String::new()),
        },
    ));
}

fn settings_action(gadget: &mut TestGadget<Dictionary>, id: &str) {
    drop(testing::update(
        gadget,
        GadgetEvent::SettingsAction(id.to_owned()),
    ));
}

/// Lets the task's sleeps pass until it has nothing left to wait for.
fn finish_import(gadget: &mut TestGadget<Dictionary>) {
    for _ in 0..10_000 {
        if testing::pending().is_empty() {
            return;
        }
        drop(testing::elapse(gadget, Duration::from_millis(50)));
    }
    panic!("the task does not end");
}

fn active_generation() -> Option<String> {
    meta_get(&sql_storage::connection(), META_ACTIVE_GEN).expect("meta reads")
}

fn failure() -> Option<String> {
    meta_get(&sql_storage::connection(), META_FAILURE).expect("meta reads")
}

fn count(table: &str) -> sql_storage::SqlValue {
    sql_storage::connection()
        .query(&format!("SELECT COUNT(*) FROM {table}"), &[])
        .expect("counts")[0][0]
        .clone()
}

// =========================================================
// A picked file
// =========================================================

#[test]
fn picking_a_file_imports_it_in_steps_between_sleeps() {
    let mut gadget = started();
    pick(&mut gadget, "de-en.txt", word_list(300).as_bytes(), 1);
    // The task ran to its first sleep and nothing is live yet.
    assert_eq!(testing::pending().len(), 1);
    assert_eq!(active_generation(), None);

    finish_import(&mut gadget);
    assert_eq!(active_generation().as_deref(), Some("1"));
    let status = read_status(&sql_storage::connection()).expect("reads");
    assert_eq!(status.installed.expect("installed").file_name, "de-en.txt");
    assert_eq!(status.progress, None);
    assert_eq!(status.source, Some(ImportSource::File));
}

#[test]
fn a_gzip_archive_is_imported_like_the_plain_file() {
    let mut gadget = started();
    pick(&mut gadget, "de-en.txt.gz", &gzip(&word_list(50)), 1);
    finish_import(&mut gadget);
    assert_eq!(active_generation().as_deref(), Some("1"));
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
    finish_import(&mut gadget);
    assert_eq!(active_generation().as_deref(), Some("1"));
    assert_eq!(count("entry"), sql_storage::SqlValue::Integer(lines as i64));
}

#[test]
fn a_pick_whose_copy_is_gone_records_why_nothing_was_imported() {
    let mut gadget = started();
    testing::Fakes::current().set_setting(
        "data-file",
        r#"{"name":"de-en.txt","size":10,"picked_at":1}"#,
    );
    drop(testing::update(
        &mut gadget,
        GadgetEvent::SettingChanged {
            key: "data-file".to_owned(),
            value: serde_json::json!({"name": "de-en.txt", "size": 10, "picked_at": 1}),
        },
    ));
    finish_import(&mut gadget);
    assert_eq!(active_generation(), None);
    assert!(failure().expect("a failure").contains("cannot be opened"));
}

#[test]
fn a_file_that_is_no_word_list_keeps_the_old_data_and_records_the_failure() {
    let mut gadget = started();
    pick(&mut gadget, "de-en.txt", word_list(10).as_bytes(), 1);
    finish_import(&mut gadget);

    pick(&mut gadget, "other.txt", b"just some text\n", 2);
    finish_import(&mut gadget);

    assert_eq!(active_generation().as_deref(), Some("1"));
    assert!(
        failure()
            .expect("a failure")
            .contains("not a Ding word list")
    );
}

#[test]
fn picking_again_during_an_import_replaces_the_running_import() {
    let mut gadget = started();
    pick(&mut gadget, "big.txt", word_list(2000).as_bytes(), 1);
    assert_eq!(testing::pending().len(), 1);
    pick(&mut gadget, "small.txt", word_list(20).as_bytes(), 2);
    finish_import(&mut gadget);
    assert_eq!(count("entry"), sql_storage::SqlValue::Integer(20));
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
// Removal
// =========================================================

#[test]
fn removing_the_file_removes_the_data() {
    let mut gadget = started();
    pick(&mut gadget, "de-en.txt", word_list(120).as_bytes(), 1);
    finish_import(&mut gadget);
    assert_eq!(active_generation().as_deref(), Some("1"));

    remove_file(&mut gadget);
    // The dictionary is not live from the first statement of the removal.
    assert_eq!(active_generation(), None);
    finish_import(&mut gadget);
    for table in ["entry", "term", "word", "meta"] {
        assert_eq!(count(table), sql_storage::SqlValue::Integer(0), "{table}");
    }
}

#[test]
fn the_remove_action_removes_the_data_too() {
    let mut gadget = started();
    pick(&mut gadget, "de-en.txt", word_list(30).as_bytes(), 1);
    finish_import(&mut gadget);
    settings_action(&mut gadget, "remove");
    finish_import(&mut gadget);
    assert_eq!(count("entry"), sql_storage::SqlValue::Integer(0));
}

#[test]
fn removing_from_an_empty_dictionary_removes_nothing_and_ends() {
    let mut gadget = started();
    remove_file(&mut gadget);
    finish_import(&mut gadget);
    assert_eq!(active_generation(), None);
}

#[test]
fn removing_stops_a_running_import() {
    let mut gadget = started();
    pick(&mut gadget, "big.txt", word_list(2000).as_bytes(), 1);
    assert_eq!(testing::pending().len(), 1);
    remove_file(&mut gadget);
    finish_import(&mut gadget);
    assert_eq!(active_generation(), None);
    assert_eq!(count("entry"), sql_storage::SqlValue::Integer(0));
}

// =========================================================
// The download
// =========================================================

#[test]
fn the_download_action_asks_the_server_for_the_archive() {
    let mut gadget = started();
    settings_action(&mut gadget, "download");
    assert_eq!(testing::Fakes::current().http_urls(), [DOWNLOAD_URL]);
    let progress = read_status(&sql_storage::connection())
        .expect("reads")
        .progress
        .expect("the download shows as progress");
    assert_eq!(progress.phase, Phase::Download);
    assert_eq!(progress.total, None);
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
    drop(testing::answer_http(
        &mut gadget,
        DOWNLOAD_URL,
        testing::http_ok(gzip(&word_list(40))),
    ));
    finish_import(&mut gadget);
    assert_eq!(active_generation().as_deref(), Some("1"));
    let status = read_status(&sql_storage::connection()).expect("reads");
    assert_eq!(
        status.installed.expect("installed").file_name,
        "de-en.txt.gz"
    );
    assert_eq!(status.source, Some(ImportSource::Download));
    assert_eq!(status.progress, None);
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
    finish_import(&mut gadget);
    assert_eq!(active_generation(), None);
    assert!(failure().expect("a failure").contains("503"));
    assert_eq!(
        read_status(&sql_storage::connection())
            .expect("reads")
            .progress,
        None
    );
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
    finish_import(&mut gadget);
    assert!(
        failure()
            .expect("a failure")
            .contains("The download failed")
    );
}

#[test]
fn a_download_that_is_no_word_list_keeps_the_old_data() {
    let mut gadget = started();
    pick(&mut gadget, "de-en.txt", word_list(10).as_bytes(), 1);
    finish_import(&mut gadget);
    settings_action(&mut gadget, "download");
    drop(testing::answer_http(
        &mut gadget,
        DOWNLOAD_URL,
        testing::http_ok(b"<html>not found</html>".to_vec()),
    ));
    finish_import(&mut gadget);
    assert_eq!(active_generation().as_deref(), Some("1"));
    assert!(
        failure()
            .expect("a failure")
            .contains("not a Ding word list")
    );
}

#[test]
fn picking_a_file_during_the_download_replaces_it() {
    let mut gadget = started();
    settings_action(&mut gadget, "download");
    pick(&mut gadget, "de-en.txt", word_list(15).as_bytes(), 1);
    finish_import(&mut gadget);
    assert_eq!(count("entry"), sql_storage::SqlValue::Integer(15));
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
    finish_import(&mut gadget);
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
    finish_import(&mut gadget);
    assert!(failure().is_some());
    testing::Fakes::current().put_file(PICKED_COPY, word_list(12).as_bytes());
    drop(testing::update(
        &mut gadget,
        GadgetEvent::Msg(crate::Msg::Retry),
    ));
    finish_import(&mut gadget);
    assert_eq!(count("entry"), sql_storage::SqlValue::Integer(12));
    assert_eq!(failure(), None);
}

#[test]
fn an_action_the_gadget_does_not_declare_shows_a_message() {
    let mut gadget = started();
    let cmd = testing::update(&mut gadget, GadgetEvent::SettingsAction("nope".to_owned()));
    assert!(matches!(cmd.effects().as_slice(), [Effect::ShowMessage(_)]));
}
