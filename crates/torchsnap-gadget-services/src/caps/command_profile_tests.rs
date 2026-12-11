// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::Path;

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

#[test]
fn the_linux_profile_spawns_in_the_run_directory() {
    let profile = CommandProfile::linux(
        PathBuf::from("/run/user/1000/app.torchsnap"),
        Path::new("/home/ada"),
    );

    assert_eq!(
        profile.spawn_base,
        PathBuf::from("/run/user/1000/app.torchsnap")
    );
}

#[test]
fn the_linux_search_path_lists_the_user_owned_folders_last_below_the_home_folder() {
    let profile = CommandProfile::linux(PathBuf::from("/run"), Path::new("/home/ada"));

    assert_eq!(
        profile.search_path,
        "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin:/snap/bin:\
         /var/lib/flatpak/exports/bin:/home/linuxbrew/.linuxbrew/bin:\
         /home/ada/.local/bin:/home/ada/.local/share/flatpak/exports/bin"
    );
}

#[test]
fn the_linux_profile_inherits_the_session_keys_next_to_the_locale() {
    let profile = CommandProfile::linux(PathBuf::from("/run"), Path::new("/home/ada"));

    for key in [
        "LANG",
        "LANGUAGE",
        "TZ",
        "LC_ALL",
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XAUTHORITY",
        "DBUS_SESSION_BUS_ADDRESS",
        "XDG_RUNTIME_DIR",
    ] {
        assert!(profile.inherits(key.as_ref()), "{key} should pass");
    }
    for key in [
        "__CF_USER_TEXT_ENCODING",
        "XDG_CONFIG_HOME",
        "XDG_SESSION_ID",
    ] {
        assert!(!profile.inherits(key.as_ref()), "{key} should not pass");
    }
}

#[test]
fn the_macos_profile_passes_no_session_key() {
    let profile = CommandProfile::macos(PathBuf::from("/tmp"));

    for key in ["DISPLAY", "WAYLAND_DISPLAY", "DBUS_SESSION_BUS_ADDRESS"] {
        assert!(!profile.inherits(key.as_ref()), "{key} should not pass");
    }
}
