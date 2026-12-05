// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Host favicon URLs
//
// The `torchsnap-favicon://` URLs the website-metadata service puts
// into entry icons. The host that renders the icons serves them:
// `torchsnap-app` resolves the key itself.
// =========================================================

use torchsnap_storage::StorageKey;

/// URI scheme prefix used by host-issued favicons. Single
/// source of truth — the website-metadata service formats
/// output with this prefix and the WASM bridge resolver
/// recognizes it on the response path.
pub const HOST_FAVICON_SCHEME: &str = "torchsnap-favicon://";

/// Format a favicon URL for the host-owned scheme. Used by
/// `WebsiteMetadataService` to populate
/// `EntryIcon::AssetIcon(...)` with a renderable reference
/// instead of an absolute filesystem path.
pub fn host_favicon_url(key: &str, ext: &str) -> String {
    format!("{HOST_FAVICON_SCHEME}localhost/{key}.{ext}")
}

/// The file extensions the favicon store writes: `webp` for converted
/// rasters, the rest from the content type of a favicon kept as sent.
pub const HOST_FAVICON_EXTENSIONS: [&str; 7] = ["webp", "svg", "png", "ico", "jpg", "gif", "bin"];

/// The key and extension of a host favicon URL, or `None` when `url` is
/// not exactly `torchsnap-favicon://localhost/<64 hex>.<extension>` with
/// an extension the store writes. A gadget can put any text behind the
/// scheme, so nothing but this shape reaches the cache directory.
pub fn parse_host_favicon_url(url: &str) -> Option<(&str, &str)> {
    let file_name = url
        .strip_prefix(HOST_FAVICON_SCHEME)?
        .strip_prefix("localhost/")?;
    let (key, extension) = file_name.rsplit_once('.')?;
    StorageKey::parse(key)?;
    HOST_FAVICON_EXTENSIONS
        .contains(&extension)
        .then_some((key, extension))
}

#[cfg(test)]
#[path = "favicon_url_tests.rs"]
mod tests;
