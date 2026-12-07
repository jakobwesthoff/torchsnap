// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The dictionary gadget: a German and English dictionary over the Ding
//! word list.
//!
//! The data lives in the gadget's database. A change of the `data-file`
//! setting imports the file it names, in a task that works in short steps
//! and sleeps between them, and tells the open views after each step. The
//! launcher view behind `dict ` answers from the imported tables.

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::jobs::{self, JobOutcome, Resume};
use torchsnap_gadget_sdk::prelude::*;

pub mod display;
pub mod file_source;
pub mod fold;
pub mod import;
pub mod import_job;
pub mod parser;
pub mod parts;
pub mod rows;
pub mod search;
pub mod settings_view;
pub mod source;
pub mod sql;
pub mod status;
pub mod tasks;
pub mod view;

#[cfg(test)]
mod test_support;

use import::SourceInfo;
use import_job::{Checkpoint, ImportJob, options};
use settings_view::StatusView;
use status::{ImportSource, read_status, record_failure, set_downloading, write_source};
use tasks::{
    DATA_FILE_KEY, RemovalReport, download_task, picked_file_info, removal_task,
    replaced_a_generation, tell_views, vacuum_task,
};
use view::DictView;

/// The task of the download.
const DOWNLOAD_TASK: &str = "download";

/// The task that removes the data.
const REMOVAL_TASK: &str = "removal";
const VACUUM_TASK: &str = "vacuum";

pub struct Dictionary;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Msg {
    /// The import job ended.
    ImportEnded(JobOutcome),
    /// The download ended, with the length of the archive it kept.
    Downloaded(Result<u64, String>),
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
        drop(set_downloading(&sql_storage::connection(), false));
        let resumed = jobs::resume::<ImportJob, Msg>(Resume::retry_once(), options());
        Ok((Dictionary, resumed))
    }

    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        match event {
            // The `file` item holds a record of the pick, and the empty
            // string once the user removed the file.
            GadgetEvent::SettingChanged { key, value } if key == DATA_FILE_KEY => {
                match value.as_str() {
                    Some("") => remove(),
                    None if value.is_object() => start_file_import(),
                    _ => Cmd::none(),
                }
            }
            GadgetEvent::SettingsAction(action) => match action.as_str() {
                "download" => start_download(),
                "remove" => remove(),
                other => Cmd::show_message(format!("unknown settings action: {other}")),
            },
            GadgetEvent::Msg(Msg::Retry) => {
                let source = read_status(&sql_storage::connection())
                    .ok()
                    .and_then(|status| status.source)
                    .unwrap_or(ImportSource::File);
                match source {
                    ImportSource::File => start_file_import(),
                    ImportSource::Download => start_download(),
                }
            }
            GadgetEvent::Msg(Msg::Downloaded(Ok(size))) => {
                let db = sql_storage::connection();
                drop(set_downloading(&db, false));
                let info = SourceInfo {
                    name: "de-en.txt.gz".to_owned(),
                    size,
                    imported_at: time::now_unix_seconds(),
                };
                jobs::start::<ImportJob, Msg>(
                    Checkpoint::new(ImportSource::Download, info),
                    options(),
                )
            }
            GadgetEvent::Msg(Msg::Downloaded(Err(reason))) => {
                warn!("The dictionary download failed: {reason}");
                let db = sql_storage::connection();
                drop(set_downloading(&db, false));
                drop(record_failure(&db, &reason));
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

/// Imports the file the user picked. A job starts from the gadget, not from
/// a view, since a view's tasks end with its session.
fn start_file_import() -> Cmd<Msg> {
    let db = sql_storage::connection();
    // A pick replaces a download that still runs.
    drop(set_downloading(&db, false));
    let info = match picked_file_info() {
        Ok(info) => info,
        Err(reason) => {
            drop(record_failure(&db, &reason));
            tell_views();
            return Cmd::cancel(DOWNLOAD_TASK);
        }
    };
    drop(write_source(&db, ImportSource::File));
    Cmd::batch([
        Cmd::cancel(DOWNLOAD_TASK),
        jobs::start::<ImportJob, Msg>(Checkpoint::new(ImportSource::File, info), options()),
    ])
}

/// Downloads the word list. The import job starts when the archive is here.
fn start_download() -> Cmd<Msg> {
    let db = sql_storage::connection();
    drop(write_source(&db, ImportSource::Download));
    drop(set_downloading(&db, true));
    tell_views();
    Cmd::task(DOWNLOAD_TASK, async {
        Msg::Downloaded(download_task().await)
    })
}

/// Stops a running import and a download, and removes the data.
fn remove() -> Cmd<Msg> {
    drop(set_downloading(&sql_storage::connection(), false));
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
