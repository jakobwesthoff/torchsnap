// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The work of the gadget that is not the import job: the download of the
//! word list, and the removal of the data. Both run in tasks and sleep
//! between steps, so the launcher's keystrokes and the settings page get in.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::filesystem::{self, PickError};
use torchsnap_gadget_sdk::http::{self, Request};
use torchsnap_gadget_sdk::jobs::{self, Phase};
use torchsnap_gadget_sdk::prelude::*;

use crate::import::import_job::{ImportJob, keep_download, keep_picked};
use crate::import::{self, SourceInfo};
use crate::sql::meta_get;
use crate::ui::settings_view::{StatusMsg, StatusView};
use crate::ui::view::{DictView, ViewMsg};

/// The word list at TU Chemnitz: the gzip archive, 9 MB, which fits the
/// 16 MiB a response may have.
pub const DOWNLOAD_URL: &str =
    "https://ftp.tu-chemnitz.de/pub/Local/urz/ding/de-en-devel/de-en.txt.gz";

/// How long the download may take. The host allows up to five minutes.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);

/// How long the removal sleeps between two steps. The host rounds a sleep up
/// to at least 50 ms.
const PAUSE_BETWEEN_STEPS: Duration = Duration::from_millis(50);

/// How long the removal waits for a cancelled import to end its clean-up.
const WAIT_FOR_THE_IMPORT: Duration = Duration::from_secs(60);

/// How a removal went.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemovalReport {
    pub result: Result<(), String>,
    pub rows_ms: u64,
    pub vacuum_ms: u64,
}

/// Tells every open view of the gadget to read the status again.
pub fn tell_views() {
    notify::<DictView>(&ViewMsg::StatusChanged);
    notify::<StatusView>(&StatusMsg::StatusChanged);
}

/// The extensions the file panel may deliver: the plain word list and its
/// gzip archive.
const IMPORT_EXTENSIONS: [&str; 2] = ["txt", "gz"];

/// Asks the user for a word list file and keeps its reader for the import
/// that follows. `None` when the user cancels. The error is a sentence for
/// the status of the settings page.
pub async fn pick_task() -> Result<Option<SourceInfo>, String> {
    let picked = match filesystem::pick_file(&IMPORT_EXTENSIONS).await {
        Ok(Some(picked)) => picked,
        Ok(None) => return Ok(None),
        Err(error) => return Err(pick_failure(&error)),
    };
    let info = SourceInfo {
        name: picked.name,
        size: picked.size,
        imported_at: time::now_unix_seconds(),
    };
    keep_picked(picked.reader);
    Ok(Some(info))
}

/// What the status says when the pick gave no file.
fn pick_failure(error: &RequestError<PickError>) -> String {
    match error {
        RequestError::Failed(PickError::WrongExtension(sentence)) => sentence.clone(),
        RequestError::Failed(other) => format!("The file cannot be imported: {other}"),
        RequestError::Rejected(StartError::Busy(_)) => {
            "The file panel is open already. Choose the file there.".to_owned()
        }
        other => format!("The file panel could not be opened: {other}"),
    }
}

/// The download: fetches the archive and keeps its bytes in memory for the
/// import that follows. Returns their length.
pub async fn download_task() -> Result<u64, String> {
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
    keep_download(response.body);
    Ok(size)
}

/// Whether the import job runs or cleans up.
fn import_is_active() -> bool {
    jobs::status::<ImportJob>()
        .is_some_and(|status| matches!(status.phase, Phase::Running | Phase::CleaningUp(_)))
}

/// The removal as a task: waits until a cancelled import has cleaned up,
/// makes the dictionary stop answering, removes the rows in chunks between
/// sleeps, and shrinks the file in a call of its own at the end.
pub async fn removal_task() -> RemovalReport {
    let started = Instant::now();
    let db = sql_storage::connection();
    let rows = async {
        // The import's own clean-up and this removal would otherwise delete
        // under each other.
        let waiting = Instant::now();
        while import_is_active() && waiting.elapsed() < WAIT_FOR_THE_IMPORT {
            drop(time::sleep(PAUSE_BETWEEN_STEPS).await);
        }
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
                if step.elapsed() >= Duration::from_millis(100) {
                    break;
                }
            }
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

/// Whether the import that just ended replaced an earlier one. Its rows
/// left free pages in the file, which the first import does not.
pub fn replaced_a_generation() -> bool {
    meta_get(&sql_storage::connection(), import::META_ACTIVE_GEN)
        .ok()
        .flatten()
        .and_then(|generation| generation.parse::<i64>().ok())
        .is_some_and(|generation| generation > 1)
}

/// Gives the free pages of the old generation back to the file, in a call
/// of its own: a `VACUUM` of the full store took about half a second, which
/// a keystroke would wait for, and it cannot run inside a job's chunk.
pub fn vacuum_task() -> Result<(), String> {
    sql_storage::connection()
        .vacuum()
        .map_err(|error| error.to_string())
}
