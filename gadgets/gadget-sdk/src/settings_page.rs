// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The reply to a `stats` item of a gadget's settings page.
//!
//! A `stats` item asks for rows of label and value (ADR 77). The gadget
//! answers in [`Gadget::stats`](crate::Gadget::stats), by the item's
//! `id` from the manifest, and the SDK sends the rows as one `ts.facts`
//! tree:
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

    /// The reply as the tree the host reads: one `ts.facts` node whose
    /// facts are the rows.
    pub fn into_tree(self) -> torchsnap_gadget_ui::wire::WireTree {
        let facts = torchsnap_gadget_ui::ui::facts(self.rows.into_iter().map(|row| {
            (
                row.label,
                torchsnap_gadget_ui::ui::FactValue::Text(row.value),
            )
        }));
        torchsnap_gadget_ui::ui::Node::<torchsnap_gadget_ui::Never>::from(facts).encode()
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
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_unknown_item_is_an_error_naming_it() {
        assert_eq!(
            StatsReply::unknown_item("settings_nope"),
            Err("gadget has no statistics: settings_nope".to_string())
        );
    }

    #[test]
    fn stats_encode_as_one_facts_node() {
        let tree = StatsReply::new()
            .row("Total bangs", "1,234")
            .row("Source", "Built-in fallback")
            .into_tree();
        assert_eq!(tree.nodes.len(), 1);
        let node = &tree.nodes[0];
        assert_eq!(node.kind, "ts.facts");
        let texts = |name: &str| match &node.props.iter().find(|prop| prop.name == name) {
            Some(prop) => match &prop.value {
                torchsnap_gadget_ui::Value::Texts(texts) => texts.clone(),
                other => panic!("{name} is {other:?}"),
            },
            None => panic!("no {name}"),
        };
        assert_eq!(texts("labels"), ["Total bangs", "Source"]);
        assert_eq!(texts("values"), ["1,234", "Built-in fallback"]);
    }

    #[test]
    fn stats_rows_serialize_in_the_order_they_were_added() {
        let reply: Value = StatsReply::new()
            .row("Total bangs", "1,234")
            .row("Source", String::from("Built-in fallback"))
            .into();
        assert_eq!(
            reply,
            json!({ "rows": [
                { "label": "Total bangs", "value": "1,234" },
                { "label": "Source", "value": "Built-in fallback" },
            ] })
        );
    }

    #[test]
    fn stats_without_rows_serialize_as_an_empty_list() {
        assert_eq!(Value::from(StatsReply::new()), json!({ "rows": [] }));
    }
}
