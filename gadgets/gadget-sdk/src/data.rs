// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Command encoding
//
// The WIT carries an action's command as an opaque string.
// The SDK encodes the gadget's message type to JSON with these
// helpers when a row leaves the gadget, and decodes it again when
// `gadget-events.update` hands it back as an `action` event.
// =========================================================

/// Encode a serializable value into a JSON string.
pub fn encode<T: serde::Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string(value).map_err(|e| format!("write the value as JSON: {e}"))
}

/// Decode a JSON string back into a typed value.
pub fn decode<T: serde::de::DeserializeOwned>(s: &str) -> Result<T, String> {
    serde_json::from_str(s).map_err(|e| format!("read the value from JSON: {e}"))
}

#[cfg(test)]
#[path = "data_tests.rs"]
mod tests;
