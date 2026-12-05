// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Writes the gadget API a build used into the `[gadget]` table of a
//! manifest.
//!
//! The host compares `api` with its own when it enables the gadget and
//! when it reviews an install, so a built gadget always names the API it
//! was built against. The edit keeps the author's comments, spacing and
//! key order: a key that exists changes where it stands, a key that
//! does not is appended to the table.

use toml_edit::{DocumentMut, Item, TableLike, Value};

use crate::error::Error;

/// `text` with `api` set in its `[gadget]` table. Stamping a stamped
/// manifest returns it unchanged.
pub fn stamp_manifest(text: &str, api: &str) -> Result<String, Error> {
    let mut document: DocumentMut = text.parse().map_err(Error::NotToml)?;
    // `as_table_like_mut` takes both `[gadget]` and `gadget = { ... }`.
    let gadget = document
        .get_mut("gadget")
        .and_then(Item::as_table_like_mut)
        .ok_or(Error::NoGadgetTable)?;
    set_string(gadget, "api", api);
    Ok(document.to_string())
}

/// Sets `key` to `value`. An existing value keeps its spacing and the
/// comment on its line.
fn set_string(table: &mut dyn TableLike, key: &str, value: &str) {
    let Some(item) = table.get_mut(key) else {
        table.insert(key, toml_edit::value(value));
        return;
    };
    match item.as_value_mut() {
        Some(current) if current.as_str() == Some(value) => {}
        Some(current) => {
            let decor = current.decor().clone();
            *current = Value::from(value);
            *current.decor_mut() = decor;
        }
        None => *item = toml_edit::value(value),
    }
}

#[cfg(test)]
#[path = "stamp_tests.rs"]
mod tests;
