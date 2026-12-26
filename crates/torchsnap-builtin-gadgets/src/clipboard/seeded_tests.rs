// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::clipboard::test_rig::{FakeClipboard, caps_in};
use torchsnap_gadget_services::host_api::clipboard::ClipFormat;
use torchsnap_gadget_services::host_api::gadget_contract::Gadget as _;

fn text_entry(text: &str, minutes_ago: u32) -> SeededEntry {
    SeededEntry {
        display_text: text.to_owned(),
        contents: vec![ClipContent::Text(text.to_owned())],
        minutes_ago,
    }
}

fn now() -> i64 {
    torchsnap_base::time::now_unix_seconds()
}

#[test]
fn a_seeded_history_lists_its_entries_newest_first() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gadget = ClipboardGadget::seeded(
        caps_in(dir.path()),
        Arc::new(FakeClipboard::default()),
        vec![
            text_entry("an hour old", 60),
            text_entry("a minute old", 1),
            text_entry("ten minutes old", 10),
        ],
    );
    gadget.enable().expect("enables");

    let listed = gadget
        .state()
        .expect("enabled")
        .search_history(None)
        .expect("the history lists");

    let titles: Vec<&str> = listed
        .iter()
        .map(|entry| entry.display_text.as_str())
        .collect();
    assert_eq!(titles, ["a minute old", "ten minutes old", "an hour old"]);
}

#[test]
fn a_seeded_entry_is_as_old_as_it_says() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gadget = ClipboardGadget::seeded(
        caps_in(dir.path()),
        Arc::new(FakeClipboard::default()),
        vec![text_entry("ten minutes old", 10)],
    );
    gadget.enable().expect("enables");

    let listed = gadget
        .state()
        .expect("enabled")
        .search_history(None)
        .expect("the history lists");

    let age = now() - super::super::view::unix_seconds(&listed[0].captured_at).expect("a stamp");
    assert!((600..=660).contains(&age), "the entry is {age} s old");
}

#[test]
fn a_seeded_entry_keeps_every_format_it_names() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gadget = ClipboardGadget::seeded(
        caps_in(dir.path()),
        Arc::new(FakeClipboard::default()),
        vec![SeededEntry {
            display_text: "let total = 1;".to_owned(),
            contents: vec![
                ClipContent::Text("let total = 1;".to_owned()),
                ClipContent::Html("<code>let total = 1;</code>".to_owned()),
            ],
            minutes_ago: 3,
        }],
    );
    gadget.enable().expect("enables");
    let state = gadget.state().expect("enabled");
    let id = state.search_history(None).expect("lists")[0].id.clone();

    let entry = state
        .load_full_entry(&id)
        .expect("loads")
        .expect("the entry exists");

    assert_eq!(entry.primary_format, ClipFormat::Html);
    assert_eq!(entry.formats.len(), 2);
    assert!(entry.formats.contains_key(&ClipFormat::Text));
}

#[test]
fn a_seeded_gadget_without_entries_has_an_empty_history() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gadget = ClipboardGadget::seeded(
        caps_in(dir.path()),
        Arc::new(FakeClipboard::default()),
        Vec::new(),
    );
    gadget.enable().expect("enables");

    let listed = gadget
        .state()
        .expect("enabled")
        .search_history(None)
        .expect("lists");

    assert!(listed.is_empty());
}
