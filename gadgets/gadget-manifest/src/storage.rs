// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde::{Deserialize, Serialize};

/// The largest file a gadget's SQL database may grow to by the gadget's
/// own writes, and the most its temporary tables may take besides, when
/// its manifest names no `[storage.sql] max-size`. A write past it fails
/// with "database or disk is full". The migrations of a gadget update may
/// grow the file 16 MiB past it, or past the file's size if that is
/// larger.
pub const DEFAULT_DATABASE_BYTES: u64 = 256 * 1024 * 1024;

/// The most a manifest's `[storage.sql] max-size` gets; a larger value is
/// held to this.
pub const MAX_DATABASE_BYTES: u64 = 4 * 1024 * 1024 * 1024;

// =========================================================
// Storage configuration
//
// Gadgets opt into per-gadget storage by declaring a
// `[storage]` table in their manifest. The host materializes
// the requested backends on first use — gadgets that never
// touch their storage never get a database file on disk.
// =========================================================

/// `[storage]` block. Future expansion can add `[storage.kv]`,
/// `[storage.files]`, etc. without breaking existing manifests.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct StorageDef {
    /// `[storage.sql]` — per-gadget SQLite database.
    pub sql: Option<SqlStorageDef>,
}

/// `[storage.sql]` block.
///
/// Migrations are declared as a list of file paths relative
/// to the gadget root. The host reads the file contents via
/// `GadgetSource::read_file` at gadget load time and applies
/// them during `enable()` before the guest runs.
///
/// Single source of truth: the `.sql` files. Gadget tests can
/// `include_str!` the same files the manifest references —
/// no duplication, no drift.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SqlStorageDef {
    /// Ordered list of migration file paths. Each path is
    /// relative to the gadget root and should resolve to a
    /// `.sql` text file inside the gadget's directory or
    /// archive.
    #[serde(default)]
    pub migrations: Vec<String>,
    /// `max-size`: the size the gadget's database may grow to, such as
    /// `"512 MiB"` (see [`SqlStorageDef::database_bytes`]).
    #[serde(default, rename = "max-size", skip_serializing_if = "Option::is_none")]
    pub max_size: Option<toml::Value>,
}

impl SqlStorageDef {
    /// The size the gadget's database may grow to: the default without a
    /// `max-size`, and at most the host's cap with one. `Manifest::parse`
    /// refused every other `max-size`.
    pub fn database_bytes(&self) -> u64 {
        match self.max_size.as_ref().map(parse_max_size) {
            Some(Ok(Some(bytes))) => bytes.min(MAX_DATABASE_BYTES),
            Some(Ok(None)) => MAX_DATABASE_BYTES,
            None | Some(Err(_)) => DEFAULT_DATABASE_BYTES,
        }
    }

    /// The `max-size` as written, when it asks for more than the cap.
    pub(crate) fn max_size_past_the_cap(&self) -> Option<&str> {
        let written = self.max_size.as_ref()?;
        match parse_max_size(written) {
            Ok(Some(bytes)) if bytes <= MAX_DATABASE_BYTES => None,
            Ok(_) => written.as_str(),
            Err(_) => None,
        }
    }
}

// =========================================================
// `max-size`
//
// A whole number and a binary unit, with one space between them or none:
// "512 MiB", "1GiB". A bound below 1 MiB is refused. One past the host's
// cap is held to the cap, with a warning, so a gadget keeps working when
// the cap moves.
// =========================================================

/// Why a `max-size` is refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MaxSizeError {
    #[error(r#"`storage.sql.max-size` takes a size such as "512 MiB", found `{found}`"#)]
    Form { found: String },
    #[error("`storage.sql.max-size` must be at least 1 MiB, found `{found}`")]
    TooSmall { found: String },
}

/// The bytes `value` asks for, `None` when they do not fit 64 bits, or why
/// it is refused.
pub(crate) fn parse_max_size(value: &toml::Value) -> Result<Option<u64>, MaxSizeError> {
    let form = || MaxSizeError::Form {
        found: value.to_string(),
    };
    let text = value.as_str().ok_or_else(form)?;
    let (number, unit) = text
        .find(|c: char| !c.is_ascii_digit())
        .map(|at| text.split_at(at))
        .ok_or_else(form)?;
    let unit = unit.strip_prefix(' ').unwrap_or(unit);
    let unit_bytes: u64 = match unit {
        "KiB" => 1024,
        "MiB" => 1024 * 1024,
        "GiB" => 1024 * 1024 * 1024,
        _ => return Err(form()),
    };
    if number.is_empty() {
        return Err(form());
    }
    // A number too large for 64 bits asks for more than any cap.
    let Some(bytes) = number
        .parse::<u64>()
        .ok()
        .and_then(|count| count.checked_mul(unit_bytes))
    else {
        return Ok(None);
    };
    if bytes < 1024 * 1024 {
        return Err(MaxSizeError::TooSmall {
            found: text.to_owned(),
        });
    }
    Ok(Some(bytes))
}

#[cfg(test)]
mod tests;
