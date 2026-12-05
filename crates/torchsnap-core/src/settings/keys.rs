// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Typed settings keys and their defaults: the one table of the host's
//! own keys. Gadget keys (`gadgets.<id>.*`, `enabled.<id>`) are not here;
//! they are read and written raw.
//!
//! A key that is missing from `settings.json` reads as its default. So
//! does a value of the wrong type, which [`read`] reports so the caller
//! can log it. `Option` values treat `null` and a missing key alike,
//! which is how `SettingsStore::notify` announces a removed key.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::SettingsInit;

/// A host setting: its key in `settings.json`, its value type and the
/// value it has while unset.
pub trait SettingKey {
    const KEY: &'static str;
    type Value: Serialize + DeserializeOwned + Clone + PartialEq;
    fn default() -> Self::Value;
}

macro_rules! setting_key {
    ($(#[$doc:meta])* $name:ident, $key:literal, $value:ty, $default:expr) => {
        $(#[$doc])*
        pub struct $name;

        impl SettingKey for $name {
            const KEY: &'static str = $key;
            type Value = $value;
            fn default() -> $value {
                $default
            }
        }
    };
}

setting_key!(
    /// The launcher's global shortcut, a Tauri accelerator.
    GlobalShortcut,
    "globalShortcut",
    String,
    "CmdOrCtrl+Shift+Space".to_owned()
);
setting_key!(
    /// Whether the control socket listens.
    ControlChannelEnabled,
    "controlChannel.enabled",
    bool,
    false
);
setting_key!(
    /// `center`, `sidekick` or `off`.
    MascotMode,
    "mascotMode",
    String,
    "center".to_owned()
);
setting_key!(
    /// Whether each show draws a random mascot instead of the original.
    RandomMascots,
    "randomMascots",
    bool,
    true
);
setting_key!(ShowNsfwMascots, "showNsfwMascots", bool, true);
setting_key!(FrecencyEnabled, "frecency.enabled", bool, true);
setting_key!(
    /// Days a fetched website title or favicon is kept, 1 to 90.
    WebsiteMetadataCacheTtlDays,
    "websiteMetadata.cacheTtlDays",
    u32,
    30
);
setting_key!(
    /// The answer to "check for updates automatically"; unset until the
    /// user answered, which counts as no.
    UpdatesAutomaticChecks,
    "updates.automaticChecks",
    Option<bool>,
    None
);
setting_key!(
    /// Unix seconds of the last successful update check.
    UpdatesLastCheck,
    "updates.lastCheck",
    Option<u64>,
    None
);
setting_key!(
    /// The version the user chose to skip.
    UpdatesSkippedVersion,
    "updates.skippedVersion",
    Option<String>,
    None
);
setting_key!(
    /// Whether the developer console collects logs and is offered in the
    /// tray and the launcher (D22).
    DevConsoleEnabled,
    "devConsole.enabled",
    bool,
    false
);

/// A stored value that does not have its key's type.
#[derive(Debug, Clone, PartialEq)]
pub struct WrongType {
    pub key: &'static str,
    pub found: Value,
}

/// The value of `K` from what the store holds for it: the default when
/// it is missing or `null`, `Err` (with the default to use) when it has
/// another type.
#[expect(
    clippy::map_err_ignore,
    reason = "`WrongType` carries the key and the stored value; serde's own message adds nothing the caller shows"
)]
pub fn read<K: SettingKey>(stored: Option<&Value>) -> Result<K::Value, (K::Value, WrongType)> {
    let Some(found) = stored else {
        return Ok(K::default());
    };
    if found.is_null() {
        return Ok(K::default());
    }
    serde_json::from_value(found.clone()).map_err(|_| {
        (
            K::default(),
            WrongType {
                key: K::KEY,
                found: found.clone(),
            },
        )
    })
}

/// The store form of `value`; `null` stands for "remove the key".
pub fn to_stored<K: SettingKey>(value: &K::Value) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

fn ensure<K: SettingKey>(init: SettingsInit) -> SettingsInit {
    init.ensure(K::KEY, to_stored::<K>(&K::default()))
}

/// Writes the defaults of the keys the Tauri build writes at start-up
/// into `init`, so both builds leave the same file. The update keys and
/// `devConsole.enabled` stay unset until the user sets them.
pub fn ensure_start_defaults(init: SettingsInit) -> SettingsInit {
    let init = ensure::<GlobalShortcut>(init);
    let init = ensure::<MascotMode>(init);
    let init = ensure::<RandomMascots>(init);
    let init = ensure::<ShowNsfwMascots>(init);
    let init = ensure::<ControlChannelEnabled>(init);
    let init = ensure::<FrecencyEnabled>(init);
    ensure::<WebsiteMetadataCacheTtlDays>(init)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;

    use super::*;
    use crate::settings::{FileSettingsStore, SettingsStore};

    #[test]
    fn a_missing_or_null_value_reads_as_the_default() {
        assert_eq!(read::<FrecencyEnabled>(None), Ok(true));
        assert_eq!(read::<FrecencyEnabled>(Some(&Value::Null)), Ok(true));
        assert_eq!(read::<UpdatesAutomaticChecks>(None), Ok(None));
    }

    #[test]
    fn a_stored_value_of_the_right_type_is_read() {
        assert_eq!(read::<FrecencyEnabled>(Some(&json!(false))), Ok(false));
        assert_eq!(
            read::<UpdatesAutomaticChecks>(Some(&json!(true))),
            Ok(Some(true))
        );
        assert_eq!(read::<WebsiteMetadataCacheTtlDays>(Some(&json!(7))), Ok(7));
    }

    #[test]
    fn a_value_of_the_wrong_type_reads_as_the_default_and_is_reported() {
        assert_eq!(
            read::<FrecencyEnabled>(Some(&json!("yes"))),
            Err((
                true,
                WrongType {
                    key: "frecency.enabled",
                    found: json!("yes"),
                }
            ))
        );
    }

    #[test]
    fn an_unset_option_is_stored_as_null() {
        assert_eq!(to_stored::<UpdatesSkippedVersion>(&None), Value::Null);
        assert_eq!(
            to_stored::<UpdatesSkippedVersion>(&Some("0.17.0".to_owned())),
            json!("0.17.0")
        );
    }

    /// The values `548d921b:src-tauri/src/lib.rs` ensures at start-up, so a profile
    /// both builds share stays the same.
    #[test]
    fn the_start_defaults_are_those_of_the_tauri_build() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store: Arc<dyn SettingsStore> =
            Arc::new(FileSettingsStore::open(dir.path().join("settings.json")).expect("opens"));
        ensure_start_defaults(SettingsInit::from_store(&store, "")).apply(&store, "");
        assert_eq!(
            store.entries(),
            vec![
                ("controlChannel.enabled".to_owned(), json!(false)),
                ("frecency.enabled".to_owned(), json!(true)),
                ("globalShortcut".to_owned(), json!("CmdOrCtrl+Shift+Space")),
                ("mascotMode".to_owned(), json!("center")),
                ("randomMascots".to_owned(), json!(true)),
                ("showNsfwMascots".to_owned(), json!(true)),
                ("websiteMetadata.cacheTtlDays".to_owned(), json!(30)),
            ]
        );
    }

    #[test]
    fn the_start_defaults_keep_a_value_the_user_set() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store: Arc<dyn SettingsStore> =
            Arc::new(FileSettingsStore::open(dir.path().join("settings.json")).expect("opens"));
        store.set("mascotMode", json!("off"));
        ensure_start_defaults(SettingsInit::from_store(&store, "")).apply(&store, "");
        assert_eq!(store.get("mascotMode"), Some(json!("off")));
    }

    #[test]
    fn the_update_keys_are_the_update_machines() {
        use crate::updates::state;
        assert_eq!(UpdatesAutomaticChecks::KEY, state::AUTOMATIC_CHECKS_KEY);
        assert_eq!(UpdatesLastCheck::KEY, state::LAST_CHECK_KEY);
        assert_eq!(UpdatesSkippedVersion::KEY, state::SKIPPED_VERSION_KEY);
    }
}
