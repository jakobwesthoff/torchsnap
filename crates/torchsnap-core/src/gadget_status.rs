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
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use crate::console::{Level, Log};
use crate::gadgets::{Gadget, GadgetMessage};

/// The console target of the records host notes write.
const HOST_NOTE_TARGET: &str = "gadget.host";

/// Emitted to every window when a gadget's enable failure is recorded
/// or cleared.
pub const GADGET_ENABLE_FAILURES_CHANGED: &str = "gadget-enable-failures-changed";

/// Why gadgets that are turned on failed to start, keyed by gadget id.
#[derive(Default)]
pub struct EnableFailures {
    failures: Mutex<BTreeMap<String, String>>,
    on_change: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

impl EnableFailures {
    /// Run `on_change` after every change to the failures. Set once,
    /// when the app handle that announces the change exists.
    pub fn set_on_change(&self, on_change: impl Fn() + Send + Sync + 'static) {
        crate::best_effort::discard(
            self.on_change.set(Box::new(on_change)),
            "only the first value is kept",
        );
    }

    pub fn record(&self, gadget_id: &str, reason: String) {
        let previous = self.lock().insert(gadget_id.to_string(), reason.clone());
        let changed = previous.as_ref() != Some(&reason);
        self.announce(changed);
    }

    pub fn clear(&self, gadget_id: &str) {
        let changed = self.lock().remove(gadget_id).is_some();
        self.announce(changed);
    }

    pub fn snapshot(&self) -> BTreeMap<String, String> {
        self.lock().clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, String>> {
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
    notes: Mutex<BTreeMap<String, String>>,
    on_change: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

impl CrashNotes {
    /// Run `on_change` after every change to the notes. Set once, when
    /// the app handle that announces the change exists.
    pub fn set_on_change(&self, on_change: impl Fn() + Send + Sync + 'static) {
        crate::best_effort::discard(
            self.on_change.set(Box::new(on_change)),
            "only the first value is kept",
        );
    }

    pub fn record(&self, gadget_id: &str, cause: String) {
        let previous = self.lock().insert(gadget_id.to_string(), cause.clone());
        self.announce(previous.as_ref() != Some(&cause));
    }

    pub fn clear(&self, gadget_id: &str) {
        let removed = self.lock().remove(gadget_id).is_some();
        self.announce(removed);
    }

    pub fn snapshot(&self) -> BTreeMap<String, String> {
        self.lock().clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, String>> {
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
        crate::best_effort::discard(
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
    notes: Mutex<BTreeMap<String, String>>,
    host: Mutex<BTreeMap<String, BTreeMap<HostNoteKind, String>>>,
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
    gadget_id: Arc<str>,
    notes: Arc<ProblemNotes>,
    console: Log,
}

impl HostNotes {
    pub fn new(gadget_id: &str, notes: Arc<ProblemNotes>, console: Log) -> Self {
        Self {
            gadget_id: Arc::from(gadget_id),
            notes,
            console,
        }
    }

    pub fn gadget_id(&self) -> &str {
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
            .field("gadget_id", &self.gadget_id)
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
const PROBLEM_TEXT_LIMIT: usize = 500;

/// `text` cleaned of characters that do not belong in a line and cut to
/// a length the page can show.
pub(crate) fn clean_problem_text(text: &str) -> String {
    let cleaned = torchsnap_gadget_ui::ui::clean_text(text);
    if torchsnap_gadget_ui::ui::is_blank(&cleaned) {
        BLANK_PROBLEM.to_owned()
    } else {
        cleaned.chars().take(PROBLEM_TEXT_LIMIT).collect()
    }
}

impl ProblemNotes {
    /// Run `on_change` after every change to the notes. Set once, when
    /// the services that announce the change exist.
    pub fn set_on_change(&self, on_change: impl Fn() + Send + Sync + 'static) {
        crate::best_effort::discard(
            self.on_change.set(Box::new(on_change)),
            "only the first value is kept",
        );
    }

    pub fn record(&self, gadget_id: &str, text: String) {
        let previous = self.lock().insert(gadget_id.to_string(), text.clone());
        self.announce(previous.as_ref() != Some(&text));
    }

    pub fn clear(&self, gadget_id: &str) {
        let removed = self.lock().remove(gadget_id).is_some();
        self.announce(removed);
    }

    pub fn snapshot(&self) -> BTreeMap<String, String> {
        self.lock().clone()
    }

    /// Set or replace the host's note of `kind` about `gadget_id`. The
    /// gadget's console gets `text` as a warning when the note is new or
    /// says something else.
    pub fn set_host_note(&self, gadget_id: &str, kind: HostNoteKind, text: String, console: &Log) {
        let text = clean_problem_text(&text);
        let previous = self
            .host_lock()
            .entry(gadget_id.to_owned())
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
        gadget_id: &str,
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
    pub fn host_notes(&self) -> BTreeMap<String, Vec<HostNote>> {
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
    fn clear_host_notes_on_start(&self, gadget_id: &str) {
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

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, String>> {
        self.notes
            .lock()
            .expect("problem notes lock is never poisoned")
    }

    fn host_lock(
        &self,
    ) -> std::sync::MutexGuard<'_, BTreeMap<String, BTreeMap<HostNoteKind, String>>> {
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

/// Start `gadget` and keep its failure, if any. Returns whether
/// `enable()` failed.
///
/// A retry in flight is not a failure, so the earlier record goes
/// before `enable()` runs. A failure is recorded only while the
/// gadget is still meant to run: when the user turned it off during
/// `enable()`, `active` is already `false` and the gadget is simply
/// off.
pub(crate) fn enable_gadget(
    gadget: &dyn Gadget,
    active: &AtomicBool,
    failures: &EnableFailures,
) -> bool {
    let id = gadget.id();
    failures.clear(id);

    let Err(e) = gadget.enable() else {
        return false;
    };
    log::error!("gadget {id}: enable failed: {e:#}");
    if active
        .compare_exchange(true, false, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
    {
        failures.record(id, shown_reason(&e));
    }
    true
}

/// What Settings show for a failed `enable()`: the gadget's own
/// message when the chain carries one, otherwise the whole chain, the
/// host context a native gadget's error is built from.
fn shown_reason(error: &anyhow::Error) -> String {
    match error.downcast_ref::<GadgetMessage>() {
        Some(message) => message.0.clone(),
        None => format!("{error:#}"),
    }
}

/// Start `gadget` and remember that it runs. `running` says that
/// `enable()` returned and no `disable()` or crash followed; `active`
/// only says the gadget is meant to run, and is already set before the
/// first start. A gadget switched off or crashed while `enable()` ran is
/// not running. Returns whether `enable()` failed.
pub(crate) fn start_gadget(
    gadget: &dyn Gadget,
    active: &AtomicBool,
    running: &AtomicBool,
    failures: &EnableFailures,
) -> bool {
    start_with(gadget, active, running, failures, || {})
}

/// [`start_gadget`] with a step that runs once `running` is set, for a
/// test to put a crash exactly there.
fn start_with(
    gadget: &dyn Gadget,
    active: &AtomicBool,
    running: &AtomicBool,
    failures: &EnableFailures,
    after_enable: impl FnOnce(),
) -> bool {
    let failed = enable_gadget(gadget, active, failures);
    if failed {
        return true;
    }

    // `running` is set before `active` is read. A crash clears both, so a
    // crash after the store is seen by the read, and a crash before it has
    // cleared `active` already. Reading first would leave a window in
    // which the store puts `running` back after the crash cleared it.
    running.store(true, Ordering::SeqCst);
    after_enable();
    if !active.load(Ordering::SeqCst) {
        running.store(false, Ordering::SeqCst);
    }
    false
}

/// Apply a change of the stored `enabled.<id>` setting to the gadget:
/// turning it on starts a gadget that does not run, turning a running
/// gadget off stops it. A gadget that is off is not failed, whether or not
/// it started. Turning a crashed gadget on drops the note of its crash, and
/// a gadget that starts or stops starts over without the problems it
/// reported.
pub(crate) fn apply_enabled_setting(
    gadget: &dyn Gadget,
    active: &AtomicBool,
    running: &AtomicBool,
    failures: &EnableFailures,
    crashes: &CrashNotes,
    problems: &ProblemNotes,
    new_enabled: bool,
) {
    active.store(new_enabled, Ordering::SeqCst);
    if new_enabled {
        if !running.load(Ordering::SeqCst) {
            crashes.clear(gadget.id());
            problems.clear(gadget.id());
            // The pool first, so a note it brings up to date after the
            // start finds no hung decode in the gadget's places.
            crate::runtime::ImagePool::shared().gadget_started(gadget.id());
            problems.clear_host_notes_on_start(gadget.id());
            start_gadget(gadget, active, running, failures);
        }
    } else {
        if running.swap(false, Ordering::SeqCst) {
            gadget.disable();
        }
        failures.clear(gadget.id());
        problems.clear(gadget.id());
    }
}

/// Whether Retry may start a gadget, given its stored `enabled.<id>`
/// value: only while the user has it turned on. Retry restarts a
/// failed gadget; it never overrides the switch.
fn retry_allowed(stored: Option<&serde_json::Value>) -> anyhow::Result<()> {
    match stored {
        Some(serde_json::Value::Bool(true)) => Ok(()),
        _ => anyhow::bail!("the gadget is turned off"),
    }
}

/// Retry a gadget's start: `stored` reads its `enabled.<id>` setting,
/// `dispatch` delivers a switch value the way a settings change does.
///
/// The stored setting is read again afterwards: when the user turned
/// the gadget off between the first read and the dispatch, the `true`
/// dispatched here would otherwise leave a gadget running whose switch
/// is off.
pub(crate) fn retry_with(
    stored: impl Fn() -> Option<serde_json::Value>,
    dispatch: impl Fn(bool),
) -> anyhow::Result<()> {
    retry_allowed(stored().as_ref())?;

    dispatch(true);

    if retry_allowed(stored().as_ref()).is_err() {
        dispatch(false);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;
    use std::sync::mpsc;
    use std::time::Duration;

    /// How long a test waits at a gate before it fails instead of
    /// hanging the whole test binary.
    const GATE_TIMEOUT: Duration = Duration::from_secs(10);

    use super::*;
    use crate::commands::types::NativeOutcome;
    use crate::gadgets::ErasedSearch;

    /// A gadget whose `enable()` fails with `enable_error` when set,
    /// as a native gadget does, or, with `own_message`, as the WASM
    /// bridge reports a guest's `Err`. With a gate, `enable()` first
    /// announces that it started and then waits until the test
    /// releases it.
    struct TestGadget {
        enable_error: Mutex<Option<String>>,
        own_message: bool,
        gate: Option<(mpsc::Sender<()>, Mutex<mpsc::Receiver<()>>)>,
        enables: AtomicUsize,
        disables: AtomicUsize,
    }

    impl TestGadget {
        fn new() -> Self {
            Self {
                enable_error: Mutex::new(None),
                own_message: false,
                gate: None,
                enables: AtomicUsize::new(0),
                disables: AtomicUsize::new(0),
            }
        }

        fn failing(reason: &str) -> Self {
            let gadget = Self::new();
            gadget.fail_with(Some(reason));
            gadget
        }

        fn failing_in_its_own_words(reason: &str) -> Self {
            let mut gadget = Self::failing(reason);
            gadget.own_message = true;
            gadget
        }

        fn fail_with(&self, reason: Option<&str>) {
            *self.enable_error.lock().expect("not poisoned") = reason.map(str::to_string);
        }

        /// Returns the receiver that reports "enable started" and the
        /// sender that lets `enable()` finish.
        fn gated(mut self) -> (Self, mpsc::Receiver<()>, mpsc::Sender<()>) {
            let (started_tx, started_rx) = mpsc::channel();
            let (release_tx, release_rx) = mpsc::channel();
            self.gate = Some((started_tx, Mutex::new(release_rx)));
            (self, started_rx, release_tx)
        }
    }

    impl ErasedSearch for TestGadget {
        fn execute(&self, _command: &str) -> anyhow::Result<NativeOutcome> {
            Ok(NativeOutcome::none())
        }
    }

    impl Gadget for TestGadget {
        fn id(&self) -> &str {
            "broken"
        }

        fn enable(&self) -> anyhow::Result<()> {
            self.enables.fetch_add(1, Ordering::SeqCst);
            if let Some((started, release)) = &self.gate {
                started.send(()).expect("test waits for the start");
                release
                    .lock()
                    .expect("not poisoned")
                    .recv_timeout(GATE_TIMEOUT)
                    .expect("the test did not release the gated enable within 10 s");
            }
            match self.enable_error.lock().expect("not poisoned").clone() {
                Some(reason) if self.own_message => Err(anyhow::Error::new(GadgetMessage(reason))
                    .context("gadget enable() returned error")),
                Some(reason) => Err(anyhow::anyhow!(reason).context("start the gadget")),
                None => Ok(()),
            }
        }

        fn disable(&self) {
            self.disables.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn failure_of(failures: &EnableFailures) -> Option<String> {
        failures.snapshot().get("broken").cloned()
    }

    // -----------------------------------------------------
    // enable_gadget
    // -----------------------------------------------------

    #[test]
    fn the_gadgets_own_message_is_recorded_without_the_bridge_prefix() {
        let gadget = TestGadget::failing_in_its_own_words("Amphetamine is not installed");
        let active = AtomicBool::new(true);
        let failures = EnableFailures::default();

        enable_gadget(&gadget, &active, &failures);

        assert_eq!(
            failure_of(&failures).as_deref(),
            Some("Amphetamine is not installed")
        );
    }

    #[test]
    fn a_failed_enable_deactivates_the_gadget_and_records_the_reason() {
        let gadget = TestGadget::failing("no clipboard");
        let active = AtomicBool::new(true);
        let failures = EnableFailures::default();

        let failed = enable_gadget(&gadget, &active, &failures);

        assert!(failed);
        assert!(!active.load(Ordering::SeqCst));
        assert_eq!(
            failures.snapshot(),
            BTreeMap::from([(
                "broken".to_string(),
                "start the gadget: no clipboard".to_string()
            )])
        );
    }

    #[test]
    fn a_successful_enable_clears_an_earlier_failure() {
        let gadget = TestGadget::new();
        let active = AtomicBool::new(true);
        let failures = EnableFailures::default();
        failures.record("broken", "earlier".into());

        let failed = enable_gadget(&gadget, &active, &failures);

        assert!(!failed);
        assert!(active.load(Ordering::SeqCst));
        assert_eq!(failure_of(&failures), None);
    }

    #[test]
    fn a_retry_clears_the_failure_while_enable_runs() {
        let (gadget, started, release) = TestGadget::failing("no clipboard").gated();
        let gadget = Arc::new(gadget);
        let active = Arc::new(AtomicBool::new(true));
        let failures = Arc::new(EnableFailures::default());
        failures.record("broken", "earlier".into());

        let worker = {
            let (gadget, active, failures) = (
                Arc::clone(&gadget),
                Arc::clone(&active),
                Arc::clone(&failures),
            );
            std::thread::spawn(move || enable_gadget(&*gadget, &active, &failures))
        };
        started
            .recv_timeout(GATE_TIMEOUT)
            .expect("the gated enable did not start within 10 s");
        let while_running = failure_of(&failures);
        release.send(()).expect("enable waits");
        worker.join().expect("enable finishes");

        assert_eq!(while_running, None);
        assert_eq!(
            failure_of(&failures).as_deref(),
            Some("start the gadget: no clipboard")
        );
    }

    #[test]
    fn turning_a_gadget_off_while_its_enable_fails_records_nothing() {
        let (gadget, started, release) = TestGadget::failing("no clipboard").gated();
        let gadget = Arc::new(gadget);
        let active = Arc::new(AtomicBool::new(true));
        let failures = Arc::new(EnableFailures::default());

        let worker = {
            let (gadget, active, failures) = (
                Arc::clone(&gadget),
                Arc::clone(&active),
                Arc::clone(&failures),
            );
            std::thread::spawn(move || enable_gadget(&*gadget, &active, &failures))
        };
        started
            .recv_timeout(GATE_TIMEOUT)
            .expect("the gated enable did not start within 10 s");
        apply_enabled_setting(
            &*gadget,
            &active,
            &AtomicBool::new(false),
            &failures,
            &CrashNotes::default(),
            &ProblemNotes::default(),
            false,
        );
        release.send(()).expect("enable waits");
        let failed = worker.join().expect("enable finishes");

        assert!(failed);
        assert!(!active.load(Ordering::SeqCst));
        assert_eq!(failure_of(&failures), None);
    }

    // -----------------------------------------------------
    // apply_enabled_setting
    // -----------------------------------------------------

    #[test]
    fn turning_a_failed_gadget_off_clears_the_failure_without_disable() {
        let gadget = TestGadget::failing("no clipboard");
        let active = AtomicBool::new(true);
        let failures = EnableFailures::default();
        let running = AtomicBool::new(false);
        enable_gadget(&gadget, &active, &failures);

        apply_enabled_setting(
            &gadget,
            &active,
            &running,
            &failures,
            &CrashNotes::default(),
            &ProblemNotes::default(),
            false,
        );

        assert_eq!(failure_of(&failures), None);
        assert_eq!(gadget.disables.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn turning_a_gadget_on_gives_it_the_picture_places_its_hung_decodes_held() {
        use crate::runtime::{DecodeSource, ImagePool, PoolRefused};
        let gadget = TestGadget::new();
        let pool = ImagePool::shared();
        let source = DecodeSource::Gadget(gadget.id().to_owned());
        let (entered, entered_at) = mpsc::channel();
        let (gate, at) = mpsc::channel::<()>();
        let at = Arc::new(Mutex::new(at));
        let jobs: Vec<_> = (0..2)
            .map(|_| {
                let (entered, at) = (entered.clone(), Arc::clone(&at));
                pool.spawn_for(source.clone(), move || {
                    crate::best_effort::discard(entered.send(()), "the test may be over");
                    let at = at.lock().expect("not poisoned");
                    crate::best_effort::discard(at.recv_timeout(GATE_TIMEOUT), "an opened gate");
                })
                .expect("room")
            })
            .collect();
        for _ in 0..2 {
            entered_at
                .recv_timeout(GATE_TIMEOUT)
                .expect("the job starts");
        }
        for id in pool.running_ids(&source) {
            pool.mark_job(&source, id);
        }
        assert!(matches!(
            pool.spawn_for(source.clone(), || ()),
            Err(PoolRefused)
        ));

        apply_enabled_setting(
            &gadget,
            &AtomicBool::new(false),
            &AtomicBool::new(false),
            &EnableFailures::default(),
            &CrashNotes::default(),
            &ProblemNotes::default(),
            true,
        );

        assert!(
            pool.spawn_for(source, || ()).is_ok(),
            "the start freed no place"
        );
        drop(gate);
        for job in jobs {
            crate::runtime::block_on(job).expect("the job ends");
        }
    }

    #[test]
    fn turning_a_failed_gadget_on_again_retries_enable() {
        let gadget = TestGadget::failing("no clipboard");
        let active = AtomicBool::new(true);
        let failures = EnableFailures::default();
        let running = AtomicBool::new(false);
        enable_gadget(&gadget, &active, &failures);
        gadget.fail_with(None);

        apply_enabled_setting(
            &gadget,
            &active,
            &running,
            &failures,
            &CrashNotes::default(),
            &ProblemNotes::default(),
            false,
        );
        apply_enabled_setting(
            &gadget,
            &active,
            &running,
            &failures,
            &CrashNotes::default(),
            &ProblemNotes::default(),
            true,
        );

        assert_eq!(gadget.enables.load(Ordering::SeqCst), 2);
        assert!(active.load(Ordering::SeqCst));
        assert_eq!(failure_of(&failures), None);
    }

    #[test]
    fn turning_a_failed_gadget_on_again_records_a_new_failure() {
        let gadget = TestGadget::failing("no clipboard");
        let active = AtomicBool::new(false);
        let failures = EnableFailures::default();
        let running = AtomicBool::new(false);

        apply_enabled_setting(
            &gadget,
            &active,
            &running,
            &failures,
            &CrashNotes::default(),
            &ProblemNotes::default(),
            true,
        );

        assert!(!active.load(Ordering::SeqCst));
        assert_eq!(
            failure_of(&failures).as_deref(),
            Some("start the gadget: no clipboard")
        );
    }

    #[test]
    fn turning_a_running_gadget_off_calls_disable() {
        let gadget = TestGadget::new();
        let active = AtomicBool::new(true);
        let failures = EnableFailures::default();
        let running = AtomicBool::new(true);

        apply_enabled_setting(
            &gadget,
            &active,
            &running,
            &failures,
            &CrashNotes::default(),
            &ProblemNotes::default(),
            false,
        );

        assert_eq!(gadget.disables.load(Ordering::SeqCst), 1);
        assert!(!active.load(Ordering::SeqCst));
    }

    #[test]
    fn turning_on_an_already_active_gadget_does_nothing() {
        let gadget = TestGadget::new();
        let active = AtomicBool::new(true);
        let failures = EnableFailures::default();
        let running = AtomicBool::new(true);

        apply_enabled_setting(
            &gadget,
            &active,
            &running,
            &failures,
            &CrashNotes::default(),
            &ProblemNotes::default(),
            true,
        );

        assert_eq!(gadget.enables.load(Ordering::SeqCst), 0);
        assert_eq!(gadget.disables.load(Ordering::SeqCst), 0);
    }

    // -----------------------------------------------------
    // retry_allowed
    // -----------------------------------------------------

    #[test]
    fn a_gadget_that_is_turned_on_may_be_retried() {
        assert!(retry_allowed(Some(&serde_json::json!(true))).is_ok());
    }

    #[test]
    fn a_gadget_that_is_turned_off_is_not_retried() {
        let error = retry_allowed(Some(&serde_json::json!(false))).expect_err("turned off");

        assert!(error.to_string().contains("turned off"), "{error}");
    }

    #[test]
    fn a_gadget_without_a_stored_setting_is_not_retried() {
        assert!(retry_allowed(None).is_err());
    }

    #[test]
    fn a_stored_setting_that_is_not_a_bool_is_not_retried() {
        assert!(retry_allowed(Some(&serde_json::json!("true"))).is_err());
    }

    // -----------------------------------------------------
    // retry_with
    // -----------------------------------------------------

    /// Runs `retry_with` against stored values read in turn, and
    /// returns its result with the switch values it dispatched.
    fn retry_reading(stored: &[Option<serde_json::Value>]) -> (anyhow::Result<()>, Vec<bool>) {
        let reads = Mutex::new(stored.iter().cloned());
        let dispatched = Mutex::new(Vec::new());
        let result = retry_with(
            || {
                reads
                    .lock()
                    .expect("not poisoned")
                    .next()
                    .expect("the test supplies every read")
            },
            |on| dispatched.lock().expect("not poisoned").push(on),
        );
        (result, dispatched.into_inner().expect("not poisoned"))
    }

    #[test]
    fn a_retry_of_a_gadget_that_stays_on_dispatches_only_the_start() {
        let on = Some(serde_json::json!(true));

        let (result, dispatched) = retry_reading(&[on.clone(), on]);

        assert!(result.is_ok());
        assert_eq!(dispatched, [true]);
    }

    #[test]
    fn a_retry_of_a_gadget_that_is_off_dispatches_nothing() {
        let (result, dispatched) = retry_reading(&[Some(serde_json::json!(false))]);

        assert!(result.is_err());
        assert!(dispatched.is_empty());
    }

    #[test]
    fn a_retry_of_a_gadget_without_a_stored_setting_dispatches_nothing() {
        let (result, dispatched) = retry_reading(&[None]);

        assert!(result.is_err());
        assert!(dispatched.is_empty());
    }

    #[test]
    fn a_retry_turns_the_gadget_off_again_when_it_was_switched_off_meanwhile() {
        let (result, dispatched) = retry_reading(&[
            Some(serde_json::json!(true)),
            Some(serde_json::json!(false)),
        ]);

        assert!(result.is_ok());
        assert_eq!(dispatched, [true, false]);
    }

    // -----------------------------------------------------
    // EnableFailures
    // -----------------------------------------------------

    #[test]
    fn on_change_runs_only_when_the_failures_change() {
        let failures = EnableFailures::default();
        let changes = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&changes);
        failures.set_on_change(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });

        failures.clear("broken");
        failures.record("broken", "no clipboard".into());
        failures.record("broken", "no clipboard".into());
        failures.record("broken", "no display".into());
        failures.clear("broken");
        failures.clear("broken");

        assert_eq!(changes.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn on_change_may_read_the_failures() {
        let failures = Arc::new(EnableFailures::default());
        let seen = Arc::new(Mutex::new(Vec::new()));
        {
            let reader = Arc::downgrade(&failures);
            let seen = Arc::clone(&seen);
            failures.set_on_change(move || {
                let failures = reader.upgrade().expect("failures outlive the callback");
                seen.lock().expect("not poisoned").push(failures.snapshot());
            });
        }

        failures.record("broken", "no clipboard".into());

        assert_eq!(
            *seen.lock().expect("not poisoned"),
            [BTreeMap::from([(
                "broken".to_string(),
                "no clipboard".to_string()
            )])]
        );
    }

    // -----------------------------------------------------
    // CrashNotes
    // -----------------------------------------------------

    #[test]
    fn a_crash_note_is_announced_once_per_change() {
        let notes = CrashNotes::default();
        let changes = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&changes);
        notes.set_on_change(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });

        notes.record("broken", "unreachable".into());
        notes.record("broken", "unreachable".into());
        notes.clear("broken");
        notes.clear("broken");

        assert_eq!(changes.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn turning_a_crashed_gadget_on_drops_the_note_of_its_crash() {
        let gadget = TestGadget::new();
        let active = AtomicBool::new(false);
        let failures = EnableFailures::default();
        let running = AtomicBool::new(false);
        let crashes = CrashNotes::default();
        crashes.record("broken", "unreachable".into());

        apply_enabled_setting(
            &gadget,
            &active,
            &running,
            &failures,
            &crashes,
            &ProblemNotes::default(),
            true,
        );

        assert!(crashes.snapshot().is_empty());
        assert_eq!(gadget.enables.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn turning_a_crashed_gadget_off_keeps_the_note_of_its_crash() {
        let gadget = TestGadget::new();
        let active = AtomicBool::new(false);
        let failures = EnableFailures::default();
        let running = AtomicBool::new(false);
        let crashes = CrashNotes::default();
        crashes.record("broken", "unreachable".into());

        apply_enabled_setting(
            &gadget,
            &active,
            &running,
            &failures,
            &crashes,
            &ProblemNotes::default(),
            false,
        );

        assert_eq!(crashes.snapshot().len(), 1);
        assert_eq!(gadget.disables.load(Ordering::SeqCst), 0);
    }

    // -----------------------------------------------------
    // ProblemNotes
    // -----------------------------------------------------

    #[test]
    fn a_problem_note_is_announced_once_per_change() {
        let notes = ProblemNotes::default();
        let changes = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&changes);
        notes.set_on_change(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });

        notes.record("flaky", "token expired".into());
        notes.record("flaky", "token expired".into());
        notes.clear("flaky");
        notes.clear("flaky");

        assert_eq!(changes.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_problem_note_keeps_the_latest_text_per_gadget() {
        let notes = ProblemNotes::default();

        notes.record("flaky", "token expired".into());
        notes.record("flaky", "service down".into());
        notes.record("other", "no network".into());

        assert_eq!(
            notes.snapshot(),
            BTreeMap::from([
                ("flaky".to_string(), "service down".to_string()),
                ("other".to_string(), "no network".to_string()),
            ])
        );
    }

    #[test]
    fn turning_a_gadget_on_or_off_drops_its_problem_note() {
        for new_enabled in [true, false] {
            let gadget = TestGadget::new();
            let active = AtomicBool::new(!new_enabled);
            let failures = EnableFailures::default();
            let running = AtomicBool::new(!new_enabled);
            let problems = ProblemNotes::default();
            problems.record("broken", "token expired".into());

            apply_enabled_setting(
                &gadget,
                &active,
                &running,
                &failures,
                &CrashNotes::default(),
                &problems,
                new_enabled,
            );

            assert!(problems.snapshot().is_empty(), "switch to {new_enabled}");
        }
    }

    #[test]
    fn a_gadget_that_keeps_running_keeps_its_problem_note() {
        let gadget = TestGadget::new();
        let active = AtomicBool::new(true);
        let failures = EnableFailures::default();
        let running = AtomicBool::new(true);
        let problems = ProblemNotes::default();
        problems.record("broken", "token expired".into());

        apply_enabled_setting(
            &gadget,
            &active,
            &running,
            &failures,
            &CrashNotes::default(),
            &problems,
            true,
        );

        assert_eq!(problems.snapshot().len(), 1);
    }

    // -----------------------------------------------------
    // start_gadget
    // -----------------------------------------------------

    #[test]
    fn a_started_gadget_runs() {
        let gadget = TestGadget::new();
        let active = AtomicBool::new(true);
        let running = AtomicBool::new(false);

        let failed = start_gadget(&gadget, &active, &running, &EnableFailures::default());

        assert!(!failed);
        assert!(running.load(Ordering::SeqCst));
    }

    #[test]
    fn a_gadget_whose_enable_failed_does_not_run() {
        let gadget = TestGadget::failing("no clipboard");
        let active = AtomicBool::new(true);
        let running = AtomicBool::new(false);

        let failed = start_gadget(&gadget, &active, &running, &EnableFailures::default());

        assert!(failed);
        assert!(!running.load(Ordering::SeqCst));
    }

    #[test]
    fn a_crash_right_after_enable_returned_leaves_the_gadget_not_running() {
        let gadget = TestGadget::new();
        let active = AtomicBool::new(true);
        let running = AtomicBool::new(false);

        // What the crash hook does: switch off and clear `running`.
        start_with(
            &gadget,
            &active,
            &running,
            &EnableFailures::default(),
            || {
                active.store(false, Ordering::SeqCst);
                running.store(false, Ordering::SeqCst);
            },
        );

        assert!(!running.load(Ordering::SeqCst));
    }

    #[test]
    fn a_gadget_switched_off_while_it_started_does_not_run() {
        let (gadget, started, release) = TestGadget::new().gated();
        let gadget = Arc::new(gadget);
        let active = Arc::new(AtomicBool::new(true));
        let running = Arc::new(AtomicBool::new(false));

        let worker = {
            let (gadget, active, running) = (
                Arc::clone(&gadget),
                Arc::clone(&active),
                Arc::clone(&running),
            );
            std::thread::spawn(move || {
                start_gadget(&*gadget, &active, &running, &EnableFailures::default())
            })
        };
        started
            .recv_timeout(GATE_TIMEOUT)
            .expect("the gated enable did not start within 10 s");
        active.store(false, Ordering::SeqCst);
        release.send(()).expect("enable waits");
        worker.join().expect("enable finishes");

        assert!(!running.load(Ordering::SeqCst));
    }

    // -----------------------------------------------------
    // host notes
    // -----------------------------------------------------

    use crate::console::{Collector, Level};

    /// The messages and levels of the records `collector` holds.
    fn records(collector: &Collector) -> Vec<(Level, String)> {
        collector
            .records()
            .iter()
            .filter(|record| record.target == "gadget.host")
            .map(|record| (record.level, record.message.clone()))
            .collect()
    }

    fn notes_of(notes: &ProblemNotes, gadget: &str) -> Vec<(HostNoteKind, String)> {
        notes
            .host_notes()
            .remove(gadget)
            .unwrap_or_default()
            .into_iter()
            .map(|note| (note.kind, note.text))
            .collect()
    }

    #[test]
    fn a_host_note_is_kept_by_its_kind_and_written_once_per_text() {
        let collector = Collector::new(true);
        let console = collector.log().for_gadget("things");
        let notes = ProblemNotes::default();

        notes.set_host_note(
            "things",
            HostNoteKind::SlowCall,
            "Its calls are slow".into(),
            &console,
        );
        notes.set_host_note(
            "things",
            HostNoteKind::SlowCall,
            "Its calls are slow".into(),
            &console,
        );
        notes.set_host_note(
            "things",
            HostNoteKind::Pictures,
            "Its pictures are paused".into(),
            &console,
        );
        assert_eq!(
            notes_of(&notes, "things"),
            [
                (HostNoteKind::Pictures, "Its pictures are paused".to_owned()),
                (HostNoteKind::SlowCall, "Its calls are slow".to_owned()),
            ],
            "in the order of their kind"
        );
        notes.set_host_note(
            "things",
            HostNoteKind::SlowCall,
            "Its calls are slower".into(),
            &console,
        );
        assert_eq!(
            records(&collector),
            [
                (Level::Warn, "Its calls are slow".to_owned()),
                (Level::Warn, "Its pictures are paused".to_owned()),
                (Level::Warn, "Its calls are slower".to_owned()),
            ],
            "an unchanged text writes no second record"
        );
    }

    #[test]
    fn clearing_a_host_note_writes_its_resolution_only_when_one_was_there() {
        let collector = Collector::new(true);
        let console = collector.log().for_gadget("things");
        let notes = ProblemNotes::default();
        notes.clear_host_note(
            "things",
            HostNoteKind::SlowCall,
            "Its calls are fast again",
            &console,
        );
        assert!(records(&collector).is_empty());

        notes.set_host_note(
            "things",
            HostNoteKind::SlowCall,
            "Its calls are slow".into(),
            &console,
        );
        notes.clear_host_note(
            "things",
            HostNoteKind::SlowCall,
            "Its calls are fast again",
            &console,
        );
        assert!(notes.host_notes().is_empty());
        assert_eq!(
            records(&collector).last(),
            Some(&(Level::Info, "Its calls are fast again".to_owned()))
        );
    }

    #[test]
    fn host_notes_and_the_gadgets_own_problem_never_clear_each_other() {
        let console = Collector::new(true).log().for_gadget("things");
        let notes = ProblemNotes::default();
        notes.record("things", "token expired".into());
        notes.set_host_note(
            "things",
            HostNoteKind::SlowCall,
            "Its calls are slow".into(),
            &console,
        );

        notes.clear("things");
        assert_eq!(
            notes_of(&notes, "things").len(),
            1,
            "clear-problem keeps it"
        );

        notes.record("things", "token expired".into());
        notes.clear_host_note("things", HostNoteKind::SlowCall, "fast", &console);
        assert_eq!(
            notes.snapshot().get("things").map(String::as_str),
            Some("token expired")
        );
    }

    #[test]
    fn a_host_note_is_cleaned_and_cut_like_a_problem() {
        let console = Collector::new(true).log().for_gadget("things");
        let notes = ProblemNotes::default();
        notes.set_host_note(
            "things",
            HostNoteKind::SlowCall,
            format!("a\u{202e}b{}", "x".repeat(600)),
            &console,
        );
        let [(_, text)] = &notes_of(&notes, "things")[..] else {
            panic!("one note");
        };
        assert!(text.starts_with("ab"));
        assert_eq!(text.chars().count(), 500);
    }

    #[test]
    fn a_change_of_a_host_note_is_announced() {
        let console = Collector::new(true).log().for_gadget("things");
        let notes = ProblemNotes::default();
        let changes = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&changes);
        notes.set_on_change(move || {
            counted.fetch_add(1, Ordering::SeqCst);
        });
        notes.set_host_note("things", HostNoteKind::SlowCall, "slow".into(), &console);
        notes.set_host_note("things", HostNoteKind::SlowCall, "slow".into(), &console);
        notes.clear_host_note("things", HostNoteKind::SlowCall, "fast", &console);
        assert_eq!(changes.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_start_clears_the_host_notes_a_restart_ends_and_turning_off_keeps_them() {
        let console = Collector::new(true).log().for_gadget("broken");
        let notes = ProblemNotes::default();
        for kind in [
            HostNoteKind::Pictures,
            HostNoteKind::SqlWorker,
            HostNoteKind::SlowCall,
        ] {
            notes.set_host_note("broken", kind, format!("{kind:?}"), &console);
        }
        let gadget = TestGadget::new();
        let active = AtomicBool::new(true);
        let running = AtomicBool::new(true);
        let failures = EnableFailures::default();
        let crashes = CrashNotes::default();

        apply_enabled_setting(
            &gadget, &active, &running, &failures, &crashes, &notes, false,
        );
        assert_eq!(
            notes_of(&notes, "broken").len(),
            3,
            "turning off keeps every note"
        );

        apply_enabled_setting(
            &gadget, &active, &running, &failures, &crashes, &notes, true,
        );
        assert_eq!(
            notes_of(&notes, "broken"),
            [(HostNoteKind::SqlWorker, "SqlWorker".to_owned())],
            "a worker that outlived the gadget runs on"
        );
        assert!(HostNoteKind::Pictures.clears_on_start());
        assert!(HostNoteKind::SlowCall.clears_on_start());
        assert!(!HostNoteKind::SqlWorker.clears_on_start());
    }

    #[test]
    fn a_gadgets_host_notes_handle_sets_and_clears_the_notes_of_its_gadget() {
        let collector = Collector::new(true);
        let notes = Arc::new(ProblemNotes::default());
        let handle = HostNotes::new(
            "things",
            Arc::clone(&notes),
            collector.log().for_gadget("things"),
        );
        let copy = handle.clone();

        copy.set(HostNoteKind::SlowCall, "Its calls are slow");
        assert_eq!(
            notes_of(&notes, "things"),
            [(HostNoteKind::SlowCall, "Its calls are slow".to_owned())]
        );
        handle.clear(HostNoteKind::SlowCall, "Its calls are fast again");
        assert!(notes.host_notes().is_empty());
        let gadgets: Vec<_> = collector
            .records()
            .iter()
            .filter(|record| record.target == "gadget.host")
            .map(|record| record.gadget.clone())
            .collect();
        assert_eq!(
            gadgets,
            [Some("things".to_owned()), Some("things".to_owned())]
        );
    }

    #[test]
    fn the_debug_form_of_a_host_notes_handle_names_the_gadget_and_nothing_else() {
        let handle = HostNotes::new(
            "things",
            Arc::new(ProblemNotes::default()),
            Collector::new(true).log().for_gadget("things"),
        );
        assert_eq!(
            format!("{handle:?}"),
            "HostNotes { gadget_id: \"things\", .. }"
        );
    }

    #[test]
    fn a_start_that_clears_the_last_note_of_a_gadget_drops_the_gadget_from_the_list() {
        let console = Collector::new(true).log().for_gadget("things");
        let notes = ProblemNotes::default();
        notes.set_host_note("things", HostNoteKind::Pictures, "held".into(), &console);
        notes.set_host_note("others", HostNoteKind::SlowCall, "slow".into(), &console);

        notes.clear_host_notes_on_start("things");

        let listed: Vec<String> = notes.host_notes().into_keys().collect();
        assert_eq!(listed, ["others"], "no empty entry stays behind");
    }
}
