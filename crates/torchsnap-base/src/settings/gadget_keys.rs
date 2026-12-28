// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The settings keys the host writes per gadget: its switch,
//! `enabled.<id>`, and its own settings under `gadgets.<id>.`.
//!
//! A gadget id holds no dot, so the dot that ends an id in a key keeps
//! the keys of `calc` apart from those of `calculator`.

use torchsnap_gadget_manifest::GadgetId;

const ENABLED_NAMESPACE: &str = "enabled.";
const SETTINGS_NAMESPACE: &str = "gadgets.";

/// The key of the switch that turns the gadget on and off.
pub fn enabled_key(id: &GadgetId) -> String {
    format!("{ENABLED_NAMESPACE}{id}")
}

/// What every key of the gadget's own settings starts with.
pub fn gadget_key_prefix(id: &GadgetId) -> String {
    format!("{SETTINGS_NAMESPACE}{id}.")
}

/// The key of the gadget's setting `name`, which may itself contain dots.
pub fn gadget_setting_key(id: &GadgetId, name: &str) -> String {
    format!("{}{name}", gadget_key_prefix(id))
}

/// Which of a gadget's keys a settings key is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GadgetKey<'a> {
    /// The switch.
    Enabled,
    /// A setting, by its name below the gadget's prefix.
    Setting(&'a str),
}

/// The gadget id in `key` and which of that gadget's keys it is; `None`
/// for a key outside both namespaces. The id is the text in its place,
/// not checked against the rule for ids.
pub fn parse_gadget_key(key: &str) -> Option<(&str, GadgetKey<'_>)> {
    if let Some(id) = key.strip_prefix(ENABLED_NAMESPACE) {
        return Some((id, GadgetKey::Enabled));
    }
    let (id, name) = key.strip_prefix(SETTINGS_NAMESPACE)?.split_once('.')?;
    Some((id, GadgetKey::Setting(name)))
}

/// Whether `key` belongs to the gadget: its switch or one of its settings.
pub fn is_key_of(key: &str, id: &GadgetId) -> bool {
    parse_gadget_key(key).is_some_and(|(owner, _)| owner == id.as_str())
}

#[cfg(test)]
#[path = "gadget_keys_tests.rs"]
mod tests;
