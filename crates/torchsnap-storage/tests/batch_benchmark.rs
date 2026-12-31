// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How fast a gadget's database takes rows by one `execute` per row, by
//! multi-row INSERTs and by `execute_batch`. It prints rows per second and
//! asserts nothing about them, so it is ignored by default: run it with
//! `cargo test -p torchsnap-storage --release --test batch_benchmark --
//! --ignored --nocapture`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use torchsnap_storage::{DatabaseLimits, GuestDatabase, SqlValue, StatementBounds};

fn bounds() -> StatementBounds {
    StatementBounds {
        deadline: Instant::now() + Duration::from_secs(60),
        max_result_bytes: 16 * 1024 * 1024,
        max_value_bytes: 16 * 1024 * 1024,
        abort: None,
    }
}

fn run(database: &GuestDatabase, sql: &str) {
    database
        .execute(sql.to_owned(), vec![], bounds())
        .expect("the statement runs");
}

#[test]
#[ignore = "a benchmark: prints rows per second and asserts nothing about them"]
fn batch_benchmark() {
    const ROWS: usize = 20_000;
    const MULTI: usize = 100;
    let pairs: Vec<(String, String)> = (0..ROWS)
        .map(|index| (format!("Haus {index}"), format!("house {index}")))
        .collect();
    let params = |pair: &(String, String)| {
        vec![
            SqlValue::from(pair.0.as_str()),
            SqlValue::from(pair.1.as_str()),
        ]
    };
    let fresh = || {
        let dir = tempfile::tempdir().expect("create temp dir");
        let database = GuestDatabase::open(
            &dir.path().join("storage.sqlite3"),
            vec!["CREATE TABLE words (term TEXT NOT NULL, translation TEXT NOT NULL);".to_owned()],
            bounds(),
            Arc::default(),
            DatabaseLimits::GADGET,
        )
        .expect("open the database");
        (dir, database)
    };
    let report = |way: &str, started: Instant| {
        let seconds = started.elapsed().as_secs_f64();
        println!(
            "{way}: {ROWS} rows in {seconds:.3} s, {:.0} rows/s",
            ROWS as f64 / seconds
        );
    };

    let (_dir, database) = fresh();
    let started = Instant::now();
    run(&database, "BEGIN");
    for pair in &pairs {
        database
            .execute(
                "INSERT INTO words (term, translation) VALUES (?, ?)".to_owned(),
                params(pair),
                bounds(),
            )
            .expect("insert");
    }
    run(&database, "COMMIT");
    report("one execute per row", started);
    assert_eq!(count_words(&database), ROWS as i64);

    let (_dir, database) = fresh();
    let started = Instant::now();
    run(&database, "BEGIN");
    for chunk in pairs.chunks(MULTI) {
        let marks = vec!["(?, ?)"; chunk.len()].join(", ");
        database
            .execute(
                format!("INSERT INTO words (term, translation) VALUES {marks}"),
                chunk.iter().flat_map(params).collect(),
                bounds(),
            )
            .expect("insert");
    }
    run(&database, "COMMIT");
    report("multi-row INSERT of 100 rows", started);
    assert_eq!(count_words(&database), ROWS as i64);

    let (_dir, database) = fresh();
    let rows: Vec<Vec<SqlValue>> = pairs.iter().map(params).collect();
    let started = Instant::now();
    database
        .execute_batch(
            "INSERT INTO words (term, translation) VALUES (?, ?)".to_owned(),
            rows,
            bounds(),
        )
        .expect("batch");
    report("one execute-batch", started);
    assert_eq!(count_words(&database), ROWS as i64);
}

fn count_words(database: &GuestDatabase) -> i64 {
    match database
        .query("SELECT count(*) FROM words".to_owned(), vec![], bounds())
        .expect("count")
        .as_slice()
    {
        [row] => match row.as_slice() {
            [SqlValue::Integer(count)] => *count,
            other => panic!("unexpected row {other:?}"),
        },
        other => panic!("unexpected rows {other:?}"),
    }
}
