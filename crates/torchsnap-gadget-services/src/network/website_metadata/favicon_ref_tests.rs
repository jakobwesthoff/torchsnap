// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn key() -> String {
    StorageKey::new("https://example.test/icon.png").to_string()
}

#[test]
fn a_reference_parses_back_to_its_key_and_extension() {
    let key = key();
    for extension in HOST_FAVICON_EXTENSIONS {
        let reference = format!("{key}.{extension}");
        let favicon = FaviconRef::parse(&reference).expect("a key and a stored extension");
        assert_eq!((favicon.key(), favicon.extension()), (&*key, extension));
        assert_eq!(favicon.to_string(), reference);
    }
}

#[test]
fn any_other_text_is_no_reference() {
    let key = key();
    let upper = key.to_uppercase();
    let cases = [
        "a.png".to_string(),
        "aé.png".to_string(),
        "../../x.png".to_string(),
        format!("{key}/../../x.png"),
        format!("/etc/{key}.png"),
        format!("{upper}.png"),
        format!("{}.png", &key[..63]),
        format!("{key}0.png"),
        format!("{key}.exe"),
        format!("{key}.png?x"),
        key.clone(),
        format!("localhost/{key}.png"),
        format!("torchsnap-favicon://localhost/{key}.png"),
        format!("https://localhost/{key}.png"),
        String::new(),
    ];
    for text in cases {
        assert_eq!(FaviconRef::parse(&text), None, "{text}");
    }
}
