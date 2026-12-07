// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Storage Infrastructure
//
// Generic storage primitives shared across gadgets. File-
// based blob storage uses a sharded directory layout; SQL
// storage (added later) provides structured per-gadget
// databases.
// =========================================================

mod file_storage;
mod guest_sql;
mod sql_storage;

pub use file_storage::{FileStorage, StorageKey};
pub use guest_sql::LONG_SQL_TIMEOUT;
pub use guest_sql::{
    BatchError, DatabaseLimits, GivenUpChange, GivenUpWorkers, GuestDatabase, GuestSqlError,
    MAX_GADGET_MEMORY_BYTES, SqlMemoryBound, TransactionId, TransactionMode,
};
// TODO(re-export): add `SqlRow` here when callers outside this module need direct row access.
pub use sql_storage::RowTooLarge;
#[cfg(any(test, feature = "test-support"))]
pub use sql_storage::raw_connection;
pub use sql_storage::{SqlStorage, SqlTransaction, SqlValue, StatementBounds};
