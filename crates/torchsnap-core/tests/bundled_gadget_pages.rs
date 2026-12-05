// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The settings pages of the bundled gadgets that moved off their React
//! panels (ADR 77). Each manifest is parsed the way the host parses it, so a
//! page that the validation rejects fails here, not when the gadget loads.

use std::path::Path;

use torchsnap_core::settings::page::{ActionStyle, Item, SettingsPage};
use torchsnap_core::wasm::manifest::Manifest;

fn page_of(gadget: &str) -> SettingsPage {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../gadgets")
        .join(gadget)
        .join("manifest.toml");
    let source = std::fs::read_to_string(&path).expect("the bundled manifest reads");
    Manifest::parse(&source)
        .unwrap_or_else(|error| panic!("{gadget}: {error:#}"))
        .settings_page
        .unwrap_or_else(|| panic!("{gadget} declares a settings page"))
}

fn items(page: &SettingsPage) -> Vec<&Item> {
    page.sections
        .iter()
        .flat_map(|section| section.items.iter())
        .collect()
}

#[test]
fn the_calculator_page_has_the_controls_of_its_react_panel() {
    let page = page_of("calculator");
    let items = items(&page);

    let toggles: Vec<&str> = items
        .iter()
        .filter_map(|item| match item {
            Item::Toggle { key, .. } => Some(key.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(toggles, ["heuristicEnabled", "historyEnabled"]);

    let Some(Item::Slider {
        key,
        min,
        max,
        format,
        enabled_when,
        ..
    }) = items
        .iter()
        .find(|item| matches!(item, Item::Slider { .. }))
    else {
        panic!("a retention slider");
    };
    assert_eq!((key.as_str(), *min, *max), ("retentionDays", 1.0, 365.0));
    assert_eq!(format.display(365.0), "1 year");
    assert_eq!(enabled_when.len(), 1, "off while the history is off");
    assert_eq!(enabled_when[0].key, "historyEnabled");

    assert!(items.iter().any(|item| matches!(
        item,
        Item::Stats { source, refresh: true, .. } if source == "settings_stats"
    )));
    assert!(items.iter().any(|item| matches!(
        item,
        Item::Action { action, style: ActionStyle::Destructive, confirm: Some(_), button, .. }
            if action == "settings_clear_history" && button.as_deref() == Some("Clear")
    )));
}

#[test]
fn the_bangs_page_has_the_controls_of_its_react_panel() {
    let page = page_of("bangs");
    let items = items(&page);

    assert!(items.iter().any(|item| matches!(
        item,
        Item::Stats { source, refresh: true, .. } if source == "settings_stats"
    )));
    assert!(items.iter().any(|item| matches!(
        item,
        Item::Action { action, confirm: None, button, .. }
            if action == "settings_refresh" && button.as_deref() == Some("Refresh")
    )));
    assert!(items.iter().any(|item| matches!(
        item,
        Item::Note { link: Some(link), .. } if link.url == "https://duckduckgo.com/bangs"
    )));
}
