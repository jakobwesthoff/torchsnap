// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a gadget's SQL may use, shared by the host (`torchsnap-core`) and
//! the SQL fake of the gadget SDK's `testing` feature: the confinement of
//! every connection, the pragma and function allowlists of a gadget's
//! connection, the replacements of the functions it may not call, the
//! limits of its statements, the size bound of its database, the loop
//! that runs its migrations and the VACUUM the host runs for it. Both sides
//! call these functions on their own connection, so a gadget's tests meet
//! the rules the host keeps. Only the host asks `rebuild` whether a
//! statement is an FTS5 rebuild that gets a time of its own.
//!
//! The crate is empty on WebAssembly: no gadget links SQLite, and its
//! dependencies are for native targets only (`Cargo.toml`).
#![cfg(not(target_family = "wasm"))]

pub mod confine;
pub mod failure;
pub mod internal_index;
pub mod limits;
pub mod migrate;
pub mod overrides;
pub mod policy;
pub mod rebuild;
pub mod size;
pub mod statement;
pub mod vacuum;

use anyhow::Context as _;
use rusqlite::Connection;
use rusqlite::limits::Limit;

/// Puts the rules of a gadget's connection on `conn`: the replacements of
/// the functions it may not call, the allowlists and the depth of
/// triggers. It comes after the pragmas the host sets itself, which the
/// allowlists refuse.
pub fn restrict(conn: &Connection) -> anyhow::Result<()> {
    // Before the allowlists, which refuse `pragma_function_list`, and after
    // the open, when FTS and R*Tree have registered their functions.
    overrides::install(conn).context("replace the functions a gadget may not call")?;
    conn.authorizer(Some(policy::authorize_guest))
        .context("install the gadget's SQL allowlists")?;
    conn.set_limit(Limit::SQLITE_LIMIT_TRIGGER_DEPTH, limits::MAX_TRIGGER_DEPTH)
        .context("limit the depth of triggers")?;
    Ok(())
}
