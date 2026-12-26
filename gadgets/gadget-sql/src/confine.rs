// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Connection Confinement
//
// A gadget's `[storage.sql]` grants its own database file and
// nothing else, but SQLite can open further files from SQL:
// `ATTACH` reads and writes any SQLite file the user can
// access and creates new ones, and `VACUUM INTO` writes a copy
// of the database to any path. Both open the other file
// through an attach, which plain `VACUUM` uses as well, so a
// gadget's own `VACUUM` fails too; the host runs one for it with
// that one attach allowed (`vacuum.rs`).
//
// A few pragmas change SQLite state shared by every
// connection in the process, the host's own stores included.
//
// SQLite runs inside the host process and parses the database
// file there. SQL that writes the structures SQLite parses by
// hand (the schema table through `writable_schema`, the
// internal tables of FTS and R*Tree indexes) can feed that
// parser crafted bytes, which defensive mode refuses.
// =========================================================

use anyhow::{Context, Result};
use rusqlite::config::DbConfig;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::limits::Limit;
use rusqlite::{Connection, ffi};

/// Pragmas whose effect reaches beyond the connection that runs
/// them. `temp_store_directory` (and `data_store_directory`, its
/// Windows counterpart) picks the directory where every
/// connection creates its temporary files. `soft_heap_limit` and
/// `hard_heap_limit` cap the memory of all connections together,
/// so a tiny limit makes every database in the app fail.
const PROCESS_WIDE_PRAGMAS: &[&str] = &[
    "temp_store_directory",
    "data_store_directory",
    "soft_heap_limit",
    "hard_heap_limit",
];

/// Deny attaches, detaches and process-wide pragmas, allow no
/// attached database at all as a second barrier should the
/// authorizer ever be missing, and turn on defensive mode.
pub fn confine_connection(conn: &mut Connection) -> Result<()> {
    conn.set_limit(Limit::SQLITE_LIMIT_ATTACHED, 0)
        .context("limit attached databases")?;
    conn.authorizer(Some(authorize))
        .context("install SQL authorizer")?;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)
        .context("turn on defensive mode")?;
    Ok(())
}

/// SQLite asks this for every action while it prepares a
/// statement; a denied statement fails to prepare with "not
/// authorized" and never runs.
pub fn authorize(ctx: AuthContext<'_>) -> Authorization {
    match ctx.action {
        // rusqlite reports an attach or detach whose argument is
        // not a string literal (`ATTACH ? AS x`, `ATTACH 'a' || 'b'
        // AS x`) as `Unknown` with the raw action code.
        AuthAction::Attach { .. }
        | AuthAction::Detach { .. }
        | AuthAction::Unknown {
            code: ffi::SQLITE_ATTACH | ffi::SQLITE_DETACH,
            ..
        } => Authorization::Deny,
        // SQLite passes the pragma name as written in the statement.
        AuthAction::Pragma { pragma_name, .. }
            if PROCESS_WIDE_PRAGMAS
                .iter()
                .any(|denied| denied.eq_ignore_ascii_case(pragma_name)) =>
        {
            Authorization::Deny
        }
        _ => Authorization::Allow,
    }
}
