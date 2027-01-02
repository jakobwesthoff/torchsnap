// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The rules of a gadget's `manifest.toml`, shared by the host crates
//! and the test harness of the gadget SDK's `testing`
//! feature: the manifest's schema, [`Manifest::parse`] and every check it
//! runs, with the errors that word a refusal. Both sides parse with the
//! same function, so a gadget's own tests refuse the manifest the host
//! refuses, with the host's text.
//!
//! The crate is empty on WebAssembly: no gadget links it, and its
//! dependencies are for native targets only (`Cargo.toml`).
#![cfg(not(target_family = "wasm"))]

// =========================================================
// Gadget Manifest
//
// Typed representation of the `manifest.toml` that every
// `.torchsnap` gadget archive (or development directory)
// must contain. The manifest carries all metadata the host
// needs to display, configure, and load the gadget without
// instantiating the WASM module.
// =========================================================

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

pub mod api;
pub mod chain;
pub mod gadget_path;
pub mod page;
pub mod page_error;
pub mod platforms;
pub use platforms::{GadgetPlatform, in_words, runs_on};
pub mod vars;

mod error;
pub use error::{
    ConstraintSite, EntryIdError, GadgetIdError, ManifestError, ManifestPath, PermissionError,
    ValueSpot,
};

pub mod permissions;
pub use permissions::{ArgvConstraint, CommandPermissionDef, PermissionsDef};

pub mod storage;
pub use storage::StorageDef;

mod paths;

pub mod query;
pub use query::QueryDef;

#[cfg(any(test, feature = "test-support"))]
pub mod test_support;

mod settings_page;

#[cfg(test)]
mod reshape_tests;

#[cfg(test)]
mod schema_tests;

#[cfg(test)]
mod test_helpers;

// =========================================================
// Top-Level Manifest
//
// The manifest is read from TOML (`manifest.toml`, kebab-case keys)
// and never written back.
// =========================================================

#[derive(Debug, Clone, Deserialize)]
pub struct Manifest {
    pub gadget: GadgetMeta,

    /// Gadget-specific settings defaults. Each key-value pair
    /// is applied to the settings store on first load (existing
    /// user values are never overwritten). The values are
    /// arbitrary JSON-compatible types.
    #[serde(default)]
    pub settings: HashMap<String, toml::Value>,

    /// Global keyboard shortcuts the gadget wants to register.
    /// Keys are stable shortcut IDs (e.g., `"open-clipboard"`),
    /// values describe the shortcut.
    #[serde(default)]
    pub shortcuts: HashMap<String, ShortcutDef>,

    /// Per-gadget storage configuration. Currently only the
    /// SQL sub-table is supported, but the wrapping
    /// `[storage]` namespace leaves room for future
    /// `[storage.kv]` / `[storage.files]` blocks without
    /// breaking existing manifests.
    pub storage: Option<StorageDef>,

    /// Host capability permissions. Gadgets opt into `opener`,
    /// `http`, and `command` by declaring the relevant sub-tables
    /// or `[[permissions.command]]` arrays. Omitting `[permissions]`
    /// entirely means no capability is available (deny by default).
    pub permissions: Option<PermissionsDef>,

    /// How the host asks the gadget for results, from `[query]`.
    #[serde(default)]
    pub query: QueryDef,

    /// The gadget's settings page from `[settings-page]` (ADR 28),
    /// checked against `[settings]` and `[shortcuts]` by `parse`.
    #[serde(skip)]
    pub settings_page: Option<crate::page::SettingsPage>,

    /// The keys of the manifest's root and of its `[gadget]` table that
    /// this host does not read, as `key` or `gadget.key`, sorted. The host
    /// ignores them and warns about each in the gadget's console, since a
    /// misspelt key would otherwise go unnoticed. Empty for a gadget built
    /// for another API, whose manifest is read no further than its header.
    #[serde(skip)]
    pub unknown_keys: Vec<String>,
}

// =========================================================
// Gadget Identity & Core Properties
// =========================================================

#[derive(Debug, Clone, Deserialize)]
pub struct GadgetMeta {
    /// Stable identifier. Lowercase alphanumeric and hyphens
    /// only (e.g., `"app-torchsnap-clipboard-manager"`). Used as the key
    /// for settings namespaces, frecency storage
    /// and data directories.
    pub id: GadgetId,

    /// Human-readable display name shown in the settings
    /// sidebar and section header.
    pub name: String,

    /// Short description shown in the settings section header
    /// below the gadget name.
    pub description: String,

    /// The gadget's version, a semantic version such as `"1.2.0"`.
    /// Install compares it with the installed one to tell an update
    /// from an older version.
    pub version: String,

    /// Path to the WASM component binary within the archive
    /// or directory (e.g., `"hello_world.wasm"`).
    pub wasm: String,

    /// Gadget icon for the settings sidebar and section header.
    ///
    /// One string, in one of the forms of [`GadgetIcon`]:
    /// `heroicons:<name>`, `emoji:<characters>`, a `data:` URL, or else the
    /// path of an image file within the gadget archive or directory.
    pub icon: GadgetIcon,

    /// The gadget API the component was built for, as `major.minor` of
    /// the WIT package (e.g., `"0.5"`). The host compares it with its own
    /// when it enables the gadget and when it reviews an install, and
    /// names the mismatch. The manifest must carry it: `cargo torchsnap
    /// build` writes it.
    pub api: String,

    /// The systems the gadget runs on, `platforms = ["macos"]`. Empty when
    /// the key is absent, which is every system; a list in a manifest
    /// names at least one system.
    #[serde(default, deserialize_with = "platforms::deserialize_platforms")]
    pub platforms: Vec<GadgetPlatform>,
}

// =========================================================
// Gadget ID (validated newtype)
// =========================================================

/// A validated gadget identifier. Lowercase ASCII alphanumeric
/// characters and hyphens only, must not be empty, must not
/// start or end with a hyphen.
///
/// Every way in (`new`, `FromStr`, serde) applies [`validate_gadget_id`],
/// so a value of this type is a valid id wherever it is held.
/// `Borrow<str>` lets maps keyed by it answer a lookup by `&str`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GadgetId(String);

impl GadgetId {
    /// The id `id`, or the reason it is not one.
    pub fn new(id: &str) -> Result<Self, GadgetIdError> {
        validate_gadget_id(id)?;
        Ok(Self(id.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl PartialEq<str> for GadgetId {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for GadgetId {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

impl std::str::FromStr for GadgetId {
    type Err = GadgetIdError;

    fn from_str(id: &str) -> Result<Self, Self::Err> {
        Self::new(id)
    }
}

impl std::borrow::Borrow<str> for GadgetId {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for GadgetId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for GadgetId {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for GadgetId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        GadgetId::new(&raw).map_err(serde::de::Error::custom)
    }
}

/// The id a gadget gives one of its results, such as a row of its list or a
/// file of its search. The text is the gadget's own, so no rule applies.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ItemId(String);

impl ItemId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl PartialEq<str> for ItemId {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for ItemId {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

impl From<&str> for ItemId {
    fn from(id: &str) -> Self {
        Self::new(id)
    }
}

impl From<String> for ItemId {
    fn from(id: String) -> Self {
        Self(id)
    }
}

impl From<ItemId> for String {
    fn from(id: ItemId) -> Self {
        id.0
    }
}

impl std::borrow::Borrow<str> for ItemId {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for ItemId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// One item of one gadget: the key under which the host keeps what it
/// knows about an item (its usage history, its place in a view stack).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntryRef {
    pub gadget: GadgetId,
    pub item: ItemId,
}

impl EntryRef {
    pub fn new(gadget: GadgetId, item: ItemId) -> Self {
        Self { gadget, item }
    }
}

impl std::fmt::Display for EntryRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.gadget, self.item)
    }
}

/// Checks the id of a shortcut, a settings page item or a view
/// with the rule of gadget ids, naming `kind` in the refusal.
pub fn validate_entry_id(kind: &str, id: &str) -> Result<(), EntryIdError> {
    if validate_gadget_id(id).is_err() {
        return Err(EntryIdError {
            kind: kind.to_owned(),
            id: id.to_owned(),
        });
    }
    Ok(())
}

pub fn validate_gadget_id(id: &str) -> Result<(), GadgetIdError> {
    if id.is_empty() {
        return Err(GadgetIdError::Empty);
    }
    if id.starts_with('-') || id.ends_with('-') {
        return Err(GadgetIdError::HyphenAtEdge {
            id: id.to_string(),
            suggestion: GadgetIdError::suggest(id),
        });
    }
    if let Some(character) = id
        .chars()
        .find(|c| !c.is_ascii_lowercase() && !c.is_ascii_digit() && *c != '-')
    {
        return Err(GadgetIdError::InvalidCharacter {
            id: id.to_string(),
            character,
            suggestion: GadgetIdError::suggest(id),
        });
    }
    Ok(())
}

// =========================================================
// Gadget Icon
// =========================================================

/// A gadget's own icon, written in the manifest as one string whose prefix
/// names the variant.
#[derive(Debug, Clone)]
pub enum GadgetIcon {
    /// A Heroicon by name (`heroicons:clipboard-document-list`).
    Hero(String),

    /// The characters after `emoji:`, drawn as text.
    Emoji(String),

    /// The path of an image file relative to the gadget root, inside its
    /// archive or directory. It MUST be read via `GadgetSource::read_file`
    /// and is never a filesystem path.
    Asset(String),

    /// An image as a `data:` URL, the whole string.
    Data(String),
}

impl<'de> Deserialize<'de> for GadgetIcon {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        if let Some(name) = raw.strip_prefix("heroicons:") {
            if name.is_empty() {
                return Err(serde::de::Error::custom(
                    "heroicons: prefix requires an icon name",
                ));
            }
            Ok(GadgetIcon::Hero(name.to_string()))
        } else if let Some(emoji) = raw.strip_prefix("emoji:") {
            Ok(GadgetIcon::Emoji(emoji.to_string()))
        } else if raw.starts_with("data:") {
            Ok(GadgetIcon::Data(raw))
        } else {
            Ok(GadgetIcon::Asset(raw))
        }
    }
}

// =========================================================
// Shortcuts
// =========================================================

/// Declaration of a single global keyboard shortcut.
#[derive(Debug, Clone, Deserialize)]
pub struct ShortcutDef {
    /// Human-readable label (e.g., "Open Clipboard History").
    pub label: String,

    /// Default key combination (e.g., "CmdOrCtrl+Shift+V").
    /// The host stores the actual binding — this is only used
    /// as the initial default.
    pub default: String,
}

// =========================================================
// Parsing
// =========================================================

/// The `[gadget]` table of a manifest, read before the rest of it.
#[derive(Deserialize)]
struct Header {
    gadget: GadgetMeta,
}

impl Manifest {
    /// One warning per key of [`Manifest::unknown_keys`], in the words the
    /// host writes to the gadget's console and the SDK's test harness
    /// prints.
    pub fn unknown_key_warnings(&self) -> Vec<String> {
        self.unknown_keys
            .iter()
            .map(|key| {
                format!("Ignored the key `{key}` of manifest.toml: this Torchsnap does not know it")
            })
            .collect()
    }

    /// The warning for a `[storage.sql] max-size` past what this host
    /// allows, in the words the host writes to the gadget's console and the
    /// SDK's test harness prints.
    pub fn max_size_warning(&self) -> Option<String> {
        let asked = self
            .storage
            .as_ref()?
            .sql
            .as_ref()?
            .max_size_past_the_cap()?;
        let cap = crate::storage::MAX_DATABASE_BYTES / (1024 * 1024 * 1024);
        Some(format!(
            "Limited the database to {cap} GiB: manifest.toml asks for up to {asked}"
        ))
    }

    /// Whether the gadget API the manifest declares is the host's.
    pub fn check_gadget_api(&self) -> Result<(), api::ApiMismatch> {
        api::check(&self.gadget.api)
    }

    /// Parse a manifest from TOML source text.
    ///
    /// The `[gadget]` table is judged first. A gadget built for another API
    /// is refused with the version message at `enable` and in the
    /// install review, which tells the user what to do. Its manifest may
    /// use tables, rule kinds or item types this host does not know, so
    /// nothing past the header is read for it: the manifest holds the
    /// `[gadget]` table with its paths checked, and declares nothing else.
    ///
    /// A gadget for this host's API names its search prefixes in code
    /// (`Gadget::PREFIXES`), so a `[gadget] prefixes` key is refused rather
    /// than ignored: the author would otherwise lose the routing without a
    /// word.
    pub fn parse(toml_source: &str) -> Result<Self, ManifestError> {
        // A missing `api` gets its own message, which says how the field
        // is written. The derived error for a missing field would only
        // name it.
        let mut header: toml::Table =
            toml::from_str(toml_source).map_err(|source| ManifestError::NotToml { source })?;
        if header
            .get("gadget")
            .and_then(toml::Value::as_table)
            .is_some_and(|gadget| !gadget.contains_key("api"))
        {
            return Err(ManifestError::MissingApi);
        }
        let Header { gadget } = if drop_platforms_of_another_api(&mut header) {
            header.try_into()
        } else {
            toml::from_str(toml_source)
        }
        .map_err(|source| ManifestError::NotToml { source })?;

        // The comparison with the host's API waits for `enable` and the
        // install review, which can show it. A value that is no
        // `major.minor` fails the load here.
        api::parse(&gadget.api).map_err(|source| ManifestError::InvalidApi { source })?;
        // Judged with the header for every API, like `api`.
        if let Err(source) = semver::Version::parse(&gadget.version) {
            return Err(ManifestError::InvalidVersion {
                found: gadget.version,
                source,
            });
        }
        let header_only = Manifest {
            gadget,
            settings: HashMap::new(),
            shortcuts: HashMap::new(),
            storage: None,
            permissions: None,
            query: QueryDef::default(),
            settings_page: None,
            unknown_keys: Vec::new(),
        };
        if header_only.check_gadget_api().is_err() {
            paths::validate_manifest_paths(&header_only)?;
            return Ok(header_only);
        }

        let raw: toml::Table =
            toml::from_str(toml_source).map_err(|source| ManifestError::NotToml { source })?;
        if raw
            .get("gadget")
            .and_then(toml::Value::as_table)
            .is_some_and(|gadget| gadget.contains_key("prefixes"))
        {
            return Err(ManifestError::PrefixesMoved);
        }
        // Periodic work declared in the manifest would otherwise load with
        // a warning and never run.
        if raw.contains_key("tasks") || raw.contains_key("schedules") {
            return Err(ManifestError::PeriodicWorkMoved);
        }

        let manifest: Manifest =
            toml::from_str(toml_source).map_err(|source| ManifestError::NotToml { source })?;

        for id in manifest.shortcuts.keys() {
            validate_entry_id("shortcut", id)?;
        }

        // Validate and normalize `[permissions]` entries.
        // `validate_permissions` consumes the raw value and returns a
        // normalized copy — origins are stored as `ascii_serialization()`
        // so runtime checks can use plain string equality.
        let manifest = Manifest {
            permissions: manifest
                .permissions
                .map(permissions::validate_permissions)
                .transpose()?,
            ..manifest
        };

        // Every user-supplied path must be gadget-relative and
        // free of traversal. Rejecting at parse time keeps the
        // guarantee load-bearing: no downstream code ever sees
        // an unvalidated path. See the "Gadget Path Guard"
        // comment in `gadget_path.rs` for the rationale.
        paths::validate_manifest_paths(&manifest)?;

        if let Some(max_size) = manifest
            .storage
            .as_ref()
            .and_then(|storage| storage.sql.as_ref())
            .and_then(|sql| sql.max_size.as_ref())
        {
            storage::parse_max_size(max_size)?;
        }

        let settings_page = settings_page::parse_settings_page(
            toml_source,
            &manifest.settings,
            &manifest.shortcuts,
        )?;

        Ok(Manifest {
            settings_page,
            unknown_keys: unknown_keys(&raw),
            ..manifest
        })
    }
}

/// Removes `[gadget] platforms` from the manifest of a gadget for another
/// API when it names a system this host does not know. It is the only key
/// of the table with a fixed set of values, and it would otherwise fail the
/// parse before the version message. Returns whether it was removed.
fn drop_platforms_of_another_api(manifest: &mut toml::Table) -> bool {
    let Some(gadget) = manifest
        .get_mut("gadget")
        .and_then(toml::Value::as_table_mut)
    else {
        return false;
    };
    let another_api = gadget
        .get("api")
        .and_then(toml::Value::as_str)
        .is_some_and(|declared| api::check(declared).is_err());
    let unknown = gadget
        .get("platforms")
        .is_some_and(|platforms| platforms.clone().try_into::<Vec<GadgetPlatform>>().is_err());
    another_api && unknown && gadget.remove("platforms").is_some()
}

/// The keys of the manifest's root that the host reads, as their TOML
/// names. `settings-page` is read by the page parser and the rest by
/// [`Manifest`].
pub(crate) const ROOT_KEYS: [&str; 7] = [
    "gadget",
    "settings",
    "shortcuts",
    "storage",
    "permissions",
    "query",
    "settings-page",
];

/// The keys of `[gadget]` that the host reads, as their TOML names.
pub(crate) const GADGET_KEYS: [&str; 8] = [
    "id",
    "name",
    "description",
    "version",
    "wasm",
    "icon",
    "api",
    "platforms",
];

/// The keys of the manifest's root and of its `[gadget]` table that no
/// field of [`Manifest`] or [`GadgetMeta`] reads, as `key` or
/// `gadget.key`, sorted. The two lists follow the fields' TOML names.
fn unknown_keys(raw: &toml::Table) -> Vec<String> {
    let root = raw
        .keys()
        .filter(|key| !ROOT_KEYS.contains(&key.as_str()))
        .cloned();
    let gadget = raw
        .get("gadget")
        .and_then(toml::Value::as_table)
        .into_iter()
        .flat_map(toml::Table::keys)
        .filter(|key| !GADGET_KEYS.contains(&key.as_str()))
        .map(|key| format!("gadget.{key}"));
    let mut keys: Vec<String> = root.chain(gadget).collect();
    keys.sort();
    keys
}

#[cfg(test)]
mod tests;
