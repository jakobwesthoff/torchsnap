// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Host favicon URLs
//
// The `torchsnap-favicon://` URLs the website-metadata service puts
// into entry icons. The host that renders the icons serves them: the
// Tauri app through a custom URI scheme (`favicon_protocol.rs`), a
// native launcher by resolving the key itself.
// =========================================================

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_favicon_url_formats_scheme_authority_and_path() {
        let url = host_favicon_url("abc123", "webp");
        assert_eq!(url, "torchsnap-favicon://localhost/abc123.webp");
    }

    #[test]
    fn host_favicon_url_uses_constant_prefix() {
        let url = host_favicon_url("k", "ext");
        assert!(url.starts_with(HOST_FAVICON_SCHEME));
    }
}
