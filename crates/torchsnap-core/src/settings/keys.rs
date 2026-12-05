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
setting_key!(
    /// Whether the app runs as a regular app with a Dock icon and a Cmd+Tab
    /// entry instead of an Accessory app.
    ShowInDock,
    "showInDock",
    bool,
    false
);

/// The most verbose level the log file records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileLevel {
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

impl FileLevel {
    /// The levels in the order the Developer page lists them, the least
    /// verbose first.
    pub const ALL: [FileLevel; 5] = [
        FileLevel::Error,
        FileLevel::Warn,
        FileLevel::Info,
        FileLevel::Debug,
        FileLevel::Trace,
    ];

    /// The word the page shows and the settings file stores.
    pub fn label(self) -> &'static str {
        match self {
            FileLevel::Error => "error",
            FileLevel::Warn => "warn",
            FileLevel::Info => "info",
            FileLevel::Debug => "debug",
            FileLevel::Trace => "trace",
        }
    }
}

impl From<FileLevel> for crate::console::Level {
    fn from(level: FileLevel) -> Self {
        match level {
            FileLevel::Error => Self::Error,
            FileLevel::Warn => Self::Warn,
            FileLevel::Info => Self::Info,
            FileLevel::Debug => Self::Debug,
            FileLevel::Trace => Self::Trace,
        }
    }
}

impl From<crate::console::Level> for FileLevel {
    fn from(level: crate::console::Level) -> Self {
        use crate::console::Level;
        match level {
            Level::Error => Self::Error,
            Level::Warn => Self::Warn,
            Level::Info => Self::Info,
            Level::Debug => Self::Debug,
            Level::Trace => Self::Trace,
        }
    }
}

setting_key!(
    /// The most verbose level the log file records (ADR 0111).
    LogFileLevel,
    "logFile.level",
    FileLevel,
    FileLevel::Warn
);

/// What Escape does in the launcher's search field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EscapeMode {
    /// Clears the whole field, a prefix included, then closes, or goes
    /// back from a view a result or another view opened.
    Clear,
    /// Clears the text after a prefix, then the prefix, then closes, or
    /// goes back from a view a result or another view opened.
    Prefix,
    /// Closes the launcher at once.
    Close,
}

impl EscapeMode {
    /// The modes in the order the General page lists them.
    pub const ALL: [EscapeMode; 3] = [EscapeMode::Clear, EscapeMode::Prefix, EscapeMode::Close];
}

setting_key!(
    /// Whether the launcher asks before it runs an action marked as one
    /// that cannot be undone.
    ConfirmDestructive,
    "launcher.confirmDestructive",
    bool,
    false
);

setting_key!(
    /// What Escape does in the launcher's search field.
    LauncherEscape,
    "launcher.escape",
    EscapeMode,
    EscapeMode::Clear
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
    fn the_app_stays_out_of_the_dock_until_the_user_asks() {
        assert_eq!(read::<ShowInDock>(None), Ok(false));
        assert_eq!(read::<ShowInDock>(Some(&Value::Null)), Ok(false));
    }

    #[test]
    fn a_stored_show_in_dock_is_read_back() {
        assert_eq!(read::<ShowInDock>(Some(&json!(true))), Ok(true));
        assert_eq!(read::<ShowInDock>(Some(&json!(false))), Ok(false));
        assert_eq!(to_stored::<ShowInDock>(&true), json!(true));
    }

    #[test]
    fn a_show_in_dock_of_the_wrong_type_reads_as_off_and_is_reported() {
        let (value, wrong) = read::<ShowInDock>(Some(&json!("yes"))).expect_err("a string");
        assert!(!value);
        assert_eq!(
            wrong,
            WrongType {
                key: "showInDock",
                found: json!("yes"),
            }
        );
    }

    #[test]
    fn the_log_file_level_defaults_to_warn_and_reads_what_is_stored() {
        assert_eq!(read::<LogFileLevel>(None), Ok(FileLevel::Warn));
        for level in FileLevel::ALL {
            let stored = to_stored::<LogFileLevel>(&level);
            assert_eq!(stored, json!(level.label()));
            assert_eq!(read::<LogFileLevel>(Some(&stored)), Ok(level));
        }
    }

    #[test]
    fn a_log_file_level_nobody_knows_reads_as_warn_and_is_reported() {
        for bad in [json!("verbose"), json!("Debug"), json!(3), json!(true)] {
            let (value, wrong) = read::<LogFileLevel>(Some(&bad)).expect_err("a bad level");
            assert_eq!(value, FileLevel::Warn);
            assert_eq!(wrong.key, "logFile.level");
            assert_eq!(wrong.found, bad);
        }
    }

    #[test]
    fn destructive_actions_run_without_asking_until_the_user_turns_it_on() {
        assert_eq!(read::<ConfirmDestructive>(None), Ok(false));
        assert_eq!(read::<ConfirmDestructive>(Some(&json!(true))), Ok(true));
        let (value, wrong) =
            read::<ConfirmDestructive>(Some(&json!("yes"))).expect_err("not a bool");
        assert!(!value);
        assert_eq!(wrong.key, "launcher.confirmDestructive");
    }

    #[test]
    fn escape_clears_the_search_until_the_user_picks_another_mode() {
        assert_eq!(read::<LauncherEscape>(None), Ok(EscapeMode::Clear));
        for (mode, word) in EscapeMode::ALL
            .into_iter()
            .zip(["clear", "prefix", "close"])
        {
            let stored = to_stored::<LauncherEscape>(&mode);
            assert_eq!(stored, json!(word));
            assert_eq!(read::<LauncherEscape>(Some(&stored)), Ok(mode));
        }
    }

    #[test]
    fn an_escape_mode_nobody_knows_reads_as_clear_and_is_reported() {
        for bad in [json!("dismiss"), json!("Clear"), json!(1), json!(false)] {
            let (value, wrong) = read::<LauncherEscape>(Some(&bad)).expect_err("a bad mode");
            assert_eq!(value, EscapeMode::Clear);
            assert_eq!(wrong.key, "launcher.escape");
            assert_eq!(wrong.found, bad);
        }
    }

    #[test]
    fn a_console_level_becomes_the_file_level_of_the_same_name() {
        use crate::console::Level;
        // Each pair is spelled out: the console orders its levels from the
        // most to the least verbose, `FileLevel::ALL` the other way round.
        let pairs = [
            (Level::Error, FileLevel::Error),
            (Level::Warn, FileLevel::Warn),
            (Level::Info, FileLevel::Info),
            (Level::Debug, FileLevel::Debug),
            (Level::Trace, FileLevel::Trace),
        ];
        for (console, file) in pairs {
            assert_eq!(FileLevel::from(console), file, "{console:?}");
        }
    }

    #[test]
    fn the_levels_map_onto_the_consoles_in_the_same_order() {
        use crate::console::Level;
        let mapped = FileLevel::ALL.map(Level::from);
        assert_eq!(
            mapped,
            [
                Level::Error,
                Level::Warn,
                Level::Info,
                Level::Debug,
                Level::Trace
            ]
        );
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
