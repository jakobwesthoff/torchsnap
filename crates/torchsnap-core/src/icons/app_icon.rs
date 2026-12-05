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
// application's on-disk location via the platform layer, then
// asks the cache for an icon, extracting one only on a cold
// miss or after the application has been updated.
// =========================================================

use std::path::Path;
use std::sync::Arc;

use image::DynamicImage;

use crate::storage::StorageKey;

use super::IconCache;

/// Resolves application identifiers to cached icon paths on
/// behalf of WASM gadgets holding the `app-icons` permission.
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
/// (mirroring the app-launcher's `path:bundle_id` key) so that an
/// application relocated to a new path re-extracts its icon;
/// mtime-based staleness in `IconCache` handles in-place updates.
fn resolve_with(
    cache: &IconCache,
    gadget_id: &str,
    identifier: &str,
    lookup: impl FnOnce(&str) -> Option<String>,
    extract: impl FnOnce(&str) -> anyhow::Result<Option<DynamicImage>>,
) -> Option<String> {
    let path = lookup(identifier)?;
    let mtime = super::source_mtime(Path::new(&path));
    let key = StorageKey::new(&format!("app-icon:{identifier}:{path}"));
    cache.ensure_icon(gadget_id, &key, mtime, || extract(&path))
}

impl crate::wasm::bindings::ResolveAppIcon for AppIconResolver {
    fn resolve(&self, gadget_id: &str, identifier: &str) -> Option<String> {
        resolve_with(
            &self.cache,
            gadget_id,
            identifier,
            crate::platform::app_path_for_identifier,
            crate::platform::icon_image_for_path,
        )
    }
}

#[cfg(test)]
#[path = "app_icon_tests.rs"]
mod tests;
