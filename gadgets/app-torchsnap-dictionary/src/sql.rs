// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `meta` table's reads, and the SDK's SQL types the gadget names.

use torchsnap_gadget_sdk::sql_storage::SqlHandle;
pub use torchsnap_gadget_sdk::sql_storage::{SqlError, SqlValue};

/// A value of the `meta` table, if the key is set.
pub fn meta_get(db: &SqlHandle, key: &str) -> Result<Option<String>, SqlError> {
    let row = db.query_one(
        "SELECT value FROM meta WHERE key = ?",
        &[SqlValue::Text(key.to_owned())],
    )?;
    Ok(row.and_then(|row| row.text(0).map(str::to_owned)))
}
