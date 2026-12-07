// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The long work of the gadget, which runs in tasks: the import of a word
//! list from a picked file or from the download, and the removal of the
//! data. Each works in short steps and sleeps between them, so the
//! launcher's keystrokes and the settings page get in.

use std::io::Read;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::http::{self, Request};
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::sql_storage::SqlHandle;

use crate::file_source::FileSource;
use crate::import::{self, Import, Outcome, SourceInfo, SystemClock};
use crate::settings_view::{StatusMsg, StatusView};
use crate::source;
use crate::status::{
    ImportSource, Phase, Progress, clear_progress, record_failure, write_progress, write_source,
};
use crate::view::{DictView, ViewMsg};

/// The key of the `file` item of the settings page.
pub const DATA_FILE_KEY: &str = "data-file";

/// The word list at TU Chemnitz: the gzip archive, 9 MB, which fits the
/// 16 MiB a response may have.
pub const DOWNLOAD_URL: &str =
    "https://ftp.tu-chemnitz.de/pub/Local/urz/ding/de-en-devel/de-en.txt.gz";

/// How long the download may take. The host allows up to five minutes.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);

/// How long a task sleeps between two steps. The host rounds a sleep up to
/// at least 50 ms, which is also the time a keystroke of the launcher gets
/// to reach the gadget between two steps.
const PAUSE_BETWEEN_STEPS: Duration = Duration::from_millis(50);

/// How an import went and where its time went.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportReport {
    pub result: Result<ImportedCounts, String>,
    pub steps: u64,
    pub wall_ms: u64,
    pub sql_ms: u64,
    pub other_ms: u64,
    pub statements: u64,
    pub longest_step_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportedCounts {
    pub generation: i64,
    pub lines: u64,
    pub parts: u64,
    pub terms: u64,
    pub words: u64,
}

/// How a removal went.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemovalReport {
    pub result: Result<(), String>,
    pub rows_ms: u64,
    pub vacuum_ms: u64,
}

/// Records how far the import is and tells the views to look. A progress
/// that cannot be recorded only leaves the views one step behind.
fn announce(db: &SqlHandle, progress: &Progress) {
    drop(write_progress(db, progress));
    tell_views();
}

/// Tells every open view of the gadget to read the status again.
pub fn tell_views() {
    notify::<DictView>(&ViewMsg::StatusChanged);
    notify::<StatusView>(&StatusMsg::StatusChanged);
}

/// The text of a word list and what it was, ready to import.
struct Loaded {
    text: Box<dyn Read>,
    info: SourceInfo,
}

/// The file the user picked, opened for reading in parts.
fn load_picked_file() -> Result<Loaded, String> {
    let picked = settings::picked_file(DATA_FILE_KEY).ok_or("No file is chosen")?;
    let path = settings::picked_file_path(DATA_FILE_KEY)
        .map_err(|error| format!("The chosen file cannot be found: {error}"))?;
    let file = FileSource::open(&path)
        .map_err(|error| format!("The chosen file cannot be opened: {error}"))?;
    let size = file.size_bytes();
    let text = source::open_reader(file)
        .map_err(|error| format!("The chosen file cannot be read: {error}"))?;
    Ok(Loaded {
        text,
        info: SourceInfo {
            name: picked.name,
            size,
            imported_at: time::now_unix_seconds(),
        },
    })
}

/// The word list from the server.
async fn load_download() -> Result<Loaded, String> {
    let response = http::fetch(Request::get(DOWNLOAD_URL).timeout(DOWNLOAD_TIMEOUT))
        .await
        .map_err(|error| format!("The download failed: {error}"))?;
    if response.status != 200 {
        return Err(format!(
            "The download failed: the server answered {}",
            response.status
        ));
    }
    let size = response.body.len() as u64;
    Ok(Loaded {
        text: source::open(response.body),
        info: SourceInfo {
            name: "de-en.txt.gz".to_owned(),
            size,
            imported_at: time::now_unix_seconds(),
        },
    })
}

/// The import as a task: gets the text, then steps and sleeps until the
/// state machine ends.
pub async fn import_task(from: ImportSource) -> ImportReport {
    let started = Instant::now();
    let report = |result, steps, import: Option<&Import<SystemClock>>| {
        let timings = import.map(Import::timings).unwrap_or_default();
        ImportReport {
            result,
            steps,
            wall_ms: started.elapsed().as_millis() as u64,
            sql_ms: timings.sql.as_millis() as u64,
            other_ms: timings.other.as_millis() as u64,
            statements: timings.statements,
            longest_step_ms: timings.longest_step.as_millis() as u64,
        }
    };

    let db = sql_storage::connection();
    drop(write_source(&db, from));
    let phase = match from {
        ImportSource::File => Phase::Import,
        ImportSource::Download => Phase::Download,
    };
    announce(
        &db,
        &Progress {
            phase,
            done: 0,
            total: None,
        },
    );
    let loaded = match from {
        ImportSource::File => load_picked_file(),
        ImportSource::Download => load_download().await,
    };
    let Loaded { text, info } = match loaded {
        Ok(loaded) => loaded,
        Err(reason) => {
            drop(record_failure(&db, &reason));
            tell_views();
            return report(Err(reason), 0, None);
        }
    };

    let mut import = Import::new(text, SystemClock::new(), info);
    let mut steps = 0;
    loop {
        steps += 1;
        match import.step(&db) {
            Outcome::Working(progress) => {
                announce(
                    &db,
                    &Progress {
                        phase: Phase::Import,
                        done: progress.counts.lines,
                        total: progress.expected_lines,
                    },
                );
                // A refused sleep only shortens the pause.
                drop(time::sleep(PAUSE_BETWEEN_STEPS).await);
            }
            Outcome::Finished(summary) => {
                // The progress of the last step was written after the
                // switch removed it.
                drop(clear_progress(&db));
                let counts = ImportedCounts {
                    generation: summary.generation,
                    lines: summary.counts.lines,
                    parts: summary.counts.parts,
                    terms: summary.counts.terms,
                    words: summary.counts.words,
                };
                return report(Ok(counts), steps, Some(&import));
            }
            Outcome::Failed(error) => {
                drop(clear_progress(&db));
                return report(Err(error.to_string()), steps, Some(&import));
            }
        }
    }
}

/// The removal as a task: the dictionary stops answering at once, then the
/// rows go in chunks between sleeps, and the file shrinks in a call of its
/// own at the end.
pub async fn removal_task() -> RemovalReport {
    let started = Instant::now();
    let db = sql_storage::connection();
    let rows = async {
        import::deactivate(&db).map_err(|error| error.to_string())?;
        tell_views();
        loop {
            let step = Instant::now();
            loop {
                let removed = import::clean_up(&db, import::Leftovers::Below(i64::MAX))
                    .map_err(|error| error.to_string())?;
                if removed == 0 {
                    return Ok(());
                }
                if step.elapsed() >= import::STEP_BUDGET {
                    break;
                }
            }
            // A refused sleep only shortens the pause.
            drop(time::sleep(PAUSE_BETWEEN_STEPS).await);
        }
    };
    let result: Result<(), String> = rows.await;
    let rows_ms = started.elapsed().as_millis() as u64;
    let vacuumed = Instant::now();
    let result = result.and_then(|()| db.vacuum().map_err(|error| error.to_string()));
    RemovalReport {
        result,
        rows_ms,
        vacuum_ms: vacuumed.elapsed().as_millis() as u64,
    }
}
