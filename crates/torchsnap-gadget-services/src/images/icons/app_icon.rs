// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// App Icon Resolver
//
// Turns a platform-native application identifier (a bundle
// identifier on macOS) into the path of a cached, host-rendered
// icon file. Sits between the WASM bridge's `ResolveAppIcon`
// trait and the shared `IconCache`: it looks up the
// application's on-disk location through the cache's `AppLookup`,
// then asks the cache for an icon, extracting one only on a cold
// miss or after the application has been updated.
// =========================================================

use std::path::Path;
use std::sync::Arc;

use image::DynamicImage;

use torchsnap_gadget_manifest::GadgetId;
use torchsnap_storage::StorageKey;

use super::{CachedIcon, IconCache};

/// Resolves a platform-native application identifier (on macOS a
/// bundle identifier) to the cached icon of that application. Returns
/// `None` when the identifier can't be resolved to an installed
/// application.
pub trait ResolveAppIcon {
    fn resolve(&self, gadget_id: &GadgetId, identifier: &str) -> Option<CachedIcon>;
}

/// The two platform questions behind an application icon. The embedding
/// application answers them, so that icon caching needs no platform code.
pub trait AppLookup: Send + Sync {
    /// The on-disk location of the application with this identifier, or
    /// `None` when none is installed.
    fn path_for_identifier(&self, identifier: &str) -> Option<String>;

    /// The system-composited icon of the application at `path`.
    fn icon_for_path(&self, path: &str) -> anyhow::Result<Option<DynamicImage>>;

    /// The icon theme `icon_for_path` draws from now, `None` where icons
    /// have no theme.
    fn icon_theme(&self) -> Option<String>;
}

/// Resolves application identifiers to cached icons on
/// behalf of WASM gadgets holding the `app-icons` permission.
///
/// Without an [`AppLookup`] on the cache no identifier resolves.
#[derive(Clone)]
pub struct AppIconResolver {
    cache: Arc<IconCache>,
}

impl AppIconResolver {
    pub fn new(cache: Arc<IconCache>) -> Self {
        Self { cache }
    }
}

/// Core resolution logic, parameterized over the platform lookup
/// and extraction steps so tests can inject fakes without
/// touching real application bundles.
///
/// The cache key combines the identifier with its resolved path
/// (the `launchables` adapter keys an application's icon the same way) so that an
/// application relocated to a new path re-extracts its icon, and with
/// the icon theme so that a theme change does; mtime-based staleness in
/// `IconCache` handles in-place updates.
fn resolve_with(
    cache: &IconCache,
    gadget_id: &GadgetId,
    identifier: &str,
    theme: Option<&str>,
    lookup: impl FnOnce(&str) -> Option<String>,
    extract: impl FnOnce(&str) -> anyhow::Result<Option<DynamicImage>>,
) -> Option<CachedIcon> {
    let path = lookup(identifier)?;
    let mtime = super::source_mtime(Path::new(&path));
    let mut source = format!("app-icon:{identifier}:{path}");
    if let Some(theme) = theme {
        source = format!("{source}:{theme}");
    }
    let key = StorageKey::new(&source);
    cache.ensure_icon(gadget_id, &key, mtime, || extract(&path))
}

impl ResolveAppIcon for AppIconResolver {
    fn resolve(&self, gadget_id: &GadgetId, identifier: &str) -> Option<CachedIcon> {
        let lookup = self.cache.app_lookup()?;
        resolve_with(
            &self.cache,
            gadget_id,
            identifier,
            lookup.icon_theme().as_deref(),
            |identifier| lookup.path_for_identifier(identifier),
            |path| lookup.icon_for_path(path),
        )
    }
}

#[cfg(test)]
#[path = "app_icon_tests.rs"]
mod tests;
