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

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, mpsc};
use std::time::{Duration, Instant};

use anyhow::Context as _;
use rusqlite::Connection;
use torchsnap_base::blob::ReadBounds;
use torchsnap_gadget_sql::batch::{AfterRollback, RolledBack, RolledBackBySqlite};
use torchsnap_gadget_sql::limits::{MigrationTooLarge, TOO_LARGE};
pub use torchsnap_gadget_sql::migrate::Migrated;

use super::SqlValue;
use super::sql_storage::SchemaNotChecked;
use super::sql_storage::{execute_looking, open_confined, query_map_looking};
use bounds::{BoundsGuard, ClockSlot, GuestStatement, migrate_bounded};

pub(crate) mod alloc;
mod blob;
pub(crate) mod bounds;
mod busy;
mod size;

pub(crate) use busy::SleepStep;

pub use blob::{BlobWriter, PutBlobError};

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

/// How often a waiting caller looks at the abort flag.
const ABORT_POLL_INTERVAL: Duration = Duration::from_millis(10);

/// The most one value of a job of the blob tables may hold: room for a row
/// with a full chunk.
const MAX_BLOB_ROW_BYTES: usize = 2 * 1024 * 1024;

/// How long a statement the host itself sends (the rollback of a
/// transaction the gadget left open) may run.
const HOST_STATEMENT_TIMEOUT: Duration = Duration::from_secs(2);

/// How long dropping a database waits for its worker to close the
/// connection.
const CLOSE_TIMEOUT: Duration = Duration::from_millis(500);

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

/// Marks a statement whose allocation the gadget's memory budget refused.
#[derive(Debug, thiserror::Error)]
#[error("the gadget's memory budget refused an allocation")]
struct BudgetRefused;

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

/// Marks the failure of a batch with the row it stopped at, so the row
/// travels through the worker's `anyhow` answer.
#[derive(Debug)]
struct StoppedAtRow(Option<usize>);

impl std::fmt::Display for StoppedAtRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            Some(row) => write!(f, "batch row {row}"),
            None => f.write_str("batch"),
        }
    }
}

impl std::error::Error for StoppedAtRow {}

/// How a transaction of the gadget begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransactionMode {
    /// SQLite takes its write lock with the first write.
    Deferred,
    /// SQLite takes its write lock at once.
    Immediate,
}

/// Names one transaction that a gadget holds, so a handle of a transaction
/// that ended cannot end the next one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransactionId(u64);

// =========================================================
// Given-up workers
//
// A worker whose statement was given up runs on until SQLite returns,
// which a function call over long values can make hours. Its gadget's
// database does not open again meanwhile, so the gadget cannot start, and
// the worker holds a core. The listener hears when the first given-up
// worker of a database starts running and when the last one ends, so the
// host can show it on the gadget's card and in its console.
// =========================================================

/// What the listener of [`GivenUpWorkers`] hears.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GivenUpChange {
    /// A given-up worker runs, and none did before.
    Running,
    /// The last given-up worker ended, `ran_for` after it was given up.
    Ended { ran_for: Duration },
}

/// The workers of one gadget's database that were given up and still run.
/// The gadget's SQL cap refuses to open the database while one does, so a
/// gadget turned on again cannot add a second. The default has no listener
/// and only counts.
#[derive(Default)]
pub struct GivenUpWorkers {
    running: Mutex<usize>,
    listener: Option<Box<dyn Fn(GivenUpChange) + Send + Sync>>,
}

impl GivenUpWorkers {
    /// Workers whose changes `listener` hears.
    pub fn listening(listener: impl Fn(GivenUpChange) + Send + Sync + 'static) -> Self {
        Self {
            running: Mutex::default(),
            listener: Some(Box::new(listener)),
        }
    }

    /// How many given-up workers still run.
    pub fn running(&self) -> usize {
        *self.lock()
    }

    // The listener runs while `running` is held, so the end of the last
    // worker is never heard before the start that came first. The callers
    // hold their worker's mutex too; the listener takes neither.

    fn started(&self) {
        let mut running = self.lock();
        *running += 1;
        if *running == 1 {
            self.tell(GivenUpChange::Running);
        }
    }

    fn ended(&self, given_up_at: Instant) {
        let mut running = self.lock();
        *running = running.saturating_sub(1);
        if *running == 0 {
            self.tell(GivenUpChange::Ended {
                ran_for: given_up_at.elapsed(),
            });
        }
    }

    fn tell(&self, change: GivenUpChange) {
        if let Some(listener) = &self.listener {
            listener(change);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, usize> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

// =========================================================
// The worker's state, shared with the handle
// =========================================================

#[derive(Clone, Copy, PartialEq, Eq)]
enum Worker {
    Working,
    /// A caller gave a statement up. The worker ends after it.
    Abandoned,
    Exited,
}

struct Shared {
    worker: Mutex<Worker>,
    /// Set when the worker ended without answering.
    unusable: AtomicBool,
    /// The workers of this gadget that were given up and still run.
    given_up: Arc<GivenUpWorkers>,
    /// When a caller gave this worker's statement up.
    given_up_at: OnceLock<Instant>,
    /// Set from the worker once the connection is open, so a caller that
    /// gives the migrations up can interrupt them.
    interrupt: Mutex<Option<rusqlite::InterruptHandle>>,
    /// The transaction the gadget holds as a resource, 0 for none. The
    /// worker clears it when the transaction ended, and keeps it while
    /// `rolled_back` waits for the gadget to end it.
    transaction: std::sync::atomic::AtomicU64,
    /// Set when SQLite rolled back the gadget's transaction after one of
    /// its statements failed, until the gadget ends the transaction:
    /// the one `transaction` names, or one it began with a statement when
    /// that is 0.
    rolled_back: AtomicBool,
    /// The last number handed to a transaction.
    last_transaction: std::sync::atomic::AtomicU64,
}

impl Shared {
    fn worker(&self) -> std::sync::MutexGuard<'_, Worker> {
        self.worker.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn given_up(&self) -> bool {
        self.unusable.load(Ordering::SeqCst) || *self.worker() == Worker::Abandoned
    }

    /// The transaction SQLite rolled back that the gadget has not ended.
    fn rolled_back(&self) -> Option<RolledBack> {
        if !self.rolled_back.load(Ordering::SeqCst) {
            return None;
        }
        Some(if self.transaction.load(Ordering::SeqCst) == 0 {
            RolledBack::Begun
        } else {
            RolledBack::Held
        })
    }

    /// Forgets the transaction SQLite rolled back, which the gadget ended.
    fn end_rolled_back(&self) {
        self.rolled_back.store(false, Ordering::SeqCst);
        self.transaction.store(0, Ordering::SeqCst);
    }

    /// Refuses a call that cannot end the gadget's transaction (a batch, a
    /// begin, a vacuum) while SQLite's rollback of it is not ended.
    fn refuse_rolled_back(&self) -> anyhow::Result<()> {
        match self.rolled_back() {
            Some(rolled_back) => Err(anyhow::Error::new(rolled_back.refusal())),
            None => Ok(()),
        }
    }

    /// The answer to the gadget's statement `sql` while SQLite's rollback
    /// of its transaction is not ended, `None` when there is none. A
    /// statement ends only a transaction the gadget began with one.
    fn answer_rolled_back(&self, sql: &str) -> Option<anyhow::Result<()>> {
        let answer = match self.rolled_back()? {
            RolledBack::Held => Err(RolledBack::Held.refusal()),
            RolledBack::Begun => match torchsnap_gadget_sql::batch::after_rollback(sql) {
                AfterRollback::Ended => {
                    self.end_rolled_back();
                    Ok(())
                }
                AfterRollback::EndedFailing(error) => {
                    self.end_rolled_back();
                    Err(error)
                }
                AfterRollback::Refused(error) => Err(error),
            },
        };
        Some(answer.map_err(anyhow::Error::new))
    }
}

/// Ends the worker's bookkeeping however the worker ends, a panic included:
/// a given-up worker leaves the count of the ones still running.
struct ExitMark(Arc<Shared>);

impl Drop for ExitMark {
    fn drop(&mut self) {
        let mut worker = self.0.worker();
        if *worker == Worker::Abandoned {
            let given_up_at = self
                .0
                .given_up_at
                .get()
                .copied()
                .unwrap_or_else(Instant::now);
            self.0.given_up.ended(given_up_at);
        }
        *worker = Worker::Exited;
    }
}

/// Work for the worker, with the slot where the connection's busy handler
/// and the migrations find the bounds of the statement that runs.
type Job = Box<dyn FnOnce(&mut Connection, &Arc<ClockSlot>) + Send>;

// =========================================================
// GuestDatabase
// =========================================================

/// A gadget's connection to its database, held by a worker thread.
pub struct GuestDatabase {
    jobs: Option<mpsc::Sender<Job>>,
    shared: Arc<Shared>,
    /// The memory the worker's connection holds of SQLite's.
    owner: Arc<alloc::Owner>,
    /// The size the database may grow to.
    max_bytes: u64,
    /// What the open migrated.
    migrated: Option<Migrated>,
    /// Disconnects when the worker has closed the connection and ended.
    exited: Mutex<mpsc::Receiver<()>>,
}

impl GuestDatabase {
    /// Opens the database at `db_path` on a new worker and runs the
    /// `migrations` it has not run yet under `bounds`. A worker that is
    /// given up counts in `given_up` until it ends. The connection
    /// and the file keep to `limits`.
    pub fn open(
        db_path: &Path,
        migrations: Vec<String>,
        bounds: StatementBounds,
        given_up: Arc<GivenUpWorkers>,
        limits: DatabaseLimits,
    ) -> Result<Self, GuestSqlError> {
        Self::open_with(
            db_path,
            migrations,
            bounds,
            given_up,
            limits,
            WorkerSeams::default(),
        )
    }

    /// [`GuestDatabase::open`] with the way the worker waits for a lock and
    /// looks at the schema given.
    pub(crate) fn open_with(
        db_path: &Path,
        migrations: Vec<String>,
        bounds: StatementBounds,
        given_up: Arc<GivenUpWorkers>,
        limits: DatabaseLimits,
        seams: WorkerSeams,
    ) -> Result<Self, GuestSqlError> {
        // On the caller's thread, which names no owner: what SQLite
        // allocates once per process when it initializes is nobody's.
        alloc::ensure_installed().map_err(GuestSqlError::Failed)?;
        let owner = alloc::Owner::new(limits.memory_budget);
        let shared = Arc::new(Shared {
            worker: Mutex::new(Worker::Working),
            unusable: AtomicBool::new(false),
            given_up,
            given_up_at: OnceLock::new(),
            interrupt: Mutex::new(None),
            transaction: std::sync::atomic::AtomicU64::new(0),
            rolled_back: AtomicBool::new(false),
            last_transaction: std::sync::atomic::AtomicU64::new(0),
        });
        let (jobs, job_queue) = mpsc::channel::<Job>();
        let (exit_signal, exited) = mpsc::channel::<()>();
        let (reply, answer) = mpsc::channel();
        let cut = Arc::new(AtomicBool::new(false));

        let path = db_path.to_path_buf();
        let worker_shared = Arc::clone(&shared);
        let worker_bounds = bounds.clone();
        let worker_cut = Arc::clone(&cut);
        let worker_owner = Arc::clone(&owner);
        let clock = Arc::new(ClockSlot::new(seams));
        let worker_clock = Arc::clone(&clock);
        std::thread::Builder::new()
            .name("torchsnap-sql".into())
            .spawn(move || {
                // Dropped last, after the connection: the handle's drop
                // waits for the disconnect to know the file is closed.
                let _exit_signal = exit_signal;
                let _exit_mark = ExitMark(Arc::clone(&worker_shared));
                let _charge = alloc::charge_thread_to(Arc::clone(&worker_owner));
                let clock = worker_clock;
                let opened = charged(&worker_owner, || {
                    open_and_migrate(
                        &path,
                        &migrations,
                        &worker_bounds,
                        &worker_cut,
                        &worker_shared,
                        &clock,
                        &limits,
                    )
                });
                let mut conn = match opened {
                    Ok((conn, migrated)) => {
                        torchsnap_base::best_effort::discard(
                            reply.send(Ok(migrated)),
                            "the opener gave up",
                        );
                        conn
                    }
                    Err(error) => {
                        torchsnap_base::best_effort::discard(
                            reply.send(Err(error)),
                            "the opener gave up",
                        );
                        return;
                    }
                };
                serve(&mut conn, &job_queue, &worker_shared, &clock);
                // The connection's memory goes back to its owner before the
                // thread stops charging to it.
                drop(conn);
            })
            .map_err(|error| {
                GuestSqlError::Failed(
                    anyhow::Error::new(error).context("start the database's thread"),
                )
            })?;

        let mut database = Self {
            jobs: Some(jobs),
            shared,
            owner,
            max_bytes: limits.max_bytes,
            migrated: None,
            exited: Mutex::new(exited),
        };
        database.migrated = database.await_answer(&answer, &bounds, &cut)?;
        Ok(database)
    }

    /// The migrations the open ran, or `None` when it had none to run.
    pub fn migrated(&self) -> Option<Migrated> {
        self.migrated
    }

    /// Runs a statement that changes data and returns the rows it changed.
    pub fn execute(
        &self,
        sql: String,
        params: Vec<SqlValue>,
        bounds: StatementBounds,
    ) -> Result<usize, GuestSqlError> {
        self.refuse_while_transaction_is_open(&sql)?;
        let ends_transaction = torchsnap_gadget_sql::batch::transaction_end(&sql).is_some();
        let shared = Arc::clone(&self.shared);
        self.run_ending(bounds, ends_transaction, move |conn, bounds, guest| {
            if let Some(answer) = shared.answer_rolled_back(&sql) {
                return answer.map(|()| 0);
            }
            let guard = BoundsGuard::install(conn, bounds, guest)?;
            let executed = execute_looking(&guard, &sql, &params, guest.clock.schema_look());
            guard.report(executed)
        })
    }

    /// Runs `sql`, one INSERT, UPDATE, DELETE or REPLACE statement, once for
    /// each of `rows`, prepared once, and returns the rows it changed. See
    /// [`torchsnap_gadget_sql::batch::execute_batch`] for what a failing
    /// row leaves behind. The batch looks at its bounds between two rows.
    pub fn execute_batch(
        &self,
        sql: String,
        rows: Vec<Vec<SqlValue>>,
        bounds: StatementBounds,
    ) -> Result<usize, BatchError> {
        let shared = Arc::clone(&self.shared);
        let ran = self.run(bounds, move |conn, bounds, guest| {
            shared.refuse_rolled_back()?;
            let guard = BoundsGuard::install(conn, bounds, guest)?;
            let ran = torchsnap_gadget_sql::batch::execute_batch(
                &guard,
                &sql,
                rows.iter()
                    .map(|row| rusqlite::params_from_iter(row.iter())),
                || guard.stop_if_out(),
            );
            guard
                .report(ran.map_err(|failure| failure.error.context(StoppedAtRow(failure.row))))
                .map(|changed| usize::try_from(changed).unwrap_or(usize::MAX))
        });
        ran.map_err(|error| {
            let row = match &error {
                GuestSqlError::Failed(error) => error
                    .downcast_ref::<StoppedAtRow>()
                    .and_then(|stopped| stopped.0),
                _ => None,
            };
            BatchError { row, error }
        })
    }

    /// Begins a transaction that the gadget holds as a resource. It fails
    /// while any transaction is open, the gadget's own `BEGIN` included.
    pub fn begin(
        &self,
        mode: TransactionMode,
        bounds: StatementBounds,
    ) -> Result<TransactionId, GuestSqlError> {
        let id = self.shared.last_transaction.fetch_add(1, Ordering::SeqCst) + 1;
        let shared = Arc::clone(&self.shared);
        self.run(bounds, move |conn, bounds, guest| {
            shared.refuse_rolled_back()?;
            if !conn.is_autocommit() {
                return Err(anyhow::Error::new(refusal(
                    "a transaction is already open: end it before beginning another",
                )));
            }
            let guard = BoundsGuard::install(conn, bounds, guest)?;
            let began = guard.execute_batch(match mode {
                TransactionMode::Deferred => "BEGIN DEFERRED",
                TransactionMode::Immediate => "BEGIN IMMEDIATE",
            });
            guard.report(began.context("begin the transaction"))?;
            shared.transaction.store(id, Ordering::SeqCst);
            Ok(TransactionId(id))
        })
    }

    /// Commits the transaction `id`. A commit that fails leaves the
    /// transaction open for the gadget to roll back, unless SQLite rolled
    /// it back before: the commit then fails and ends it.
    pub fn commit(
        &self,
        transaction: TransactionId,
        bounds: StatementBounds,
    ) -> Result<(), GuestSqlError> {
        self.end_transaction(transaction, "COMMIT", bounds)
    }

    /// Rolls the transaction `id` back.
    pub fn rollback(
        &self,
        transaction: TransactionId,
        bounds: StatementBounds,
    ) -> Result<(), GuestSqlError> {
        self.end_transaction(transaction, "ROLLBACK", bounds)
    }

    fn end_transaction(
        &self,
        transaction: TransactionId,
        statement: &'static str,
        bounds: StatementBounds,
    ) -> Result<(), GuestSqlError> {
        let shared = Arc::clone(&self.shared);
        self.run_ending(bounds, true, move |conn, bounds, guest| {
            if shared.transaction.load(Ordering::SeqCst) != transaction.0 {
                return Err(anyhow::Error::new(refusal("the transaction has ended")));
            }
            if shared.rolled_back().is_some() {
                shared.end_rolled_back();
                return match statement {
                    "ROLLBACK" => Ok(()),
                    _ => Err(anyhow::Error::new(
                        torchsnap_gadget_sql::batch::commit_after_rollback(),
                    )),
                };
            }
            let guard = BoundsGuard::install(conn, bounds, guest)?;
            let ended = guard.execute_batch(statement);
            guard.report(ended.with_context(|| format!("{statement} the transaction")))
        })
    }

    /// Rolls the transaction `id` back because the gadget let go of its
    /// handle without ending it, and returns whether it was still open. A
    /// transaction that ended, one SQLite rolled back, or a database that
    /// was given up has nothing to roll back.
    pub fn end_dropped(&self, transaction: TransactionId) -> Result<bool, GuestSqlError> {
        if self.shared.transaction.load(Ordering::SeqCst) != transaction.0 {
            return Ok(false);
        }
        self.rollback_open_transaction()
    }

    /// Refuses a statement that begins, ends or nests a transaction while
    /// the gadget holds one as a resource. One that SQLite rolled back
    /// refuses every statement on the worker
    /// ([`Shared::answer_rolled_back`]).
    fn refuse_while_transaction_is_open(&self, sql: &str) -> Result<(), GuestSqlError> {
        if self.shared.transaction.load(Ordering::SeqCst) == 0
            || self.shared.rolled_back.load(Ordering::SeqCst)
        {
            return Ok(());
        }
        torchsnap_gadget_sql::batch::refuse_transaction_control(sql)
            .map_err(|error| GuestSqlError::Failed(anyhow::Error::new(error)))
    }

    /// Runs a query and returns its rows. While SQLite's rollback of the
    /// gadget's transaction is not ended, a query is refused like any other
    /// statement: it would read the database without the transaction's
    /// writes while the gadget takes them for still there.
    pub fn query(
        &self,
        sql: String,
        params: Vec<SqlValue>,
        bounds: StatementBounds,
    ) -> Result<Vec<Vec<SqlValue>>, GuestSqlError> {
        self.refuse_while_transaction_is_open(&sql)?;
        let ends_transaction = torchsnap_gadget_sql::batch::transaction_end(&sql).is_some();
        let shared = Arc::clone(&self.shared);
        self.run_ending(bounds, ends_transaction, move |conn, bounds, guest| {
            if let Some(answer) = shared.answer_rolled_back(&sql) {
                return answer.map(|()| Vec::new());
            }
            let guard = BoundsGuard::install(conn, bounds, guest)?;
            let queried = query_map_looking(
                &guard,
                &sql,
                &params,
                Some(bounds),
                guest.clock.schema_look(),
                |row| Ok(row.columns().to_vec()),
            );
            guard.report(queried)
        })
    }

    /// Runs SQLite's `VACUUM` for the gadget under `bounds`, as a statement
    /// of the gadget runs (`torchsnap_gadget_sql::vacuum`).
    pub fn vacuum(&self, bounds: StatementBounds) -> Result<(), GuestSqlError> {
        let max_bytes = self.max_bytes;
        let shared = Arc::clone(&self.shared);
        self.run(bounds, move |conn, bounds, guest| {
            shared.refuse_rolled_back()?;
            let mut guard = BoundsGuard::install(conn, bounds, guest)?;
            let vacuumed = torchsnap_gadget_sql::vacuum::vacuum(&mut guard);
            let vacuumed = guard.report(vacuumed);
            drop(guard);
            vacuumed?;
            // A database that was past its bound kept its pages; once the
            // VACUUM shrank it, the bound applies as far as the file allows.
            size::bound_as_host(conn, max_bytes).context("bound the vacuumed database")
        })
    }

    /// The bytes the database takes: its pages times their size.
    pub fn database_bytes(&self) -> Result<u64, GuestSqlError> {
        let bounds = StatementBounds {
            deadline: Instant::now() + HOST_STATEMENT_TIMEOUT,
            max_result_bytes: 0,
            max_value_bytes: 0,
            abort: None,
        };
        self.run(bounds, |conn, _bounds, _guest| {
            let pragma = |name: &str| -> anyhow::Result<u64> {
                let value: i64 = conn
                    .pragma_query_value(Some("main"), name, |row| row.get(0))
                    .with_context(|| format!("read {name}"))?;
                u64::try_from(value).context("a page count and size are positive")
            };
            Ok(pragma("page_count")?.saturating_mul(pragma("page_size")?))
        })
    }

    /// Rolls back a transaction the gadget began with its own `BEGIN` and
    /// left open, and returns whether one was open. A database that was
    /// given up has nothing to roll back here: its worker closes the
    /// connection, and closing rolls back. A transaction SQLite rolled back
    /// is ended without a statement, and was not open.
    pub fn rollback_open_transaction(&self) -> Result<bool, GuestSqlError> {
        if self.shared.given_up() {
            return Ok(false);
        }
        let bounds = StatementBounds {
            deadline: Instant::now() + HOST_STATEMENT_TIMEOUT,
            max_result_bytes: 0,
            max_value_bytes: 0,
            abort: None,
        };
        let shared = Arc::clone(&self.shared);
        self.run_ending(bounds, true, move |conn, _bounds, _guest| {
            if shared.rolled_back().is_some() {
                shared.end_rolled_back();
                return Ok(false);
            }
            if conn.is_autocommit() {
                return Ok(false);
            }
            conn.execute_batch("ROLLBACK")
                .context("roll back the open transaction")?;
            Ok(true)
        })
    }

    /// Sends `work` to the worker and waits for its answer within `bounds`.
    /// `work` ends no transaction of the gadget.
    fn run<T: Send + 'static>(
        &self,
        bounds: StatementBounds,
        work: impl FnOnce(&mut Connection, &StatementBounds, GuestStatement<'_>) -> anyhow::Result<T>
        + Send
        + 'static,
    ) -> Result<T, GuestSqlError> {
        self.run_ending(bounds, false, work)
    }

    /// [`GuestDatabase::run`] for `work` that may end the gadget's
    /// transaction (`ends_transaction`): its failure is the failure of
    /// that end, not a rollback by SQLite.
    fn run_ending<T: Send + 'static>(
        &self,
        bounds: StatementBounds,
        ends_transaction: bool,
        work: impl FnOnce(&mut Connection, &StatementBounds, GuestStatement<'_>) -> anyhow::Result<T>
        + Send
        + 'static,
    ) -> Result<T, GuestSqlError> {
        if self.shared.given_up() {
            return Err(GuestSqlError::Unusable);
        }
        // A statement whose give-up time has already passed is given up
        // before it reaches the worker. Sent on, it would race the worker's
        // answer, and giving it up would leave the database unusable for a
        // statement that never ran.
        if Instant::now() >= bounds.deadline + ABORT_GRACE {
            return Err(GuestSqlError::Abandoned { turned_off: false });
        }
        let cut = Arc::new(AtomicBool::new(false));
        let answer = self.send(bounds.clone(), ends_transaction, &cut, work)?;
        self.await_answer(&answer, &bounds, &cut)
    }

    /// Queues `work` for the worker as a job that `cut` belongs to, and
    /// returns where its answer arrives. Every job that runs for a gadget
    /// goes through here, so a rollback by SQLite is recorded whoever meets
    /// it.
    fn send<T: Send + 'static>(
        &self,
        job_bounds: StatementBounds,
        ends_transaction: bool,
        cut: &Arc<AtomicBool>,
        work: impl FnOnce(&mut Connection, &StatementBounds, GuestStatement<'_>) -> anyhow::Result<T>
        + Send
        + 'static,
    ) -> Result<mpsc::Receiver<anyhow::Result<T>>, GuestSqlError> {
        let jobs = self.jobs.as_ref().ok_or(GuestSqlError::Unusable)?;
        let (reply, answer) = mpsc::channel();
        let job_cut = Arc::clone(cut);
        let owner = Arc::clone(&self.owner);
        let shared = Arc::clone(&self.shared);
        let job: Job = Box::new(move |conn: &mut Connection, clock: &Arc<ClockSlot>| {
            let guest = GuestStatement {
                cut: &job_cut,
                clock,
            };
            let in_transaction = !conn.is_autocommit();
            let mut result = charged(&owner, || work(conn, &job_bounds, guest));
            // A transaction that ended under `work` either was ended by it
            // or was rolled back by SQLite when `work` failed
            // (`torchsnap_gadget_sql::batch` lists when). The gadget's next
            // statements would then run outside any transaction, so it
            // learns of the rollback and must end the transaction first.
            if in_transaction && conn.is_autocommit() {
                if result.is_err() && !ends_transaction {
                    shared.rolled_back.store(true, Ordering::SeqCst);
                    result = result.map_err(|error| error.context(RolledBackBySqlite));
                } else {
                    shared.transaction.store(0, Ordering::SeqCst);
                }
            }
            torchsnap_base::best_effort::discard(
                reply.send(result),
                "the caller gave the statement up",
            );
        });
        if jobs.send(job).is_err() {
            self.shared.unusable.store(true, Ordering::SeqCst);
            return Err(GuestSqlError::Unusable);
        }
        Ok(answer)
    }

    /// Sends `work`, which only reads, to the worker and waits for its
    /// answer within `bounds`. A caller that stops waiting cuts its own job
    /// and leaves the database usable, unlike a given-up statement: a picture
    /// that waits behind a vacuum must not cost the gadget its database.
    fn read<T: Send + 'static>(
        &self,
        bounds: &ReadBounds,
        work: impl FnOnce(&mut Connection, &StatementBounds, GuestStatement<'_>) -> anyhow::Result<T>
        + Send
        + 'static,
    ) -> Result<T, ReadError> {
        if self.shared.given_up() {
            return Err(ReadError::Gone);
        }
        let bounds = StatementBounds {
            deadline: bounds.deadline,
            max_result_bytes: MAX_BLOB_ROW_BYTES,
            max_value_bytes: MAX_BLOB_ROW_BYTES,
            abort: bounds.abort.clone(),
        };
        if bounds.ran_out() {
            return Err(ReadError::Stopped);
        }
        let cut = Arc::new(AtomicBool::new(false));
        let answer = self
            .send(bounds.clone(), false, &cut, move |conn, bounds, guest| {
                // The progress handler looks at the cut only every few
                // instructions, so a job that was still queued asks first.
                anyhow::ensure!(
                    !guest.cut.load(Ordering::SeqCst),
                    "the caller stopped waiting before the read began"
                );
                work(conn, bounds, guest)
            })
            .map_err(|_unusable| ReadError::Gone)?;
        loop {
            let left = bounds.deadline.saturating_duration_since(Instant::now());
            match answer.recv_timeout(ABORT_POLL_INTERVAL.min(left)) {
                Ok(Ok(value)) => return Ok(value),
                // Another caller gave the database up, so this job never
                // answers usefully, and waiting longer would not help.
                Ok(Err(_)) | Err(mpsc::RecvTimeoutError::Timeout) if self.shared.given_up() => {
                    return Err(ReadError::Gone);
                }
                // The bounds that end the wait also stop the job, so its
                // failure can arrive first.
                Ok(Err(_)) if bounds.ran_out() => return Err(ReadError::Stopped),
                Ok(Err(error)) => return Err(ReadError::Failed(self.failed(error))),
                Err(mpsc::RecvTimeoutError::Timeout) if bounds.ran_out() => {
                    cut.store(true, Ordering::SeqCst);
                    return Err(ReadError::Stopped);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    self.shared.unusable.store(true, Ordering::SeqCst);
                    return Err(ReadError::Gone);
                }
            }
        }
    }

    /// Waits for the answer of the job that `cut` belongs to, until the
    /// deadline of `bounds` or its abort, plus the grace; then gives the
    /// job up.
    fn await_answer<T>(
        &self,
        answer: &mpsc::Receiver<anyhow::Result<T>>,
        bounds: &StatementBounds,
        cut: &Arc<AtomicBool>,
    ) -> Result<T, GuestSqlError> {
        let mut give_up_at = bounds.deadline + ABORT_GRACE;
        let mut turned_off = false;
        loop {
            let now = Instant::now();
            let aborted = bounds
                .abort
                .as_ref()
                .is_some_and(|abort| abort.load(Ordering::SeqCst));
            if aborted && !turned_off {
                turned_off = true;
                give_up_at = give_up_at.min(now + ABORT_GRACE);
            }
            if now >= give_up_at {
                // An answer that came in the last step is taken: a write
                // that committed is not reported as given up.
                if let Ok(result) = answer.try_recv() {
                    return result.map_err(|error| self.failed(error));
                }
                return Err(self.abandon(cut, turned_off));
            }
            match answer.recv_timeout(ABORT_POLL_INTERVAL.min(give_up_at - now)) {
                Ok(result) => return result.map_err(|error| self.failed(error)),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    self.shared.unusable.store(true, Ordering::SeqCst);
                    return Err(GuestSqlError::Unusable);
                }
            }
        }
    }

    fn failed(&self, error: anyhow::Error) -> GuestSqlError {
        // A statement that left an index on an internal table of a
        // full-text table in the schema: a rebuild over it can abort the
        // process, so the database is not used again, and the next open
        // refuses it.
        // A look at the schema that failed leaves it unknown the same way.
        if error
            .downcast_ref::<torchsnap_gadget_sql::internal_index::InternalIndex>()
            .is_some()
            || error.downcast_ref::<SchemaNotChecked>().is_some()
        {
            self.shared.unusable.store(true, Ordering::SeqCst);
        }
        if error.downcast_ref::<BudgetRefused>().is_some() {
            return GuestSqlError::OutOfMemory {
                budget: self.owner.budget(),
            };
        }
        // SQLite reports a statement past its instruction limit as out of
        // memory too, and a refusal of the system's allocator looks the
        // same; neither is the gadget's memory budget. A migration's
        // statement carries the text of its own limit already.
        if error.downcast_ref::<MigrationTooLarge>().is_none() && is_out_of_memory(&error) {
            return GuestSqlError::Failed(error.context(TOO_LARGE));
        }
        GuestSqlError::Failed(error)
    }

    /// Bytes of SQLite memory the connection holds.
    #[cfg(test)]
    pub(crate) fn memory_used(&self) -> usize {
        self.owner.used()
    }

    /// Charges the connection with memory no block holds until `room`
    /// bytes are left of its budget, and returns how much it charged.
    #[cfg(test)]
    pub(crate) fn leave_room(&self, room: usize) -> usize {
        let held = self
            .owner
            .budget()
            .saturating_sub(self.owner.used())
            .saturating_sub(room);
        self.owner.hold(held);
        held
    }

    /// Takes back what [`GuestDatabase::leave_room`] charged.
    #[cfg(test)]
    pub(crate) fn give_back(&self, held: usize) {
        self.owner.unhold(held);
    }

    /// The size bounds that sit on the worker's connection.
    #[cfg(any(test, feature = "test-support"))]
    pub fn size_bounds(&self) -> size::SizeBounds {
        let bounds = StatementBounds {
            deadline: Instant::now() + HOST_STATEMENT_TIMEOUT,
            max_result_bytes: 0,
            max_value_bytes: 0,
            abort: None,
        };
        self.run(bounds, |conn, _bounds, _guest| size::read(conn))
            .expect("the worker reads its own pragmas")
    }

    /// Whether each function `name` that SQLite lists on the worker's
    /// connection is SQLite's own, with its number of arguments. The
    /// gadget's allowlists refuse `pragma_function_list`, so it is read as
    /// the host.
    #[cfg(test)]
    pub(crate) fn functions_listed(&self, name: &'static str) -> Vec<(bool, i32)> {
        let bounds = StatementBounds {
            deadline: Instant::now() + HOST_STATEMENT_TIMEOUT,
            max_result_bytes: 0,
            max_value_bytes: 0,
            abort: None,
        };
        self.run(bounds, move |conn, _bounds, _guest| {
            torchsnap_gadget_sql::size::as_host(conn, |conn| {
                let mut statement =
                    conn.prepare("SELECT builtin, narg FROM pragma_function_list WHERE name = ?1")?;
                let listed = statement
                    .query_map([name], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(listed)
            })
        })
        .expect("the worker lists its functions")
    }

    /// How many allocations the connection's budget refused so far.
    #[cfg(test)]
    pub(crate) fn memory_refusals(&self) -> usize {
        self.owner.refusals()
    }

    /// Gives the running job up. The worker stops at its next look at
    /// `cut` or the interrupt, and ends after the job.
    fn abandon(&self, cut: &Arc<AtomicBool>, turned_off: bool) -> GuestSqlError {
        {
            let mut worker = self.shared.worker();
            match *worker {
                Worker::Working => {
                    *worker = Worker::Abandoned;
                    torchsnap_base::best_effort::discard(
                        self.shared.given_up_at.set(Instant::now()),
                        "a worker is given up once",
                    );
                    self.shared.given_up.started();
                }
                Worker::Abandoned => {}
                // The worker ended between the last look and now without an
                // answer, so it failed.
                Worker::Exited => {
                    self.shared.unusable.store(true, Ordering::SeqCst);
                    return GuestSqlError::Unusable;
                }
            }
        }
        // The flag first: SQLite forgets an interrupt that comes while no
        // statement runs, between two statements of a migration for one,
        // and the flag stops the next statement at its first look.
        cut.store(true, Ordering::SeqCst);
        if let Some(interrupt) = self
            .shared
            .interrupt
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
        {
            interrupt.interrupt();
        }
        GuestSqlError::Abandoned { turned_off }
    }

    /// Sends a held job to the worker without waiting for it, as a caller
    /// that unwound would leave it. The job holds the worker like a
    /// statement SQLite cannot interrupt, until `release` gets a message or
    /// its sender is dropped.
    #[cfg(test)]
    pub(crate) fn start_unwaited_held(&self, release: mpsc::Receiver<()>) {
        let job: Job = Box::new(move |_conn: &mut Connection, _clock: &Arc<ClockSlot>| {
            torchsnap_base::best_effort::discard(release.recv(), "a dropped sender releases too");
        });
        self.jobs
            .as_ref()
            .expect("the queue is open")
            .send(job)
            .expect("the worker runs");
    }

    /// Runs a job that holds the worker like a statement SQLite cannot
    /// interrupt, until `release` gets a message or its sender is dropped.
    /// It goes through the same wait and give-up as a statement, so a test
    /// sees what a given-up statement leaves while it runs, and decides
    /// when it ends instead of waiting for a real statement to finish.
    #[cfg(any(test, feature = "test-support"))]
    pub fn run_held(
        &self,
        bounds: StatementBounds,
        release: mpsc::Receiver<()>,
    ) -> Result<(), GuestSqlError> {
        self.run(bounds, move |_conn, _bounds, _guest| {
            torchsnap_base::best_effort::discard(release.recv(), "a dropped sender releases too");
            Ok(())
        })
    }

    /// Runs a job that panics on the worker.
    #[cfg(any(test, feature = "test-support"))]
    pub fn run_panicking(&self) -> Result<(), GuestSqlError> {
        self.run(
            StatementBounds {
                deadline: Instant::now() + HOST_STATEMENT_TIMEOUT,
                max_result_bytes: 0,
                max_value_bytes: 0,
                abort: None,
            },
            |_conn, _bounds, _guest| -> anyhow::Result<()> { panic!("a job fails in the host") },
        )
    }

    /// Waits until the worker has ended, for tests that watch a given-up
    /// statement end.
    #[cfg(any(test, feature = "test-support"))]
    pub fn wait_exited(&self, limit: Duration) -> bool {
        matches!(
            self.exited
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .recv_timeout(limit),
            Err(mpsc::RecvTimeoutError::Disconnected)
        )
    }
}

impl Drop for GuestDatabase {
    fn drop(&mut self) {
        // Closing the queue ends a worker that waits for a job.
        drop(self.jobs.take());
        if self.shared.given_up() {
            return;
        }
        let exited = self
            .exited
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .recv_timeout(CLOSE_TIMEOUT);
        if matches!(exited, Err(mpsc::RecvTimeoutError::Timeout)) {
            log::warn!(
                waited_ms = CLOSE_TIMEOUT.as_millis() as u64;
                "Stopped waiting for a gadget's database to close after {} ms; its thread ends on its own",
                CLOSE_TIMEOUT.as_millis()
            );
        }
    }
}

// =========================================================
// The worker
// =========================================================

/// Runs `work` and marks its failure as the budget's when it failed out of
/// memory and the budget refused an allocation meanwhile: SQLite reports
/// that the same as a failure of the system's allocator. SQLite makes do
/// without some allocations (a page cache's first batch of pages), so a
/// refusal alone does not make a failure for another reason the budget's.
fn charged<T>(owner: &alloc::Owner, work: impl FnOnce() -> anyhow::Result<T>) -> anyhow::Result<T> {
    let refused_before = owner.refusals();
    match work() {
        Err(error) if owner.refusals() > refused_before && is_out_of_memory(&error) => {
            Err(error.context(BudgetRefused))
        }
        other => other,
    }
}

/// Whether SQLite reported `error` as out of memory.
fn is_out_of_memory(error: &anyhow::Error) -> bool {
    error
        .chain()
        .filter_map(|cause| cause.downcast_ref::<rusqlite::Error>())
        .any(|cause| cause.sqlite_error_code() == Some(rusqlite::ErrorCode::OutOfMemory))
}

/// Opens the connection with the guest's allowlists and runs the
/// migrations. `clock` is where the busy handler and the migrations' stop
/// find the bounds of the statement that runs.
fn open_and_migrate(
    path: &Path,
    migrations: &[String],
    bounds: &StatementBounds,
    cut: &Arc<AtomicBool>,
    shared: &Shared,
    clock: &Arc<ClockSlot>,
    limits: &DatabaseLimits,
) -> anyhow::Result<(Connection, Option<Migrated>)> {
    let mut conn = open_confined(path)?;
    // Before the gadget runs anything on it (`statement.rs` in
    // `torchsnap-gadget-sql` says why).
    if let Some(function) = torchsnap_gadget_sql::statement::schema_alter_function(&conn)
        .context("read the database's schema")?
    {
        return Err(anyhow::Error::new(
            torchsnap_gadget_sql::statement::SchemaNamesAlterFunction { function },
        ));
    }
    // An index on an internal table of a full-text table, which an older
    // host let a gadget create (`internal_index.rs`).
    if let Some(index) = torchsnap_gadget_sql::internal_index::schema_index_on_internal_table(&conn)
        .context("read the database's schema")?
    {
        return Err(anyhow::Error::new(index));
    }
    // Set while no authorizer refuses the pragmas.
    size::limit_wal(&conn, limits.wal_limit).context("limit the size of the WAL")?;
    size::bound_for_migrations(&conn, limits.max_bytes, limits.migration_headroom)
        .context("bound the database's size for its migrations")?;
    // After the headroom is set, so a full database still takes the tables,
    // and before `restrict`, which refuses their names.
    torchsnap_gadget_sql::blob::create_tables(&mut conn)?;
    torchsnap_gadget_sql::restrict(&mut conn)?;
    // The connection holds a pointer to `clock` from here; the worker drops
    // the connection before its `clock`.
    busy::install(&conn, clock).context("install the wait for a lock")?;
    *shared
        .interrupt
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(conn.get_interrupt_handle());
    // The host has the migrations' text only, so a failing one is named by
    // its place in the manifest's list, counted from 1.
    let names: Vec<String> = (1..=migrations.len()).map(|n| n.to_string()).collect();
    let named: Vec<(&str, &str)> = names
        .iter()
        .map(String::as_str)
        .zip(migrations.iter().map(String::as_str))
        .collect();
    let migrated = migrate_bounded(&mut conn, bounds, GuestStatement { cut, clock }, |conn| {
        // The bounds of the migrations sit in `clock` while they run; one
        // that ran out marks itself, so the error names the deadline or
        // the turn-off as the progress handler's does.
        let stop = || {
            clock.current().is_some_and(|bounds| {
                let out = bounds.ran_out();
                if out {
                    bounds.mark_interrupted();
                }
                out
            })
        };
        torchsnap_gadget_sql::migrate::run(conn, &named, &stop).context("run database migrations")
    })?;
    // SQLite never lowers the bound below the pages the file has, so what
    // the migrations added stays and nothing more can be added.
    size::bound_as_host(&mut conn, limits.max_bytes)
        .context("bound the database's size for the gadget")?;
    Ok((conn, migrated))
}

/// Runs jobs until the queue closes or a job is given up. The connection
/// closes when this returns, and an open transaction rolls back with it.
fn serve(
    conn: &mut Connection,
    job_queue: &mpsc::Receiver<Job>,
    shared: &Shared,
    clock: &Arc<ClockSlot>,
) {
    while let Ok(job) = job_queue.recv() {
        job(conn, clock);
        if shared.given_up() {
            return;
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "read_tests.rs"]
mod read;

#[cfg(test)]
#[path = "batch_tests.rs"]
mod batch;

#[cfg(test)]
#[path = "rolled_back_tests.rs"]
mod rolled_back;

/// The tests of the function replacements of `torchsnap_gadget_sql` on a
/// gadget's connection.
#[cfg(test)]
#[path = "overrides_on_a_connection_tests.rs"]
mod overrides_on_a_connection;
