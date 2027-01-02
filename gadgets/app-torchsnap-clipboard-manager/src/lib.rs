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
use torchsnap_gadget_sdk::images::{self, ImageSize, OutputFormat};
use torchsnap_gadget_sdk::prelude::*;

use describe::Kind;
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

/// The bounds a preview fits within. The width is what counts, as the detail
/// draws a picture across its pane, and 1200 pixels are enough for that on a
/// screen of high density. The height leaves room for a tall picture, which
/// the detail draws down to an aspect of 0.25 (`ui::ASPECT`).
const PREVIEW_SIZE: ImageSize = ImageSize {
    width: 1200,
    height: 4096,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Msg {
    /// Delete one part of the entries that have to go: those of a "Clear
    /// history", else the expired ones.
    Expire,
    /// Clean up the database after entries went, and end a "Clear history"
    /// whose entries are gone.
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
    /// Why the last "Clear history" is not done.
    clear_failed: Option<String>,
    /// Entries that have to go are left for a later part.
    expiring: bool,
}

impl Gadget for ClipboardGadget {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        // A "Clear history" that the last run did not finish goes on.
        let clearing = history::requested_clear(&sql_storage::connection())?.is_some();
        let gadget = ClipboardGadget {
            cleaning: clearing,
            expiring: clearing,
            clear_failed: None,
        };
        let next = if clearing { next_part() } else { Cmd::none() };
        Ok((gadget, next))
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
            GadgetEvent::ClipboardChanged => record_waiting_copies(),
            GadgetEvent::Msg(Msg::Pasted(id)) => entry_pasted(id),
            GadgetEvent::SettingChanged { key, .. } if key == RETENTION_KEY => {
                self.cleaning = true;
                notify::<StatisticsView>(&Changed);
                self.expire()
            }
            GadgetEvent::SettingsAction(action) if action == CLEAR_ACTION => {
                match history::request_clear(&sql_storage::connection()) {
                    Ok(()) => {
                        self.cleaning = true;
                        // A clean-up that is due already must not end the
                        // request before its first part ran.
                        self.expiring = true;
                        self.clear_failed = None;
                        notify::<StatisticsView>(&Changed);
                        next_part()
                    }
                    Err(error) => self.clear_stopped(&error),
                }
            }
            _ => Cmd::none(),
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
    /// Deletes one part of the entries that have to go: all of a requested
    /// "Clear history", else the expired ones. The next part is a message of
    /// its own, as all of a large history takes longer than the host gives
    /// one call. A clean-up that is due starts after the last part.
    fn expire(&mut self) -> Cmd<Msg> {
        let part = history::ENTRIES_PER_PART;
        let db = sql_storage::connection();
        let clear = match history::requested_clear(&db) {
            Ok(clear) => clear,
            Err(error) => return self.clear_stopped(&error),
        };
        self.cleaning |= clear.is_some();
        // A clear that failed runs again here, and one that is no longer
        // stored has nothing left to say.
        if self.clear_failed.take().is_some() {
            notify::<StatisticsView>(&Changed);
        }

        // A requested clear deletes whatever the age, so it has no days.
        let (before, days) = match clear {
            Some(before) => (before, None),
            None => {
                let days = settings::get(RETENTION_KEY).unwrap_or(DEFAULT_RETENTION_DAYS);
                let before = history::expired_before(days, time::now_unix_seconds());
                (before, Some(days))
            }
        };
        let deleted = match history::delete_part(&db, before, part) {
            Ok(deleted) => deleted,
            Err(error) if clear.is_some() => return self.clear_stopped(&error),
            Err(error) => {
                warn!(reason = error.to_string(); "Could not delete old entries of the history: {error}");
                0
            }
        };
        if deleted > 0 {
            let entries = if deleted == 1 { "entry" } else { "entries" };
            match days {
                Some(days) => debug!(
                    entries = deleted,
                    days = days;
                    "Deleted {deleted} {entries} older than {days} days"
                ),
                None => debug!(
                    entries = deleted;
                    "Deleted {deleted} {entries} of the cleared history"
                ),
            }
            history_changed();
        }
        self.expiring = deleted == part.unsigned_abs();
        if self.expiring {
            next_part()
        } else if self.cleaning {
            start_clean_up()
        } else {
            Cmd::none()
        }
    }

    /// Makes the database small and its search index fast again, and ends a
    /// "Clear history" whose entries are gone.
    fn clean_up(&mut self) {
        // The last part starts another clean-up, which does the slow work
        // once. After a failed clear none is due.
        if self.expiring || !self.cleaning {
            return;
        }
        let db = sql_storage::connection();
        let ended = history::requested_clear(&db).and_then(|clear| match clear {
            Some(_) => history::finish_clear(&db),
            None => {
                for step in [index::optimize(&db), history::vacuum(&db)] {
                    if let Err(error) = step {
                        warn!(reason = error.to_string(); "Could not tidy the database: {error}");
                    }
                }
                Ok(())
            }
        });
        if let Err(error) = ended {
            // The command is empty: the retention timer runs the clear again.
            drop(self.clear_stopped(&error));
            return;
        }
        self.cleaning = false;
        history_changed();
    }

    /// Says in Settings why "Clear history" is not done. A request that is
    /// stored stays, and the next run of the retention timer goes on with it.
    fn clear_stopped(&mut self, error: &str) -> Cmd<Msg> {
        self.clear_failed = Some(format!("Clearing the history failed: {error}"));
        self.cleaning = false;
        self.expiring = false;
        notify::<StatisticsView>(&Changed);
        Cmd::none()
    }
}

/// Starts the next part. The wait only makes it a call of its own, so one that
/// fails changes nothing.
fn next_part() -> Cmd<Msg> {
    Cmd::task("expire", async {
        let _ = time::sleep(Duration::ZERO).await;
        Msg::Expire
    })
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
///
/// The command makes the previews of the stored pictures.
fn record_waiting_copies() -> Cmd<Msg> {
    let db = sql_storage::connection();
    let mut stored = false;
    let mut previews = Vec::new();
    for change in clipboard_watch::waiting_changes() {
        match record::record(
            &db,
            &change.contents,
            change.source_app.as_deref(),
            time::now_unix_seconds(),
        ) {
            Ok(wanted) => {
                stored = true;
                previews.extend(wanted.map(preview_task));
            }
            // A copy that cannot be stored must not take the next ones with it.
            Err(error) => {
                warn!(reason = error.to_string(); "Could not store a clipboard copy: {error}")
            }
        }
    }
    if stored {
        history_changed();
    }
    Cmd::batch(previews)
}

/// Makes the preview of the picture of the entry `id` in the background.
fn preview_task(id: String) -> Cmd<Msg> {
    Cmd::run(format!("preview:{id}"), make_preview(id))
}

async fn make_preview(id: String) -> Result<(), String> {
    // Read from the database, so that no copy stays in memory. It is gone
    // when the entry was deleted meanwhile.
    let original = history::stored_content(&sql_storage::connection(), &id, Kind::Image)?;
    let Some(original) = original else {
        return Ok(());
    };
    let preview = images::transform(&original, OutputFormat::WebpLossy(85), Some(PREVIEW_SIZE))
        .await
        .map_err(|error| format!("make the preview of a copied picture: {error}"))?;
    if history::insert_preview(&sql_storage::connection(), &id, &preview.content)? {
        history_changed();
    }
    Ok(())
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
