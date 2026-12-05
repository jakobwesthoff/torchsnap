// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn a_new_row_has_only_key_and_title() {
    let row: Item<u8> = item("k", "Title");
    assert_eq!(row.key(), "k");
    assert_eq!(row.title_text(), "Title");
    assert_eq!(row.subtitle_text(), None);
    assert_eq!(row.icon_ref(), None);
    assert!(row.keyword_list().is_empty());
    assert!(row.title_highlight_offsets().is_empty());
    assert!(row.subtitle_highlight_offsets().is_empty());
    assert_eq!(row.actions().iter().count(), 0);
}

#[test]
fn every_modifier_sets_its_field() {
    let row = item("k", "Title")
        .subtitle("Sub")
        .icon(Icon::Emoji("x".into()))
        .keywords(["a", "b"])
        .title_highlights(vec![0, 1])
        .subtitle_highlights(vec![2])
        .primary("Open", 1)
        .secondary("More", 2)
        .copy(3)
        .reveal(Action::labeled("Show", 4))
        .delete(5)
        .open_settings(6);
    assert_eq!(row.subtitle_text(), Some("Sub"));
    assert_eq!(row.icon_ref(), Some(&Icon::Emoji("x".into())));
    assert_eq!(row.keyword_list(), ["a", "b"]);
    assert_eq!(row.title_highlight_offsets(), [0, 1]);
    assert_eq!(row.subtitle_highlight_offsets(), [2]);
    assert_eq!(row.actions().iter().count(), 6);
    assert_eq!(row.actions().reveal, Some(Action::labeled("Show", 4)));
    assert_eq!(row.actions().copy, Some(Action::new(3)));
}

#[test]
fn scored_pairs_the_row_with_its_rank() {
    let scored = item::<u8>("k", "T").scored(900);
    assert_eq!(scored.score, 900);
    assert_eq!(scored.item.key(), "k");
}

#[test]
fn into_parts_gives_back_everything() {
    let parts = item("k", "T").subtitle("S").primary("Go", 9).into_parts();
    assert_eq!(parts.key, "k");
    assert_eq!(parts.title, "T");
    assert_eq!(parts.subtitle.as_deref(), Some("S"));
    assert_eq!(parts.actions.primary, Some(Action::labeled("Go", 9)));
}

#[test]
fn with_actions_replaces_the_slots_set_so_far() {
    let row = item("k", "T")
        .primary("Old", 1)
        .copy(2)
        .with_actions(Actions::new().secondary("New", 3));
    assert_eq!(row.actions().primary, None);
    assert_eq!(row.actions().copy, None);
    assert_eq!(row.actions().secondary, Some(Action::labeled("New", 3)));
}

#[test]
fn a_response_tells_nothing_from_no_rows_and_lends_its_rows() {
    let nothing = QueryResponse::<u8>::nothing();
    assert!(nothing.is_nothing());
    assert!(nothing.rows().is_empty());

    let empty = QueryResponse::<u8>::results(Vec::new());
    assert!(!empty.is_nothing(), "an empty list removes earlier rows");
    assert!(empty.rows().is_empty());

    let full = QueryResponse::results(vec![
        item::<u8>("a", "A").scored(2),
        item::<u8>("b", "B").scored(1),
    ]);
    assert!(!full.is_nothing());
    let keys: Vec<&str> = full.rows().iter().map(|row| row.item.key()).collect();
    assert_eq!(keys, ["a", "b"]);
}

#[test]
fn a_response_can_say_nothing_or_hold_rows() {
    assert_eq!(QueryResponse::<u8>::nothing().results, None);
    let rows = vec![item::<u8>("a", "A").scored(1)];
    assert_eq!(QueryResponse::results(rows.clone()).results, Some(rows));
    assert_eq!(
        QueryResponse::<u8>::results(Vec::new()).results,
        Some(Vec::new())
    );
}

// ---- texts that are lines --------------------------------------------------------

#[test]
fn the_builders_clean_and_cut_every_text_to_a_line() {
    let long = "x".repeat(300);
    let row: Item<u8> = item("k", "Ti\u{7}tle")
        .subtitle(long.as_str())
        .keywords(["ke\u{202e}y", "ok"]);
    assert_eq!(row.title_text(), "Title");
    let subtitle = row.subtitle_text().expect("a subtitle");
    assert_eq!(subtitle.chars().count(), 256);
    assert!(subtitle.ends_with('…'));
    assert_eq!(row.keyword_list(), ["key", "ok"]);
}

#[test]
fn a_row_reads_from_the_wire_only_with_texts_that_are_lines() {
    let read = |json: &str| serde_json::from_str::<Item<String>>(json);
    assert!(read(r#"{"key":"k","title":"Fine"}"#).is_ok());
    for json in [
        r#"{"key":"k","title":"x\u0007"}"#,
        r#"{"key":"k","title":"A","subtitle":"x\u202ey"}"#,
        r#"{"key":"k","title":"A","keywords":["ok","x\u0000"]}"#,
    ] {
        assert!(read(json).is_err(), "{json}");
    }
    let long = format!(r#"{{"key":"k","title":"{}"}}"#, "x".repeat(257));
    assert!(read(&long).is_err());
}
