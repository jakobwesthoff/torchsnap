// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn the_macos_profile_keeps_the_values_macos_always_had() {
    let profile = CommandProfile::macos(PathBuf::from("/var/folders/xy/T"));

    assert_eq!(
        profile.search_path,
        "/usr/bin:/bin:/usr/sbin:/sbin:/usr/local/bin:/opt/homebrew/bin"
    );
    assert_eq!(profile.spawn_base, PathBuf::from("/var/folders/xy/T"));
    assert_eq!(
        profile.inherited_keys,
        ["LANG", "LANGUAGE", "TZ", "__CF_USER_TEXT_ENCODING"]
    );
}

#[test]
fn a_profile_inherits_its_keys_and_every_locale_category() {
    let profile = CommandProfile::macos(PathBuf::from("/tmp"));

    for key in [
        "LANG",
        "TZ",
        "__CF_USER_TEXT_ENCODING",
        "LC_ALL",
        "LC_CTYPE",
    ] {
        assert!(profile.inherits(key.as_ref()), "{key} should pass");
    }
    for key in ["DISPLAY", "PATH", "HOME", "LCX", "SSH_AUTH_SOCK"] {
        assert!(!profile.inherits(key.as_ref()), "{key} should not pass");
    }
}
