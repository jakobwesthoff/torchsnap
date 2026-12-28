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
/// `Icon::AssetIcon(...)` with a renderable reference
/// instead of an absolute filesystem path.
pub fn host_favicon_url(key: &str, ext: &str) -> String {
    format!("{HOST_FAVICON_SCHEME}localhost/{key}.{ext}")
}

/// The file extensions the favicon store writes: `webp` for converted
/// rasters, the rest from the content type of a favicon kept as sent.
pub const HOST_FAVICON_EXTENSIONS: [&str; 7] = ["webp", "svg", "png", "ico", "jpg", "gif", "bin"];

/// A favicon of the host's store: the key and extension of its file. Its
/// text form is `<64 hex>.<extension>` with an extension the store writes.
/// Nothing else can be turned into one, so nothing else reaches the cache
/// directory.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FaviconRef {
    key: StorageKey,
    extension: &'static str,
}

impl FaviconRef {
    pub fn parse(file_name: &str) -> Option<Self> {
        let (key, extension) = file_name.rsplit_once('.')?;
        Some(Self {
            key: StorageKey::parse(key)?,
            extension: HOST_FAVICON_EXTENSIONS
                .into_iter()
                .find(|known| *known == extension)?,
        })
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn extension(&self) -> &'static str {
        self.extension
    }
}

impl std::fmt::Display for FaviconRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}", self.key(), self.extension)
    }
}

/// The favicon a host favicon URL names, or `None` when `url` is not
/// exactly `torchsnap-favicon://localhost/` and a favicon's file name. A
/// gadget can put any text behind the scheme.
pub fn parse_host_favicon_url(url: &str) -> Option<FaviconRef> {
    let file_name = url
        .strip_prefix(HOST_FAVICON_SCHEME)?
        .strip_prefix("localhost/")?;
    FaviconRef::parse(file_name)
}

#[cfg(test)]
#[path = "favicon_url_tests.rs"]
mod tests;
