// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Storage Infrastructure
//
// The storage primitives of the host. `FileStorage` keeps blobs
// in a sharded directory layout, `SqlStorage` is the database of
// the host's own stores and of the built-in gadgets, and
// `GuestDatabase` is the database of a WASM gadget.
// =========================================================

mod file_storage;
mod guest_sql;
mod sql_storage;

pub use file_storage::{FileStorage, StorageKey};
pub use guest_sql::{
    BatchError, BlobWriter, DatabaseLimits, GivenUpChange, GivenUpWorkers, GuestDatabase,
    GuestSqlError, MAX_GADGET_MEMORY_BYTES, PutBlobError, ReadError, SqlMemoryBound, TransactionId,
    TransactionMode,
};
pub use guest_sql::{LONG_SQL_TIMEOUT, Migrated, StatementBounds};
pub use sql_storage::RowTooLarge;
#[cfg(any(test, feature = "test-support"))]
pub use sql_storage::raw_connection;
pub use sql_storage::{SqlRow, SqlStorage, SqlTransaction, SqlValue};
