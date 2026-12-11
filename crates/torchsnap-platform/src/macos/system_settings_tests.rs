// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Arc;

use crate::fake::Fake;

use super::*;
use crate::error_summary::{chain, find_source};
use torchsnap_test_support::log_capture::capture;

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

fn discovery(dir: &Path, locale: Option<&str>) -> MacSystemSettings {
    let fake = Fake::new();
    fake.state().locale = locale.map(str::to_owned);
    MacSystemSettings::with_extensions_dir(Arc::new(fake), dir.to_owned())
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
fn a_pane_carries_its_id_name_and_bundle() {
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
            keywords: Vec::new(),
            icon_source: appex,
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

    let records = capture(|| {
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

    let records = capture(|| {
        discovery(root.path(), None).panes().expect("readable");
    });

    assert_eq!(records.len(), 1, "{records:?}");
    assert!(
        records[0].message.contains("Broken.appex") && records[0].message.contains("Info.plist"),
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

    let records = capture(|| {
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

    let records = capture(|| {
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

    let panes = MacSystemSettings::new(system)
        .panes()
        .expect("macOS has an ExtensionKit directory");

    assert!(!panes.is_empty(), "no panes found");
    for pane in &panes {
        assert!(!pane.name.is_empty(), "{}", pane.id);
        assert!(pane.icon_source.exists(), "{}", pane.icon_source.display());
    }
}

#[test]
fn a_pane_opens_at_its_system_preferences_url() {
    assert_eq!(
        pane_url(WIFI_ID),
        format!("x-apple.systempreferences:{WIFI_ID}")
    );
}
