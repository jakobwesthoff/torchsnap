// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `ConsolePort`, the console window's way into core's collector
//! (ADR 0037).

use futures::future::BoxFuture;
use futures::stream::BoxStream;
use std::sync::Arc;

use torchsnap_base::console::{Batch, Record};

/// The crash report of an earlier run that the console has put into the
/// collector as a note. Handed back to [`ConsolePort::mark_crash_seen`]
/// once a window displayed the note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrashNote {
    /// The modification time of `crash.log` the note is about, as the
    /// marker file stores it.
    pub stamp: String,
}

pub trait ConsolePort: Send + Sync + 'static {
    /// Whether the collector runs, which is the `dev_console.enabled`
    /// setting. One atomic load, so any thread may ask.
    fn enabled(&self) -> bool;

    /// The records held and every one that follows. The first batch is
    /// the history and comes from the same read as the live batches, so
    /// no record falls between them. The stream ends when collection
    /// stops, and dropping it ends the subscription. `None` while the
    /// setting is off.
    fn stream(&self) -> Option<BoxStream<'static, Batch>>;

    /// Empties the buffer for every reader.
    fn clear(&self);

    /// Writes the note about a crash the console has not shown yet into
    /// the collector and returns what [`mark_crash_seen`] needs. `None`
    /// when there is no unseen crash, and always while the setting is
    /// off: the note waits for the next time the console runs. Reads
    /// files, so the call is a future the adapter runs off the main
    /// thread.
    ///
    /// [`mark_crash_seen`]: ConsolePort::mark_crash_seen
    fn take_crash_note(&self) -> BoxFuture<'static, Option<CrashNote>>;

    /// Records that the note was displayed, so the next window does not
    /// show it again. Writes a file.
    fn mark_crash_seen(&self, note: CrashNote) -> BoxFuture<'static, ()>;

    /// What a copy of `record` puts on the clipboard: its line and each
    /// detail ([`View::copy_record`]). The text of a stack is resolved
    /// first, which is slow the first time, so the adapter runs it off the
    /// main thread.
    ///
    /// [`View::copy_record`]: torchsnap_base::console::View::copy_record
    fn copy_text(&self, record: Arc<Record>) -> BoxFuture<'static, String>;

    /// The text of each detail of `record`, in the order of its details.
    /// Resolved off the main thread for the same reason as
    /// [`copy_text`](ConsolePort::copy_text). The list is empty when the
    /// job did not run.
    fn detail_texts(&self, record: Arc<Record>) -> BoxFuture<'static, Vec<Arc<str>>>;
}
