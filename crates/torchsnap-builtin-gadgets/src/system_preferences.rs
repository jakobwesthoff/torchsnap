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
// only changes on OS updates. The settings page has a "Rescan now"
// button that runs the start's discovery again.
//
// Actions:
//   - Open (primary): open the settings pane
// =========================================================

use std::collections::HashSet;
use std::sync::{Arc, LazyLock, Mutex, PoisonError, RwLock};
use torchsnap_ui_kit::Icon;

use torchsnap_gadget_manifest::permissions::OpenerPermissionsDef;
use torchsnap_gadget_manifest::{GadgetId, ItemId};

use anyhow::Context;

use crate::platform::icon::{entry_icon, icon_key};
use crate::platform::settings_discovery::{SettingsDiscovery, SettingsPane};
use torchsnap_gadget_services::caps::{CapRequest, ProvisionedCaps};
use torchsnap_gadget_services::host_api::commands::types::{
    CatalogEntry, EntryActions, NativeOutcome,
};
use torchsnap_gadget_services::host_api::host::{OPEN_TIMEOUT, OpenLimit};
use torchsnap_gadget_services::images::icons::IconCache;
use torchsnap_storage::StorageKey;

use torchsnap_base::settings::page::{ActionStyle, Item, Section, SettingsPage};
use torchsnap_gadget_services::host_api::gadget_contract::{Gadget, Search, SettingsActionReply};

/// The id of the settings page's rescan button.
/// The id of the gadget, built once from a literal that follows the id rule.
static ID: LazyLock<GadgetId> = LazyLock::new(|| {
    GadgetId::new("system-preferences").expect("a literal that follows the id rule")
});

const RESCAN_ACTION: &str = "rescan";

pub struct SystemPreferencesGadget {
    caps: Arc<ProvisionedCaps>,
    cache: Arc<RwLock<Vec<SettingsPane>>>,
    /// Held for each discovery, so a rescan pressed while the start
    /// discovers waits for it, and the start's late icon swap cannot
    /// put back the list the rescan replaced.
    discovering: Mutex<()>,
    discovery: Arc<dyn SettingsDiscovery>,
}

impl SystemPreferencesGadget {
    pub fn cap_requests() -> Vec<CapRequest> {
        vec![
            CapRequest::IconCache,
            CapRequest::Opener {
                permissions: OpenerPermissionsDef {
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
            discovering: Mutex::new(()),
            discovery: Arc::new(discovery),
        }
    }

    /// Discover the panes and replace the cached ones. The list is
    /// published at once with fallback icons, then once more with the
    /// icons drawn, so the search lists the panes without waiting for
    /// the icons. A failure keeps the cached panes. Returns how many
    /// panes the discovery found.
    fn refresh_panes(&self) -> anyhow::Result<usize> {
        // The lock guards no data, so one a panicking discovery poisoned
        // is as good as any.
        let _discovering = self
            .discovering
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let icon_cache = self.caps.icon_cache();

        let mut panes = self
            .discovery
            .discover()
            .context("run the settings pane discovery")?;
        {
            let mut guard = self.cache.write().expect("settings cache not poisoned");
            *guard = panes.clone();
        }

        let valid_keys = cache_pane_icons(icon_cache, &*self.discovery, &mut panes);
        icon_cache.cleanup(&ID, &valid_keys);

        let found = panes.len();
        let mut guard = self.cache.write().expect("settings cache not poisoned");
        *guard = panes;
        Ok(found)
    }

    /// The settings page's rescan: the start's discovery once more. The
    /// reply says how many panes it found, or why it failed.
    fn rescan(&self) -> SettingsActionReply {
        match self.refresh_panes() {
            Ok(found) => SettingsActionReply {
                message: None,
                notice: Some(found_panes(found)),
            },
            Err(e) => {
                log::warn!("settings pane rescan failed: {e:#}");
                SettingsActionReply {
                    message: Some(format!("Could not rescan the settings panes: {e:#}")),
                    notice: None,
                }
            }
        }
    }
}

/// What a rescan that found `count` panes reports.
fn found_panes(count: usize) -> String {
    match count {
        0 => "Found no settings panes".to_owned(),
        1 => "Found 1 settings pane".to_owned(),
        n => format!("Found {n} settings panes"),
    }
}

/// The settings page: the rescan button.
fn settings_page() -> SettingsPage {
    SettingsPage {
        sections: vec![Section {
            title: None,
            items: vec![Item::Action {
                label: "Rescan settings panes".to_owned(),
                description: Some(
                    "Look for new and removed System Settings panes, as after a macOS update"
                        .to_owned(),
                ),
                action: RESCAN_ACTION.to_owned(),
                style: ActionStyle::Normal,
                button: Some("Rescan now".to_owned()),
                confirm: None,
                enabled_when: Vec::new(),
            }],
        }],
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
    let theme = discovery.icon_theme();

    for pane in panes.iter_mut() {
        let key = icon_key(&pane.id, theme.as_deref());

        if let Some(path) = entry_icon(
            icon_cache,
            &ID,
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
/// The id the host registers the gadget under.
pub fn gadget_id() -> &'static GadgetId {
    &ID
}

pub fn metadata() -> torchsnap_gadget_services::host_api::gadget_contract::GadgetMetadata {
    torchsnap_gadget_services::host_api::gadget_contract::GadgetMetadata {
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
    fn id(&self) -> &GadgetId {
        &ID
    }

    // `disable()` is the default no-op, so quit does not wait for `enable()`.
    // A gadget that gains a `disable()` must drop this override.
    fn has_disable(&self) -> bool {
        false
    }

    fn enable(&self) -> anyhow::Result<()> {
        if let Err(e) = self.refresh_panes() {
            log::warn!("settings pane discovery failed: {e:#}");
        }
        Ok(())
    }

    fn settings_page(&self) -> Option<SettingsPage> {
        Some(settings_page())
    }

    /// Runs on the host's blocking pool, so the discovery it waits for
    /// does not hold up the settings window.
    fn settings_action(&self, item: &str) -> anyhow::Result<SettingsActionReply> {
        match item {
            RESCAN_ACTION => Ok(self.rescan()),
            other => anyhow::bail!("the system settings page has no action \"{other}\""),
        }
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
                id: ItemId::new(pane.id.clone()),
                title: pane.name.clone(),
                subtitle: Some("System Settings".into()),
                icon: Some(
                    pane.icon_path
                        .as_ref()
                        .map(|p| Icon::AssetIcon(p.clone()))
                        .unwrap_or_else(|| Icon::HeroIcon("cog-6-tooth".into())),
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
            .open_url(&url, &OpenLimit::within(OPEN_TIMEOUT))
            .context("open settings pane")?;
        Ok(NativeOutcome::dismiss())
    }
}

#[cfg(test)]
#[path = "system_preferences_tests.rs"]
mod tests;
