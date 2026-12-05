// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `MaintenancePort` over core's frecency store and website metadata
//! service.

use std::sync::Arc;

use torchsnap_core::frecency::FrecencyStore;
use torchsnap_core::network::website_metadata::WebsiteMetadataService;

use crate::ports::PortError;
use crate::ports::maintenance::{FrecencyUsage, MaintenancePort, MetadataUsage};

pub struct CoreMaintenance {
    frecency: Arc<FrecencyStore>,
    metadata: Arc<WebsiteMetadataService>,
}

impl CoreMaintenance {
    pub fn new(frecency: Arc<FrecencyStore>, metadata: Arc<WebsiteMetadataService>) -> Self {
        Self { frecency, metadata }
    }
}

impl MaintenancePort for CoreMaintenance {
    fn frecency_usage(&self) -> Result<FrecencyUsage, PortError> {
        let stats = self.frecency.stats().map_err(|error| {
            PortError::caused_by("Could not read the frecency statistics", error)
        })?;
        let mut by_gadget: Vec<(String, u64)> = stats.events_by_gadget.into_iter().collect();
        by_gadget.sort_by(|(a_id, a), (b_id, b)| b.cmp(a).then_with(|| a_id.cmp(b_id)));
        Ok(FrecencyUsage {
            total_events: stats.total_events,
            unique_items: stats.unique_items,
            by_gadget,
            oldest_event_ms: stats.oldest_event,
        })
    }

    fn clear_frecency(&self) -> Result<(), PortError> {
        self.frecency
            .clear_all()
            .map_err(|error| PortError::caused_by("Could not clear the frecency history", error))
    }

    fn metadata_usage(&self) -> Result<MetadataUsage, PortError> {
        let stats = self.metadata.stats();
        Ok(MetadataUsage {
            domains: u64::try_from(stats.entry_count).unwrap_or(0),
            favicon_bytes: stats.favicon_bytes,
        })
    }

    fn clear_metadata(&self) -> Result<(), PortError> {
        self.metadata.clear_cache().map_err(|error| {
            PortError::caused_by("Could not clear the website metadata cache", error)
        })
    }
}

#[cfg(test)]
#[path = "maintenance_tests.rs"]
mod tests;
