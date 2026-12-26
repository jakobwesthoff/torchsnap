// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// A VACUUM of a gadget's database, run by the host
//
// A gadget's own `VACUUM` fails: SQLite copies the database into a
// transient database it attaches with `ATTACH ''`, and the confinement
// refuses every attach and allows no attached database. When the gadget
// asks the host for a VACUUM, the host lifts exactly that for the one
// statement: one attached database, and an authorizer that allows an
// attach of the empty name and asks the gadget's authorizer for every
// other action. Both go back when the VACUUM ends, however it ends.
// =========================================================

use anyhow::Context as _;
use rusqlite::hooks::{AuthContext, Authorization};
use rusqlite::limits::Limit;
use rusqlite::{Connection, ffi};

use crate::limits::MIGRATION_SIZE_LIMITS;

/// Runs SQLite's `VACUUM` on `conn`, a gadget's connection, and then cuts
/// the WAL back. The statement runs under whatever bounds the caller put
/// on `conn`; the copy back into the database and the checkpoint after it
/// are steps no deadline stops, in time that grows with the database.
pub fn vacuum(conn: &mut Connection) -> anyhow::Result<()> {
    vacuum_with(conn, crate::policy::authorize_vacuum)
}

/// [`vacuum`] with `authorizer` in place of the VACUUM's own, for a test
/// that watches what SQLite asks.
pub(crate) fn vacuum_with<F>(conn: &mut Connection, authorizer: F) -> anyhow::Result<()>
where
    F: FnMut(AuthContext<'_>) -> Authorization + Send + 'static,
{
    let scope = Scope::enter(conn, authorizer)?;
    let vacuumed = scope
        .conn
        .execute_batch("VACUUM")
        .context("vacuum the database");
    let left = scope.leave();
    vacuumed?;
    left?;
    // In WAL mode the VACUUM wrote the whole database into the WAL. Its
    // commit usually checkpointed it already; this one also truncates the
    // WAL. The database is vacuumed whatever the checkpoint answers (busy
    // or interrupted): a later checkpoint cuts the WAL instead.
    // SAFETY: the handle is `conn`'s, which runs no statement now; null
    // asks for no frame counts.
    let _checkpointed = unsafe {
        ffi::sqlite3_wal_checkpoint_v2(
            conn.handle(),
            c"main".as_ptr(),
            ffi::SQLITE_CHECKPOINT_TRUNCATE,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    Ok(())
}

/// What the VACUUM lifts on the gadget's connection, and puts back when it
/// leaves or is dropped: the attach limit, the size limits of a statement
/// and the authorizer.
struct Scope<'conn> {
    conn: &'conn mut Connection,
    previous: Vec<(Limit, i32)>,
    left: bool,
}

impl<'conn> Scope<'conn> {
    fn enter<F>(conn: &'conn mut Connection, authorizer: F) -> anyhow::Result<Self>
    where
        F: FnMut(AuthContext<'_>) -> Authorization + Send + 'static,
    {
        let mut scope = Self {
            conn,
            previous: Vec::new(),
            left: false,
        };
        // `sqlite3RunVacuum` attaches its transient database as
        // `ATTACH '' AS vacuum_<random>`, which the limit of 0 refuses. It
        // runs the schema's `CREATE` statements again, which a migration
        // may have written longer than a call's statement may be.
        let lifted =
            std::iter::once((Limit::SQLITE_LIMIT_ATTACHED, 1)).chain(MIGRATION_SIZE_LIMITS);
        for (limit, value) in lifted {
            let previous = scope
                .conn
                .set_limit(limit, value)
                .with_context(|| format!("set {limit:?} for the VACUUM"))?;
            scope.previous.push((limit, previous));
        }
        scope
            .conn
            .authorizer(Some(authorizer))
            .context("install the VACUUM's authorizer")?;
        Ok(scope)
    }

    fn leave(mut self) -> anyhow::Result<()> {
        self.left = true;
        self.restore()
    }

    fn restore(&mut self) -> anyhow::Result<()> {
        let authorizer = self
            .conn
            .authorizer(Some(crate::policy::authorize_guest))
            .context("install the gadget's SQL allowlists again");
        let limits = self.previous.iter().try_for_each(|&(limit, value)| {
            self.conn
                .set_limit(limit, value)
                .map(drop)
                .with_context(|| format!("restore {limit:?}"))
        });
        authorizer.and(limits)
    }
}

impl Drop for Scope<'_> {
    /// A scope that was not left, when `enter` failed half-way or the
    /// VACUUM panicked, still puts the gadget's rules back.
    fn drop(&mut self) {
        if !self.left {
            let _restored_as_far_as_possible = self.restore();
        }
    }
}

#[cfg(test)]
mod tests;
