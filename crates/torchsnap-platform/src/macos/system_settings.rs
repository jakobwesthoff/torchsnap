// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Panes of the system settings app.
//!
//! macOS installs each pane as an ExtensionKit `.appex` bundle. A bundle
//! is a pane the launcher can open when its `Info.plist` declares
//! `allowsXAppleSystemPreferencesURLScheme`: the bundle identifier then
//! completes the `x-apple.systempreferences:` URL. The bundle's
//! `InfoPlist.loctable` holds the localized display names.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context as _;

use super::opener::{open_commands, run_open};
use crate::{OpenLimit, PlatformError, PlatformResult, SettingsPane, SystemInfo, SystemSettings};

/// Directory where macOS installs Settings extension bundles.
const EXTENSIONS_DIR: &str = "/System/Library/ExtensionKit/Extensions";

/// Language that names fall back to, and that stands in for a missing
/// locale.
const FALLBACK_LANGUAGE: &str = "en";

/// Lists the panes found in ExtensionKit's extensions directory. The
/// system's locale picks the language of the names.
pub struct MacSystemSettings {
    system: Arc<dyn SystemInfo>,
    extensions_dir: PathBuf,
}

impl MacSystemSettings {
    pub fn new(system: Arc<dyn SystemInfo>) -> Self {
        Self::with_extensions_dir(system, PathBuf::from(EXTENSIONS_DIR))
    }

    /// Scans `extensions_dir` instead of the system's, so tests can
    /// supply their own bundles.
    pub fn with_extensions_dir(system: Arc<dyn SystemInfo>, extensions_dir: PathBuf) -> Self {
        Self {
            system,
            extensions_dir,
        }
    }
}

impl SystemSettings for MacSystemSettings {
    fn panes(&self) -> PlatformResult<Vec<SettingsPane>> {
        self.scan()
            .map_err(|source| PlatformError::failed("SystemSettings::panes", source))
    }

    /// Opens the pane's URL through open(1). Every listed pane allows
    /// the URL scheme, and System Settings itself answers an id it does
    /// not know.
    fn open(&self, pane: &SettingsPane, limit: &OpenLimit) -> PlatformResult<()> {
        run_open(
            "SystemSettings::open",
            open_commands(pane_url(&pane.id)),
            limit,
        )
    }
}

/// The URL that shows the pane `pane_id`.
fn pane_url(pane_id: &str) -> String {
    format!("x-apple.systempreferences:{pane_id}")
}

impl MacSystemSettings {
    fn scan(&self) -> anyhow::Result<Vec<SettingsPane>> {
        let entries = fs::read_dir(&self.extensions_dir).with_context(|| {
            format!(
                "read the extensions directory {}",
                self.extensions_dir.display()
            )
        })?;
        let language = language_of(self.system.locale().as_deref());

        let mut panes = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path
                .extension()
                .is_none_or(|extension| extension != "appex")
            {
                continue;
            }

            match try_discover_pane(&path, &language) {
                Ok(Some(pane)) => panes.push(pane),
                Ok(None) => {}
                // One broken extension must not hide the other panes.
                Err(error) => {
                    log::warn!(path:% = path.display(), reason:% = format_args!("{error:#}"); "Skipped the settings extension {}: {error:#}", path.display());
                }
            }
        }
        Ok(panes)
    }
}

/// The language subtag of a BCP 47 locale such as `de-DE`, which is what
/// a loctable is keyed by.
fn language_of(locale: Option<&str>) -> String {
    locale
        .and_then(|tag| tag.split('-').next())
        .filter(|language| !language.is_empty())
        .unwrap_or(FALLBACK_LANGUAGE)
        .to_owned()
}

/// Builds the pane of an `.appex` bundle. `Ok(None)` is a bundle that is
/// no pane the launcher can open, because it does not allow the URL
/// scheme.
fn try_discover_pane(appex: &Path, language: &str) -> anyhow::Result<Option<SettingsPane>> {
    let info: plist::Dictionary = plist::from_file(appex.join("Contents/Info.plist"))
        .with_context(|| format!("read the Info.plist of {}", appex.display()))?;

    let allows_url_scheme = info
        .get("EXAppExtensionAttributes")
        .and_then(|v| v.as_dictionary())
        .and_then(|d| d.get("SettingsExtensionAttributes"))
        .and_then(|v| v.as_dictionary())
        .and_then(|d| d.get("allowsXAppleSystemPreferencesURLScheme"))
        .and_then(|v| v.as_boolean())
        .unwrap_or(false);
    if !allows_url_scheme {
        return Ok(None);
    }

    let id = info
        .get("CFBundleIdentifier")
        .and_then(|v| v.as_string())
        .map(String::from)
        .ok_or_else(|| anyhow::anyhow!("missing CFBundleIdentifier"))?;

    Ok(Some(SettingsPane {
        name: display_name(appex, &info, language),
        id,
        keywords: Vec::new(),
        icon_source: appex.to_owned(),
    }))
}

// =========================================================
// Display names
// =========================================================

/// The name to show for a pane. The loctable knows the user's language;
/// when it has no entry for it, English, then the plain `Info.plist`
/// names, then the file name stand in.
fn display_name(appex: &Path, info: &plist::Dictionary, language: &str) -> String {
    let loctable_path = appex.join("Contents/Resources/InfoPlist.loctable");
    if let Some(name) = loctable_name(&loctable_path, language) {
        return name;
    }

    ["CFBundleDisplayName", "CFBundleName"]
        .iter()
        .find_map(|key| info.get(key).and_then(|v| v.as_string()))
        .map(String::from)
        .unwrap_or_else(|| {
            appex
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_else(|| appex.display().to_string())
        })
}

/// `CFBundleDisplayName` from a binary-plist loctable, in `language` or
/// else in English.
fn loctable_name(loctable_path: &Path, language: &str) -> Option<String> {
    let loctable: plist::Dictionary = match plist::from_file(loctable_path) {
        Ok(loctable) => loctable,
        // Most panes ship no loctable, which is no failure. One that
        // exists and does not parse is worth a trace.
        Err(error) => {
            if loctable_path.exists() {
                log::debug!(
                    path:% = loctable_path.display(), reason:% = error; "Could not read the loctable {}, so used the plist names: {error}",
                    loctable_path.display()
                );
            }
            return None;
        }
    };
    let in_language = |lang: &str| {
        loctable
            .get(lang)
            .and_then(|v| v.as_dictionary())
            .and_then(|d| d.get("CFBundleDisplayName"))
            .and_then(|v| v.as_string())
            .map(String::from)
    };

    in_language(language).or_else(|| in_language(FALLBACK_LANGUAGE))
}

#[cfg(test)]
#[path = "system_settings_tests.rs"]
mod tests;
