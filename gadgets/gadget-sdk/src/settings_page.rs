// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Replies to the messages of a gadget's settings page.
//!
//! A `stats` item of the page asks for rows of label and value, an
//! `action` item asks to run something and may get a text to show
//! under its row (ADR 77). Both reply as JSON through
//! [`Messaging::handle`](crate::messaging::Messaging::handle), and
//! these types write the JSON the host reads:
//!
//! ```ignore
//! Request::SettingsStats => Ok(StatsReply::new()
//!     .row("History entries", count.to_string())
//!     .into()),
//! Request::SettingsClearHistory => clear_history().map(|()| ActionReply::done().into()),
//! ```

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

/// What an `action` item answers: nothing to say, or a text the host
/// shows under the row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionReply {
    Done,
    Message(String),
}

impl ActionReply {
    /// The action ran and has nothing to report.
    pub fn done() -> Self {
        Self::Done
    }

    /// The action ran and the host shows `text` under its row.
    pub fn message(text: impl Into<String>) -> Self {
        Self::Message(text.into())
    }
}

impl From<ActionReply> for Value {
    fn from(reply: ActionReply) -> Value {
        match reply {
            ActionReply::Done => serde_json::json!({}),
            ActionReply::Message(text) => serde_json::json!({ "message": text }),
        }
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

    #[test]
    fn a_finished_action_replies_with_an_empty_object() {
        assert_eq!(Value::from(ActionReply::done()), json!({}));
    }

    #[test]
    fn an_action_message_is_carried_verbatim() {
        assert_eq!(
            Value::from(ActionReply::message("Imported 1,234 bangs \"now\"")),
            json!({ "message": "Imported 1,234 bangs \"now\"" })
        );
    }
}
