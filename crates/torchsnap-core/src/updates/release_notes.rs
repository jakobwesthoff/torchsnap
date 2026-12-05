// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The release notes the update window shows.
//!
//! The feed carries a `releases` array next to the fields the updater
//! reads (ADR 0053, 0079): version, date and Markdown notes of every stable
//! release. Only the downloaded archive is signed, not the feed, so
//! this input is untrusted: entries that do not parse are skipped, and
//! the number of entries and the length of each text are capped.

use semver::Version;
use serde_json::Value;

/// More than every release this project will ever have between two
/// installs; anything beyond is dropped.
const MAX_RELEASES: usize = 100;
/// A CHANGELOG section is a few kilobytes; longer notes are cut.
const MAX_NOTES_BYTES: usize = 32 * 1024;
const MAX_DATE_BYTES: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseNotes {
    pub version: String,
    pub date: Option<String>,
    pub notes: String,
}

/// The releases newer than `installed` and not newer than `offered`,
/// newest first.
///
/// When the feed has no usable `releases`, the offered version's own
/// `notes` stand in, so the window never shows nothing.
pub fn notes_between(
    feed: &Value,
    installed: &Version,
    offered: &Version,
    offered_notes: Option<&str>,
) -> Vec<ReleaseNotes> {
    let mut releases: Vec<(Version, ReleaseNotes)> = feed
        .get("releases")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .take(MAX_RELEASES)
                .filter_map(parse_entry)
                .filter(|(version, _)| version > installed && version <= offered)
                .collect()
        })
        .unwrap_or_default();

    if releases.is_empty() {
        return vec![ReleaseNotes {
            version: offered.to_string(),
            date: None,
            notes: truncate(offered_notes.unwrap_or_default(), MAX_NOTES_BYTES),
        }];
    }

    releases.sort_by(|(a, _), (b, _)| b.cmp(a));
    releases.dedup_by(|(a, _), (b, _)| a == b);
    releases.into_iter().map(|(_, notes)| notes).collect()
}

fn parse_entry(entry: &Value) -> Option<(Version, ReleaseNotes)> {
    let version = Version::parse(entry.get("version")?.as_str()?).ok()?;
    let notes = entry.get("notes")?.as_str()?;
    let date = entry
        .get("date")
        .and_then(Value::as_str)
        .map(|date| truncate(date, MAX_DATE_BYTES));
    Some((
        version.clone(),
        ReleaseNotes {
            version: version.to_string(),
            date,
            notes: truncate(notes, MAX_NOTES_BYTES),
        },
    ))
}

/// Cut `text` to at most `max` bytes on a character boundary.
fn truncate(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

#[cfg(test)]
#[path = "release_notes_tests.rs"]
mod tests;
