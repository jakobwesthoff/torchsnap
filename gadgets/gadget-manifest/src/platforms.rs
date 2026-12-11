// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The systems a gadget runs on, from `[gadget] platforms`. WASM gadgets
//! declare them in their manifest and built-in gadgets at their
//! registration, with the same type and the same check.

use serde::{Deserialize, Deserializer};

/// A system a gadget runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GadgetPlatform {
    Macos,
    Linux,
}

impl GadgetPlatform {
    /// The system this build runs on. `None` is a system no value names
    /// (Windows), where only a gadget without a list runs.
    pub fn current() -> Option<Self> {
        if cfg!(target_os = "macos") {
            Some(Self::Macos)
        } else if cfg!(target_os = "linux") {
            Some(Self::Linux)
        } else {
            None
        }
    }

    fn in_words(self) -> &'static str {
        match self {
            Self::Macos => "macOS",
            Self::Linux => "Linux",
        }
    }
}

/// Whether a gadget with the list `platforms` runs on `system`. An empty
/// list is a gadget that names no system, so it runs on every one, Windows
/// included. A list read from a manifest is never empty.
pub fn runs_on(platforms: &[GadgetPlatform], system: Option<GadgetPlatform>) -> bool {
    platforms.is_empty() || system.is_some_and(|system| platforms.contains(&system))
}

/// The systems of a list in words, for the sentence that refuses a gadget:
/// "macOS" or "macOS and Linux".
pub fn in_words(platforms: &[GadgetPlatform]) -> String {
    platforms
        .iter()
        .map(|platform| platform.in_words())
        .collect::<Vec<_>>()
        .join(" and ")
}

/// Reads the list of `platforms`. An empty list is refused: a gadget that
/// runs nowhere is a mistake, and leaving the key out is how to say "every
/// system".
pub(crate) fn deserialize_platforms<'de, D>(
    deserializer: D,
) -> Result<Vec<GadgetPlatform>, D::Error>
where
    D: Deserializer<'de>,
{
    let platforms = Vec::<GadgetPlatform>::deserialize(deserializer)?;
    if platforms.is_empty() {
        return Err(serde::de::Error::custom(
            "`platforms` names no system: list `macos`, `linux` or both, or leave the key out \
             to run on every system",
        ));
    }
    Ok(platforms)
}

#[cfg(test)]
#[path = "platforms_tests.rs"]
mod tests;
