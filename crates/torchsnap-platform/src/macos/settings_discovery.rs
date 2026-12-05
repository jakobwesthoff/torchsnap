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

use crate::{PlatformError, PlatformResult, SettingsDiscovery, SettingsPane, SystemInfo};

/// Directory where macOS installs Settings extension bundles.
const EXTENSIONS_DIR: &str = "/System/Library/ExtensionKit/Extensions";

/// Language that names fall back to, and that stands in for a missing
/// locale.
const FALLBACK_LANGUAGE: &str = "en";

/// Lists the panes found in ExtensionKit's extensions directory. The
/// system's locale picks the language of the names.
pub struct MacSettingsDiscovery {
    system: Arc<dyn SystemInfo>,
    extensions_dir: PathBuf,
}

impl MacSettingsDiscovery {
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

impl SettingsDiscovery for MacSettingsDiscovery {
    fn panes(&self) -> PlatformResult<Vec<SettingsPane>> {
        self.scan()
            .map_err(|source| PlatformError::failed("SettingsDiscovery::panes", source))
    }
}

impl MacSettingsDiscovery {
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
                    log::warn!("skipping settings extension {}: {error:#}", path.display());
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
        url: format!("x-apple.systempreferences:{id}"),
        name: display_name(appex, &info, language),
        id,
        bundle: appex.to_owned(),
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
                    "the loctable {} is unreadable, falling back to the plist names: {error}",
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
mod tests {
    use std::sync::Arc;

    use crate::fake::Fake;

    use super::*;
    use crate::error_summary::{chain, find_source};
    use crate::log_capture::logged_during;

    // =========================================================
    // Fixtures
    //
    // Each test builds a fake extensions directory of `.appex` bundles
    // in a temporary directory.
    // =========================================================

    const WIFI_ID: &str = "com.apple.Wi-Fi-Settings.extension";

    fn pane_info(id: &str, allows_url_scheme: bool) -> plist::Dictionary {
        let mut settings = plist::Dictionary::new();
        settings.insert(
            "allowsXAppleSystemPreferencesURLScheme".into(),
            allows_url_scheme.into(),
        );
        let mut attributes = plist::Dictionary::new();
        attributes.insert(
            "SettingsExtensionAttributes".into(),
            plist::Value::Dictionary(settings),
        );
        let mut info = plist::Dictionary::new();
        info.insert("CFBundleIdentifier".into(), id.into());
        info.insert(
            "EXAppExtensionAttributes".into(),
            plist::Value::Dictionary(attributes),
        );
        info
    }

    fn write_appex(dir: &Path, file_name: &str, info: plist::Dictionary) -> PathBuf {
        let appex = dir.join(file_name);
        let contents = appex.join("Contents");
        std::fs::create_dir_all(&contents).expect("temporary directory is writable");
        plist::to_file_xml(contents.join("Info.plist"), &plist::Value::Dictionary(info))
            .expect("temporary directory is writable");
        appex
    }

    fn write_loctable(appex: &Path, entries: &[(&str, &str)]) {
        let resources = appex.join("Contents/Resources");
        std::fs::create_dir_all(&resources).expect("temporary directory is writable");
        let mut table = plist::Dictionary::new();
        for (language, name) in entries {
            let mut strings = plist::Dictionary::new();
            strings.insert("CFBundleDisplayName".into(), (*name).into());
            table.insert((*language).into(), plist::Value::Dictionary(strings));
        }
        plist::to_file_binary(
            resources.join("InfoPlist.loctable"),
            &plist::Value::Dictionary(table),
        )
        .expect("temporary directory is writable");
    }

    fn discovery(dir: &Path, locale: Option<&str>) -> MacSettingsDiscovery {
        let fake = Fake::new();
        fake.state().locale = locale.map(str::to_owned);
        MacSettingsDiscovery::with_extensions_dir(Arc::new(fake), dir.to_owned())
    }

    fn sorted_names(panes: &[SettingsPane]) -> Vec<&str> {
        let mut names: Vec<&str> = panes.iter().map(|pane| pane.name.as_str()).collect();
        names.sort_unstable();
        names
    }

    // =========================================================
    // Which bundles are panes
    // =========================================================

    #[test]
    fn a_pane_carries_its_id_url_name_and_bundle() {
        let root = tempfile::tempdir().expect("temporary directory can be created");
        let mut info = pane_info(WIFI_ID, true);
        info.insert("CFBundleDisplayName".into(), "Wi-Fi".into());
        let appex = write_appex(root.path(), "Wi-Fi.appex", info);

        let panes = discovery(root.path(), None)
            .panes()
            .expect("the directory exists");

        assert_eq!(
            panes,
            [SettingsPane {
                id: WIFI_ID.to_owned(),
                name: "Wi-Fi".to_owned(),
                url: format!("x-apple.systempreferences:{WIFI_ID}"),
                bundle: appex,
            }]
        );
    }

    #[test]
    fn a_bundle_that_forbids_the_url_scheme_is_no_pane() {
        let root = tempfile::tempdir().expect("temporary directory can be created");
        write_appex(root.path(), "Closed.appex", pane_info("a.closed", false));
        write_appex(root.path(), "Open.appex", pane_info("a.open", true));

        let panes = discovery(root.path(), None).panes().expect("readable");

        assert_eq!(sorted_names(&panes), ["Open"]);
    }

    #[test]
    fn a_bundle_without_the_scheme_attributes_is_no_pane() {
        let root = tempfile::tempdir().expect("temporary directory can be created");
        let mut info = plist::Dictionary::new();
        info.insert("CFBundleIdentifier".into(), "a.plain".into());
        write_appex(root.path(), "Plain.appex", info);

        let panes = discovery(root.path(), None).panes().expect("readable");

        assert!(panes.is_empty());
    }

    #[test]
    fn entries_that_are_no_appex_are_skipped() {
        let root = tempfile::tempdir().expect("temporary directory can be created");
        write_appex(root.path(), "Folder", pane_info("a.folder", true));
        std::fs::write(root.path().join("notes.txt"), "x").expect("writable");

        let panes = discovery(root.path(), None).panes().expect("readable");

        assert!(panes.is_empty());
    }

    #[test]
    fn an_unreadable_bundle_does_not_hide_the_others() {
        let root = tempfile::tempdir().expect("temporary directory can be created");
        std::fs::create_dir_all(root.path().join("Broken.appex")).expect("writable");
        write_appex(root.path(), "Good.appex", pane_info("a.good", true));

        let panes = discovery(root.path(), None).panes().expect("readable");

        assert_eq!(sorted_names(&panes), ["Good"]);
    }

    #[test]
    fn a_pane_without_a_bundle_identifier_is_skipped() {
        let root = tempfile::tempdir().expect("temporary directory can be created");
        let mut info = pane_info("unused", true);
        info.remove("CFBundleIdentifier");
        write_appex(root.path(), "NoId.appex", info);

        let panes = discovery(root.path(), None).panes().expect("readable");

        assert!(panes.is_empty());
    }

    #[test]
    fn a_missing_extensions_directory_is_an_error() {
        let root = tempfile::tempdir().expect("temporary directory can be created");

        let error = discovery(&root.path().join("absent"), None)
            .panes()
            .expect_err("there is no directory to scan");

        assert!(
            chain(&error).contains("read the extensions directory"),
            "message: {}",
            chain(&error)
        );
        assert!(
            find_source::<std::io::Error>(&error).is_some(),
            "the OS error is a source: {}",
            chain(&error)
        );
    }

    #[test]
    fn a_bundle_without_an_identifier_is_skipped_and_logged() {
        let root = tempfile::tempdir().expect("temporary directory can be created");
        let mut info = pane_info(WIFI_ID, true);
        info.remove("CFBundleIdentifier");
        write_appex(root.path(), "NoId.appex", info);

        let records = logged_during(|| {
            let panes = discovery(root.path(), None).panes().expect("readable");
            assert!(panes.is_empty());
        });

        assert_eq!(records.len(), 1, "{records:?}");
        assert!(
            records[0].message.contains("NoId.appex")
                && records[0].message.contains("CFBundleIdentifier"),
            "{}",
            records[0].message
        );
    }

    #[test]
    fn a_bundle_with_an_unreadable_info_plist_is_skipped_and_logged() {
        let root = tempfile::tempdir().expect("temporary directory can be created");
        let appex = root.path().join("Broken.appex");
        std::fs::create_dir_all(appex.join("Contents")).expect("writable");
        std::fs::write(appex.join("Contents/Info.plist"), "not a plist").expect("writable");

        let records = logged_during(|| {
            discovery(root.path(), None).panes().expect("readable");
        });

        assert_eq!(records.len(), 1, "{records:?}");
        assert!(
            records[0].message.contains("Broken.appex")
                && records[0].message.contains("Info.plist"),
            "{}",
            records[0].message
        );
    }

    #[test]
    fn an_unreadable_loctable_falls_back_and_is_logged_at_debug() {
        let root = tempfile::tempdir().expect("temporary directory can be created");
        let mut info = pane_info("a.net", true);
        info.insert("CFBundleName".into(), "Plain".into());
        let appex = write_appex(root.path(), "Net.appex", info);
        let resources = appex.join("Contents/Resources");
        std::fs::create_dir_all(&resources).expect("writable");
        std::fs::write(resources.join("InfoPlist.loctable"), "garbage").expect("writable");

        let records = logged_during(|| {
            let panes = discovery(root.path(), None).panes().expect("readable");
            assert_eq!(sorted_names(&panes), ["Plain"]);
        });

        assert_eq!(records.len(), 1, "{records:?}");
        assert_eq!(records[0].level, log::Level::Debug);
        assert!(
            records[0].message.contains("InfoPlist.loctable"),
            "{}",
            records[0].message
        );
    }

    #[test]
    fn a_bundle_without_a_loctable_logs_nothing() {
        let root = tempfile::tempdir().expect("temporary directory can be created");
        write_appex(root.path(), "Net.appex", pane_info("a.net", true));

        let records = logged_during(|| {
            discovery(root.path(), None).panes().expect("readable");
        });

        assert!(records.is_empty(), "{records:?}");
    }

    // =========================================================
    // Display names
    // =========================================================

    #[test]
    fn the_loctable_name_in_the_users_language_wins() {
        let root = tempfile::tempdir().expect("temporary directory can be created");
        let appex = write_appex(root.path(), "Net.appex", pane_info("a.net", true));
        write_loctable(&appex, &[("en", "Network"), ("de", "Netzwerk")]);

        let panes = discovery(root.path(), Some("de-DE"))
            .panes()
            .expect("readable");

        assert_eq!(sorted_names(&panes), ["Netzwerk"]);
    }

    #[test]
    fn the_loctable_falls_back_to_english() {
        let root = tempfile::tempdir().expect("temporary directory can be created");
        let appex = write_appex(root.path(), "Net.appex", pane_info("a.net", true));
        write_loctable(&appex, &[("en", "Network")]);

        let panes = discovery(root.path(), Some("ja-JP"))
            .panes()
            .expect("readable");

        assert_eq!(sorted_names(&panes), ["Network"]);
    }

    #[test]
    fn no_locale_means_english() {
        let root = tempfile::tempdir().expect("temporary directory can be created");
        let appex = write_appex(root.path(), "Net.appex", pane_info("a.net", true));
        write_loctable(&appex, &[("en", "Network"), ("de", "Netzwerk")]);

        let panes = discovery(root.path(), None).panes().expect("readable");

        assert_eq!(sorted_names(&panes), ["Network"]);
    }

    #[test]
    fn without_a_matching_loctable_entry_the_plist_names_apply() {
        let root = tempfile::tempdir().expect("temporary directory can be created");
        let mut display = pane_info("a.display", true);
        display.insert("CFBundleDisplayName".into(), "Display Name".into());
        display.insert("CFBundleName".into(), "Short".into());
        let with_display = write_appex(root.path(), "Display.appex", display);
        write_loctable(&with_display, &[("fr", "Francais")]);
        let mut short = pane_info("a.short", true);
        short.insert("CFBundleName".into(), "Short Name".into());
        write_appex(root.path(), "Short.appex", short);
        write_appex(root.path(), "File Stem.appex", pane_info("a.stem", true));

        let panes = discovery(root.path(), Some("de"))
            .panes()
            .expect("readable");

        assert_eq!(
            sorted_names(&panes),
            ["Display Name", "File Stem", "Short Name"]
        );
    }

    // =========================================================
    // The user's language
    // =========================================================

    #[test]
    fn the_language_is_the_first_subtag_of_the_locale() {
        assert_eq!(language_of(Some("de-DE")), "de");
        assert_eq!(language_of(Some("zh-Hans-CN")), "zh");
        assert_eq!(language_of(Some("en")), "en");
    }

    #[test]
    fn a_missing_or_empty_locale_is_english() {
        assert_eq!(language_of(None), "en");
        assert_eq!(language_of(Some("")), "en");
    }

    // =========================================================
    // The real system
    // =========================================================

    #[test]
    fn the_live_system_lists_openable_panes() {
        let system = Arc::new(crate::macos::system::MacSystemInfo);

        let panes = MacSettingsDiscovery::new(system)
            .panes()
            .expect("macOS has an ExtensionKit directory");

        assert!(!panes.is_empty(), "no panes found");
        for pane in &panes {
            assert_eq!(pane.url, format!("x-apple.systempreferences:{}", pane.id));
            assert!(!pane.name.is_empty(), "{}", pane.id);
            assert!(pane.bundle.exists(), "{}", pane.bundle.display());
        }
    }
}
