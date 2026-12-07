// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The gadget on the SDK's fakes. The word lists are written for the
//! tests in Ding's format.

use std::io::Write;

use flate2::Compression;
use flate2::write::GzEncoder;
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::testing;

use crate::import::{META_ACTIVE_GEN, META_FAILURE};
use crate::sql::meta_get;
use crate::{Dictionary, Msg};

const DATA_DIRECTORY: &str = "/data";
const WORD_LIST: &str = "/data/files/word-list";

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

fn started() -> testing::TestGadget<Dictionary> {
    testing::start_with::<Dictionary>(|fakes| {
        fakes.set_path_variable("gadget-data", DATA_DIRECTORY)
    })
    .expect("the gadget starts")
}

fn set_data_file(gadget: &mut testing::TestGadget<Dictionary>, path: &str) {
    let _ = testing::update(
        gadget,
        GadgetEvent::SettingChanged {
            key: "data-file".to_owned(),
            value: serde_json::Value::String(path.to_owned()),
        },
    );
}

/// Lets the task's sleeps pass until it has nothing left to wait for.
fn finish_import(gadget: &mut testing::TestGadget<Dictionary>) {
    for _ in 0..10_000 {
        if testing::pending().is_empty() {
            return;
        }
        let _ = testing::elapse(gadget, std::time::Duration::from_millis(50));
    }
    panic!("the import task does not end");
}

fn active_generation() -> Option<String> {
    meta_get(&sql_storage::connection(), META_ACTIVE_GEN).expect("meta reads")
}

#[test]
fn the_gadget_declares_the_prefix_the_launcher_routes() {
    assert_eq!(Dictionary::PREFIXES, ["dict "]);
}

#[test]
fn a_changed_data_file_imports_it_in_steps_between_sleeps() {
    let mut gadget = started();
    testing::Fakes::current().put_file(WORD_LIST, word_list(300).as_bytes());

    set_data_file(&mut gadget, WORD_LIST);
    // The task ran to its first sleep and nothing is live yet.
    assert_eq!(testing::pending().len(), 1);
    assert_eq!(active_generation(), None);

    finish_import(&mut gadget);
    assert_eq!(active_generation().as_deref(), Some("1"));
}

#[test]
fn a_gzip_archive_is_imported_like_the_plain_file() {
    let mut gadget = started();
    testing::Fakes::current().put_file(WORD_LIST, &gzip(&word_list(50)));
    set_data_file(&mut gadget, WORD_LIST);
    finish_import(&mut gadget);
    assert_eq!(active_generation().as_deref(), Some("1"));
}

#[test]
fn a_query_behind_the_prefix_answers_from_the_imported_tables() {
    let mut gadget = started();
    testing::Fakes::current().put_file(WORD_LIST, word_list(30).as_bytes());
    set_data_file(&mut gadget, WORD_LIST);
    finish_import(&mut gadget);

    let (response, _) = testing::query_with_prefix(&gadget, "dict ", "haus007");
    let rows = response.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].item.title_text(), "Haus007 {n}");
    assert_eq!(rows[0].item.subtitle_text(), Some("house007"));
}

#[test]
fn a_query_without_an_installed_dictionary_answers_nothing() {
    let gadget = started();
    let (response, _) = testing::query_with_prefix(&gadget, "dict ", "haus");
    assert!(response.rows().is_empty());
}

#[test]
fn a_file_outside_the_grant_imports_nothing() {
    let mut gadget = started();
    testing::Fakes::current().put_file("/elsewhere/word-list", word_list(5).as_bytes());
    set_data_file(&mut gadget, "/elsewhere/word-list");
    finish_import(&mut gadget);
    assert_eq!(active_generation(), None);
}

#[test]
fn a_missing_file_imports_nothing() {
    let mut gadget = started();
    set_data_file(&mut gadget, "/data/files/missing");
    finish_import(&mut gadget);
    assert_eq!(active_generation(), None);
}

#[test]
fn a_file_that_is_no_word_list_keeps_the_old_data_and_records_the_failure() {
    let mut gadget = started();
    testing::Fakes::current().put_file(WORD_LIST, word_list(10).as_bytes());
    set_data_file(&mut gadget, WORD_LIST);
    finish_import(&mut gadget);

    testing::Fakes::current().put_file(WORD_LIST, b"just some text\n");
    set_data_file(&mut gadget, WORD_LIST);
    finish_import(&mut gadget);

    assert_eq!(active_generation().as_deref(), Some("1"));
    let failure = meta_get(&sql_storage::connection(), META_FAILURE).expect("meta reads");
    assert!(
        failure
            .expect("a failure is recorded")
            .contains("not a Ding word list")
    );
}

#[test]
fn a_second_pick_during_an_import_replaces_the_running_import() {
    let mut gadget = started();
    testing::Fakes::current().put_file(WORD_LIST, word_list(2000).as_bytes());
    set_data_file(&mut gadget, WORD_LIST);
    assert_eq!(testing::pending().len(), 1);

    testing::Fakes::current().put_file("/data/files/second", word_list(20).as_bytes());
    set_data_file(&mut gadget, "/data/files/second");
    finish_import(&mut gadget);

    let db = sql_storage::connection();
    let entries = db.query("SELECT COUNT(*) FROM entry", &[]).expect("counts");
    assert_eq!(entries, [vec![sql_storage::SqlValue::Integer(20)]]);
}

#[test]
fn clearing_the_data_file_removes_the_data_and_the_dictionary_stops_answering() {
    let mut gadget = started();
    testing::Fakes::current().put_file(WORD_LIST, word_list(120).as_bytes());
    set_data_file(&mut gadget, WORD_LIST);
    finish_import(&mut gadget);
    assert_eq!(active_generation().as_deref(), Some("1"));

    set_data_file(&mut gadget, "");
    // The dictionary is not live from the first statement of the removal.
    assert_eq!(active_generation(), None);
    let (response, _) = testing::query_with_prefix(&gadget, "dict ", "haus007");
    assert!(response.rows().is_empty());
    finish_import(&mut gadget);

    let db = sql_storage::connection();
    for table in ["entry", "term", "word", "meta"] {
        let rows = db
            .query(&format!("SELECT COUNT(*) FROM {table}"), &[])
            .expect("counts");
        assert_eq!(rows, [vec![sql_storage::SqlValue::Integer(0)]], "{table}");
    }
}

#[test]
fn clearing_the_data_file_of_an_empty_dictionary_removes_nothing_and_ends() {
    let mut gadget = started();
    set_data_file(&mut gadget, "");
    finish_import(&mut gadget);
    assert_eq!(active_generation(), None);
}

#[test]
fn clearing_the_data_file_stops_a_running_import() {
    let mut gadget = started();
    testing::Fakes::current().put_file(WORD_LIST, word_list(2000).as_bytes());
    set_data_file(&mut gadget, WORD_LIST);
    assert_eq!(testing::pending().len(), 1);

    set_data_file(&mut gadget, "");
    finish_import(&mut gadget);
    assert_eq!(active_generation(), None);
    let db = sql_storage::connection();
    let entries = db.query("SELECT COUNT(*) FROM entry", &[]).expect("counts");
    assert_eq!(entries, [vec![sql_storage::SqlValue::Integer(0)]]);
}

#[test]
fn another_setting_starts_no_import() {
    let mut gadget = started();
    let _ = testing::update(
        &mut gadget,
        GadgetEvent::SettingChanged {
            key: "other".to_owned(),
            value: serde_json::Value::String(WORD_LIST.to_owned()),
        },
    );
    assert!(testing::pending().is_empty());
}

#[test]
fn the_copy_action_writes_the_text_and_dismisses() {
    let mut gadget = started();
    let cmd = testing::update(&mut gadget, GadgetEvent::Msg(Msg::Copy("house".to_owned())));
    assert_eq!(cmd.effects(), [Effect::Dismiss]);
    assert_eq!(
        testing::Fakes::current().clipboard_text().as_deref(),
        Some("house")
    );
}

#[test]
fn a_failing_clipboard_shows_a_message() {
    let mut gadget = started();
    testing::Fakes::current().fail_clipboard(true);
    let cmd = testing::update(&mut gadget, GadgetEvent::Msg(Msg::Copy("house".to_owned())));
    assert!(matches!(cmd.effects().as_slice(), [Effect::ShowMessage(_)]));
}
