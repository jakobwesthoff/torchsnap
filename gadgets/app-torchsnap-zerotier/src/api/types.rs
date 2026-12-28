// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Wire types matching the `zerotier-one` HTTP API JSON.
//!
//! Field naming follows the daemon's camelCase convention; we
//! map to snake_case Rust via `#[serde(rename_all)]` at the
//! struct level. Only the fields the gadget actually consumes
//! are modeled — everything else is dropped during deserialization.

use serde::{Deserialize, Serialize};

/// A single network the daemon is currently joined to (or
/// requesting configuration from). `id` is the canonical
/// 16-hex-char network identifier; `name` is the
/// human-friendly label assigned by the network controller.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Network {
    pub id: String,
    /// Empty before the daemon has fetched the network's
    /// config from the controller. Always present in the JSON.
    #[serde(default)]
    pub name: String,
    pub status: NetworkStatus,
    #[serde(default)]
    pub assigned_addresses: Vec<String>,
}

/// Per-network status reported by the daemon. The connected
/// state in the launcher UI is derived from
/// [`NetworkStatus::Ok`]; every other variant is "joined but
/// not currently connected".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NetworkStatus {
    /// Connected, traffic can flow.
    Ok,
    /// Joined; daemon is fetching config from the controller.
    RequestingConfiguration,
    /// Controller has explicitly rejected this node.
    AccessDenied,
    /// Network ID does not exist on the controller.
    NotFound,
    /// Controller requires authentication that the daemon
    /// has not provided.
    AuthenticationRequired,
    /// Local TCP/UDP port problem.
    PortError,
    /// Catch-all for status strings the daemon adds in future
    /// releases.
    #[serde(other)]
    Unknown,
}

#[cfg(test)]
#[path = "types_tests.rs"]
mod tests;
