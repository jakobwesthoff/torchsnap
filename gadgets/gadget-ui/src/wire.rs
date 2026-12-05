// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The tree as it crosses WIT: one JSON document in a string. A gadget
//! writes it with `Node::encode_with` and the host reads it with the
//! decoder of `torchsnap-gadget-ui-host`.

use std::hash::{DefaultHasher, Hash, Hasher};

/// The JSON text of a tree. A newtype over `String` so the bytes are
/// valid UTF-8 whoever made it, and so a function that takes a tree is not
/// handed any other string.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TreeJson(String);

impl From<String> for TreeJson {
    fn from(json: String) -> Self {
        Self(json)
    }
}

impl TreeJson {
    /// The text of a tree as a gadget sent it. Nothing is checked here:
    /// the host's decoder refuses what does not read.
    pub fn from_json(json: impl Into<String>) -> Self {
        Self(json.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_string(self) -> String {
        self.0
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// A hash of the text, so a view's loop can tell an unchanged tree
    /// from a new one without keeping the last one. The same tree always
    /// writes the same text: a node holds structs and lists only.
    pub fn fingerprint(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.0.hash(&mut hasher);
        hasher.finish()
    }
}

impl crate::Slot {
    /// The name the slot has inside property names, as in
    /// `action.open-settings.command`.
    pub fn wire_name(self) -> &'static str {
        match self {
            crate::Slot::Primary => "primary",
            crate::Slot::Secondary => "secondary",
            crate::Slot::Copy => "copy",
            crate::Slot::Reveal => "reveal",
            crate::Slot::Delete => "delete",
            crate::Slot::OpenSettings => "open-settings",
        }
    }
}
