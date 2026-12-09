// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The clipboard manager's settings page (ADR 15) and the rows its
//! statistics block shows.

use super::schema::ClipboardStats;
use torchsnap_base::settings::page::{
    ActionStyle, Item, SHORTCUT_KEY_PREFIX, Section, SettingsPage, ValueFormat,
};
use torchsnap_ui_kit::Primitive;
use torchsnap_ui_kit::components::{self, Fact, FactValue, Facts, STATS_TEXT_SIZE};
use torchsnap_ui_kit::text::Line;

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
                    key: "bring_to_front_on_paste".to_owned(),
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
                    key: "retention_days".to_owned(),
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
                    source: "stats".to_owned(),
                    refresh: true,
                }],
            },
            Section {
                title: None,
                items: vec![Item::Action {
                    label: "Clear history".to_owned(),
                    description: Some("Permanently delete all clipboard entries".to_owned()),
                    action: "clear-history".to_owned(),
                    style: ActionStyle::Destructive,
                    button: Some("Clear".to_owned()),
                    confirm: Some("Delete all clipboard entries?".to_owned()),
                    enabled_when: Vec::new(),
                }],
            },
        ],
    }
}

/// The page of [`page`], for the docs gallery to draw.
pub fn declared_page() -> SettingsPage {
    page()
}

/// The tree of the statistics block for `facts`, as the gadget answers its
/// `stats` item.
pub(super) fn stats_block(facts: Vec<Fact>) -> Primitive<String> {
    components::facts::<String>(Facts {
        size: STATS_TEXT_SIZE,
        ..Facts::new(facts)
    })
}

/// The statistics block of a history of `total_entries` entries with
/// `entries_by_format` of them in the listed formats, for the docs gallery
/// to draw with numbers that belong to no machine. The block is the one
/// the gadget answers its `stats` item with.
pub fn statistics_block(
    total_entries: u64,
    entries_by_format: &[(&str, u64)],
    total_size_bytes: u64,
) -> Primitive<String> {
    stats_block(stats_facts(&ClipboardStats {
        total_entries,
        entries_by_format: entries_by_format
            .iter()
            .map(|(format, count)| ((*format).to_owned(), *count))
            .collect(),
        total_size_bytes,
    }))
}

/// The facts of the statistics block: the total, the formats from the
/// most to the least used, then the storage. Formats with the same
/// count are ordered by name so the block does not reshuffle.
pub(super) fn stats_facts(stats: &ClipboardStats) -> Vec<Fact> {
    let mut formats: Vec<(&String, &u64)> = stats.entries_by_format.iter().collect();
    formats.sort_by(|(name_a, count_a), (name_b, count_b)| {
        count_b.cmp(count_a).then_with(|| name_a.cmp(name_b))
    });

    let row = |label: String, value: String| Fact {
        label: Line::sanitized(&label),
        value: FactValue::Text(Line::sanitized(&value)),
    };
    let mut rows = vec![row(
        "Total entries".to_owned(),
        stats.total_entries.to_string(),
    )];
    rows.extend(
        formats
            .into_iter()
            .map(|(format, count)| row(format_label(format), count.to_string())),
    );
    rows.push(row(
        "Storage used".to_owned(),
        byte_size(stats.total_size_bytes),
    ));
    rows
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
#[path = "settings_page_tests.rs"]
mod tests;
