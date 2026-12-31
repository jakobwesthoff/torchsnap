// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a gadget's SQL may use, shared by the host crates and
//! the SQL fake of the gadget SDK's `testing` feature: the confinement of
//! every connection, the pragma and function allowlists of a gadget's
//! connection, the replacements of the functions it may not call, the
//! overwriting of what it deletes, the limits of its statements, the size
//! bound of its database, the loop that runs its migrations, the VACUUM the
//! host runs for it, the batch of one statement over many rows with its
//! transaction rules, and the tables of its blobs. Both sides call these
//! functions on their own connection, so a gadget's tests meet the rules
//! the host keeps.
//!
//! The crate is empty on WebAssembly: no gadget links SQLite, and its
//! dependencies are for native targets only (`Cargo.toml`).
#![cfg(not(target_family = "wasm"))]

pub mod batch;
pub mod blob;
#[cfg(feature = "test-support")]
pub mod blob_cases;
pub mod confine;
pub mod failure;
pub mod internal_index;
pub mod limits;
pub mod migrate;
pub mod overrides;
pub mod policy;
pub mod size;
pub mod statement;
pub mod vacuum;

use anyhow::Context as _;
use rusqlite::Connection;
use rusqlite::limits::Limit;

/// Puts the rules of a gadget's connection on `conn`: the replacements of
/// the functions it may not call, the allowlists and the depth of
/// triggers. It also sets `secure_delete`, so that SQLite writes zeros over
/// what is deleted. The zeros reach the database file with the next
/// checkpoint. The write-ahead log can hold the content longer, until SQLite
/// writes over that part of it, a VACUUM runs or the database closes. A copy
/// SQLite left behind when it reorganised a page can stay until that page is
/// rewritten or a VACUUM runs.
///
/// It comes after the pragmas the host sets itself, which the allowlists
/// refuse.
pub fn restrict(conn: &mut Connection) -> anyhow::Result<()> {
    // Before the allowlists, which refuse the pragma to the gadget and to
    // this function alike. A VACUUM keeps the setting.
    conn.pragma_update_and_check(None, "secure_delete", true, |_| Ok(()))
        .context("overwrite what the gadget deletes")?;
    // Before the allowlists, which refuse `pragma_function_list`, and after
    // the open, when FTS and R*Tree have registered their functions.
    overrides::install(conn).context("replace the functions a gadget may not call")?;
    conn.authorizer(Some(policy::authorize_guest))
        .context("install the gadget's SQL allowlists")?;
    conn.set_limit(Limit::SQLITE_LIMIT_TRIGGER_DEPTH, limits::MAX_TRIGGER_DEPTH)
        .context("limit the depth of triggers")?;
    Ok(())
}

#[cfg(test)]
mod tests;
