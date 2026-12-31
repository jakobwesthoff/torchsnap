// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The clipboard history, as a gadget.

mod content;
mod describe;
mod detail;
mod history;
mod index;
mod markup;
mod record;
mod search;
mod statistics;
mod view;

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;

use std::time::Duration;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::clipboard_watch;
use torchsnap_gadget_sdk::prelude::*;

use statistics::{Changed, StatisticsView};
use view::{HistoryMsg, HistoryView};

const CLEAR_ACTION: &str = "clear-history";

const RETENTION_KEY: &str = "retention_days";

const BRING_TO_FRONT_KEY: &str = "bring_to_front_on_paste";

/// The storage time of a setting that is no whole number.
const DEFAULT_RETENTION_DAYS: u64 = 30;

/// How often the entries past their storage time are deleted.
const RETENTION_INTERVAL: Duration = Duration::from_secs(30 * 60);

/// How long a clean-up waits, so that the settings page shows that it runs
/// and a slider that is still moving starts it once.
const CLEANUP_DELAY: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Msg {
    /// Delete one part of the entries past their storage time.
    Expire,
    /// Delete what "Clear history" asked for and clean up the database.
    CleanUp,
    OpenHistory,
    /// The history view copied the entry with this id to the clipboard again.
    Pasted(String),
}

#[derive(Default)]
pub struct ClipboardGadget {
    /// From a change that calls for a clean-up of the database until the
    /// clean-up has run.
    cleaning: bool,
    /// "Clear history" was asked for and has not run yet. A later task can
    /// replace the one the action started, so the request is kept here.
    clear_requested: bool,
    /// Why the last "Clear history" deleted nothing.
    clear_failed: Option<String>,
    /// Expired entries are left for a later part.
    expiring: bool,
}

impl Gadget for ClipboardGadget {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((ClipboardGadget::default(), Cmd::none()))
    }

    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        match event {
            GadgetEvent::Msg(Msg::Expire) => self.expire(),
            GadgetEvent::Msg(Msg::CleanUp) => {
                self.clean_up();
                Cmd::none()
            }
            GadgetEvent::Msg(Msg::OpenHistory) | GadgetEvent::Shortcut(_) => {
                Cmd::open_view(ViewRequest::new::<HistoryView>())
            }
            GadgetEvent::ClipboardChanged => {
                record_waiting_copies();
                Cmd::none()
            }
            GadgetEvent::Msg(Msg::Pasted(id)) => entry_pasted(id),
            GadgetEvent::SettingChanged { key, .. } if key == RETENTION_KEY => {
                self.cleaning = true;
                // An earlier "Clear history" that failed would hide the
                // statistics for as long as the gadget runs.
                self.clear_failed = None;
                notify::<StatisticsView>(&Changed);
                self.expire()
            }
            GadgetEvent::SettingsAction(action) if action == CLEAR_ACTION => {
                self.cleaning = true;
                self.clear_requested = true;
                self.clear_failed = None;
                notify::<StatisticsView>(&Changed);
                start_clean_up()
            }
            _ => Cmd::none(),
        }
    }

    /// Runs a "Clear history" that still waits, as the task that would run it
    /// ends with the gadget. The clean-up of the database is left out, since
    /// the host gives a gadget little time to stop.
    fn stop(self) {
        if self.clear_requested
            && let Err(error) = history::clear(&sql_storage::connection())
        {
            warn!("{error}");
        }
    }

    fn subscriptions(&self) -> Vec<Sub<Msg>> {
        vec![
            Sub::every("retention", RETENTION_INTERVAL, Msg::Expire).soon_after_start(),
            Sub::clipboard(),
        ]
    }

    fn catalog(&self) -> Vec<ui::Item<Msg>> {
        vec![
            ui::item("clipboard-history", "Clipboard History")
                .subtitle("Browse and paste from clipboard history")
                .icon(Icon::Hero("clipboard-document-list".into()))
                .keywords(["clipboard", "paste", "history", "copy"])
                .primary("Open", Msg::OpenHistory),
        ]
    }
}

impl ClipboardGadget {
    /// Deletes one part of the expired entries. The next part is a message
    /// of its own, as all of a large history takes longer than the host
    /// gives one call. A clean-up that is due starts after the last part.
    fn expire(&mut self) -> Cmd<Msg> {
        let part = history::ENTRIES_PER_PART;
        let days = settings::get(RETENTION_KEY).unwrap_or(DEFAULT_RETENTION_DAYS);
        let db = sql_storage::connection();
        let deleted = history::delete_expired_part(&db, days, time::now_unix_seconds(), part)
            .unwrap_or_else(|error| {
                warn!("{error}");
                0
            });
        if deleted > 0 {
            history_changed();
        }
        self.expiring = deleted == part.unsigned_abs();
        if self.expiring {
            Cmd::task("expire", async {
                // The wait only makes the next part a call of its own, so
                // one that fails changes nothing.
                let _ = time::sleep(Duration::ZERO).await;
                Msg::Expire
            })
        } else if self.cleaning {
            start_clean_up()
        } else {
            Cmd::none()
        }
    }

    /// Deletes what "Clear history" asked for, then makes the database
    /// small and its search index fast again.
    fn clean_up(&mut self) {
        let db = sql_storage::connection();
        if std::mem::take(&mut self.clear_requested)
            && let Err(error) = history::clear(&db)
        {
            self.clear_failed = Some(format!("Clearing the history failed: {error}"));
        }
        // Entries that still expire leave more to clean up. The last of their
        // parts starts another clean-up, which does the slow work once.
        if !self.expiring {
            if let Err(error) = index::optimize(&db) {
                warn!("{error}");
            }
            if let Err(error) = history::vacuum(&db) {
                warn!("{error}");
            }
        }
        self.cleaning = self.expiring;
        history_changed();
    }
}

/// Starts the clean-up after its wait, in place of one that still waits.
fn start_clean_up() -> Cmd<Msg> {
    Cmd::task("clean-up", async {
        // A wait that fails only starts the clean-up early.
        let _ = time::sleep(CLEANUP_DELAY).await;
        Msg::CleanUp
    })
}

/// Adds every copy that waits to the history. The host keeps a copy only
/// until the call with its event returns, so the copies are stored here and
/// not in a task. One call may bring several events, and the first takes all
/// their copies.
///
/// The loop drops each copy before it takes the next. A copy can hold
/// 512 MiB, and the host stops a gadget that holds more than 1 GiB of them.
fn record_waiting_copies() {
    let db = sql_storage::connection();
    let mut stored = false;
    for change in clipboard_watch::waiting_changes() {
        match record::record(
            &db,
            &change.contents,
            change.source_app.as_deref(),
            time::now_unix_seconds(),
        ) {
            Ok(()) => stored = true,
            // A copy that cannot be stored must not take the next ones with it.
            Err(error) => warn!("store the captured clipboard entry: {error}"),
        }
    }
    if stored {
        history_changed();
    }
}

/// Lets a pasted entry come to the front, unless the user turned that off.
fn entry_pasted(id: String) -> Cmd<Msg> {
    if !settings::get(BRING_TO_FRONT_KEY).unwrap_or(true) {
        return Cmd::none();
    }
    // The move overwrites the entry's old place in the indexes, which takes a
    // while. The host polls a task of a `to_gadget` message in a call after the
    // one of the view, so the launcher closes first.
    Cmd::run("bring-to-front", async move {
        history::bring_to_front(&sql_storage::connection(), &id, time::now_unix_seconds())?;
        notify::<HistoryView>(&HistoryMsg::Changed);
        Ok(())
    })
}

/// Tells the open views that the history has changed.
fn history_changed() {
    notify::<HistoryView>(&HistoryMsg::Changed);
    notify::<StatisticsView>(&Changed);
}

define_gadget!(ClipboardGadget, views: [HistoryView, StatisticsView]);
