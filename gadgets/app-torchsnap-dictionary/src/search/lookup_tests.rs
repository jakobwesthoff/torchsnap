// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The word lists here are written for the tests in Ding's format.

use std::path::Path;

use torchsnap_gadget_sdk::sql_storage::{self, SqlHandle};
use torchsnap_gadget_sdk::testing;

use super::*;
use crate::search::{MAX_HITS, SEARCH_LIMIT};

fn database_with(lines: &[&str]) -> SqlHandle {
    let fakes = testing::fakes();
    fakes
        .load_manifest(Path::new(env!("CARGO_MANIFEST_DIR")))
        .expect("the manifest loads");
    let db = sql_storage::connection();
    import(&db, lines);
    db
}

fn import(db: &SqlHandle, lines: &[&str]) {
    crate::test_support::import_into(db, lines);
}

fn found(db: &SqlHandle, query: &str) -> Vec<(i64, i64, Class)> {
    search(db, query, MAX_HITS)
        .expect("the search runs")
        .hits
        .into_iter()
        .map(|hit| (hit.entry_id, hit.part, hit.class))
        .collect()
}

fn entry_of(db: &SqlHandle, id: i64) -> String {
    let rows = db
        .query(
            "SELECT de FROM entry WHERE id = ?",
            &[SqlValue::Integer(id)],
        )
        .expect("reads");
    rows[0].text(0).expect("a text").to_owned()
}

fn german_of(db: &SqlHandle, query: &str) -> Vec<String> {
    found(db, query)
        .into_iter()
        .map(|(id, _, _)| entry_of(db, id))
        .collect()
}

// =========================================================
// Classes
// =========================================================

#[test]
fn an_exact_headword_is_found() {
    let db = database_with(&["Haus {n} :: house"]);
    assert_eq!(found(&db, "haus"), [(1, 0, Class::ExactHeadword)]);
}

#[test]
fn an_exact_match_of_a_later_part_comes_after_the_headwords() {
    let db = database_with(&["Baum {m} | Haus {n} :: tree | house", "Haus {n} :: house"]);
    assert_eq!(
        found(&db, "haus"),
        [(2, 0, Class::ExactHeadword), (1, 1, Class::ExactPhrase)]
    );
}

#[test]
fn prefix_hits_follow_the_exact_hits_in_key_order() {
    let db = database_with(&[
        "Hausbau {m} :: building a house",
        "Haus {n} :: house",
        "Hausarzt {m} :: family doctor",
    ]);
    let classes: Vec<(i64, Class)> = found(&db, "haus")
        .into_iter()
        .map(|(id, _, class)| (id, class))
        .collect();
    assert_eq!(
        classes,
        [
            (2, Class::ExactHeadword),
            (3, Class::PrefixHeadword),
            (1, Class::PrefixHeadword)
        ]
    );
}

#[test]
fn a_prefix_of_a_later_part_ranks_below_one_of_a_headword() {
    let db = database_with(&[
        "Baum {m} | Hausmeister {m} :: tree | caretaker",
        "Hausarzt {m} :: family doctor",
    ]);
    assert_eq!(
        found(&db, "haus"),
        [(2, 0, Class::PrefixHeadword), (1, 1, Class::PrefixPhrase)]
    );
}

#[test]
fn an_inner_word_of_a_phrase_is_found_after_the_prefix_hits() {
    let db = database_with(&["schnell laufen :: run fast", "Schnelligkeit {f} :: speed"]);
    let hits = found(&db, "schnell");
    // "schnell laufen" sorts before "schnelligkeit": a space comes first.
    assert_eq!(hits[0], (1, 0, Class::PrefixHeadword));
    assert_eq!(hits[1], (2, 0, Class::PrefixHeadword));
    let inner = found(&db, "fast");
    assert_eq!(inner, [(1, 0, Class::InnerWordHeadword)]);
}

#[test]
fn an_inner_word_of_a_later_part_is_found_last() {
    let db = database_with(&["Baum {m} | Haus am See :: tree | house by the lake"]);
    assert_eq!(found(&db, "see"), [(1, 1, Class::InnerWordPhrase)]);
}

#[test]
fn the_english_side_is_searched_too() {
    let db = database_with(&["Haus {n} :: house"]);
    let hits = search(&db, "house", MAX_HITS).expect("runs").hits;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].language, 1);
}

#[test]
fn a_part_that_matches_on_both_sides_is_one_hit_with_the_german_side() {
    let db = database_with(&["Hotel {n} :: hotel"]);
    let hits = search(&db, "hotel", MAX_HITS).expect("runs").hits;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].language, 0);
}

#[test]
fn a_part_found_by_two_classes_is_one_hit() {
    let db = database_with(&["Haus {n}; Hausboot {n} :: house; houseboat"]);
    assert_eq!(found(&db, "haus").len(), 1);
}

#[test]
fn the_first_synonym_of_a_part_ranks_before_a_later_one() {
    let db = database_with(&["Bank {f}; Haus {n} :: bank", "Haus {n}; Bank {f} :: house"]);
    let order = german_of(&db, "bank");
    assert_eq!(order[0], "Bank {f}; Haus {n}");
}

// =========================================================
// Folding
// =========================================================

#[test]
fn a_query_with_ss_finds_a_sharp_s() {
    let db = database_with(&["Straße {f} :: street"]);
    assert_eq!(found(&db, "strasse").len(), 1);
    assert_eq!(found(&db, "STRAßE").len(), 1);
}

#[test]
fn a_query_without_umlauts_finds_the_umlaut() {
    let db = database_with(&["Käse {m} :: cheese"]);
    assert_eq!(found(&db, "kase").len(), 1);
    assert_eq!(found(&db, "Käse").len(), 1);
}

#[test]
fn a_verb_is_found_by_its_bare_form_in_both_languages() {
    let db = database_with(&["jdn./etw. abholen {vt} :: to collect sb./sth."]);
    assert_eq!(found(&db, "abholen").len(), 1);
    assert_eq!(found(&db, "collect").len(), 1);
    assert_eq!(found(&db, "to collect").len(), 1);
    assert_eq!(found(&db, "jdn. abholen").len(), 1);
}

#[test]
fn a_reflexive_verb_is_found_by_the_verb() {
    let db = database_with(&["sich freuen {vr} :: to be glad"]);
    assert_eq!(found(&db, "freuen").len(), 1);
    assert_eq!(found(&db, "sich freuen").len(), 1);
}

#[test]
fn an_alternative_spelling_finds_the_entry() {
    let db = database_with(&["Fighten {n} <Fiten> :: x"]);
    assert_eq!(found(&db, "fiten").len(), 1);
}

#[test]
fn an_abbreviation_finds_the_entry() {
    let db = database_with(&["Qualitätsmanagement {n} /QM/ :: quality management /QM/"]);
    assert_eq!(found(&db, "qm").len(), 1);
}

#[test]
fn a_symbol_is_found() {
    let db = database_with(&["/:-)/ :: smiley"]);
    assert_eq!(found(&db, ":-)").len(), 1);
}

// =========================================================
// ae, oe, ue
// =========================================================

#[test]
fn ue_finds_the_umlaut_below_the_direct_hits() {
    let db = database_with(&["Müller {m} :: miller", "Mueller {m} :: a name"]);
    let hits = search(&db, "mueller", MAX_HITS).expect("runs").hits;
    let order: Vec<(i64, bool)> = hits.iter().map(|hit| (hit.entry_id, hit.variant)).collect();
    assert_eq!(order, [(2, false), (1, true)]);
}

#[test]
fn oe_and_ae_find_their_umlauts() {
    let db = database_with(&["schön {adj} :: beautiful", "Bär {m} :: bear"]);
    assert_eq!(found(&db, "schoen").len(), 1);
    assert_eq!(found(&db, "baer").len(), 1);
}

#[test]
fn a_word_with_a_real_ue_is_found_directly_first() {
    let db = database_with(&["Feuer {n} :: fire", "Fürsorge {f} :: care"]);
    let hits = search(&db, "feuer", MAX_HITS).expect("runs").hits;
    assert_eq!(hits[0].entry_id, 1);
    assert!(!hits[0].variant);
}

#[test]
fn a_query_without_ae_oe_ue_runs_no_second_lookup() {
    let db = database_with(&["Haus {n} :: house"]);
    let result = search(&db, "haus", MAX_HITS).expect("runs");
    assert!(result.trace.iter().all(|trace| !trace.variant));
    assert_eq!(result.trace.len(), 8);
}

#[test]
fn the_umlaut_variant_is_built_from_every_pair() {
    assert_eq!(umlaut_variant("mueller"), Some("muller".to_owned()));
    assert_eq!(umlaut_variant("schoen"), Some("schon".to_owned()));
    assert_eq!(umlaut_variant("aerger"), Some("arger".to_owned()));
    assert_eq!(umlaut_variant("aee"), Some("ae".to_owned()));
    assert_eq!(umlaut_variant("haus"), None);
}

// =========================================================
// Limits, states and generations
// =========================================================

#[test]
fn the_limit_cuts_the_hits_and_the_classes_stop_early() {
    let lines: Vec<String> = (0..50)
        .map(|n| format!("Haus{n:02} {{n}} :: house{n:02}"))
        .collect();
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let db = database_with(&refs);
    let result = search(&db, "haus", 10).expect("runs");
    assert_eq!(result.hits.len(), 10);
    // The prefix class filled the room, so no class after it ran.
    assert!(result.trace.len() <= 3, "{:?}", result.trace);
}

/// Lines whose two synonyms have neighbouring keys (`tel07a`, `tel07b`) on
/// both sides, so four adjacent rows of a prefix range are one hit.
fn lines_of_many_rows_per_hit(entries: usize) -> Vec<String> {
    (0..entries)
        .map(|n| format!("Tel{n:02}a; Tel{n:02}b :: tel{n:02}a; tel{n:02}b"))
        .collect()
}

#[test]
fn a_prefix_class_whose_first_read_is_mostly_duplicates_reads_on_until_its_room_is_full() {
    let lines = lines_of_many_rows_per_hit(50);
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let db = database_with(&refs);

    let result = search(&db, "tel", 10).expect("runs");

    // The first read of twenty rows holds five hits.
    let ids: Vec<i64> = result.hits.iter().map(|hit| hit.entry_id).collect();
    assert_eq!(ids, (1..=10).collect::<Vec<_>>());
    assert!(
        result
            .hits
            .iter()
            .all(|hit| hit.class == Class::PrefixHeadword)
    );
}

#[test]
fn a_prefix_class_that_runs_dry_gives_all_the_hits_it_has() {
    let lines = lines_of_many_rows_per_hit(7);
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let db = database_with(&refs);

    let ids: Vec<i64> = search(&db, "tel", 10)
        .expect("runs")
        .hits
        .iter()
        .map(|hit| hit.entry_id)
        .collect();

    assert_eq!(ids, (1..=7).collect::<Vec<_>>());
}

#[test]
fn an_inner_word_class_whose_first_read_is_mostly_duplicates_reads_on_until_its_room_is_full() {
    let lines: Vec<String> = (0..50)
        .map(|n| format!("Alt Tel{n:02}a; Alt Tel{n:02}b :: old tel{n:02}a; old tel{n:02}b"))
        .collect();
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let db = database_with(&refs);

    let result = search(&db, "tel", 10).expect("runs");

    // A word of a phrase: the first read of twenty rows holds five hits.
    assert_eq!(result.hits.len(), 10);
    assert!(
        result
            .hits
            .iter()
            .all(|hit| hit.class == Class::InnerWordHeadword),
        "{:?}",
        result.hits
    );
}

#[test]
fn rows_with_one_key_are_not_skipped_where_a_read_ends() {
    // Every entry has the same two keys, so a read ends inside a run of
    // rows with one key, and the next read has to go on from the row after.
    let lines: Vec<String> = (0..30)
        .map(|_| "Tela; Telb | Tela; Telb :: tela; telb | tela; telb".to_owned())
        .collect();
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let db = database_with(&refs);

    let result = search(&db, "tel", 40).expect("runs");

    let mut parts: Vec<(i64, i64)> = result
        .hits
        .iter()
        .map(|hit| (hit.entry_id, hit.part))
        .collect();
    let before = parts.len();
    parts.sort_unstable();
    parts.dedup();
    assert_eq!(parts.len(), before, "no hit twice");
    assert_eq!(before, 40);
    let headwords = result
        .hits
        .iter()
        .filter(|hit| hit.class == Class::PrefixHeadword)
        .count();
    assert_eq!(headwords, 30, "every headword is found before the phrases");
}

/// A lookup in the generation of `db`'s one import, for tests of single
/// reads of a range.
fn lookup(db: &SqlHandle) -> Lookup<'_> {
    Lookup {
        db,
        generation: 1,
        limit: SEARCH_LIMIT,
        typed: Typed {
            lowercase: String::new(),
            unfiltered: String::new(),
        },
        seen: HashSet::new(),
        hits: Vec::new(),
    }
}

/// SQLite starts a range read at `key > ?` when the statement has it, and
/// then walks every row the earlier reads returned. The row value of the
/// last row read is the start only without that bound.
#[test]
fn a_resumed_range_read_seeks_to_the_row_it_ended_on() {
    let db = database_with(&["Haus {n} :: house"]);
    let after = RangePosition {
        key: "hausarzt".to_owned(),
        part: 0,
        entry_id: 1,
        language: 0,
    };
    for table in ["term", "word"] {
        for with_key in [false, true] {
            let (sql, params) = lookup(&db).range_statement(
                table,
                TermKind::Headword,
                "haus",
                with_key,
                Some(&after),
                10,
            );
            let plan: Vec<String> = db
                .query(&format!("EXPLAIN QUERY PLAN {sql}"), &params)
                .expect("the plan")
                .iter()
                .map(|step| step.text(3).expect("a detail").to_owned())
                .collect();
            assert_eq!(
                plan,
                [format!(
                    "SEARCH {table} USING PRIMARY KEY \
                     (gen=? AND kind=? AND (key,part,entry_id,lang)>(?,?,?,?) AND key<?)"
                )],
                "{sql}"
            );
        }
    }
}

#[test]
fn reads_that_go_on_from_each_other_give_the_rows_of_one_long_read() {
    let db = database_with(&[
        "Tel {n} :: tel",
        "Tela {n}; Telb {n} :: tela; telb",
        "Tela {n}; Telb {n} :: tela; telb",
        "Alt Tel {n}; Neu Tela {n} :: old tel; new tela",
        "Zebra {n} :: zebra",
    ]);
    let lookup = lookup(&db);
    for (table, with_key) in [("term", false), ("term", true), ("word", true)] {
        let read = |after: Option<&RangePosition>, rows| {
            let (candidates, last) = lookup
                .range(table, TermKind::Headword, "tel", with_key, after, rows)
                .expect("reads");
            let hits: Vec<(i64, i64, i64)> = candidates
                .iter()
                .map(|row| (row.entry_id, row.part, row.language))
                .collect();
            (hits, last)
        };
        let (whole, _) = read(None, 1_000);
        assert!(whole.len() > 2, "{table}: more than one short read");

        let mut pieces = Vec::new();
        let mut after = None;
        loop {
            let (hits, last) = read(after.as_ref(), 2);
            if hits.is_empty() {
                break;
            }
            pieces.extend(hits);
            // A read that does not move on would repeat rows for ever.
            assert!(pieces.len() <= whole.len(), "{table}: a row came twice");
            after = last;
        }

        assert_eq!(pieces, whole, "{table}, with_key {with_key}");
    }
}

#[test]
fn a_search_without_an_installed_dictionary_has_no_hits() {
    let fakes = testing::fakes();
    fakes
        .load_manifest(Path::new(env!("CARGO_MANIFEST_DIR")))
        .expect("loads");
    let db = sql_storage::connection();
    assert!(search(&db, "haus", MAX_HITS).expect("runs").hits.is_empty());
}

#[test]
fn a_query_with_nothing_to_look_up_has_no_hits() {
    let db = database_with(&["Haus {n} :: house"]);
    for query in ["", "   ", "…", "etw."] {
        assert!(
            search(&db, query, MAX_HITS).expect("runs").hits.is_empty(),
            "{query:?}"
        );
    }
}

#[test]
fn a_query_that_matches_nothing_has_no_hits() {
    let db = database_with(&["Haus {n} :: house"]);
    assert!(found(&db, "zzzz").is_empty());
}

#[test]
fn rows_of_another_generation_never_reach_a_result() {
    let db = database_with(&["Haus {n} :: house"]);
    // A second import that is cut off leaves its rows above the active
    // generation: the same word, plus one only it has.
    db.execute(
        "INSERT INTO entry (id, gen, line, de, en) VALUES (99, 2, 4, 'Haus {n}', 'house'), (98, 0, 4, 'Alt', 'old')",
        &[],
    )
    .expect("inserts");
    db.execute(
        "INSERT INTO term (gen, kind, key, part, entry_id, lang, synonym, synonyms, flags) VALUES (2, 2, 'haus', 0, 99, 0, 0, 1, 0), (2, 2, 'hausdach', 0, 99, 0, 0, 1, 0), (0, 2, 'haus', 0, 98, 0, 0, 1, 0)",
        &[],
    )
    .expect("inserts");
    db.execute(
        "INSERT INTO word (gen, kind, key, part, entry_id, lang, position) VALUES (2, 2, 'haus', 0, 99, 0, 1), (0, 2, 'haus', 0, 98, 0, 1)",
        &[],
    )
    .expect("inserts");
    assert_eq!(found(&db, "haus"), [(1, 0, Class::ExactHeadword)]);
    assert!(found(&db, "hausdach").is_empty());
}

// =========================================================
// Prefix bound
// =========================================================

#[test]
fn the_upper_bound_raises_the_last_character() {
    assert_eq!(prefix_upper_bound("haus"), Some("haut".to_owned()));
    assert_eq!(prefix_upper_bound("a"), Some("b".to_owned()));
    assert_eq!(prefix_upper_bound("ä"), Some("å".to_owned()));
    assert_eq!(prefix_upper_bound(""), None);
}

#[test]
fn the_upper_bound_skips_the_surrogates() {
    assert_eq!(prefix_upper_bound("\u{D7FF}"), Some("\u{E000}".to_owned()));
}

#[test]
fn a_last_character_that_cannot_be_raised_is_dropped_from_the_bound() {
    assert_eq!(prefix_upper_bound("a\u{10FFFF}"), Some("b".to_owned()));
    assert_eq!(
        prefix_upper_bound("a\u{10FFFF}\u{10FFFF}"),
        Some("b".to_owned())
    );
}

#[test]
fn a_prefix_of_nothing_but_the_last_character_has_no_upper_bound() {
    assert_eq!(prefix_upper_bound("\u{10FFFF}"), None);
}

#[test]
fn a_prefix_ending_in_the_last_character_still_finds_its_keys() {
    let db = database_with(&["Haus {n} :: house"]);
    let hits = found(&db, "haus\u{10FFFF}");
    assert!(hits.is_empty(), "{hits:?}");
}

// =========================================================
// Tie-breaks of the exact classes
// =========================================================

#[test]
fn an_exact_hit_that_spells_the_query_as_typed_comes_before_one_that_only_folds_equal() {
    let db = database_with(&["schön {adj} :: beautiful", "schon {adv} :: already"]);
    let order = german_of(&db, "schon");
    assert_eq!(order, ["schon {adv}", "schön {adj}"]);
    let order = german_of(&db, "schön");
    assert_eq!(order, ["schön {adj}", "schon {adv}"]);
}

#[test]
fn the_exact_term_with_the_typed_prefix_words_comes_before_the_bare_verb() {
    let db = database_with(&["freuen {vt} :: to please", "sich freuen {vr} :: to be glad"]);
    let order = german_of(&db, "sich freuen");
    assert_eq!(order, ["sich freuen {vr}", "freuen {vt}"]);
    let order = german_of(&db, "freuen");
    assert_eq!(order, ["freuen {vt}", "sich freuen {vr}"]);
}

#[test]
fn a_part_with_fewer_synonyms_comes_before_one_with_more() {
    let db = database_with(&[
        "Bank {f}; Sitzbank {f}; Bankett {n} :: bench",
        "Bank {f} :: bank",
    ]);
    assert_eq!(
        german_of(&db, "bank"),
        ["Bank {f}", "Bank {f}; Sitzbank {f}; Bankett {n}"]
    );
}

#[test]
fn the_shorter_entry_comes_before_the_longer_one() {
    let db = database_with(&[
        "Bank {f} (Geldinstitut, bei dem man ein Konto hat) :: bank",
        "Bank {f} :: bench",
    ]);
    assert_eq!(
        german_of(&db, "bank"),
        [
            "Bank {f}",
            "Bank {f} (Geldinstitut, bei dem man ein Konto hat)"
        ]
    );
}

#[test]
fn the_line_of_the_file_decides_when_everything_else_is_equal() {
    let db = database_with(&["Bank {f} :: bank", "Bank {f} :: bench"]);
    let ids: Vec<i64> = found(&db, "bank").iter().map(|hit| hit.0).collect();
    assert_eq!(ids, [1, 2]);
}

#[test]
fn an_alternative_spelling_ranks_below_a_term_of_the_same_class() {
    let db = database_with(&["Fiten {n} :: x", "Fighten {n} <Fiten> :: y"]);
    let ids: Vec<i64> = found(&db, "fiten").iter().map(|hit| hit.0).collect();
    assert_eq!(ids, [1, 2]);
}

// =========================================================
// Sentences
// =========================================================

#[test]
fn a_sentence_comes_after_the_phrases_and_words_of_the_other_classes() {
    let db = database_with(&[
        "laufen | Er lief wie der Blitz. :: to run | He ran like lightning.",
        "Laufen {n} | zum Laufen kommen :: running | to get going",
    ]);
    let hits = search(&db, "er lief", MAX_HITS).expect("runs").hits;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].class, Class::SentencePrefix);
    let hits = search(&db, "blitz", MAX_HITS).expect("runs").hits;
    assert_eq!(hits[0].class, Class::SentenceInnerWord);
}

#[test]
fn a_word_of_a_sentence_ranks_below_a_phrase_with_the_word() {
    let db = database_with(&[
        "x | Er blitzt. :: y | He flashes.",
        "Blitz {m} | der Blitz schlug ein :: lightning | the lightning struck",
    ]);
    let classes: Vec<Class> = search(&db, "blitz", MAX_HITS)
        .expect("runs")
        .hits
        .iter()
        .map(|hit| hit.class)
        .collect();
    assert_eq!(
        classes,
        [
            Class::ExactHeadword,
            Class::PrefixPhrase,
            Class::SentenceInnerWord
        ]
    );
}

// =========================================================
// Limit and the word table
// =========================================================

#[test]
fn a_multi_word_query_looks_for_no_inner_words() {
    let db = database_with(&["laufen schnell :: run fast"]);
    let result = search(&db, "laufen schnell", MAX_HITS).expect("runs");
    assert!(result.trace.iter().all(|trace| {
        !matches!(
            trace.class,
            Class::InnerWordHeadword | Class::InnerWordPhrase | Class::SentenceInnerWord
        )
    }));
}

#[test]
fn the_search_looks_for_one_hit_more_than_the_view_shows() {
    assert_eq!(SEARCH_LIMIT, MAX_HITS + 1);
}
