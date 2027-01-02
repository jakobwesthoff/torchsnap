// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The blob calls of the fake, against the cases the host's tests run too.

use torchsnap_gadget_sql::blob_cases::{Answer, CASES, DATABASE_BYTES, Step};

use super::host::blobs::{Blob, BlobError};
use super::host::sql_storage::{
    BeginMode, BlobWriter, SqlError, SqlHandle, Transaction, connection, shared_connection,
};
use super::state;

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

/// The answer of a call that gives nothing back.
fn done(result: Result<(), SqlError>) -> Answer {
    result.map_or_else(|error| case_of(&error), |()| Answer::Done)
}

/// The gadget of one case.
struct Gadget {
    database: SqlHandle,
    transaction: Transaction,
    writer: Option<BlobWriter>,
    held: Option<Blob>,
}

impl Gadget {
    fn new() -> Self {
        state::reset();
        torchsnap_gadget_sql::size::as_host(&mut shared_connection().borrow_mut(), |connection| {
            torchsnap_gadget_sql::size::bound(connection, DATABASE_BYTES)
        })
        .expect("bound the database");
        let database = connection().expect("a connection");
        let transaction = database.begin(BeginMode::Immediate).expect("begin");
        Self {
            database,
            transaction,
            writer: None,
            held: None,
        }
    }

    fn begin_again(&mut self) {
        self.transaction = self.database.begin(BeginMode::Immediate).expect("begin");
    }

    fn put(&self, key: &str, bytes: &[u8]) -> Answer {
        done(self.transaction.put_blob(key, &Blob::new(bytes)))
    }

    fn writer(&self) -> &BlobWriter {
        self.writer.as_ref().expect("the case created a writer")
    }

    fn open(&self, key: &str) -> Answer {
        match self.database.open_blob(key) {
            Ok(None) => Answer::Missing,
            Ok(Some(blob)) => Answer::Content(blob.read_at(0, 1024).expect("read").into()),
            Err(error) => case_of(&error),
        }
    }

    fn run(&mut self, step: Step) -> Answer {
        match step {
            Step::Put(key, bytes) => self.put(key, bytes),
            Step::PutZeros(key, length) => self.put(key, &vec![0; length]),
            Step::Create(key) => match self.transaction.create_blob(key) {
                Ok(writer) => {
                    self.writer = Some(writer);
                    Answer::Done
                }
                Err(error) => case_of(&error),
            },
            Step::Append(bytes) => done(self.writer().append(bytes)),
            Step::Finish => done(self.writer().finish()),
            Step::DropWriter => {
                self.writer = None;
                Answer::Done
            }
            Step::AppendZeros(length) => done(self.writer().append(&vec![0; length])),
            Step::CopyBlob(from, to) => {
                let blob = self
                    .database
                    .open_blob(from)
                    .expect("opens")
                    .expect("stored");
                done(self.transaction.put_blob(to, &blob))
            }
            Step::Fill(length) => {
                for sql in [
                    "CREATE TABLE filler (bytes)".to_owned(),
                    format!("INSERT INTO filler VALUES (zeroblob({length}))"),
                ] {
                    self.database.execute(&sql, &[]).expect("fills");
                }
                Answer::Done
            }
            Step::Delete(key) => self
                .transaction
                .delete_blob(key)
                .map_or_else(|error| case_of(&error), Answer::Deleted),
            Step::Open(key) => self.open(key),
            Step::Hold(key) => {
                self.held = self.database.open_blob(key).expect("opens");
                assert!(self.held.is_some(), "stored");
                Answer::Done
            }
            Step::ReadHeld => {
                let held = self.held.as_ref().expect("the case holds a blob");
                match held.read_at(0, 1024) {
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
                    self.database.execute(sql, &[]).expect("runs");
                }
                let failed = self
                    .database
                    .execute("INSERT OR ROLLBACK INTO taken VALUES ('a')", &[]);
                case_of(&failed.expect_err("the name is taken"))
            }
            Step::ListKeys(after) => self.database.blob_keys(after).map_or_else(
                |error| case_of(&error),
                |keys| Answer::Keys(keys.join(" ").into()),
            ),
            Step::Commit => {
                let committed = done(self.transaction.commit());
                if committed == Answer::Done {
                    self.begin_again();
                }
                committed
            }
            Step::Rollback => {
                let rolled_back = done(self.transaction.rollback());
                if rolled_back == Answer::Done {
                    self.begin_again();
                }
                rolled_back
            }
        }
    }
}

#[test]
fn the_fake_answers_every_case_as_the_host_does() {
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

#[test]
fn an_injected_failure_reaches_each_blob_call() {
    let full = || SqlError::Full("injected".to_owned());
    let gadget = Gadget::new();
    let fail = || state::with(|s| s.sql_failures.push(Some(full())));
    let injected =
        |error: SqlError| assert!(matches!(error, SqlError::Full(text) if text == "injected"));

    fail();
    injected(
        gadget
            .transaction
            .put_blob("a", &Blob::new(b"x"))
            .expect_err("put"),
    );
    fail();
    injected(
        gadget
            .transaction
            .create_blob("a")
            .map(drop)
            .expect_err("create"),
    );
    let writer = gadget.transaction.create_blob("a").expect("create");
    fail();
    injected(writer.append(b"x").expect_err("append"));
    // The failed append removed the blob, so its key is free.
    let writer = gadget.transaction.create_blob("a").expect("create again");
    fail();
    injected(writer.finish().expect_err("finish"));
    fail();
    injected(gadget.transaction.delete_blob("a").expect_err("delete"));
    fail();
    injected(gadget.database.open_blob("a").map(drop).expect_err("open"));
}
