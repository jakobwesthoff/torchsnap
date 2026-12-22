// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::Path;

use torchsnap_gadget_sdk::sql_storage::{self, SqlHandle};
use torchsnap_gadget_sdk::testing;

use super::*;
use crate::import::META_FAILURE;

fn database() -> SqlHandle {
    testing::fakes()
        .load_manifest(Path::new(env!("CARGO_MANIFEST_DIR")))
        .expect("the manifest loads");
    sql_storage::connection()
}

fn set(db: &SqlHandle, key: &str, value: &str) {
    db.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES (?, ?)",
        &[
            SqlValue::Text(key.to_owned()),
            SqlValue::Text(value.to_owned()),
        ],
    )
    .expect("meta writes");
}

fn installed_facts(db: &SqlHandle) {
    for (key, value) in [
        (META_ACTIVE_GEN, "3"),
        (META_VERSION, "devel 2026-12-03"),
        (
            META_LICENSE,
            "GPL Version 2 or later; GNU General Public License",
        ),
        (META_ENTRIES, "414846"),
        (META_HEADWORDS, "205088"),
        (META_FILE_NAME, "de-en.txt.gz"),
        (META_FILE_SIZE, "9147781"),
        (META_IMPORTED_AT, "1765100000"),
    ] {
        set(db, key, value);
    }
}

// =========================================================
// Reading the status
// =========================================================

#[test]
fn an_empty_database_is_not_installed() {
    let db = database();
    assert_eq!(read_status(&db).expect("reads"), Status::default());
}

#[test]
fn the_facts_of_an_import_make_it_installed() {
    let db = database();
    installed_facts(&db);
    let installed = read_status(&db)
        .expect("reads")
        .installed
        .expect("installed");
    assert_eq!(installed.version, "devel 2026-12-03");
    assert_eq!(installed.entries, 414_846);
    assert_eq!(installed.headwords, 205_088);
    assert_eq!(installed.file_name, "de-en.txt.gz");
    assert_eq!(installed.file_size, 9_147_781);
    assert_eq!(installed.imported_at, 1_765_100_000);
}

#[test]
fn facts_without_an_active_generation_are_not_installed() {
    let db = database();
    set(&db, META_VERSION, "devel 2026-12-03");
    assert_eq!(read_status(&db).expect("reads").installed, None);
}

#[test]
fn the_source_line_names_the_date_and_the_short_licence() {
    let db = database();
    installed_facts(&db);
    let installed = read_status(&db)
        .expect("reads")
        .installed
        .expect("installed");
    assert_eq!(installed.version_label(), "2026-12-03");
    assert_eq!(installed.license_label(), "GPL 2 or later");
}

#[test]
fn a_version_without_the_devel_prefix_is_shown_whole() {
    let installed = Installed {
        version: "2027-01-02".to_owned(),
        license: "GPL".to_owned(),
        entries: 0,
        headwords: 0,
        file_name: String::new(),
        file_size: 0,
        imported_at: 0,
    };
    assert_eq!(installed.version_label(), "2027-01-02");
    assert_eq!(installed.license_label(), "GPL");
}

#[test]
fn the_failure_of_the_last_import_is_part_of_the_status() {
    let db = database();
    set(&db, META_FAILURE, "The word list is incomplete");
    let status = read_status(&db).expect("reads");
    assert_eq!(
        status.failure.as_deref(),
        Some("The word list is incomplete")
    );
    assert_eq!(status.installed, None);
}

// =========================================================
// Activity
// =========================================================

#[test]
fn a_download_is_an_activity_of_its_own() {
    let db = database();
    assert_eq!(read_status(&db).expect("reads").activity, Activity::Idle);
    set_downloading(&db, true).expect("writes");
    assert_eq!(
        read_status(&db).expect("reads").activity,
        Activity::Downloading
    );
    set_downloading(&db, false).expect("writes");
    assert_eq!(read_status(&db).expect("reads").activity, Activity::Idle);
}

#[test]
fn the_line_counts_the_headwords_with_thousands_separators() {
    assert_eq!(
        headwords_line(120_000, Some(205_088)),
        "120,000 of 205,088 headwords"
    );
    assert_eq!(headwords_line(5, Some(5)), "5 of 5 headwords");
    assert_eq!(headwords_line(300, Some(200)), "200 of 200 headwords");
    assert_eq!(headwords_line(120_000, None), "120,000 headwords read");
}

#[test]
fn thousands_separators_group_by_three_from_the_right() {
    assert_eq!(thousands(0), "0");
    assert_eq!(thousands(999), "999");
    assert_eq!(thousands(1000), "1,000");
    assert_eq!(thousands(414_846), "414,846");
    assert_eq!(thousands(1_234_567), "1,234,567");
}

// =========================================================
// Source, store size
// =========================================================

#[test]
fn the_source_of_the_last_import_is_remembered() {
    let db = database();
    assert_eq!(read_status(&db).expect("reads").source, None);
    write_source(&db, ImportSource::Download).expect("writes");
    assert_eq!(
        read_status(&db).expect("reads").source,
        Some(ImportSource::Download)
    );
    write_source(&db, ImportSource::File).expect("writes");
    assert_eq!(
        read_status(&db).expect("reads").source,
        Some(ImportSource::File)
    );
}

#[test]
fn the_store_size_is_the_pages_the_database_holds() {
    let db = database();
    let empty = store_bytes(&db).expect("reads");
    assert!(empty > 0);
    for n in 0..400 {
        set(&db, &format!("key{n}"), &"x".repeat(200));
    }
    assert!(store_bytes(&db).expect("reads") > empty);
}

#[test]
fn sizes_are_written_for_people() {
    assert_eq!(size_label(0), "0 KB");
    assert_eq!(size_label(340_400), "340 KB");
    assert_eq!(size_label(1_000_000), "1 MB");
    assert_eq!(size_label(61_400_000), "61 MB");
    assert_eq!(size_label(113_900_000), "114 MB");
    assert_eq!(size_label(9_100_000_000), "9.1 GB");
}

#[test]
fn a_failed_status_write_is_logged_as_a_warning_with_its_cause() {
    let fakes = testing::fakes();
    fakes.take_logs();

    log_failure(
        "clear the download flag",
        Err(SqlError::Other("disk on fire".to_owned())),
    );

    let records = fakes.take_logs();
    assert_eq!(records.len(), 1);
    assert!(matches!(
        records[0].level,
        torchsnap_gadget_sdk::logging::Level::Warn
    ));
    assert!(records[0].message.contains("clear the download flag"));
    assert!(records[0].message.contains("disk on fire"));
}

#[test]
fn a_status_write_that_worked_logs_nothing() {
    let fakes = testing::fakes();
    fakes.take_logs();
    log_failure("clear the download flag", Ok(()));
    assert!(fakes.take_logs().is_empty());
}
