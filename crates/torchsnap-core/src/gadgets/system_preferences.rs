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

use crate::caps::{CapRequest, OpenerPermissions, ProvisionedCaps};
use crate::commands::types::{CatalogEntry, EntryActions, EntryIcon, NativeOutcome};
use crate::host::{OPEN_WAIT, OpenLimit};
use crate::icons::IconCache;
use crate::platform::settings_discovery::{SettingsDiscovery, SettingsPane};
use crate::storage::StorageKey;

use super::{Gadget, Search};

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
pub fn metadata() -> super::GadgetMetadata {
    super::GadgetMetadata {
        id: "system-preferences",
        label: "System Settings",
        description: "Search and open macOS System Settings panes",
        icon: "heroicons:cog-8-tooth",
    }
}

#[cfg(test)]
mod metadata_tests {
    use super::metadata;
    use crate::gadgets::GadgetMetadata;

    #[test]
    fn strings_are_the_ones_settings_lists() {
        assert_eq!(
            metadata(),
            GadgetMetadata {
                id: "system-preferences",
                label: "System Settings",
                description: "Search and open macOS System Settings panes",
                icon: "heroicons:cog-8-tooth",
            }
        );
    }
}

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
mod tests {
    use super::*;
    use crate::host::HostError;
    use crate::platform::settings_discovery::SettingsDiscoveryError;
    use std::sync::Mutex;
    use std::time::Instant;

    use crate::caps::OpenerCap;
    use crate::commands::types::Action;

    #[test]
    fn pane_opens_on_enter() {
        let actions = pane_actions("com.apple.Wi-Fi-Settings.extension");
        assert_eq!(
            actions.primary,
            Some(Action::labeled(
                "Open",
                Command::OpenPane("com.apple.Wi-Fi-Settings.extension".into())
            ))
        );
        assert_eq!(actions.iter().count(), 1);
    }

    /// Discovery stand-in: every pane opens as `fake:<id>` unless it
    /// is told to fail.
    struct FakeDiscovery {
        opens: bool,
    }

    impl SettingsDiscovery for FakeDiscovery {
        fn discover(&self) -> Result<Vec<SettingsPane>, SettingsDiscoveryError> {
            Ok(Vec::new())
        }

        fn icon(
            &self,
            _source: &std::path::Path,
        ) -> Result<Option<image::DynamicImage>, SettingsDiscoveryError> {
            Ok(None)
        }

        fn pane_url(&self, pane_id: &str) -> Result<String, SettingsDiscoveryError> {
            if self.opens {
                Ok(format!("fake:{pane_id}"))
            } else {
                Err(SettingsDiscoveryError::PaneUrl(
                    format!("cannot open {pane_id}").into(),
                ))
            }
        }
    }

    /// A gadget whose opener records the URLs it is asked to open.
    fn gadget_with(discovery: FakeDiscovery) -> (SystemPreferencesGadget, Arc<Mutex<Vec<String>>>) {
        let opened = Arc::new(Mutex::new(Vec::new()));
        let recorder = Arc::clone(&opened);
        let opener = OpenerCap::from_closures(
            OpenerPermissions {
                schemes: vec!["*".into()],
                open_path: false,
                reveal_path: false,
            },
            Box::new(move |url: &str, _: &crate::host::OpenLimit| {
                recorder
                    .lock()
                    .expect("recorder not poisoned")
                    .push(url.to_string());
                Ok(())
            }),
            Box::new(|_, _| Err(HostError::OpenPath("open_path unused".into()))),
            Box::new(|_, _| Err(HostError::RevealPath("reveal_path unused".into()))),
        );
        let caps = ProvisionedCaps {
            opener: Some(Arc::new(opener)),
            http: None,
            filesystem: None,
            command: None,
            clipboard: None,
            sql_storage: None,
            website_metadata: None,
            icon_cache: None,
            settings: None,
            frecency: None,
            path_resolver: None,
        };
        (
            SystemPreferencesGadget::new(Arc::new(caps), discovery),
            opened,
        )
    }

    #[test]
    fn executing_opens_the_url_the_platform_names() {
        let (gadget, opened) = gadget_with(FakeDiscovery { opens: true });

        let outcome = gadget
            .execute(Command::OpenPane("network".into()))
            .expect("the pane opens");

        assert_eq!(outcome, NativeOutcome::dismiss());
        assert_eq!(
            *opened.lock().expect("recorder not poisoned"),
            ["fake:network"]
        );
    }

    #[test]
    fn a_pane_waits_for_the_system_at_most_open_wait() {
        let limits = Arc::new(Mutex::new(Vec::new()));
        let keep = Arc::clone(&limits);
        let opener = OpenerCap::from_closures(
            OpenerPermissions {
                schemes: vec!["*".into()],
                open_path: false,
                reveal_path: false,
            },
            Box::new(move |_: &str, limit: &OpenLimit| {
                keep.lock()
                    .expect("the limits are not poisoned")
                    .push(limit.clone());
                Ok(())
            }),
            Box::new(|_, _| Err(HostError::OpenPath("open_path unused".into()))),
            Box::new(|_, _| Err(HostError::RevealPath("reveal_path unused".into()))),
        );
        let caps = ProvisionedCaps {
            opener: Some(Arc::new(opener)),
            http: None,
            filesystem: None,
            command: None,
            clipboard: None,
            sql_storage: None,
            website_metadata: None,
            icon_cache: None,
            settings: None,
            frecency: None,
            path_resolver: None,
        };
        let gadget = SystemPreferencesGadget::new(Arc::new(caps), FakeDiscovery { opens: true });

        let before = Instant::now();
        gadget
            .execute(Command::OpenPane("network".into()))
            .expect("the pane opens");
        let after = Instant::now();

        let limits = limits.lock().expect("the limits are not poisoned");
        assert_eq!(limits.len(), 1, "one open reached the opener");
        assert!(limits[0].cancel.is_none(), "nothing cancels the open");
        let deadline = limits[0].deadline.expect("the open has a deadline");
        assert!(
            before + OPEN_WAIT <= deadline && deadline <= after + OPEN_WAIT,
            "the deadline is OPEN_WAIT after the call"
        );
    }

    #[test]
    fn a_pane_the_platform_cannot_open_fails_without_opening_anything() {
        let (gadget, opened) = gadget_with(FakeDiscovery { opens: false });

        let error = gadget
            .execute(Command::OpenPane("network".into()))
            .expect_err("the platform refuses the pane");

        assert!(format!("{error:#}").contains("cannot open network"));
        assert!(opened.lock().expect("recorder not poisoned").is_empty());
    }

    #[test]
    fn a_refused_open_names_the_step_and_shows_what_the_host_reported() {
        let opener = OpenerCap::from_closures(
            OpenerPermissions {
                schemes: vec!["*".into()],
                open_path: false,
                reveal_path: false,
            },
            Box::new(|_, _| Err(HostError::OpenUrl("no handler".into()))),
            Box::new(|_, _| Ok(())),
            Box::new(|_, _| Ok(())),
        );
        let caps = ProvisionedCaps {
            opener: Some(Arc::new(opener)),
            http: None,
            filesystem: None,
            command: None,
            clipboard: None,
            sql_storage: None,
            website_metadata: None,
            icon_cache: None,
            settings: None,
            frecency: None,
            path_resolver: None,
        };
        let gadget = SystemPreferencesGadget::new(Arc::new(caps), FakeDiscovery { opens: true });

        let error = gadget
            .execute(Command::OpenPane("network".into()))
            .expect_err("the opener refuses");

        assert_eq!(
            format!("{error:#}"),
            "open settings pane: backend failure: no handler"
        );
    }
}
