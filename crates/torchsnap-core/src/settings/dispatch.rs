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

use std::sync::Arc;

use tokio::sync::broadcast::error::RecvError;

use super::SettingsStore;
use super::notifier::SettingsNotifier;
use crate::gadget_host::GadgetHost;

/// Apply the changes announced by `store` on a dedicated thread.
///
/// A thread, not a task: `GadgetHost::handle_setting_changed` can run
/// gadget code that blocks, and changes must reach the host in the
/// order they were announced. The thread ends when the store is
/// dropped.
pub fn spawn_settings_dispatch(
    store: &Arc<dyn SettingsStore>,
    notifier: Arc<SettingsNotifier>,
    host: Arc<GadgetHost>,
) {
    let mut changes = store.subscribe();
    std::thread::Builder::new()
        .name("settings-dispatch".to_string())
        .spawn(move || {
            loop {
                match changes.blocking_recv() {
                    Ok(change) => {
                        notifier.notify(&change.key, change.value.clone());
                        host.handle_setting_changed(&change.key, change.value);
                        if host.is_key_watched(&change.key) {
                            host.notify_shortcut_change();
                        }
                    }
                    Err(RecvError::Lagged(skipped)) => {
                        log::warn!("settings: dispatch fell behind, {skipped} changes were lost");
                    }
                    Err(RecvError::Closed) => break,
                }
            }
        })
        .expect("the settings dispatch thread can be spawned");
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::json;

    use super::*;
    use crate::frecency::FrecencyStore;
    use crate::settings::FileSettingsStore;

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
