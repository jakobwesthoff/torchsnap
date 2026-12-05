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
// =========================================================

use anyhow::Context as _;
use rusqlite::Connection;

/// Runs the migrations of `migrations` (a name for errors, and the SQL)
/// that `conn` has not run yet. `conn` carries the gadget's authorizer
/// before and after.
pub fn run(conn: &Connection, migrations: &[(&str, &str)]) -> anyhow::Result<()> {
    let applied = applied(conn, migrations.len())?;
    let pending = &migrations[applied..];
    if pending.is_empty() {
        return Ok(());
    }
    let migrated = migrate(conn, pending, migrations.len());
    let restored = conn
        .authorizer(Some(crate::policy::authorize_guest))
        .context("install the gadget's SQL allowlists again");
    migrated.and(restored)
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

/// Runs `pending` in a transaction of its own and sets `user_version` to
/// `declared`, or rolls back.
fn migrate(conn: &Connection, pending: &[(&str, &str)], declared: usize) -> anyhow::Result<()> {
    as_host(conn)?;
    // Every batch writes `user_version`, so the transaction takes the
    // write lock up front: a deferred one that read first fails without a
    // retry when another connection wrote meanwhile.
    conn.execute_batch("BEGIN IMMEDIATE")
        .context("begin the migrations' transaction")?;
    run_pending(conn, pending, declared).map_err(|error| roll_back(conn, error))
}

fn run_pending(conn: &Connection, pending: &[(&str, &str)], declared: usize) -> anyhow::Result<()> {
    for (name, sql) in pending {
        conn.authorizer(Some(crate::policy::authorize_migration))
            .context("install the allowlists of a migration")?;
        conn.execute_batch(sql)
            .with_context(|| format!("run migration {name}"))?;
        // The authorizer refuses each statement that ends a transaction,
        // and SQLite reports each rollback of its own as the error of the
        // statement that caused it, so nothing ends the transaction here.
        if conn.is_autocommit() {
            anyhow::bail!("migration {name} ended the migrations' transaction");
        }
    }
    as_host(conn)?;
    let version = i64::try_from(declared).context("count the migrations")?;
    conn.pragma_update(None, "user_version", version)
        .context("count the migrations in user_version")?;
    conn.execute_batch("COMMIT")
        .context("commit the migrations")
}

/// Rolls back the migrations' transaction if it is still open and returns
/// `error`. A rollback that fails adds its error: closing the connection,
/// which a failed open does, rolls back as well.
fn roll_back(conn: &Connection, error: anyhow::Error) -> anyhow::Error {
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
fn as_host(conn: &Connection) -> anyhow::Result<()> {
    conn.authorizer(Some(crate::confine::authorize))
        .context("install the host's SQL authorizer")
}

#[cfg(test)]
mod tests;
