// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// System Preferences Gadget
//
// Catalog gadget that exposes system settings panes as
// searchable entries. Settings panes are discovered at startup
// via the platform's `SettingsDiscovery` implementation.
//
// Icons are rendered via `SettingsDiscovery::icon` and cached
// on disk as WebP. Opening a pane asks `SettingsDiscovery::pane_url`
// for the pane's URL and hands that to the opener capability. Discovery
// behavior is encapsulated in the discovery trait so this gadget
// stays fully platform-agnostic.
//
// No background refresh is needed — the set of settings panes
// only changes on OS updates.
//
// Actions:
//   - Open (primary): open the settings pane
// =========================================================

use std::collections::HashSet;
use std::sync::{Arc, RwLock};

use anyhow::Context;

use crate::platform::settings_discovery::{SettingsDiscovery, SettingsPane};
use torchsnap_caps::{CapRequest, OpenerPermissions, ProvisionedCaps};
use torchsnap_host_api::commands::types::{CatalogEntry, EntryActions, EntryIcon, NativeOutcome};
use torchsnap_host_api::host::{OPEN_WAIT, OpenLimit};
use torchsnap_images::icons::IconCache;
use torchsnap_storage::StorageKey;

use torchsnap_host_api::gadget_contract::{Gadget, Search};

pub struct SystemPreferencesGadget {
    caps: Arc<ProvisionedCaps>,
    cache: Arc<RwLock<Vec<SettingsPane>>>,
    discovery: Arc<dyn SettingsDiscovery>,
}

impl SystemPreferencesGadget {
    pub fn cap_requests() -> Vec<CapRequest> {
        vec![
            CapRequest::IconCache,
            CapRequest::Opener {
                permissions: OpenerPermissions {
                    schemes: vec!["*".into()],
                    open_path: false,
                    reveal_path: false,
                },
            },
        ]
    }

    pub fn new(caps: Arc<ProvisionedCaps>, discovery: impl SettingsDiscovery + 'static) -> Self {
        Self {
            caps,
            cache: Arc::new(RwLock::new(Vec::new())),
            discovery: Arc::new(discovery),
        }
    }
}

/// Render and cache icons for each settings pane, populating
/// their `icon_path` field. Returns the set of valid cache keys
/// for orphan cleanup.
fn cache_pane_icons(
    icon_cache: &IconCache,
    discovery: &dyn SettingsDiscovery,
    panes: &mut [SettingsPane],
) -> HashSet<StorageKey> {
    let mut valid_keys = HashSet::with_capacity(panes.len());

    for pane in panes.iter_mut() {
        let key = StorageKey::new(&pane.id);

        if let Some(path) = icon_cache.ensure_icon(
            "system-preferences",
            &key,
            None, // System icons don't change between OS updates.
            || {
                discovery
                    .icon(&pane.icon_source)
                    .context("draw the icon of a settings pane")
            },
        ) {
            pane.icon_path = Some(path);
        }
        valid_keys.insert(key);
    }

    valid_keys
}

/// How Settings presents this gadget.
pub fn metadata() -> torchsnap_host_api::gadget_contract::GadgetMetadata {
    torchsnap_host_api::gadget_contract::GadgetMetadata {
        id: "system-preferences",
        label: "System Settings",
        description: "Search and open macOS System Settings panes",
        icon: "heroicons:cog-8-tooth",
    }
}

#[cfg(test)]
#[path = "system_preferences_metadata_tests.rs"]
mod metadata_tests;

impl Gadget for SystemPreferencesGadget {
    fn id(&self) -> &str {
        "system-preferences"
    }

    // `disable()` is the default no-op, so quit does not wait for `enable()`.
    // A gadget that gains a `disable()` must drop this override.
    fn has_disable(&self) -> bool {
        false
    }

    fn enable(&self) -> anyhow::Result<()> {
        let icon_cache = self.caps.icon_cache();

        match self.discovery.discover() {
            Ok(mut panes) => {
                // Publish the pane list right away with fallback icons.
                {
                    let mut guard = self.cache.write().expect("settings cache not poisoned");
                    *guard = panes.clone();
                }

                // Render and cache SF Symbol icons for each pane.
                let valid_keys = cache_pane_icons(icon_cache, &*self.discovery, &mut panes);
                icon_cache.cleanup("system-preferences", &valid_keys);

                // Swap in icon-enriched entries.
                let mut guard = self.cache.write().expect("settings cache not poisoned");
                *guard = panes;
            }
            Err(e) => {
                log::warn!("settings pane discovery failed: {e:#}");
            }
        }
        Ok(())
    }
}

/// What a pane entry does: open the pane with the given id.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Command {
    OpenPane(String),
}

/// Enter opens the pane.
fn pane_actions(pane_id: &str) -> EntryActions<Command> {
    EntryActions::new().primary("Open", Command::OpenPane(pane_id.to_string()))
}

impl Search for SystemPreferencesGadget {
    type Command = Command;

    fn entries(&self) -> Vec<CatalogEntry<Command>> {
        let cache = self.cache.read().expect("settings cache not poisoned");

        cache
            .iter()
            .map(|pane| CatalogEntry {
                id: pane.id.clone(),
                title: pane.name.clone(),
                subtitle: Some("System Settings".into()),
                icon: Some(
                    pane.icon_path
                        .as_ref()
                        .map(|p| EntryIcon::AssetIcon(p.clone()))
                        .unwrap_or_else(|| EntryIcon::HeroIcon("cog-6-tooth".into())),
                ),
                keywords: vec!["settings".into(), "preferences".into(), "system".into()],
                actions: pane_actions(&pane.id),
            })
            .collect()
    }

    fn execute(&self, command: Command) -> anyhow::Result<NativeOutcome> {
        let Command::OpenPane(pane_id) = command;
        let url = self
            .discovery
            .pane_url(&pane_id)
            .context("resolve the settings pane")?;
        self.caps
            .opener()
            .open_url(&url, &OpenLimit::within(OPEN_WAIT))
            .context("open settings pane")?;
        Ok(NativeOutcome::dismiss())
    }
}

#[cfg(test)]
#[path = "system_preferences_tests.rs"]
mod tests;
