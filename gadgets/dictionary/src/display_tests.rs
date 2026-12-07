// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The entries here are written for the tests in Ding's format.

use super::*;

const LAUFEN: &str = "laufen {vi} | laufend | gelaufen | er/sie läuft | zu laufen anfangen; zu rennen beginnen | zum Bus laufen | Er lief wie der Blitz. :: to run {ran; run} | running | run | he/she runs | to break into a run; to start running | to run for the bus | He ran like lightning.";

fn entry(line: &str) -> Entry {
    let (german, english) = line
        .split_once(" :: ")
        .expect("the test line has its separator");
    Entry::parse(1, 4, german, english).expect("the test line parses")
}

fn query(typed: &str) -> Query {
    Query::new(typed).expect("the query has something to look up")
}

fn marked<'t>(text: &'t str, range: &Option<Range<usize>>) -> &'t str {
    &text[range.clone().expect("a match is marked")]
}

// =========================================================
// Entries and sides
// =========================================================

#[test]
fn the_language_column_names_the_side() {
    assert_eq!(Side::of_language(0), Side::German);
    assert_eq!(Side::of_language(1), Side::English);
    assert_eq!(Side::German.other(), Side::English);
    assert_eq!(Side::English.other(), Side::German);
    assert_eq!(Side::German.marker(), "DE");
    assert_eq!(Side::English.marker(), "EN");
}

#[test]
fn sides_that_make_no_line_are_no_entry() {
    assert_eq!(Entry::parse(1, 1, "a | b", "c"), None);
    assert_eq!(Entry::parse(1, 1, "a :: b", "c"), None);
}

#[test]
fn a_query_with_nothing_to_look_up_is_none() {
    assert_eq!(Query::new("  "), None);
    assert_eq!(Query::new("etw."), None);
}

// =========================================================
// Rows
// =========================================================

#[test]
fn a_german_hit_shows_the_german_part_over_its_translation() {
    let row = row_text(&entry(LAUFEN), 0, Side::German, false, &query("lauf"));
    assert_eq!(row.title, "laufen");
    assert_eq!(marked(&row.title, &row.title_match), "lauf");
    assert_eq!(row.subtitle, "to run");
    assert_eq!(row.side, Side::German);
    assert_eq!(row.subtitle_match, None);
}

#[test]
fn an_english_hit_shows_the_english_part_over_its_translation() {
    let row = row_text(&entry(LAUFEN), 0, Side::English, false, &query("run"));
    assert_eq!(row.title, "to run");
    assert_eq!(marked(&row.title, &row.title_match), "run");
    assert_eq!(row.subtitle, "laufen");
    assert_eq!(row.side, Side::English);
}

#[test]
fn the_badge_is_the_grammar_of_the_headword_on_either_side() {
    let german = row_text(&entry(LAUFEN), 0, Side::German, false, &query("laufen"));
    let english = row_text(&entry(LAUFEN), 0, Side::English, false, &query("run"));
    for row in [german, english] {
        let badge = row.badge.expect("the verb has a badge");
        assert_eq!(badge.label, "intr. verb");
        assert_eq!(badge.long, "intransitive verb");
    }
}

#[test]
fn a_label_is_the_badge_of_a_word_without_grammar() {
    let line = "laufend /lfd./ [econ.] :: current";
    let row = row_text(&entry(line), 0, Side::German, false, &query("laufend"));
    let badge = row.badge.expect("the label is a badge");
    assert_eq!(badge.label, "econ.");
    assert_eq!(badge.scale, BadgeScale::Subject);
    assert_eq!(row.title, "laufend /lfd./");
}

#[test]
fn a_word_without_any_mark_has_no_badge() {
    let row = row_text(
        &entry("Haus :: house"),
        0,
        Side::German,
        false,
        &query("haus"),
    );
    assert_eq!(row.badge, None);
}

#[test]
fn a_comment_stays_in_the_title_and_grammar_does_not() {
    let row = row_text(
        &entry("laufen {vi} (Software) :: to run (of software)"),
        0,
        Side::German,
        false,
        &query("laufen"),
    );
    assert_eq!(row.title, "laufen (Software)");
    assert_eq!(row.subtitle, "to run (of software)");
}

#[test]
fn a_phrase_hit_shows_the_matched_pair_with_the_word_marked_inside() {
    let row = row_text(&entry(LAUFEN), 5, Side::German, false, &query("bus"));
    assert_eq!(row.title, "zum Bus laufen");
    assert_eq!(marked(&row.title, &row.title_match), "Bus");
    assert_eq!(row.subtitle, "to run for the bus");
}

#[test]
fn the_match_is_marked_in_the_synonym_that_has_it() {
    let row = row_text(&entry(LAUFEN), 4, Side::German, false, &query("rennen"));
    assert_eq!(row.title, "zu laufen anfangen; zu rennen beginnen");
    assert_eq!(marked(&row.title, &row.title_match), "rennen");
    let row = row_text(&entry(LAUFEN), 4, Side::German, false, &query("zu laufen"));
    assert_eq!(marked(&row.title, &row.title_match), "zu laufen");
}

#[test]
fn the_filtered_words_are_not_part_of_the_match() {
    let row = row_text(
        &entry("sich freuen {vr} :: to be glad"),
        0,
        Side::German,
        false,
        &query("freuen"),
    );
    assert_eq!(marked(&row.title, &row.title_match), "freuen");
    let row = row_text(
        &entry("sich freuen {vr} :: to be glad"),
        0,
        Side::German,
        false,
        &query("sich freuen"),
    );
    assert_eq!(marked(&row.title, &row.title_match), "freuen");
    let row = row_text(
        &entry("jdn./etw. abholen {vt} :: to collect sb./sth."),
        0,
        Side::English,
        false,
        &query("collect"),
    );
    assert_eq!(marked(&row.title, &row.title_match), "collect");
}

#[test]
fn the_match_maps_back_through_a_replaced_letter() {
    let row = row_text(
        &entry("Straße {f} :: street"),
        0,
        Side::German,
        false,
        &query("strasse"),
    );
    assert_eq!(marked(&row.title, &row.title_match), "Straße");
    let row = row_text(
        &entry("Käse {m} :: cheese"),
        0,
        Side::German,
        false,
        &query("kase"),
    );
    assert_eq!(marked(&row.title, &row.title_match), "Käse");
    let row = row_text(
        &entry("Käse {m} :: cheese"),
        0,
        Side::German,
        false,
        &query("ka"),
    );
    assert_eq!(marked(&row.title, &row.title_match), "Kä");
}

#[test]
fn the_second_lookup_marks_the_umlaut_the_variant_stands_for() {
    let q = query("mueller");
    let row = row_text(&entry("Müller {m} :: miller"), 0, Side::German, true, &q);
    assert_eq!(marked(&row.title, &row.title_match), "Müller");
    // Asked with the direct key, nothing in "Müller" matches.
    let row = row_text(&entry("Müller {m} :: miller"), 0, Side::German, false, &q);
    assert_eq!(row.title_match, None);
}

#[test]
fn an_alternative_spelling_shows_as_also_and_is_marked_there() {
    let row = row_text(
        &entry("Fighten {n} <Fiten> :: fights"),
        0,
        Side::German,
        false,
        &query("fiten"),
    );
    assert_eq!(row.title, "Fighten");
    assert_eq!(row.title_match, None);
    assert_eq!(row.subtitle, "fights · also: Fiten");
    assert_eq!(marked(&row.subtitle, &row.subtitle_match), "Fiten");
}

#[test]
fn an_abbreviation_is_part_of_the_title_and_is_marked() {
    let row = row_text(
        &entry("Qualitätsmanagement {n} /QM/ :: quality management /QM/"),
        0,
        Side::German,
        false,
        &query("qm"),
    );
    assert_eq!(row.title, "Qualitätsmanagement /QM/");
    assert_eq!(marked(&row.title, &row.title_match), "QM");
}

#[test]
fn a_part_that_does_not_exist_is_an_empty_row() {
    let row = row_text(
        &entry("Haus :: house"),
        5,
        Side::German,
        false,
        &query("haus"),
    );
    assert_eq!(row.title, "");
    assert_eq!(row.subtitle, "");
}

// =========================================================
// Badges
// =========================================================

#[test]
fn names_each_grammar_mark_of_the_file() {
    let cases = [
        ("n", "neuter", "neuter noun"),
        ("f", "feminine", "feminine noun"),
        ("m", "masculine", "masculine noun"),
        ("pl", "plural", "plural"),
        ("adj", "adj.", "adjective"),
        ("adv", "adv.", "adverb"),
        ("vt", "tr. verb", "transitive verb"),
        ("vi", "intr. verb", "intransitive verb"),
        ("v", "verb", "verb"),
        ("vr", "refl. verb", "reflexive verb"),
        ("prp", "prep.", "preposition"),
        ("conj", "conj.", "conjunction"),
        ("pron", "pron.", "pronoun"),
        ("interj", "interj.", "interjection"),
        ("num", "num.", "numeral"),
        ("art", "article", "article"),
    ];
    for (code, short, long) in cases {
        assert_eq!(grammar_names(code), Some((short, long)), "{code}");
    }
}

#[test]
fn an_unknown_grammar_mark_is_shown_as_written() {
    let row = row_text(
        &entry("Wort {m,f} :: word"),
        0,
        Side::German,
        false,
        &query("wort"),
    );
    let badge = row.badge.expect("the mark is a badge");
    assert_eq!((badge.label.as_str(), badge.long.as_str()), ("m,f", "m,f"));
}

#[test]
fn sorts_labels_into_registers_subjects_and_regions() {
    assert_eq!(label_badge("ugs.").scale, BadgeScale::Register);
    assert_eq!(label_badge("geh.").scale, BadgeScale::Register);
    assert_eq!(label_badge("coll.").scale, BadgeScale::Register);
    assert_eq!(label_badge("Br.").scale, BadgeScale::Neutral);
    assert_eq!(label_badge("Am.").scale, BadgeScale::Neutral);
    assert_eq!(label_badge("econ.").scale, BadgeScale::Subject);
    assert_eq!(label_badge("med.").scale, BadgeScale::Subject);
}

// =========================================================
// The detail
// =========================================================

#[test]
fn the_detail_has_the_headword_its_translation_and_the_marks() {
    let detail = detail_text(&entry(LAUFEN), 0, Side::German);
    assert_eq!(detail.headword, "laufen");
    assert_eq!(detail.translation, "to run");
    assert_eq!(detail.badges[0].long, "intransitive verb");
    assert_eq!(detail.irregular.as_deref(), Some("{ran; run}"));
}

#[test]
fn an_english_hit_has_the_english_headword_first() {
    let detail = detail_text(&entry(LAUFEN), 0, Side::English);
    assert_eq!(detail.headword, "to run");
    assert_eq!(detail.translation, "laufen");
}

#[test]
fn the_comments_of_both_headwords_are_listed_once() {
    let detail = detail_text(
        &entry("laufen {vi} (Software) :: to run (of software)"),
        0,
        Side::German,
    );
    assert_eq!(detail.comments, ["Software", "of software"]);
    let detail = detail_text(
        &entry("Hotel (Gebäude) :: hotel (Gebäude)"),
        0,
        Side::German,
    );
    assert_eq!(detail.comments, ["Gebäude"]);
}

#[test]
fn forms_come_first_then_phrases_then_examples() {
    let detail = detail_text(&entry(LAUFEN), 0, Side::German);
    let germans = |pairs: &[PairText]| {
        pairs
            .iter()
            .map(|pair| pair.german.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        germans(&detail.forms),
        ["laufend", "gelaufen", "er/sie läuft"]
    );
    assert_eq!(
        germans(&detail.phrases),
        ["zu laufen anfangen; zu rennen beginnen", "zum Bus laufen"]
    );
    assert_eq!(germans(&detail.examples), ["Er lief wie der Blitz."]);
    assert_eq!(detail.forms[0].english, "running");
    assert_eq!(detail.more, 0);
}

#[test]
fn a_phrase_after_a_phrase_stays_a_phrase_even_when_it_is_short() {
    let detail = detail_text(
        &entry("a | b | c d e f | g :: h | i | j k l m | n"),
        0,
        Side::German,
    );
    assert_eq!(detail.forms.len(), 1);
    assert_eq!(detail.phrases.len(), 2);
}

#[test]
fn the_matched_pair_is_marked() {
    let detail = detail_text(&entry(LAUFEN), 5, Side::German);
    let matched: Vec<&str> = detail
        .forms
        .iter()
        .chain(&detail.phrases)
        .chain(&detail.examples)
        .filter(|pair| pair.matched)
        .map(|pair| pair.german.as_str())
        .collect();
    assert_eq!(matched, ["zum Bus laufen"]);
}

#[test]
fn the_detail_leaves_out_pairs_past_the_cap_and_counts_them() {
    let german: Vec<String> = (0..60).map(|n| format!("Wort{n}")).collect();
    let english: Vec<String> = (0..60).map(|n| format!("word{n}")).collect();
    let line = format!("{} :: {}", german.join(" | "), english.join(" | "));
    let detail = detail_text(&entry(&line), 0, Side::German);
    let shown = detail.forms.len() + detail.phrases.len() + detail.examples.len();
    assert_eq!(shown, MAX_PAIRS);
    assert_eq!(detail.more, 59 - MAX_PAIRS);
}

#[test]
fn the_matched_pair_is_shown_even_past_the_cap() {
    let german: Vec<String> = (0..60).map(|n| format!("Wort{n}")).collect();
    let english: Vec<String> = (0..60).map(|n| format!("word{n}")).collect();
    let line = format!("{} :: {}", german.join(" | "), english.join(" | "));
    let detail = detail_text(&entry(&line), 55, Side::German);
    let matched = detail
        .forms
        .iter()
        .chain(&detail.phrases)
        .chain(&detail.examples)
        .any(|pair| pair.matched);
    assert!(matched);
    assert_eq!(detail.more, 59 - MAX_PAIRS - 1);
}

#[test]
fn a_part_without_text_on_both_sides_is_no_pair() {
    let detail = detail_text(&entry("a |  | b :: c |  | d"), 0, Side::German);
    assert_eq!(detail.forms.len() + detail.phrases.len(), 1);
}

// =========================================================
// What the actions copy
// =========================================================

#[test]
fn the_translation_is_the_first_synonym_of_the_other_side_with_its_to() {
    let texts = copy_texts(&entry(LAUFEN), 0, Side::German);
    assert_eq!(texts.translation, "to run");
    let texts = copy_texts(&entry(LAUFEN), 0, Side::English);
    assert_eq!(texts.translation, "laufen");
}

#[test]
fn the_translation_has_no_markup_and_only_the_first_synonym() {
    let line =
        "Schloss {n} (Schließmechanismus) [arch.]; Burg {f} :: lock (locking mechanism); castle";
    assert_eq!(
        copy_texts(&entry(line), 0, Side::German).translation,
        "lock"
    );
    assert_eq!(
        copy_texts(&entry(line), 0, Side::English).translation,
        "Schloss"
    );
}

#[test]
fn an_entry_with_the_same_word_on_both_sides_copies_that_word() {
    let texts = copy_texts(&entry("Hotel {n} :: hotel"), 0, Side::German);
    assert_eq!(texts.translation, "hotel");
}

#[test]
fn the_pair_is_german_equals_english_as_shown() {
    let texts = copy_texts(&entry(LAUFEN), 5, Side::English);
    assert_eq!(texts.pair, "zum Bus laufen = to run for the bus");
    let texts = copy_texts(
        &entry("laufen {vi} (Software) :: to run (of software)"),
        0,
        Side::German,
    );
    assert_eq!(texts.pair, "laufen (Software) = to run (of software)");
}

#[test]
fn a_part_that_does_not_exist_copies_nothing_but_the_separator() {
    let texts = copy_texts(&entry("Haus :: house"), 4, Side::German);
    assert_eq!(texts.translation, "");
}
