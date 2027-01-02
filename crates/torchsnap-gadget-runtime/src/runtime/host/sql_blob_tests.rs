// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The blob calls of the host, against the cases the SDK's fake runs too.

use std::sync::Arc;
use std::time::{Duration, Instant};

use torchsnap_base::blob::{Blob, BlobError as ContentError, ReadBounds};
use torchsnap_gadget_sql::blob_cases::{Answer, CASES, DATABASE_BYTES, Step};
use torchsnap_storage::{DatabaseLimits, GuestDatabase, StatementBounds};
use wasmtime::component::Resource;

use super::{BlobWriterEntry, SqlHandleEntry, TransactionEntry};
use crate::bindings::torchsnap::host::blobs::{BlobError, HostBlob};
use crate::bindings::torchsnap::host::sql_storage::{
    BeginMode, Host, HostBlobWriter, HostSqlHandle, HostTransaction, SqlError,
};
use crate::runtime::GadgetState;
use crate::runtime::host::blobs::BlobEntry;

fn database(dir: &tempfile::TempDir) -> Arc<GuestDatabase> {
    let limits = DatabaseLimits {
        max_bytes: DATABASE_BYTES,
        ..DatabaseLimits::GADGET
    };
    let bounds = StatementBounds {
        deadline: Instant::now() + Duration::from_secs(10),
        max_result_bytes: 1024,
        max_value_bytes: 1024,
        abort: None,
    };
    let path = dir.path().join("storage.sqlite3");
    Arc::new(
        GuestDatabase::open(&path, Vec::new(), bounds, Arc::default(), limits)
            .expect("open database"),
    )
}

fn case_of(error: &SqlError) -> Answer {
    Answer::Fails(match error {
        SqlError::Full(_) => "full",
        SqlError::TooLarge(_) => "too-large",
        SqlError::Busy(_) => "busy",
        SqlError::Constraint(_) => "constraint",
        SqlError::InvalidStatement(_) => "invalid-statement",
        SqlError::Other(_) => "other",
    })
}

/// The answer of a call that gives nothing back and does not trap.
fn done(result: wasmtime::Result<Result<(), SqlError>>) -> Answer {
    result
        .expect("the call does not trap")
        .map_or_else(|error| case_of(&error), |()| Answer::Done)
}

/// The gadget of one case. The reps stand for the resources it holds, as
/// each call takes a new `Resource` of one.
struct Gadget {
    state: GadgetState,
    database: u32,
    transaction: u32,
    writer: Option<u32>,
    held: Option<u32>,
    _dir: tempfile::TempDir,
}

impl Gadget {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("create temp dir");
        let mut state = GadgetState {
            sql_storage: Some(database(&dir)),
            ..GadgetState::default_for_test()
        };
        let database = state
            .connection()
            .expect("the call does not trap")
            .expect("the database is open")
            .rep();
        let mut gadget = Self {
            state,
            database,
            transaction: 0,
            writer: None,
            held: None,
            _dir: dir,
        };
        gadget.begin();
        gadget
    }

    fn handle(&self) -> Resource<SqlHandleEntry> {
        Resource::new_borrow(self.database)
    }

    fn transaction(&self) -> Resource<TransactionEntry> {
        Resource::new_borrow(self.transaction)
    }

    fn writer(&self) -> Resource<BlobWriterEntry> {
        Resource::new_borrow(self.writer.expect("the case created a writer"))
    }

    fn begin(&mut self) {
        let handle = self.handle();
        self.transaction = HostSqlHandle::begin(&mut self.state, handle, BeginMode::Immediate)
            .expect("the call does not trap")
            .expect("begin")
            .rep();
    }

    /// Begins the next transaction if `answer` says that this one ended.
    /// The gadget keeps the ended one, as dropping it would hide what
    /// `commit` and `rollback` left undone.
    fn after_the_end(&mut self, answer: Answer) -> Answer {
        if answer == Answer::Done {
            self.begin();
        }
        answer
    }

    fn put_blob(
        &mut self,
        key: &str,
        blob: &Resource<BlobEntry>,
    ) -> wasmtime::Result<Result<(), SqlError>> {
        let transaction = self.transaction();
        let content = Resource::new_borrow(blob.rep());
        HostTransaction::put_blob(&mut self.state, transaction, key.to_owned(), content)
    }

    fn put(&mut self, key: &str, bytes: Vec<u8>) -> Answer {
        let blob = HostBlob::new(&mut self.state, bytes).expect("fits the memory");
        let answer = done(self.put_blob(key, &blob));
        HostBlob::drop(&mut self.state, blob).expect("drops");
        answer
    }

    fn create(&mut self, key: &str) -> Answer {
        let transaction = self.transaction();
        let created = HostTransaction::create_blob(&mut self.state, transaction, key.to_owned())
            .expect("the call does not trap");
        match created {
            Ok(writer) => {
                self.writer = Some(writer.rep());
                Answer::Done
            }
            Err(error) => case_of(&error),
        }
    }

    fn open(&mut self, key: &str) -> Answer {
        let handle = self.handle();
        let opened = HostSqlHandle::open_blob(&mut self.state, handle, key.to_owned())
            .expect("the call does not trap");
        match opened {
            Ok(None) => Answer::Missing,
            Ok(Some(blob)) => {
                let borrowed = Resource::new_borrow(blob.rep());
                let bytes = HostBlob::read_at(&mut self.state, borrowed, 0, 1024)
                    .expect("the call does not trap")
                    .expect("read");
                HostBlob::drop(&mut self.state, blob).expect("drops");
                Answer::Content(bytes.into())
            }
            Err(error) => case_of(&error),
        }
    }

    fn run(&mut self, step: Step) -> Answer {
        match step {
            Step::Put(key, bytes) => self.put(key, bytes.to_vec()),
            Step::PutZeros(key, length) => self.put(key, vec![0; length]),
            Step::Create(key) => self.create(key),
            Step::Append(bytes) => {
                let writer = self.writer();
                done(HostBlobWriter::append(
                    &mut self.state,
                    writer,
                    bytes.to_vec(),
                ))
            }
            Step::Finish => {
                let writer = self.writer();
                done(HostBlobWriter::finish(&mut self.state, writer))
            }
            Step::DropWriter => {
                let writer = self.writer.take().expect("the case created a writer");
                HostBlobWriter::drop(&mut self.state, Resource::new_own(writer)).expect("drops");
                Answer::Done
            }
            Step::AppendZeros(length) => {
                let writer = self.writer();
                done(HostBlobWriter::append(
                    &mut self.state,
                    writer,
                    vec![0; length],
                ))
            }
            Step::CopyBlob(from, to) => {
                let handle = self.handle();
                let blob = HostSqlHandle::open_blob(&mut self.state, handle, from.to_owned())
                    .expect("the call does not trap")
                    .expect("opens")
                    .expect("stored");
                let answer = done(self.put_blob(to, &blob));
                HostBlob::drop(&mut self.state, blob).expect("drops");
                answer
            }
            Step::Fill(length) => {
                for sql in [
                    "CREATE TABLE filler (bytes)".to_owned(),
                    format!("INSERT INTO filler VALUES (zeroblob({length}))"),
                ] {
                    self.execute(&sql).expect("fills");
                }
                Answer::Done
            }
            Step::Delete(key) => {
                let transaction = self.transaction();
                HostTransaction::delete_blob(&mut self.state, transaction, key.to_owned())
                    .expect("the call does not trap")
                    .map_or_else(|error| case_of(&error), Answer::Deleted)
            }
            Step::Open(key) => self.open(key),
            Step::Hold(key) => {
                let handle = self.handle();
                let blob = HostSqlHandle::open_blob(&mut self.state, handle, key.to_owned())
                    .expect("the call does not trap")
                    .expect("opens")
                    .expect("stored");
                self.held = Some(blob.rep());
                Answer::Done
            }
            Step::ReadHeld => {
                let held = Resource::new_borrow(self.held.expect("the case holds a blob"));
                match HostBlob::read_at(&mut self.state, held, 0, 1024)
                    .expect("the call does not trap")
                {
                    Ok(bytes) => Answer::Content(bytes.into()),
                    Err(BlobError::Gone) => Answer::Fails("gone"),
                    Err(BlobError::TooLarge(_)) => Answer::Fails("too-large"),
                    Err(BlobError::Other(_)) => Answer::Fails("other"),
                }
            }
            Step::RolledBackBySqlite => {
                for sql in [
                    "CREATE TABLE taken (name UNIQUE)",
                    "INSERT INTO taken VALUES ('a')",
                ] {
                    self.execute(sql).expect("runs");
                }
                let failed = self.execute("INSERT OR ROLLBACK INTO taken VALUES ('a')");
                case_of(&failed.expect_err("the name is taken"))
            }
            Step::ListKeys(after) => {
                let handle = self.handle();
                HostSqlHandle::blob_keys(&mut self.state, handle, after.map(str::to_owned))
                    .expect("the call does not trap")
                    .map_or_else(
                        |error| case_of(&error),
                        |keys| Answer::Keys(keys.join(" ").into()),
                    )
            }
            Step::Commit => {
                let transaction = self.transaction();
                let committed = done(HostTransaction::commit(&mut self.state, transaction));
                self.after_the_end(committed)
            }
            Step::Rollback => {
                let transaction = self.transaction();
                let rolled_back = done(HostTransaction::rollback(&mut self.state, transaction));
                self.after_the_end(rolled_back)
            }
        }
    }

    fn execute(&mut self, sql: &str) -> Result<u64, SqlError> {
        let handle = self.handle();
        HostSqlHandle::execute(&mut self.state, handle, sql.to_owned(), Vec::new())
            .expect("the call does not trap")
    }

    /// Turns the gadget off in the middle of a call.
    fn turn_off(&mut self) {
        self.state
            .budget
            .start(Instant::now(), Duration::from_secs(10));
        self.state.budget.abort_handle().set();
    }
}

#[test]
fn the_host_answers_every_case_as_the_fake_does() {
    for case in CASES {
        let mut gadget = Gadget::new();
        for (number, (step, expected)) in case.steps.iter().cloned().enumerate() {
            assert_eq!(
                gadget.run(step),
                expected,
                "{}: step {number}, {step:?}",
                case.name
            );
        }
    }
}

struct GoneBlob;

impl Blob for GoneBlob {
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
        _bounds: &ReadBounds,
    ) -> Result<Vec<u8>, ContentError> {
        Err(ContentError::Gone)
    }
}

#[test]
fn a_put_of_content_that_is_gone_fails_as_other_and_frees_the_key() {
    let mut gadget = Gadget::new();
    let gone = gadget.state.hold_blob(Arc::new(GoneBlob)).expect("fits");

    let answer = done(gadget.put_blob("a", &gone));

    assert_eq!(answer, Answer::Fails("other"));
    assert_eq!(gadget.put("a", b"next".to_vec()), Answer::Done);
}

fn is_interrupt(trap: &wasmtime::Error) -> bool {
    matches!(
        trap.downcast_ref::<wasmtime::Trap>(),
        Some(wasmtime::Trap::Interrupt)
    )
}

#[test]
fn a_put_by_a_call_that_is_turned_off_ends_the_call() {
    let mut gadget = Gadget::new();
    let blob = HostBlob::new(&mut gadget.state, b"abc".to_vec()).expect("fits");
    gadget.turn_off();

    let trap = gadget.put_blob("a", &blob).expect_err("traps");

    assert!(is_interrupt(&trap), "{trap:?}");
}

#[test]
fn an_open_by_a_call_that_is_turned_off_ends_the_call() {
    let mut gadget = Gadget::new();
    let handle = gadget.handle();
    gadget.turn_off();

    let trap = HostSqlHandle::open_blob(&mut gadget.state, handle, "a".to_owned())
        .map(|_| ())
        .expect_err("traps");

    assert!(is_interrupt(&trap), "{trap:?}");
}

/// The instance's end rolls the transaction back, so the writer has nothing
/// left to remove.
#[test]
fn draining_the_transactions_forgets_the_open_writer() {
    let mut gadget = Gadget::new();
    assert_eq!(gadget.create("a"), Answer::Done);

    gadget.state.drain_transactions();

    assert!(gadget.state.blob_writer.is_none());
    gadget.begin();
    assert_eq!(gadget.create("a"), Answer::Done);
}

/// Without a trap the gadget could commit the unfinished blob in the moment
/// the call still has.
#[test]
fn dropping_a_writer_in_a_call_that_is_turned_off_ends_the_call() {
    let mut gadget = Gadget::new();
    assert_eq!(gadget.create("a"), Answer::Done);
    let writer = gadget.writer();
    let appended = done(HostBlobWriter::append(
        &mut gadget.state,
        writer,
        b"abc".to_vec(),
    ));
    assert_eq!(appended, Answer::Done);
    gadget.turn_off();

    let writer = gadget.writer.take().expect("created");
    let trap =
        HostBlobWriter::drop(&mut gadget.state, Resource::new_own(writer)).expect_err("traps");

    assert!(is_interrupt(&trap), "{trap:?}");
}
