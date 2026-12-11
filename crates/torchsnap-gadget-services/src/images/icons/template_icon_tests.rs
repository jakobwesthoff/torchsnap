// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::Path;

use super::{template_icon_file, template_icon_url};

#[test]
fn a_template_icons_url_gives_back_its_file() {
    let svg = Path::new("/usr/share/icons/hicolor/symbolic/apps/display-symbolic.svg");
    let url = template_icon_url(svg);
    assert_eq!(
        url,
        "torchsnap-template-icon:///usr/share/icons/hicolor/symbolic/apps/display-symbolic.svg"
    );
    assert_eq!(template_icon_file(&url), Some(svg));
}

#[test]
fn other_icons_and_relative_paths_are_no_template_icons() {
    assert_eq!(template_icon_file("/usr/share/icons/display.svg"), None);
    assert_eq!(
        template_icon_file("torchsnap-favicon://localhost/key.png"),
        None
    );
    assert_eq!(
        template_icon_file("torchsnap-template-icon://icons/a.svg"),
        None
    );
}
