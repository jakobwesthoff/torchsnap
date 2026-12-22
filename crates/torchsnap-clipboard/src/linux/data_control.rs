// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The clipboard of a Wayland compositor through the data-control
//! protocols (ext, or wlr version 2 or later), over wl-clipboard-rs.
//!
//! A change's offer borrows the watcher and dies with its event, so the
//! watch thread checks the marks and asks for the pipes of the wanted
//! types itself, and a thread per change reads the pipes. The ordering
//! rule of `Delivery` drops a slow read that ends after a newer change
//! was delivered.

use crate::delivery::Delivery;
use crate::linux::formats::{Route, read_plan, stored_bytes, write_items};
use crate::linux::limits::{FORMAT_READ_LIMITS, HINT_READ_LIMITS, ReadFailure};
use crate::linux::marks::{
    PASSWORD_HINT_TYPE, hint_conceals, offers_own_write_marker, offers_password_hint,
};
use crate::linux::pipe_read;
use crate::marks::{OWN_WRITE_TYPE, reads_content};
use crate::watch_handle::WatchHandle;
use crate::{ClipFormat, ClipboardChange, ClipboardError, ContentOrigin, OnChange};
use std::sync::Arc;
use wl_clipboard_rs::copy::{MimeSource, MimeType, Options, Source};
use wl_clipboard_rs::paste::Seat;
use wl_clipboard_rs::watch::{ClipboardEvent, ClipboardType, Offer, Watcher};

/// The data-control clipboard of the compositor the environment names.
/// Each watch and each write opens a Wayland connection of its own.
#[derive(Debug)]
pub struct DataControlClipboard {
    _connected: (),
}

impl DataControlClipboard {
    /// Ok when a data-control watcher can be created: the compositor
    /// offers a seat and ext-data-control or wlr-data-control version 2
    /// or later, which watching and writing need.
    pub fn connect() -> Result<Self, ClipboardError> {
        let probe = Watcher::new(ClipboardType::Regular, Seat::Unspecified)
            .map_err(ClipboardError::DataControlUnavailable)?;
        drop(probe);
        Ok(DataControlClipboard { _connected: () })
    }

    /// Calls `on_change` for every change after this call; the clipboard
    /// as it is now is not reported.
    pub fn watch(&self, on_change: OnChange) -> Result<WatchHandle, ClipboardError> {
        let watcher = Watcher::new(ClipboardType::Regular, Seat::Unspecified)
            .map_err(ClipboardError::DataControlWatch)?;
        let cancel = watcher.cancel_handle();
        let delivery = Arc::new(Delivery::new(on_change));
        let thread_delivery = Arc::clone(&delivery);
        std::thread::Builder::new()
            .name("clipboard-data-control-watch".to_owned())
            .spawn(move || watch_loop(watcher, &thread_delivery))
            .map_err(ClipboardError::ThreadStart)?;
        Ok(WatchHandle::new(
            delivery,
            Box::new(move || cancel.cancel()),
        ))
    }

    /// Puts `text` on the clipboard without the own-write marker, so the
    /// history records it.
    pub fn write_text(&self, text: &str) -> Result<(), ClipboardError> {
        copy(write_items(
            Route::DataControl,
            vec![(ClipFormat::Text, text.as_bytes().to_vec())],
        ))
    }

    /// Puts these formats on the clipboard with the own-write marker, so
    /// the history does not record its own paste.
    pub fn write(&self, items: Vec<(ClipFormat, Vec<u8>)>) -> Result<(), ClipboardError> {
        if items.is_empty() {
            return Err(ClipboardError::NothingToWrite);
        }
        let mut offered = write_items(Route::DataControl, items);
        offered.push((OWN_WRITE_TYPE.to_owned(), Vec::new()));
        copy(offered)
    }
}

/// wl-clipboard-rs serves the copy from a thread of its own until another
/// copy replaces it. Without `omit_additional_text_mime_types` it would
/// add the text types, filled from the first `text/*` source: a file list
/// would be offered as text, and HTML as `UTF8_STRING`.
fn copy(offered: Vec<(String, Vec<u8>)>) -> Result<(), ClipboardError> {
    let sources = offered
        .into_iter()
        .map(|(mime, bytes)| MimeSource {
            source: Source::Bytes(bytes.into_boxed_slice()),
            mime_type: MimeType::Specific(mime),
        })
        .collect();
    let mut options = Options::new();
    options.omit_additional_text_mime_types(true);
    options
        .copy_multi(sources)
        .map_err(ClipboardError::DataControlCopy)
}

// =========================================================================
// The watch thread
// =========================================================================

fn watch_loop(mut watcher: Watcher, delivery: &Arc<Delivery>) {
    let mut events = EventFilter::default();
    let mut sequence: u64 = 0;
    loop {
        let event = match watcher.next_event() {
            Ok(Some(event)) => event,
            // The handle cancelled the watcher.
            Ok(None) => return,
            Err(error) => {
                log::error!("watch the data-control clipboard: {error}; the watch ends");
                return;
            }
        };
        let ClipboardEvent::Changed {
            mime_types,
            mut offer,
            ..
        } = event
        else {
            events.takes(EventKind::Cleared);
            continue;
        };
        if !events.takes(EventKind::Changed) {
            continue;
        }
        sequence += 1;
        let offered: Vec<&str> = mime_types.iter().map(String::as_str).collect();
        read_offer(sequence, plan_offer(&offered), &mut offer, delivery);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EventKind {
    Changed,
    Cleared,
}

/// Which selection events are changes for the history. The watcher's
/// first event is the clipboard at start, which macOS and X11 do not
/// report either, so it is skipped. A cleared clipboard has nothing to
/// record.
#[derive(Default)]
struct EventFilter {
    started: bool,
}

impl EventFilter {
    fn takes(&mut self, kind: EventKind) -> bool {
        let first = !self.started;
        self.started = true;
        !first && kind == EventKind::Changed
    }
}

/// What the watch thread reads of one offer.
#[derive(Debug, PartialEq, Eq)]
struct OfferPlan {
    /// Torchsnap's own write: nothing is read.
    own_write: bool,
    /// Read the password hint before any content.
    hint: bool,
    /// For each format, the first offered type of its row. A Wayland
    /// source serves what it lists, so the other types of the row are not
    /// tried.
    content: Vec<(ClipFormat, &'static str)>,
}

fn plan_offer(offered: &[&str]) -> OfferPlan {
    if offers_own_write_marker(offered) {
        return OfferPlan {
            own_write: true,
            hint: false,
            content: Vec::new(),
        };
    }
    OfferPlan {
        own_write: false,
        hint: offers_password_hint(offered),
        content: read_plan(offered)
            .into_iter()
            .filter_map(|(format, types)| types.first().map(|&first| (format, first)))
            .collect(),
    }
}

/// Carries out `plan` for the change numbered `sequence`. The marks and
/// the pipes are asked for here, while the offer lives; a thread of its
/// own reads the content.
fn read_offer(sequence: u64, plan: OfferPlan, offer: &mut Offer<'_>, delivery: &Arc<Delivery>) {
    let mut origin = ContentOrigin {
        own_write: plan.own_write,
        ..ContentOrigin::default()
    };
    if plan.hint {
        let read = offer
            .receive(PASSWORD_HINT_TYPE)
            .map_err(|error| {
                log::debug!("receive the password hint: {error}");
                ReadFailure::Refused
            })
            .and_then(|pipe| {
                pipe_read::read_all(vec![pipe], &HINT_READ_LIMITS)
                    .pop()
                    .expect("one pipe gives one result")
            });
        origin.concealed = hint_conceals(&read);
    }
    if !reads_content(&origin) {
        let formats = Vec::new();
        delivery.deliver(sequence, ClipboardChange { formats, origin });
        return;
    }

    let pipes: Vec<_> = plan
        .content
        .into_iter()
        .filter_map(|(format, mime)| match offer.receive(mime) {
            Ok(pipe) => Some((format, mime, pipe)),
            Err(error) => {
                log::warn!("receive {mime} of clipboard change {sequence}: {error}");
                None
            }
        })
        .collect();
    if pipes.is_empty() {
        log::debug!("clipboard change {sequence} offers no format the history keeps");
        return;
    }

    let delivery = Arc::clone(delivery);
    let started = std::thread::Builder::new()
        .name("clipboard-data-control-read".to_owned())
        .spawn(move || {
            let (types, pipes): (Vec<_>, Vec<_>) = pipes
                .into_iter()
                .map(|(format, mime, pipe)| ((format, mime), pipe))
                .unzip();
            let reads = types
                .into_iter()
                .zip(pipe_read::read_all(pipes, &FORMAT_READ_LIMITS))
                .map(|((format, mime), read)| {
                    (
                        format,
                        read.and_then(|answer| stored_bytes(format, mime, answer)),
                    )
                })
                .collect();
            match change_from_reads(reads) {
                Some(change) => delivery.deliver(sequence, change),
                None => log::debug!("clipboard change {sequence}: no format could be read"),
            }
        });
    if let Err(error) = started {
        log::warn!("start the reader of clipboard change {sequence}: {error}; the change is lost");
    }
}

/// The change of the formats that could be read, or `None` when none
/// could: such a change gives the history nothing to keep.
fn change_from_reads(
    reads: Vec<(ClipFormat, Result<Vec<u8>, ReadFailure>)>,
) -> Option<ClipboardChange> {
    let formats: Vec<(ClipFormat, Vec<u8>)> = reads
        .into_iter()
        .filter_map(|(format, read)| match read {
            Ok(bytes) => Some((format, bytes)),
            Err(ReadFailure::Refused) => {
                log::debug!("the {format:?} answer was empty or invalid; the format is missing");
                None
            }
            Err(failure) => {
                log::warn!("read {format:?} from the clipboard: {failure}; the format is missing");
                None
            }
        })
        .collect();
    (!formats.is_empty()).then(|| ClipboardChange {
        formats,
        origin: ContentOrigin::default(),
    })
}

#[cfg(test)]
#[path = "data_control_tests.rs"]
mod tests;
