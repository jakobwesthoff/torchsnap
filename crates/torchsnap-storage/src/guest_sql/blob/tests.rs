// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use torchsnap_base::blob::{Blob, BlobError, MemoryBlob, ReadBounds, read_all};
use torchsnap_gadget_sql::failure::{SqlFailure, classify};

use super::PutBlobError;
use crate::{
    DatabaseLimits, GuestDatabase, GuestSqlError, ReadError, SqlValue, StatementBounds,
    TransactionId, TransactionMode,
};

const MIB: usize = 1024 * 1024;

const LONG: Duration = Duration::from_secs(20);

fn bounds_in(limit: Duration) -> StatementBounds {
    StatementBounds {
        deadline: Instant::now() + limit,
        max_result_bytes: torchsnap_gadget_ui::limits::MAX_SQL_RESULT_BYTES,
        max_value_bytes: torchsnap_gadget_ui::limits::MAX_SQL_VALUE_BYTES,
        abort: None,
    }
}

fn bounds() -> StatementBounds {
    bounds_in(LONG)
}

fn read_bounds() -> ReadBounds {
    ReadBounds::from(&bounds())
}

fn path_in(dir: &tempfile::TempDir) -> std::path::PathBuf {
    dir.path().join("storage.sqlite3")
}

fn open_with(dir: &tempfile::TempDir, limits: DatabaseLimits) -> Arc<GuestDatabase> {
    let database = GuestDatabase::open(
        &path_in(dir),
        vec!["CREATE TABLE items (name TEXT UNIQUE)".to_owned()],
        bounds(),
        Arc::default(),
        limits,
    )
    .expect("open the database");
    Arc::new(database)
}

fn open_in(dir: &tempfile::TempDir) -> Arc<GuestDatabase> {
    open_with(dir, DatabaseLimits::GADGET)
}

/// Bounds whose caller gives the statement up after `wait`, as the deadline
/// passed all but `wait` of the grace ago.
fn given_up_in(wait: Duration) -> StatementBounds {
    StatementBounds {
        deadline: Instant::now() - (super::super::ABORT_GRACE - wait),
        ..bounds()
    }
}

/// Limits under which the first chunk of a blob fits and the second does not.
const SMALL: DatabaseLimits = DatabaseLimits {
    max_bytes: 3 * MIB as u64,
    ..DatabaseLimits::GADGET
};

fn begin(database: &GuestDatabase) -> TransactionId {
    database
        .begin(TransactionMode::Immediate, bounds())
        .expect("begin")
}

fn commit(database: &GuestDatabase, transaction: TransactionId) {
    database.commit(transaction, bounds()).expect("commit");
}

/// Bytes that differ from chunk to chunk.
fn content(length: usize) -> Vec<u8> {
    (0..length).map(|at| (at % 251) as u8).collect()
}

fn put(database: &Arc<GuestDatabase>, transaction: TransactionId, key: &str, bytes: &[u8]) {
    database
        .put_blob(transaction, key, &MemoryBlob::new(bytes.to_vec()), bounds())
        .expect("put");
}

fn stored(database: &Arc<GuestDatabase>, key: &str) -> Option<Arc<dyn Blob>> {
    database.open_blob(key, &read_bounds()).expect("open")
}

fn whole(blob: &dyn Blob) -> Vec<u8> {
    read_all(blob, &read_bounds()).expect("read")
}

/// The rows of the two blob tables in the file, read past the host's rules.
fn rows(dir: &tempfile::TempDir) -> (i64, i64) {
    let file = crate::raw_connection(&path_in(dir));
    let count = |table: &str| {
        file.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .expect("count")
    };
    (count("torchsnap_blob"), count("torchsnap_blob_chunk"))
}

/// The rows of the two blob tables as the gadget's transaction sees them.
fn rows_in_transaction(database: &GuestDatabase) -> (i64, i64) {
    database
        .read(&read_bounds(), |conn, bounds, guest| {
            super::on_tables(conn, bounds, guest, |conn| {
                let count = |sql: &str| conn.query_row(sql, [], |row| row.get(0));
                Ok((
                    count("SELECT count(*) FROM torchsnap_blob")?,
                    count("SELECT count(*) FROM torchsnap_blob_chunk")?,
                ))
            })
        })
        .expect("count the rows")
}

fn case_of(error: &GuestSqlError) -> SqlFailure {
    match error {
        GuestSqlError::Failed(error) => classify(error.as_ref()),
        other => panic!("not a failed statement: {other:?}"),
    }
}

/// Content that claims `size` bytes and answers each read with `on_read`,
/// which gets the number of the read, counted from 1.
struct Scripted<F> {
    size: u64,
    reads: AtomicUsize,
    on_read: F,
}

impl<F> Scripted<F> {
    fn new(size: u64, on_read: F) -> Self {
        Self {
            size,
            reads: AtomicUsize::new(0),
            on_read,
        }
    }

    fn reads(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }
}

impl<F: Fn(usize) -> Result<Vec<u8>, BlobError> + Send + Sync> Blob for Scripted<F> {
    fn size_bytes(&self) -> u64 {
        self.size
    }

    fn held_bytes(&self) -> u64 {
        0
    }

    fn read_at(
        &self,
        _offset: u64,
        _max_bytes: usize,
        _bounds: &ReadBounds,
    ) -> Result<Vec<u8>, BlobError> {
        (self.on_read)(self.reads.fetch_add(1, Ordering::SeqCst) + 1)
    }
}

// =========================================================
// Storing and reading
// =========================================================

// Over 1 MiB, the host's chunk, so that a read crosses two chunks.
#[test]
fn a_stored_blob_is_there_after_the_database_opened_again() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let bytes = content(MIB + 2);
    let database = open_in(&dir);
    let transaction = begin(&database);
    put(&database, transaction, "key", &bytes);
    commit(&database, transaction);
    drop(database);

    let database = open_in(&dir);
    let blob = stored(&database, "key").expect("stored");

    assert_eq!(blob.size_bytes(), bytes.len() as u64);
    assert_eq!(blob.held_bytes(), 0);
    assert_eq!(whole(&*blob), bytes);
    assert_eq!(
        blob.read_at(MIB as u64 - 1, 3, &read_bounds())
            .expect("read"),
        bytes[MIB - 1..MIB + 2]
    );
    assert!(stored(&database, "other").is_none());
}

#[test]
fn a_blob_of_a_rolled_back_transaction_is_gone() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let transaction = begin(&database);
    put(&database, transaction, "key", b"abc");
    let blob = stored(&database, "key").expect("the transaction reads its writes");

    database.rollback(transaction, bounds()).expect("rollback");

    assert!(matches!(
        blob.read_at(0, 3, &read_bounds()),
        Err(BlobError::Gone)
    ));
    assert!(stored(&database, "key").is_none());
}

/// The launcher shows a stored picture also while the gadget has not ended
/// a transaction that SQLite rolled back.
#[test]
fn the_host_reads_a_stored_blob_before_the_gadget_ends_a_rolled_back_transaction() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let transaction = begin(&database);
    put(&database, transaction, "key", b"abc");
    database.commit(transaction, bounds()).expect("commit");
    let transaction = begin(&database);
    for (sql, works) in [
        ("INSERT INTO items VALUES ('a')", true),
        ("INSERT OR ROLLBACK INTO items VALUES ('a')", false),
    ] {
        let executed = database.execute(sql.to_owned(), Vec::new(), bounds());
        assert_eq!(executed.is_ok(), works, "{sql}: {executed:?}");
    }
    database
        .refuse_rolled_back()
        .expect_err("the gadget's reads are refused");

    let blob = stored(&database, "key").expect("stored");

    assert_eq!(blob.read_at(0, 3, &read_bounds()).expect("reads"), b"abc");
    database.rollback(transaction, bounds()).expect("ends it");
    database
        .refuse_rolled_back()
        .expect("the gadget reads again");
}

#[test]
fn a_stored_blob_is_copied_to_another_key_of_its_database() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let bytes = content(16);
    let transaction = begin(&database);
    put(&database, transaction, "from", &bytes);
    let from = stored(&database, "from").expect("stored");

    database
        .put_blob(transaction, "to", &*from, bounds())
        .expect("copy");

    assert_eq!(whole(&*stored(&database, "to").expect("copied")), bytes);
}

// The second append is over 1 MiB, the host's chunk, so that it goes to the
// database in two jobs.
#[test]
fn a_blob_written_in_pieces_is_found_once_it_is_finished() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let bytes = content(MIB + 11);
    let transaction = begin(&database);
    let mut writer = database
        .create_blob(transaction, "key", bounds())
        .expect("create");

    writer.append(&bounds(), &bytes[..10]).expect("append");
    writer.append(&bounds(), &bytes[10..]).expect("append");
    assert!(stored(&database, "key").is_none());
    writer.finish(&bounds()).expect("finish");

    assert_eq!(whole(&*stored(&database, "key").expect("stored")), bytes);
}

#[test]
fn a_delete_tells_whether_there_was_a_blob() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let transaction = begin(&database);
    put(&database, transaction, "key", b"abc");
    let blob = stored(&database, "key").expect("stored");

    let deleted = database.delete_blob(transaction, "key", bounds());
    let again = database.delete_blob(transaction, "key", bounds());

    assert!(deleted.expect("delete"));
    assert!(!again.expect("delete"));
    assert!(matches!(
        blob.read_at(0, 3, &read_bounds()),
        Err(BlobError::Gone)
    ));
    commit(&database, transaction);
    assert_eq!(rows(&dir), (0, 0));
}

/// Whether `content` is in the database file of `dir`, whose database is
/// closed. Closing has copied the WAL back and removed it.
fn in_the_closed_file(dir: &tempfile::TempDir, content: &[u8]) -> bool {
    assert!(!dir.path().join("storage.sqlite3-wal").exists());
    let bytes = std::fs::read(path_in(dir)).expect("read the database");
    bytes.windows(content.len()).any(|window| window == content)
}

#[test]
fn a_deleted_blob_is_overwritten_in_its_file() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let secret = b"deleted-blob-71fa";
    let database = open_in(&dir);
    let transaction = begin(&database);
    put(&database, transaction, "key", &secret.repeat(1_000));
    commit(&database, transaction);
    drop(database);
    assert!(in_the_closed_file(&dir, secret));

    let database = open_in(&dir);
    let transaction = begin(&database);
    database
        .delete_blob(transaction, "key", bounds())
        .expect("delete");
    commit(&database, transaction);
    drop(database);

    assert!(!in_the_closed_file(&dir, secret));
}

// =========================================================
// Writes that fail
// =========================================================

/// Commits after a failed write and asserts that nothing of it is left.
fn assert_nothing_stored(
    dir: &tempfile::TempDir,
    database: &Arc<GuestDatabase>,
    transaction: TransactionId,
) {
    commit(database, transaction);
    assert_eq!(rows(dir), (0, 0));
}

#[test]
fn a_put_whose_source_fails_stores_nothing_and_keeps_the_transaction() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let source = Scripted::new(32, |read| match read {
        1 => Ok(content(16)),
        _ => Err(BlobError::Gone),
    });
    let transaction = begin(&database);

    let put = database.put_blob(transaction, "key", &source, bounds());

    assert!(
        matches!(put, Err(PutBlobError::Source(BlobError::Gone))),
        "{put:?}"
    );
    assert_nothing_stored(&dir, &database, transaction);
}

#[test]
fn a_put_whose_source_ends_early_stores_nothing() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let source = Scripted::new(10, |read| match read {
        1 => Ok(vec![0; 4]),
        _ => Ok(Vec::new()),
    });
    let transaction = begin(&database);

    let put = database.put_blob(transaction, "key", &source, bounds());

    assert!(
        matches!(put, Err(PutBlobError::Source(BlobError::Failed(_)))),
        "{put:?}"
    );
    assert_nothing_stored(&dir, &database, transaction);
}

#[test]
fn a_put_stops_before_the_next_read_once_the_gadget_is_turned_off() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let abort = Arc::new(AtomicBool::new(false));
    let turn_off = Arc::clone(&abort);
    let source = Scripted::new(2 * MIB as u64, move |read| {
        turn_off.store(read == 1, Ordering::SeqCst);
        Ok(content(MIB))
    });
    let bounds = StatementBounds {
        abort: Some(abort),
        ..bounds()
    };
    let transaction = begin(&database);

    let put = database.put_blob(transaction, "key", &source, bounds);

    assert!(matches!(put, Err(PutBlobError::Stopped)), "{put:?}");
    assert_eq!(source.reads(), 1);
    // A call out of time discards nothing.
    assert_eq!(rows_in_transaction(&database), (1, 1));
}

#[test]
fn a_put_past_its_deadline_reads_nothing() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let source = Scripted::new(8 * 16, |_| Ok(content(16)));
    let transaction = begin(&database);

    let put = database.put_blob(transaction, "key", &source, bounds_in(Duration::ZERO));

    assert!(matches!(put, Err(PutBlobError::Stopped)), "{put:?}");
    assert_eq!(source.reads(), 0);
}

/// A source that waits for its bytes within the bounds it gets and gives up.
struct StoppedSource {
    given: Mutex<Option<(Instant, Option<Arc<AtomicBool>>)>>,
}

impl Blob for StoppedSource {
    fn size_bytes(&self) -> u64 {
        3
    }

    fn held_bytes(&self) -> u64 {
        0
    }

    fn read_at(
        &self,
        _offset: u64,
        _max_bytes: usize,
        bounds: &ReadBounds,
    ) -> Result<Vec<u8>, BlobError> {
        *self.given.lock().expect("not poisoned") = Some((bounds.deadline, bounds.abort.clone()));
        Err(BlobError::Stopped)
    }
}

#[test]
fn a_put_hands_its_source_the_bounds_of_the_call() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let source = StoppedSource {
        given: Mutex::new(None),
    };
    let abort = Arc::new(AtomicBool::new(false));
    let bounds = StatementBounds {
        abort: Some(Arc::clone(&abort)),
        ..bounds()
    };
    let deadline = bounds.deadline;
    let transaction = begin(&database);

    let put = database.put_blob(transaction, "key", &source, bounds);

    assert!(matches!(put, Err(PutBlobError::Stopped)), "{put:?}");
    let (given_deadline, given_abort) = source
        .given
        .lock()
        .expect("not poisoned")
        .take()
        .expect("the source was read");
    assert_eq!(given_deadline, deadline);
    assert!(Arc::ptr_eq(&given_abort.expect("the flag"), &abort));
    // The call still has time, so nothing of the put stays.
    assert_nothing_stored(&dir, &database, transaction);
}

/// The write fails, and no time is left to remove the blob. A chunk of 1 MiB
/// has no room here, so nothing of it is written.
#[test]
fn a_failed_append_of_a_call_that_is_out_of_time_is_abandoned() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_with(
        &dir,
        DatabaseLimits {
            max_bytes: 3 * MIB as u64 / 2,
            ..DatabaseLimits::GADGET
        },
    );
    let transaction = begin(&database);
    let mut writer = database
        .create_blob(transaction, "key", bounds())
        .expect("create");
    let turned_off = StatementBounds {
        abort: Some(Arc::new(AtomicBool::new(true))),
        ..bounds()
    };

    let appended = writer.append(&turned_off, &content(MIB));

    assert!(
        matches!(appended, Err(GuestSqlError::Abandoned { turned_off: true })),
        "{appended:?}"
    );
}

#[test]
fn a_put_whose_source_fails_once_the_call_is_out_of_time_is_stopped() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let abort = Arc::new(AtomicBool::new(false));
    let raise = Arc::clone(&abort);
    let source = Scripted::new(3, move |_| {
        raise.store(true, Ordering::SeqCst);
        Err(BlobError::Gone)
    });
    let transaction = begin(&database);
    let bounds = StatementBounds {
        abort: Some(abort),
        ..bounds()
    };

    let put = database.put_blob(transaction, "key", &source, bounds);

    assert!(matches!(put, Err(PutBlobError::Stopped)), "{put:?}");
}

#[test]
fn a_put_without_room_for_all_of_it_reads_nothing() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_with(&dir, SMALL);
    let source = Scripted::new(64 * MIB as u64, |_| Ok(content(16)));
    let transaction = begin(&database);

    let put = database.put_blob(transaction, "key", &source, bounds());

    match put {
        Err(PutBlobError::Database(error)) => assert_eq!(case_of(&error), SqlFailure::Full),
        other => panic!("{other:?}"),
    }
    assert_eq!(source.reads(), 0);
    assert_nothing_stored(&dir, &database, transaction);
}

#[test]
fn a_put_under_a_taken_key_leaves_the_stored_blob() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let transaction = begin(&database);
    put(&database, transaction, "key", b"first");

    let second = database.put_blob(
        transaction,
        "key",
        &MemoryBlob::new(b"second".to_vec()),
        bounds(),
    );

    match second {
        Err(PutBlobError::Database(error)) => {
            assert!(
                matches!(case_of(&error), SqlFailure::Constraint(_)),
                "{error}"
            );
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(whole(&*stored(&database, "key").expect("stored")), b"first");
}

#[test]
fn a_discarded_writer_leaves_nothing() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let transaction = begin(&database);
    let mut writer = database
        .create_blob(transaction, "key", bounds())
        .expect("create");
    writer.append(&bounds(), &content(MIB + 1)).expect("append");

    writer.discard(&bounds()).expect("discard");

    assert_nothing_stored(&dir, &database, transaction);
}

#[test]
fn a_dropped_writer_goes_with_the_rollback() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let transaction = begin(&database);
    let mut writer = database
        .create_blob(transaction, "key", bounds())
        .expect("create");
    writer.append(&bounds(), &content(MIB + 1)).expect("append");

    drop(writer);

    // The drop runs no job, so a rollback is not held up by a long delete.
    assert_eq!(rows_in_transaction(&database), (1, 1));
    database.rollback(transaction, bounds()).expect("rollback");
    assert_eq!(rows(&dir), (0, 0));
}

/// The trap of such a call rolls the transaction back, and a delete that
/// ran now could cost the gadget its database.
#[test]
fn a_discard_by_a_call_that_is_out_of_time_runs_nothing() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let transaction = begin(&database);
    let mut writer = database
        .create_blob(transaction, "key", bounds())
        .expect("create");
    writer.append(&bounds(), &content(MIB + 1)).expect("append");
    let turned_off = StatementBounds {
        abort: Some(Arc::new(AtomicBool::new(true))),
        ..bounds()
    };

    let discarded = writer.discard(&turned_off);

    // The trap that follows rolls the transaction back.
    assert!(
        matches!(
            discarded,
            Err(GuestSqlError::Abandoned { turned_off: true })
        ),
        "{discarded:?}"
    );
    assert_eq!(rows_in_transaction(&database), (1, 1));
}

/// A transaction can outlive the call that made its writer.
#[test]
fn a_writer_runs_within_the_bounds_of_each_call() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let transaction = begin(&database);
    // Past the grace too, so that a job under them is not even sent.
    let out_of_time = StatementBounds {
        deadline: Instant::now() - super::super::ABORT_GRACE,
        ..bounds()
    };
    let mut appending = database
        .create_blob(transaction, "appended", bounds())
        .expect("create");
    let finishing = database
        .create_blob(transaction, "finished", bounds())
        .expect("create");
    // The call that makes this writer has no time left after that.
    let mut outliving = database
        .create_blob(transaction, "outlived", bounds_in(Duration::ZERO))
        .expect("create");

    outliving.append(&bounds(), b"abc").expect("append");
    outliving.finish(&bounds()).expect("finish");
    let appended = appending.append(&out_of_time, b"abc");
    let finished = finishing.finish(&out_of_time);

    for answer in [appended, finished] {
        assert!(
            matches!(answer, Err(GuestSqlError::Abandoned { turned_off: false })),
            "{answer:?}"
        );
    }
    assert_eq!(
        whole(&*stored(&database, "outlived").expect("stored")),
        b"abc"
    );
}

// Two chunks of 1 MiB, so that one is written before the next finds no room.
#[test]
fn a_writer_whose_append_failed_cannot_finish_and_frees_its_key() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_with(&dir, SMALL);
    let transaction = begin(&database);
    let mut writer = database
        .create_blob(transaction, "key", bounds())
        .expect("create");

    let appended = writer.append(&bounds(), &content(2 * MIB));
    // The key is free while the writer still exists.
    put(&database, transaction, "key", b"other");
    let finished = writer.finish(&bounds());

    assert_eq!(case_of(&appended.expect_err("too much")), SqlFailure::Full);
    let refused = finished.expect_err("unusable");
    assert!(
        matches!(case_of(&refused), SqlFailure::InvalidStatement(_)),
        "{refused}"
    );
    assert_eq!(whole(&*stored(&database, "key").expect("stored")), b"other");
}

/// Creates the database of `dir` with a trigger that keeps the store of a
/// chunk busy for seconds, in one statement that nothing interrupts.
fn with_slow_chunk_stores(dir: &tempfile::TempDir) {
    let mut file = crate::raw_connection(&path_in(dir));
    torchsnap_gadget_sql::blob::create_tables(&mut file).expect("create the blob tables");
    let work = vec!["length(upper(hex(randomblob(1000000))))"; 600].join(" + ");
    file.execute_batch(&format!(
        "CREATE TRIGGER slow AFTER INSERT ON torchsnap_blob_chunk BEGIN SELECT {work}; END"
    ))
    .expect("create the trigger");
}

// The append has to fill a chunk of 1 MiB, or nothing is stored and the
// trigger does not run.
#[test]
fn an_append_given_up_while_it_runs_comes_back_at_once() {
    let dir = tempfile::tempdir().expect("create temp dir");
    with_slow_chunk_stores(&dir);
    let database = open_in(&dir);
    let transaction = begin(&database);
    let mut writer = database
        .create_blob(transaction, "key", bounds_in(Duration::from_millis(100)))
        .expect("create");
    // Built before the bounds, whose time runs from the moment they are made.
    let piece = content(MIB);
    let started = Instant::now();

    let appended = writer.append(&given_up_in(Duration::from_millis(100)), &piece);
    let again = writer.append(&bounds(), b"a");
    drop(writer);

    let elapsed = started.elapsed();
    assert!(
        matches!(
            appended,
            Err(GuestSqlError::Abandoned { turned_off: false })
        ),
        "{appended:?}"
    );
    assert!(
        elapsed < Duration::from_secs(1),
        "came back after {elapsed:?}"
    );
    let refused = again.expect_err("the writer is gone");
    assert!(
        matches!(case_of(&refused), SqlFailure::InvalidStatement(_)),
        "{refused}"
    );
}

/// Every write of blobs, under a transaction that does not take writes.
fn assert_writes_refused(database: &Arc<GuestDatabase>, transaction: TransactionId, why: &str) {
    let refused = |error: GuestSqlError| {
        assert!(
            matches!(case_of(&error), SqlFailure::InvalidStatement(_)),
            "{error}"
        );
        assert!(error.to_string().contains(why), "{error}");
    };
    match database.put_blob(
        transaction,
        "new",
        &MemoryBlob::new(b"abc".to_vec()),
        bounds(),
    ) {
        Err(PutBlobError::Database(error)) => refused(error),
        other => panic!("{other:?}"),
    }
    match database.create_blob(transaction, "new", bounds()) {
        Err(error) => refused(error),
        Ok(_) => panic!("a writer of no transaction"),
    }
    refused(
        database
            .delete_blob(transaction, "key", bounds())
            .expect_err("refused"),
    );
}

#[test]
fn blobs_are_written_only_by_the_open_transaction() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let ended = begin(&database);
    put(&database, ended, "key", b"abc");
    commit(&database, ended);

    assert_writes_refused(&database, ended, "the transaction has ended");
    // Another transaction open does not revive the ended one.
    let _open = begin(&database);
    assert_writes_refused(&database, ended, "the transaction has ended");
}

#[test]
fn after_a_rollback_by_sqlite_blobs_are_read_and_not_written() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let first = begin(&database);
    put(&database, first, "key", b"abc");
    database
        .execute(
            "INSERT INTO items (name) VALUES ('a')".to_owned(),
            Vec::<SqlValue>::new(),
            bounds(),
        )
        .expect("insert");
    commit(&database, first);
    let transaction = begin(&database);
    database
        .execute(
            "INSERT OR ROLLBACK INTO items (name) VALUES ('a')".to_owned(),
            vec![],
            bounds(),
        )
        .expect_err("the name is taken");

    assert_writes_refused(&database, transaction, "SQLite rolled the transaction back");
    assert_eq!(whole(&*stored(&database, "key").expect("stored")), b"abc");
    let listing = database
        .blob_keys(None, bounds())
        .expect_err("the keys are refused like a query");
    assert!(
        listing
            .to_string()
            .contains("SQLite rolled the transaction back"),
        "{listing}"
    );
}

#[test]
fn a_page_of_keys_holds_at_most_1000_and_the_next_goes_on_after_it() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let transaction = begin(&database);
    let keys: Vec<String> = (0..1001).map(|number| format!("{number:04}")).collect();
    for key in &keys {
        put(&database, transaction, key, b"");
    }

    let first = database.blob_keys(None, bounds()).expect("list");
    let next = database
        .blob_keys(first.last().cloned(), bounds())
        .expect("list");

    assert_eq!(first, keys[..1000]);
    assert_eq!(next, keys[1000..]);
}

// =========================================================
// The database and its handles
// =========================================================

/// A count that never ends, which the progress handler stops.
const ENDLESS_COUNT: &str =
    "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) FROM c";

#[test]
fn a_read_stopped_inside_sqlite_leaves_the_transaction_standing() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let transaction = begin(&database);
    put(&database, transaction, "key", b"abc");

    let answer = database.read(
        &ReadBounds::from(&bounds_in(Duration::from_millis(100))),
        |conn, bounds, guest| {
            super::on_tables(conn, bounds, guest, |conn| {
                Ok(conn.query_row(ENDLESS_COUNT, [], |row| row.get::<_, i64>(0))?)
            })
        },
    );

    assert!(matches!(answer, Err(ReadError::Stopped)), "{answer:?}");
    database
        .execute(
            "INSERT INTO items (name) VALUES ('after')".to_owned(),
            vec![],
            bounds(),
        )
        .expect("the database goes on");
    commit(&database, transaction);
    assert_eq!(whole(&*stored(&database, "key").expect("stored")), b"abc");
}

#[test]
fn a_read_behind_a_held_worker_stops_and_leaves_the_database_usable() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let transaction = begin(&database);
    put(&database, transaction, "key", b"abc");
    commit(&database, transaction);
    let blob = stored(&database, "key").expect("stored");
    let (release, held) = mpsc::channel();
    database.start_unwaited_held(held);
    let short = || ReadBounds::from(&bounds_in(Duration::from_millis(50)));

    let read = blob.read_at(0, 3, &short());
    let opened = database.open_blob("key", &short());
    release.send(()).expect("the job is held");

    assert!(matches!(read, Err(BlobError::Stopped)), "{read:?}");
    assert!(matches!(opened, Err(ReadError::Stopped)));
    assert_eq!(whole(&*blob), b"abc");
}

#[test]
fn a_blob_of_a_given_up_database_is_gone() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let transaction = begin(&database);
    put(&database, transaction, "key", b"abc");
    let blob = stored(&database, "key").expect("stored");
    let (_release, held) = mpsc::channel();
    database
        .run_held(given_up_in(Duration::from_millis(100)), held)
        .expect_err("the held job is given up");

    let read = blob.read_at(0, 3, &read_bounds());

    assert!(matches!(read, Err(BlobError::Gone)), "{read:?}");
    assert!(matches!(
        database.open_blob("key", &read_bounds()),
        Err(ReadError::Gone)
    ));
}

#[test]
fn a_handle_does_not_keep_its_database_open() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = open_in(&dir);
    let transaction = begin(&database);
    put(&database, transaction, "key", b"abc");
    commit(&database, transaction);
    let blob = stored(&database, "key").expect("stored");

    assert_eq!(Arc::strong_count(&database), 1);
    drop(database);

    assert!(matches!(
        blob.read_at(0, 3, &read_bounds()),
        Err(BlobError::Gone)
    ));
}

#[test]
fn a_database_at_its_maximum_from_before_gets_the_blob_tables() {
    let dir = tempfile::tempdir().expect("create temp dir");
    {
        let file = crate::raw_connection(&path_in(&dir));
        file.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE items (name TEXT UNIQUE);
             CREATE TABLE filler (body BLOB);
             PRAGMA user_version = 1;
             INSERT INTO filler VALUES (zeroblob(262144));",
        )
        .expect("fill the file");
    }

    let database = open_with(
        &dir,
        DatabaseLimits {
            max_bytes: 256 * 1024,
            ..DatabaseLimits::GADGET
        },
    );

    assert!(stored(&database, "key").is_none());
    assert_eq!(rows(&dir), (0, 0));
}

// =========================================================
// Deleting many indexed rows at the bound
// =========================================================

/// Rows with a full-text index over them, which FTS5 changes by writing.
const INDEXED: &str = "
    CREATE TABLE entries (seq INTEGER PRIMARY KEY, body TEXT NOT NULL);
    CREATE VIRTUAL TABLE entry_words USING fts5 (body, content = 'entries', content_rowid = 'seq');
    CREATE TRIGGER entries_inserted AFTER INSERT ON entries BEGIN
      INSERT INTO entry_words (rowid, body) VALUES (new.seq, new.body);
    END;
    CREATE TRIGGER entries_deleted AFTER DELETE ON entries BEGIN
      INSERT INTO entry_words (entry_words, rowid, body) VALUES ('delete', old.seq, old.body);
    END;";

/// A deletion needs free pages for what FTS5 writes. The blobs of the rows
/// free them, so they go first.
///
/// The test writes about 6 MiB, as a smaller one proves nothing: at least
/// 1 MiB is kept free for deleting, so the rows going first fails only when
/// the index writes more than that, which takes this many rows. 600 rows in
/// 8 MiB pass in either order.
#[test]
fn a_thousand_indexed_rows_and_their_blobs_go_in_a_full_database_blobs_first() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let database = Arc::new(
        GuestDatabase::open(
            &path_in(&dir),
            vec![INDEXED.to_owned()],
            bounds(),
            Arc::default(),
            DatabaseLimits {
                max_bytes: 16 * MIB as u64,
                ..DatabaseLimits::GADGET
            },
        )
        .expect("open the database"),
    );
    let run = |sql: &str| database.execute(sql.to_owned(), vec![], bounds());
    let filled = begin(&database);
    for row in 1..=1000 {
        run("INSERT INTO entries (body) VALUES (replace(hex(randomblob(1000)), 'A', ' '))")
            .expect("add a row");
        put(&database, filled, &row.to_string(), &content(2000));
    }
    commit(&database, filled);
    // Large blobs until one has no room, then small ones.
    for (size, name) in [(64 * 1024, "large"), (1024, "small")] {
        let refused = (0..16 * MIB / size).find(|number| {
            let transaction = begin(&database);
            let stored = database.put_blob(
                transaction,
                &format!("{name}-{number}"),
                &MemoryBlob::new(content(size)),
                bounds(),
            );
            match stored {
                Ok(()) => {
                    commit(&database, transaction);
                    false
                }
                Err(_) => {
                    database.rollback(transaction, bounds()).expect("roll back");
                    true
                }
            }
        });
        assert!(
            refused.is_some(),
            "the bound refused a blob of {size} bytes"
        );
    }

    let cleanup = begin(&database);
    for row in 1..=1000 {
        database
            .delete_blob(cleanup, &row.to_string(), bounds())
            .expect("delete the blob");
    }
    run("DELETE FROM entries").expect("delete the rows");
    commit(&database, cleanup);

    assert!(stored(&database, "1").is_none());
}
