// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn plain_text_is_unchanged() {
    assert_eq!(
        file_text("gadget g failed: no such file", 4096),
        "gadget g failed: no such file"
    );
}

#[test]
fn line_breaks_and_tabs_are_escaped() {
    assert_eq!(file_text("a\nb\r\tc", 4096), "a\\nb\\r\\tc");
}

#[test]
fn a_backslash_is_escaped_so_that_a_typed_escape_differs_from_a_real_one() {
    let typed = file_text("a\\nb", 4096);
    let real = file_text("a\nb", 4096);
    assert_eq!(typed, "a\\\\nb");
    assert_ne!(typed, real);
}

#[test]
fn control_and_format_characters_are_escaped() {
    let out = file_text(
        "x\u{1b}[31m\u{7f}\u{85}\u{202e}\u{2066}\u{200b}\u{feff}\u{2028}y",
        4096,
    );
    assert_eq!(
        out,
        "x\\u{1b}[31m\\u{7f}\\u{85}\\u{202e}\\u{2066}\\u{200b}\\u{feff}\\u{2028}y"
    );
    assert!(!out.chars().any(char::is_control));
}

#[test]
fn a_forged_host_line_stays_inside_one_line() {
    let out = file_text(
        "x\n2026-11-17T10:00:00+01:00 ERROR torchsnap_core::updates: boom",
        4096,
    );
    assert!(!out.contains('\n'));
    assert!(out.starts_with("x\\n2026-11-17"));
}

#[test]
fn a_url_loses_userinfo_query_and_fragment() {
    assert_eq!(
        file_text(
            "fetch failed for url (https://user:pw@h.invalid/p?key=SECRET&a=b#frag)",
            4096
        ),
        "fetch failed for url (https://h.invalid/p)"
    );
    assert_eq!(file_text("open http://h/ now", 4096), "open http://h/ now");
    assert_eq!(file_text("see ftp://h/a?b", 4096), "see ftp://h/a");
}

#[test]
fn text_with_a_scheme_separator_but_no_url_is_kept() {
    assert_eq!(file_text("a :// b", 4096), "a :// b");
}

#[test]
fn a_long_text_is_cut_in_the_middle_with_a_marker_within_the_cap() {
    let out = file_text(&"x".repeat(10_000), 1024);
    assert!(out.len() <= 1024, "{}", out.len());
    assert!(out.contains("bytes left out"), "{out}");
    assert!(out.starts_with("xxx") && out.ends_with("xxx"));
}

#[test]
fn a_url_query_across_the_cut_point_leaks_nothing() {
    let text = format!(
        "{}https://h.invalid/?key=SECRET {}",
        "a".repeat(4090),
        "b".repeat(2000)
    );
    let out = file_text(&text, 4096);
    assert!(!out.contains("SECRET"), "{out}");
}

#[test]
fn a_url_query_across_the_precut_seam_leaks_nothing() {
    let half = MAX_FILE_PRECUT_BYTES / 2;
    let text = format!(
        "{}https://h.invalid/?key=SECRET{}",
        "a ".repeat(half / 2 - 10),
        " b".repeat(MAX_FILE_PRECUT_BYTES)
    );
    let out = file_text(&text, 100_000);
    assert!(!out.contains("SECRET"), "{}", out.len());
}

#[test]
fn a_url_whose_scheme_falls_into_the_dropped_middle_leaks_no_query() {
    // 72 787 bytes: the tail starts at byte 40 019, inside the URL
    // right after its `?`, so it opens with `key=SSSS...`.
    let text = format!(
        "{}https://h.invalid/?key={}{}",
        "a ".repeat(20_000),
        "S".repeat(64),
        " b".repeat(16_350)
    );
    let out = file_text(&text, 100_000);
    assert!(!out.contains("SSSS"), "{out}");
}

#[test]
fn a_query_of_multibyte_characters_across_the_tail_seam_leaks_nothing() {
    let text = format!(
        "{}https://h.invalid/?k={}{}",
        "a ".repeat(20_000),
        "é".repeat(100),
        " b".repeat(16_350)
    );
    let out = file_text(&text, 100_000);
    assert!(!out.contains("éé"), "{out}");
}

#[test]
fn a_url_whose_separator_falls_into_the_dropped_middle_leaves_no_piece_in_the_head() {
    // The URL starts at byte 32 761, so the head ends with `https:/`
    // and the rest of the separator lies in the dropped middle.
    let text = format!(
        "{} https://h.invalid/?key={}{}",
        "a ".repeat(16_380),
        "S".repeat(64),
        " b".repeat(20_000)
    );
    let out = file_text(&text, 100_000);
    assert!(!out.contains("https:"), "{out}");
}

#[test]
fn a_split_word_without_a_url_keeps_both_pieces() {
    let out = file_text(&"x".repeat(100_000), 100_000);
    assert!(out.starts_with("xxx") && out.ends_with("xxx"), "{out}");
}

#[test]
fn eight_mebibytes_of_escape_bytes_stay_within_the_cap() {
    let out = file_text(&"\u{1b}".repeat(8 * 1024 * 1024), 4096);
    assert!(out.len() <= 4096, "{}", out.len());
    assert!(!out.chars().any(char::is_control));
}

#[test]
fn a_cut_never_splits_a_character() {
    let out = file_text(&"é".repeat(5000), 1001);
    assert!(out.len() <= 1001);
    assert!(std::str::from_utf8(out.as_bytes()).is_ok());
}
