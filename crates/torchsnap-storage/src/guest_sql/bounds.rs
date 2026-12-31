// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The bounds of a gadget's statement
//
// A statement of a gadget runs under a deadline, a cap on the
// size of values and results and an abort flag. This module puts
// those bounds on the connection for the length of one statement
// or of the migrations, and takes them off again.
// =========================================================

use std::sync::{Mutex, PoisonError};

use anyhow::{Context as _, Result};
use rusqlite::Connection;
use rusqlite::limits::Limit;
use torchsnap_gadget_sql::limits;

/// The limits a statement of a guest runs under.
#[derive(Debug, Clone)]
pub struct StatementBounds {
    /// The statement is interrupted once this instant has passed.
    pub deadline: std::time::Instant,
    /// The most a query may collect, in bytes.
    pub max_result_bytes: usize,
    /// The longest value a statement may build or read, in bytes.
    pub max_value_bytes: usize,
    /// When this flag is set the statement is interrupted at once, whatever
    /// the deadline says. `None` for a statement nobody can end from outside.
    pub abort: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

impl StatementBounds {
    /// Whether the deadline has passed or the abort is set.
    pub(super) fn ran_out(&self) -> bool {
        std::time::Instant::now() >= self.deadline
            || self
                .abort
                .as_ref()
                .is_some_and(|abort| abort.load(std::sync::atomic::Ordering::SeqCst))
    }
}

/// What a gadget's connection adds to a statement's bounds: `cut`, set
/// when the statement's caller gave it up, and the slot where the
/// connection's busy handler finds the bounds of the statement that runs.
#[derive(Clone, Copy)]
pub(super) struct GuestStatement<'a> {
    pub(super) cut: &'a std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub(super) clock: &'a std::sync::Arc<ClockSlot>,
}

/// The bounds of the running statement, for code that runs inside it:
/// the busy handler of a gadget's connection and its migrations' stop. The
/// slot also holds how the worker waits for a lock and how it looks at the
/// schema after a statement, which both are the same for every statement
/// of the connection.
pub(super) struct ClockSlot {
    clock: Mutex<Option<StatementClock>>,
    seams: WorkerSeams,
}

impl Default for ClockSlot {
    fn default() -> Self {
        Self::new(WorkerSeams::default())
    }
}

impl ClockSlot {
    pub(super) fn new(seams: WorkerSeams) -> Self {
        Self {
            clock: Mutex::new(None),
            seams,
        }
    }

    fn set(&self, clock: Option<StatementClock>) {
        *self.clock.lock().unwrap_or_else(PoisonError::into_inner) = clock;
    }

    /// The bounds of the statement that runs, `None` between statements.
    pub(super) fn current(&self) -> Option<StatementClock> {
        self.clock
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Lets the busy handler of the connection wait one step for a lock.
    pub(super) fn pause_for_lock(&self) {
        self.seams.wait.pause();
    }

    /// The look at the schema that follows a statement of the guest.
    pub(super) fn schema_look(&self) -> SchemaLook {
        self.seams.look
    }
}

/// The two points where the worker of a gadget's database reaches beyond
/// SQLite, which the production values fill and a test replaces.
#[derive(Clone)]
pub(crate) struct WorkerSeams {
    pub(crate) wait: std::sync::Arc<dyn LockWait>,
    pub(crate) look: SchemaLook,
}

impl Default for WorkerSeams {
    fn default() -> Self {
        Self {
            wait: std::sync::Arc::new(super::SleepStep),
            look: torchsnap_gadget_sql::internal_index::refuse_schema_after,
        }
    }
}

/// How a statement waits one step while another connection holds the lock
/// it needs.
pub(crate) trait LockWait: Send + Sync {
    fn pause(&self);
}

/// What follows a statement of the guest that changed the schema: the index
/// or trigger on an internal table of a full-text table it left, if any.
pub(crate) type SchemaLook =
    fn(
        &Connection,
    ) -> rusqlite::Result<Option<torchsnap_gadget_sql::internal_index::InternalIndex>>;

#[derive(Clone)]
pub(super) struct StatementClock {
    deadline: std::time::Instant,
    /// Flags that end the statement at once: the gadget's abort and the
    /// cut of a statement its caller gave up.
    stops: Vec<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    interrupted: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl StatementClock {
    /// Whether the statement must end now.
    pub(super) fn ran_out(&self) -> bool {
        std::time::Instant::now() >= self.deadline
            || self
                .stops
                .iter()
                .any(|stop| stop.load(std::sync::atomic::Ordering::SeqCst))
    }

    /// Records that the statement ended for its bounds, so its error names
    /// them as the progress handler's does.
    pub(super) fn mark_interrupted(&self) {
        self.interrupted
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Runs the migrations of a gadget's database (`migrate`) under `bounds`.
pub(super) fn migrate_bounded<T>(
    conn: &mut Connection,
    bounds: &StatementBounds,
    guest: GuestStatement<'_>,
    migrate: impl FnOnce(&mut Connection) -> Result<T>,
) -> Result<T> {
    let installed =
        InstalledBounds::install(conn, bounds, guest).context("bound the database migrations")?;
    let migrated = installed.report(migrate(conn));
    installed.remove(conn);
    migrated
}

/// Sets each limit of `limits` on `conn` and returns what it was, to put
/// back with [`restore_limits`]. A limit that fails to set puts back the
/// ones set before it.
fn set_limits(conn: &Connection, limits: &[(Limit, i32)]) -> Result<Vec<(Limit, i32)>> {
    let mut previous = Vec::with_capacity(limits.len());
    for &(limit, value) in limits {
        match conn.set_limit(limit, value) {
            Ok(old) => previous.push((limit, old)),
            Err(e) => {
                restore_limits(conn, &previous);
                return Err(e).with_context(|| format!("set {limit:?}"));
            }
        }
    }
    Ok(previous)
}

fn restore_limits(conn: &Connection, previous: &[(Limit, i32)]) {
    for &(limit, value) in previous.iter().rev() {
        torchsnap_base::best_effort::discard(
            conn.set_limit(limit, value),
            "restoring a limit to a value the connection had cannot fail",
        );
    }
}

/// Instructions between two looks at the clock while a bounded statement
/// runs. SQLite counts virtual machine instructions, so the check costs
/// one clock read per this many of them.
const PROGRESS_INTERVAL: std::ffi::c_int = 1000;

/// The limits of a bounded statement as they sit on a connection, with
/// what to put back. It borrows nothing, so a caller that needs `&mut` to
/// the connection in between (the migrations) can still hold it.
struct InstalledBounds {
    previous_limits: Vec<(Limit, i32)>,
    interrupted: std::sync::Arc<std::sync::atomic::AtomicBool>,
    abort: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    clock: std::sync::Arc<ClockSlot>,
}

impl InstalledBounds {
    /// Put `bounds` on `conn`. The cut of `guest` stops the statement like
    /// the abort flag of `bounds` but is not reported as a turn-off: the
    /// worker of a gadget's database sets it for a statement its caller
    /// gave up.
    fn install(
        conn: &mut Connection,
        bounds: &StatementBounds,
        guest: GuestStatement<'_>,
    ) -> Result<Self> {
        let previous_limits = set_limits(conn, &limits::value_limits(bounds.max_value_bytes))?;
        let interrupted = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let deadline = bounds.deadline;
        let flag = std::sync::Arc::clone(&interrupted);
        let abort = bounds.abort.clone();
        let watched = abort.clone();
        let cut = std::sync::Arc::clone(guest.cut);
        let clock = std::sync::Arc::clone(guest.clock);
        clock.set(Some(StatementClock {
            deadline,
            stops: abort.iter().chain([&cut]).cloned().collect(),
            interrupted: std::sync::Arc::clone(&interrupted),
        }));
        let installed = conn.progress_handler(
            PROGRESS_INTERVAL,
            Some(move || {
                let raised = |flag: &std::sync::Arc<std::sync::atomic::AtomicBool>| {
                    flag.load(std::sync::atomic::Ordering::SeqCst)
                };
                let past = watched.as_ref().is_some_and(raised)
                    || raised(&cut)
                    || std::time::Instant::now() >= deadline;
                if past {
                    flag.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                past
            }),
        );
        let this = Self {
            previous_limits,
            interrupted,
            abort,
            clock,
        };
        if let Err(e) = installed {
            this.remove(conn);
            return Err(e).context("install the statement deadline");
        }
        Ok(this)
    }

    /// Put the connection's limits back and take the deadline off.
    fn remove(&self, conn: &mut Connection) {
        self.clock.set(None);
        // Replaced by one that never interrupts, not cleared: rusqlite
        // keeps the handler in SQLite's client data, where setting one after
        // none allocates from the gadget's memory and fails for a gadget at
        // its budget. Replacing one allocates nothing.
        torchsnap_base::best_effort::discard(
            conn.progress_handler(PROGRESS_INTERVAL, Some(|| false)),
            "replacing the handler that is set allocates nothing",
        );
        restore_limits(conn, &self.previous_limits);
    }

    /// Names the deadline as the cause when the statement failed
    /// because it passed.
    fn report<T>(&self, result: Result<T>) -> Result<T> {
        result.map_err(|e| {
            let aborted = self
                .abort
                .as_ref()
                .is_some_and(|abort| abort.load(std::sync::atomic::Ordering::SeqCst));
            if aborted {
                e.context("the statement was stopped because the gadget was turned off")
            } else if self.interrupted.load(std::sync::atomic::Ordering::Relaxed) {
                e.context("the statement ran past the call's time limit")
            } else {
                e
            }
        })
    }
}

/// [`InstalledBounds`] for the length of one statement on a connection
/// that stays borrowed meanwhile and is reached through the guard, with
/// the limits on the size of the statement itself. Migrations do not get
/// those: a migration that seeds a table may compile larger than any
/// statement a call sends.
pub(super) struct BoundsGuard<'conn> {
    conn: &'conn mut Connection,
    installed: InstalledBounds,
    previous_limits: Vec<(Limit, i32)>,
}

impl<'conn> BoundsGuard<'conn> {
    pub(super) fn install(
        conn: &'conn mut Connection,
        bounds: &StatementBounds,
        guest: GuestStatement<'_>,
    ) -> Result<Self> {
        let installed = InstalledBounds::install(conn, bounds, guest)?;
        let previous_limits = match set_limits(conn, &limits::STATEMENT_SIZE_LIMITS) {
            Ok(previous) => previous,
            Err(e) => {
                installed.remove(conn);
                return Err(e);
            }
        };
        Ok(Self {
            conn,
            installed,
            previous_limits,
        })
    }

    pub(super) fn report<T>(&self, result: Result<T>) -> Result<T> {
        self.installed.report(result)
    }

    /// Fails when the statement's deadline has passed, or its abort or cut
    /// is set. SQLite looks at those only inside a statement, so a caller
    /// that runs several statements under one guard asks between them, and
    /// [`BoundsGuard::report`] then names the bound as it does for a
    /// statement.
    pub(super) fn stop_if_out(&self) -> Result<()> {
        let Some(clock) = self.installed.clock.current() else {
            return Ok(());
        };
        if clock.ran_out() {
            clock.mark_interrupted();
            anyhow::bail!("interrupted between two statements");
        }
        Ok(())
    }
}

/// The guarded connection, which the guard holds exclusively to change its
/// handler and limits.
impl std::ops::Deref for BoundsGuard<'_> {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        self.conn
    }
}

impl std::ops::DerefMut for BoundsGuard<'_> {
    fn deref_mut(&mut self) -> &mut Connection {
        self.conn
    }
}

impl Drop for BoundsGuard<'_> {
    fn drop(&mut self) {
        restore_limits(self.conn, &self.previous_limits);
        self.installed.remove(self.conn);
    }
}

#[cfg(test)]
mod tests;
