// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Settings change dispatch
//
// Carries each announced setting change (`SettingsStore::notify`) to
// everything that reacts to it:
//
// 1. The `SettingsNotifier`, for the watchers of non-gadget
//    subsystems (frecency, the control server, website metadata).
// 2. The gadget host, which routes `enabled.<id>` and
//    `gadgets.<id>.*` keys to the gadget behind them.
// 3. The shortcut reactor, when the key affects a shortcut or a
//    gadget's enabled state.
// =========================================================

use crate::lifecycle::{GadgetSlot, SlotChange};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use torchsnap_base::settings::{GadgetKey, parse_gadget_key};
use torchsnap_gadget_manifest::GadgetId;

use serde_json::Value;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;

use super::GadgetHost;
use torchsnap_base::settings::notifier::SettingsNotifier;
use torchsnap_base::settings::{SettingChange, SettingsStore};

/// Apply the changes announced by `store` on a dedicated thread.
///
/// One thread, so changes reach the host in the order they were
/// announced. A gadget's change is only queued here and applied on the
/// blocking pool, so a slow start or stop holds up no other change. The
/// thread ends when the store is dropped. A panic in one reaction is logged
/// and does not stop it, so one broken gadget cannot silence every other
/// settings reaction.
pub fn spawn_settings_dispatch(
    store: &Arc<dyn SettingsStore>,
    notifier: Arc<SettingsNotifier>,
    host: Arc<GadgetHost>,
) {
    let changes = store.subscribe();
    let store = Arc::clone(store);
    std::thread::Builder::new()
        .name("settings-dispatch".to_string())
        .spawn(move || {
            run_dispatch(changes, store.as_ref(), |key, value| {
                // Each stage is guarded on its own: a panic in the
                // host must not keep the shortcut reactor from
                // hearing about the key.
                guarded("the settings watchers", key, || {
                    notifier.notify(key, value.clone());
                });
                guarded("the gadget host", key, || {
                    host.queue_setting_change(key, value);
                });
                guarded("the shortcut reactor", key, || {
                    if host.is_key_watched(key) {
                        host.notify_shortcut_change();
                    }
                });
            });
        })
        .expect("the settings dispatch thread can be spawned");
}

/// Hand every announced change to `apply` until the store is gone.
///
/// A receiver that fell more than the channel capacity behind has lost
/// announcements it cannot name. Every key in the store is applied with
/// its current value instead, so each reaction ends up with the state
/// the store holds. A key removed in the meantime is not in the store
/// any more and is not re-announced.
fn run_dispatch(
    mut changes: Receiver<SettingChange>,
    store: &dyn SettingsStore,
    mut apply: impl FnMut(&str, Value),
) {
    loop {
        match changes.blocking_recv() {
            Ok(change) => {
                guarded("a settings change", &change.key, || {
                    apply(&change.key, change.value);
                });
            }
            Err(RecvError::Lagged(skipped)) => {
                log::warn!(
                    missed = skipped;
                    "Handed every gadget the current value of each setting after missing {skipped} changes"
                );
                for (key, value) in store.entries() {
                    guarded("a settings change", &key, || apply(&key, value));
                }
            }
            Err(RecvError::Closed) => break,
        }
    }
}

/// Run `work`, and log instead of unwinding when it panics.
fn guarded(what: &str, key: &str, work: impl FnOnce()) {
    if let Err(payload) = catch_unwind(AssertUnwindSafe(|| {
        torchsnap_base::panics::recovering(work)
    })) {
        let message = torchsnap_base::panics::panic_message(payload.as_ref());
        // A key of a gadget shows the record at that gadget in the
        // console; the message names the key for the log file. A
        // `None` as key-value would read as the gadget "null".
        match route_setting_key(key) {
            Some((gadget, _)) => log::error!(
                gadget = gadget.as_str(), setting:% = key, reason:% = message;
                "Could not handle the change of `{key}`, as {what} panicked: {message}"
            ),
            None => log::error!(
                setting:% = key, reason:% = message;
                "Could not handle the change of `{key}`, as {what} panicked: {message}"
            ),
        }
    }
}

impl GadgetHost {
    /// Handle a settings change event from the store. Routes
    /// `enabled.<id>` changes to the host-managed lifecycle and
    /// `gadgets.<id>.*` changes to the gadget's `setting_changed`.
    ///
    /// The change goes through the gadget's `CoalescingDispatcher` and is
    /// applied on the caller's thread when this returns, unless another
    /// caller is applying already. The settings dispatcher, which must not
    /// wait for a start or a stop, uses `queue_setting_change`.
    pub fn apply_setting_change(&self, key: &str, value: serde_json::Value) {
        deliver_setting_change(&self.slots, key, value);
    }

    /// [`Self::apply_setting_change`] without the wait: the change is
    /// applied on the blocking pool.
    pub(crate) fn queue_setting_change(self: &Arc<Self>, key: &str, value: serde_json::Value) {
        if let Some((index, change)) = slot_change(&self.slots, key) {
            self.queue_change(index, change, value);
        }
    }
}

/// The gadget id a settings key belongs to and what it changes there;
/// `None` for keys outside the gadget namespaces and for keys whose id
/// breaks the id rule, which no gadget holds.
pub(crate) fn route_setting_key(key: &str) -> Option<(GadgetId, SlotChange)> {
    let (gadget_id, kind) = parse_gadget_key(key)?;
    let change = match kind {
        GadgetKey::Enabled => SlotChange::Enabled,
        GadgetKey::Setting(name) => SlotChange::Setting(name.to_string()),
    };
    Some((GadgetId::new(gadget_id).ok()?, change))
}

/// The place of the slot a settings key belongs to and the change it is
/// there. A key of no registered gadget has none.
fn slot_change(slots: &[GadgetSlot], key: &str) -> Option<(usize, SlotChange)> {
    let (gadget_id, change) = route_setting_key(key)?;
    let index = slots.iter().position(|s| *s.gadget.id() == gadget_id)?;
    Some((index, change))
}

/// Hand a settings change to the slot of the gadget its key belongs
/// to and apply it there.
pub(crate) fn deliver_setting_change(slots: &[GadgetSlot], key: &str, value: serde_json::Value) {
    if let Some((index, change)) = slot_change(slots, key) {
        slots[index].submit(change, value);
    }
}

#[cfg(test)]
#[path = "settings_dispatch_tests.rs"]
mod tests;
