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

fn failure(message: &str, error: &anyhow::Error) -> PortError {
    PortError::new(message).with_detail(format!("{error:#}"))
}

impl MaintenancePort for CoreMaintenance {
    fn frecency_usage(&self) -> Result<FrecencyUsage, PortError> {
        let stats = self
            .frecency
            .stats()
            .map_err(|error| failure("Could not read the frecency statistics", &error))?;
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
            .map_err(|error| failure("Could not clear the frecency history", &error))
    }

    fn metadata_usage(&self) -> Result<MetadataUsage, PortError> {
        let stats = self.metadata.stats();
        Ok(MetadataUsage {
            domains: u64::try_from(stats.entry_count).unwrap_or(0),
            favicon_bytes: stats.favicon_bytes,
        })
    }

    fn clear_metadata(&self) -> Result<(), PortError> {
        self.metadata
            .clear_cache()
            .map_err(|error| failure("Could not clear the website metadata cache", &error))
    }
}

#[cfg(test)]
mod tests {
    use torchsnap_core::settings::notifier::SettingsNotifier;

    use super::*;
    use crate::adapters::core::open_settings;

    fn port(dir: &std::path::Path) -> (CoreMaintenance, Arc<FrecencyStore>) {
        let store = open_settings(dir).expect("opens");
        let notifier = SettingsNotifier::new();
        let frecency =
            Arc::new(FrecencyStore::open(dir, &notifier, store.as_ref()).expect("opens"));
        let metadata = Arc::new(
            WebsiteMetadataService::new(dir.join("website-metadata"), &notifier, 30)
                .expect("starts"),
        );
        (CoreMaintenance::new(frecency.clone(), metadata), frecency)
    }

    #[test]
    fn frecency_usage_lists_the_busiest_gadget_first() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (port, frecency) = port(dir.path());
        for (gadget, item) in [("bangs", "a"), ("calculator", "x"), ("calculator", "y")] {
            frecency.record(gadget, item);
        }

        let usage = port.frecency_usage().expect("reads");

        assert_eq!(usage.total_events, 3);
        assert_eq!(usage.unique_items, 3);
        assert_eq!(
            usage.by_gadget,
            [("calculator".to_owned(), 2), ("bangs".to_owned(), 1)]
        );
        assert!(usage.oldest_event_ms.is_some());
    }

    #[test]
    fn gadgets_with_equal_counts_are_listed_by_id() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (port, frecency) = port(dir.path());
        for gadget in ["zeta", "alpha"] {
            frecency.record(gadget, "item");
        }

        let ids: Vec<String> = port
            .frecency_usage()
            .expect("reads")
            .by_gadget
            .into_iter()
            .map(|(id, _)| id)
            .collect();

        assert_eq!(ids, ["alpha", "zeta"]);
    }

    #[test]
    fn clearing_frecency_leaves_an_empty_store() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (port, frecency) = port(dir.path());
        frecency.record("calculator", "x");

        port.clear_frecency().expect("clears");

        let usage = port.frecency_usage().expect("reads");
        assert_eq!(usage.total_events, 0);
        assert_eq!(usage.oldest_event_ms, None);
    }

    #[test]
    fn a_new_metadata_cache_is_empty_and_clearing_it_succeeds() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (port, _) = port(dir.path());

        assert_eq!(
            port.metadata_usage().expect("reads"),
            MetadataUsage {
                domains: 0,
                favicon_bytes: 0
            }
        );
        port.clear_metadata().expect("clears");
    }
}
