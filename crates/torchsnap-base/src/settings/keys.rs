// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Typed settings keys and their defaults: the one table of the host's
//! own keys. Gadget keys (`gadgets.<id>.*`, `enabled.<id>`) are not here:
//! their names are built by the functions of [`super`], and their values
//! are read and written raw.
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
    /// The launcher's global shortcut, as an accelerator string.
    GlobalShortcut,
    "global_shortcut",
    String,
    "CmdOrCtrl+Shift+Space".to_owned()
);
setting_key!(
    /// Whether the control socket listens.
    ControlChannelEnabled,
    "control_channel.enabled",
    bool,
    false
);
setting_key!(
    /// Whether the app records the steps of a gadget view's round trip,
    /// the search text included, for the control method `view.trace`.
    /// It records only while the control socket listens as well.
    ControlChannelViewTrace,
    "control_channel.view_trace",
    bool,
    false
);
setting_key!(
    /// `center`, `sidekick` or `off`.
    MascotMode,
    "mascot_mode",
    String,
    "center".to_owned()
);
setting_key!(
    /// Whether each show draws a random mascot instead of the original.
    RandomMascots,
    "random_mascots",
    bool,
    true
);
setting_key!(ShowNsfwMascots, "show_nsfw_mascots", bool, true);
setting_key!(
    /// Whether it snows in the launcher during winter.
    LauncherSnow,
    "launcher_snow",
    bool,
    true
);
setting_key!(
    /// Whether full snow slides off when the launcher closes.
    LauncherSnowSlides,
    "launcher_snow_slides",
    bool,
    false
);
setting_key!(FrecencyEnabled, "frecency.enabled", bool, true);
setting_key!(
    /// Days a fetched website title or favicon is kept, 1 to 90.
    WebsiteMetadataCacheTtlDays,
    "website_metadata.cache_ttl_days",
    u32,
    30
);
setting_key!(
    /// The answer to "check for updates automatically"; unset until the
    /// user answered, which counts as no.
    UpdatesAutomaticChecks,
    "updates.automatic_checks",
    Option<bool>,
    None
);
setting_key!(
    /// Unix seconds of the last successful update check.
    UpdatesLastCheck,
    "updates.last_check",
    Option<u64>,
    None
);
setting_key!(
    /// The version the user chose to skip.
    UpdatesSkippedVersion,
    "updates.skipped_version",
    Option<String>,
    None
);
setting_key!(
    /// The revision of the welcome window the user last finished.
    WelcomeSeenRevision,
    "welcome.seen_revision",
    Option<u64>,
    None
);
setting_key!(
    /// Whether the developer console collects logs and is offered in the
    /// tray and the launcher.
    DevConsoleEnabled,
    "dev_console.enabled",
    bool,
    false
);
setting_key!(
    /// Whether the app runs as a regular app with a Dock icon and a Cmd+Tab
    /// entry instead of an Accessory app.
    ShowInDock,
    "show_in_dock",
    bool,
    false
);

/// What the log file records: the most verbose level of the console's
/// `Level` under the names the settings file stores, or `Off`, which
/// writes nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
    Off,
}

impl FileLevel {
    /// The choices in the order of the console's `Level::ALL`, the most
    /// verbose first, with `Off` after the least verbose level.
    pub const ALL: [FileLevel; 6] = [
        FileLevel::Trace,
        FileLevel::Debug,
        FileLevel::Info,
        FileLevel::Warn,
        FileLevel::Error,
        FileLevel::Off,
    ];

    /// The word the page shows and the settings file stores.
    pub fn label(self) -> &'static str {
        match self {
            FileLevel::Off => "off",
            FileLevel::Error => "error",
            FileLevel::Warn => "warn",
            FileLevel::Info => "info",
            FileLevel::Debug => "debug",
            FileLevel::Trace => "trace",
        }
    }

    /// The console level the file takes, `None` for `Off`.
    pub fn level(self) -> Option<crate::console::Level> {
        use crate::console::Level;
        match self {
            FileLevel::Off => None,
            FileLevel::Error => Some(Level::Error),
            FileLevel::Warn => Some(Level::Warn),
            FileLevel::Info => Some(Level::Info),
            FileLevel::Debug => Some(Level::Debug),
            FileLevel::Trace => Some(Level::Trace),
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
    /// What the log file records (ADR 0040, ADR 0026).
    LogFileLevel,
    "log_file.level",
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
    "launcher.confirm_destructive",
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

/// Writes the defaults of the keys below into `init` at start-up.
/// [`GlobalShortcut`] depends on it: the host, the General page and the
/// welcome read its stored value and take a missing key as no shortcut.
/// The other keys read as their default without it.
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
#[path = "keys_tests.rs"]
mod tests;
