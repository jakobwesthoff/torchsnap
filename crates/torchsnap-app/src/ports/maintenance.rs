// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `MaintenancePort`, the maintenance model's way into the stores the
//! Frecency and Website Metadata pages report on and clear.

use super::PortError;

/// What the frecency store holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrecencyUsage {
    pub total_events: u64,
    pub unique_items: u64,
    /// Events per gadget id, most events first; equal counts by id.
    pub by_gadget: Vec<(String, u64)>,
    /// Unix milliseconds of the oldest event. `None` for an empty store.
    pub oldest_event_ms: Option<i64>,
}

/// What the website metadata cache holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MetadataUsage {
    pub domains: u64,
    pub favicon_bytes: u64,
}

/// Every call reads or deletes database rows or files: it blocks.
pub trait MaintenancePort: Send + Sync + 'static {
    fn frecency_usage(&self) -> Result<FrecencyUsage, PortError>;

    /// Deletes every frecency event.
    fn clear_frecency(&self) -> Result<(), PortError>;

    fn metadata_usage(&self) -> Result<MetadataUsage, PortError>;

    /// Deletes every cached entry and favicon file.
    fn clear_metadata(&self) -> Result<(), PortError>;
}
