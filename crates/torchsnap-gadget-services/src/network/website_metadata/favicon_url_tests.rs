// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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
        let favicon = parse_host_favicon_url(&url).expect("a URL the service formats");
        assert_eq!((favicon.key(), favicon.extension()), (&*key, extension));
        assert_eq!(favicon.to_string(), format!("{key}.{extension}"));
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
