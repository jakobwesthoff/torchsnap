// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn app_path_for_identifier_finds_finder() {
    let path = app_path_for_identifier("com.apple.finder")
        .expect("Finder should be installed on this machine");
    assert!(
        path.contains(".app"),
        "path should point at an app bundle: {path}"
    );
}

#[test]
fn app_path_for_identifier_returns_none_for_unknown_bundle() {
    let path = app_path_for_identifier("com.example.definitely-not-installed-abc123");
    assert!(path.is_none());
}

#[test]
fn icon_image_for_path_returns_nonzero_image_for_finder() {
    let path = app_path_for_identifier("com.apple.finder").expect("Finder installed");
    let image = icon_image_for_path(&path)
        .expect("icon extraction should not error")
        .expect("Finder should have an icon");
    assert!(image.width() > 0 && image.height() > 0);
}
