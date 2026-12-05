// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// SqlStorageCap
//
// What a gadget's SQL storage is: the database file and the
// migrations that bring it to the gadget's schema. The cap
// opens nothing itself. Each instance of the gadget opens its
// own connection through `open` when the gadget starts, so a
// gadget that is off holds no database and its migrations
// never run while the app starts. The binary gate is encoded
// by the Option on ProvisionedCaps. Resource handle lifecycle
// (handle_reps, ResourceTable) is managed by the WASM bridge,
// not by this cap.
// =========================================================

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use anyhow::Result;

use torchsnap_host_api::gadget_status::HostNoteKind;
use torchsnap_storage::{GivenUpChange, GivenUpWorkers, GuestDatabase, StatementBounds};

// =========================================================
// SqlStorageConfig
// =========================================================

/// Configuration for constructing a `SqlStorageCap`. Contains
/// the migration SQL content (already read from the gadget
/// source). The `db_path` is a provisioning concern computed
/// by the host from the gadget ID and app data directory.
pub struct SqlStorageConfig {
    pub migrations: Vec<String>,
    /// The size the database may grow to (`[storage.sql] max-size`).
    pub max_bytes: u64,
}

/// `bytes` in the largest binary unit that divides it.
fn size_text(bytes: u64) -> String {
    const KIB: u64 = 1024;
    match bytes {
        b if b.is_multiple_of(KIB * KIB * KIB) => format!("{} GiB", b / (KIB * KIB * KIB)),
        b if b.is_multiple_of(KIB * KIB) => format!("{} MiB", b / (KIB * KIB)),
        b => format!("{} KiB", b / KIB),
    }
}

/// The gadget's card and console while a statement it gave up still runs.
const GIVEN_UP_RUNNING: &str = "A SQL statement that ran past its time limit is still running \
                                and keeps a processor core busy. The gadget's database opens \
                                again when it ends.";

/// The gadget's console when that statement ended, `ran_for` after it was
/// given up.
fn given_up_ended(ran_for: Duration) -> String {
    format!(
        "The SQL statement that ran past its time limit ended after {} s. \
         The gadget can be turned on again.",
        ran_for.as_secs()
    )
}

// =========================================================
// SqlStorageCap
// =========================================================

pub struct SqlStorageCap {
    db_path: PathBuf,
    migrations: Vec<String>,
    /// How long the migrations of one `open` may run.
    migration_limit: Duration,
    /// The size the database and its temporary tables may grow to.
    max_bytes: u64,
    /// The workers of this gadget's database that a call gave up and that
    /// still run their statement.
    given_up: Arc<GivenUpWorkers>,
    /// The host's notes about the gadget, set once its host knows them.
    host_notes: std::sync::OnceLock<torchsnap_host_api::gadget_status::HostNotes>,
    /// Run once by the next `open`, right before the migrations start, so a
    /// test can turn the gadget off while they run.
    #[cfg(any(test, feature = "test-support"))]
    before_migrations: std::sync::Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl SqlStorageCap {
    pub fn new(db_path: PathBuf, migrations: Vec<String>, migration_limit: Duration) -> Self {
        Self {
            db_path,
            migrations,
            migration_limit,
            max_bytes: torchsnap_storage::DatabaseLimits::GADGET.max_bytes,
            given_up: Arc::default(),
            host_notes: std::sync::OnceLock::new(),
            #[cfg(any(test, feature = "test-support"))]
            before_migrations: std::sync::Mutex::new(None),
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn set_before_migrations(&self, hook: Box<dyn FnOnce() + Send>) {
        *self.before_migrations.lock().expect("not poisoned") = Some(hook);
    }

    /// The cap with `max_bytes` as the size its database may grow to.
    #[must_use]
    pub fn with_database_bound(self, max_bytes: u64) -> Self {
        Self { max_bytes, ..self }
    }

    /// Hand the storage the host's notes about its gadget. The first
    /// handle stays; the host gives each gadget one. A statement this
    /// gadget gives up from here on shows as a note while it runs.
    pub fn set_host_notes(&self, notes: torchsnap_host_api::gadget_status::HostNotes) {
        let for_workers = notes.clone();
        if self.host_notes.set(notes).is_err() {
            return;
        }
        self.given_up.listen(move |change| match change {
            GivenUpChange::Running => {
                for_workers.set(HostNoteKind::SqlWorker, GIVEN_UP_RUNNING);
            }
            GivenUpChange::Ended { ran_for } => {
                for_workers.clear(HostNoteKind::SqlWorker, &given_up_ended(ran_for));
            }
        });
    }

    /// The host's notes about the storage's gadget, once its host set them.
    pub fn host_notes(&self) -> Option<&torchsnap_host_api::gadget_status::HostNotes> {
        self.host_notes.get()
    }

    /// Where the gadget's database lives.
    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    /// Opens a connection to the gadget's database, creating the file if
    /// needed, and runs the migrations it has not run yet. The migrations
    /// are gadget SQL, so they run under a guest statement's limits, with
    /// the migration limit as their deadline.
    ///
    /// While a statement this gadget's database gave up still runs, the
    /// database does not open: a gadget turned on again would otherwise add
    /// a second such statement next to the first.
    pub fn open(&self) -> Result<GuestDatabase> {
        self.open_cut_by(None)
    }

    /// [`SqlStorageCap::open`] whose migrations end when `abort` is set,
    /// for the start of a gadget that the user can turn off meanwhile.
    pub fn open_cut_by(&self, abort: Option<&Arc<AtomicBool>>) -> Result<GuestDatabase> {
        if self.given_up.running() > 0 {
            anyhow::bail!("the gadget's previous SQL statement is still ending");
        }
        #[cfg(any(test, feature = "test-support"))]
        if let Some(hook) = self.before_migrations.lock().expect("not poisoned").take() {
            hook();
        }
        let bounds = StatementBounds {
            deadline: Instant::now() + self.migration_limit,
            max_result_bytes: torchsnap_gadget_ui::limits::SQL_RESULT_BYTES,
            abort: abort.cloned(),
        };
        let database = GuestDatabase::open(
            &self.db_path,
            self.migrations.clone(),
            bounds,
            Arc::clone(&self.given_up),
            torchsnap_storage::DatabaseLimits {
                max_bytes: self.max_bytes,
                ..torchsnap_storage::DatabaseLimits::GADGET
            },
        )
        .map_err(torchsnap_storage::GuestSqlError::into_anyhow)
        .inspect_err(|error| self.record_refused_schema(error))?;
        self.warn_when_past_the_bound(&database);
        Ok(database)
    }

    /// A database whose schema names one of SQLite's internal `ALTER TABLE`
    /// functions, or has an index on an internal table of a full-text table,
    /// does not open, so the gadget does not start; its console says why,
    /// beside the reason its card shows.
    fn record_refused_schema(&self, error: &anyhow::Error) {
        let refused = if let Some(refused) =
            error.downcast_ref::<torchsnap_gadget_sql::statement::SchemaNamesAlterFunction>()
        {
            refused.to_string()
        } else if let Some(refused) =
            error.downcast_ref::<torchsnap_gadget_sql::internal_index::InternalIndex>()
        {
            refused.to_string()
        } else {
            return;
        };
        if let Some(notes) = self.host_notes.get() {
            torchsnap_console::record!(notes.console(), Error, "gadget.cap.sql"; "{refused}");
        }
    }

    /// A database larger than its bound, after an update lowered it, keeps
    /// its data and takes no new page, so a write that needs one fails as
    /// on a full disk. The gadget's console says why.
    fn warn_when_past_the_bound(&self, database: &GuestDatabase) {
        const MIB: u64 = 1024 * 1024;
        let Some(notes) = self.host_notes.get() else {
            return;
        };
        let Ok(taken) = database.database_bytes() else {
            return;
        };
        if taken <= self.max_bytes {
            return;
        }
        torchsnap_console::record!(
            notes.console(),
            Warn,
            "gadget.cap.sql";
            "The gadget's database takes {} MiB, more than the {} its manifest allows. It \
             keeps its data, but writes that need more room fail with \"database or disk is \
             full\" until the gadget deletes rows and runs VACUUM.",
            taken.div_ceil(MIB),
            size_text(self.max_bytes)
        );
    }
}

#[cfg(test)]
#[path = "sql_storage_tests.rs"]
mod tests;
