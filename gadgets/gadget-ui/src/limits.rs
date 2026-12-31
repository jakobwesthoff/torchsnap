// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The sizes the host allows a gadget's calls. The host enforces them, and
//! the SDK's test fakes hold a gadget's tests to the same values.

/// The most one read gives a gadget: the longest file `filesystem.read`
/// returns, and the most `file-reader.read-at` and `blob.read-at` take.
pub const MAX_READ_BYTES: u64 = 16 * 1024 * 1024;

/// The longest HTTP response body a gadget's request brings in. A
/// request's `max-body-bytes` can lower it, never raise it.
pub const MAX_HTTP_BODY_BYTES: u64 = 16 * 1024 * 1024;

/// The most one SQL query of a gadget may collect.
pub const MAX_SQL_RESULT_BYTES: usize = 64 * 1024 * 1024;

/// The longest value one SQL statement of a gadget may build or read. Some
/// SQL functions take time that grows with the square of it.
pub const MAX_SQL_VALUE_BYTES: usize = 16 * 1024 * 1024;

/// The most columns one SQL statement of a gadget may have: SQLite's own
/// default, the most its build allows.
pub const MAX_SQL_COLUMNS: usize = 2_000;

/// The most one clipboard copy holds over all its formats, and the most all
/// copies that wait for gadgets hold together.
pub const MAX_CHANGE_BYTES: u64 = 512 * 1024 * 1024;

/// The most a list of files of one clipboard copy holds, about 80,000 paths
/// of 100 bytes. Decoded, a list takes many times its size in memory.
pub const MAX_FILE_LIST_BYTES: u64 = 8 * 1024 * 1024;

/// The longest key a gadget stores a blob under.
pub const MAX_BLOB_KEY_BYTES: usize = 128;

/// The most nodes one tree may hold.
pub const MAX_TREE_NODES: usize = 2_000;

/// The most entries of a published catalog. The host refuses a longer
/// list.
pub const MAX_CATALOG_ENTRIES: usize = 20_000;

/// The most rows of one query answer. The host refuses a longer answer.
pub const MAX_QUERY_ROWS: usize = 1_024;

/// The most items one list of a view holds. The host refuses a tree with
/// a longer list. A gadget's longer list reaches it as the excerpt the host
/// asks for, and a `RowSource` builds only the rows of that excerpt. It is
/// the row cap of a virtual list of primitives, which the kit holds.
pub const MAX_LIST_ITEMS: usize = torchsnap_ui_kit::check::MAX_LIST_ROWS;

/// The longest image one view may send. A longer one is never sent and
/// shows the host's placeholder.
pub const MAX_IMAGE_BYTES: u64 = 8 * 1024 * 1024;

/// The largest blob the host draws as a picture. A larger one shows the
/// host's placeholder.
pub const MAX_STORED_IMAGE_BYTES: u64 = 64 * 1024 * 1024;

/// The most image bytes the host keeps for one session: the bytes of every
/// key its trees name, from the tree the launcher shows to the newest.
pub const MAX_LIVE_IMAGE_BYTES: u64 = 32 * 1024 * 1024;

/// The most sections one collection has; the host refuses a tree with more.
pub const MAX_SECTIONS: usize = 4_096;

/// The most points a list or grid may be high, its rows and section
/// headers together: GPUI's scroll offsets are `f32` points, which hit
/// every whole point up to 2^24 and miss them beyond. The host refuses a
/// higher one.
pub const MAX_COLLECTION_POINTS: u32 = 1 << 24;
