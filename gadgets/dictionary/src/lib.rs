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
use torchsnap_gadget_sdk::prelude::*;

pub mod display;
pub mod file_source;
pub mod fold;
pub mod import;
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

use settings_view::StatusView;
use status::{ImportSource, read_status};
use tasks::{DATA_FILE_KEY, ImportReport, RemovalReport, import_task, removal_task, tell_views};
use view::DictView;

/// The task that runs the import. One import runs at a time, and a new
/// one under the same key replaces the old.
const IMPORT_TASK: &str = "import";

/// The task that removes the data.
const REMOVAL_TASK: &str = "removal";

pub struct Dictionary;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Msg {
    /// The import task ended.
    ImportEnded(ImportReport),
    /// The removal task ended.
    RemovalEnded(RemovalReport),
    /// Import again from where the last import took its text.
    Retry,
}

impl Gadget for Dictionary {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((Dictionary, Cmd::none()))
    }

    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        match event {
            // The `file` item holds a record of the pick, and the empty
            // string once the user removed the file.
            GadgetEvent::SettingChanged { key, value } if key == DATA_FILE_KEY => {
                match value.as_str() {
                    Some("") => remove(),
                    None if value.is_object() => start_import(ImportSource::File),
                    _ => Cmd::none(),
                }
            }
            GadgetEvent::SettingsAction(action) => match action.as_str() {
                "download" => start_import(ImportSource::Download),
                "remove" => remove(),
                other => Cmd::show_message(format!("unknown settings action: {other}")),
            },
            GadgetEvent::Msg(Msg::Retry) => {
                let source = read_status(&sql_storage::connection())
                    .ok()
                    .and_then(|status| status.source)
                    .unwrap_or(ImportSource::File);
                start_import(source)
            }
            GadgetEvent::Msg(Msg::ImportEnded(report)) => {
                match &report.result {
                    Ok(counts) => info!(
                        "The dictionary import finished: {} entries in {} s",
                        counts.parts,
                        report.wall_ms / 1000
                    ),
                    Err(reason) => warn!("The dictionary import failed: {reason}"),
                }
                debug!("The dictionary import in detail: {report:?}");
                tell_views();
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

fn start_import(from: ImportSource) -> Cmd<Msg> {
    Cmd::task(IMPORT_TASK, async move {
        Msg::ImportEnded(import_task(from).await)
    })
}

/// Stops a running import and removes the data.
fn remove() -> Cmd<Msg> {
    Cmd::batch([
        Cmd::cancel(IMPORT_TASK),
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
