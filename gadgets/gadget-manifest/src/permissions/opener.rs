// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde::Deserialize;

use super::super::error::PermissionError;

/// `[permissions.opener]` — declares the gadget's
/// `opener` capabilities: which URL schemes it may pass to
/// `open-url`, and whether it may invoke `open-path` /
/// `reveal-path`. Each scheme is named. `file` is none of them:
/// opening a file takes `open-path`.
///
/// ```toml
/// [permissions.opener]
/// schemes      = ["https", "http"]
/// open-path    = true
/// reveal-path  = true
/// ```
///
/// At least one capability must be granted: an
/// `[permissions.opener]` block with an empty `schemes`
/// list and both booleans `false` is a manifest authoring
/// error (the section is declared without granting
/// anything).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenerPermissionsDef {
    /// URL schemes accepted by `opener::open-url`.
    #[serde(default)]
    pub schemes: Vec<String>,

    /// Whether the gadget may invoke `opener::open-path`,
    /// which opens every file and starts every application,
    /// without arguments.
    #[serde(default, rename = "open-path")]
    pub open_path: bool,

    /// Whether the gadget may invoke `opener::reveal-path`
    /// (reveal a filesystem path in the OS file manager).
    #[serde(default, rename = "reveal-path")]
    pub reveal_path: bool,
}

impl OpenerPermissionsDef {
    /// Reject an opener section declared without granting any
    /// capability (no schemes, both booleans `false`), and
    /// refuse `*`, `file` and schemes outside the RFC 3986
    /// grammar. Schemes are case-insensitive, so they are stored
    /// lowercase and once each.
    pub(super) fn validate(mut self) -> Result<Self, PermissionError> {
        let any_capability = !self.schemes.is_empty() || self.open_path || self.reveal_path;
        if !any_capability {
            return Err(PermissionError::OpenerGrantsNothing);
        }

        let mut schemes: Vec<String> = Vec::with_capacity(self.schemes.len());
        for (index, scheme) in self.schemes.iter().enumerate() {
            if scheme == "*" {
                return Err(PermissionError::SchemeWildcard { index });
            }
            if !is_url_scheme(scheme) {
                return Err(PermissionError::InvalidScheme {
                    index,
                    scheme: scheme.clone(),
                });
            }
            if scheme.eq_ignore_ascii_case("file") {
                return Err(PermissionError::FileScheme {
                    index,
                    scheme: scheme.clone(),
                });
            }
            let scheme = scheme.to_ascii_lowercase();
            if !schemes.contains(&scheme) {
                schemes.push(scheme);
            }
        }
        self.schemes = schemes;

        Ok(self)
    }
}

/// RFC 3986: `scheme = ALPHA *( ALPHA / DIGIT / "+" / "-" / "." )`.
fn is_url_scheme(scheme: &str) -> bool {
    let mut chars = scheme.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

#[cfg(test)]
#[path = "opener_tests.rs"]
mod tests;
