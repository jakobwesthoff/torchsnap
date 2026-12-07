// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the dictionary is: not installed, installed, importing, or failed.
//!
//! The facts live in the `meta` table, so every view and the import task
//! read the same record. The import writes the progress there after each
//! step, and the views read it when they are told to look again.

use std::collections::HashMap;

use crate::import::{
    META_ACTIVE_GEN, META_ENTRIES, META_FAILURE, META_FILE_NAME, META_FILE_SIZE, META_HEADWORDS,
    META_IMPORTED_AT, META_LICENSE, META_VERSION,
};
use crate::sql::{Sql, SqlError, SqlValue};

/// Where the last import took its text from, for a retry.
pub const META_SOURCE: &str = "import_source";
pub const META_PROGRESS_PHASE: &str = "progress_phase";
pub const META_PROGRESS_DONE: &str = "progress_done";
pub const META_PROGRESS_TOTAL: &str = "progress_total";

/// The keys of the progress record, which the switch of an import removes.
pub const PROGRESS_KEYS: [&str; 3] = [META_PROGRESS_PHASE, META_PROGRESS_DONE, META_PROGRESS_TOTAL];

/// Where an import takes its text from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportSource {
    /// The file the user picked on the settings page.
    File,
    /// The word list at TU Chemnitz.
    Download,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// One HTTP request, which reports no bytes while it runs.
    Download,
    /// Lines parsed so far out of the lines the header promises.
    Import,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub phase: Phase,
    pub done: u64,
    /// What `done` counts up to, when that is known.
    pub total: Option<u64>,
}

impl Progress {
    /// How far the import is, from 0 to 1. A download has no fraction.
    pub fn fraction(&self) -> Option<f32> {
        match (self.phase, self.total) {
            (Phase::Import, Some(total)) if total > 0 => {
                Some((self.done as f32 / total as f32).min(1.0))
            }
            _ => None,
        }
    }

    /// The line under the progress bar, such as "120,000 of 205,088
    /// entries".
    pub fn line(&self) -> Option<String> {
        match (self.phase, self.total) {
            (Phase::Import, Some(total)) => Some(format!(
                "{} of {} entries",
                thousands(self.done.min(total)),
                thousands(total)
            )),
            (Phase::Import, None) => Some(format!("{} entries read", thousands(self.done))),
            (Phase::Download, _) => None,
        }
    }
}

/// `205088` as "205,088".
pub fn thousands(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// The facts of the data that answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    /// As the header writes it, such as "devel 2026-12-03".
    pub version: String,
    /// As the header writes it, such as "GPL Version 2 or later; GNU
    /// General Public License".
    pub license: String,
    /// The translations of one side, the "entries" of the header.
    pub entries: u64,
    /// The lines of the file, the "headwords" of the header.
    pub headwords: u64,
    pub file_name: String,
    pub file_size: u64,
    /// Unix seconds.
    pub imported_at: i64,
}

impl Installed {
    /// The version without the word the file puts before its date:
    /// "2026-12-03" for "devel 2026-12-03".
    pub fn version_label(&self) -> &str {
        self.version
            .strip_prefix("devel ")
            .unwrap_or(&self.version)
            .trim()
    }

    /// The licence in the short form of the source line: "GPL 2 or later"
    /// for "GPL Version 2 or later; GNU General Public License".
    pub fn license_label(&self) -> String {
        let first = self.license.split(';').next().unwrap_or(&self.license);
        first.replace("Version ", "").trim().to_owned()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Status {
    pub installed: Option<Installed>,
    /// An import is running.
    pub progress: Option<Progress>,
    /// Why the last import failed, until one succeeds.
    pub failure: Option<String>,
    /// Where the last import took its text from.
    pub source: Option<ImportSource>,
}

/// The whole record, in one query.
pub fn read_status(db: &impl Sql) -> Result<Status, SqlError> {
    let rows = db.query("SELECT key, value FROM meta", &[])?;
    let facts: HashMap<&str, &str> = rows
        .iter()
        .filter_map(|row| match (&row[0], &row[1]) {
            (SqlValue::Text(key), SqlValue::Text(value)) => Some((key.as_str(), value.as_str())),
            _ => None,
        })
        .collect();
    let number = |key: &str| facts.get(key).and_then(|value| value.parse::<u64>().ok());
    let text = |key: &str| facts.get(key).map(|value| (*value).to_owned());

    let installed = facts.contains_key(META_ACTIVE_GEN).then(|| Installed {
        version: text(META_VERSION).unwrap_or_default(),
        license: text(META_LICENSE).unwrap_or_default(),
        entries: number(META_ENTRIES).unwrap_or(0),
        headwords: number(META_HEADWORDS).unwrap_or(0),
        file_name: text(META_FILE_NAME).unwrap_or_default(),
        file_size: number(META_FILE_SIZE).unwrap_or(0),
        imported_at: facts
            .get(META_IMPORTED_AT)
            .and_then(|value| value.parse().ok())
            .unwrap_or(0),
    });
    let progress = facts.get(META_PROGRESS_PHASE).map(|phase| Progress {
        phase: if *phase == "download" {
            Phase::Download
        } else {
            Phase::Import
        },
        done: number(META_PROGRESS_DONE).unwrap_or(0),
        total: number(META_PROGRESS_TOTAL),
    });
    Ok(Status {
        installed,
        progress,
        failure: text(META_FAILURE),
        source: match facts.get(META_SOURCE) {
            Some(&"file") => Some(ImportSource::File),
            Some(&"download") => Some(ImportSource::Download),
            _ => None,
        },
    })
}

/// Records where the import that starts now takes its text from.
pub fn write_source(db: &impl Sql, source: ImportSource) -> Result<(), SqlError> {
    let name = match source {
        ImportSource::File => "file",
        ImportSource::Download => "download",
    };
    db.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES (?, ?)",
        &[
            SqlValue::Text(META_SOURCE.to_owned()),
            SqlValue::Text(name.to_owned()),
        ],
    )
    .map(drop)
}

/// The size of the gadget's database in bytes, the pages SQLite holds.
pub fn store_bytes(db: &impl Sql) -> Result<u64, SqlError> {
    let rows = db.query(
        "SELECT page_count * page_size FROM pragma_page_count(), pragma_page_size()",
        &[],
    )?;
    Ok(match rows.first().and_then(|row| row.first()) {
        Some(SqlValue::Integer(bytes)) => u64::try_from(*bytes).unwrap_or(0),
        _ => 0,
    })
}

/// A size for people: "61 MB", "9.1 GB", "340 KB".
pub fn size_label(bytes: u64) -> String {
    const KB: u64 = 1000;
    const MB: u64 = 1000 * KB;
    const GB: u64 = 1000 * MB;
    match bytes {
        b if b >= GB => format!("{:.1} GB", b as f64 / GB as f64),
        b if b >= MB => format!("{} MB", (b + MB / 2) / MB),
        b => format!("{} KB", (b + KB / 2) / KB),
    }
}

/// Records how far the import is, for the views to read.
pub fn write_progress(db: &impl Sql, progress: &Progress) -> Result<(), SqlError> {
    let phase = match progress.phase {
        Phase::Download => "download",
        Phase::Import => "import",
    };
    // A missing total is written as an empty text, which reads as none.
    let total = progress
        .total
        .map(|total| total.to_string())
        .unwrap_or_default();
    db.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES (?, ?), (?, ?), (?, ?)",
        &[
            SqlValue::Text(META_PROGRESS_PHASE.to_owned()),
            SqlValue::Text(phase.to_owned()),
            SqlValue::Text(META_PROGRESS_DONE.to_owned()),
            SqlValue::Text(progress.done.to_string()),
            SqlValue::Text(META_PROGRESS_TOTAL.to_owned()),
            SqlValue::Text(total),
        ],
    )
    .map(drop)
}

/// Records why an import ended without data, and that it is over.
pub fn record_failure(db: &impl Sql, reason: &str) -> Result<(), SqlError> {
    db.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES (?, ?)",
        &[
            SqlValue::Text(META_FAILURE.to_owned()),
            SqlValue::Text(reason.to_owned()),
        ],
    )?;
    clear_progress(db)
}

/// Removes the progress record: no import is running.
pub fn clear_progress(db: &impl Sql) -> Result<(), SqlError> {
    db.execute(
        "DELETE FROM meta WHERE key IN (?, ?, ?)",
        &PROGRESS_KEYS.map(|key| SqlValue::Text(key.to_owned())),
    )
    .map(drop)
}

#[cfg(test)]
#[path = "status_tests.rs"]
mod tests;
