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
// full", the error SQLite gives for a full disk. The migrations of an open
// get room past the file's size, which the bound set after them keeps.
//
// The WAL is not counted in the bound. `journal_size_limit` cuts it back at
// the first commit after SQLite started it over, to the limit or to that
// commit's size if it is larger.
// =========================================================

use anyhow::Context as _;
use rusqlite::Connection;
use rusqlite::hooks::{AuthContext, Authorization};

/// Sets the bound of the main and the temporary schema of `conn` to
/// `max_bytes` each, in pages of each schema's own size.
pub(super) fn bound(conn: &Connection, max_bytes: u64) -> anyhow::Result<()> {
    set_bound(conn, "main", max_bytes)?;
    set_bound(conn, "temp", max_bytes)
}

/// Bounds `conn` for the migrations of an open: the main schema gets
/// `headroom` past `max_bytes` or past the file's size if it is larger, so
/// an update that adds a table still starts on a full or an oversized
/// database. The temporary schema keeps `max_bytes`.
pub(super) fn bound_for_migrations(
    conn: &Connection,
    max_bytes: u64,
    headroom: u64,
) -> anyhow::Result<()> {
    let pages: i64 = conn
        .pragma_query_value(Some("main"), "page_count", |row| row.get(0))
        .context("read the page count")?;
    let size = u64::try_from(pages)
        .context("a page count is not negative")?
        .saturating_mul(page_size(conn, "main")?);
    set_bound(conn, "main", size.max(max_bytes).saturating_add(headroom))?;
    set_bound(conn, "temp", max_bytes)
}

fn set_bound(conn: &Connection, schema: &str, max_bytes: u64) -> anyhow::Result<()> {
    let pages = i64::try_from(pages_for(max_bytes, page_size(conn, schema)?)).unwrap_or(i64::MAX);
    conn.pragma_update_and_check(Some(schema), "max_page_count", pages, |_| Ok(()))
        .context("set the page count")
}

/// The pages of `page_size` bytes that fit in `max_bytes`, at least one:
/// SQLite reads a count of 0 as a question and sets no bound.
fn pages_for(max_bytes: u64, page_size: u64) -> u64 {
    (max_bytes / page_size.max(1)).max(1)
}

fn page_size(conn: &Connection, schema: &str) -> anyhow::Result<u64> {
    // A pragma that names the temporary schema opens it, so a bound set
    // after it applies to the pager its tables will use.
    let page_size: i64 = conn
        .pragma_query_value(Some(schema), "page_size", |row| row.get(0))
        .context("read the page size")?;
    u64::try_from(page_size).context("a page size is positive")
}

/// [`bound`] on a connection whose gadget authorizer refuses the pragmas.
pub(super) fn bound_as_host(conn: &Connection, max_bytes: u64) -> anyhow::Result<()> {
    as_host(conn, |conn| bound(conn, max_bytes))
}

/// Cuts the WAL of `conn` back to `limit` bytes at the first commit after
/// SQLite starts it over.
pub(super) fn limit_wal(conn: &Connection, limit: u64) -> anyhow::Result<()> {
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    conn.pragma_update_and_check(None, "journal_size_limit", limit, |_| Ok(()))
        .context("set journal_size_limit")
}

/// Runs `work` with the gadget's authorizer off and puts it back
/// afterwards, also when `work` failed.
fn as_host<T>(
    conn: &Connection,
    work: impl FnOnce(&Connection) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    conn.authorizer(None::<fn(AuthContext<'_>) -> Authorization>)
        .context("lift the gadget's SQL allowlists")?;
    let worked = work(conn);
    conn.authorizer(Some(super::policy::authorize_guest))
        .context("install the gadget's SQL allowlists again")?;
    worked
}

/// The size bounds as they sit on a connection.
#[cfg(test)]
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SizeBounds {
    pub main_pages: u64,
    pub main_page_size: u64,
    pub temp_pages: u64,
    pub temp_page_size: u64,
    pub wal_limit: i64,
}

/// Reads the bounds of a gadget's connection.
#[cfg(test)]
pub(super) fn read(conn: &Connection) -> anyhow::Result<SizeBounds> {
    as_host(conn, |conn| {
        let value = |schema, pragma| -> anyhow::Result<i64> {
            conn.pragma_query_value(Some(schema), pragma, |row| row.get(0))
                .with_context(|| format!("read {pragma}"))
        };
        let unsigned = |schema, pragma| -> anyhow::Result<u64> {
            u64::try_from(value(schema, pragma)?).context("a page count is not negative")
        };
        Ok(SizeBounds {
            main_pages: unsigned("main", "max_page_count")?,
            main_page_size: unsigned("main", "page_size")?,
            temp_pages: unsigned("temp", "max_page_count")?,
            temp_page_size: unsigned("temp", "page_size")?,
            wal_limit: value("main", "journal_size_limit")?,
        })
    })
}

#[cfg(test)]
mod tests;
