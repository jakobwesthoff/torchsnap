// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// A gadget's database on a thread of its own
//
// SQLite looks at its progress handler and at an interrupt only at the
// bottom of a loop and when it returns a row. A statement without a loop,
// or one long instruction, runs to its end whatever the deadline says. So
// a gadget's connection lives on a worker thread, and the call that sends
// it a statement waits for the answer only until the statement's deadline
// or the gadget's abort, plus a short grace. A statement that is still
// running then is given up: the call ends, the database is not used again,
// and the worker ends when the statement does.
//
// A statement that SQLite stops within the grace (a loop past its
// deadline) answers with its own error, and the connection stays usable.
//
// A picture that waits behind a long statement must not cost the gadget its
// database. So a read of a blob waits with `GuestDatabase::read`: at its
// deadline or a turn-off it cuts its own job and gives no worker up.
// =========================================================

use std::time::Duration;

pub use torchsnap_gadget_sql::migrate::Migrated;

pub(crate) mod alloc;
mod blob;
pub(crate) mod bounds;
mod busy;
mod database;
mod size;

pub(crate) use busy::SleepStep;

pub use blob::{BlobWriter, PutBlobError};
pub use database::{GivenUpChange, GivenUpWorkers, GuestDatabase, TransactionMode};

pub use alloc::MAX_GADGET_MEMORY_BYTES;
pub use bounds::StatementBounds;
pub(crate) use bounds::WorkerSeams;

/// What one gadget's database may hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DatabaseLimits {
    /// Bytes of SQLite's memory its connection may hold.
    pub memory_budget: usize,
    /// The largest size its database file may grow to, and its temporary
    /// tables as well.
    pub max_bytes: u64,
    /// The size the WAL is cut back to at the first commit after SQLite
    /// started it over.
    pub wal_limit: u64,
    /// How far past `max_bytes`, or past the file's size if it is larger,
    /// the migrations of one open may grow the file, so a gadget whose
    /// database is full can still start after an update that adds a table.
    /// The temporary tables get no such room.
    pub migration_headroom: u64,
}

impl DatabaseLimits {
    /// The limits of every gadget's database.
    pub const GADGET: Self = Self {
        memory_budget: MAX_GADGET_MEMORY_BYTES,
        max_bytes: torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES,
        wal_limit: 16 * 1024 * 1024,
        migration_headroom: 16 * 1024 * 1024,
    };
}

/// How long work of a gadget's database that grows with the size of the
/// database may run without a deadline of a call to keep it short: its
/// migrations when it opens.
pub const LONG_SQL_TIMEOUT: Duration = Duration::from_secs(300);

/// How long a caller waits past a statement's deadline, or past the abort,
/// for the statement to answer: the progress handler stops a loop at its
/// next look, which comes well within this.
const ABORT_GRACE: Duration = Duration::from_millis(250);

/// The most one value of a job of the blob tables may hold: room for a row
/// with a full chunk.
const MAX_BLOB_ROW_BYTES: usize = 2 * 1024 * 1024;

// =========================================================
// Errors
// =========================================================

/// Why a statement of a gadget did not answer.
#[derive(Debug)]
pub enum GuestSqlError {
    /// The statement failed. The gadget gets the text.
    Failed(anyhow::Error),
    /// The statement ran past its deadline, or past the gadget's abort when
    /// `turned_off` is set, and was given up. The database is not used
    /// again. A blob write whose call is out of time answers this too, to
    /// end the call, and leaves the database usable.
    Abandoned { turned_off: bool },
    /// The database was given up before, or its worker ended without an
    /// answer.
    Unusable,
    /// The statement needed more of SQLite's memory than the gadget's
    /// connection may hold.
    OutOfMemory { budget: usize },
}

/// Why a read of a gadget's database gave no answer.
#[derive(Debug)]
pub enum ReadError {
    /// The database was given up or its worker ended: it answers no more.
    Gone,
    /// The read did not end within its bounds. Trying again can help.
    Stopped,
    /// The read failed, with [`GuestSqlError::Failed`] or
    /// [`GuestSqlError::OutOfMemory`].
    Failed(GuestSqlError),
}

/// The refusal of a call that the host does not run for the gadget, which
/// reads to the gadget as `invalid-statement`.
fn refusal(message: &str) -> rusqlite::Error {
    torchsnap_gadget_sql::batch::invalid_statement(message.to_owned())
}

/// The bound a gadget's statement hit when it needed more of SQLite's
/// memory than its connection may hold. The call that ran it traps with
/// this error, and the gadget is turned off.
#[derive(Debug, thiserror::Error)]
#[error("needed more than the {} MiB of memory its database may use", .budget / (1024 * 1024))]
pub struct SqlMemoryBound {
    pub budget: usize,
}

impl std::fmt::Display for GuestSqlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Failed(error) => write!(f, "{error:#}"),
            Self::Abandoned { turned_off: true } => {
                f.write_str("the statement was stopped because the gadget was turned off")
            }
            Self::Abandoned { turned_off: false } => f.write_str(
                "the statement ran past the call's time limit and was given up; \
                     work that grows with the database, such as the rebuild of a large \
                     full-text index, belongs in a migration",
            ),
            Self::Unusable => f.write_str("the gadget's database is no longer usable"),
            Self::OutOfMemory { budget } => write!(f, "{}", SqlMemoryBound { budget: *budget }),
        }
    }
}

impl GuestSqlError {
    /// The error with its whole chain, for a caller that reports anyhow
    /// errors.
    pub fn into_anyhow(self) -> anyhow::Error {
        match self {
            Self::Failed(error) => error,
            other => anyhow::anyhow!("{other}"),
        }
    }
}

// =========================================================
// Batches and the transaction a gadget holds
// =========================================================

/// A batch that did not run to its end.
#[derive(Debug)]
pub struct BatchError {
    /// The row the batch stopped at, or `None` when it stopped before the
    /// first row or failed to end its own transaction.
    pub row: Option<usize>,
    pub error: GuestSqlError,
}

/// Names one transaction that a gadget holds, so a handle of a transaction
/// that ended cannot end the next one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransactionId(u64);
