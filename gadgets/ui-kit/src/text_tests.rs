// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn c0_and_c1_controls_are_removed_from_single_line_text() {
    assert_eq!(clean_text("a\u{0}b\u{1f}c\u{7f}d\u{80}e\u{9f}f"), "abcdef");
    assert_eq!(clean_text("a\nb\tc\rd"), "abcd");
}

#[test]
fn block_text_keeps_newline_and_tab_only() {
    assert_eq!(clean_block_text("a\nb\tc\rd\u{0}e"), "a\nb\tcde");
}

#[test]
fn bidirectional_controls_are_removed_at_the_edges_of_each_range() {
    for c in [
        '\u{202a}', '\u{202e}', '\u{2066}', '\u{2069}', '\u{200e}', '\u{200f}', '\u{61c}',
    ] {
        assert_eq!(clean_text(&format!("a{c}b")), "ab", "U+{:04X}", c as u32);
    }
    assert_eq!(
        clean_text("a\u{202f}b"),
        "a\u{202f}b",
        "just past the range"
    );
    assert_eq!(
        clean_text("a\u{2065}b"),
        "a\u{2065}b",
        "just before the range"
    );
    assert_eq!(
        clean_text("a\u{206a}b"),
        "a\u{206a}b",
        "just past the range"
    );
}

#[test]
fn invisible_and_blank_characters_are_removed() {
    for c in [
        '\u{200b}', '\u{2028}', '\u{2029}', '\u{2060}', '\u{2061}', '\u{2062}', '\u{2063}',
        '\u{2064}', '\u{feff}', '\u{ad}', '\u{115f}', '\u{1160}', '\u{3164}', '\u{ffa0}',
    ] {
        assert_eq!(clean_text(&format!("a{c}b")), "ab", "U+{:04X}", c as u32);
    }
    assert_eq!(clean_text("a\u{2065}b"), "a\u{2065}b");
}

#[test]
fn tag_characters_go_unless_they_follow_an_emoji_base() {
    assert_eq!(clean_text("a\u{e0067}b"), "ab");
    let flag = "\u{1f3f4}\u{e0067}\u{e0062}\u{e007f}";
    assert_eq!(clean_text(flag), flag);
    assert_eq!(
        clean_text("x\u{e0067}\u{1f3f4}\u{e0067}"),
        "x\u{1f3f4}\u{e0067}"
    );
}

#[test]
fn zwnj_zwj_and_vs16_are_kept() {
    let kept = "a\u{200c}b\u{200d}c\u{fe0f}";
    assert_eq!(clean_text(kept), kept);
}

#[test]
fn zwnj_zwj_and_vs16_alone_are_blank() {
    assert!(is_blank(""));
    assert!(is_blank(" \u{200c}\u{200d}\u{fe0f}\t"));
    assert!(is_blank("\u{200b}\u{3164}"));
    assert!(!is_blank(" a "));
    assert!(!is_blank("\u{1f600}"));
}

#[test]
fn at_most_eight_extending_code_points_survive_per_grapheme() {
    let nine_marks: String = std::iter::repeat_n('\u{301}', 9).collect();
    let eight_marks: String = std::iter::repeat_n('\u{301}', 8).collect();
    assert_eq!(
        clean_text(&format!("e{nine_marks}x")),
        format!("e{eight_marks}x")
    );
    assert_eq!(
        clean_text(&format!("e{eight_marks}")),
        format!("e{eight_marks}")
    );
}

/// Person, person with light skin, ZWJ, heart, VS16, ZWJ, kiss mark,
/// ZWJ, person, person with dark skin: one grapheme of 10 code points.
const KISS: &str =
    "\u{1f9d1}\u{1f3fb}\u{200d}\u{2764}\u{fe0f}\u{200d}\u{1f48b}\u{200d}\u{1f9d1}\u{1f3ff}";

#[test]
fn a_zwj_sequence_with_skin_tones_survives_cleaning_unchanged() {
    assert_eq!(KISS.chars().count(), 10);
    assert_eq!(clean_text(KISS), KISS);
    assert_eq!(clean_text(&format!("a{KISS}b")), format!("a{KISS}b"));
}

#[test]
fn the_family_and_the_flag_keep_every_code_point() {
    let family = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}\u{200d}\u{1f466}";
    assert_eq!(clean_text(family), family);
    let flag = "\u{1f3f4}\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}";
    assert_eq!(clean_text(flag), flag);
}

#[test]
fn a_letter_with_twenty_combining_accents_is_cut_to_eight() {
    let twenty: String = std::iter::repeat_n('\u{301}', 20).collect();
    let eight: String = std::iter::repeat_n('\u{301}', 8).collect();
    assert_eq!(clean_text(&format!("e{twenty}")), format!("e{eight}"));
}

#[test]
fn a_zwj_chain_carrying_twenty_combining_marks_is_still_cut() {
    let twenty: String = std::iter::repeat_n('\u{301}', 20).collect();
    let eight: String = std::iter::repeat_n('\u{301}', 8).collect();
    let chain = |marks: &str| format!("\u{1f468}\u{200d}\u{1f469}{marks}\u{200d}\u{1f467}");
    assert_eq!(clean_text(&chain(&twenty)), chain(&eight));
}

#[test]
fn variation_selectors_do_not_count_against_the_cap() {
    let many: String = std::iter::repeat_n('\u{fe0f}', 12).collect();
    let text = format!("\u{2764}{many}");
    assert_eq!(clean_text(&text), text);
}

#[test]
fn plain_text_passes_unchanged() {
    assert_eq!(
        clean_text("Torchsnap, naïve café 日本語 🙂"),
        "Torchsnap, naïve café 日本語 🙂"
    );
}

// =========================================================
// Line and Block
// =========================================================

#[test]
fn a_line_takes_clean_text_up_to_its_length() {
    let full = "x".repeat(MAX_LINE_GRAPHEMES);
    assert_eq!(
        Line::new(full.as_str()).expect("a full line fits"),
        full.as_str()
    );
    assert_eq!(
        Line::new(format!("{full}x")),
        Err(UnfitText::LongLine),
        "one grapheme past the limit"
    );
    assert_eq!(Line::new("a\nb"), Err(UnfitText::Unclean), "a line break");
    assert_eq!(
        Line::new("a\u{202e}b"),
        Err(UnfitText::Unclean),
        "a bidi control"
    );
}

#[test]
fn a_block_keeps_line_breaks_and_tabs_up_to_its_length() {
    assert_eq!(Block::new("a\n\tb").expect("a block keeps them"), "a\n\tb");
    assert_eq!(Block::new("a\rb"), Err(UnfitText::Unclean));
    let full = "x".repeat(MAX_BLOCK_CHARS);
    assert!(Block::new(full.as_str()).is_ok(), "a full block fits");
    assert_eq!(Block::new(format!("{full}x")), Err(UnfitText::LongBlock));
}

#[test]
fn sanitized_text_is_cleaned_and_cut_to_fit() {
    assert_eq!(Line::sanitized("a\nb\u{0}c"), "abc");
    let line = Line::sanitized(&"x".repeat(MAX_LINE_GRAPHEMES + 10));
    assert_eq!(line.graphemes(true).count(), MAX_LINE_GRAPHEMES);
    assert!(line.ends_with('…'));
    assert!(
        Line::new(line.into_string()).is_ok(),
        "a sanitized line fits"
    );

    assert_eq!(Block::sanitized("a\nb\rc"), "a\nbc");
    let block = Block::sanitized(&"x".repeat(MAX_BLOCK_CHARS + 10));
    assert_eq!(block.chars().count(), MAX_BLOCK_CHARS);
    assert!(block.ends_with('…'));
    assert!(
        Block::new(block.into_string()).is_ok(),
        "a sanitized block fits"
    );
}

#[test]
fn reading_a_text_checks_it_and_writing_gives_the_plain_string() {
    let line: Line = serde_json::from_str("\"Paste\"").expect("a clean line reads");
    assert_eq!(
        serde_json::to_string(&line).expect("a line writes"),
        "\"Paste\""
    );
    let error = serde_json::from_str::<Line>("\"a\\u0000b\"").expect_err("a control refuses");
    assert!(error.to_string().contains("control"), "{error}");
    let error = serde_json::from_str::<Block>(&format!("\"{}\"", "x".repeat(MAX_BLOCK_CHARS + 1)))
        .expect_err("a long block refuses");
    assert!(error.to_string().contains("a block is at most"), "{error}");
}

#[test]
fn a_string_becomes_a_line_cleaned_and_cut_as_sanitized_makes_it() {
    let long = "x".repeat(MAX_LINE_GRAPHEMES + 10);
    assert_eq!(Line::from("Copy\u{0}"), Line::sanitized("Copy\u{0}"));
    assert_eq!(Line::from(long.clone()), Line::sanitized(&long));
    assert_eq!(Line::from("Copy").as_str(), "Copy");
}
