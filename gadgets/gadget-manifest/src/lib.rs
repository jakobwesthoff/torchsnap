// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The rules of a gadget's `manifest.toml`, shared by the host
//! (`torchsnap-core`) and the test harness of the gadget SDK's `testing`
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

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

pub mod api;
pub mod chain;
pub mod gadget_path;
pub mod page;
pub mod page_error;
pub mod vars;

mod error;
pub use error::{
    ConstraintSite, EntryIdError, GadgetIdError, ManifestError, ManifestPath, PermissionError,
    ValueSpot,
};

pub mod permissions;
pub use permissions::{ArgvConstraint, CommandPermissionDef, PermissionsDef};

pub mod schedules;
pub use schedules::ScheduleDef;

pub mod storage;
pub use storage::StorageDef;

mod paths;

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
// Serde naming conventions:
//
// This struct tree serves two formats:
// - `deserialize` = TOML input (manifest.toml, kebab-case keys)
// - `serialize`   = JSON output (camelCase keys)
//
// Example: `launcher-bundle` in TOML ↔ `launcherBundle` in JSON.
//
// Fields that need different names in each direction use dual
// rename attributes:
//   `#[serde(rename(deserialize = "kebab-case", serialize = "camelCase"))]`
//
// Types with custom serde impls (`GadgetId`, `GadgetIcon`) handle
// their own format: `GadgetId` serializes as a plain string,
// `GadgetIcon` serializes back to the `"heroicons:<name>"` or
// bare path format matching the TOML input.
// =========================================================

#[derive(Debug, Clone, Deserialize, Serialize)]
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

    /// Scheduled background work. Each `[schedules.<id>]` table holds a
    /// 5-field POSIX cron expression under `cron`. The host's per-gadget
    /// scheduler walks the schedules, sleeps until the earliest next fire,
    /// and sends the due schedule's id as the `scheduled` event of the WIT
    /// `gadget-events.update` export.
    #[serde(default)]
    pub schedules: BTreeMap<String, ScheduleDef>,

    /// Host capability permissions. Gadgets opt into `opener`,
    /// `http`, and `command` by declaring the relevant sub-tables
    /// or `[[permissions.command]]` arrays. Omitting `[permissions]`
    /// entirely means no capability is available (deny by default).
    pub permissions: Option<PermissionsDef>,

    /// The gadget's settings page from `[settings-page]` (ADR 77),
    /// checked against `[settings]` and `[shortcuts]` by `parse`.
    /// Read only by the Rust host, so it is left out of the JSON.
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

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct GadgetMeta {
    /// Stable identifier. Lowercase alphanumeric and hyphens
    /// only (e.g., `"clipboard-manager"`). Used as the key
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
    /// Two formats are supported:
    /// - `"heroicons:<name>"` — resolved to a HeroIcon component
    /// - Any other string — treated as a path to a WebP image
    ///   within the gadget archive/directory
    pub icon: GadgetIcon,

    /// The gadget API the component was built for, as `major.minor` of
    /// the WIT package (e.g., `"0.5"`). The host compares it with its own
    /// when it enables the gadget and when it reviews an install, and
    /// names the mismatch. `just build-gadget` writes it. Omit it and a
    /// component for another API fails with a linker message instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api: Option<String>,

    /// The UI level the gadget was built for. The host refuses a level
    /// above its own. `just build-gadget` writes it; absent means the
    /// gadget makes no claim.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<i64>,
}

// =========================================================
// Gadget ID (validated newtype)
// =========================================================

/// A validated gadget identifier. Lowercase ASCII alphanumeric
/// characters and hyphens only, must not be empty, must not
/// start or end with a hyphen.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GadgetId(String);

impl GadgetId {
    pub fn as_str(&self) -> &str {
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
        validate_gadget_id(&raw).map_err(serde::de::Error::custom)?;
        Ok(GadgetId(raw))
    }
}

/// Checks the id of a schedule, a shortcut, a settings page item or a view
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

/// Either a HeroIcon reference or a path to an image file
/// within the gadget source (archive or directory).
///
/// The image variant stores a path relative to the gadget
/// root — it is not a filesystem path. At load time the host
/// reads the image bytes via `GadgetSource::read_file`.
#[derive(Debug, Clone)]
pub enum GadgetIcon {
    /// A HeroIcon name (e.g., `"clipboard-document-list"`).
    HeroIcon(String),

    /// A relative path to a WebP image within the gadget
    /// source (e.g., `"assets/icon.webp"`). MUST be read via
    /// `GadgetSource::read_file` — this is never a filesystem
    /// path.
    Asset(String),
}

impl Serialize for GadgetIcon {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match self {
            GadgetIcon::HeroIcon(name) => serializer.serialize_str(&format!("heroicons:{name}")),
            GadgetIcon::Asset(path) => serializer.serialize_str(path),
        }
    }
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
            Ok(GadgetIcon::HeroIcon(name.to_string()))
        } else {
            Ok(GadgetIcon::Asset(raw))
        }
    }
}

// =========================================================
// Shortcuts
// =========================================================

/// Declaration of a single global keyboard shortcut.
#[derive(Debug, Clone, Deserialize, Serialize)]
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
                format!("manifest.toml has the key `{key}`, which this Torchsnap does not know and ignores")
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
            "manifest.toml asks for a database of up to {asked}, which this Torchsnap holds to \
             {cap} GiB"
        ))
    }

    /// Whether the gadget API the manifest declares is the host's.
    ///
    /// The `api` is judged first, then the `level`.
    pub fn check_gadget_api(&self) -> Result<(), api::ApiMismatch> {
        api::check(self.gadget.api.as_deref())?;
        // `parse` rejected a level below 1 and one beyond `u32`.
        api::check_level(
            self.gadget
                .level
                .and_then(|level| u32::try_from(level).ok()),
        )
    }

    /// Parse a manifest from TOML source text.
    ///
    /// The `[gadget]` table is judged first. A gadget built for another API
    /// or level is refused with the version message at `enable` and in the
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
        let Header { gadget } =
            toml::from_str(toml_source).map_err(|source| ManifestError::NotToml { source })?;

        // The comparison with the host's API waits for `enable` and the
        // install review, which can show it. A value that is no
        // `major.minor` fails the load here.
        if let Some(api) = &gadget.api {
            api::parse(api).map_err(|source| ManifestError::InvalidApi { source })?;
        }
        if let Some(level) = gadget.level
            && !(1..=i64::from(u32::MAX)).contains(&level)
        {
            return Err(ManifestError::InvalidLevel { found: level });
        }
        // Judged with the header for every API, like `api` and `level`.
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
            schedules: BTreeMap::new(),
            permissions: None,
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
        // Scheduled work that moved to `[schedules.<id>]` would otherwise
        // load with a warning and never run.
        if raw.contains_key("tasks") {
            return Err(ManifestError::TasksMoved);
        }

        let manifest: Manifest =
            toml::from_str(toml_source).map_err(|source| ManifestError::NotToml { source })?;

        // Validate the schedules early so a malformed cron expression or
        // id fails gadget load instead of waiting for the scheduler to
        // crash at runtime.
        schedules::validate_schedules(&manifest.schedules)?;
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

/// The keys of the manifest's root that the host reads, as their TOML
/// names. `settings-page` is read by the page parser and the rest by
/// [`Manifest`].
pub(crate) const ROOT_KEYS: [&str; 7] = [
    "gadget",
    "settings",
    "shortcuts",
    "storage",
    "schedules",
    "permissions",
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
    "level",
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
mod tests {
    use super::*;
    use crate::test_helpers::minimal;

    fn with_version(version: &str, extra: &str) -> String {
        minimal(extra).replace("version = \"0.1.0\"", &format!("version = \"{version}\""))
    }

    fn version_refusal(version: &str) -> String {
        format!("invalid `gadget.version`: `{version}` is not a semantic version such as `1.2.0`")
    }

    #[test]
    fn a_semantic_version_parses() {
        for version in [
            "0.1.0",
            "1.2.3",
            "1.0.0-beta.1",
            "1.0.0+build.5",
            "10.20.30",
        ] {
            let manifest = Manifest::parse(&with_version(version, "")).expect(version);
            assert_eq!(manifest.gadget.version, version);
        }
    }

    /// Each version is refused on its own, with the version in the text.
    #[test]
    fn a_version_that_is_no_semantic_version_refuses_the_manifest() {
        let accepted: Vec<String> = ["latest", "1.0", "v1.0.0", "1", "", "1.0.0.0", "01.0.0"]
            .into_iter()
            .filter_map(
                |version| match Manifest::parse(&with_version(version, "")) {
                    Ok(_) => Some(format!("{version:?}: parses")),
                    Err(error) if error.to_string() == version_refusal(version) => None,
                    Err(error) => Some(format!("{version:?}: {error}")),
                },
            )
            .collect();
        assert!(accepted.is_empty(), "{accepted:#?}");
    }

    /// The version is judged with the header, so a gadget for another API
    /// gets the same refusal.
    #[test]
    fn a_gadget_for_another_api_with_a_bad_version_is_refused() {
        let error = Manifest::parse(&with_version("latest", "api = \"0.2\""))
            .expect_err("the version is checked for every API");
        assert_eq!(error.to_string(), version_refusal("latest"));
    }

    // ----- unknown keys ------------------------------------------------

    #[test]
    fn unknown_keys_of_the_root_and_the_gadget_table_are_listed() {
        let manifest = Manifest::parse(&minimal(
            "author = \"Jane\"\nprefixs = [\"!\"]\n[frontend]\nlauncher-bundle = \"x.js\"\n[permission]\nclipboard = true",
        ))
        .expect("unknown keys are no reason to refuse");
        assert_eq!(
            manifest.unknown_keys,
            ["frontend", "gadget.author", "gadget.prefixs", "permission"]
        );
        assert_eq!(
            manifest.unknown_key_warnings()[0],
            "manifest.toml has the key `frontend`, which this Torchsnap does not know and ignores"
        );
    }

    /// A manifest that uses every table and every `[gadget]` key this host
    /// reads has no unknown key.
    #[test]
    fn every_key_the_host_reads_is_known() {
        let manifest = Manifest::parse(&minimal(&format!(
            "api = \"{}\"\nlevel = 1\n\
             [settings]\nflag = true\n\
             [shortcuts]\nopen = {{ label = \"Open\", default = \"CmdOrCtrl+O\" }}\n\
             [storage.sql]\nmigrations = []\n\
             [schedules.a]\ncron = \"* * * * *\"\n\
             [permissions]\napp-icons = true\n\
             [[settings-page.section]]\ntitle = \"Main\"\n\
             [[settings-page.section.item]]\ntype = \"toggle\"\nkey = \"flag\"\nlabel = \"Flag\"",
            api::GADGET_PACKAGE_API.track()
        )))
        .expect("the manifest parses");
        assert!(
            manifest.unknown_keys.is_empty(),
            "{:?}",
            manifest.unknown_keys
        );
    }

    /// Only the root and `[gadget]` are looked at; a key the host does not
    /// read inside another table is ignored without a word.
    #[test]
    fn keys_inside_other_tables_are_not_listed() {
        let manifest = Manifest::parse(&minimal(
            "[storage]\nkv = true\n\
             [schedules.a]\ncron = \"* * * * *\"\n\
             [shortcuts]\nopen = { label = \"Open\", default = \"CmdOrCtrl+O\", hint = \"x\" }",
        ))
        .expect("the manifest parses");
        assert!(
            manifest.unknown_keys.is_empty(),
            "{:?}",
            manifest.unknown_keys
        );
    }

    /// The manifest of a gadget for another API is read no further than
    /// its header, so none of its keys is judged.
    #[test]
    fn a_gadget_for_another_api_lists_no_unknown_key() {
        let manifest = Manifest::parse(&minimal(
            "api = \"0.2\"\nauthor = \"Jane\"\n[frontend]\nx = 1",
        ))
        .expect("the header parses");
        assert!(
            manifest.unknown_keys.is_empty(),
            "{:?}",
            manifest.unknown_keys
        );
    }

    // ----- gadget ids ----------------------------------------------------

    /// A refused id names the id the author most likely meant: accents and
    /// ligatures folded to plain letters, lowercase, every other character a
    /// hyphen, no hyphen at either end. Each case is checked on its own.
    #[test]
    fn a_refused_id_names_the_id_it_most_likely_meant() {
        let allowed = "only lowercase letters, digits and hyphens are allowed";
        let wrong: Vec<String> = [
            (
                "app.calc",
                format!("gadget id `app.calc` contains invalid character `.`: {allowed}, use `app-calc`"),
            ),
            (
                "Upper",
                format!("gadget id `Upper` contains invalid character `U`: {allowed}, use `upper`"),
            ),
            (
                "my_gadget",
                format!("gadget id `my_gadget` contains invalid character `_`: {allowed}, use `my-gadget`"),
            ),
            (
                "app..calc",
                format!("gadget id `app..calc` contains invalid character `.`: {allowed}, use `app--calc`"),
            ),
            (
                "pl\u{fc}gin",
                format!("gadget id `pl\u{fc}gin` contains invalid character `\u{fc}`: {allowed}, use `plugin`"),
            ),
            (
                "Caf\u{e9}",
                format!("gadget id `Caf\u{e9}` contains invalid character `C`: {allowed}, use `cafe`"),
            ),
            (
                "\u{fb01}le",
                format!("gadget id `\u{fb01}le` contains invalid character `\u{fb01}`: {allowed}, use `file`"),
            ),
            (
                "Weather.",
                format!("gadget id `Weather.` contains invalid character `W`: {allowed}, use `weather`"),
            ),
            (
                "-leading",
                "gadget id `-leading` must not start or end with a hyphen, use `leading`".to_owned(),
            ),
            (
                "trailing-",
                "gadget id `trailing-` must not start or end with a hyphen, use `trailing`".to_owned(),
            ),
            (
                "-",
                "gadget id `-` must not start or end with a hyphen".to_owned(),
            ),
            (
                "__",
                format!("gadget id `__` contains invalid character `_`: {allowed}"),
            ),
        ]
        .into_iter()
        .filter_map(|(id, text)| match validate_gadget_id(id) {
            Ok(()) => Some(format!("{id:?}: accepted")),
            Err(error) if error.to_string() == text => None,
            Err(error) => Some(format!("{id:?}: {error}")),
        })
        .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn two_hyphens_in_a_row_are_allowed() {
        validate_gadget_id("app--calc").expect("`--` is allowed");
    }

    #[test]
    fn a_manifest_with_a_refused_id_names_the_id_it_most_likely_meant() {
        let error = Manifest::parse(&minimal("").replace("test-gadget", "app.calc"))
            .expect_err("the id has a dot");
        let text = crate::chain::Chain(&error).to_string();
        assert!(text.contains(", use `app-calc`"), "{text}");
    }
}
