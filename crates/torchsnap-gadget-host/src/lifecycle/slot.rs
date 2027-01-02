// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One registered gadget: its state, the queue that applies one change at a
//! time, and how the host finds it.

use crate::GadgetHost;
use crate::lifecycle::crash::CrashLimit;
use crate::lifecycle::crash::{CrashHookState, crash_hook};
use crate::lifecycle::start_stop::{apply_enabled_setting, start_anew, start_gadget};
use crate::search::RefreshHub;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use tokio::sync::mpsc;
use torchsnap_base::console::Log;
use torchsnap_base::settings::coalescing_dispatcher::CoalescingDispatcher;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_runtime::runtime::clock::Clock;
use torchsnap_gadget_services::gadget_source::source::GadgetSourceKind;
use torchsnap_gadget_services::host_api::gadget_contract::{Gadget, GadgetEffectSink, HostLinks};
use torchsnap_gadget_services::host_api::gadget_status::{GadgetStatusStore, HostNotes};

/// What a slot reports to and writes through on the host that owns it.
#[derive(Clone)]
pub(crate) struct SlotLinks {
    /// What is wrong with each gadget, and the announcement that a gadget
    /// started or stopped.
    pub(crate) status: Arc<GadgetStatusStore>,
    /// Wakes the host's shortcut reactor after a switch change.
    pub(crate) shortcut_signal: mpsc::Sender<()>,
    /// Where a crash hands the gadget to the host, which queues its
    /// `SlotChange::Restart`.
    pub(crate) restarts: mpsc::UnboundedSender<GadgetId>,
    /// What the crashes of a gadget are counted by.
    pub(crate) clock: Arc<dyn Clock>,
    /// The ids of `gadgets/bundled.toml`, shared with the host.
    pub(crate) bundled_dev_ids: BundledDevIds,
    /// The search on screen, where a gadget that stops takes its inline
    /// view back.
    pub(crate) refresh: Arc<RefreshHub>,
    /// Where the effects of the gadget's background calls go.
    pub(crate) effects: Arc<dyn GadgetEffectSink>,
}

/// The ids of `gadgets/bundled.toml` a debug build reads: a development
/// gadget with one of them ships with the app. The loader writes the list
/// once it registered the slots, so the slots share it with the host.
pub(crate) type BundledDevIds = Arc<std::sync::RwLock<Vec<GadgetId>>>;

/// The next place in the order gadgets start in, shared by all slots. Only
/// the order of two values matters, so one counter for the process serves
/// every host.
static NEXT_START: AtomicU64 = AtomicU64::new(1);

/// Wraps a gadget with host-managed lifecycle state. The host owns the
/// enabled flag and the settings dispatcher, so a gadget never manages its
/// own enabled state.
pub(crate) struct GadgetSlot {
    pub(crate) gadget: Arc<dyn Gadget>,

    /// Where this gadget was loaded from. Surfaced to the
    /// Gadgets settings page so it can badge each
    /// entry and gate uninstall to `User` only.
    pub(crate) source_kind: GadgetSourceKind,

    /// Host-owned enabled flag. Checked before including the
    /// gadget in search results, shortcut registration, etc.
    /// Updated by the host when `enabled.<id>` changes in the
    /// settings store. Shared via Arc so `enable()` tasks can
    /// self-disable on failure without blocking the host.
    pub(super) enabled: Arc<AtomicBool>,

    /// Serializes and deduplicates settings change dispatch for
    /// this gadget. Both `enabled.<id>` changes and
    /// `gadgets.<id>.*` changes queue here, keyed by their kind, and
    /// `apply_queued` drains them all with one handler.
    dispatcher: CoalescingDispatcher<SlotChange>,

    /// What is wrong with each gadget. The slot holds the store so the
    /// handler does not depend on which caller drains the dispatcher.
    status: Arc<GadgetStatusStore>,

    /// Wakes the host's shortcut reactor after a switch change.
    shortcut_signal: mpsc::Sender<()>,

    /// Whether the gadget's `enable()` returned and no `disable()` or crash
    /// followed. `enabled` only says it is meant to run, and is already
    /// set before the first start, so `running` decides whether a start
    /// or a `disable()` is due.
    pub(super) running: Arc<AtomicBool>,

    /// Set by a crash that asks for a restart: the instance is gone, whatever
    /// `running` says, since a start the crash hit may set it afterwards. A
    /// change of the switch that finds the gadget not running clears it, as
    /// the switch then decides what runs.
    restart_due: Arc<AtomicBool>,

    /// The crashes that count towards turning the gadget off.
    crashes: Arc<CrashLimit>,

    /// Where this gadget stands in the order the running gadgets started
    /// in, 0 while it does not run. Two gadgets that claim the same
    /// prefix: the one that started first keeps it.
    pub(super) start_order: AtomicU64,

    /// The place a launch reserved for this gadget in slot order, 0 when
    /// none is reserved. `start_order` takes it when the start succeeds,
    /// so the order of the launch does not depend on which `enable()`
    /// returns first.
    launch_rank: AtomicU64,

    /// Held for the whole of every change delivered to the gadget, an
    /// `enable()` included, and by the exit of the app, so a `disable()`
    /// never overlaps an `enable()` and the exit waits for one in flight.
    pub(super) lifecycle: std::sync::Mutex<()>,

    /// Set once the app exits: changes that arrive from then on are
    /// dropped, and a crash is no longer recorded.
    pub(super) shutting_down: Arc<AtomicBool>,

    /// Where a panic of the host in a call of the gadget that handles a
    /// setting is recorded.
    pub(super) console: Log,

    /// The ids of `gadgets/bundled.toml`, for [`GadgetSlot::is_bundled`].
    bundled_dev_ids: BundledDevIds,

    /// The search on screen, where the gadget's inline view leaves once it
    /// stops running.
    refresh: Arc<RefreshHub>,
}

impl GadgetSlot {
    /// Whether this gadget ships with the app. Decides who keeps a prefix
    /// two gadgets claim and who wins a tie of inline views.
    pub(crate) fn is_bundled(&self) -> bool {
        self.source_kind.ships_with_app(
            self.gadget.id(),
            &self
                .bundled_dev_ids
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }

    /// Whether the gadget's switch is on. The host owns the switch, and a
    /// gadget never sets it itself.
    pub(crate) fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    /// Whether the gadget runs: its `enable()` returned and no `disable()`
    /// or crash followed.
    pub(crate) fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    /// Takes the switch as the settings hold it, before the gadgets start.
    /// A later change of the switch goes through [`Self::submit`].
    pub(crate) fn set_switch_at_launch(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
    }

    /// Where this gadget stands in the order the running gadgets started
    /// in, 0 while it does not run.
    pub(crate) fn start_order(&self) -> u64 {
        self.start_order.load(Ordering::SeqCst)
    }

    // A test puts a slot into a state without delivering the change that
    // leads there.

    #[cfg(test)]
    pub(crate) fn mark_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::SeqCst);
    }

    #[cfg(test)]
    pub(crate) fn mark_running(&self) {
        self.running.store(true, Ordering::SeqCst);
    }

    #[cfg(test)]
    pub(crate) fn mark_start_order(&self, order: u64) {
        self.start_order.store(order, Ordering::SeqCst);
    }

    /// Records whether the gadget runs after a change was applied, and
    /// when it started relative to the others. A gadget that keeps running
    /// keeps its place. A gadget that does not run gives up the place a
    /// launch reserved for it, and its inline view leaves the screen: it
    /// was turned off, crashed, or a start that a search reached failed.
    pub(crate) fn note_start(&self) {
        if !self.running.load(Ordering::SeqCst) {
            self.refresh.withdraw(self.gadget.id());
            self.launch_rank.store(0, Ordering::SeqCst);
            if self.start_order.swap(0, Ordering::SeqCst) != 0 {
                self.status.announce();
            }
        } else if self.start_order.load(Ordering::SeqCst) == 0 {
            let reserved = self.launch_rank.swap(0, Ordering::SeqCst);
            let rank = if reserved != 0 {
                reserved
            } else {
                NEXT_START.fetch_add(1, Ordering::SeqCst)
            };
            self.start_order.store(rank, Ordering::SeqCst);
            self.status.announce();
        }
    }

    /// Reserves the next place in the start order for the start a launch
    /// is about to begin.
    pub(crate) fn reserve_launch_rank(&self) {
        self.launch_rank
            .store(NEXT_START.fetch_add(1, Ordering::SeqCst), Ordering::SeqCst);
    }

    /// Starts the gadget as a launch does, on the caller's thread.
    #[cfg(test)]
    pub(crate) fn start(&self) {
        self.submit(SlotChange::Start, serde_json::Value::Null);
    }

    /// After a start that failed, ask for the shortcuts to be registered
    /// without the gadget.
    fn drop_shortcuts_of_failed_start(&self, failed: bool) {
        if failed {
            torchsnap_base::best_effort::discard(
                self.shortcut_signal.try_send(()),
                "a full or closed channel means the signal is pending or moot",
            );
        }
    }

    /// Deliver a change to this gadget and apply it on the caller's thread.
    /// When another caller is draining this slot's dispatcher, this returns
    /// at once and that caller applies the change after the ones before it.
    pub(crate) fn submit(&self, change: SlotChange, value: serde_json::Value) {
        self.enqueue(change, value);
        self.apply_queued();
    }

    /// Adds `change` to the queue, where it waits for a caller of
    /// [`Self::apply_queued`].
    fn enqueue(&self, change: SlotChange, value: serde_json::Value) {
        self.dispatcher.enqueue(change, value);
    }

    /// Applies what is queued, unless another caller is doing so already.
    /// It blocks for as long as a start or a stop takes.
    fn apply_queued(&self) {
        // A panic is caught per change. Left to unwind, it would keep
        // the dispatcher's drain flag set and silence this gadget for
        // good.
        self.dispatcher.dispatch(|change, value| {
            // The guard is taken outside the catch below, so a panic in the
            // gadget's call does not poison the lock; it guards no data,
            // which makes a poisoned lock harmless anyway.
            let _lifecycle = self
                .lifecycle
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if self.shutting_down.load(Ordering::SeqCst) {
                return;
            }
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                torchsnap_base::panics::recovering(|| match change {
                    SlotChange::Enabled => {
                        let new_enabled = value.as_bool().unwrap_or(true);
                        // A user who turns the gadget on again decided to
                        // give it another try.
                        if new_enabled && !self.enabled.load(Ordering::SeqCst) {
                            self.crashes.reset();
                        }
                        // The switch decides what a gadget that does not
                        // run does next.
                        if !self.running.load(Ordering::SeqCst) {
                            self.restart_due.store(false, Ordering::SeqCst);
                        }
                        apply_enabled_setting(
                            &*self.gadget,
                            &self.enabled,
                            &self.running,
                            &self.status,
                            torchsnap_gadget_services::images::image_pool::ImagePool::shared(),
                            new_enabled,
                        );

                        // The reactor registers the shortcuts of active
                        // gadgets, so it runs once the switch is applied.
                        torchsnap_base::best_effort::discard(
                            self.shortcut_signal.try_send(()),
                            "a full or closed channel means the signal is pending or moot",
                        );
                    }
                    SlotChange::Start => {
                        if self.enabled.load(Ordering::SeqCst)
                            && !self.running.load(Ordering::SeqCst)
                        {
                            let failed = start_gadget(
                                &*self.gadget,
                                &self.enabled,
                                &self.running,
                                &self.status,
                            );
                            self.drop_shortcuts_of_failed_start(failed);
                        }
                    }
                    SlotChange::Restart => {
                        if self.restart_due.swap(false, Ordering::SeqCst)
                            && self.enabled.load(Ordering::SeqCst)
                        {
                            // The inline view and the place in the start
                            // order go first, as for a gadget switched off
                            // and on.
                            self.running.store(false, Ordering::SeqCst);
                            self.note_start();
                            let failed = start_anew(
                                &*self.gadget,
                                &self.enabled,
                                &self.running,
                                &self.status,
                                torchsnap_gadget_services::images::image_pool::ImagePool::shared(),
                            );
                            self.drop_shortcuts_of_failed_start(failed);
                        }
                    }
                    SlotChange::Setting(key) => {
                        // A gadget that does not run reads its settings when
                        // it starts. A change made during a start waits in
                        // the queue, so the gadget runs by now.
                        if self.running.load(Ordering::SeqCst) {
                            self.gadget.setting_changed(key, value.clone());
                        }
                    }
                })
            }));
            self.note_start();
            // Here and not where `enable()` returns, so a panic in it leaves
            // no gadget starting.
            self.status.start_ended(self.gadget.id());
            if let Err(payload) = outcome {
                torchsnap_base::record!(
                    self.console.for_gadget(self.gadget.id().as_str()),
                    Error,
                    "gadget.setting", change = format!("{change:?}");
                    "Torchsnap panicked in a call of the gadget while it handled a settings change ({change:?}): {}",
                    torchsnap_base::panics::panic_message(payload.as_ref())
                );
            }
        });
    }
}

/// What a settings key changes for the gadget it belongs to.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SlotChange {
    /// The first start of a gadget whose switch was on at launch.
    Start,
    /// The start of a gadget after a crash, which the crash hook asks for.
    /// After the last crash it finds the gadget off and starts nothing.
    Restart,
    /// The host-managed switch, [`enabled_key`](torchsnap_base::settings::enabled_key).
    Enabled,
    /// One of the gadget's own settings, by its key relative to
    /// [`gadget_key_prefix`](torchsnap_base::settings::gadget_key_prefix).
    Setting(String),
}

/// Construct the gadget `gadget_id` with `make` and wrap it in a slot
/// that reports to the host through `links`. `make` gets the gadget's own
/// links to the host, which exist before the gadget does.
pub(crate) fn build_slot(
    gadget_id: &GadgetId,
    source_kind: GadgetSourceKind,
    links: SlotLinks,
    console: Log,
    make: impl FnOnce(HostLinks) -> anyhow::Result<Arc<dyn Gadget>>,
) -> anyhow::Result<GadgetSlot> {
    let SlotLinks {
        status,
        shortcut_signal,
        restarts,
        clock,
        bundled_dev_ids,
        refresh,
        effects,
    } = links;
    let enabled = Arc::new(AtomicBool::new(true));
    let running = Arc::new(AtomicBool::new(false));
    let shutting_down = Arc::new(AtomicBool::new(false));
    let restart_due = Arc::new(AtomicBool::new(false));
    let crashes = Arc::new(CrashLimit::new(clock));
    let host_notes = HostNotes::new(
        gadget_id,
        Arc::clone(&status),
        console.for_gadget(gadget_id.as_str()),
    );
    let hook = crash_hook(
        gadget_id.clone(),
        CrashHookState {
            enabled: Arc::clone(&enabled),
            running: Arc::clone(&running),
            shutting_down: Arc::clone(&shutting_down),
            restart_due: Arc::clone(&restart_due),
            crashes: Arc::clone(&crashes),
            restarts,
        },
        Arc::clone(&status),
        shortcut_signal.clone(),
    );
    let host_links = HostLinks {
        crash_hook: hook,
        notes: host_notes.clone(),
        effects,
    };
    let gadget = make(host_links)?;
    // Only now, so that a gadget that fails to build is not entered in the
    // image pool.
    torchsnap_gadget_services::images::image_pool::ImagePool::shared().watch_gadget(host_notes);
    Ok(GadgetSlot {
        gadget,
        source_kind,
        enabled,
        dispatcher: CoalescingDispatcher::new(),
        status,
        shortcut_signal,
        running,
        restart_due,
        crashes,
        start_order: AtomicU64::new(0),
        launch_rank: AtomicU64::new(0),
        lifecycle: std::sync::Mutex::new(()),
        shutting_down,
        console,
        bundled_dev_ids,
        refresh,
    })
}

impl GadgetHost {
    /// Whether `gadget_id` ships with the app, as its slot says.
    pub(crate) fn is_bundled(&self, gadget_id: &GadgetId) -> bool {
        self.slots
            .iter()
            .find(|slot| slot.gadget.id() == gadget_id)
            .is_some_and(GadgetSlot::is_bundled)
    }

    /// The slot of the gadget `id`, while its switch is on.
    pub(crate) fn enabled_slot(&self, id: &GadgetId) -> Option<&GadgetSlot> {
        self.slots
            .iter()
            .find(|slot| slot.gadget.id() == id && slot.is_enabled())
    }

    /// Queues `change` for the gadget at `index` and applies it on the
    /// blocking pool, so a slow start or stop holds up nobody else.
    pub(crate) fn queue_change(
        self: &Arc<Self>,
        index: usize,
        change: SlotChange,
        value: serde_json::Value,
    ) {
        self.slots[index].enqueue(change, value);
        let host = Arc::clone(self);
        torchsnap_base::runtime::spawn_blocking(move || host.slots[index].apply_queued());
    }
}

/// Find the slot that `execute` and the settings page items dispatch to.
/// A disabled gadget is refused here, so a call that races a disable
/// never reaches a gadget whose runtime state is torn down.
pub(crate) fn find_dispatch_target<'a>(
    slots: &'a [GadgetSlot],
    source: &GadgetId,
) -> anyhow::Result<&'a GadgetSlot> {
    let slot = slots
        .iter()
        .find(|s| s.gadget.id() == source)
        .ok_or_else(|| anyhow::anyhow!("There is no gadget with the id {source}"))?;
    if !slot.is_enabled() {
        anyhow::bail!("The gadget is turned off");
    }
    Ok(slot)
}

#[cfg(test)]
#[path = "slot_tests.rs"]
mod tests;
