// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Typed accessors for the host's `settings::get` interface.
//!
//! The WIT boundary hands gadgets JSON-encoded strings so any
//! TOML-compatible value shape can cross without inventing a
//! dedicated variant. These helpers fold the JSON parse into
//! the same call site where the key is named, so gadget code
//! reads more like direct struct access:
//!
//! ```ignore
//! let verbose: bool = settings::get_or("verbose", false);
//! let greeting: String =
//!     settings::get_or_else("greeting", || "(unset)".into());
//! ```
//!
//! `get` returns `None` for both "unset" and "present but
//! failed to parse into `T`".

use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::imports::settings as settings_host;

/// Fetch a setting and attempt to decode it as `T`.
///
/// Returns `None` when the key is unset OR when the stored
/// JSON doesn't deserialize into `T`. For a hard default that
/// doesn't care about the parse failure distinction, prefer
/// [`get_or`] / [`get_or_else`].
pub fn get<T: DeserializeOwned>(key: &str) -> Option<T> {
    serde_json::from_str(&settings_host::get(key)?).ok()
}

/// Fetch a setting or fall back to `default`.
pub fn get_or<T: DeserializeOwned>(key: &str, default: T) -> T {
    get(key).unwrap_or(default)
}

/// Fetch a setting or compute a fallback lazily.
///
/// Useful when the default is expensive to construct (e.g. a
/// `String` allocation) and the setting is expected to be
/// present in the common case.
pub fn get_or_else<T: DeserializeOwned>(key: &str, f: impl FnOnce() -> T) -> T {
    get(key).unwrap_or_else(f)
}

// =========================================================
// The file a `file` settings item holds
// =========================================================

/// What a `file` item of the settings page stores once the user picked a
/// file: the host copied it into the gadget's data folder.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PickedFile {
    /// The name the file had where the user picked it.
    pub name: String,
    /// The length of the copy in bytes.
    pub size: u64,
    /// When the copy was made, in Unix milliseconds. Every pick has a
    /// value of its own, so a file picked again is a change of the setting.
    pub picked_at: i64,
}

/// The file the `file` item with the settings key `key` holds, or `None`
/// while no file is chosen. Read it with [`picked_file_path`], under a
/// `[permissions.filesystem] read` entry for the copies of the gadget.
pub fn picked_file(key: &str) -> Option<PickedFile> {
    get(key)
}

/// Where the host keeps the copy of the file of the `file` item `key`:
/// `${gadget-data}/files/<key>`. The manifest's `read` list names the
/// copies as `${gadget-data}/files/*`.
pub fn picked_file_path(key: &str) -> Result<String, crate::path_resolver::ResolveError> {
    crate::path_resolver::resolve(&format!("${{gadget-data}}/files/{key}"))
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
