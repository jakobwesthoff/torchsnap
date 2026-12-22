// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_base::paths::{GadgetPaths, PlatformPaths};
use torchsnap_base::settings::{Durability, FileSettingsStore, GadgetSettings, SettingsStore};
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::caps::PathResolverCap;
use torchsnap_gadget_services::host_api::clipboard::ClipFormat;
use torchsnap_gadget_services::host_api::gadget_contract::Gadget as _;

struct QuietClipboard;

impl ClipboardOrigin for QuietClipboard {
    fn is_sensitive(&self) -> bool {
        false
    }

    fn is_self_written(&self) -> bool {
        false
    }

    fn ownership_marker_type(&self) -> Option<&str> {
        None
    }
}

/// The caps `enable()` reads: the path resolver for the data directory and
/// the settings.
fn caps_in(dir: &std::path::Path) -> Arc<ProvisionedCaps> {
    let paths = GadgetPaths {
        platform: Arc::new(PlatformPaths {
            home: dir.join("home"),
            xdg_config: dir.join("config"),
            xdg_data: dir.join("data"),
        }),
        gadget_data: dir.join("gadget-data"),
        gadget_archive: dir.join("archive"),
    };
    let store: Arc<dyn SettingsStore> = Arc::new(
        FileSettingsStore::open(dir.join("settings.json"), Durability::Synced)
            .expect("a fresh directory holds a settings file"),
    );
    Arc::new(ProvisionedCaps {
        opener: None,
        http: None,
        filesystem: None,
        command: None,
        clipboard: None,
        sql_storage: None,
        website_metadata: None,
        icon_cache: None,
        settings: Some(Arc::new(GadgetSettings::new(
            store,
            &gid("app-torchsnap-clipboard-manager"),
        ))),
        frecency: None,
        path_resolver: Some(Arc::new(PathResolverCap::new(Arc::new(paths)))),
    })
}

fn text_entry(text: &str, minutes_ago: u32) -> SeededEntry {
    SeededEntry {
        display_text: text.to_owned(),
        contents: vec![ClipContent::Text(text.to_owned())],
        minutes_ago,
    }
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

#[test]
fn a_seeded_gadget_enables_without_a_system_clipboard_and_watches_none() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gadget = ClipboardGadget::seeded(
        caps_in(dir.path()),
        QuietClipboard,
        vec![text_entry("first", 1)],
    );

    gadget.enable().expect("a seeded gadget needs no clipboard");

    assert!(!gadget.lifecycle.lock().expect("not poisoned").running);
    gadget.disable();
}

#[test]
fn a_seeded_history_lists_its_entries_newest_first() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gadget = ClipboardGadget::seeded(
        caps_in(dir.path()),
        QuietClipboard,
        vec![
            text_entry("an hour old", 60),
            text_entry("a minute old", 1),
            text_entry("ten minutes old", 10),
        ],
    );
    gadget.enable().expect("enables");

    let listed = gadget
        .state()
        .expect("enabled")
        .search_history(None)
        .expect("the history lists");

    let titles: Vec<&str> = listed
        .iter()
        .map(|entry| entry.display_text.as_str())
        .collect();
    assert_eq!(titles, ["a minute old", "ten minutes old", "an hour old"]);
}

#[test]
fn a_seeded_entry_is_as_old_as_it_says() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gadget = ClipboardGadget::seeded(
        caps_in(dir.path()),
        QuietClipboard,
        vec![text_entry("ten minutes old", 10)],
    );
    gadget.enable().expect("enables");

    let listed = gadget
        .state()
        .expect("enabled")
        .search_history(None)
        .expect("the history lists");

    let age = now() - super::super::view::unix_seconds(&listed[0].captured_at).expect("a stamp");
    assert!((600..=660).contains(&age), "the entry is {age} s old");
}

#[test]
fn a_seeded_entry_keeps_every_format_it_names() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gadget = ClipboardGadget::seeded(
        caps_in(dir.path()),
        QuietClipboard,
        vec![SeededEntry {
            display_text: "let total = 1;".to_owned(),
            contents: vec![
                ClipContent::Text("let total = 1;".to_owned()),
                ClipContent::Html("<code>let total = 1;</code>".to_owned()),
            ],
            minutes_ago: 3,
        }],
    );
    gadget.enable().expect("enables");
    let state = gadget.state().expect("enabled");
    let id = state.search_history(None).expect("lists")[0].id.clone();

    let entry = state
        .load_full_entry(&id)
        .expect("loads")
        .expect("the entry exists");

    assert_eq!(entry.primary_format, ClipFormat::Html);
    assert_eq!(entry.formats.len(), 2);
    assert!(entry.formats.contains_key(&ClipFormat::Text));
}

#[test]
fn a_seeded_gadget_without_entries_has_an_empty_history() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gadget = ClipboardGadget::seeded(caps_in(dir.path()), QuietClipboard, Vec::new());
    gadget.enable().expect("enables");

    let listed = gadget
        .state()
        .expect("enabled")
        .search_history(None)
        .expect("lists");

    assert!(listed.is_empty());
}
