// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Gadget status
//
// What Settings have to say about each gadget: why it does not run, such
// as a start that is still under way, what it reported itself and what the
// host says about it.
// The host keeps one record per gadget, and Settings and the launcher
// notice follow it.
//
// The stored `enabled.<id>` setting is what the user chose; whether
// the gadget runs is a separate, runtime fact. When `enable()` fails
// the host deactivates the gadget but leaves the setting on, so a
// passing failure does not switch the gadget off for good.
// =========================================================

use std::collections::BTreeMap;
use std::sync::Arc;

use tokio::sync::watch;
use torchsnap_base::console::{Level, Log};
use torchsnap_gadget_manifest::GadgetId;

/// The console target of the records host notes write.
const HOST_NOTE_TARGET: &str = "gadget.host";

/// Why a gadget does not run. For display: nothing in the host decides by
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotRunning {
    /// The gadget, turned on, failed to start.
    FailedToStart(String),
    /// The gadget crashed once too often and is off while its switch stays
    /// on. It is not stored, so the app starts the gadget again after its own
    /// restart.
    Crashed(String),
    /// `enable()` runs. A failure or a crash replaces this, and otherwise
    /// it goes when the start has ended.
    Starting,
}

/// What there is to say about one gadget. A gadget with nothing to say has
/// no record.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GadgetStatus {
    pub not_running: Option<NotRunning>,
    /// What the running gadget reported with `report-problem`, such as a
    /// token that stopped working.
    pub problem: Option<String>,
    /// What the host does to the gadget or knows about it that the user
    /// should see, such as calls that run long. Each kind's owner sets and
    /// clears its note; neither the gadget's `clear-problem` nor turning it
    /// off touches them, and a start clears only the kinds a restart ends.
    pub host_notes: BTreeMap<HostNoteKind, String>,
}

impl GadgetStatus {
    /// Why the gadget failed to start, when that is why it does not run.
    pub fn start_failure(&self) -> Option<&String> {
        match &self.not_running {
            Some(NotRunning::FailedToStart(reason)) => Some(reason),
            _ => None,
        }
    }

    /// The cause of the crash, when that is why the gadget does not run.
    pub fn crash(&self) -> Option<&String> {
        match &self.not_running {
            Some(NotRunning::Crashed(cause)) => Some(cause),
            _ => None,
        }
    }
}

/// The status records of all gadgets. Every change that alters a record
/// wakes the subscribers, and a change that alters none wakes nobody.
#[derive(Default)]
pub struct GadgetStatusStore {
    current: watch::Sender<BTreeMap<GadgetId, GadgetStatus>>,
}

/// What a host note is about. A gadget has at most one note of each kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum HostNoteKind {
    /// The host holds the gadget's pictures back.
    Pictures,
    /// A SQL worker the host gave up on still runs.
    SqlWorker,
    /// The gadget's calls run longer than the host waits for.
    SlowCall,
    /// The host cannot watch the clipboard for the gadget.
    ClipboardWatch,
}

impl HostNoteKind {
    /// Whether the gadget's start ends what the note says, so a start
    /// clears it. A SQL worker the host gave up on runs on through a
    /// restart, and so does its note.
    pub fn clears_on_start(self) -> bool {
        match self {
            HostNoteKind::Pictures | HostNoteKind::SlowCall | HostNoteKind::ClipboardWatch => true,
            HostNoteKind::SqlWorker => false,
        }
    }
}

/// The host's notes about one gadget, for host code that runs inside the
/// gadget's runtime and holds no [`GadgetStatusStore`] (its bridge, its SQL
/// storage). Bound to the gadget's id and its console; a clone is the same
/// handle.
#[derive(Clone)]
pub struct HostNotes {
    gadget_id: GadgetId,
    status: Arc<GadgetStatusStore>,
    console: Log,
}

impl HostNotes {
    pub fn new(gadget_id: &GadgetId, status: Arc<GadgetStatusStore>, console: Log) -> Self {
        Self {
            gadget_id: gadget_id.clone(),
            status,
            console,
        }
    }

    pub fn gadget_id(&self) -> &GadgetId {
        &self.gadget_id
    }

    /// Set or replace the note of `kind`, see [`GadgetStatusStore::set_host_note`].
    pub fn set(&self, kind: HostNoteKind, text: impl Into<String>) {
        self.status
            .set_host_note(&self.gadget_id, kind, text.into(), &self.console);
    }

    /// The gadget's console, for a line that is no note.
    pub fn console(&self) -> &Log {
        &self.console
    }

    /// Remove the note of `kind`, see [`GadgetStatusStore::clear_host_note`].
    pub fn clear(&self, kind: HostNoteKind, resolved: &str) {
        self.status
            .clear_host_note(&self.gadget_id, kind, resolved, &self.console);
    }
}

impl std::fmt::Debug for HostNotes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostNotes")
            .field("gadget_id", &self.gadget_id.as_str())
            .finish_non_exhaustive()
    }
}

/// What Settings show when a note has no words.
const BLANK_PROBLEM: &str = "The gadget did not say what is wrong";

/// How many characters of a problem or a host note Settings keep.
const MAX_PROBLEM_TEXT_CHARS: usize = 500;

/// `text` cleaned of characters that do not belong in a line and cut to
/// a length the page can show.
pub fn clean_problem_text(text: &str) -> String {
    let cleaned = torchsnap_ui_kit::text::clean_text(text);
    if torchsnap_ui_kit::text::is_blank(&cleaned) {
        BLANK_PROBLEM.to_owned()
    } else {
        cleaned.chars().take(MAX_PROBLEM_TEXT_CHARS).collect()
    }
}

impl GadgetStatusStore {
    /// The records, now and after every change.
    pub fn subscribe(&self) -> watch::Receiver<BTreeMap<GadgetId, GadgetStatus>> {
        self.current.subscribe()
    }

    /// A gadget that does not run is turned on or started again after a
    /// crash: the problem an earlier run reported goes.
    pub fn turned_on(&self, gadget_id: &GadgetId) {
        self.change(gadget_id, |status| status.problem = None);
    }

    /// `enable()` is about to run. Why the gadget did not run until now no
    /// longer holds.
    pub fn starting(&self, gadget_id: &GadgetId) {
        self.change(gadget_id, |status| {
            status.not_running = Some(NotRunning::Starting);
        });
    }

    /// The start has ended, however it ended.
    pub fn start_ended(&self, gadget_id: &GadgetId) {
        self.change(gadget_id, |status| {
            if status.not_running == Some(NotRunning::Starting) {
                status.not_running = None;
            }
        });
    }

    pub fn failed_to_start(&self, gadget_id: &GadgetId, reason: String) {
        self.change(gadget_id, |status| {
            status.not_running = Some(NotRunning::FailedToStart(reason));
        });
    }

    /// The user turned the gadget off, which is then not failed in any way.
    pub fn turned_off(&self, gadget_id: &GadgetId) {
        self.change(gadget_id, |status| {
            status.not_running = None;
            status.problem = None;
        });
    }

    pub fn crashed(&self, gadget_id: &GadgetId, cause: String) {
        self.change(gadget_id, |status| {
            status.not_running = Some(NotRunning::Crashed(cause));
            status.problem = None;
        });
    }

    /// Keep what the running gadget reports as wrong, or with `None` drop
    /// it.
    pub fn set_problem(&self, gadget_id: &GadgetId, text: Option<String>) {
        self.change(gadget_id, |status| status.problem = text);
    }

    /// Set or replace the host's note of `kind` about `gadget_id`. The
    /// gadget's console gets `text` as a warning when the note is new or
    /// says something else.
    pub fn set_host_note(
        &self,
        gadget_id: &GadgetId,
        kind: HostNoteKind,
        text: String,
        console: &Log,
    ) {
        let text = clean_problem_text(&text);
        let changed = self.change(gadget_id, |status| {
            status.host_notes.insert(kind, text.clone());
        });
        if changed {
            console.write(Level::Warn, HOST_NOTE_TARGET, text, Vec::new(), None);
        }
    }

    /// Remove the host's note of `kind` about `gadget_id`. The gadget's
    /// console gets `resolved` when there was a note to remove.
    pub fn clear_host_note(
        &self,
        gadget_id: &GadgetId,
        kind: HostNoteKind,
        resolved: &str,
        console: &Log,
    ) {
        let removed = self.change(gadget_id, |status| {
            status.host_notes.remove(&kind);
        });
        if removed {
            console.write(Level::Info, HOST_NOTE_TARGET, resolved, Vec::new(), None);
        }
    }

    /// The gadget starts: its host notes go that the start ends.
    pub fn clear_host_notes_on_start(&self, gadget_id: &GadgetId) {
        self.change(gadget_id, |status| {
            status.host_notes.retain(|kind, _| !kind.clears_on_start());
        });
    }

    /// Wake the subscribers although no record changed, for what they read
    /// beside the records, such as which running gadget owns a prefix.
    pub fn announce(&self) {
        self.current.send_modify(|_| {});
    }

    /// Apply `change` to the record of `gadget_id` and return whether it
    /// altered it. `change` runs under the channel's lock, so it may not
    /// write to the console or call a gadget.
    fn change(&self, gadget_id: &GadgetId, change: impl FnOnce(&mut GadgetStatus)) -> bool {
        self.current.send_if_modified(|records| {
            let before = records.get(gadget_id).cloned().unwrap_or_default();
            let mut after = before.clone();
            change(&mut after);
            if after == before {
                return false;
            }
            if after == GadgetStatus::default() {
                records.remove(gadget_id);
            } else {
                records.insert(gadget_id.clone(), after);
            }
            true
        })
    }
}

/// The enable failures, crash causes and problems by gadget, and the host
/// notes of one gadget, for tests.
#[cfg(any(test, feature = "test-support"))]
impl GadgetStatusStore {
    pub fn enable_failures(&self) -> BTreeMap<GadgetId, String> {
        self.texts(GadgetStatus::start_failure)
    }

    pub fn crashes(&self) -> BTreeMap<GadgetId, String> {
        self.texts(GadgetStatus::crash)
    }

    pub fn problems(&self) -> BTreeMap<GadgetId, String> {
        self.texts(|status| status.problem.as_ref())
    }

    fn texts(&self, text: fn(&GadgetStatus) -> Option<&String>) -> BTreeMap<GadgetId, String> {
        self.current
            .borrow()
            .iter()
            .filter_map(|(id, status)| Some((id.clone(), text(status)?.clone())))
            .collect()
    }
}

/// The kinds and texts of the host notes of `gadget`, in order.
#[cfg(any(test, feature = "test-support"))]
pub fn notes_of(status: &GadgetStatusStore, gadget: &GadgetId) -> Vec<(HostNoteKind, String)> {
    status
        .current
        .borrow()
        .get(gadget)
        .map(|status| {
            status
                .host_notes
                .iter()
                .map(|(kind, text)| (*kind, text.clone()))
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "gadget_status_tests.rs"]
mod tests;
