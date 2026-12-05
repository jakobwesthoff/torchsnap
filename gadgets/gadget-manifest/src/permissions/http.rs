// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde::{Deserialize, Serialize};

use super::super::error::PermissionError;

/// `[permissions.http]` — declares which origins the gadget
/// is allowed to reach via `http::fetch`.
///
/// ```toml
/// [permissions.http]
/// origins = ["https://api.example.com"]
///
/// # or trust-all:
/// origins = ["*"]
/// ```
///
/// Origins must be valid `scheme + host` pairs
/// (e.g. `"https://api.example.com"`). They are normalized
/// to `ascii_serialization()` form at parse time. The
/// special value `"*"` opts the gadget into trust-all mode.
///
/// An empty `origins` list is a manifest authoring error.
///
/// A request never reaches a private address (loopback, the local
/// network, a tailnet) unless an origin names it as an IP literal or
/// `localhost`. `local-network` lists origins whose names may resolve to
/// such addresses, for a service on the local network found by name:
///
/// ```toml
/// [permissions.http]
/// origins = ["http://nas.lan:8123"]
/// local-network = ["http://nas.lan:8123"]
/// ```
///
/// Each entry must also be in `origins`; `"*"` is not allowed there.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HttpPermissionsDef {
    /// Stored as normalized `ascii_serialization()` origins,
    /// except for the literal `"*"` which is preserved as-is.
    pub origins: Vec<String>,
    /// Normalized like `origins`. `None` when the key is absent; an
    /// empty list is an authoring error.
    #[serde(
        default,
        rename = "local-network",
        skip_serializing_if = "Option::is_none"
    )]
    pub local_network: Option<Vec<String>>,
}

impl HttpPermissionsDef {
    /// Reject an empty origins list; normalize all other
    /// entries to `ascii_serialization()` form so runtime
    /// checks are plain string equality. `local-network` entries
    /// are normalized the same way and must be among the origins.
    pub(super) fn validate(mut self) -> Result<Self, PermissionError> {
        if self.origins.is_empty() {
            return Err(PermissionError::EmptyOrigins);
        }

        // Reject malformed entries immediately so authors discover
        // errors at gadget-load time rather than at the first fetch.
        let origins = self
            .origins
            .into_iter()
            .map(|origin| {
                if origin == "*" {
                    return Ok(origin);
                }
                normalize_origin(origin)
            })
            .collect::<Result<Vec<_>, PermissionError>>()?;

        if let Some(local_network) = self.local_network {
            if local_network.is_empty() {
                return Err(PermissionError::EmptyLocalNetwork);
            }
            let local_network = local_network
                .into_iter()
                .map(|origin| {
                    if origin == "*" {
                        return Err(PermissionError::LocalNetworkWildcard);
                    }
                    let origin = normalize_origin(origin)?;
                    if !origins.contains(&origin) {
                        return Err(PermissionError::LocalNetworkNotInOrigins { origin });
                    }
                    Ok(origin)
                })
                .collect::<Result<Vec<_>, PermissionError>>()?;
            self.local_network = Some(local_network);
        }

        self.origins = origins;
        Ok(self)
    }
}

/// `origin` in `ascii_serialization()` form, or why it is no origin.
fn normalize_origin(origin: String) -> Result<String, PermissionError> {
    let parsed = url::Url::parse(&origin).map_err(|source| PermissionError::OriginNotAUrl {
        origin: origin.clone(),
        source,
    })?;
    // An opaque origin (`file:`, `data:`, ...) serializes as `null`, and
    // a path would drop silently. Grants are per scheme, host and port
    // only.
    if !parsed.origin().is_tuple() {
        return Err(PermissionError::OriginWithoutHost { origin });
    }
    if parsed.path() != "/" || parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(PermissionError::OriginWithPath { origin });
    }
    Ok(parsed.origin().ascii_serialization())
}

#[cfg(test)]
#[path = "http_tests.rs"]
mod tests;
