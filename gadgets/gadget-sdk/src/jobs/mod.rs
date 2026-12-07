// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Long work in chunks that survive a restart.
//!
//! A gadget's call may take at most a second or so, and the host runs one
//! call of a gadget at a time. Work that takes longer, such as filling
//! a database from a large file, therefore runs as a task that does a
//! small chunk, pauses so that a keystroke can be answered, and goes on.
//! This module writes that loop once. A [`Job`] is the work, reduced to
//! two plain functions:
//!
//! - [`Job::step`] does one chunk inside one SQL transaction and returns
//!   [`Step::More`] or [`Step::Done`]. It is not `async`, so a transaction
//!   cannot be open at an await point, and the host's rule that a
//!   transaction ends within its call holds by construction.
//! - [`Job::clean_up`] undoes what the job did after a cancel, a failure or
//!   a resume that gave up, in chunks of its own.
//!
//! The checkpoint is a value of the author's type. The driver writes it, and
//! the job's status, in the transaction of each chunk, so after a restart
//! the rows and the checkpoint always agree. The job continues from the
//! last committed chunk ([`resume`]).
//!
//! ```no_run
//! use torchsnap_gadget_sdk::jobs::{self, Budget, Job, JobError, Progress, Step, Tx};
//! use torchsnap_gadget_sdk::sql_storage::SqlValue;
//!
//! #[derive(serde::Serialize, serde::Deserialize)]
//! struct Cursor {
//!     next: i64,
//!     last: i64,
//! }
//!
//! struct Numbering;
//!
//! impl Job for Numbering {
//!     const KEY: &'static str = "numbering";
//!     type Checkpoint = Cursor;
//!
//!     fn step(cursor: &mut Cursor, tx: &Tx<'_>, budget: &Budget) -> Result<Step, JobError> {
//!         // Each unit of work is small, so the step ends close to its slice.
//!         while !budget.spent() && cursor.next <= cursor.last {
//!             tx.execute("INSERT INTO numbers (n) VALUES (?1)", &[SqlValue::from(cursor.next)])?;
//!             cursor.next += 1;
//!         }
//!         if cursor.next > cursor.last {
//!             return Ok(Step::Done);
//!         }
//!         Ok(Step::More(Progress {
//!             done: cursor.next as u64,
//!             total: Some(cursor.last as u64),
//!             detail: None,
//!         }))
//!     }
//! }
//! ```
//!
//! ## Where the job lives
//!
//! [`start`] and [`resume`] return a `Cmd` that starts the driver as a task
//! under the job's key. A task belongs to the scope that returned it, and a
//! view's tasks end with its session, so start a job from the gadget's
//! `start` or `update`, never from a view. A view reads [`status`] and shows
//! [`progress_card`], and the driver tells it to look again with
//! [`JobOptions::notify_view`].
//!
//! ## The status table
//!
//! The first chunk creates the table `_torchsnap_jobs` in the gadget's
//! database with `CREATE TABLE IF NOT EXISTS`, one row per job key. The
//! prefix `_torchsnap_` is the SDK's: a gadget names none of its own tables
//! that way. A gadget that starts jobs needs a `[storage.sql]` table in its
//! manifest. Without one, or when the database cannot be opened, the job
//! ends [`EndReason::Failed`] with the database's error, and nothing resumes.
//!
//! ## Keeping chunks short
//!
//! The [`Budget`] of a step is its slice (100 ms unless [`JobOptions::slice`]
//! says otherwise). The step checks [`Budget::spent`] between units of work
//! and stops when it is true, so an author keeps each unit small: the
//! driver cannot interrupt a statement or a decode that is running, and a
//! step overshoots its slice by the length of its last unit. Measure the
//! longest step in a test with the real data.

use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use torchsnap_gadget_ui::{Cmd, View};

use crate::sql_storage::{self, BatchError, BeginMode, SqlError, SqlHandle, SqlValue};
use crate::time::Instant;

mod card;
mod driver;
mod store;

pub use card::progress_card;

#[cfg(test)]
#[path = "card_tests.rs"]
mod card_tests;
#[cfg(test)]
mod tests;

// =========================================================
// The job
// =========================================================

/// Work that runs in chunks. One job runs per [`Job::KEY`] at a time.
pub trait Job: 'static {
    /// The key of the task and of the job's row in the status table. It
    /// names the job across restarts, so it does not change once a gadget
    /// has shipped.
    const KEY: &'static str;

    /// Everything the job needs to go on after a restart. It is stored as
    /// JSON in the same transaction as the chunk's rows. A change to its
    /// shape that an old value does not satisfy ends an interrupted job
    /// as failed when the gadget starts.
    type Checkpoint: Serialize + DeserializeOwned + 'static;

    /// One chunk of work, inside the transaction `tx`. The driver commits
    /// it when the step returns `Ok`, together with the checkpoint, and
    /// rolls it back when the step returns `Err`: the rows of a failed
    /// chunk never reach the database, and the clean-up gets the checkpoint
    /// of the last committed chunk. Stop when `budget` is spent.
    fn step(
        checkpoint: &mut Self::Checkpoint,
        tx: &Tx<'_>,
        budget: &Budget,
    ) -> Result<Step, JobError>;

    /// Undo what the job did, after a cancel, a failure or a resume that
    /// gave up (`why` says which). It runs in chunks like [`Job::step`],
    /// each in a transaction of its own, until it returns [`Step::Done`].
    /// A job with nothing to undo keeps the default.
    fn clean_up(
        checkpoint: &mut Self::Checkpoint,
        tx: &Tx<'_>,
        budget: &Budget,
        why: &EndReason,
    ) -> Result<Step, JobError> {
        let _ = (checkpoint, tx, budget, why);
        Ok(Step::Done)
    }
}

/// What a step or a clean-up chunk reports.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// The chunk is done and the work is not. The progress goes into the
    /// job's status.
    More(Progress),
    /// The work is done.
    Done,
}

/// How far a job is. The numbers are the author's units: bytes, lines or
/// entries.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Progress {
    pub done: u64,
    /// The size of the whole work when it is known. The progress card shows
    /// a bar with a fraction only then.
    pub total: Option<u64>,
    /// A line for the card, such as "120,000 of 205,088 entries".
    pub detail: Option<String>,
}

/// Why a job did not run to its end.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EndReason {
    /// [`cancel`] asked for it.
    Cancelled,
    /// A step failed. The text is the step's error.
    Failed(String),
    /// The gadget stopped during the job more often than the [`Resume`]
    /// policy allows at the same checkpoint. `attempts` counts the
    /// interruptions, the last one included.
    Interrupted { attempts: u32 },
}

/// What a job's driver ends with.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum JobOutcome {
    Done,
    /// The job ended for the reason, and its clean-up ran.
    Ended(EndReason),
}

/// Where a job is in its life, as the status table records it.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    Running,
    /// The job is being undone, for the reason.
    CleaningUp(EndReason),
    Done,
    /// The clean-up is over. A job in this phase starts again with
    /// [`start`].
    Ended(EndReason),
}

/// What a view reads about a job.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobStatus {
    pub phase: Phase,
    /// The progress of the last committed chunk.
    pub progress: Progress,
    /// How often the gadget stopped during the job since its last committed
    /// chunk: 0 for a job that runs, 1 after the first resume.
    pub attempts: u32,
    /// When the job started, in milliseconds since the Unix epoch.
    pub started_at_ms: i64,
    /// When the last chunk committed.
    pub updated_at_ms: i64,
}

/// Why a step failed, as text. Every error a step meets converts into it,
/// so `?` works on the results of the transaction's methods.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobError(String);

impl JobError {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for JobError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for JobError {}

impl From<&str> for JobError {
    fn from(text: &str) -> Self {
        Self::new(text)
    }
}

impl From<String> for JobError {
    fn from(text: String) -> Self {
        Self(text)
    }
}

impl From<SqlError> for JobError {
    fn from(error: SqlError) -> Self {
        Self(error.to_string())
    }
}

impl From<BatchError> for JobError {
    fn from(error: BatchError) -> Self {
        Self(error.to_string())
    }
}

impl From<serde_json::Error> for JobError {
    fn from(error: serde_json::Error) -> Self {
        Self(error.to_string())
    }
}

// =========================================================
// What a step gets: a transaction and a budget
// =========================================================

/// The transaction of one chunk. The driver begins it (immediately, so a
/// lock another connection holds fails the chunk at its start) and commits
/// it after the step. A step reads and writes through it and cannot end it.
///
/// ```compile_fail
/// // A step cannot commit: the commit belongs to the driver, which writes
/// // the checkpoint into the same transaction first. `commit` is private.
/// use torchsnap_gadget_sdk::jobs::{Budget, JobError, Step, Tx};
///
/// fn step(tx: &Tx<'_>, _budget: &Budget) -> Result<Step, JobError> {
///     tx.commit()?;
///     Ok(Step::Done)
/// }
/// ```
pub struct Tx<'db> {
    inner: sql_storage::Transaction<'db>,
}

impl<'db> Tx<'db> {
    fn begin(db: &'db SqlHandle) -> Result<Self, SqlError> {
        Ok(Self {
            inner: db.begin(BeginMode::Immediate)?,
        })
    }

    /// [`SqlHandle::execute`] in the chunk's transaction.
    pub fn execute(&self, sql: &str, params: &[SqlValue]) -> Result<u64, SqlError> {
        self.inner.execute(sql, params)
    }

    /// [`SqlHandle::execute_batch`] in the chunk's transaction.
    pub fn execute_batch(&self, sql: &str, rows: &[Vec<SqlValue>]) -> Result<u64, BatchError> {
        self.inner.execute_batch(sql, rows)
    }

    /// [`SqlHandle::query`] in the chunk's transaction.
    pub fn query(&self, sql: &str, params: &[SqlValue]) -> Result<Vec<Vec<SqlValue>>, SqlError> {
        self.inner.query(sql, params)
    }

    fn commit(self) -> Result<(), SqlError> {
        self.inner.commit()
    }
}

/// The time a chunk may take, measured on the monotonic clock
/// ([`crate::time::Instant`]), which tests control.
#[derive(Debug, Clone, Copy)]
pub struct Budget {
    slice: Duration,
    deadline: Instant,
}

impl Budget {
    /// A budget of `slice` that starts now. The driver makes one for each
    /// chunk. A test of a step makes its own.
    pub fn new(slice: Duration) -> Self {
        Self {
            slice,
            deadline: Instant::now() + slice,
        }
    }

    /// Whether the slice has passed. A step checks it between two units
    /// of work.
    pub fn spent(&self) -> bool {
        Instant::now() >= self.deadline
    }

    /// The time left, zero once the slice has passed.
    pub fn left(&self) -> Duration {
        self.deadline.duration_since(Instant::now())
    }

    /// The length the budget was made with.
    pub fn slice(&self) -> Duration {
        self.slice
    }
}

// =========================================================
// Starting, cancelling and resuming
// =========================================================

/// The default time a chunk may take.
const DEFAULT_SLICE: Duration = Duration::from_millis(100);

/// The default wait between two chunks, in which the host answers the
/// calls that queued up. The host does not wait less than 50 ms for a
/// sleep.
const DEFAULT_PAUSE: Duration = Duration::from_millis(50);

/// How a job runs and whom it tells. `M` is the gadget's message type.
pub struct JobOptions<M> {
    slice: Duration,
    pause: Duration,
    notifiers: Vec<driver::Notifier>,
    on_end: Option<fn(JobOutcome) -> M>,
}

impl<M> JobOptions<M> {
    /// A slice of 100 ms, a pause of 50 ms, no view to tell and no message
    /// at the end.
    pub fn new() -> Self {
        Self {
            slice: DEFAULT_SLICE,
            pause: DEFAULT_PAUSE,
            notifiers: Vec::new(),
            on_end: None,
        }
    }

    /// The time a chunk may take. A keystroke waits for the chunk that
    /// runs, so the slice is the latency the job adds to a gadget's views.
    pub fn slice(mut self, slice: Duration) -> Self {
        self.slice = slice;
        self
    }

    /// The wait between two chunks.
    pub fn pause(mut self, pause: Duration) -> Self {
        self.pause = pause;
        self
    }

    /// After each chunk and at the end, [`notify`](crate::notify) every open
    /// session of the view `V` with `message`, so it reads [`status`]
    /// again. Call it once for each view that shows the job.
    pub fn notify_view<V: View>(mut self, message: fn() -> V::Msg) -> Self {
        self.notifiers
            .push(Box::new(move || crate::notify::<V>(&message())));
        self
    }

    /// The message that reaches the gadget's `update` when the job has
    /// ended, done or not. Without it the job ends silently, and a failure
    /// is a warning in the console.
    pub fn on_end(mut self, message: fn(JobOutcome) -> M) -> Self {
        self.on_end = Some(message);
        self
    }
}

impl<M> Default for JobOptions<M> {
    fn default() -> Self {
        Self::new()
    }
}

/// How often a job that the gadget's stop interrupted is resumed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resume {
    max_retries: u32,
}

impl Resume {
    /// Resume once. When the gadget stops again at the same checkpoint,
    /// the first resume did not get past it, and the job is cleaned up as
    /// [`EndReason::Interrupted`].
    pub fn retry_once() -> Self {
        Self::retries(1)
    }

    /// Resume up to `max_retries` times at the same checkpoint. A resume
    /// that commits a chunk starts the count again. With 0, a job that was
    /// interrupted is cleaned up at once.
    pub fn retries(max_retries: u32) -> Self {
        Self { max_retries }
    }

    pub fn max_retries(&self) -> u32 {
        self.max_retries
    }
}

/// Start the job `J` from `checkpoint`. The first chunk runs in the call
/// that returns this command, and the rest in the calls of the task.
///
/// What an earlier run of `J` left is undone first, with
/// [`EndReason::Cancelled`], in clean-up chunks, so a start also replaces a
/// run that is still going and one that a stopped gadget left behind. The
/// replaced run sends no end message.
pub fn start<J: Job, M: 'static>(checkpoint: J::Checkpoint, options: JobOptions<M>) -> Cmd<M> {
    driver::launch::<J, M>(driver::Launch::Fresh(checkpoint), options)
}

/// Ask the running job `J` to stop. The driver sees the request before its
/// next chunk, which is at most one pause away, and runs the job's clean-up
/// to its end with [`EndReason::Cancelled`]. Nothing happens when `J` is not
/// running in this gadget.
///
/// This is not `Cmd::cancel` on the job's key. That drops the task between
/// two chunks and runs no clean-up.
pub fn cancel<J: Job, M>() -> Cmd<M> {
    driver::cancel_command::<J, M>()
}

/// Continue the job `J` that the gadget's stop interrupted, from the last
/// committed chunk. Call it in the gadget's `start`. A job that ended, or
/// that never ran, is left alone, and so is its row. `policy` says how often
/// the same checkpoint may be interrupted before the job is cleaned up
/// instead.
pub fn resume<J: Job, M: 'static>(policy: Resume, options: JobOptions<M>) -> Cmd<M> {
    match driver::prepare_resume::<J>(policy) {
        Ok(Some(run)) => driver::launch::<J, M>(driver::Launch::Resumed(run), options),
        Ok(None) => Cmd::none(),
        Err(error) => {
            crate::warn!("Could not resume the job {}: {error}", J::KEY);
            Cmd::none()
        }
    }
}

/// What the status table says about the job `J`, or `None` when it never
/// ran. A view calls it in `view` or after a notification.
pub fn status<J: Job>() -> Option<JobStatus> {
    let db = sql_storage::connection();
    match store::load(&|sql, params| db.query(sql, params), J::KEY) {
        Ok(stored) => stored.map(|stored| stored.status),
        Err(error) => {
            crate::warn!("Could not read the status of the job {}: {error}", J::KEY);
            None
        }
    }
}
