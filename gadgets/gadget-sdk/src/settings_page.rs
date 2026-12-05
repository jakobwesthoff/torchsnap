// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The reply to a `stats` item of a gadget's settings page.
//!
//! A `stats` item asks for rows of label and value (ADR 15). The gadget
//! answers in [`Gadget::stats`](crate::Gadget::stats), by the item's
//! `id` from the manifest, and the SDK sends the rows as the display-only
//! tree of the kit's `facts` that the host shows:
//!
//! ```ignore
//! fn stats(&self, request: &StatsRequest) -> Result<StatsReply, String> {
//!     match request.item.as_str() {
//!         "stats" => Ok(StatsReply::new()
//!             .row("History entries", history_entry_count()?.to_string())),
//!         other => StatsReply::unknown_item(other),
//!     }
//! }
//! ```
//!
//! An `action` item reaches
//! [`Gadget::update`](crate::Gadget::update) as
//! [`GadgetEvent::SettingsAction`](crate::GadgetEvent::SettingsAction)
//! and needs no reply type.

use serde::Serialize;
use serde_json::Value;

/// One line of a `stats` item. The gadget formats the value, so the
/// host shows it as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StatRow {
    pub label: String,
    pub value: String,
}

/// The rows a `stats` item shows, in the order they were added.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct StatsReply {
    rows: Vec<StatRow>,
}

impl StatsReply {
    pub fn new() -> Self {
        Self::default()
    }

    /// The error for an item the gadget declares no statistics for. It is
    /// the answer of `Gadget::stats`'s default, for a gadget's own
    /// fall-through arm to share.
    pub fn unknown_item(item: &str) -> Result<Self, String> {
        Err(format!("gadget has no statistics: {item}"))
    }

    /// The rows, in the order they were added.
    pub fn into_rows(self) -> Vec<StatRow> {
        self.rows
    }

    /// The reply as the tree the host reads: the rows as facts in rows,
    /// each label and value cleaned and cut to a line.
    pub fn into_tree(self) -> torchsnap_gadget_ui::wire::TreeJson {
        use torchsnap_gadget_ui::ui::{Fact, FactValue, Facts, Line, STATS_TEXT_SIZE, facts};
        let rows = self
            .rows
            .into_iter()
            .map(|row| Fact {
                label: Line::sanitized(&row.label),
                value: FactValue::Text(Line::sanitized(&row.value)),
            })
            .collect();
        let tree = facts::<torchsnap_gadget_ui::Never>(Facts {
            size: STATS_TEXT_SIZE,
            ..Facts::new(rows)
        });
        torchsnap_gadget_ui::encode_tree(&tree, |never| match *never {})
            .expect("facts hold no message to encode")
    }

    /// Append a row.
    pub fn row(mut self, label: impl Into<String>, value: impl Into<String>) -> Self {
        self.rows.push(StatRow {
            label: label.into(),
            value: value.into(),
        });
        self
    }
}

impl From<StatsReply> for Value {
    fn from(reply: StatsReply) -> Value {
        serde_json::to_value(reply).expect("a list of string pairs serializes")
    }
}

#[cfg(test)]
#[path = "settings_page_tests.rs"]
mod tests;
