// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The size bound of a gadget's database across its opens
//
// The bound itself is `torchsnap_gadget_sql::size`. The migrations of an
// open get room past the file's size, which the bound set after them
// keeps.
//
// The WAL is not counted in the bound. `journal_size_limit` cuts it back at
// the first commit after SQLite started it over, to the limit or to that
// commit's size if it is larger.
// =========================================================

use anyhow::Context as _;
use rusqlite::Connection;
use torchsnap_gadget_sql::size::{as_host, bound, page_size, set_bound};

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

/// [`bound`] on a connection whose gadget authorizer refuses the pragmas.
pub(super) fn bound_as_host(conn: &mut Connection, max_bytes: u64) -> anyhow::Result<()> {
    as_host(conn, |conn| bound(conn, max_bytes))
}

/// Cuts the WAL of `conn` back to `limit` bytes at the first commit after
/// SQLite starts it over.
pub(super) fn limit_wal(conn: &Connection, limit: u64) -> anyhow::Result<()> {
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    conn.pragma_update_and_check(None, "journal_size_limit", limit, |_| Ok(()))
        .context("set journal_size_limit")
}

/// The size bounds as they sit on a connection.
#[cfg(any(test, feature = "test-support"))]
#[derive(Debug, PartialEq, Eq)]
pub struct SizeBounds {
    pub main_pages: u64,
    pub main_page_size: u64,
    pub temp_pages: u64,
    pub temp_page_size: u64,
    pub wal_limit: i64,
}

/// Reads the bounds of a gadget's connection.
#[cfg(any(test, feature = "test-support"))]
pub(super) fn read(conn: &mut Connection) -> anyhow::Result<SizeBounds> {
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
