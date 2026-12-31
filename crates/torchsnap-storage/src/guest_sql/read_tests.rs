// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `GuestDatabase::read`, the wait of a read that must not cost the gadget
//! its database.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use anyhow::Context as _;
use torchsnap_base::blob::ReadBounds;

use super::{ReadError, TransactionMode};
use crate::{DatabaseLimits, GuestDatabase, GuestSqlError, SqlValue, StatementBounds};

fn bounds_in(limit: Duration) -> StatementBounds {
    StatementBounds {
        deadline: Instant::now() + limit,
        max_result_bytes: torchsnap_gadget_ui::limits::MAX_SQL_RESULT_BYTES,
        max_value_bytes: torchsnap_gadget_ui::limits::MAX_SQL_VALUE_BYTES,
        abort: None,
    }
}

fn read_bounds_in(limit: Duration) -> ReadBounds {
    ReadBounds {
        deadline: Instant::now() + limit,
        abort: None,
    }
}

const LONG: Duration = Duration::from_secs(10);

fn open_in(dir: &tempfile::TempDir) -> GuestDatabase {
    GuestDatabase::open(
        &dir.path().join("storage.sqlite3"),
        vec!["CREATE TABLE items (name TEXT)".to_owned()],
        bounds_in(LONG),
        Arc::default(),
        DatabaseLimits::GADGET,
    )
    .expect("open the database")
}

fn items(database: &GuestDatabase) -> Vec<Vec<SqlValue>> {
    database
        .query("SELECT name FROM items".to_owned(), vec![], bounds_in(LONG))
        .expect("read the items")
}

/// Bounds whose caller gives the statement up after `wait`, as the deadline
/// passed all but `wait` of the grace ago.
fn given_up_in(wait: Duration) -> StatementBounds {
    StatementBounds {
        deadline: Instant::now() - (super::ABORT_GRACE - wait),
        ..bounds_in(LONG)
    }
}

/// A read whose job notes in `ran` that it ran.
fn noting_read(
    database: &GuestDatabase,
    bounds: &ReadBounds,
    ran: &Arc<AtomicBool>,
) -> Result<(), ReadError> {
    let ran = Arc::clone(ran);
    database.read(bounds, move |_conn, _bounds, _guest| {
        ran.store(true, Ordering::SeqCst);
        Ok(())
    })
}

#[test]
fn a_read_answers_with_what_its_job_gives() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);

    let answered = database.read(&read_bounds_in(LONG), |_conn, _bounds, _guest| Ok(7));
    let failed = database.read(
        &read_bounds_in(LONG),
        |conn, _bounds, _guest| -> anyhow::Result<()> {
            conn.execute_batch("SELECT nothing").context("read nothing")
        },
    );

    assert!(matches!(answered, Ok(7)), "{answered:?}");
    match failed {
        Err(ReadError::Failed(GuestSqlError::Failed(error))) => {
            assert!(format!("{error:#}").contains("read nothing"), "{error:#}");
        }
        other => panic!("not the job's failure: {other:?}"),
    }
}

#[test]
fn a_read_behind_a_held_worker_stops_and_the_database_goes_on() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let (release, held) = mpsc::channel();
    database.start_unwaited_held(held);
    let ran = Arc::new(AtomicBool::new(false));

    let answer = noting_read(&database, &read_bounds_in(Duration::from_millis(50)), &ran);
    release.send(()).expect("the job is held");

    assert!(matches!(answer, Err(ReadError::Stopped)), "{answer:?}");
    // The statement runs after the cut job, so the job had its turn.
    assert_eq!(items(&database), Vec::<Vec<SqlValue>>::new());
    assert!(!ran.load(Ordering::SeqCst), "nobody waits for the job");
}

#[test]
fn turning_the_gadget_off_ends_a_waiting_read() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let (_release, held) = mpsc::channel();
    database.start_unwaited_held(held);
    let abort = Arc::new(AtomicBool::new(false));
    let bounds = ReadBounds {
        abort: Some(Arc::clone(&abort)),
        ..read_bounds_in(Duration::from_secs(60))
    };
    let started = Instant::now();

    let answer = std::thread::scope(|scope| {
        scope.spawn(|| {
            // The read offers no moment to wait for. These 20 ms let it
            // start to wait before the gadget is turned off.
            std::thread::sleep(Duration::from_millis(20));
            abort.store(true, Ordering::SeqCst);
        });
        noting_read(&database, &bounds, &Arc::default())
    });

    assert!(matches!(answer, Err(ReadError::Stopped)), "{answer:?}");
    assert!(started.elapsed() < LONG, "{:?}", started.elapsed());
}

#[test]
fn a_read_past_its_deadline_sends_no_job() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let ran = Arc::new(AtomicBool::new(false));
    let past = ReadBounds {
        deadline: Instant::now(),
        abort: None,
    };

    let answer = noting_read(&database, &past, &ran);

    assert!(matches!(answer, Err(ReadError::Stopped)), "{answer:?}");
    items(&database);
    assert!(!ran.load(Ordering::SeqCst));
}

#[test]
fn a_failure_that_comes_once_the_bounds_ran_out_is_stopped() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let abort = Arc::new(AtomicBool::new(false));
    let bounds = ReadBounds {
        abort: Some(Arc::clone(&abort)),
        ..read_bounds_in(Duration::from_secs(60))
    };

    // The abort is set when the failure arrives, so the failure is what the
    // caller gets to judge.
    let answer = database.read(
        &bounds,
        move |_conn, _bounds, _guest| -> anyhow::Result<()> {
            abort.store(true, Ordering::SeqCst);
            anyhow::bail!("interrupted")
        },
    );

    assert!(matches!(answer, Err(ReadError::Stopped)), "{answer:?}");
}

#[test]
fn a_read_at_a_given_up_database_is_gone() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let (_release, held) = mpsc::channel();
    database
        .run_held(given_up_in(Duration::from_millis(100)), held)
        .expect_err("the held job is given up");

    let answer = noting_read(&database, &read_bounds_in(LONG), &Arc::default());

    assert!(matches!(answer, Err(ReadError::Gone)), "{answer:?}");
}

/// The read is queued before another caller gives the database up, which it
/// cannot learn from its answer: the worker never gets to its job.
#[test]
fn a_waiting_read_of_a_database_given_up_meanwhile_is_gone() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let (_release, held) = mpsc::channel();
    database.start_unwaited_held(held);
    let (_release_given_up, given_up) = mpsc::channel();

    let answer = std::thread::scope(|scope| {
        scope.spawn(|| {
            database
                .run_held(given_up_in(Duration::from_millis(100)), given_up)
                .expect_err("the held job is given up");
        });
        noting_read(
            &database,
            &read_bounds_in(Duration::from_secs(5)),
            &Arc::default(),
        )
    });

    assert!(matches!(answer, Err(ReadError::Gone)), "{answer:?}");
}

#[test]
fn a_read_whose_worker_ends_is_gone() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);

    let answer = database.read(
        &read_bounds_in(LONG),
        |_conn, _bounds, _guest| -> anyhow::Result<()> { panic!("a job fails in the host") },
    );
    let next = noting_read(&database, &read_bounds_in(LONG), &Arc::default());

    assert!(matches!(answer, Err(ReadError::Gone)), "{answer:?}");
    assert!(matches!(next, Err(ReadError::Gone)), "{next:?}");
}

/// A read that SQLite has no memory for rolls the gadget's transaction
/// back, and the gadget must learn of it as after a statement of its own. The
/// read is of a table: SQLite ends no transaction for a statement without one.
#[test]
fn a_rollback_by_sqlite_under_a_read_is_recorded() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let transaction = database
        .begin(TransactionMode::Immediate, bounds_in(LONG))
        .expect("begin");
    database
        .execute(
            "INSERT INTO items (name) VALUES ('a')".to_owned(),
            vec![],
            bounds_in(LONG),
        )
        .expect("insert");
    let held = database.leave_room(48 * 1024);

    let answer = database.read(&read_bounds_in(LONG), |conn, _bounds, _guest| {
        conn.query_row(
            "SELECT length(hex(zeroblob(1000000))) FROM items",
            [],
            |row| row.get::<_, i64>(0),
        )
        .context("read more than the memory holds")
    });
    database.give_back(held);
    let next = database.query("SELECT 1".to_owned(), vec![], bounds_in(LONG));

    assert!(
        matches!(
            answer,
            Err(ReadError::Failed(GuestSqlError::OutOfMemory { .. }))
        ),
        "{answer:?}"
    );
    assert!(next.is_err(), "{next:?}");
    let commit = database
        .commit(transaction, bounds_in(LONG))
        .expect_err("nothing to commit");
    assert!(
        commit.to_string().contains("nothing was committed"),
        "{commit}"
    );
}
