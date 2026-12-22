// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The entries here are written for the tests in Ding's format.

use torchsnap_gadget_sdk::testing::{self, TestSession};
use torchsnap_gadget_sdk::{Effect, OpenRequest, Slot};

use super::*;
use crate::import::status::set_downloading;
use crate::test_support::*;

fn open(gadget: &testing::TestGadget<Dictionary>, query: &str) -> TestSession<DictView> {
    testing::open::<DictView>(gadget, OpenRequest::new(query)).expect("the view opens")
}

fn installed_view(query: &str) -> (testing::TestGadget<Dictionary>, TestSession<DictView>) {
    let gadget = started();
    import_lines(&[
        LAUFEN,
        SCHLOSS_LOCK,
        SCHLOSS_CASTLE,
        LAUFEND,
        "Hotel {n} :: hotel",
    ]);
    let session = open(&gadget, query);
    (gadget, session)
}

fn texts_of(session: &TestSession<DictView>) -> String {
    session.texts().join("\n")
}

// =========================================================
// States without results
// =========================================================

#[test]
fn without_data_the_view_asks_for_the_word_list_in_settings() {
    let gadget = started();
    let session = open(&gadget, "laufen");
    let texts = texts_of(&session);
    assert!(texts.contains("No dictionary installed"), "{texts}");
    assert!(
        texts.contains("Install the Ding word list in Settings."),
        "{texts}"
    );
    assert_eq!(session.stop_keys(), ["open-settings"]);
}

#[test]
fn enter_on_the_empty_state_opens_the_settings() {
    let gadget = started();
    let mut session = open(&gadget, "");
    let cmd = session.run_slot("open-settings", Slot::Primary);
    assert_eq!(cmd.effects(), [Effect::OpenSettings]);
}

#[test]
fn a_running_import_shows_its_progress_and_no_results() {
    let (mut gadget, mut session) = installed_view("laufen");
    testing::Fakes::current().clock_step(std::time::Duration::from_millis(150));
    pick(&mut gadget, "de-en.txt", numbered_list(1200).as_bytes());
    run_import(&mut gadget, 3);
    drop(session.notify(&ViewMsg::StatusChanged));
    let texts = texts_of(&session);
    assert!(texts.contains("Importing the dictionary"), "{texts}");
    assert!(texts.contains("of 1,200 headwords"), "{texts}");
    assert!(session.item_keys().is_empty());
}

#[test]
fn a_download_shows_the_title_without_a_count() {
    let gadget = started();
    set_downloading(&sql_storage::connection(), true).expect("writes");
    let session = open(&gadget, "");
    let texts = texts_of(&session);
    assert!(texts.contains("Downloading the word list"), "{texts}");
    assert!(!texts.contains("entries"), "{texts}");
}

#[test]
fn a_failed_import_shows_the_reason_and_asks_for_the_settings() {
    let gadget = started();
    crate::import::status::record_failure(
        &sql_storage::connection(),
        "The word list is incomplete: cut off",
    )
    .expect("failure records");
    let session = open(&gadget, "");
    let texts = texts_of(&session);
    assert!(texts.contains("The import failed"), "{texts}");
    assert!(
        texts.contains("The word list is incomplete: cut off"),
        "{texts}"
    );
    assert_eq!(session.stop_keys(), ["open-settings"]);
}

#[test]
fn an_empty_query_shows_the_hint_and_the_data_status() {
    let (_gadget, session) = installed_view("");
    let texts = texts_of(&session);
    assert!(texts.contains("Type a German or English word"), "{texts}");
    assert!(texts.contains("Ding · 2026-12-03 · "), "{texts}");
    assert!(texts.contains(" entries"), "{texts}");
}

#[test]
fn the_hint_names_the_last_failure_while_old_data_is_live() {
    let (_gadget, mut session) = installed_view("");
    crate::import::status::record_failure(&sql_storage::connection(), "the file changed")
        .expect("records");
    drop(session.notify(&ViewMsg::StatusChanged));
    let texts = texts_of(&session);
    assert!(
        texts.contains("The last import failed: the file changed"),
        "{texts}"
    );
}

#[test]
fn a_query_without_a_hit_says_both_languages_were_searched() {
    let (_gadget, session) = installed_view("qxzvt");
    let texts = texts_of(&session);
    assert!(texts.contains("No entry for \"qxzvt\""), "{texts}");
    assert!(
        texts.contains("German and English were searched."),
        "{texts}"
    );
    assert!(texts.contains("Ding · 2026-12-03 ·"), "{texts}");
}

#[test]
fn a_query_with_nothing_to_look_up_finds_no_entry() {
    let (_gadget, session) = installed_view("etw.");
    assert!(texts_of(&session).contains("No entry for \"etw.\""));
}

// =========================================================
// The hits take the launcher's whole view area
// =========================================================

/// Whether the root of the session's tree asks for the whole height of the
/// launcher's view area (ADR 49). The hits do, so the card keeps its
/// height while they change. Every other screen is as tall as its content.
fn asks_for_the_whole_area(session: &TestSession<DictView>) -> bool {
    matches!(session.tree(), ui::Primitive::Div(root)
        if root.sizing.min.height == Size::Fraction(1.0))
}

#[test]
fn one_hit_takes_the_whole_area() {
    let (_gadget, session) = installed_view("hotel");
    assert_eq!(session.item_keys().len(), 1);
    assert!(asks_for_the_whole_area(&session));
}

#[test]
fn many_hits_take_the_whole_area() {
    let gadget = started();
    let lines = many_hits(1010);
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    import_lines(&refs);
    let session = open(&gadget, "haus");
    assert!(session.item_keys().len() > 1);
    assert!(asks_for_the_whole_area(&session));
}

#[test]
fn the_hint_for_an_empty_query_fits_its_content() {
    let (_gadget, session) = installed_view("");
    assert!(texts_of(&session).contains("Type a German or English word"));
    assert!(!asks_for_the_whole_area(&session));
}

#[test]
fn a_query_without_a_hit_fits_its_content() {
    let (_gadget, session) = installed_view("qxzvt");
    assert!(texts_of(&session).contains("No entry for \"qxzvt\""));
    assert!(!asks_for_the_whole_area(&session));
}

#[test]
fn typing_from_hits_to_no_hit_gives_the_area_back() {
    let (_gadget, mut session) = installed_view("laufen");
    assert!(asks_for_the_whole_area(&session));
    drop(session.query("qxzvt"));
    assert!(!asks_for_the_whole_area(&session));
}

#[test]
fn the_missing_word_list_fits_its_content() {
    let gadget = started();
    let session = open(&gadget, "");
    assert!(texts_of(&session).contains("No dictionary installed"));
    assert!(!asks_for_the_whole_area(&session));
}

#[test]
fn a_download_fits_its_content() {
    let gadget = started();
    set_downloading(&sql_storage::connection(), true).expect("writes");
    let session = open(&gadget, "");
    assert!(texts_of(&session).contains("Downloading the word list"));
    assert!(!asks_for_the_whole_area(&session));
}

#[test]
fn a_running_import_fits_its_content() {
    let (mut gadget, mut session) = installed_view("laufen");
    testing::Fakes::current().clock_step(std::time::Duration::from_millis(150));
    pick(&mut gadget, "de-en.txt", numbered_list(1200).as_bytes());
    run_import(&mut gadget, 3);
    drop(session.notify(&ViewMsg::StatusChanged));
    assert!(texts_of(&session).contains("Importing the dictionary"));
    assert!(!asks_for_the_whole_area(&session));
}

#[test]
fn a_failed_import_fits_its_content() {
    let gadget = started();
    crate::import::status::record_failure(&sql_storage::connection(), "cut off")
        .expect("failure records");
    let session = open(&gadget, "");
    assert!(texts_of(&session).contains("The import failed"));
    assert!(!asks_for_the_whole_area(&session));
}

// =========================================================
// Results
// =========================================================

#[test]
fn a_german_query_lists_the_hits_with_their_translations() {
    let (_gadget, session) = installed_view("laufen");
    let keys = session.item_keys();
    assert!(!keys.is_empty());
    let first = &session.item_titles()[0];
    assert_eq!(first, "laufen");
}

#[test]
fn an_english_query_finds_the_german_entry() {
    let (_gadget, session) = installed_view("to run");
    assert_eq!(session.item_titles()[0], "to run");
    assert!(texts_of(&session).contains("laufen"));
}

#[test]
fn the_query_is_trimmed_and_collapsed() {
    let (_gadget, mut session) = installed_view("  laufen  ");
    let titles = session.item_titles();
    drop(session.query("laufen"));
    assert_eq!(session.item_titles(), titles);
}

#[test]
fn typing_searches_again() {
    let (_gadget, mut session) = installed_view("laufen");
    drop(session.query("schloss"));
    let titles = session.item_titles();
    assert!(titles[0].starts_with("Schloss"), "{titles:?}");
    drop(session.query("qxzvt"));
    assert!(session.item_keys().is_empty());
}

#[test]
fn the_rows_carry_the_translation_the_badge_and_the_side() {
    let (_gadget, session) = installed_view("laufen");
    let tree = serde_json::to_string(session.tree()).expect("the tree serialises");
    assert!(tree.contains("to run"), "{tree}");
    assert!(tree.contains("intr. verb"), "{tree}");
    assert!(tree.contains("DE"), "{tree}");
}

#[test]
fn the_first_hit_has_its_detail_on_screen_at_once() {
    let (_gadget, session) = installed_view("laufen");
    let texts = texts_of(&session);
    assert!(texts.contains("to run"), "{texts}");
    assert!(texts.contains("{ran; run}"), "{texts}");
    assert!(texts.contains("intransitive verb"), "{texts}");
    assert!(texts.contains("Forms"), "{texts}");
    assert!(texts.contains("Phrases"), "{texts}");
    assert!(texts.contains("Examples"), "{texts}");
    assert!(texts.contains("German"), "{texts}");
    assert!(texts.contains("English"), "{texts}");
    assert!(texts.contains("zum Bus laufen"), "{texts}");
}

#[test]
fn the_source_line_names_the_data_and_the_licence() {
    let (_gadget, session) = installed_view("laufen");
    assert!(texts_of(&session).contains("Ding 2026-12-03 · GPL 2 or later"));
}

#[test]
fn selecting_another_row_shows_its_detail() {
    let (_gadget, mut session) = installed_view("schloss");
    let keys = session.item_keys();
    assert!(keys.len() >= 2, "{keys:?}");
    let before = texts_of(&session);
    drop(session.select(Some(&keys[1])));
    let after = texts_of(&session);
    assert_ne!(before, after);
}

#[test]
fn a_selection_that_is_no_hit_keeps_the_detail() {
    let (_gadget, mut session) = installed_view("laufen");
    let before = texts_of(&session);
    drop(session.select(Some("nowhere")));
    assert_eq!(texts_of(&session), before);
}

// =========================================================
// Actions
// =========================================================

#[test]
fn enter_copies_the_translation_and_closes_the_launcher() {
    let (_gadget, mut session) = installed_view("laufen");
    let key = session.item_keys()[0].clone();
    let cmd = session.run_slot(&key, Slot::Primary);
    assert_eq!(cmd.effects(), [Effect::Dismiss]);
    assert_eq!(
        testing::Fakes::current().clipboard_text().as_deref(),
        Some("to run")
    );
}

#[test]
fn an_english_hit_copies_the_german_word() {
    let (_gadget, mut session) = installed_view("to run");
    let key = session.item_keys()[0].clone();
    drop(session.run_slot(&key, Slot::Primary));
    assert_eq!(
        testing::Fakes::current().clipboard_text().as_deref(),
        Some("laufen")
    );
}

#[test]
fn cmd_enter_copies_the_pair_as_shown() {
    let (_gadget, mut session) = installed_view("laufen");
    let key = session.item_keys()[0].clone();
    drop(session.run_slot(&key, Slot::Secondary));
    assert_eq!(
        testing::Fakes::current().clipboard_text().as_deref(),
        Some("laufen = to run")
    );
}

#[test]
fn every_row_offers_the_settings() {
    let (_gadget, mut session) = installed_view("laufen");
    let key = session.item_keys()[0].clone();
    let cmd = session.run_slot(&key, Slot::OpenSettings);
    assert_eq!(cmd.effects(), [Effect::OpenSettings]);
}

#[test]
fn a_failing_clipboard_shows_a_message() {
    let (_gadget, mut session) = installed_view("laufen");
    testing::Fakes::current().fail_clipboard(true);
    let key = session.item_keys()[0].clone();
    let cmd = session.run_slot(&key, Slot::Primary);
    assert!(matches!(cmd.effects().as_slice(), [Effect::ShowMessage(_)]));
}

#[test]
fn the_view_follows_the_selection() {
    let (_gadget, session) = installed_view("laufen");
    assert_eq!(session.subscriptions(), [Sub::selection()]);
}

#[test]
fn the_view_opens_by_the_prefix_with_a_space() {
    assert_eq!(DictView::PREFIX, Some("dict "));
}

// =========================================================
// Many hits
// =========================================================

fn many_hits(count: usize) -> Vec<String> {
    (0..count)
        .map(|n| format!("Haus{n:04} {{n}} :: house{n:04}"))
        .collect()
}

#[test]
fn up_to_a_thousand_hits_come_without_a_hint() {
    let gadget = started();
    let lines = many_hits(1000);
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    import_lines(&refs);
    let session = open(&gadget, "haus");
    let list = session.collection("hits").expect("the list is in the tree");
    assert_eq!(list.total, 1000);
}

#[test]
fn more_than_a_thousand_hits_show_a_thousand_and_a_hint() {
    let gadget = started();
    let lines = many_hits(1010);
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    import_lines(&refs);
    let session = open(&gadget, "haus");
    let list = session.collection("hits").expect("the list is in the tree");
    assert_eq!(list.total, 1001);
}

#[test]
fn the_hint_row_is_the_last_row() {
    let gadget = started();
    let lines = many_hits(1010);
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    import_lines(&refs);
    let mut session = open(&gadget, "haus");
    drop(session.scroll_to("hits", 990, 11));
    let tree = serde_json::to_string(session.tree()).expect("the tree serialises");
    assert!(tree.contains("1,000+ entries, type more"), "{tree}");
}

#[test]
fn only_the_rows_of_the_excerpt_are_built() {
    let gadget = started();
    let lines = many_hits(600);
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    import_lines(&refs);
    let session = open(&gadget, "haus");
    let list = session.collection("hits").expect("the list is in the tree");
    assert_eq!(list.total, 600);
    assert!(list.sent < 600, "{}", list.sent);
}

// =========================================================
// The import tells the view
// =========================================================

#[test]
fn when_the_import_finishes_the_view_searches_again() {
    let gadget = started();
    let mut session = open(&gadget, "laufen");
    assert!(texts_of(&session).contains("No dictionary installed"));
    import_lines(&[LAUFEN]);
    drop(session.notify(&ViewMsg::StatusChanged));
    assert_eq!(session.item_titles()[0], "laufen");
}

#[test]
fn when_the_data_is_removed_the_view_asks_for_it_again() {
    let (_gadget, mut session) = installed_view("laufen");
    crate::import::deactivate(&sql_storage::connection()).expect("deactivates");
    drop(session.notify(&ViewMsg::StatusChanged));
    assert!(texts_of(&session).contains("No dictionary installed"));
}
