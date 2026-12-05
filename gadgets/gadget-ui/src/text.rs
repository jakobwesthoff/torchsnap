// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The cleaning every gadget string passes before it is checked, drawn
//! or read out.

use unicode_normalization::char::is_combining_mark;
use unicode_segmentation::UnicodeSegmentation;

/// Combining marks kept in one grapheme cluster.
const MAX_EXTENDERS: usize = 8;

/// Clean a single-line string: all control characters go.
pub fn clean_text(input: &str) -> String {
    clean(input, false)
}

/// Clean block text: like [`clean_text`], but `\n` and `\t` stay.
pub fn clean_block_text(input: &str) -> String {
    clean(input, true)
}

/// Whether a string shows nothing: after cleaning it has no visible
/// character. ZWNJ, ZWJ and VS16 are kept by the cleaning but are not
/// visible on their own.
pub fn is_blank(input: &str) -> bool {
    clean_block_text(input)
        .chars()
        .all(|c| c.is_whitespace() || is_joiner_or_selector(c))
}

fn is_joiner_or_selector(c: char) -> bool {
    matches!(c, '\u{200c}' | '\u{200d}' | '\u{fe0f}')
}

/// Controls other than the block whitespace the caller keeps.
fn is_control(c: char, keep_block_whitespace: bool) -> bool {
    if keep_block_whitespace && matches!(c, '\n' | '\t') {
        return false;
    }
    c.is_control()
}

fn is_bidi_control(c: char) -> bool {
    matches!(
        c,
        '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200e}' | '\u{200f}' | '\u{61c}'
    )
}

fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{200b}' | '\u{2028}' | '\u{2029}' | '\u{2060}'
            ..='\u{2064}'
                | '\u{feff}'
                | '\u{ad}'
                | '\u{115f}'
                | '\u{1160}'
                | '\u{3164}'
                | '\u{ffa0}'
    )
}

fn is_tag(c: char) -> bool {
    matches!(c, '\u{e0000}'..='\u{e007f}')
}

/// Characters that can start an emoji sequence a tag run belongs to,
/// such as the black flag of a subdivision flag.
fn is_emoji_base(c: char) -> bool {
    matches!(c, '\u{1f300}'..='\u{1faff}' | '\u{2600}'..='\u{27bf}')
}

fn clean(input: &str, keep_block_whitespace: bool) -> String {
    let mut kept = String::with_capacity(input.len());
    // Whether the last kept character is an emoji base or a tag that
    // continues one, which is where a tag character may stay.
    let mut in_tag_run = false;
    for c in input.chars() {
        if is_control(c, keep_block_whitespace) || is_bidi_control(c) || is_invisible(c) {
            continue;
        }
        if is_tag(c) {
            if !in_tag_run {
                continue;
            }
        } else {
            in_tag_run = is_emoji_base(c);
        }
        kept.push(c);
    }
    limit_extenders(&kept)
}

/// Variation selectors are marks by category and part of an emoji's
/// spelling, so they do not count toward the cap.
fn is_variation_selector(c: char) -> bool {
    matches!(c, '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}')
}

/// Keep at most [`MAX_EXTENDERS`] combining marks per grapheme cluster. The
/// cap stops stacked accents that grow a line over its neighbours. Joiners,
/// variation selectors, emoji modifiers and the pictographs a joiner links
/// are not marks, so a cluster of ten code points such as two people with
/// skin tones around a kiss stays whole.
fn limit_extenders(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for cluster in input.graphemes(true) {
        let mut marks = 0;
        for c in cluster.chars() {
            if is_combining_mark(c) && !is_variation_selector(c) {
                marks += 1;
                if marks > MAX_EXTENDERS {
                    continue;
                }
            }
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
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
}
