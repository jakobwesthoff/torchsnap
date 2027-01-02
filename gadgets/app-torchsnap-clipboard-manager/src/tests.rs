// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::Path;
use std::time::Duration;
use torchsnap_gadget_sdk::images::{ImageError, ImageFormat, ImageSize, TransformedImage};

use torchsnap_gadget_manifest::{GadgetIcon, Manifest};
use torchsnap_gadget_sdk::blobs::Blob;
use torchsnap_gadget_sdk::clipboard::ClipFormat;
use torchsnap_gadget_sdk::logging::{Level, field};
use torchsnap_gadget_sdk::sql_storage::{self, SqlError, SqlHandle, SqlValue};
use torchsnap_gadget_sdk::testing::{
    self, ClipboardCopy, Fakes, StartedRequest, TestGadget, TestSession,
};
use torchsnap_gadget_sdk::time;
use torchsnap_gadget_ui::ui::Primitive;

use super::*;
use crate::history;
use crate::statistics::{self, StatisticsView};
use crate::test_support::{
    DAY, assert_in_step, blob_keys, blob_of, column, copy_text, found, number, picture_info,
    small_gadget,
};
use crate::view::HistoryView;

#[test]
fn strings_are_the_ones_settings_lists() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("manifest.toml");
    let text = std::fs::read_to_string(path).expect("the manifest is readable");

    let gadget = Manifest::parse(&text).expect("the manifest parses").gadget;

    assert_eq!(gadget.name, "Clipboard");
    assert_eq!(
        gadget.description,
        "Clipboard history with search and paste"
    );
    assert!(
        matches!(&gadget.icon, GadgetIcon::Hero(name) if name == "clipboard-document-list"),
        "{:?}",
        gadget.icon
    );
}

#[test]
fn the_gadget_starts_with_its_manifest() {
    testing::start::<ClipboardGadget>().expect("the gadget starts");
}

#[test]
fn the_history_may_grow_to_4_gib() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("manifest.toml");
    let text = std::fs::read_to_string(path).expect("the manifest is readable");

    let storage = Manifest::parse(&text).expect("the manifest parses").storage;

    let sql = storage.and_then(|storage| storage.sql).expect("a database");
    assert_eq!(sql.database_bytes(), 4 * 1024 * 1024 * 1024);
}

// =========================================================
// Helpers
// =========================================================

fn started() -> (TestGadget<ClipboardGadget>, SqlHandle) {
    let gadget = testing::start::<ClipboardGadget>().expect("the gadget starts");
    (gadget, sql_storage::connection())
}

/// Stores a text entry that was copied `days` days ago and returns its id.
fn copied_days_ago(db: &SqlHandle, days: i64, body: &str) -> String {
    copy_text(db, time::now_unix_seconds() - days * DAY, body)
}

/// Entries without content, copied one second after another from `since` on,
/// one more than a part takes.
fn more_entries_than_one_part(db: &SqlHandle, since: i64) {
    db.execute(
        "WITH RECURSIVE n (at) AS (SELECT 1 UNION ALL SELECT at + 1 FROM n LIMIT 1001)
         INSERT INTO clipboard_entries (id, copied_at, primary_format, title, index_text)
         SELECT 'e' || at, ?1 + at, 'text', 'old', 'old' FROM n",
        &[SqlValue::from(since)],
    )
    .expect("fill the history");
}

fn more_old_entries_than_one_part(db: &SqlHandle) {
    more_entries_than_one_part(db, 0);
}

/// Like [`more_old_entries_than_one_part`], inside every storage time, so
/// that only "Clear history" deletes them.
fn more_recent_entries_than_one_part(db: &SqlHandle) {
    more_entries_than_one_part(db, time::now_unix_seconds() - 2_000);
}

fn entries(db: &SqlHandle) -> i64 {
    number(db, "SELECT count(*) FROM clipboard_entries")
}

fn change_setting(gadget: &mut TestGadget<ClipboardGadget>, json: &str) -> Cmd<Msg> {
    Fakes::current().set_setting("retention_days", json);
    testing::update(
        gadget,
        GadgetEvent::SettingChanged {
            key: "retention_days".to_owned(),
            value: serde_json::from_str(json).expect("a value"),
        },
    )
}

fn clear_history(gadget: &mut TestGadget<ClipboardGadget>) -> Cmd<Msg> {
    testing::update(
        gadget,
        GadgetEvent::SettingsAction("clear-history".to_owned()),
    )
}

/// Lets the wait before a clean-up pass.
fn let_the_clean_up_run(gadget: &mut TestGadget<ClipboardGadget>) {
    drop(testing::elapse(gadget, Duration::from_secs(1)));
}

/// Lets every part of a "Clear history" and the wait before its end pass.
fn let_the_clear_run(gadget: &mut TestGadget<ClipboardGadget>) {
    drop(testing::elapse(gadget, Duration::from_secs(2)));
}

/// Lets the parts of a "Clear history" run, not the wait before its end.
fn let_the_parts_run(gadget: &mut TestGadget<ClipboardGadget>) {
    drop(testing::elapse(gadget, Duration::from_millis(50)));
}

fn requested_clear(db: &SqlHandle) -> Option<i64> {
    history::requested_clear(db).expect("the request is read")
}

fn settings_view(gadget: &TestGadget<ClipboardGadget>) -> TestSession<StatisticsView> {
    testing::open::<StatisticsView>(gadget, OpenRequest::new("")).expect("the view opens")
}

/// The texts of the settings view, and `<spinner>` where one turns.
fn shown(session: &TestSession<StatisticsView>) -> Vec<String> {
    let mut shown = Vec::new();
    session.tree().walk(&mut |node| match node {
        Primitive::Text(text) => shown.push(text.text.as_str().to_owned()),
        Primitive::Animate(_) => shown.push("<spinner>".to_owned()),
        _ => {}
    });
    shown
}

const CLEANING: [&str; 2] = ["<spinner>", "Cleaning up the database"];

/// The statistics of a history without entries: the labels, then the values.
const EMPTY_HISTORY: [&str; 4] = ["Total entries", "Storage used", "0", "0 B"];

/// The views the gadget told of a change since the last call.
fn notified_since(start: usize) -> Vec<String> {
    Fakes::current().notified()[start..]
        .iter()
        .map(|(_, message)| {
            let message: serde_json::Value = serde_json::from_str(message).expect("JSON");
            message["view"].as_str().expect("a view").to_owned()
        })
        .collect()
}

/// Whether the term stands in an index, deleted or not.
fn indexed(db: &SqlHandle, term: &str) -> bool {
    ["clipboard_words", "clipboard_fragments"]
        .iter()
        .any(|index| {
            db.query(
                &format!("SELECT block FROM {index}_data WHERE id > 10"),
                &[],
            )
            .expect("read the index")
            .iter()
            .filter_map(|row| row.blob(0))
            .any(|block| {
                block
                    .windows(term.len())
                    .any(|part| part == term.as_bytes())
            })
        })
}

fn warnings() -> Vec<String> {
    Fakes::current().take_messages(Level::Warn)
}

fn injected() -> SqlError {
    SqlError::Other("injected".to_owned())
}

// =========================================================
// Opening the history
// =========================================================

fn open_history() -> Vec<torchsnap_gadget_sdk::Effect> {
    Cmd::<Msg>::open_view(ViewRequest::new::<HistoryView>()).effects()
}

#[test]
fn the_catalog_entry_opens_the_history_view() {
    let (mut gadget, _db) = started();

    let catalog = testing::catalog(&gadget);

    let [entry] = &catalog[..] else {
        panic!("one entry, got {}", catalog.len());
    };
    assert_eq!(entry.key(), "clipboard-history");
    assert_eq!(entry.title_text(), "Clipboard History");
    assert_eq!(
        entry.subtitle_text(),
        Some("Browse and paste from clipboard history")
    );
    assert_eq!(
        entry.icon_ref(),
        Some(&Icon::Hero("clipboard-document-list".into()))
    );
    let keywords: Vec<&str> = entry
        .keyword_list()
        .iter()
        .map(|word| word.as_str())
        .collect();
    assert_eq!(keywords, ["clipboard", "paste", "history", "copy"]);
    assert_eq!(
        entry.actions(),
        &Actions::new().primary("Open", Msg::OpenHistory)
    );

    let opened = testing::update(&mut gadget, GadgetEvent::Msg(Msg::OpenHistory));
    assert_eq!(opened.effects(), open_history());
}

#[test]
fn the_shortcut_opens_the_history_view() {
    let (mut gadget, _db) = started();

    let opened = testing::update(
        &mut gadget,
        GadgetEvent::Shortcut("open-clipboard".to_owned()),
    );

    assert_eq!(opened.effects(), open_history());
}

// =========================================================
// The storage time
// =========================================================

#[test]
fn the_gadget_subscribes_its_retention_timer_and_the_clipboard() {
    let (gadget, _db) = started();

    assert_eq!(
        testing::subscriptions(&gadget),
        [
            Sub::every("retention", Duration::from_secs(30 * 60), Msg::Expire).soon_after_start(),
            Sub::clipboard(),
        ]
    );
}

#[test]
fn the_retention_timer_deletes_the_expired_entries_and_tells_the_views() {
    let (mut gadget, db) = started();
    let old = copied_days_ago(&db, 40, "жщю");
    copied_days_ago(&db, 1, "fresh");
    let before = Fakes::current().notified().len();

    drop(testing::tick(&mut gadget, "retention"));

    assert_eq!(found(&db, ""), ["fresh"]);
    assert_eq!(blob_of(&db, &old, ClipFormat::Text), None);
    assert_eq!(notified_since(before), ["history", "statistics"]);

    let_the_clean_up_run(&mut gadget);
    assert!(indexed(&db, "жщю"), "the timer starts no clean-up");
}

#[test]
fn the_retention_timer_records_how_many_entries_it_deleted() {
    let (mut gadget, db) = started();
    copied_days_ago(&db, 40, "old");
    Fakes::current().take_logs();

    drop(testing::tick(&mut gadget, "retention"));
    drop(testing::tick(&mut gadget, "retention"));

    let records: Vec<_> = Fakes::current()
        .take_logs()
        .into_iter()
        .map(|log| (log.level, log.message, log.fields))
        .collect();
    assert_eq!(
        records,
        [(
            Level::Debug,
            "Deleted 1 entry older than 30 days".to_owned(),
            vec![field("entries", &1_u64), field("days", &30_u64)]
        )]
    );
}

#[test]
fn the_retention_cleanup_reads_the_days_anew_on_every_run() {
    let (mut gadget, db) = started();
    copied_days_ago(&db, 10, "ten days old");
    let before = Fakes::current().notified().len();
    drop(testing::tick(&mut gadget, "retention"));
    assert_eq!(entries(&db), 1, "inside the storage time");
    assert!(notified_since(before).is_empty(), "nothing was deleted");

    Fakes::current().set_setting("retention_days", "5");
    drop(testing::tick(&mut gadget, "retention"));

    assert_eq!(entries(&db), 0, "outside the shortened storage time");
}

#[test]
fn a_change_of_the_storage_time_deletes_what_it_expires_at_once() {
    let (mut gadget, db) = started();
    copied_days_ago(&db, 10, "ten days old");

    drop(change_setting(&mut gadget, "5"));

    assert_eq!(entries(&db), 0);
}

#[test]
fn the_storage_time_is_the_setting_in_whole_days_of_at_least_one() {
    // The values the gadget is told one after the other, the ages of the
    // entries in days and the ages that are left.
    let cases: [(&[&str], &[i64], &[i64]); 6] = [
        (&["0"], &[0, 2], &[0]),
        (&["4294967296"], &[40], &[40]),
        (&["90"], &[40, 100], &[40]),
        (&["90", "-5"], &[20, 40], &[20]),
        (&["90", "\"7\""], &[20, 40], &[20]),
        (&["90", "1.5"], &[20, 40], &[20]),
    ];
    for (values, ages, left) in cases {
        let (mut gadget, db) = started();
        let ids: Vec<(i64, String)> = ages
            .iter()
            .map(|&age| (age, copied_days_ago(&db, age, &format!("{age} days"))))
            .collect();

        // The last value is the one that counts, so the earlier ones are
        // set before the entries could expire under them.
        for value in values {
            drop(change_setting(&mut gadget, value));
        }

        let kept = column(&db, "SELECT id FROM clipboard_entries ORDER BY seq");
        let expected: Vec<String> = ids
            .iter()
            .filter(|(age, _)| left.contains(age))
            .map(|(_, id)| id.clone())
            .collect();
        assert_eq!(kept, expected, "{values:?}");
    }
}

#[test]
fn each_thousand_expired_entries_go_in_a_call_of_its_own() {
    let (mut gadget, db) = started();
    more_old_entries_than_one_part(&db);

    let before = Fakes::current().notified().len();
    drop(change_setting(&mut gadget, "30"));
    assert_eq!(entries(&db), 1, "the rest waits");
    assert!(notified_since(before).contains(&"history".to_owned()));

    drop(testing::elapse(&mut gadget, Duration::from_millis(50)));
    assert_eq!(entries(&db), 0);
}

// =========================================================
// Cleaning up the database
// =========================================================

#[test]
fn a_change_of_the_storage_time_cleans_up_and_says_so_meanwhile() {
    let (mut gadget, db) = started();
    copied_days_ago(&db, 40, "жщю");
    drop(testing::tick(&mut gadget, "retention"));
    let before = Fakes::current().notified().len();

    drop(change_setting(&mut gadget, "30"));

    let mut view = settings_view(&gadget);
    assert_eq!(shown(&view), CLEANING);
    assert!(notified_since(before).contains(&"statistics".to_owned()));
    assert!(indexed(&db, "жщю"), "no clean-up statement ran yet");

    let before = Fakes::current().notified().len();
    let_the_clean_up_run(&mut gadget);

    assert!(!indexed(&db, "жщю"), "both indexes were optimized");
    assert!(notified_since(before).contains(&"statistics".to_owned()));
    drop(view.notify(&statistics::Changed));
    assert_eq!(shown(&view)[0], "Total entries");
}

#[test]
fn two_changes_within_the_wait_clean_up_once() {
    let (mut gadget, _db) = started();
    drop(change_setting(&mut gadget, "30"));
    drop(change_setting(&mut gadget, "31"));
    // The fourth statement of a clean-up is its vacuum.
    Fakes::current().fail_sql_after(3, injected());
    Fakes::current().fail_sql_after(2, injected());

    let_the_clean_up_run(&mut gadget);

    let warnings = warnings();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].starts_with("Could not tidy the database: vacuum the database: "),
        "{warnings:?}"
    );
}

#[test]
fn a_clean_up_while_entries_still_expire_is_followed_by_another() {
    let (mut gadget, db) = started();
    more_old_entries_than_one_part(&db);
    drop(change_setting(&mut gadget, "30"));

    // The clean-up an earlier change started falls due before the last part.
    drop(testing::update(&mut gadget, GadgetEvent::Msg(Msg::CleanUp)));
    assert_eq!(entries(&db), 1);
    assert_eq!(shown(&settings_view(&gadget)), CLEANING);

    drop(testing::elapse(&mut gadget, Duration::from_millis(50)));
    let_the_clean_up_run(&mut gadget);

    assert_eq!(shown(&settings_view(&gadget))[0], "Total entries");
}

#[test]
fn a_clean_up_leaves_the_database_alone_while_entries_still_expire() {
    let (mut gadget, db) = started();
    more_old_entries_than_one_part(&db);
    drop(change_setting(&mut gadget, "30"));

    Fakes::current().fail_sql_after(0, injected());
    drop(testing::update(&mut gadget, GadgetEvent::Msg(Msg::CleanUp)));

    db.query("SELECT 1", &[])
        .expect_err("the clean-up ran no statement");
    assert!(warnings().is_empty());
}

#[test]
fn a_failed_optimize_is_a_warning_and_the_vacuum_still_runs() {
    let (mut gadget, _db) = started();
    drop(change_setting(&mut gadget, "30"));
    // The clean-up reads the request before it optimizes.
    Fakes::current().fail_sql_after(1, injected());
    Fakes::current().fail_sql_after(0, injected());

    let_the_clean_up_run(&mut gadget);

    let warnings = warnings();
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(
        warnings[0].starts_with("Could not tidy the database: optimize the search index: "),
        "{warnings:?}"
    );
    assert!(
        warnings[1].starts_with("Could not tidy the database: vacuum the database: "),
        "{warnings:?}"
    );
    assert_eq!(shown(&settings_view(&gadget))[0], "Total entries");
}

// =========================================================
// Clear history
// =========================================================

#[test]
fn clear_history_answers_at_once_and_deletes_afterwards() {
    let (mut gadget, db) = started();
    let id = copied_days_ago(&db, 1, "apple");

    let before = Fakes::current().notified().len();

    let answer = clear_history(&mut gadget);

    assert!(answer.effects().is_empty(), "{:?}", answer.effects());
    assert_eq!(notified_since(before), ["statistics"]);
    assert_eq!(entries(&db), 1);
    assert_eq!(shown(&settings_view(&gadget)), CLEANING);

    let before = Fakes::current().notified().len();
    let_the_clear_run(&mut gadget);

    assert_eq!(entries(&db), 0);
    assert_eq!(blob_of(&db, &id, ClipFormat::Text), None);
    assert!(notified_since(before).contains(&"history".to_owned()));
    assert_eq!(shown(&settings_view(&gadget)), EMPTY_HISTORY);
}

#[test]
fn a_change_of_the_storage_time_during_the_wait_does_not_lose_the_clear() {
    let (mut gadget, db) = started();
    copied_days_ago(&db, 1, "apple");

    drop(clear_history(&mut gadget));
    drop(change_setting(&mut gadget, "60"));
    let_the_clean_up_run(&mut gadget);

    assert_eq!(entries(&db), 0);
}

#[test]
fn a_failed_clear_says_why_in_place_of_the_statistics() {
    let (mut gadget, db) = started();
    copied_days_ago(&db, 1, "apple");
    drop(clear_history(&mut gadget));
    Fakes::current().fail_sql_after(0, injected());

    let_the_clear_run(&mut gadget);

    assert_eq!(entries(&db), 1);
    let failed = shown(&settings_view(&gadget));
    let [why] = &failed[..] else {
        panic!("one line, got {failed:?}");
    };
    assert!(
        why.starts_with("Clearing the history failed: read the request: "),
        "{why}"
    );

    drop(clear_history(&mut gadget));
    let_the_clear_run(&mut gadget);

    assert_eq!(shown(&settings_view(&gadget)), EMPTY_HISTORY);
}

#[test]
fn a_clear_goes_on_after_a_restart() {
    let (mut gadget, db) = started();
    let id = copied_days_ago(&db, 1, "apple");
    drop(clear_history(&mut gadget));

    testing::restart(&mut gadget).expect("restarts");

    assert_eq!(entries(&db), 1, "the gadget stops without deleting");
    assert_eq!(shown(&settings_view(&gadget)), CLEANING);

    let_the_clear_run(&mut gadget);

    assert_eq!(entries(&db), 0);
    assert_eq!(blob_of(&db, &id, ClipFormat::Text), None);
    assert_eq!(requested_clear(&db), None);
    assert_eq!(shown(&settings_view(&gadget)), EMPTY_HISTORY);
}

#[test]
fn a_request_that_cannot_be_read_fails_the_start() {
    let (mut gadget, _db) = started();
    Fakes::current().fail_sql_after(0, injected());

    let error = testing::restart(&mut gadget).expect_err("the start fails");

    assert!(error.contains("read the request: "), "{error}");
}

#[test]
fn turning_the_gadget_off_without_a_clear_keeps_the_history() {
    let (mut gadget, db) = started();
    copied_days_ago(&db, 1, "apple");

    testing::restart(&mut gadget).expect("restarts");

    assert_eq!(entries(&db), 1);
}

#[test]
fn a_change_of_the_storage_time_shows_the_statistics_again_after_a_failed_clear() {
    let (mut gadget, db) = started();
    copied_days_ago(&db, 1, "apple");
    drop(clear_history(&mut gadget));
    Fakes::current().fail_sql_after(0, injected());
    let_the_clear_run(&mut gadget);
    assert_eq!(entries(&db), 1);

    drop(change_setting(&mut gadget, "60"));
    let_the_clear_run(&mut gadget);

    assert_eq!(entries(&db), 0);
    assert_eq!(shown(&settings_view(&gadget))[0], "Total entries");
}

#[test]
fn clearing_goes_part_by_part_and_says_so_until_the_end() {
    let (mut gadget, db) = started();
    more_recent_entries_than_one_part(&db);
    drop(clear_history(&mut gadget));

    // The first part alone: `elapse` would run the whole chain.
    drop(testing::update(&mut gadget, GadgetEvent::Msg(Msg::Expire)));

    assert_eq!(entries(&db), 1);
    assert_eq!(shown(&settings_view(&gadget)), CLEANING);

    let_the_clear_run(&mut gadget);

    assert_eq!(entries(&db), 0);
    assert_eq!(requested_clear(&db), None);
    assert_eq!(shown(&settings_view(&gadget)), EMPTY_HISTORY);
}

#[test]
fn a_copy_made_while_the_history_is_cleared_stays_and_is_found() {
    let (mut gadget, db) = started();
    more_recent_entries_than_one_part(&db);
    drop(clear_history(&mut gadget));
    drop(testing::update(&mut gadget, GadgetEvent::Msg(Msg::Expire)));

    drop(testing::copy(&mut gadget, copied("fresh")));
    let_the_clear_run(&mut gadget);

    assert_eq!(titles(&db), ["fresh"]);
    assert_eq!(found(&db, "fresh"), ["fresh"]);
    assert_eq!(requested_clear(&db), None);
    assert_in_step(&db);
}

#[test]
fn a_clean_up_that_falls_due_before_the_first_part_does_not_end_the_clear() {
    let (mut gadget, db) = started();
    copied_days_ago(&db, 1, "apple");
    // Starts a clean-up, which still waits when the history is cleared.
    drop(change_setting(&mut gadget, "30"));
    drop(clear_history(&mut gadget));

    drop(testing::update(&mut gadget, GadgetEvent::Msg(Msg::CleanUp)));

    assert_eq!(entries(&db), 1);
    assert!(requested_clear(&db).is_some());

    let_the_clear_run(&mut gadget);

    assert_eq!(entries(&db), 0);
    assert_eq!(requested_clear(&db), None);
}

#[test]
fn a_clear_whose_end_failed_is_finished_by_the_timer() {
    let (mut gadget, db) = started();
    copied_days_ago(&db, 1, "apple");
    drop(clear_history(&mut gadget));
    let_the_parts_run(&mut gadget);
    // The end reads the request, then rebuilds.
    Fakes::current().fail_sql_after(1, injected());

    let_the_clear_run(&mut gadget);

    assert_eq!(
        shown(&settings_view(&gadget)),
        ["Clearing the history failed: rebuild the search index: injected"]
    );
    assert!(requested_clear(&db).is_some());

    drop(testing::tick(&mut gadget, "retention"));
    let_the_clear_run(&mut gadget);

    assert_eq!(requested_clear(&db), None);
    assert_eq!(shown(&settings_view(&gadget)), EMPTY_HISTORY);
}

#[test]
fn a_retry_of_a_failed_clear_tells_the_statistics_at_once() {
    let (mut gadget, db) = started();
    copied_days_ago(&db, 1, "apple");
    drop(clear_history(&mut gadget));
    let_the_parts_run(&mut gadget);
    // The end reads the request, then rebuilds.
    Fakes::current().fail_sql_after(1, injected());
    let_the_clear_run(&mut gadget);
    let before = Fakes::current().notified().len();

    // Nothing is left to delete, so only the failure to take back is news.
    drop(testing::tick(&mut gadget, "retention"));

    assert_eq!(notified_since(before), ["statistics"]);
    assert_eq!(shown(&settings_view(&gadget)), CLEANING);
}

#[test]
fn a_clear_whose_vacuum_failed_is_not_done() {
    let (mut gadget, db) = started();
    copied_days_ago(&db, 1, "apple");
    drop(clear_history(&mut gadget));
    let_the_parts_run(&mut gadget);
    // The end reads the request and rebuilds both indexes, then vacuums.
    Fakes::current().fail_sql_after(3, injected());

    let_the_clear_run(&mut gadget);

    assert_eq!(
        shown(&settings_view(&gadget)),
        ["Clearing the history failed: vacuum the database: injected"]
    );
    assert!(requested_clear(&db).is_some());
}

#[test]
fn an_end_of_a_clear_that_cannot_read_the_request_says_so() {
    let (mut gadget, db) = started();
    copied_days_ago(&db, 1, "apple");
    drop(clear_history(&mut gadget));
    let_the_parts_run(&mut gadget);
    Fakes::current().fail_sql_after(0, injected());

    let_the_clear_run(&mut gadget);

    assert_eq!(
        shown(&settings_view(&gadget)),
        ["Clearing the history failed: read the request: injected"]
    );
}

#[test]
fn a_waiting_clean_up_does_not_end_a_clear_whose_part_failed() {
    let (mut gadget, db) = started();
    copied_days_ago(&db, 1, "apple");
    // Starts a clean-up, which still waits when the part fails.
    drop(change_setting(&mut gadget, "30"));
    drop(clear_history(&mut gadget));
    // The part reads the request, then deletes.
    Fakes::current().fail_sql_after(1, injected());

    let_the_clear_run(&mut gadget);

    assert_eq!(entries(&db), 1);
    assert!(requested_clear(&db).is_some());
}

#[test]
fn a_failed_deletion_of_expired_entries_is_a_warning() {
    let (mut gadget, db) = started();
    copied_days_ago(&db, 40, "apple");
    // The part reads the request, then deletes.
    Fakes::current().fail_sql_after(1, injected());

    drop(testing::tick(&mut gadget, "retention"));

    assert_eq!(
        warnings(),
        ["Could not delete old entries of the history: delete the oldest entries: injected"]
    );
    assert_eq!(shown(&settings_view(&gadget))[0], "Total entries");
}

#[test]
fn a_part_of_a_clear_that_fails_is_shown() {
    let (mut gadget, db) = started();
    copied_days_ago(&db, 1, "apple");
    drop(clear_history(&mut gadget));
    // The part reads the request, then deletes.
    Fakes::current().fail_sql_after(1, injected());

    let_the_clear_run(&mut gadget);

    assert_eq!(entries(&db), 1);
    assert_eq!(
        shown(&settings_view(&gadget)),
        ["Clearing the history failed: delete the oldest entries: injected"]
    );
    assert!(warnings().is_empty());
}

#[test]
fn a_request_that_cannot_be_stored_is_shown() {
    let (mut gadget, db) = started();
    copied_days_ago(&db, 1, "apple");
    Fakes::current().fail_sql_after(0, injected());

    drop(clear_history(&mut gadget));
    let_the_clear_run(&mut gadget);

    assert_eq!(entries(&db), 1);
    assert_eq!(
        shown(&settings_view(&gadget)),
        ["Clearing the history failed: store the request: injected"]
    );
}

#[test]
fn an_unknown_settings_action_changes_nothing() {
    let (mut gadget, db) = started();
    copied_days_ago(&db, 1, "apple");

    let answer = testing::update(
        &mut gadget,
        GadgetEvent::SettingsAction("clear_history".to_owned()),
    );
    let_the_clean_up_run(&mut gadget);

    assert!(answer.effects().is_empty());
    assert_eq!(entries(&db), 1);
}

#[test]
fn the_statistics_of_a_stats_item_are_an_error() {
    let (gadget, _db) = started();

    testing::stats(&gadget, "stats").expect_err("the page has no stats item");
}

// =========================================================
// Recording
// =========================================================

fn copied(text: &str) -> ClipboardCopy {
    ClipboardCopy {
        text: Some(text.to_owned()),
        ..ClipboardCopy::default()
    }
}

/// `bytes` bytes the fake takes for a picture: the PNG signature, then
/// `byte`. They hold no header, so the entry has no size.
fn png(byte: u8, bytes: usize) -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.resize(bytes, byte);
    png
}

fn picture(byte: u8, bytes: usize) -> ClipboardCopy {
    ClipboardCopy {
        image: Some((ImageFormat::Png, png(byte, bytes))),
        ..ClipboardCopy::default()
    }
}

/// The titles of the history, oldest first.
fn titles(db: &SqlHandle) -> Vec<String> {
    column(db, "SELECT title FROM clipboard_entries ORDER BY seq")
}

#[test]
fn a_stored_copy_and_a_repeated_one_each_tell_the_views() {
    let (mut gadget, db) = started();

    let before = Fakes::current().notified().len();
    drop(testing::copy(&mut gadget, copied("apple")));
    assert_eq!(notified_since(before), ["history", "statistics"]);

    let before = Fakes::current().notified().len();
    drop(testing::copy(&mut gadget, copied("apple")));
    assert_eq!(notified_since(before), ["history", "statistics"]);
    assert_eq!(titles(&db), ["apple"]);
}

#[test]
fn copies_that_wait_together_are_entries_in_their_order() {
    let (mut gadget, db) = started();
    let before = Fakes::current().notified().len();

    drop(testing::copies(
        &mut gadget,
        vec![copied("first"), copied("second"), copied("third")],
    ));

    assert_eq!(titles(&db), ["first", "second", "third"]);
    // The views answer after the call, so one notice of each is enough for
    // all three. The events after the first find no copy.
    assert_eq!(notified_since(before), ["history", "statistics"]);
    assert!(warnings().is_empty());
}

#[test]
fn a_copy_is_stored_in_every_format_with_the_app_that_made_it() {
    let (mut gadget, db) = started();
    let copied_after = time::now_unix_seconds();

    drop(testing::copy(
        &mut gadget,
        ClipboardCopy {
            text: Some("plain".to_owned()),
            html: Some("<b>bold</b>".to_owned()),
            rtf: Some(r"{\rtf1 rich}".to_owned()),
            files: vec!["/home/user/notes.txt".to_owned()],
            image: Some((ImageFormat::Png, png(0, 16))),
            source_app: Some("com.apple.Notes".to_owned()),
            ..ClipboardCopy::default()
        },
    ));

    let copied_at = number(&db, "SELECT copied_at FROM clipboard_entries");
    assert!(
        (copied_after..=time::now_unix_seconds()).contains(&copied_at),
        "{copied_at}"
    );
    let id = column(&db, "SELECT id FROM clipboard_entries").remove(0);
    for (format, bytes) in [
        (ClipFormat::Text, "plain".as_bytes()),
        (ClipFormat::Html, b"<b>bold</b>"),
        (ClipFormat::Rtf, br"{\rtf1 rich}"),
        (ClipFormat::Files, b"/home/user/notes.txt"),
        (ClipFormat::Image(ImageFormat::Png), &png(0, 16)),
    ] {
        assert_eq!(
            blob_of(&db, &id, format.clone()).as_deref(),
            Some(bytes),
            "{format:?}"
        );
    }
    assert_eq!(
        column(&db, "SELECT source_app FROM clipboard_entries"),
        ["com.apple.Notes"]
    );
}

#[test]
fn transient_and_auto_generated_copies_are_stored() {
    let (mut gadget, db) = started();

    drop(testing::copies(
        &mut gadget,
        vec![
            ClipboardCopy {
                transient: true,
                ..copied("short-lived")
            },
            ClipboardCopy {
                auto_generated: true,
                ..copied("made by an app")
            },
        ],
    ));

    assert_eq!(titles(&db), ["short-lived", "made by an app"]);
}

#[test]
fn a_copy_that_cannot_be_stored_is_logged_and_the_next_one_is_recorded() {
    let (mut gadget, db) = started();
    Fakes::current().fail_sql_after(0, injected());

    drop(testing::copies(
        &mut gadget,
        vec![copied("lost"), copied("next")],
    ));

    assert_eq!(titles(&db), ["next"]);
    let logged = warnings();
    assert_eq!(logged.len(), 1, "{logged:?}");
    assert!(
        logged[0].starts_with("Could not store a clipboard copy: ")
            && logged[0].contains("injected"),
        "{logged:?}"
    );
}

#[test]
fn a_capture_that_cannot_be_stored_names_the_store_and_keeps_the_database_error() {
    let (mut gadget, db) = started();
    db.execute("DROP TABLE clipboard_entries", &[])
        .expect("drop the table");
    let before = Fakes::current().notified().len();

    drop(testing::copy(&mut gadget, copied("apple")));

    let logged = warnings();
    assert_eq!(logged.len(), 1, "{logged:?}");
    assert!(
        logged[0].starts_with("Could not store a clipboard copy: ")
            && logged[0].contains("no such table"),
        "{logged:?}"
    );
    assert!(notified_since(before).is_empty(), "nothing was stored");
}

/// A database this small holds a few pictures of [`PICTURE`] bytes.
const SMALL: &str = "1536 KiB";

const PICTURE: usize = 100 * 1024;

fn started_small() -> (TestGadget<ClipboardGadget>, SqlHandle) {
    let dir = small_gadget(SMALL);
    let gadget = testing::start_from::<ClipboardGadget>(dir.path()).expect("the gadget starts");
    (gadget, sql_storage::connection())
}

#[test]
fn a_copy_larger_than_the_database_is_left_out_between_two_others() {
    let (mut gadget, db) = started_small();

    drop(testing::copies(
        &mut gadget,
        vec![copied("first"), picture(1, 7 * PICTURE), copied("third")],
    ));

    assert_eq!(titles(&db), ["first", "third"]);
    assert_eq!(warnings().len(), 1);
}

#[test]
fn a_full_database_makes_room_for_a_copy_that_waits_between_others() {
    let (mut gadget, db) = started_small();
    for byte in 0..8 {
        drop(testing::copy(&mut gadget, picture(byte, PICTURE)));
    }
    let held = entries(&db);
    assert!(held < 8, "the database is full: {held} entries");

    drop(testing::copies(
        &mut gadget,
        vec![copied("first"), picture(100, PICTURE), copied("third")],
    ));

    let titles = titles(&db);
    assert_eq!(
        titles[titles.len() - 3..],
        ["first", "Image (PNG)", "third"]
    );
    assert!(warnings().is_empty());
}

// =========================================================
// Previews
// =========================================================

/// A copy of the picture `bytes`, 3 by 2 pixels, which Torchsnap can read.
fn readable_picture(bytes: &[u8]) -> ClipboardCopy {
    Fakes::current().set_image_info(bytes, picture_info(3, 2));
    ClipboardCopy {
        image: Some((ImageFormat::Jpeg, bytes.to_vec())),
        ..ClipboardCopy::default()
    }
}

/// What the gadget waits for, as the fake names it.
fn waiting() -> Vec<String> {
    testing::pending()
        .into_iter()
        .map(|request| request.target)
        .collect()
}

fn answer_with_a_preview(gadget: &mut TestGadget<ClipboardGadget>) {
    let preview = TransformedImage::new(
        Blob::from_bytes(b"small"),
        ImageSize {
            width: 3,
            height: 2,
        },
    );
    drop(testing::answer_transform(gadget, 0, Ok(preview)));
}

#[test]
fn a_copied_picture_is_stored_first_and_gets_its_preview_from_the_answer() {
    let (mut gadget, db) = started();

    drop(testing::copy(&mut gadget, readable_picture(b"photo")));

    let id = column(&db, "SELECT id FROM clipboard_entries").remove(0);
    assert_eq!(blob_keys(&db), [format!("{id}/image")]);
    assert_eq!(waiting(), ["webp-lossy"]);

    let before = Fakes::current().notified().len();
    answer_with_a_preview(&mut gadget);

    assert_eq!(notified_since(before), ["history", "statistics"]);
    assert_eq!(
        blob_keys(&db),
        [format!("{id}/image"), format!("{id}/preview")]
    );
    assert!(warnings().is_empty());
}

#[test]
fn each_picture_of_waiting_copies_gets_a_preview() {
    let (mut gadget, db) = started();

    drop(testing::copies(
        &mut gadget,
        vec![readable_picture(b"one"), readable_picture(b"two")],
    ));
    answer_with_a_preview(&mut gadget);
    answer_with_a_preview(&mut gadget);

    assert_eq!(blob_keys(&db).len(), 4);
}

#[test]
fn a_preview_that_cannot_be_made_is_logged_and_made_at_the_next_copy() {
    let (mut gadget, db) = started();
    drop(testing::copy(&mut gadget, readable_picture(b"photo")));

    let failure = ImageError::Other("broken".to_owned());
    drop(testing::answer_transform(&mut gadget, 0, Err(failure)));

    assert_eq!(entries(&db), 1);
    assert_eq!(blob_keys(&db).len(), 1);
    let logged = warnings();
    assert_eq!(logged.len(), 1, "{logged:?}");
    assert!(
        logged[0].contains("make the preview of a copied picture: ")
            && logged[0].contains("broken"),
        "{logged:?}"
    );

    drop(testing::copy(&mut gadget, readable_picture(b"photo")));
    answer_with_a_preview(&mut gadget);
    assert_eq!(blob_keys(&db).len(), 2);
}

#[test]
fn a_picture_copied_again_while_its_preview_is_made_gets_one() {
    let (mut gadget, db) = started();
    drop(testing::copy(&mut gadget, readable_picture(b"photo")));

    drop(testing::copy(&mut gadget, readable_picture(b"photo")));
    while !waiting().is_empty() {
        answer_with_a_preview(&mut gadget);
    }

    assert_eq!(blob_keys(&db).len(), 2);
    let logged = warnings();
    assert!(logged.is_empty(), "{logged:?}");
}

#[test]
fn a_picture_removed_before_its_preview_arrives_leaves_no_blob() {
    let (mut gadget, db) = started();
    drop(testing::copy(&mut gadget, readable_picture(b"photo")));
    let id = column(&db, "SELECT id FROM clipboard_entries").remove(0);
    history::remove(&db, &id).expect("removed");

    let before = Fakes::current().notified().len();
    answer_with_a_preview(&mut gadget);

    assert_eq!(blob_keys(&db), Vec::<String>::new());
    assert!(notified_since(before).is_empty());
    assert!(warnings().is_empty());
}

/// The detail draws a tall picture across its full width too, so the bounds
/// must not make its preview narrow.
#[test]
fn a_preview_is_asked_for_with_room_for_a_tall_picture() {
    let (mut gadget, _db) = started();

    drop(testing::copy(&mut gadget, readable_picture(b"photo")));

    let started = Fakes::current().started_requests();
    let [(_, StartedRequest::Transform { output, fit_within })] = &started[..] else {
        panic!("one transformation, got {started:?}");
    };
    assert_eq!(*output, OutputFormat::WebpLossy(85));
    let bounds = ImageSize {
        width: 1200,
        height: 4096,
    };
    assert_eq!(*fit_within, Some(bounds));
}
