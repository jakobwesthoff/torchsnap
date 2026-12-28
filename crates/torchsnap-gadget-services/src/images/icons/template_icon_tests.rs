// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::{Path, PathBuf};

use super::TemplateIcon;

#[test]
fn a_template_icon_gives_back_its_file() {
    let svg = "/usr/share/icons/hicolor/symbolic/apps/display-symbolic.svg";
    let icon = TemplateIcon::new(PathBuf::from(svg)).expect("an absolute path");
    assert_eq!(icon.file(), Path::new(svg));
}

#[test]
fn a_relative_path_is_no_template_icon() {
    assert_eq!(TemplateIcon::new(PathBuf::from("icons/a.svg")), None);
    assert_eq!(TemplateIcon::new(PathBuf::new()), None);
}
