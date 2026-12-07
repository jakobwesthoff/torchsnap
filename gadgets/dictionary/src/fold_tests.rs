// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn key(text: &str) -> String {
    fold(text).expect("the text folds to a key").key
}

// =========================================================
// Character layer: one test per row of the table
// =========================================================

#[test]
fn lowercases_with_unicode_rules() {
    assert_eq!(key("HAUS"), "haus");
    assert_eq!(key("Ärger"), "arger");
    assert_eq!(key("ÉCOLE"), "ecole");
}

#[test]
fn maps_umlauts_to_their_base_letter() {
    assert_eq!(key("Käse"), "kase");
    assert_eq!(key("Köln"), "koln");
    assert_eq!(key("Müller"), "muller");
}

#[test]
fn maps_sharp_s_to_double_s() {
    assert_eq!(key("Straße"), "strasse");
    assert_eq!(key("STRAẞE"), "strasse");
}

#[test]
fn strips_other_accents() {
    assert_eq!(key("café"), "cafe");
    assert_eq!(key("crème"), "creme");
    assert_eq!(key("voilà"), "voila");
    assert_eq!(key("façade"), "facade");
    assert_eq!(key("señor"), "senor");
    assert_eq!(key("Škoda"), "skoda");
    assert_eq!(key("Łódź"), "lodz");
}

#[test]
fn strips_ligatures_to_their_letters() {
    assert_eq!(key("Æsop"), "aesop");
    assert_eq!(key("cœur"), "coeur");
}

#[test]
fn strips_combining_marks_of_a_decomposed_letter() {
    assert_eq!(key("a\u{0308}pfel"), "apfel");
}

#[test]
fn unifies_typographic_apostrophes() {
    for apostrophe in ['’', 'ʼ', 'ʻ', '´'] {
        assert_eq!(key(&format!("it{apostrophe}s")), "it's");
    }
}

#[test]
fn drops_ellipsis_quotes_and_notation_symbols() {
    assert_eq!(key("wenn … dann"), "wenn dann");
    assert_eq!(key("“quote”"), "quote");
    assert_eq!(key("„Zitat‚ ‘x"), "zitat x");
    assert_eq!(key("Marke®"), "marke");
    assert_eq!(key("hin⇆her"), "hinher");
    assert_eq!(key("x → y"), "x y");
}

#[test]
fn maps_dashes_to_a_hyphen() {
    assert_eq!(key("Nord–Süd"), "nord-sud");
    assert_eq!(key("a—b"), "a-b");
}

#[test]
fn collapses_whitespace_and_trims() {
    assert_eq!(key("  zwei   Wörter\t hier  "), "zwei worter hier");
}

#[test]
fn keeps_other_characters() {
    assert_eq!(key("C++"), "c++");
    assert_eq!(key("3,5-mm-Klinke"), "3,5-mm-klinke");
}

#[test]
fn text_without_characters_to_look_up_has_no_key() {
    assert_eq!(fold(""), None);
    assert_eq!(fold("   "), None);
    assert_eq!(fold("…"), None);
}

// =========================================================
// Token layer
// =========================================================

#[test]
fn drops_each_placeholder() {
    for placeholder in [
        "etw.", "jdn.", "jdm.", "jds.", "jd.", "sth.", "sb.", "sb.'s", "one's",
    ] {
        assert_eq!(
            key(&format!("{placeholder} nehmen")),
            "nehmen",
            "{placeholder}"
        );
        assert_eq!(
            key(&format!("nehmen {placeholder}")),
            "nehmen",
            "{placeholder}"
        );
    }
}

#[test]
fn drops_slash_combinations_of_placeholders() {
    assert_eq!(key("jdn./etw. abholen"), "abholen");
    assert_eq!(key("jdm./etw. folgen"), "folgen");
    assert_eq!(key("to collect sb./sth."), "collect");
}

#[test]
fn keeps_a_slash_word_that_is_not_all_placeholders() {
    assert_eq!(key("und/oder"), "und/oder");
    assert_eq!(key("jdn./und etw."), "jdn./und");
}

#[test]
fn a_term_of_placeholders_only_has_no_key() {
    assert_eq!(fold("jdn./etw."), None);
    assert_eq!(fold("etw. jdm."), None);
}

#[test]
fn drops_a_leading_sich() {
    assert_eq!(key("sich freuen"), "freuen");
    assert_eq!(key("sich auf etw. freuen"), "auf freuen");
}

#[test]
fn drops_a_leading_to() {
    assert_eq!(key("to run"), "run");
    assert_eq!(key("to collect sth."), "collect");
}

#[test]
fn drops_a_leading_article_of_either_language() {
    for article in ["der", "die", "das", "ein", "eine", "a", "an", "the"] {
        assert_eq!(key(&format!("{article} Haus")), "haus", "{article}");
    }
}

#[test]
fn leading_words_are_dropped_in_order_and_once_each() {
    assert_eq!(key("sich die Haare waschen"), "haare waschen");
    assert_eq!(key("to the point"), "point");
    assert_eq!(key("the the end"), "the end");
}

#[test]
fn keeps_these_words_inside_a_term() {
    assert_eq!(key("Haus der Kunst"), "haus der kunst");
    assert_eq!(key("back to the future"), "back to the future");
}

#[test]
fn a_lone_leading_word_is_kept() {
    assert_eq!(key("to"), "to");
    assert_eq!(key("the"), "the");
    assert_eq!(key("sich"), "sich");
    assert_eq!(key("a"), "a");
}

#[test]
fn a_lone_word_after_placeholders_is_kept() {
    assert_eq!(key("jdn. to"), "to");
}

#[test]
fn flags_a_key_the_token_layer_changed() {
    assert!(fold("sich freuen").expect("folds").filtered);
    assert!(fold("jdn./etw. abholen").expect("folds").filtered);
    assert!(!fold("freuen").expect("folds").filtered);
    assert!(!fold("Haus der Kunst").expect("folds").filtered);
}

#[test]
fn the_unfiltered_fold_keeps_what_the_token_layer_drops() {
    assert_eq!(fold_unfiltered("sich freuen"), "sich freuen");
    assert_eq!(fold_unfiltered("To Collect sth."), "to collect sth.");
    assert_eq!(fold_unfiltered(""), "");
}

#[test]
fn a_typed_sich_freuen_equals_the_unfiltered_fold_of_the_term() {
    // The ranking compares unfiltered forms to put "sich freuen" first
    // for the query "sich freuen", while the keys are both "freuen".
    assert_eq!(key("sich freuen"), key("freuen"));
    assert_eq!(
        fold_unfiltered("sich freuen"),
        fold_unfiltered("Sich  freuen")
    );
    assert_ne!(fold_unfiltered("sich freuen"), fold_unfiltered("freuen"));
}

#[test]
fn verbs_are_found_by_their_bare_form_in_both_languages() {
    assert_eq!(key("jdn./etw. abholen"), key("abholen"));
    assert_eq!(key("to collect sth."), key("collect"));
    assert_eq!(key("sich freuen"), key("freuen"));
}

// =========================================================
// Offsets for highlights
// =========================================================

#[test]
fn a_plain_fold_maps_nothing() {
    assert!(fold("Straße").expect("folds").origin.is_empty());
}

#[test]
fn the_mapped_fold_has_the_key_of_the_plain_fold() {
    for text in ["Straße", "Käse", "to run", "jdn./etw. abholen", "  a   b "] {
        let mapped = fold_mapped(text).expect("folds");
        assert_eq!(mapped.key, key(text), "{text}");
        assert_eq!(mapped.origin.len(), mapped.key.len(), "{text}");
        assert_eq!(
            mapped.filtered,
            fold(text).expect("folds").filtered,
            "{text}"
        );
    }
}

#[test]
fn highlights_strasse_on_strasse_with_sharp_s() {
    let text = "Straße";
    let folded = fold_mapped(text).expect("folds");
    let query = "strasse";
    let found = folded.key.find(query).expect("the key holds the query");
    let source = folded.source_range(found..found + query.len());
    assert_eq!(&text[source], "Straße");
}

#[test]
fn a_match_that_ends_inside_a_replacement_covers_the_whole_character() {
    // The match "stras" stops after the first s of ß, and the highlight
    // takes the whole ß.
    let text = "Straße";
    let folded = fold_mapped(text).expect("folds");
    let source = folded.source_range(0..5);
    assert_eq!(&text[source], "Straß");
}

#[test]
fn highlights_kase_on_kase_with_umlaut() {
    let text = "Käse";
    let folded = fold_mapped(text).expect("folds");
    let source = folded.source_range(1..3);
    assert_eq!(&text[source], "äs");
}

#[test]
fn highlights_run_on_to_run() {
    let text = "to run";
    let folded = fold_mapped(text).expect("folds");
    assert_eq!(folded.key, "run");
    let source = folded.source_range(0..3);
    assert_eq!(&text[source], "run");
}

#[test]
fn highlights_a_phrase_across_a_dropped_token() {
    let text = "sich die Haare waschen";
    let folded = fold_mapped(text).expect("folds");
    assert_eq!(folded.key, "haare waschen");
    let source = folded.source_range(0..folded.key.len());
    assert_eq!(&text[source], "Haare waschen");
}

#[test]
fn highlights_after_collapsed_whitespace() {
    let text = "ein  Hund";
    let folded = fold_mapped(text).expect("folds");
    let source = folded.source_range(0..4);
    assert_eq!(&text[source], "Hund");
}

#[test]
fn counts_highlights_in_utf16_units() {
    let text = "😀 Käse";
    let start = text.find('K').expect("has a K");
    assert_eq!(utf16_range(text, start..text.len()), 3..7);
    assert_eq!(utf16_range("abc", 1..2), 1..2);
    assert_eq!(utf16_range("Käse", 0..3), 0..2);
}

#[test]
#[should_panic(expected = "inside the key")]
fn a_range_outside_the_key_is_a_bug() {
    let folded = fold_mapped("abc").expect("folds");
    let _ = folded.source_range(1..9);
}
