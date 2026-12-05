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

use super::notifier::SettingsNotifier;
use super::{SettingChange, SettingsStore};
use crate::gadget_host::GadgetHost;

/// Apply the changes announced by `store` on a dedicated thread.
///
/// A thread, not a task: `GadgetHost::handle_setting_changed` can run
/// gadget code that blocks, and changes must reach the host in the
/// order they were announced. The thread ends when the store is
/// dropped. A panic in one reaction is logged and does not stop it, so
/// one broken gadget cannot silence every other settings reaction.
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
                    host.handle_setting_changed(key, value);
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
                    "settings: dispatch fell behind and missed {skipped} changes, \
                     applying the current value of every key"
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
    if let Err(payload) = catch_unwind(AssertUnwindSafe(|| crate::panics::recovering(work))) {
        log::error!(
            "settings: {what} panicked while handling `{key}`: {}",
            panic_message(payload.as_ref())
        );
    }
}

/// The text of a panic payload; panics carry a `&str` or a `String`.
pub(crate) fn panic_message(payload: &(dyn std::any::Any + Send)) -> &str {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("non-text panic payload")
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use std::sync::Mutex;

    use serde_json::json;
    use tokio::sync::broadcast;

    use super::*;
    use crate::frecency::FrecencyStore;
    use crate::settings::FileSettingsStore;

    fn change(key: &str, value: Value) -> SettingChange {
        SettingChange {
            key: key.to_string(),
            value,
        }
    }

    fn empty_store() -> (tempfile::TempDir, FileSettingsStore) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = FileSettingsStore::open(dir.path().join("settings.json")).expect("opens");
        (dir, store)
    }

    #[test]
    fn a_panic_in_one_reaction_does_not_stop_the_later_ones() {
        let (_dir, store) = empty_store();
        let (tx, rx) = broadcast::channel(16);
        tx.send(change("gadgets.broken.mode", json!("a"))).unwrap();
        tx.send(change("gadgets.fine.mode", json!("b"))).unwrap();
        drop(tx);
        let seen = Mutex::new(Vec::new());

        run_dispatch(rx, &store, |key, value| {
            assert!(!key.contains("broken"), "gadget bug");
            seen.lock().unwrap().push((key.to_string(), value));
        });

        assert_eq!(
            *seen.lock().unwrap(),
            vec![("gadgets.fine.mode".to_string(), json!("b"))]
        );
    }

    #[test]
    fn falling_behind_the_channel_applies_the_current_value_of_every_key() {
        let (_dir, store) = empty_store();
        store.set("alpha", json!(1));
        store.set("beta", json!(2));
        let (tx, rx) = broadcast::channel(2);
        // Five announcements into room for two: the first three are lost.
        for n in 0..5 {
            tx.send(change("gamma", json!(n))).unwrap();
        }
        drop(tx);
        let seen = Mutex::new(Vec::new());

        run_dispatch(rx, &store, |key, value| {
            seen.lock().unwrap().push((key.to_string(), value));
        });

        let seen = seen.into_inner().unwrap();
        assert!(seen.contains(&("alpha".to_string(), json!(1))), "{seen:?}");
        assert!(seen.contains(&("beta".to_string(), json!(2))), "{seen:?}");
    }

    #[test]
    fn a_panic_during_the_resync_does_not_skip_the_other_keys() {
        let (_dir, store) = empty_store();
        store.set("alpha", json!(1));
        store.set("beta", json!(2));
        let (tx, rx) = broadcast::channel(1);
        tx.send(change("x", json!(0))).unwrap();
        tx.send(change("x", json!(1))).unwrap();
        drop(tx);
        let seen = Mutex::new(Vec::new());

        run_dispatch(rx, &store, |key, _| {
            assert_ne!(key, "alpha", "gadget bug");
            seen.lock().unwrap().push(key.to_string());
        });

        assert!(seen.lock().unwrap().contains(&"beta".to_string()));
    }

    #[test]
    fn guarded_work_runs_inside_a_recovery_scope() {
        let seen = std::cell::Cell::new(None);
        guarded("a test", "key", || {
            seen.set(Some(crate::panics::is_recovering()));
        });
        assert_eq!(seen.get(), Some(true));
        assert!(!crate::panics::is_recovering());
    }

    #[test]
    fn a_panic_message_is_read_from_both_payload_types() {
        let text = catch_unwind(|| panic!("plain")).unwrap_err();
        let formatted = catch_unwind(|| panic!("{}", "formatted")).unwrap_err();
        assert_eq!(panic_message(text.as_ref()), "plain");
        assert_eq!(panic_message(formatted.as_ref()), "formatted");
    }

    #[test]
    fn an_announced_change_reaches_the_notifier_watchers() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store: Arc<dyn SettingsStore> =
            Arc::new(FileSettingsStore::open(dir.path().join("settings.json")).expect("opens"));
        let notifier = Arc::new(SettingsNotifier::new());
        let frecency = Arc::new(
            FrecencyStore::open(dir.path(), &notifier, store.as_ref()).expect("opens frecency"),
        );
        let host = Arc::new(GadgetHost::new(Arc::clone(&store), frecency));
        let mut watch = notifier.watch_with_initial::<bool>("controlChannel.enabled", json!(false));
        spawn_settings_dispatch(&store, Arc::clone(&notifier), host);

        store.set("controlChannel.enabled", json!(true));
        store.notify("controlChannel.enabled");

        let changed = crate::runtime::block_on(async {
            tokio::time::timeout(Duration::from_secs(5), watch.changed()).await
        });
        assert_eq!(changed.expect("the change arrived in time"), Some(true));
    }
}
