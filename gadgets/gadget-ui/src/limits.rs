// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The sizes the host allows a gadget's calls. The host enforces them, and
//! the SDK's test fakes hold a gadget's tests to the same values.

/// The longest file a gadget's `filesystem` read returns.
pub const FILE_READ_BYTES: u64 = 16 * 1024 * 1024;

/// The longest HTTP response body a gadget's request brings in. A
/// request's `max-body-size` can lower it, never raise it.
pub const HTTP_BODY_BYTES: u64 = 16 * 1024 * 1024;

/// The most one SQL query of a gadget may collect, and the longest value
/// one statement may build.
pub const SQL_RESULT_BYTES: usize = 16 * 1024 * 1024;

/// The most columns one SQL statement of a gadget may have: SQLite's own
/// default, the most its build allows.
pub const SQL_COLUMNS: usize = 2_000;

/// The largest file a gadget's SQL database may grow to by the gadget's
/// own writes, and the most its temporary tables may take besides. A write
/// past it fails with "database or disk is full". The migrations of a
/// gadget update may grow the file 16 MiB past it, or past the file's size
/// if that is larger.
pub const SQL_DATABASE_BYTES: u64 = 256 * 1024 * 1024;

/// The most nodes one tree may hold.
pub const TREE_NODES: usize = 2_000;

/// The most items one list of a view holds; the host cuts the rest. A
/// gadget that reads its items from a store asks for no more than this.
pub const LIST_ITEMS: usize = 512;

/// The longest image one view may send. A longer one is never sent and
/// shows the host's placeholder.
pub const IMAGE_BYTES: u64 = 8 * 1024 * 1024;

/// The most image bytes the host keeps for one session: the bytes of every
/// key its trees name, from the tree the launcher shows to the newest.
pub const LIVE_IMAGE_BYTES: u64 = 32 * 1024 * 1024;
