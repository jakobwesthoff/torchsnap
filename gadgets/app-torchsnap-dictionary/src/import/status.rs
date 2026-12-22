// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the dictionary is: not installed, installed, importing, or failed.
//!
//! The facts live in the `meta` table, and the progress of an import in
//! the status row of its job (`jobs::status`), so every view reads the same
//! record when it is told to look again.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::jobs::{self, JobStatus, Phase};

use crate::import::import_job::ImportJob;
use crate::import::{
    META_ACTIVE_GEN, META_ENTRIES, META_FAILURE, META_FILE_NAME, META_FILE_SIZE, META_HEADWORDS,
    META_IMPORTED_AT, META_LICENSE, META_VERSION,
};
use crate::sql::{Sql, SqlError, SqlValue};

/// Where the last import took its text from, for a retry.
pub const META_SOURCE: &str = "import_source";

/// Set while the word list downloads, which is the part of an import that
/// no job covers.
pub const META_DOWNLOADING: &str = "downloading";

/// Where an import takes its text from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImportSource {
    /// The file the user picked on the settings page.
    File,
    /// The word list at TU Chemnitz.
    Download,
}

/// What the gadget is doing with the word list.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Activity {
    #[default]
    Idle,
    /// One HTTP request, which reports no bytes while it runs.
    Downloading,
    /// The import job runs or cleans up after itself.
    Importing(JobStatus),
}

/// "120,000 of 205,088 headwords", the line the import's progress shows.
pub fn headwords_line(done: u64, total: Option<u64>) -> String {
    match total {
        Some(total) => format!(
            "{} of {} headwords",
            thousands(done.min(total)),
            thousands(total)
        ),
        None => format!("{} headwords read", thousands(done)),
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
    /// What the gadget is doing: nothing, downloading or importing.
    pub activity: Activity,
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
    let activity = if facts.contains_key(META_DOWNLOADING) {
        Activity::Downloading
    } else {
        match jobs::status::<ImportJob>() {
            Some(job) if matches!(job.phase, Phase::Running | Phase::CleaningUp(_)) => {
                Activity::Importing(job)
            }
            _ => Activity::Idle,
        }
    };
    Ok(Status {
        installed,
        activity,
        failure: text(META_FAILURE),
        source: match facts.get(META_SOURCE) {
            Some(&"file") => Some(ImportSource::File),
            Some(&"download") => Some(ImportSource::Download),
            _ => None,
        },
    })
}

/// Marks the download as running or over.
pub fn set_downloading(db: &impl Sql, downloading: bool) -> Result<(), SqlError> {
    if downloading {
        db.execute(
            "INSERT OR REPLACE INTO meta (key, value) VALUES (?, 'yes')",
            &[SqlValue::Text(META_DOWNLOADING.to_owned())],
        )
    } else {
        db.execute(
            "DELETE FROM meta WHERE key = ?",
            &[SqlValue::Text(META_DOWNLOADING.to_owned())],
        )
    }
    .map(drop)
}

/// Records why an import ended without data.
pub fn record_failure(db: &impl Sql, reason: &str) -> Result<(), SqlError> {
    db.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES (?, ?)",
        &[
            SqlValue::Text(META_FAILURE.to_owned()),
            SqlValue::Text(reason.to_owned()),
        ],
    )
    .map(drop)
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

/// Logs a status write that failed. The user cannot act on it and the next
/// write corrects the flag, so the gadget goes on, but a stale flag has a
/// cause somebody may look for.
pub fn log_failure(what: &str, result: Result<(), SqlError>) {
    if let Err(error) = result {
        torchsnap_gadget_sdk::warn!("The dictionary could not {what}: {error:?}");
    }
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

#[cfg(test)]
#[path = "status_tests.rs"]
mod tests;
