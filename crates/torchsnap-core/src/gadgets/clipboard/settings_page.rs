// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The clipboard manager's settings page (ADR 77) and the rows its
//! statistics block shows.

use serde_json::json;

use super::schema::ClipboardStats;
use crate::settings::page::{
    ActionStyle, Item, SHORTCUT_KEY_PREFIX, Section, SettingsPage, ValueFormat,
};

/// The page the React panel showed: the shortcut, the paste behaviour,
/// retention, statistics and clearing the history. The host greys it
/// while the gadget is off.
pub(super) fn page() -> SettingsPage {
    SettingsPage {
        sections: vec![
            Section {
                title: None,
                items: vec![Item::Shortcut {
                    key: format!("{SHORTCUT_KEY_PREFIX}open-clipboard"),
                    label: "Open Clipboard History".to_owned(),
                    description: None,
                }],
            },
            Section {
                title: None,
                items: vec![Item::Toggle {
                    key: "bringToFrontOnPaste".to_owned(),
                    label: "Bring to front on paste".to_owned(),
                    description: Some(
                        "Move pasted entries to the top of the history list".to_owned(),
                    ),
                    enabled_when: Vec::new(),
                }],
            },
            Section {
                title: Some("Retention".to_owned()),
                items: vec![Item::Slider {
                    key: "retentionDays".to_owned(),
                    label: "Keep entries for".to_owned(),
                    description: None,
                    min: 1.0,
                    max: 365.0,
                    step: 1.0,
                    integer: true,
                    format: ValueFormat {
                        unit: Some("day".to_owned()),
                        plural: Some("days".to_owned()),
                        labels: [("365".to_owned(), "1 year".to_owned())].into(),
                    },
                    enabled_when: Vec::new(),
                }],
            },
            Section {
                title: Some("Statistics".to_owned()),
                items: vec![Item::Stats {
                    label: None,
                    source: "settings_stats".to_owned(),
                    refresh: true,
                }],
            },
            Section {
                title: None,
                items: vec![Item::Action {
                    label: "Clear history".to_owned(),
                    description: Some("Permanently delete all clipboard entries".to_owned()),
                    action: "settings_clear_history".to_owned(),
                    style: ActionStyle::Destructive,
                    button: Some("Clear".to_owned()),
                    confirm: Some("Delete all clipboard entries?".to_owned()),
                    enabled_when: Vec::new(),
                }],
            },
        ],
    }
}

/// The rows of the statistics block: the total, the formats from the
/// most to the least used, then the storage. Formats with the same
/// count are ordered by name so the block does not reshuffle.
pub(super) fn stats_reply(stats: &ClipboardStats) -> serde_json::Value {
    let mut formats: Vec<(&String, &u64)> = stats.entries_by_format.iter().collect();
    formats.sort_by(|(name_a, count_a), (name_b, count_b)| {
        count_b.cmp(count_a).then_with(|| name_a.cmp(name_b))
    });

    let mut rows = vec![json!({
        "label": "Total entries",
        "value": stats.total_entries.to_string(),
    })];
    rows.extend(formats.into_iter().map(
        |(format, count)| json!({ "label": format_label(format), "value": count.to_string() }),
    ));
    rows.push(json!({
        "label": "Storage used",
        "value": byte_size(stats.total_size_bytes),
    }));
    json!({ "rows": rows })
}

fn format_label(format: &str) -> String {
    match format {
        "text" => "Text".to_owned(),
        "image" => "Images".to_owned(),
        "files" => "Files".to_owned(),
        "html" => "HTML".to_owned(),
        "rtf" => "Rich Text".to_owned(),
        other => {
            let mut chars = other.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        }
    }
}

fn byte_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let size = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if size < KB * KB {
        format!("{:.1} KB", size / KB)
    } else if size < KB * KB * KB {
        format!("{:.1} MB", size / (KB * KB))
    } else {
        format!("{:.1} GB", size / (KB * KB * KB))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use serde_json::json;

    use super::*;
    use crate::settings::page::{ActionStyle, GadgetNamespace, Item};

    fn items(page: &SettingsPage) -> Vec<&Item> {
        page.sections
            .iter()
            .flat_map(|section| section.items.iter())
            .collect()
    }

    #[test]
    fn the_page_passes_the_validation_manifest_pages_pass() {
        let defaults = HashMap::from([
            ("retentionDays".to_owned(), json!(30)),
            ("bringToFrontOnPaste".to_owned(), json!(true)),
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
            Item::Toggle { key, .. } if key == "bringToFrontOnPaste"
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
        assert_eq!((key.as_str(), *min, *max), ("retentionDays", 1.0, 365.0));
        assert!(*integer, "the gadget reads the days as an integer");
        assert_eq!(format.display(365.0), "1 year");
        assert_eq!(format.display(30.0), "30 days");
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

    fn rows(reply: serde_json::Value) -> Vec<(String, String)> {
        reply["rows"]
            .as_array()
            .expect("rows is a list")
            .iter()
            .map(|row| {
                (
                    row["label"].as_str().expect("label").to_owned(),
                    row["value"].as_str().expect("value").to_owned(),
                )
            })
            .collect()
    }

    fn row(label: &str, value: &str) -> (String, String) {
        (label.to_owned(), value.to_owned())
    }

    #[test]
    fn stats_list_the_total_then_the_formats_by_count_then_the_storage() {
        let reply = stats_reply(&stats(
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
        let reply = stats_reply(&stats(&[("rtf", 2), ("html", 2)], 0));
        let labels: Vec<String> = rows(reply).into_iter().map(|(label, _)| label).collect();
        assert_eq!(
            labels,
            ["Total entries", "HTML", "Rich Text", "Storage used"]
        );
    }

    #[test]
    fn an_unknown_format_is_capitalized() {
        let reply = stats_reply(&stats(&[("webarchive", 1)], 0));
        assert_eq!(rows(reply)[1], row("Webarchive", "1"));
    }

    #[test]
    fn sizes_scale_from_bytes_to_gigabytes() {
        let storage = |bytes| {
            rows(stats_reply(&stats(&[], bytes)))
                .pop()
                .expect("a storage row")
                .1
        };
        assert_eq!(storage(512), "512 B");
        assert_eq!(storage(1536), "1.5 KB");
        assert_eq!(storage(5 * 1024 * 1024 * 1024), "5.0 GB");
    }
}
