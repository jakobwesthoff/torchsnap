// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Get each copy the user makes, in any app, as a clipboard history needs it.
//!
//! List [`Sub::clipboard`](crate::Sub::clipboard) among your subscriptions.
//! Each copy then reaches `update` as
//! [`GadgetEvent::ClipboardChanged`](crate::GadgetEvent::ClipboardChanged),
//! and [`waiting_changes`] gives its content.
//!
//! The manifest needs `clipboard-watch = true` under `[permissions]`.
//! Without it the host does not start a gadget that reads copies.

use crate::blobs::Blob;
use crate::clipboard::ClipItem;

/// One copy of the user.
#[non_exhaustive]
pub struct ClipboardChange {
    /// Its formats with their content, never empty and each at most once.
    pub contents: Vec<ClipItem>,
    /// The app that made the copy marked it as short-lived, not meant for a
    /// history. Always false on Linux.
    pub transient: bool,
    /// The app that made the copy marked it as made without the user
    /// copying. Always false on Linux.
    pub auto_generated: bool,
    /// The app that made the copy, if it names itself: its bundle identifier
    /// on macOS. Always none on Linux.
    pub source_app: Option<String>,
}

/// The copies that wait for the gadget, oldest first.
///
/// Take them in the `update` that gets the event, as they are gone afterwards.
/// A task you start there can keep a change that `update` took, but finds none
/// when it asks later.
///
/// One copy can hold 512 MiB, and the host stops a gadget that holds more than
/// 1 GiB in blobs. So read what you need and drop one change before you take
/// the next.
pub fn waiting_changes() -> impl Iterator<Item = ClipboardChange> {
    std::iter::from_fn(|| {
        let change = crate::imports::clipboard_watch::take_change()?;
        Some(ClipboardChange {
            contents: change
                .contents
                .into_iter()
                .map(|item| {
                    ClipItem::new(
                        item.format.into(),
                        Blob {
                            inner: item.content,
                        },
                    )
                })
                .collect(),
            transient: change.transient,
            auto_generated: change.auto_generated,
            source_app: change.source_app,
        })
    })
}

#[cfg(test)]
#[path = "clipboard_watch_tests.rs"]
mod tests;
