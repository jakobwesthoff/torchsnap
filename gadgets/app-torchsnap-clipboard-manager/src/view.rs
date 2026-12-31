// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The history in the launcher: a list of the entries, newest first, beside
//! the pane for the detail of an entry. Typing searches it.
//!
//! The view keeps only the `seq` of each entry the query finds. When the
//! launcher asks for some of the rows, the list reads their entries from the
//! database and builds them.

use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::clipboard::{self, ClipFormat, WriteMarks};
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::sql_storage;

use crate::detail::{self, Detail};
use crate::history::{self, ListedEntry};
use crate::index;
use crate::{ClipboardGadget, Msg, history_changed};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum HistoryMsg {
    /// The history was changed outside this view.
    Changed,
    /// Copy the entry with this id to the clipboard again.
    Paste(String),
    /// Remove the entry with this id.
    Remove(String),
}

pub struct HistoryView {
    query: String,
    /// The `seq` of each entry the query finds, newest first, shared with
    /// the list's row source. Or why the history could not be read, which
    /// shows in place of the list.
    found: Result<Arc<[i64]>, String>,
    /// The selected entry, loaded when the selection rests on it and after
    /// a change of the history.
    detail: Option<Detail>,
}

impl View for HistoryView {
    const NAME: &'static str = "history";
    type Context = ClipboardGadget;
    type Msg = HistoryMsg;

    fn open(_: &ClipboardGadget, request: OpenRequest) -> Result<(Self, Cmd<HistoryMsg>), String> {
        let mut view = HistoryView {
            query: request.query,
            found: Ok(Arc::default()),
            detail: None,
        };
        view.reload();
        Ok((view, Cmd::none()))
    }

    fn update(&mut self, _: &ClipboardGadget, event: Event<HistoryMsg>) -> Cmd<HistoryMsg> {
        match event {
            Event::Query(query) => {
                self.query = query;
                self.reload();
                Cmd::none()
            }
            Event::Msg(HistoryMsg::Changed) => {
                self.reload();
                self.reload_detail()
            }
            // Sent once the selection rests, so holding an arrow key loads one
            // entry, not one per row passed.
            Event::Selected { key, .. } => self.select(key.as_deref()),
            Event::Msg(HistoryMsg::Paste(id)) => match paste(&id) {
                Ok(()) => Cmd::batch([
                    Cmd::dismiss(),
                    to_gadget::<ClipboardGadget, _>(Msg::Pasted(id)),
                ]),
                Err(error) => Cmd::show_message(format!("Copying the entry failed: {error}")),
            },
            // The removed row is gone from the next tree; the host moves the
            // selection and reports it as `Selected`.
            Event::Msg(HistoryMsg::Remove(id)) => {
                match history::remove(&sql_storage::connection(), &id) {
                    Ok(()) => {
                        self.reload();
                        history_changed();
                        Cmd::none()
                    }
                    Err(error) => Cmd::show_message(format!("Removing the entry failed: {error}")),
                }
            }
            _ => Cmd::none(),
        }
    }

    fn view(&self) -> ui::Primitive<HistoryMsg> {
        let seqs = match &self.found {
            Ok(seqs) if !seqs.is_empty() => Arc::clone(seqs),
            _ => return self.empty_state(),
        };
        let list = ui::List {
            size: ui::EntrySize::Compact,
            ..ui::List::new(
                "history",
                "Clipboard history",
                ui::RowSource::new(seqs.len(), move |range| rows(&seqs[range])),
            )
        };
        let detail = self.detail.as_ref().map(Detail::tree);
        let mut view = ui::list_with_detail(ui::ListWithDetail::new(list, detail));
        // The history takes the launcher's whole view area, however few
        // entries it lists (ADR 49).
        if let ui::Primitive::Div(root) = &mut view {
            root.sizing.min.height = ui::Size::Fraction(1.0);
        }
        view
    }

    fn subscriptions(&self) -> Vec<Sub<HistoryMsg>> {
        vec![Sub::selection()]
    }
}

impl HistoryView {
    fn select(&mut self, key: Option<&str>) -> Cmd<HistoryMsg> {
        self.detail = None;
        let Some(id) = key else {
            return Cmd::none();
        };
        match detail::load(&sql_storage::connection(), id) {
            Ok(detail) => {
                self.detail = detail;
                Cmd::none()
            }
            Err(error) => loading_failed(&error),
        }
    }

    /// Loads the shown entry again. The host reports no selection while the
    /// same entry stays selected, though a change can be to that entry.
    ///
    /// An entry that is gone stays in the pane until the host reports the
    /// next selection, so that removing one does not flash the placeholder.
    fn reload_detail(&mut self) -> Cmd<HistoryMsg> {
        let Some(shown) = &self.detail else {
            return Cmd::none();
        };
        match detail::load(&sql_storage::connection(), shown.id()) {
            Ok(Some(detail)) => {
                self.detail = Some(detail);
                Cmd::none()
            }
            Ok(None) => Cmd::none(),
            Err(error) => loading_failed(&error),
        }
    }

    fn reload(&mut self) {
        self.found = index::matching_seqs(&sql_storage::connection(), &self.query).map(Arc::from);
    }

    fn empty_state(&self) -> ui::Primitive<HistoryMsg> {
        let history_icon = Icon::Hero("clipboard-document-list".into());
        let (icon, title, description) = match &self.found {
            Err(error) => (
                Icon::Hero("exclamation-triangle".into()),
                "Search failed",
                Some(error.as_str()),
            ),
            Ok(_) if !self.query.trim().is_empty() => (history_icon, "No matches found", None),
            Ok(_) => (
                history_icon,
                "Clipboard history is empty",
                Some("Copied text, images and files show up here"),
            ),
        };
        ui::empty_state(ui::EmptyState {
            icon: Some(icon),
            description: description.map(Into::into),
            ..ui::EmptyState::new(title)
        })
    }
}

fn loading_failed(error: &str) -> Cmd<HistoryMsg> {
    Cmd::show_message(format!("Loading the entry failed: {error}"))
}

/// Copies the entry `id` to the clipboard again, with every format it was
/// copied with. The mark keeps the copy out of the history.
fn paste(id: &str) -> Result<(), String> {
    let contents = history::stored_contents(&sql_storage::connection(), id)?;
    let own_write = WriteMarks {
        own_write: true,
        ..WriteMarks::default()
    };
    clipboard::write(&contents, own_write).map_err(|error| error.to_string())
}

/// The row of each entry of `seqs`, in their order.
fn rows(seqs: &[i64]) -> Vec<ui::Primitive<HistoryMsg>> {
    let mut entries =
        history::list_entries(&sql_storage::connection(), seqs).unwrap_or_else(|error| {
            warn!("the rows of the history could not be read: {error}");
            HashMap::new()
        });
    seqs.iter()
        .map(|seq| match entries.remove(seq) {
            Some(entry) => row(entry),
            None => stand_in_row(*seq),
        })
        .collect()
}

fn row(entry: ListedEntry) -> ui::Primitive<HistoryMsg> {
    let actions = Actions::new()
        .primary("Copy to Clipboard", HistoryMsg::Paste(entry.id.clone()))
        // Removing a single entry needs no confirmation.
        .delete(Action::labeled(
            "Remove",
            HistoryMsg::Remove(entry.id.clone()),
        ));
    ui::list_entry(ui::ListEntry {
        icon: Some(format_icon(entry.primary_format)),
        subtitle: Some(ui::Subtitle::Time {
            unix_seconds: entry.copied_at,
        }),
        size: ui::EntrySize::Compact,
        text: ui::EntryText::Small,
        actions,
        ..ui::ListEntry::new(entry.id, entry.title)
    })
}

/// Stands in for an entry that could not be read, so the list keeps its
/// count. The host refuses a row without a title and two rows with the same
/// row key.
fn stand_in_row(seq: i64) -> ui::Primitive<HistoryMsg> {
    ui::list_entry(ui::ListEntry {
        size: ui::EntrySize::Compact,
        ..ui::ListEntry::new(format!("gone-{seq}"), "Entry not available")
    })
}

fn format_icon(format: ClipFormat) -> Icon {
    let name = match format {
        ClipFormat::Text => "document-text",
        ClipFormat::Html => "code-bracket",
        ClipFormat::Rtf => "document",
        ClipFormat::Files => "folder",
        ClipFormat::Image => "photo",
    };
    Icon::Hero(name.into())
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
