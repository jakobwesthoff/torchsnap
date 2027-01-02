// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn a_manifests_heroicon_names_a_heroicon() {
    let icon = GadgetIcon::Hero("calculator".to_owned());
    assert_eq!(picture(&icon), Picture::Hero("calculator"));
}

#[test]
fn a_manifests_image_asset_names_an_image_file() {
    let icon = GadgetIcon::Asset("assets/icon.webp".to_owned());
    assert_eq!(picture(&icon), Picture::Image);
}

#[test]
fn a_manifests_emoji_icon_names_a_character() {
    let icon = GadgetIcon::Emoji("🧮".to_owned());
    assert_eq!(picture(&icon), Picture::Emoji("🧮"));
}

#[test]
fn an_emoji_icon_without_a_character_has_no_picture() {
    let icon = GadgetIcon::Emoji(String::new());
    assert_eq!(picture(&icon), Picture::Fallback);
}

#[test]
fn a_manifests_data_url_names_an_image() {
    let icon = GadgetIcon::Data("data:image/png;base64,AAAA".to_owned());
    assert_eq!(picture(&icon), Picture::Image);
}
