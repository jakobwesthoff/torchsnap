// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Gadget enable failures
//
// The stored `enabled.<id>` setting is what the user chose; whether
// the gadget runs is a separate, runtime fact. When `enable()` fails
// the host deactivates the gadget but leaves the setting on, so a
// passing failure does not switch the gadget off for good. The error
// is kept here per gadget id, and Settings show it under the gadget's
// switch until the gadget starts or the user turns it off.
// =========================================================

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};

use torchsnap_base::console::{Level, Log};
use torchsnap_gadget_manifest::GadgetId;

/// The console target of the records host notes write.
const HOST_NOTE_TARGET: &str = "gadget.host";

/// Emitted to every window when a gadget's enable failure is recorded
/// or cleared.
pub const GADGET_ENABLE_FAILURES_CHANGED: &str = "gadget-enable-failures-changed";

/// Why gadgets that are turned on failed to start, keyed by gadget id.
#[derive(Default)]
pub struct EnableFailures {
    failures: Mutex<BTreeMap<GadgetId, String>>,
    on_change: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

impl EnableFailures {
    /// Run `on_change` after every change to the failures. Set once,
    /// when the app handle that announces the change exists.
    pub fn set_on_change(&self, on_change: impl Fn() + Send + Sync + 'static) {
        torchsnap_base::best_effort::discard(
            self.on_change.set(Box::new(on_change)),
            "only the first value is kept",
        );
    }

    pub fn record(&self, gadget_id: &GadgetId, reason: String) {
        let previous = self.lock().insert(gadget_id.clone(), reason.clone());
        let changed = previous.as_ref() != Some(&reason);
        self.announce(changed);
    }

    pub fn clear(&self, gadget_id: &GadgetId) {
        let changed = self.lock().remove(gadget_id).is_some();
        self.announce(changed);
    }

    pub fn snapshot(&self) -> BTreeMap<GadgetId, String> {
        self.lock().clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<GadgetId, String>> {
        self.failures
            .lock()
            .expect("enable failures lock is never poisoned")
    }

    /// Runs after the lock is released, so `on_change` may read the
    /// failures itself.
    fn announce(&self, changed: bool) {
        if changed && let Some(on_change) = self.on_change.get() {
            on_change();
        }
    }
}

/// Why gadgets that crashed were turned off, keyed by gadget id.
///
/// A crash switches the gadget off in the stored settings, so Settings
/// show the cause beside the off switch, and the launcher names the
/// gadget in its notice, until the user turns the gadget on again. The
/// notes are not stored: after a restart the gadget is still off, without
/// a cause. They are kept apart from [`EnableFailures`] because turning a
/// gadget off clears its enable failure, and a crash writes exactly that
/// switch.
#[derive(Default)]
pub struct CrashNotes {
    notes: Mutex<BTreeMap<GadgetId, String>>,
    on_change: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

impl CrashNotes {
    /// Run `on_change` after every change to the notes. Set once, when
    /// the app handle that announces the change exists.
    pub fn set_on_change(&self, on_change: impl Fn() + Send + Sync + 'static) {
        torchsnap_base::best_effort::discard(
            self.on_change.set(Box::new(on_change)),
            "only the first value is kept",
        );
    }

    pub fn record(&self, gadget_id: &GadgetId, cause: String) {
        let previous = self.lock().insert(gadget_id.clone(), cause.clone());
        self.announce(previous.as_ref() != Some(&cause));
    }

    pub fn clear(&self, gadget_id: &GadgetId) {
        let removed = self.lock().remove(gadget_id).is_some();
        self.announce(removed);
    }

    pub fn snapshot(&self) -> BTreeMap<GadgetId, String> {
        self.lock().clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<GadgetId, String>> {
        self.notes
            .lock()
            .expect("crash notes lock is never poisoned")
    }

    /// Runs after the lock is released, so `on_change` may read the
    /// notes itself.
    fn announce(&self, changed: bool) {
        if changed && let Some(on_change) = self.on_change.get() {
            on_change();
        }
    }
}

/// Tells the app that some gadget started or stopped running, so a page
/// that lists what a running gadget claims (its prefixes) reads it again.
#[derive(Default)]
pub struct StatusAnnouncer {
    on_change: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

impl StatusAnnouncer {
    /// Run `on_change` at every announcement. Set once, when the services
    /// that announce exist.
    pub fn set_on_change(&self, on_change: impl Fn() + Send + Sync + 'static) {
        torchsnap_base::best_effort::discard(
            self.on_change.set(Box::new(on_change)),
            "only the first value is kept",
        );
    }

    pub fn announce(&self) {
        if let Some(on_change) = self.on_change.get() {
            on_change();
        }
    }
}

/// What a running gadget told the host is wrong, keyed by gadget id.
///
/// A gadget reports a problem with `report-problem` while it keeps
/// running (a token that stopped working, a service that does not
/// answer). Settings show the text under the gadget's switch until the
/// gadget clears it with `clear-problem`, is turned off, crashes or
/// starts again.
///
/// The host keeps notes of its own next to them ([`HostNoteKind`]): what
/// it does to the gadget or knows about it that the user should see, such
/// as calls that run long. Each kind's owner sets and clears its note;
/// neither the gadget's `clear-problem` nor turning it off touches them,
/// and a start clears only the kinds a restart ends.
#[derive(Default)]
pub struct ProblemNotes {
    notes: Mutex<BTreeMap<GadgetId, String>>,
    host: Mutex<BTreeMap<GadgetId, BTreeMap<HostNoteKind, String>>>,
    on_change: OnceLock<Box<dyn Fn() + Send + Sync>>,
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
}

impl HostNoteKind {
    /// Whether the gadget's start ends what the note says, so a start
    /// clears it. A SQL worker the host gave up on runs on through a
    /// restart, and so does its note.
    pub fn clears_on_start(self) -> bool {
        match self {
            HostNoteKind::Pictures | HostNoteKind::SlowCall => true,
            HostNoteKind::SqlWorker => false,
        }
    }
}

/// The host's notes about one gadget, for host code that runs inside the
/// gadget's runtime and holds no [`ProblemNotes`] (its bridge, its SQL
/// storage). Bound to the gadget's id and its console; a clone is the same
/// handle.
#[derive(Clone)]
pub struct HostNotes {
    gadget_id: GadgetId,
    notes: Arc<ProblemNotes>,
    console: Log,
}

impl HostNotes {
    pub fn new(gadget_id: &GadgetId, notes: Arc<ProblemNotes>, console: Log) -> Self {
        Self {
            gadget_id: gadget_id.clone(),
            notes,
            console,
        }
    }

    pub fn gadget_id(&self) -> &GadgetId {
        &self.gadget_id
    }

    /// Set or replace the note of `kind`, see [`ProblemNotes::set_host_note`].
    pub fn set(&self, kind: HostNoteKind, text: impl Into<String>) {
        self.notes
            .set_host_note(&self.gadget_id, kind, text.into(), &self.console);
    }

    /// The gadget's console, for a line that is no note.
    pub fn console(&self) -> &Log {
        &self.console
    }

    /// Remove the note of `kind`, see [`ProblemNotes::clear_host_note`].
    pub fn clear(&self, kind: HostNoteKind, resolved: &str) {
        self.notes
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

/// One note the host keeps about a gadget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostNote {
    pub kind: HostNoteKind,
    pub text: String,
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

impl ProblemNotes {
    /// Run `on_change` after every change to the notes. Set once, when
    /// the services that announce the change exist.
    pub fn set_on_change(&self, on_change: impl Fn() + Send + Sync + 'static) {
        torchsnap_base::best_effort::discard(
            self.on_change.set(Box::new(on_change)),
            "only the first value is kept",
        );
    }

    pub fn record(&self, gadget_id: &GadgetId, text: String) {
        let previous = self.lock().insert(gadget_id.clone(), text.clone());
        self.announce(previous.as_ref() != Some(&text));
    }

    pub fn clear(&self, gadget_id: &GadgetId) {
        let removed = self.lock().remove(gadget_id).is_some();
        self.announce(removed);
    }

    pub fn snapshot(&self) -> BTreeMap<GadgetId, String> {
        self.lock().clone()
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
        let previous = self
            .host_lock()
            .entry(gadget_id.clone())
            .or_default()
            .insert(kind, text.clone());
        let changed = previous.as_ref() != Some(&text);
        if changed {
            console.write(Level::Warn, HOST_NOTE_TARGET, text, Vec::new(), None);
        }
        self.announce(changed);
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
        let removed = {
            let mut host = self.host_lock();
            let removed = host
                .get_mut(gadget_id)
                .and_then(|notes| notes.remove(&kind))
                .is_some();
            if host.get(gadget_id).is_some_and(BTreeMap::is_empty) {
                host.remove(gadget_id);
            }
            removed
        };
        if removed {
            console.write(Level::Info, HOST_NOTE_TARGET, resolved, Vec::new(), None);
        }
        self.announce(removed);
    }

    /// The host's notes about each gadget, in the order of their kind.
    pub fn host_notes(&self) -> BTreeMap<GadgetId, Vec<HostNote>> {
        self.host_lock()
            .iter()
            .map(|(gadget, notes)| {
                let notes = notes
                    .iter()
                    .map(|(kind, text)| HostNote {
                        kind: *kind,
                        text: text.clone(),
                    })
                    .collect();
                (gadget.clone(), notes)
            })
            .collect()
    }

    /// The gadget starts: its host notes go that the start ends.
    pub fn clear_host_notes_on_start(&self, gadget_id: &GadgetId) {
        let removed = {
            let mut host = self.host_lock();
            let Some(notes) = host.get_mut(gadget_id) else {
                return;
            };
            let before = notes.len();
            notes.retain(|kind, _| !kind.clears_on_start());
            let removed = notes.len() != before;
            if notes.is_empty() {
                host.remove(gadget_id);
            }
            removed
        };
        self.announce(removed);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<GadgetId, String>> {
        self.notes
            .lock()
            .expect("problem notes lock is never poisoned")
    }

    fn host_lock(
        &self,
    ) -> std::sync::MutexGuard<'_, BTreeMap<GadgetId, BTreeMap<HostNoteKind, String>>> {
        self.host.lock().expect("host notes lock is never poisoned")
    }

    /// Runs after the lock is released, so `on_change` may read the
    /// notes itself.
    fn announce(&self, changed: bool) {
        if changed && let Some(on_change) = self.on_change.get() {
            on_change();
        }
    }
}

/// The kinds and texts of the host notes of `gadget`, in order.
#[cfg(any(test, feature = "test-support"))]
pub fn notes_of(notes: &ProblemNotes, gadget: &GadgetId) -> Vec<(HostNoteKind, String)> {
    notes
        .host_notes()
        .remove(gadget)
        .unwrap_or_default()
        .into_iter()
        .map(|note| (note.kind, note.text))
        .collect()
}

#[cfg(test)]
#[path = "gadget_status_tests.rs"]
mod tests;
