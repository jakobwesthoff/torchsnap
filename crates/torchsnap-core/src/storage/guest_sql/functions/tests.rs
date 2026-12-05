// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The replacements answer exactly as SQLite's own functions do. Each case
//! runs on a gadget's connection, where the replacement runs, and on a
//! host store, where SQLite's own function runs, and the two answers must
//! be the same, errors included.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::storage::{
    DatabaseLimits, GuestDatabase, GuestSqlError, SqlStorage, SqlValue, StatementBounds,
};

type Answer = Result<Vec<Vec<SqlValue>>, String>;

struct Both {
    _dir: tempfile::TempDir,
    gadget: GuestDatabase,
    host: SqlStorage,
}

impl Both {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("create temp dir");
        let migration = "CREATE TABLE unused (a);";
        let gadget = GuestDatabase::open(
            &dir.path().join("gadget.sqlite3"),
            vec![migration.to_owned()],
            bounds(),
            Arc::default(),
            DatabaseLimits::GADGET,
        )
        .expect("open the gadget's database");
        let host = SqlStorage::open(dir.path().join("host.sqlite3"), &[migration])
            .expect("open a host store");
        Self {
            _dir: dir,
            gadget,
            host,
        }
    }

    /// The answer of each side, the gadget's first: its rows, or the
    /// message SQLite gave.
    fn answers(&self, sql: &str, params: &[SqlValue]) -> [Answer; 2] {
        let gadget = self
            .gadget
            .query(sql.to_owned(), params.to_vec(), bounds())
            .map_err(|error| match error {
                GuestSqlError::Failed(error) => format!("{:#}", error.root_cause()),
                other => panic!("{sql}: {other:?}"),
            });
        let host = self
            .host
            .query_map(sql, params, |row| Ok(row.columns().to_vec()))
            .map_err(|error| format!("{:#}", error.root_cause()));
        [gadget, host]
    }

    fn assert_same(&self, sql: &str, params: &[SqlValue]) {
        let [gadget, host] = self.answers(sql, params);
        assert_eq!(gadget, host, "{sql} with {params:?}");
    }
}

fn bounds() -> StatementBounds {
    StatementBounds {
        deadline: Instant::now() + Duration::from_secs(30),
        max_result_bytes: crate::wasm::runtime::host::sql::MAX_RESULT_BYTES,
        abort: None,
    }
}

#[test]
fn instr_answers_as_sqlite_does() {
    let both = Both::new();
    for expr in [
        "instr('abc', 'b')",
        "instr('abc', '')",
        "instr('', 'a')",
        "instr('', '')",
        "instr(NULL, 'a')",
        "instr('a', NULL)",
        "instr(12345, 34)",
        "instr(1.5, '.')",
        "instr(x'616263', x'63')",
        "instr(x'616263', 'c')",
        "instr('abc', x'63')",
        "instr(x'', x'00')",
        "instr('héllo wörld', 'ö')",
        "instr('ab', 'abc')",
        "instr(x'0061620062', x'62')",
        "instr('a' || char(0) || 'b', 'b')",
        "instr(CAST(x'c3' AS TEXT) || 'b', 'b')",
        "instr(CAST(x'61c3a9c3' AS TEXT), CAST(x'a9' AS TEXT))",
    ] {
        both.assert_same(&format!("SELECT {expr}"), &[]);
    }
}

#[test]
fn replace_answers_as_sqlite_does() {
    let both = Both::new();
    for expr in [
        "replace('abcabc', 'b', 'XY')",
        "replace('abc', '', 'x')",
        "replace(NULL, 'a', 'b')",
        "replace('a', NULL, 'b')",
        "replace('a', 'a', NULL)",
        "replace(1.5, '.', ',')",
        "replace(12, 1, 3)",
        "replace(x'616263', 'b', 'z')",
        "typeof(replace(x'616263', 'b', 'z'))",
        "replace('aaa', 'aa', 'b')",
        "replace('héllo', 'é', 'e')",
        "replace('a' || char(0) || 'b', char(0), '-')",
        "replace('abc', char(0) || 'x', 'y')",
        "replace('abc', 'abcd', 'x')",
        "replace('ab', 'b', '')",
    ] {
        both.assert_same(&format!("SELECT {expr}"), &[]);
    }
}

#[test]
fn trim_answers_as_sqlite_does() {
    let both = Both::new();
    for expr in [
        "trim('xxaxx', 'x')",
        "ltrim('xxaxx', 'x')",
        "rtrim('xxaxx', 'x')",
        "trim('abc', '')",
        "trim(NULL, 'x')",
        "trim('x', NULL)",
        "trim('ééaé', 'é')",
        "trim('abba', 'ba')",
        "trim(12300, '0')",
        "trim(x'616161', 'a')",
        "typeof(trim(x'616161', 'b'))",
        "trim(CAST(x'c3a9c3' AS TEXT), CAST(x'c3' AS TEXT))",
        "trim(CAST(x'c3a961c3' AS TEXT), CAST(x'c3a9c3' AS TEXT))",
        "trim('aXbXa', 'ab')",
        "rtrim('a' || char(0), char(0))",
        "ltrim('xyx', 'x' || char(0) || 'y')",
        "trim('aaaa', 'a')",
    ] {
        both.assert_same(&format!("SELECT {expr}"), &[]);
    }
}

#[test]
fn like_and_glob_answer_as_sqlite_does() {
    let both = Both::new();
    for expr in [
        "'abc' LIKE 'a%'",
        "'ABC' LIKE 'a%'",
        "'é' LIKE 'É'",
        "'a_c' LIKE 'a\\_c' ESCAPE '\\'",
        "'abc' LIKE 'a\\_c' ESCAPE '\\'",
        "'a%c' LIKE 'a%%c' ESCAPE '%'",
        "'abc' LIKE 'a__' ESCAPE '_'",
        "'abc' LIKE 'ab' ESCAPE 'xy'",
        "'abc' LIKE 'abc\\' ESCAPE '\\'",
        "'abc' LIKE '%\\' ESCAPE '\\'",
        "NULL LIKE 'a'",
        "'a' LIKE NULL",
        "'a' LIKE 'a' ESCAPE NULL",
        "'aaa' LIKE '%a%a'",
        "'' LIKE '%'",
        "'a' LIKE '_'",
        "'' LIKE '_'",
        "'abc' LIKE '%_%'",
        "'ab' LIKE '%%b'",
        "123 LIKE '1%'",
        "x'616263' LIKE 'a%'",
        "'a' || char(0) || 'b' LIKE 'a'",
        "'xé' LIKE '%é'",
        "'abc' GLOB 'a*'",
        "'abc' GLOB 'A*'",
        "'b' GLOB '[a-c]'",
        "'d' GLOB '[^a-c]'",
        "']' GLOB '[]x]'",
        "'-' GLOB '[a-]'",
        "'abc' GLOB '*[c]'",
        "'abc' GLOB '*[x]'",
        "'abc' GLOB '?*c'",
        "'é' GLOB '?'",
        "'é' GLOB '[é]'",
        "'ab' GLOB '*'",
        "'a' GLOB '[a'",
        "'abc' GLOB '*?'",
        "'' GLOB '*?'",
        "'aXb' GLOB '*[A-Z]*'",
        "'b' GLOB '[c-a]'",
        "'x' GLOB '[^]'",
    ] {
        both.assert_same(&format!("SELECT {expr}"), &[]);
    }
}

#[test]
fn a_pattern_at_the_length_limit_runs_and_one_past_it_is_refused() {
    let both = Both::new();
    for length in [50_000, 50_001] {
        let pattern = SqlValue::Text("a".repeat(length));
        both.assert_same("SELECT 'a' LIKE ?", std::slice::from_ref(&pattern));
        both.assert_same("SELECT 'a' GLOB ?", &[pattern]);
    }
}

#[test]
fn a_replace_past_the_length_limit_is_refused_as_sqlite_refuses_it() {
    let both = Both::new();
    // 1 MB of `a`, each turned into 20 bytes: 20 MB, past 16 MiB.
    let sql = "SELECT length(replace(replace(hex(zeroblob(500000)), '0', 'a'), 'a', \
               '01234567890123456789'))";
    let [gadget, _] = both.answers(sql, &[]);
    let refused = gadget.expect_err("the result is past the length limit");
    assert!(refused.ends_with("string or blob too big"), "{refused}");
}

// =========================================================
// Random cases
// =========================================================

/// A fixed sequence of numbers, so a failure repeats.
struct Numbers(u64);

impl Numbers {
    fn next(&mut self) -> u64 {
        // The constants of Knuth's MMIX generator.
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }

    fn text(&mut self, alphabet: &[&str], longest: u64) -> String {
        let length = self.next() % (longest + 1);
        (0..length)
            .map(|_| alphabet[(self.next() % alphabet.len() as u64) as usize])
            .collect()
    }
}

#[test]
fn random_patterns_match_as_in_sqlite() {
    let both = Both::new();
    let mut numbers = Numbers(0x5eed);
    let pattern_alphabet = [
        "a", "b", "A", "%", "_", "\\", "é", "[", "]", "^", "-", "*", "?",
    ];
    let string_alphabet = ["a", "b", "A", "B", "é", "_", "%", "-", "]", "\\"];
    for _ in 0..4_000 {
        let pattern = SqlValue::Text(numbers.text(&pattern_alphabet, 8));
        let string = SqlValue::Text(numbers.text(&string_alphabet, 10));
        both.assert_same("SELECT like(?, ?)", &[pattern.clone(), string.clone()]);
        both.assert_same(
            "SELECT like(?, ?, '\\')",
            &[pattern.clone(), string.clone()],
        );
        both.assert_same("SELECT glob(?, ?)", &[pattern, string]);
    }
}

#[test]
fn random_searches_replacements_and_trims_answer_as_in_sqlite() {
    let both = Both::new();
    let mut numbers = Numbers(0xfeed);
    let alphabet = ["a", "b", "é", "\u{0}", "ab"];
    for _ in 0..3_000 {
        let x = SqlValue::Text(numbers.text(&alphabet, 10));
        let y = SqlValue::Text(numbers.text(&alphabet, 3));
        let z = SqlValue::Text(numbers.text(&alphabet, 3));
        both.assert_same("SELECT instr(?, ?)", &[x.clone(), y.clone()]);
        both.assert_same("SELECT replace(?, ?, ?)", &[x.clone(), y.clone(), z]);
        both.assert_same("SELECT trim(?, ?)", &[x.clone(), y.clone()]);
        both.assert_same("SELECT ltrim(?, ?)", &[x.clone(), y.clone()]);
        both.assert_same("SELECT rtrim(?, ?)", &[x, y]);
    }
}
