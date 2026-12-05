// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The application icon of a bundle identifier, through the real macOS
//! platform layer.

#![cfg(target_os = "macos")]

use std::sync::Arc;

use tempfile::TempDir;
use torchsnap_core::icons::{AppIconResolver, IconCache, ResolveAppIcon as _};
use torchsnap_core::platform::PlatformAppLookup;

/// End-to-end check against the real macOS platform layer:
/// resolves Finder's bundle identifier, extracts its real
/// icon, and caches it through a temp-dir-backed `IconCache`.
#[test]
fn app_icon_resolver_resolves_finder_via_real_platform_functions() {
    let tmp = TempDir::new().expect("temp dir");
    let cache = Arc::new(
        IconCache::new(tmp.path().to_path_buf()).with_app_lookup(Arc::new(PlatformAppLookup)),
    );
    let resolver = AppIconResolver::new(cache);

    let path = resolver
        .resolve("test-gadget", "com.apple.finder")
        .expect("Finder icon should resolve on this machine");

    assert!(path.ends_with(".webp"));
    assert!(std::path::Path::new(&path).exists());
}
