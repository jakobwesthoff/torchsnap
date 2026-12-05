// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the rules the rows of a search response and of a published
//! catalog break: each refuses the whole answer, with the row's path, as a
//! tree of primitives is refused. The rows are written by hand as JSON,
//! since the builders cannot make most of these.

use crate::model::{Caps, Refusal, RefusalKind, validate_catalog, validate_results};
use crate::test_support::json;

/// The rows `items` (each the JSON of one result row) as a results tree.
fn results(items: &[&str]) -> String {
    format!(r#"{{"items":[{}]}}"#, items.join(","))
}

/// One row with the given body of its `item` object.
fn row(item: &str) -> String {
    format!(r#"{{"score":1,"item":{{{item}}}}}"#)
}

/// The refusal of the rows `items`.
fn refused(items: &[&str]) -> Refusal {
    validate_results(&json(results(items)), &Caps::HOST).expect_err("the rows are refused")
}

// --- texts the types refuse --------------------------------------------------------------

#[test]
fn a_title_with_a_control_character_refuses_with_its_path() {
    let refusal = refused(&[&row(r#""key":"a","title":"x\u0007y""#)]);
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal.detail.starts_with("results.items[0].item.title: "),
        "{}",
        refusal.detail
    );
}

#[test]
fn a_title_longer_than_a_line_refuses() {
    let long = "x".repeat(257);
    let refusal = refused(&[&row(&format!(r#""key":"a","title":"{long}""#))]);
    assert_eq!(refusal.kind, RefusalKind::Decode);
    assert!(
        refusal.detail.starts_with("results.items[0].item.title: "),
        "{}",
        refusal.detail
    );
}

#[test]
fn a_title_of_exactly_one_line_is_read() {
    let line = "x".repeat(256);
    let rows = results(&[&row(&format!(r#""key":"a","title":"{line}""#))]);
    assert!(validate_results(&json(rows), &Caps::HOST).is_ok());
}

#[test]
fn an_unfit_subtitle_or_keyword_refuses_with_its_path() {
    let subtitle = refused(&[
        &row(r#""key":"a","title":"A""#),
        &row(r#""key":"b","title":"B","subtitle":"x\u202ey""#),
    ]);
    assert_eq!(subtitle.kind, RefusalKind::Decode);
    assert!(
        subtitle
            .detail
            .starts_with("results.items[1].item.subtitle: "),
        "{}",
        subtitle.detail
    );

    let keyword = refused(&[&row(
        r#""key":"a","title":"A","keywords":["ok","x\u0000y"]"#,
    )]);
    assert_eq!(keyword.kind, RefusalKind::Decode);
    assert!(
        keyword
            .detail
            .starts_with("results.items[0].item.keywords[1]: "),
        "{}",
        keyword.detail
    );
}

// --- rules the walk checks ---------------------------------------------------------------

#[test]
fn a_blank_title_refuses_the_answer_with_the_rows_path() {
    for title in ["", "   ", "\u{200d}\u{fe0f}"] {
        let refusal = refused(&[
            &row(r#""key":"a","title":"A""#),
            &row(&format!(r#""key":"b","title":"{title}""#)),
        ]);
        assert_eq!(refusal.kind, RefusalKind::BlankTitle, "{title:?}");
        assert!(refusal.detail.starts_with("/b: "), "{}", refusal.detail);
    }
}

#[test]
fn a_key_the_host_cannot_use_refuses_the_answer() {
    let long = "k".repeat(129);
    for key in ["", "   ", "a\\u0007b", long.as_str()] {
        let refusal = refused(&[&row(&format!(r#""key":"{key}","title":"A""#))]);
        assert_eq!(refusal.kind, RefusalKind::MissingKey, "{key:?}");
        assert!(refusal.detail.starts_with("/0: "), "{}", refusal.detail);
    }
}

#[test]
fn a_key_of_the_longest_length_is_used() {
    let key = "k".repeat(128);
    let rows = results(&[&row(&format!(r#""key":"{key}","title":"A""#))]);
    assert!(validate_results(&json(rows), &Caps::HOST).is_ok());
}

#[test]
fn a_key_longer_than_the_raw_limit_refuses_before_it_is_cleaned() {
    let key = "k".repeat(513);
    let refusal = refused(&[&row(&format!(r#""key":"{key}","title":"A""#))]);
    assert_eq!(refusal.kind, RefusalKind::KeyTooLong);
}

#[test]
fn a_duplicate_key_refuses_the_answer_with_the_second_rows_path() {
    let refusal = refused(&[
        &row(r#""key":"a","title":"A""#),
        &row(r#""key":"b","title":"B""#),
        &row(r#""key":"a","title":"again""#),
    ]);
    assert_eq!(refusal.kind, RefusalKind::DuplicateKey);
    assert!(refusal.detail.starts_with("/a: "), "{}", refusal.detail);
}

#[test]
fn an_action_over_the_payload_cap_refuses_the_answer() {
    let command = "c".repeat(Caps::HOST.action_payload + 1);
    let refusal = refused(&[&row(&format!(
        r#""key":"a","title":"A","actions":{{"primary":{{"command":"{command}"}}}}"#
    ))]);
    assert_eq!(refusal.kind, RefusalKind::ActionTooLarge);
    assert!(refusal.detail.starts_with("/a: "), "{}", refusal.detail);
}

#[test]
fn an_action_of_exactly_the_payload_cap_is_kept() {
    let command = "c".repeat(Caps::HOST.action_payload);
    let rows = results(&[&row(&format!(
        r#""key":"a","title":"A","actions":{{"primary":{{"command":"{command}"}}}}"#
    ))]);
    assert!(validate_results(&json(rows), &Caps::HOST).is_ok());
}

#[test]
fn a_blank_or_unfit_action_label_refuses_the_answer() {
    for label in ["", "  ", "x\\u0007y"] {
        let refusal = refused(&[&row(&format!(
            r#""key":"a","title":"A","actions":{{"primary":{{"label":"{label}","command":"c"}}}}"#
        ))]);
        assert_eq!(refusal.kind, RefusalKind::BadValue, "{label:?}");
        assert!(refusal.detail.starts_with("/a: "), "{}", refusal.detail);
    }
}

#[test]
fn a_highlight_outside_its_text_refuses_the_answer() {
    let title = refused(&[&row(r#""key":"a","title":"abc","title_highlights":[0,3]"#)]);
    assert_eq!(title.kind, RefusalKind::BadValue);
    assert!(title.detail.starts_with("/a: "), "{}", title.detail);
    assert!(
        title.detail.contains("title_highlights"),
        "{}",
        title.detail
    );

    let subtitle = refused(&[&row(
        r#""key":"a","title":"abc","subtitle":"de","subtitle_highlights":[2]"#,
    )]);
    assert_eq!(subtitle.kind, RefusalKind::BadValue);
    assert!(
        subtitle.detail.contains("subtitle_highlights"),
        "{}",
        subtitle.detail
    );

    let no_subtitle = refused(&[&row(r#""key":"a","title":"abc","subtitle_highlights":[0]"#)]);
    assert_eq!(no_subtitle.kind, RefusalKind::BadValue);
}

#[test]
fn highlights_count_utf16_units_up_to_the_last_one() {
    // "a😀": 3 UTF-16 units, so offset 2 is the last.
    let inside = results(&[&row(r#""key":"a","title":"a😀","title_highlights":[0,2]"#)]);
    assert!(validate_results(&json(inside), &Caps::HOST).is_ok());
    let outside = refused(&[&row(r#""key":"a","title":"a😀","title_highlights":[3]"#)]);
    assert_eq!(outside.kind, RefusalKind::BadValue);
}

// --- the row cap -------------------------------------------------------------------------

fn rows_of(count: usize) -> String {
    let rows: Vec<String> = (0..count)
        .map(|index| row(&format!(r#""key":"k{index}","title":"t""#)))
        .collect();
    results(&rows.iter().map(String::as_str).collect::<Vec<_>>())
}

#[test]
fn more_rows_than_the_cap_refuse_the_answer_and_the_cap_itself_is_kept() {
    let caps = Caps {
        items: 2,
        ..Caps::HOST
    };
    assert!(validate_results(&json(rows_of(2)), &caps).is_ok());
    let refusal = validate_results(&json(rows_of(3)), &caps).expect_err("three rows");
    assert_eq!(refusal.kind, RefusalKind::ListTooLong);
    assert!(refusal.detail.starts_with("/: "), "{}", refusal.detail);
}

// --- the catalog follows the same rules --------------------------------------------------

#[test]
fn a_catalog_refuses_what_the_rows_of_a_search_refuse() {
    let catalog = |items: &[&str]| {
        validate_catalog(&json(results(items)), &Caps::HOST).expect_err("the catalog is refused")
    };
    let entry = |body: &str| format!(r#"{{"item":{{{body}}}}}"#);

    let blank = catalog(&[&entry(r#""key":"a","title":" ""#)]);
    assert_eq!(blank.kind, RefusalKind::BlankTitle);
    assert!(blank.detail.starts_with("/a: "), "{}", blank.detail);

    let twice = catalog(&[
        &entry(r#""key":"a","title":"A""#),
        &entry(r#""key":"a","title":"B""#),
    ]);
    assert_eq!(twice.kind, RefusalKind::DuplicateKey);

    let unfit = catalog(&[&entry(r#""key":"a","title":"x\u0007""#)]);
    assert_eq!(unfit.kind, RefusalKind::Decode);
    assert!(
        unfit.detail.starts_with("catalog.items[0].item.title: "),
        "{}",
        unfit.detail
    );
}
