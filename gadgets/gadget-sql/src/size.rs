// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// How large a gadget's database may grow
//
// `max_page_count` bounds the pages of one schema of one connection; it is
// not stored in the file, so every open sets it again. SQLite never sets it
// below the pages the file already has: a database that grew larger before
// keeps its data and takes no new page. The temporary schema has a pager of
// its own with a page size of its own, so it gets the same bound in bytes
// on its own. A write past the bound fails with "database or disk is
// full", the error SQLite gives for a full disk.
// =========================================================

use anyhow::Context as _;
use rusqlite::Connection;

/// Sets the bound of the main and the temporary schema of `conn` to
/// `max_bytes` each, in pages of each schema's own size.
pub fn bound(conn: &Connection, max_bytes: u64) -> anyhow::Result<()> {
    set_bound(conn, "main", max_bytes)?;
    set_bound(conn, "temp", max_bytes)
}

/// Sets the bound of `schema` of `conn` to `max_bytes`, in pages of the
/// schema's own size.
pub fn set_bound(conn: &Connection, schema: &str, max_bytes: u64) -> anyhow::Result<()> {
    let pages = i64::try_from(pages_for(max_bytes, page_size(conn, schema)?)).unwrap_or(i64::MAX);
    conn.pragma_update_and_check(Some(schema), "max_page_count", pages, |_| Ok(()))
        .context("set the page count")
}

/// The pages of `page_size` bytes that fit in `max_bytes`, at least one:
/// SQLite reads a count of 0 as a question and sets no bound.
fn pages_for(max_bytes: u64, page_size: u64) -> u64 {
    (max_bytes / page_size.max(1)).max(1)
}

/// The page size of `schema` of `conn`.
pub fn page_size(conn: &Connection, schema: &str) -> anyhow::Result<u64> {
    // A pragma that names the temporary schema opens it, so a bound set
    // after it applies to the pager its tables will use.
    let page_size: i64 = conn
        .pragma_query_value(Some(schema), "page_size", |row| row.get(0))
        .context("read the page size")?;
    u64::try_from(page_size).context("a page size is positive")
}

/// Runs `work` under the host's authorizer in place of the gadget's and
/// puts the gadget's back afterwards, also when `work` failed.
///
/// A connection that has an authorizer is given another one, never none:
/// rusqlite keeps the authorizer in SQLite's client data, where setting one
/// after none allocates. On a gadget's connection that allocation counts
/// against the gadget's memory, and a refused one leaves the connection
/// without an authorizer. Replacing one allocates nothing.
pub fn as_host<T>(
    conn: &mut Connection,
    work: impl FnOnce(&Connection) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    conn.authorizer(Some(crate::confine::authorize))
        .context("lift the gadget's SQL allowlists")?;
    let worked = work(conn);
    conn.authorizer(Some(crate::policy::authorize_guest))
        .context("install the gadget's SQL allowlists again")?;
    worked
}

#[cfg(test)]
mod tests;
