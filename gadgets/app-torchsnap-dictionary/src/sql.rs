// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The calls of the gadget's database that the import and the search make.
//!
//! The import and the search take this trait instead of the SDK's handle,
//! so a test can fail a statement at a chosen point, which the host's own
//! fake does not offer. The handle implements it by forwarding.

use torchsnap_gadget_sdk::sql_storage::SqlHandle;
pub use torchsnap_gadget_sdk::sql_storage::{SqlError, SqlValue};

pub trait Sql {
    fn execute(&self, sql: &str, params: &[SqlValue]) -> Result<u64, SqlError>;
    fn query(&self, sql: &str, params: &[SqlValue]) -> Result<Vec<Vec<SqlValue>>, SqlError>;
    fn vacuum(&self) -> Result<(), SqlError>;
}

impl Sql for SqlHandle {
    fn execute(&self, sql: &str, params: &[SqlValue]) -> Result<u64, SqlError> {
        SqlHandle::execute(self, sql, params)
    }

    fn query(&self, sql: &str, params: &[SqlValue]) -> Result<Vec<Vec<SqlValue>>, SqlError> {
        SqlHandle::query(self, sql, params)
    }

    fn vacuum(&self) -> Result<(), SqlError> {
        SqlHandle::vacuum(self)
    }
}

/// A chunk of a job runs inside its transaction, which has no vacuum: the
/// file shrinks in a call of its own.
impl Sql for torchsnap_gadget_sdk::jobs::Tx<'_> {
    fn execute(&self, sql: &str, params: &[SqlValue]) -> Result<u64, SqlError> {
        torchsnap_gadget_sdk::jobs::Tx::execute(self, sql, params)
    }

    fn query(&self, sql: &str, params: &[SqlValue]) -> Result<Vec<Vec<SqlValue>>, SqlError> {
        torchsnap_gadget_sdk::jobs::Tx::query(self, sql, params)
    }

    fn vacuum(&self) -> Result<(), SqlError> {
        Err(SqlError::InvalidStatement(
            "a vacuum cannot run inside a transaction".to_owned(),
        ))
    }
}

/// The text of the first column of the first row, if any.
pub fn first_text(rows: &[Vec<SqlValue>]) -> Option<&str> {
    match rows.first()?.first()? {
        SqlValue::Text(text) => Some(text),
        _ => None,
    }
}

/// A value of the `meta` table, if the key is set.
pub fn meta_get(db: &impl Sql, key: &str) -> Result<Option<String>, SqlError> {
    let rows = db.query(
        "SELECT value FROM meta WHERE key = ?",
        &[SqlValue::Text(key.to_owned())],
    )?;
    Ok(first_text(&rows).map(str::to_owned))
}
