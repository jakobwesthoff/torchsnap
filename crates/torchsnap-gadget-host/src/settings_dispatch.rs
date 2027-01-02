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

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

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
        match crate::gadget_host::route_setting_key(key) {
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

#[cfg(test)]
#[path = "settings_dispatch_tests.rs"]
mod tests;
