// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn an_icon_the_host_has_to_load_is_a_picture() {
    for icon in [
        Icon::DataUrl("data:,".into()),
        Icon::AssetIcon("icon.png".into()),
        Icon::AppIcon("com.example".into()),
    ] {
        assert!(icon.is_picture(), "{icon:?}");
    }
    for icon in [Icon::HeroIcon("bolt".into()), Icon::Emoji("🙂".into())] {
        assert!(!icon.is_picture(), "{icon:?}");
    }
}
