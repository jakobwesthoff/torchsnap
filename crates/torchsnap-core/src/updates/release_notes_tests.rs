// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use serde_json::json;

fn v(text: &str) -> Version {
    Version::parse(text).expect("test versions are valid")
}

fn versions(notes: &[ReleaseNotes]) -> Vec<&str> {
    notes.iter().map(|n| n.version.as_str()).collect()
}

#[test]
fn keeps_versions_after_the_installed_one_up_to_the_offered_one() {
    let feed = json!({ "releases": [
        { "version": "0.13.0", "date": "2026-11-01", "notes": "c" },
        { "version": "0.12.1", "date": "2026-10-10", "notes": "b" },
        { "version": "0.12.0", "date": "2026-10-02", "notes": "a" },
        { "version": "0.11.1", "date": "2026-09-24", "notes": "old" },
    ]});
    let notes = notes_between(&feed, &v("0.12.0"), &v("0.12.1"), None);
    assert_eq!(versions(&notes), ["0.12.1"]);
    assert_eq!(notes[0].date.as_deref(), Some("2026-10-10"));
}

#[test]
fn sorts_newest_first_and_drops_duplicates() {
    let feed = json!({ "releases": [
        { "version": "0.12.0", "notes": "a" },
        { "version": "0.12.1", "notes": "b" },
        { "version": "0.12.1", "notes": "b again" },
    ]});
    let notes = notes_between(&feed, &v("0.11.1"), &v("0.12.1"), None);
    assert_eq!(versions(&notes), ["0.12.1", "0.12.0"]);
}

#[test]
fn skips_entries_that_do_not_parse() {
    let feed = json!({ "releases": [
        { "version": "not-a-version", "notes": "x" },
        { "version": "0.12.0" },
        { "version": 12, "notes": "x" },
        "just a string",
        { "version": "0.12.0", "notes": "ok" },
    ]});
    let notes = notes_between(&feed, &v("0.11.1"), &v("0.12.0"), None);
    assert_eq!(versions(&notes), ["0.12.0"]);
    assert_eq!(notes[0].notes, "ok");
}

#[test]
fn falls_back_to_the_offered_notes() {
    let feed = json!({ "version": "0.12.0" });
    let notes = notes_between(&feed, &v("0.11.1"), &v("0.12.0"), Some("plugin notes"));
    assert_eq!(
        notes,
        [ReleaseNotes {
            version: "0.12.0".into(),
            date: None,
            notes: "plugin notes".into()
        }]
    );
}

#[test]
fn caps_the_length_of_notes_on_a_character_boundary() {
    let long = "ä".repeat(MAX_NOTES_BYTES);
    let feed = json!({ "releases": [{ "version": "0.12.0", "notes": long }] });
    let notes = notes_between(&feed, &v("0.11.1"), &v("0.12.0"), None);
    assert!(notes[0].notes.len() <= MAX_NOTES_BYTES);
    assert!(notes[0].notes.chars().all(|c| c == 'ä'));
}

#[test]
fn caps_the_number_of_entries() {
    let entries: Vec<Value> = (0..MAX_RELEASES + 50)
        .map(|minor| json!({ "version": format!("1.{minor}.0"), "notes": "n" }))
        .collect();
    let feed = json!({ "releases": entries });
    let notes = notes_between(&feed, &v("0.1.0"), &v("9.0.0"), None);
    assert_eq!(notes.len(), MAX_RELEASES);
}
