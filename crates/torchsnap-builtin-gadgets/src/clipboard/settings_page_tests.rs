// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::HashMap;

use serde_json::json;

use super::*;
use torchsnap_base::settings::page::{ActionStyle, GadgetNamespace, Item};

fn items(page: &SettingsPage) -> Vec<&Item> {
    page.sections
        .iter()
        .flat_map(|section| section.items.iter())
        .collect()
}

#[test]
fn the_page_passes_the_validation_manifest_pages_pass() {
    let defaults = HashMap::from([
        ("retention_days".to_owned(), json!(30)),
        ("bring_to_front_on_paste".to_owned(), json!(true)),
    ]);
    let namespace = GadgetNamespace::new(defaults, ["open-clipboard".to_owned()]);
    page().validate(&namespace).expect("the page is valid");
}

#[test]
fn the_page_has_the_controls_of_the_react_panel() {
    let page = page();
    let items = items(&page);

    assert!(items.iter().any(|item| matches!(
        item,
        Item::Shortcut { key, .. } if key == "shortcut.open-clipboard"
    )));
    assert!(items.iter().any(|item| matches!(
        item,
        Item::Toggle { key, .. } if key == "bring_to_front_on_paste"
    )));
    let Some(Item::Slider {
        key,
        min,
        max,
        integer,
        format,
        ..
    }) = items
        .iter()
        .find(|item| matches!(item, Item::Slider { .. }))
    else {
        panic!("a retention slider");
    };
    assert_eq!((key.as_str(), *min, *max), ("retention_days", 1.0, 365.0));
    assert!(*integer, "the gadget reads the days as an integer");
    assert_eq!(format.display(365.0), "1 year");
    assert_eq!(format.display(30.0), "30 days");
    assert!(items.iter().any(|item| matches!(
        item,
        Item::Stats { source, refresh: true, .. } if source == "stats"
    )));
    assert!(items.iter().any(|item| matches!(
        item,
        Item::Action { action, style: ActionStyle::Destructive, confirm: Some(_), button, .. }
            if action == "clear-history" && button.as_deref() == Some("Clear")
    )));
}

fn stats(formats: &[(&str, u64)], bytes: u64) -> ClipboardStats {
    ClipboardStats {
        total_entries: formats.iter().map(|(_, count)| count).sum(),
        entries_by_format: formats
            .iter()
            .map(|(format, count)| ((*format).to_owned(), *count))
            .collect(),
        total_size_bytes: bytes,
    }
}

fn rows(facts: Vec<Fact>) -> Vec<(String, String)> {
    facts
        .into_iter()
        .map(|fact| match fact.value {
            FactValue::Text(value) => (fact.label.into_string(), value.into_string()),
            FactValue::Time { .. } => panic!("the clipboard's facts are texts"),
        })
        .collect()
}

fn row(label: &str, value: &str) -> (String, String) {
    (label.to_owned(), value.to_owned())
}

#[test]
fn stats_list_the_total_then_the_formats_by_count_then_the_storage() {
    let reply = stats_facts(&stats(
        &[("text", 5), ("image", 7), ("files", 1)],
        3 * 1024 * 1024,
    ));
    assert_eq!(
        rows(reply),
        [
            row("Total entries", "13"),
            row("Images", "7"),
            row("Text", "5"),
            row("Files", "1"),
            row("Storage used", "3.0 MB"),
        ]
    );
}

#[test]
fn formats_of_equal_count_keep_a_fixed_order() {
    let reply = stats_facts(&stats(&[("rtf", 2), ("html", 2)], 0));
    let labels: Vec<String> = rows(reply).into_iter().map(|(label, _)| label).collect();
    assert_eq!(
        labels,
        ["Total entries", "HTML", "Rich Text", "Storage used"]
    );
}

#[test]
fn an_unknown_format_is_capitalized() {
    let reply = stats_facts(&stats(&[("webarchive", 1)], 0));
    assert_eq!(rows(reply)[1], row("Webarchive", "1"));
}

#[test]
fn sizes_scale_from_bytes_to_gigabytes() {
    let storage = |bytes| {
        rows(stats_facts(&stats(&[], bytes)))
            .pop()
            .expect("a storage row")
            .1
    };
    assert_eq!(storage(512), "512 B");
    assert_eq!(storage(1536), "1.5 KB");
    assert_eq!(storage(5 * 1024 * 1024 * 1024), "5.0 GB");
}

#[test]
fn the_statistics_block_is_the_facts_of_the_stats_at_the_stats_text_size() {
    use torchsnap_ui_kit::components::{Facts, STATS_TEXT_SIZE, facts};

    let formats = [("text", 5), ("image", 7), ("files", 1)];
    let block = statistics_block(13, &formats, 3 * 1024 * 1024);

    let expected = facts::<String>(Facts {
        size: STATS_TEXT_SIZE,
        ..Facts::new(stats_facts(&stats(&formats, 3 * 1024 * 1024)))
    });
    assert_eq!(block, expected);
}

#[test]
fn the_statistics_block_counts_the_total_it_is_given() {
    use torchsnap_ui_kit::components::{Facts, STATS_TEXT_SIZE, facts};

    // The total is the history's own count, not the sum of the formats
    // listed: a format the caller leaves out still counts in it.
    let block = statistics_block(40, &[("text", 5)], 0);

    let listed = ClipboardStats {
        total_entries: 40,
        entries_by_format: HashMap::from([("text".to_owned(), 5)]),
        total_size_bytes: 0,
    };
    let expected = facts::<String>(Facts {
        size: STATS_TEXT_SIZE,
        ..Facts::new(stats_facts(&listed))
    });
    assert_eq!(block, expected);
}

#[test]
fn the_declared_page_is_the_page_the_gadget_hands_the_host() {
    assert_eq!(declared_page(), page());
}
