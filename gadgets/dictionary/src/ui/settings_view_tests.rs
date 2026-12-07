// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The entries here are written for the tests in Ding's format.

use torchsnap_gadget_sdk::testing::{self, TestSession};
use torchsnap_gadget_sdk::{OpenRequest, Surface};

use super::*;
use crate::import::status::{ImportSource, record_failure, set_downloading, write_source};
use crate::test_support::*;

fn open(gadget: &testing::TestGadget<Dictionary>) -> TestSession<StatusView> {
    testing::open::<StatusView>(gadget, OpenRequest::new("").with_surface(Surface::Settings))
        .expect("the view opens")
}

fn texts_of(session: &TestSession<StatusView>) -> String {
    session.texts().join("\n")
}

#[test]
fn without_data_the_status_says_so() {
    let gadget = started();
    let session = open(&gadget);
    assert!(texts_of(&session).contains("No dictionary installed"));
    assert!(session.stop_keys().is_empty());
}

#[test]
fn installed_data_shows_its_version_and_facts() {
    let gadget = started();
    import_lines(&[LAUFEN, SCHLOSS_LOCK]);
    let session = open(&gadget);
    let texts = texts_of(&session);
    assert!(texts.contains("Ding 2026-12-03"), "{texts}");
    for label in ["Entries", "Headwords", "Imported", "Store size"] {
        assert!(texts.contains(label), "{label} in {texts}");
    }
    // Two lines with 7 and 2 parts.
    assert!(texts.contains("9"), "{texts}");
    assert!(texts.contains("KB") || texts.contains("MB"), "{texts}");
}

#[test]
fn the_entries_are_written_with_thousands_separators() {
    let gadget = started();
    import_lines(&[LAUFEN]);
    let db = sql_storage::connection();
    db.execute(
        "UPDATE meta SET value = '414846' WHERE key = 'entries'",
        &[],
    )
    .expect("updates");
    let session = open(&gadget);
    assert!(texts_of(&session).contains("414,846"));
}

#[test]
fn a_running_import_shows_the_progress_and_the_count() {
    let mut gadget = started();
    testing::Fakes::current().clock_step(std::time::Duration::from_millis(150));
    pick(&mut gadget, "de-en.txt", numbered_list(1200).as_bytes());
    run_import(&mut gadget, 3);
    let session = open(&gadget);
    let texts = texts_of(&session);
    assert!(texts.contains("Importing the dictionary…"), "{texts}");
    assert!(texts.contains("of 1,200 headwords"), "{texts}");
}

#[test]
fn a_download_shows_the_progress_without_a_count() {
    let gadget = started();
    set_downloading(&sql_storage::connection(), true).expect("writes");
    let session = open(&gadget);
    let texts = texts_of(&session);
    assert!(texts.contains("Downloading the word list…"), "{texts}");
    assert!(!texts.contains("entries"), "{texts}");
}

#[test]
fn a_running_import_hides_the_installed_facts_and_the_old_failure() {
    let mut gadget = started();
    import_lines(&[LAUFEN]);
    record_failure(&sql_storage::connection(), "an old failure").expect("records");
    testing::Fakes::current().clock_step(std::time::Duration::from_millis(150));
    pick(&mut gadget, "de-en.txt", numbered_list(1200).as_bytes());
    run_import(&mut gadget, 2);
    let session = open(&gadget);
    let texts = texts_of(&session);
    assert!(!texts.contains("Headwords"), "{texts}");
    assert!(!texts.contains("an old failure"), "{texts}");
}

#[test]
fn a_failure_shows_its_reason_and_a_retry_button() {
    let gadget = started();
    record_failure(&sql_storage::connection(), "The word list is incomplete").expect("records");
    let session = open(&gadget);
    let texts = texts_of(&session);
    assert!(
        texts.contains("The last import failed: The word list is incomplete"),
        "{texts}"
    );
    assert_eq!(session.stop_keys(), ["retry"]);
}

#[test]
fn a_failure_over_installed_data_shows_both() {
    let gadget = started();
    import_lines(&[LAUFEN]);
    record_failure(&sql_storage::connection(), "the file changed").expect("records");
    let session = open(&gadget);
    let texts = texts_of(&session);
    assert!(texts.contains("Ding 2026-12-03"), "{texts}");
    assert!(texts.contains("the file changed"), "{texts}");
}

#[test]
fn retry_starts_the_import_again_from_its_source() {
    let gadget = started();
    write_source(&sql_storage::connection(), ImportSource::Download).expect("writes");
    record_failure(&sql_storage::connection(), "The download failed").expect("records");
    let mut session = open(&gadget);
    drop(session.run_slot("retry", torchsnap_gadget_sdk::Slot::Primary));
    assert_eq!(
        testing::Fakes::current().http_urls(),
        [crate::import::tasks::DOWNLOAD_URL]
    );
}

#[test]
fn the_status_follows_the_import() {
    let gadget = started();
    let mut session = open(&gadget);
    assert!(texts_of(&session).contains("No dictionary installed"));
    import_lines(&[LAUFEN]);
    drop(session.notify(&StatusMsg::StatusChanged));
    assert!(texts_of(&session).contains("Ding 2026-12-03"));
}

#[test]
fn the_view_has_no_prefix() {
    assert_eq!(StatusView::PREFIX, None);
}
