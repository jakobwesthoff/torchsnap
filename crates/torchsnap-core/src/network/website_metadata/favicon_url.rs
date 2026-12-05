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

use crate::storage::StorageKey;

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

    fn key() -> String {
        StorageKey::new("https://example.test/icon.png").to_string()
    }

    #[test]
    fn a_url_the_service_formats_parses_back_to_its_key_and_extension() {
        let key = key();
        for extension in HOST_FAVICON_EXTENSIONS {
            let url = host_favicon_url(&key, extension);
            assert_eq!(
                parse_host_favicon_url(&url),
                Some((key.as_str(), extension))
            );
        }
    }

    #[test]
    fn a_url_of_any_other_shape_does_not_parse() {
        let key = key();
        let upper = key.to_uppercase();
        let cases = [
            "torchsnap-favicon://localhost/a.png".to_string(),
            "torchsnap-favicon://localhost/aé.png".to_string(),
            "torchsnap-favicon://localhost/../../x.png".to_string(),
            format!("torchsnap-favicon://localhost/{key}/../../x.png"),
            format!("torchsnap-favicon://localhost//etc/{key}.png"),
            format!("torchsnap-favicon://localhost/{upper}.png"),
            format!("torchsnap-favicon://localhost/{}.png", &key[..63]),
            format!("torchsnap-favicon://localhost/{key}0.png"),
            format!("torchsnap-favicon://localhost/{key}.exe"),
            format!("torchsnap-favicon://localhost/{key}.png?x"),
            format!("torchsnap-favicon://localhost/{key}"),
            format!("torchsnap-favicon://other/{key}.png"),
            format!("torchsnap-favicon://{key}.png"),
            format!("https://localhost/{key}.png"),
            String::new(),
        ];
        for url in cases {
            assert_eq!(parse_host_favicon_url(&url), None, "{url}");
        }
    }
}
