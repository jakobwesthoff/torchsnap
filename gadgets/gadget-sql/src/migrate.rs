// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Running a gadget's migrations
//
// The pending migrations of an open run in one transaction that this loop
// begins and commits under the host's authorizer, and `user_version`
// counts the migrations that ran, so a migration that fails leaves the
// database as it was. The migration files themselves run under
// `policy::authorize_migration`, which refuses `BEGIN`, `COMMIT`, `END` and
// `ROLLBACK`: a file that committed half-way and failed afterwards would
// keep its writes without counting as run, and add them again at every
// open.
//
// A file runs statement by statement, and `stop` is asked before each: a
// statement without a loop never meets the progress handler, and SQLite
// forgets an interrupt that comes between two statements, so a file of many
// short statements would otherwise run to its end after its caller gave it
// up. The work past `stop` is therefore at most one statement, which
// compiles to at most `limits::MAX_MIGRATION_INSTRUCTIONS`.
// =========================================================

use anyhow::Context as _;
use rusqlite::fallible_iterator::FallibleIterator as _;
use rusqlite::limits::Limit;
use rusqlite::{Batch, Connection};

use crate::limits::{MIGRATION_SIZE_LIMITS, MigrationTooLarge};

/// The counts of migrations a database had run before and after a [`run`]
/// that ran some.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Migrated {
    pub from: usize,
    pub to: usize,
}

/// Runs the migrations of `migrations` (a name for errors, and the SQL)
/// that `conn` has not run yet, and stops before the next statement once
/// `stop` says so. `conn` carries the gadget's authorizer before and after.
/// Returns `None` when this call ran no migration.
pub fn run(
    conn: &mut Connection,
    migrations: &[(&str, &str)],
    stop: &dyn Fn() -> bool,
) -> anyhow::Result<Option<Migrated>> {
    // A look without the write lock, so an open of a database that is up
    // to date takes none.
    let applied = applied(conn, migrations.len())?;
    if applied == migrations.len() {
        return Ok(None);
    }
    // SQLite ends a text at a NUL byte: the rest of the file would never
    // run, and the file would count as run.
    for (name, sql) in &migrations[applied..] {
        if let Some(at) = sql.find('\0') {
            anyhow::bail!("migration {name} holds a NUL byte at byte {at}");
        }
        // A migration's `ALTER TABLE ... ADD CHECK` reaches these as a
        // call's would (`statement.rs`).
        if let Some(function) = crate::statement::alter_function_named(sql) {
            anyhow::bail!(
                "migration {name} names SQLite's internal function {function}, \
                 which a gadget's SQL may not name"
            );
        }
    }
    let previous = set_limits(conn, &MIGRATION_SIZE_LIMITS)?;
    let migrated = migrate(conn, migrations, stop);
    let limits_restored = set_limits(conn, &previous).map(drop);
    let restored = conn
        .authorizer(Some(crate::policy::authorize_guest))
        .context("install the gadget's SQL allowlists again");
    let migrated = migrated?;
    limits_restored.and(restored)?;
    Ok(migrated)
}

/// Sets each of `limits` on `conn` and returns the values they had.
fn set_limits(conn: &Connection, limits: &[(Limit, i32)]) -> anyhow::Result<Vec<(Limit, i32)>> {
    limits
        .iter()
        .map(|&(limit, value)| {
            let previous = conn
                .set_limit(limit, value)
                .with_context(|| format!("set {limit:?}"))?;
            Ok((limit, previous))
        })
        .collect()
}

/// How many of the `declared` migrations `conn` ran before.
fn applied(conn: &Connection, declared: usize) -> anyhow::Result<usize> {
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .context("read the database's user_version")?;
    let applied = usize::try_from(version)
        .with_context(|| format!("the database's user_version {version} is negative"))?;
    if applied > declared {
        anyhow::bail!(
            "the database has run {applied} migrations, more than the {declared} the gadget declares"
        );
    }
    Ok(applied)
}

/// Runs the migrations of `migrations` that have not run in a transaction
/// of its own and sets `user_version` to their count, or rolls back.
fn migrate(
    conn: &mut Connection,
    migrations: &[(&str, &str)],
    stop: &dyn Fn() -> bool,
) -> anyhow::Result<Option<Migrated>> {
    as_host(conn)?;
    // Every batch writes `user_version`, so the transaction takes the
    // write lock up front: a deferred one that read first fails without a
    // retry when another connection wrote meanwhile.
    conn.execute_batch("BEGIN IMMEDIATE")
        .context("begin the migrations' transaction")?;
    run_pending(conn, migrations, stop).map_err(|error| roll_back(conn, error))
}

fn run_pending(
    conn: &mut Connection,
    migrations: &[(&str, &str)],
    stop: &dyn Fn() -> bool,
) -> anyhow::Result<Option<Migrated>> {
    // Another connection to the file, the worker of an open that was given
    // up, may have committed migrations between the first look and the
    // lock, so the count is read again under it.
    let applied = applied(conn, migrations.len())?;
    for (name, sql) in &migrations[applied..] {
        conn.authorizer(Some(crate::policy::authorize_migration))
            .context("install the allowlists of a migration")?;
        run_file(conn, sql, stop).map_err(|error| {
            // SQLite reports a program past the instruction limit as out of
            // memory.
            let too_large = error
                .downcast_ref::<rusqlite::Error>()
                .and_then(rusqlite::Error::sqlite_error_code)
                == Some(rusqlite::ErrorCode::OutOfMemory);
            let error = error.context(format!("run migration {name}"));
            if too_large {
                error.context(MigrationTooLarge)
            } else {
                error
            }
        })?;
        // The authorizer refuses each statement that ends a transaction,
        // and SQLite reports each rollback of its own as the error of the
        // statement that caused it, so nothing ends the transaction here.
        if conn.is_autocommit() {
            anyhow::bail!("migration {name} ended the migrations' transaction");
        }
    }
    as_host(conn)?;
    let version = i64::try_from(migrations.len()).context("count the migrations")?;
    conn.pragma_update(None, "user_version", version)
        .context("count the migrations in user_version")?;
    conn.execute_batch("COMMIT")
        .context("commit the migrations")?;
    Ok((applied < migrations.len()).then_some(Migrated {
        from: applied,
        to: migrations.len(),
    }))
}

/// Runs the statements of `sql` one by one, each stepped once as
/// `Connection::execute_batch` steps it, and asks `stop` before each.
fn run_file(conn: &Connection, sql: &str, stop: &dyn Fn() -> bool) -> anyhow::Result<()> {
    // With a NUL at its end SQLite parses the text in place and counts
    // `SQLITE_LIMIT_SQL_LENGTH` per statement; without it, it copies the
    // whole rest of the file for every statement it prepares.
    let terminated = format!("{sql}\0");
    let mut statements = Batch::new(conn, &terminated);
    loop {
        if stop() {
            anyhow::bail!("the migration was stopped before its end");
        }
        crate::internal_index::forget_recorded();
        let Some(mut statement) = statements.next()? else {
            return Ok(());
        };
        // The statement is prepared and does not run yet.
        if let Some(index) = crate::internal_index::refuse_recorded(conn)? {
            return Err(anyhow::Error::new(index));
        }
        statement.raw_query().next()?;
        // A statement of a migration can make a table an internal one too.
        if let Some(index) = crate::internal_index::refuse_schema_after(conn)? {
            return Err(anyhow::Error::new(index));
        }
    }
}

/// Rolls back the migrations' transaction if it is still open and returns
/// `error`. A rollback that fails adds its error: closing the connection,
/// which a failed open does, rolls back as well.
fn roll_back(conn: &mut Connection, error: anyhow::Error) -> anyhow::Error {
    if conn.is_autocommit() {
        return error;
    }
    let rolled_back = as_host(conn).and_then(|()| {
        conn.execute_batch("ROLLBACK")
            .context("roll back the migrations")
    });
    match rolled_back {
        Ok(()) => error,
        Err(rollback) => error.context(format!("{rollback:#}")),
    }
}

/// Puts the host's authorizer on `conn`, which allows transaction control.
fn as_host(conn: &mut Connection) -> anyhow::Result<()> {
    conn.authorizer(Some(crate::confine::authorize))
        .context("install the host's SQL authorizer")
}

#[cfg(test)]
mod tests;
