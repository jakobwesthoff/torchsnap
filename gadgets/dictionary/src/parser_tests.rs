// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Every line here is written for the test in Ding's format.

use super::*;

fn parsed(line: &str) -> ParsedLine {
    parse_line(line).expect("the line is well formed")
}

fn texts(part: &Part) -> Vec<&str> {
    part.synonyms
        .iter()
        .map(|synonym| synonym.text.as_str())
        .collect()
}

// =========================================================
// Line splitter
// =========================================================

fn drain(splitter: &mut LineSplitter) -> Vec<String> {
    std::iter::from_fn(|| splitter.next_line())
        .map(|line| line.expect("valid UTF-8"))
        .collect()
}

#[test]
fn splits_complete_lines() {
    let mut splitter = LineSplitter::new();
    splitter.feed(b"eins\nzwei\ndrei\n");
    assert_eq!(drain(&mut splitter), ["eins", "zwei", "drei"]);
    assert_eq!(splitter.finish(), None);
}

#[test]
fn carries_a_cut_line_into_the_next_chunk() {
    let mut splitter = LineSplitter::new();
    splitter.feed(b"eins\nzw");
    assert_eq!(drain(&mut splitter), ["eins"]);
    splitter.feed(b"ei\ndrei\n");
    assert_eq!(drain(&mut splitter), ["zwei", "drei"]);
}

#[test]
fn carries_a_chunk_cut_inside_a_multibyte_character() {
    let bytes = "Käse :: cheese\n".as_bytes();
    let cut = "Kä".len() - 1;
    let mut splitter = LineSplitter::new();
    splitter.feed(&bytes[..cut]);
    assert_eq!(drain(&mut splitter), Vec::<String>::new());
    splitter.feed(&bytes[cut..]);
    assert_eq!(drain(&mut splitter), ["Käse :: cheese"]);
}

#[test]
fn a_chunk_ending_exactly_on_a_newline_leaves_nothing_behind() {
    let mut splitter = LineSplitter::new();
    splitter.feed(b"eins\n");
    assert_eq!(drain(&mut splitter), ["eins"]);
    splitter.feed(b"zwei\n");
    assert_eq!(drain(&mut splitter), ["zwei"]);
    assert_eq!(splitter.finish(), None);
}

#[test]
fn the_last_line_without_a_newline_comes_from_finish() {
    let mut splitter = LineSplitter::new();
    splitter.feed(b"eins\nzwei");
    assert_eq!(drain(&mut splitter), ["eins"]);
    assert_eq!(splitter.finish().expect("a tail").expect("valid"), "zwei");
    assert_eq!(splitter.finish(), None);
}

#[test]
fn strips_a_carriage_return_before_the_newline() {
    let mut splitter = LineSplitter::new();
    splitter.feed(b"eins\r\nzwei\r\n");
    assert_eq!(drain(&mut splitter), ["eins", "zwei"]);
}

#[test]
fn an_empty_line_is_a_line() {
    let mut splitter = LineSplitter::new();
    splitter.feed(b"eins\n\nzwei\n");
    assert_eq!(drain(&mut splitter), ["eins", "", "zwei"]);
}

#[test]
fn a_line_of_invalid_utf8_is_an_error_and_the_next_line_still_comes() {
    let mut splitter = LineSplitter::new();
    splitter.feed(b"a\xFFb\ngut\n");
    assert_eq!(splitter.next_line(), Some(Err(InvalidUtf8)));
    assert_eq!(splitter.next_line(), Some(Ok("gut".to_owned())));
}

#[test]
fn a_chunk_of_one_byte_at_a_time_gives_the_same_lines() {
    let text = "Käse :: cheese\nBär :: bear\nletzte";
    let mut splitter = LineSplitter::new();
    let mut lines = Vec::new();
    for byte in text.as_bytes() {
        splitter.feed(&[*byte]);
        lines.extend(drain(&mut splitter));
    }
    lines.push(splitter.finish().expect("a tail").expect("valid"));
    assert_eq!(lines, ["Käse :: cheese", "Bär :: bear", "letzte"]);
}

#[test]
fn a_long_input_keeps_the_buffer_small() {
    let mut splitter = LineSplitter::new();
    for _ in 0..10_000 {
        splitter.feed(b"a line of moderate length :: a line\n");
        assert!(splitter.next_line().is_some());
    }
    assert!(splitter.buffered() < 100, "{}", splitter.buffered());
}

// =========================================================
// Header
// =========================================================

#[test]
fn reads_the_header_fields() {
    let mut header = Header::default();
    for line in [
        "# Version: devel 2026-12-03",
        "# Copyright (c) Someone <someone@example.org>, 1995 - 2026",
        "# License: GPL Version 2 or later; GNU General Public License",
        "# URL: https://example.org/",
        "# Stats: 414846 entries (205088 main + 209758 additional, 1067859 1:1 translations)",
    ] {
        assert!(header.absorb(line), "{line}");
    }
    assert_eq!(header.version.as_deref(), Some("devel 2026-12-03"));
    assert_eq!(
        header.license.as_deref(),
        Some("GPL Version 2 or later; GNU General Public License")
    );
    assert_eq!(
        header.stats,
        Some(Stats {
            entries: 414_846,
            main: 205_088
        })
    );
}

#[test]
fn an_entry_line_is_not_a_header_line() {
    let mut header = Header::default();
    assert!(!header.absorb("Haus {n} :: house"));
    assert!(!header.absorb(""));
    assert_eq!(header, Header::default());
}

#[test]
fn a_stats_line_that_does_not_parse_leaves_the_stats_unset() {
    let mut header = Header::default();
    assert!(header.absorb("# Stats: many entries"));
    assert!(header.absorb("# Stats: 12 entries (nothing)"));
    assert_eq!(header.stats, None);
}

#[test]
fn an_unknown_comment_line_is_a_header_line_without_effect() {
    let mut header = Header::default();
    assert!(header.absorb("# Anything else"));
    assert_eq!(header, Header::default());
}

// =========================================================
// Sides and parts
// =========================================================

#[test]
fn splits_a_line_into_two_sides_of_one_part() {
    let line = parsed("Haus {n} :: house");
    assert_eq!(line.german.len(), 1);
    assert_eq!(line.english.len(), 1);
    assert_eq!(texts(&line.german[0]), ["Haus {n}"]);
    assert_eq!(texts(&line.english[0]), ["house"]);
}

#[test]
fn splits_parts_at_a_bar_with_spaces() {
    let line = parsed("Haus {n} | Häuser {pl} | Haus der Kunst :: house | houses | House of Art");
    assert_eq!(line.german.len(), 3);
    assert_eq!(line.english.len(), 3);
    assert_eq!(texts(&line.german[1]), ["Häuser {pl}"]);
    assert_eq!(texts(&line.english[2]), ["House of Art"]);
}

#[test]
fn a_bar_without_spaces_is_text() {
    let line = parsed("a|b :: c|d");
    assert_eq!(line.german.len(), 1);
    assert_eq!(texts(&line.german[0]), ["a|b"]);
}

#[test]
fn splits_synonyms_at_a_semicolon() {
    let line = parsed("Schloss {n}; Burg {f} :: castle; fortress");
    assert_eq!(texts(&line.german[0]), ["Schloss {n}", "Burg {f}"]);
    assert_eq!(texts(&line.english[0]), ["castle", "fortress"]);
}

#[test]
fn a_semicolon_inside_braces_does_not_split() {
    let line = parsed("laufen {vi} :: to run {ran; run}");
    assert_eq!(texts(&line.english[0]), ["to run {ran; run}"]);
    assert_eq!(line.english[0].synonyms[0].grammar, ["ran; run"]);
}

#[test]
fn a_semicolon_inside_nested_brackets_does_not_split() {
    let line = parsed("x :: a ([b; c]) d; e");
    assert_eq!(texts(&line.english[0]), ["a ([b; c]) d", "e"]);
}

#[test]
fn a_bar_inside_brackets_does_not_split() {
    let line = parsed("x :: a (b | c) d");
    assert_eq!(line.english.len(), 1);
}

#[test]
fn trims_and_collapses_inner_whitespace() {
    let line = parsed("  Haus   {n} ;   Heim  :: house  ;  home ");
    assert_eq!(texts(&line.german[0]), ["Haus {n}", "Heim"]);
    assert_eq!(texts(&line.english[0]), ["house", "home"]);
}

#[test]
fn skips_empty_synonyms() {
    let line = parsed("a;; b ; :: c");
    assert_eq!(texts(&line.german[0]), ["a", "b"]);
}

#[test]
fn a_part_without_any_text_stays_a_part() {
    let line = parsed("a |  | b :: c | d | e");
    assert_eq!(line.german.len(), 3);
    assert!(line.german[1].synonyms.is_empty());
}

#[test]
fn a_side_that_starts_with_a_bar_starts_with_an_empty_part() {
    let line = parsed("a | b ::  | c");
    assert_eq!(line.german.len(), 2);
    assert_eq!(line.english.len(), 2);
    assert!(line.english[0].synonyms.is_empty());
    assert_eq!(texts(&line.english[1]), ["c"]);
}

#[test]
fn a_side_that_ends_with_a_bar_ends_with_an_empty_part() {
    let line = parsed("a | :: b | ");
    assert_eq!(line.german.len(), 2);
    assert_eq!(line.english.len(), 2);
    assert!(line.german[1].synonyms.is_empty());
}

#[test]
fn a_lone_bar_inside_a_word_is_text() {
    let line = parsed("a|b | c|d :: x | y");
    assert_eq!(texts(&line.german[1]), ["c|d"]);
}

#[test]
fn a_carriage_return_inside_a_line_is_whitespace() {
    let line = parsed("a\tb :: c");
    assert_eq!(texts(&line.german[0]), ["a b"]);
}

// =========================================================
// Markup
// =========================================================

#[test]
fn extracts_grammar_labels_and_comments() {
    let line = parsed("Schloss {n} (Schließmechanismus) [arch.] :: lock (locking mechanism) [Br.]");
    let german = &line.german[0].synonyms[0];
    assert_eq!(german.grammar, ["n"]);
    assert_eq!(german.comments, ["Schließmechanismus"]);
    assert_eq!(german.labels, ["arch."]);
    assert_eq!(german.plain, "Schloss");
    assert_eq!(german.text, "Schloss {n} (Schließmechanismus) [arch.]");
    let english = &line.english[0].synonyms[0];
    assert_eq!(english.plain, "lock");
    assert_eq!(english.labels, ["Br."]);
}

#[test]
fn the_shown_text_keeps_comments_and_abbreviations_and_drops_the_rest() {
    let line = parsed("Schloss {n} (Schließmechanismus) [arch.] <Schlos> /Schl./ :: x");
    let synonym = &line.german[0].synonyms[0];
    assert_eq!(synonym.shown, "Schloss (Schließmechanismus) /Schl./");
    assert_eq!(synonym.plain, "Schloss");
}

#[test]
fn the_shown_text_of_a_plain_synonym_is_the_synonym() {
    let line = parsed("zum Bus laufen :: to run for the bus");
    assert_eq!(line.german[0].synonyms[0].shown, "zum Bus laufen");
}

#[test]
fn markup_in_the_middle_leaves_the_words_around_it() {
    let line = parsed("zum (Bus) laufen :: x");
    assert_eq!(line.german[0].synonyms[0].plain, "zum laufen");
}

#[test]
fn nested_brackets_belong_to_the_outer_markup() {
    let line = parsed("x ([y] z) {m[a]} :: q");
    let synonym = &line.german[0].synonyms[0];
    assert_eq!(synonym.comments, ["[y] z"]);
    assert_eq!(synonym.grammar, ["m[a]"]);
    assert!(synonym.labels.is_empty());
    assert_eq!(synonym.plain, "x");
}

#[test]
fn extracts_alternative_spellings() {
    let line = parsed("Fighten {n} <Fighten> :: x <ycleped, yclept> <mini states>");
    assert_eq!(line.german[0].synonyms[0].alternatives, ["Fighten"]);
    assert_eq!(line.german[0].synonyms[0].plain, "Fighten");
    assert_eq!(
        line.english[0].synonyms[0].alternatives,
        ["ycleped", "yclept", "mini states"]
    );
    assert_eq!(line.english[0].synonyms[0].plain, "x");
}

#[test]
fn extracts_abbreviations() {
    let line = parsed("Qualitätsmanagement {n} /QM/ :: quality management /QM/ /TQM/");
    assert_eq!(line.german[0].synonyms[0].abbreviations, ["QM"]);
    assert_eq!(line.german[0].synonyms[0].plain, "Qualitätsmanagement");
    assert_eq!(line.english[0].synonyms[0].abbreviations, ["QM", "TQM"]);
}

#[test]
fn closing_punctuation_may_follow_an_abbreviation() {
    let line = parsed("a /QM/; b /ISO/, c /X/. d (e /Y/) :: x");
    let synonyms = &line.german[0].synonyms;
    assert_eq!(synonyms[0].abbreviations, ["QM"]);
    assert_eq!(synonyms[1].abbreviations, ["ISO", "X"]);
    assert_eq!(synonyms[0].plain, "a");
}

#[test]
fn an_abbreviation_followed_by_other_text_is_text() {
    let line = parsed("a /QM/x b :: c");
    assert!(line.german[0].synonyms[0].abbreviations.is_empty());
}

#[test]
fn an_abbreviation_inside_a_comment_belongs_to_the_comment() {
    let line = parsed("a (siehe /QM/) :: c");
    let synonym = &line.german[0].synonyms[0];
    assert!(synonym.abbreviations.is_empty());
    assert_eq!(synonym.comments, ["siehe /QM/"]);
}

#[test]
fn an_abbreviation_may_hold_slashes_and_symbols() {
    let line = parsed("Adresse /c/o/ | Antwort /n/a/ :: x /:-)/ | y /a/c/");
    assert_eq!(line.german[0].synonyms[0].abbreviations, ["c/o"]);
    assert_eq!(line.german[1].synonyms[0].abbreviations, ["n/a"]);
    assert_eq!(line.english[0].synonyms[0].abbreviations, [":-)"]);
    assert_eq!(line.english[1].synonyms[0].abbreviations, ["a/c"]);
}

#[test]
fn an_abbreviation_that_is_a_bracket_does_not_open_markup() {
    let line = parsed(
        "öffnende runde Klammer /(/ | schließende runde Klammer /)/ :: opening round bracket /(/ | closing round bracket /)/",
    );
    assert_eq!(line.german.len(), 2);
    assert_eq!(line.german[0].synonyms[0].abbreviations, ["("]);
    assert_eq!(line.german[0].synonyms[0].plain, "öffnende runde Klammer");
    assert_eq!(line.german[1].synonyms[0].abbreviations, [")"]);
}

#[test]
fn an_abbreviation_of_angle_brackets_does_not_open_markup() {
    let line = parsed("Winkel /</ | Spitze />/ :: angle bracket /</ | tip />/");
    assert_eq!(line.german.len(), 2);
    assert_eq!(line.german[0].synonyms[0].abbreviations, ["<"]);
    assert_eq!(line.german[1].synonyms[0].abbreviations, [">"]);
}

#[test]
fn a_slash_without_a_space_before_it_is_text() {
    let line = parsed("und/oder | Regions/CoR/ :: and/or | a/b");
    assert_eq!(texts(&line.german[0]), ["und/oder"]);
    assert!(line.german[0].synonyms[0].abbreviations.is_empty());
    assert_eq!(texts(&line.german[1]), ["Regions/CoR/"]);
    assert!(line.german[1].synonyms[0].abbreviations.is_empty());
}

#[test]
fn a_spaced_slash_is_text() {
    let line = parsed("ein Auto / Pferd :: a car / horse");
    assert_eq!(line.german[0].synonyms[0].plain, "ein Auto / Pferd");
    assert!(line.german[0].synonyms[0].abbreviations.is_empty());
}

#[test]
fn a_slash_that_is_never_closed_is_text() {
    let line = parsed("und /oder weiter :: and /or more");
    assert_eq!(line.german[0].synonyms[0].plain, "und /oder weiter");
    assert!(line.german[0].synonyms[0].abbreviations.is_empty());
}

#[test]
fn a_lone_slash_pair_has_no_abbreviation_inside() {
    let line = parsed("a // b :: c");
    assert!(line.german[0].synonyms[0].abbreviations.is_empty());
}

// =========================================================
// Literal brackets
// =========================================================

#[test]
fn an_opening_bracket_without_its_closer_is_text() {
    let line = parsed("Klammer (offen | zu :: bracket (open | closed");
    assert_eq!(line.german.len(), 2);
    assert_eq!(texts(&line.german[0]), ["Klammer (offen"]);
    assert_eq!(line.german[0].synonyms[0].plain, "Klammer (offen");
    assert!(line.german[0].synonyms[0].comments.is_empty());
}

#[test]
fn a_closing_bracket_without_its_opener_is_text() {
    let line = parsed("a) b ] c } :: d");
    assert_eq!(line.german[0].synonyms[0].plain, "a) b ] c }");
}

#[test]
fn a_less_than_sign_before_a_space_or_digit_is_text() {
    let line = parsed("Stärke (Stärke < 0,25 mm) | x <5 > y :: strength (strength < 0.25 mm) | z");
    assert_eq!(line.german.len(), 2);
    assert_eq!(line.german[0].synonyms[0].comments, ["Stärke < 0,25 mm"]);
    assert_eq!(line.german[1].synonyms[0].plain, "x <5 > y");
    assert!(line.german[1].synonyms[0].alternatives.is_empty());
}

#[test]
fn a_mismatched_closer_does_not_close_an_outer_bracket() {
    let line = parsed("a [b (c] d) :: x");
    assert_eq!(line.german[0].synonyms[0].labels, ["b (c"]);
}

#[test]
fn a_bracket_never_makes_a_line_malformed() {
    for line in ["( :: )", "{ :: [", "a ((( :: b )))", "< :: >"] {
        assert!(parse_line(line).is_ok(), "{line}");
    }
}

// =========================================================
// Malformed lines
// =========================================================

#[test]
fn a_line_without_the_separator_is_malformed() {
    assert_eq!(parse_line("Haus {n}"), Err(LineError::SeparatorCount(0)));
    assert_eq!(parse_line("Haus::house"), Err(LineError::SeparatorCount(0)));
}

#[test]
fn a_line_with_two_separators_is_malformed() {
    assert_eq!(parse_line("a :: b :: c"), Err(LineError::SeparatorCount(2)));
}

#[test]
fn unequal_part_counts_are_malformed() {
    assert_eq!(
        parse_line("a | b :: c"),
        Err(LineError::PartCounts {
            german: 2,
            english: 1
        })
    );
}

#[test]
fn a_side_without_text_is_a_part_of_no_synonyms() {
    let line = parsed(" :: x");
    assert_eq!(line.german.len(), 1);
    assert!(line.german[0].synonyms.is_empty());
}

// =========================================================
// Long and large input
// =========================================================

#[test]
fn parses_a_headword_of_three_hundred_characters() {
    let headword = "w".repeat(300);
    let line = parsed(&format!("{headword} {{n}} :: {headword}"));
    assert_eq!(line.german[0].synonyms[0].plain, headword);
}

#[test]
fn parses_a_line_of_a_hundred_parts() {
    let german: Vec<String> = (0..100).map(|n| format!("wort{n}")).collect();
    let english: Vec<String> = (0..100).map(|n| format!("word{n}")).collect();
    let line = parsed(&format!(
        "{} :: {}",
        german.join(" | "),
        english.join(" | ")
    ));
    assert_eq!(line.german.len(), 100);
    assert_eq!(line.english[99].synonyms[0].plain, "word99");
}

#[test]
fn counts_the_parts_of_a_line() {
    let line = parsed("a | b | c :: d | e | f");
    assert_eq!(line.part_count(), 3);
}
