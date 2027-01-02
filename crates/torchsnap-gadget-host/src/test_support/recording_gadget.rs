// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::lifecycle::{GadgetSlot, SlotChange, SlotLinks, build_slot};
use crate::test_support::mock_gadget::lone_slot_links;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc as std_mpsc;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use torchsnap_base::console::{Collector, Log};
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_runtime::runtime::clock::{Clock, FakeClock};
use torchsnap_gadget_services::gadget_source::source::GadgetSourceKind;
use torchsnap_gadget_services::host_api::commands::types::ActionOutcome;
use torchsnap_gadget_services::host_api::gadget_contract::{CrashHook, Gadget};
use torchsnap_gadget_services::host_api::gadget_status::GadgetStatusStore;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;

// Recording gadget with one-shot gates
// ---------------------------------------------------

/// How long a test waits at a gate before it fails instead of
/// hanging the whole test binary.
pub(crate) const GATE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Held by the gadget: the first call through it reports that
/// it started and waits until the test releases it. Later calls
/// pass straight through, so a test never waits on a call it
/// did not expect.
pub(crate) struct Gate {
    started: std_mpsc::Sender<()>,
    release: std_mpsc::Receiver<()>,
}

/// Held by the test.
pub(crate) struct GateControl {
    started: std_mpsc::Receiver<()>,
    release: std_mpsc::Sender<()>,
}

impl GateControl {
    pub(crate) fn wait_until_started(&self) {
        self.started
            .recv_timeout(GATE_TIMEOUT)
            .expect("the gated call did not start within 10 s");
    }

    pub(crate) fn release(&self) {
        self.release.send(()).expect("the gated call waits");
    }
}

fn gate() -> (Mutex<Option<Gate>>, GateControl) {
    let (started_tx, started_rx) = std_mpsc::channel();
    let (release_tx, release_rx) = std_mpsc::channel();
    (
        Mutex::new(Some(Gate {
            started: started_tx,
            release: release_rx,
        })),
        GateControl {
            started: started_rx,
            release: release_tx,
        },
    )
}

/// Spins until `condition` holds, failing after [`GATE_TIMEOUT`]
/// instead of hanging the test binary.
pub(crate) fn wait_until(what: &str, condition: impl Fn() -> bool) {
    let deadline = std::time::Instant::now() + GATE_TIMEOUT;
    while !condition() {
        assert!(
            std::time::Instant::now() < deadline,
            "{what} did not happen within 10 s"
        );
        std::thread::yield_now();
    }
}

fn pass(gate: &Mutex<Option<Gate>>) {
    let gate = gate.lock().expect("not poisoned").take();
    if let Some(gate) = gate {
        gate.started.send(()).expect("the test waits for the start");
        gate.release
            .recv_timeout(GATE_TIMEOUT)
            .expect("the test did not release the gate within 10 s");
    }
}

pub(crate) struct RecordingGadget {
    pub(crate) id: GadgetId,
    pub(crate) fail_enable: bool,
    pub(crate) enables: AtomicUsize,
    pub(crate) disables: AtomicUsize,
    pub(crate) setting_changes: Mutex<Vec<(String, serde_json::Value)>>,
    /// `enable()` panics after its gate.
    pub(crate) panic_on_enable: bool,
    /// A `setting_changed` for this key panics after recording it.
    pub(crate) panic_on_setting: Option<&'static str>,
    /// `disable()` panics after recording the call.
    pub(crate) panic_on_disable: bool,
    /// `begin_shutdown()` panics after recording the call.
    pub(crate) panic_on_begin_shutdown: bool,
    /// Whether each `setting_changed` ran inside a recovery scope.
    pub(crate) in_scope: Mutex<Vec<bool>>,
    pub(crate) enable_gate: Mutex<Option<Gate>>,
    pub(crate) setting_gate: Mutex<Option<Gate>>,
    /// The hook the host installed, to call as a crashing gadget would.
    pub(crate) crash_hook: Mutex<Option<CrashHook>>,
    /// `enable()` and `disable()` start and end, in order.
    pub(crate) events: Mutex<Vec<&'static str>>,
    /// How many of `enable()` and `disable()` run at this moment.
    pub(crate) in_flight: AtomicUsize,
    /// The most `enable()` and `disable()` calls that ran at once.
    pub(crate) max_in_flight: AtomicUsize,
    /// What `begin_shutdown` and `disable_by` saw, in
    /// order, each with its place in the order of all such calls.
    pub(crate) teardown: Mutex<Vec<(&'static str, usize)>>,
    /// The deadline `disable_by` got.
    pub(crate) deadline: Mutex<Option<std::time::Instant>>,
    /// A `disable_by` of a gadget that is stuck in host code waits
    /// for `abort_calls` and notes whether the cut came.
    pub(crate) stuck: bool,
    pub(crate) cut: (Mutex<bool>, std::sync::Condvar),
    /// When each `abort_calls` came.
    pub(crate) cut_at: Mutex<Vec<std::time::Instant>>,
    /// Whether the cut was there when the stuck `disable_by` ended.
    pub(crate) ended_cut: AtomicBool,
    /// How long `disable_by` works before it records its `disable()`,
    /// as a gadget does that saves its state.
    pub(crate) disable_takes: std::time::Duration,
}

impl Default for RecordingGadget {
    fn default() -> Self {
        Self {
            id: gid("recorder"),
            fail_enable: false,
            panic_on_enable: false,
            enables: AtomicUsize::new(0),
            disables: AtomicUsize::new(0),
            setting_changes: Mutex::new(Vec::new()),
            panic_on_setting: None,
            panic_on_disable: false,
            panic_on_begin_shutdown: false,
            in_scope: Mutex::new(Vec::new()),
            enable_gate: Mutex::new(None),
            setting_gate: Mutex::new(None),
            crash_hook: Mutex::new(None),
            events: Mutex::new(Vec::new()),
            in_flight: AtomicUsize::new(0),
            max_in_flight: AtomicUsize::new(0),
            teardown: Mutex::new(Vec::new()),
            deadline: Mutex::new(None),
            stuck: false,
            cut: (Mutex::new(false), std::sync::Condvar::new()),
            cut_at: Mutex::new(Vec::new()),
            ended_cut: AtomicBool::new(false),
            disable_takes: std::time::Duration::ZERO,
        }
    }
}

/// Numbers the teardown calls of all recorders, so a test can tell
/// which gadget's call came first.
static TEARDOWN_ORDER: AtomicUsize = AtomicUsize::new(0);

impl RecordingGadget {
    fn note_teardown(&self, call: &'static str) {
        let place = TEARDOWN_ORDER.fetch_add(1, Ordering::SeqCst);
        self.teardown
            .lock()
            .expect("not poisoned")
            .push((call, place));
    }

    pub(crate) fn teardown_calls(&self) -> Vec<(&'static str, usize)> {
        self.teardown.lock().expect("not poisoned").clone()
    }

    fn begin(&self, event: &'static str) {
        let running = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_in_flight.fetch_max(running, Ordering::SeqCst);
        self.events.lock().expect("not poisoned").push(event);
    }

    fn end(&self, event: &'static str) {
        self.events.lock().expect("not poisoned").push(event);
        self.in_flight.fetch_sub(1, Ordering::SeqCst);
    }

    /// A gadget whose `disable_by` returns only once `abort_calls`
    /// came, or after two seconds, so a missing cut fails a test
    /// instead of hanging it.
    pub(crate) fn stuck_until_cut(mut self) -> Self {
        self.stuck = true;
        self
    }

    pub(crate) fn cut_times(&self) -> Vec<std::time::Instant> {
        self.cut_at.lock().expect("not poisoned").clone()
    }

    /// A gadget whose `disable_by` takes `time` to finish.
    pub(crate) fn disabling_for(mut self, time: std::time::Duration) -> Self {
        self.disable_takes = time;
        self
    }

    pub(crate) fn with_enable_gate(mut self) -> (Self, GateControl) {
        let (gate, control) = gate();
        self.enable_gate = gate;
        (self, control)
    }

    pub(crate) fn with_setting_gate(mut self) -> (Self, GateControl) {
        let (gate, control) = gate();
        self.setting_gate = gate;
        (self, control)
    }
}

impl Gadget for RecordingGadget {
    fn id(&self) -> &GadgetId {
        &self.id
    }

    fn enable(&self) -> anyhow::Result<()> {
        self.enables.fetch_add(1, Ordering::SeqCst);
        self.begin("enable-start");
        pass(&self.enable_gate);
        self.end("enable-end");
        if self.panic_on_enable {
            panic!("gadget bug in enable");
        }
        if self.fail_enable {
            anyhow::bail!("no display");
        }
        Ok(())
    }

    fn disable(&self) {
        self.disables.fetch_add(1, Ordering::SeqCst);
        self.begin("disable-start");
        self.end("disable-end");
        if self.panic_on_disable {
            panic!("gadget bug in disable");
        }
    }

    fn begin_shutdown(&self) {
        self.note_teardown("begin_shutdown");
        if self.panic_on_begin_shutdown {
            panic!("gadget bug in begin_shutdown");
        }
    }

    fn disable_by(&self, deadline: std::time::Instant) {
        self.note_teardown("disable_by");
        *self.deadline.lock().expect("not poisoned") = Some(deadline);
        if self.stuck {
            let (flag, cut) = &self.cut;
            let (flag, _) = cut
                .wait_timeout_while(
                    flag.lock().expect("not poisoned"),
                    std::time::Duration::from_secs(2),
                    |cut| !*cut,
                )
                .expect("not poisoned");
            self.ended_cut.store(*flag, Ordering::SeqCst);
        }
        // A wait on a channel that nothing sends to, which ends by its
        // timeout.
        let (_never, nothing) = std_mpsc::channel::<()>();
        torchsnap_base::best_effort::discard(
            nothing.recv_timeout(self.disable_takes),
            "nothing is ever sent, so the wait ends by its timeout",
        );
        self.disable();
    }

    fn abort_calls(&self) {
        self.cut_at
            .lock()
            .expect("not poisoned")
            .push(std::time::Instant::now());
        let (flag, cut) = &self.cut;
        *flag.lock().expect("not poisoned") = true;
        cut.notify_all();
    }

    fn setting_changed(&self, key: &str, value: serde_json::Value) {
        self.setting_changes
            .lock()
            .expect("not poisoned")
            .push((key.to_string(), value));
        self.in_scope
            .lock()
            .expect("not poisoned")
            .push(torchsnap_base::panics::is_recovering());
        pass(&self.setting_gate);
        if self.panic_on_setting == Some(key) {
            panic!("gadget bug in setting_changed");
        }
    }

    fn execute(&self, _command: &str, _stamp: Option<UserStamp>) -> anyhow::Result<ActionOutcome> {
        Ok(ActionOutcome::none())
    }
}

// ---------------------------------------------------
// Fixture
// ---------------------------------------------------

pub(crate) struct Fixture {
    pub(crate) slot: Arc<GadgetSlot>,
    pub(crate) gadget: Arc<RecordingGadget>,
    pub(crate) status: Arc<GadgetStatusStore>,
    shortcut_signals: mpsc::Receiver<()>,
    /// The clock the slot counts crashes by.
    pub(crate) clock: Arc<FakeClock>,
    pub(crate) restarts: mpsc::UnboundedReceiver<GadgetId>,
}

/// A slot for `gadget`, running when `active`.
pub(crate) fn fixture(gadget: RecordingGadget, active: bool) -> Fixture {
    fixture_logging_to(gadget, active, Collector::new(false).log())
}

/// Like `fixture`, with the slot's records going to `console`.
pub(crate) fn fixture_logging_to(gadget: RecordingGadget, active: bool, console: Log) -> Fixture {
    let gadget = Arc::new(gadget);
    let status = Arc::new(GadgetStatusStore::default());
    let (shortcut_signal, shortcut_signals) = mpsc::channel(16);
    let (restart_tx, restarts) = mpsc::unbounded_channel();
    let clock = FakeClock::new();
    let id = gadget.id().clone();
    let made = Arc::clone(&gadget) as Arc<dyn Gadget>;
    let slot = build_slot(
        &id,
        GadgetSourceKind::System,
        SlotLinks {
            status: Arc::clone(&status),
            shortcut_signal,
            restarts: restart_tx,
            clock: Arc::clone(&clock) as Arc<dyn Clock>,
            ..lone_slot_links()
        },
        console,
        |links| {
            *gadget.crash_hook.lock().expect("not poisoned") = Some(links.crash_hook);
            Ok(made)
        },
    )
    .expect("the gadget is there already");
    slot.enabled.store(active, Ordering::SeqCst);
    Fixture {
        slot: Arc::new(slot),
        gadget,
        status,
        shortcut_signals,
        clock,
        restarts,
    }
}

impl Fixture {
    /// The gadget started earlier: its `enable()` returned.
    pub(crate) fn already_running(self) -> Self {
        self.slot.running.store(true, Ordering::SeqCst);
        self
    }

    pub(crate) fn enables(&self) -> usize {
        self.gadget.enables.load(Ordering::SeqCst)
    }

    pub(crate) fn disables(&self) -> usize {
        self.gadget.disables.load(Ordering::SeqCst)
    }

    pub(crate) fn events(&self) -> Vec<&'static str> {
        self.gadget.events.lock().expect("not poisoned").clone()
    }

    pub(crate) fn max_in_flight(&self) -> usize {
        self.gadget.max_in_flight.load(Ordering::SeqCst)
    }

    /// Start the gadget at launch on a thread of its own, as the
    /// blocking job of `start_gadgets` does.
    pub(crate) fn start_on_thread(&self) -> std::thread::JoinHandle<()> {
        let slot = Arc::clone(&self.slot);
        std::thread::spawn(move || slot.start())
    }

    pub(crate) fn setting_changes(&self) -> Vec<(String, serde_json::Value)> {
        self.gadget
            .setting_changes
            .lock()
            .expect("not poisoned")
            .clone()
    }

    /// Call the hook the host installed, as the gadget does when it
    /// crashed.
    pub(crate) fn crash(&self, cause: &str) {
        let hook = self
            .gadget
            .crash_hook
            .lock()
            .expect("not poisoned")
            .clone()
            .expect("the host installed a crash hook");
        hook(cause.to_string());
    }

    /// Like `crash`, with the answer of the hook.
    pub(crate) fn crash_answer(&self, cause: &str) -> bool {
        let hook = self
            .gadget
            .crash_hook
            .lock()
            .expect("not poisoned")
            .clone()
            .expect("the host installed a crash hook");
        hook(cause.to_string())
    }

    /// Crash as often as a gadget may before the next crash turns it
    /// off.
    pub(crate) fn use_up_restarts(&mut self) {
        for _ in 0..3 {
            self.crash("an earlier crash");
        }
        while self.restarts.try_recv().is_ok() {}
    }

    /// Deliver the restart a crash asked for, as the host does.
    pub(crate) fn restart(&mut self) {
        let id = self.restarts.try_recv().expect("a restart was asked for");
        assert_eq!(&id, self.gadget.id());
        self.slot
            .submit(SlotChange::Restart, serde_json::Value::Null);
    }

    /// How many shortcut signals arrived since the last call.
    pub(crate) fn take_shortcut_signals(&mut self) -> usize {
        std::iter::from_fn(|| self.shortcut_signals.try_recv().ok()).count()
    }

    /// Submit `change` on a thread of its own, as the drainer
    /// that a concurrent caller finds busy.
    pub(crate) fn submit_on_thread(
        &self,
        change: SlotChange,
        value: serde_json::Value,
    ) -> std::thread::JoinHandle<()> {
        let slot = Arc::clone(&self.slot);
        std::thread::spawn(move || slot.submit(change, value))
    }
}

pub(crate) fn setting(key: &str) -> SlotChange {
    SlotChange::Setting(key.to_string())
}
