// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Checks the gadget API against the copy of its last release.
//!
//! The gadget API is the WIT contract between the host and the gadgets
//! built for it. A gadget built against one release has to keep loading
//! until the API declares a new major version, so a change that breaks it
//! is either refused here or accepted on purpose, one reviewed line at a
//! time. The rules are in [`wit`].

mod lint;
mod manifest;
mod vocabulary;
mod wit;

/// One way the live contract differs from the released one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// The rule that reports it, such as `R3`.
    pub rule: String,
    /// The item it is about, as `/`-separated segments.
    pub path: String,
    /// What changed, in words for the author who has to decide.
    pub text: String,
}

impl Finding {
    pub fn new(rule: &str, path: String, text: String) -> Self {
        Self {
            rule: rule.to_owned(),
            path,
            text,
        }
    }

    /// The stable name of the finding, which an accepted break quotes.
    pub fn id(&self) -> String {
        format!("{} {}", self.rule, self.path)
    }
}
