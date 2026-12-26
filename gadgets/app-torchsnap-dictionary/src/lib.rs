// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The dictionary gadget: a German and English dictionary over the Ding
//! word list.
//!
//! The data lives in the gadget's database. The settings page's Import
//! action asks the user for a file, and the Download action fetches the
//! word list. Either starts an import in a job that works in short steps
//! and sleeps between them, and tells the open views after each step. The
//! launcher view behind `dict ` answers from the imported tables.

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::jobs::{self, JobOutcome, Resume};
use torchsnap_gadget_sdk::prelude::*;

pub mod import;
pub mod input;
pub mod search;
pub mod sql;
pub mod ui;

#[cfg(test)]
mod test_support;

use import::SourceInfo;
use import::import_job::{Checkpoint, ImportJob, options};
use import::status::{
    ImportSource, log_failure, read_status, record_failure, set_downloading, write_source,
};
use import::tasks::{
    RemovalReport, download_task, pick_task, removal_task, replaced_a_generation, tell_views,
    vacuum_task,
};
use ui::settings_view::StatusView;
use ui::view::DictView;

/// The task of the download.
const DOWNLOAD_TASK: &str = "download";

/// The task that waits for the user to choose a file.
const PICK_TASK: &str = "pick";

/// The task that removes the data.
const REMOVAL_TASK: &str = "removal";
const VACUUM_TASK: &str = "vacuum";

pub struct Dictionary {
    /// The file panel is open. A second click on Import waits for the
    /// first panel instead of replacing the task that listens to it, which
    /// would drop the user's choice.
    picking: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Msg {
    /// The import job ended.
    ImportEnded(JobOutcome),
    /// The download ended, with the length of the archive it kept.
    Downloaded(Result<u64, String>),
    /// The file panel ended: what the user chose and the host kept for the
    /// import, `None` for a cancel, or why no file came.
    Picked(Result<Option<SourceInfo>, String>),
    /// The removal task ended.
    RemovalEnded(RemovalReport),
    /// The file shrank after a re-import, or why it did not.
    Vacuumed(Result<(), String>),
    /// Import again from where the last import took its text.
    Retry,
}

impl Gadget for Dictionary {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        // A download that was cut by the stop of the gadget has no task any
        // more. An import that was cut goes on from its last chunk, once.
        log_failure(
            "clear the download flag",
            set_downloading(&sql_storage::connection(), false),
        );
        let resumed = jobs::resume::<ImportJob, Msg>(Resume::retry_once(), options());
        Ok((Dictionary { picking: false }, resumed))
    }

    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        match event {
            GadgetEvent::SettingsAction(action) => match action.as_str() {
                "download" => start_download(),
                "import" => self.start_pick(),
                "remove" => remove(),
                other => Cmd::show_message(format!("unknown settings action: {other}")),
            },
            GadgetEvent::Msg(Msg::Retry) => {
                let source = read_status(&sql_storage::connection())
                    .ok()
                    .and_then(|status| status.source)
                    .unwrap_or(ImportSource::File);
                match source {
                    ImportSource::File => self.start_pick(),
                    ImportSource::Download => start_download(),
                }
            }
            GadgetEvent::Msg(Msg::Picked(outcome)) => {
                self.picking = false;
                match outcome {
                    Ok(Some(info)) => start_file_import(info),
                    Ok(None) => Cmd::none(),
                    Err(reason) => {
                        warn!("The file for the dictionary was not taken: {reason}");
                        log_failure(
                            "record why no file came",
                            record_failure(&sql_storage::connection(), &reason),
                        );
                        tell_views();
                        Cmd::none()
                    }
                }
            }
            GadgetEvent::Msg(Msg::Downloaded(Ok(size))) => {
                let db = sql_storage::connection();
                log_failure("clear the download flag", set_downloading(&db, false));
                let info = SourceInfo {
                    name: "de-en.txt.gz".to_owned(),
                    size,
                    imported_at: time::now_unix_seconds(),
                };
                start_import(ImportSource::Download, info)
            }
            GadgetEvent::Msg(Msg::Downloaded(Err(reason))) => {
                warn!("The dictionary download failed: {reason}");
                let db = sql_storage::connection();
                log_failure("clear the download flag", set_downloading(&db, false));
                log_failure(
                    "record why the download failed",
                    record_failure(&db, &reason),
                );
                tell_views();
                Cmd::none()
            }
            GadgetEvent::Msg(Msg::ImportEnded(outcome)) => {
                match &outcome {
                    JobOutcome::Done => info!("The dictionary import finished"),
                    JobOutcome::Ended(reason) => {
                        warn!("The dictionary import ended without data: {reason:?}");
                    }
                    _ => {}
                }
                tell_views();
                if matches!(outcome, JobOutcome::Done) && replaced_a_generation() {
                    Cmd::task(VACUUM_TASK, async { Msg::Vacuumed(vacuum_task()) })
                } else {
                    Cmd::none()
                }
            }
            GadgetEvent::Msg(Msg::Vacuumed(result)) => {
                match result {
                    Ok(()) => debug!("The dictionary file shrank after the re-import"),
                    Err(reason) => warn!("Shrinking the dictionary file failed: {reason}"),
                }
                Cmd::none()
            }
            GadgetEvent::Msg(Msg::RemovalEnded(report)) => {
                match &report.result {
                    Ok(()) => info!("The dictionary data was removed"),
                    Err(reason) => warn!("Removing the dictionary data failed: {reason}"),
                }
                debug!("The dictionary removal in detail: {report:?}");
                tell_views();
                Cmd::none()
            }
            _ => Cmd::none(),
        }
    }
}

impl Dictionary {
    /// Opens the file panel, unless it is open already.
    fn start_pick(&mut self) -> Cmd<Msg> {
        if self.picking {
            return Cmd::none();
        }
        self.picking = true;
        Cmd::task(PICK_TASK, async { Msg::Picked(pick_task().await) })
    }
}

/// Imports the file the user picked, whose reader the pick task kept. A job
/// starts from the gadget, not from a view, since a view's tasks end with
/// its session.
fn start_file_import(info: SourceInfo) -> Cmd<Msg> {
    let db = sql_storage::connection();
    // A pick replaces a download that still runs.
    log_failure("clear the download flag", set_downloading(&db, false));
    log_failure(
        "record where the import takes its text from",
        write_source(&db, ImportSource::File),
    );
    Cmd::batch([
        Cmd::cancel(DOWNLOAD_TASK),
        start_import(ImportSource::File, info),
    ])
}

/// Starts the import job in place of a removal that still runs, which would
/// delete the rows the import writes. The import's first phase removes the
/// rows the removal had left.
fn start_import(source: ImportSource, info: SourceInfo) -> Cmd<Msg> {
    Cmd::batch([
        Cmd::cancel(REMOVAL_TASK),
        jobs::start::<ImportJob, Msg>(Checkpoint::new(source, info), options()),
    ])
}

/// Downloads the word list. The import job starts when the archive is here.
fn start_download() -> Cmd<Msg> {
    let db = sql_storage::connection();
    log_failure(
        "record where the import takes its text from",
        write_source(&db, ImportSource::Download),
    );
    log_failure("set the download flag", set_downloading(&db, true));
    tell_views();
    Cmd::task(DOWNLOAD_TASK, async {
        Msg::Downloaded(download_task().await)
    })
}

/// Stops a running import and a download, and removes the data. The
/// dictionary stops answering here and not in the task, so it stays removed
/// when an import replaces the task.
fn remove() -> Cmd<Msg> {
    let db = sql_storage::connection();
    if let Err(error) = import::deactivate(&db) {
        warn!("Removing the dictionary data failed: {error}");
        return Cmd::none();
    }
    log_failure("clear the download flag", set_downloading(&db, false));
    tell_views();
    Cmd::batch([
        jobs::cancel::<ImportJob, Msg>(),
        Cmd::cancel(DOWNLOAD_TASK),
        Cmd::task(REMOVAL_TASK, async {
            Msg::RemovalEnded(removal_task().await)
        }),
    ])
}

define_gadget!(Dictionary, views: [DictView, StatusView]);

#[cfg(test)]
mod gadget_tests;
#[cfg(test)]
mod real_file_tests;
