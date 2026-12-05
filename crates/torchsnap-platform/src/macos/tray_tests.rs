// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

const TEMPLATE: &[u8] = include_bytes!("../../../../assets/tray-icon/tray-icon-template.png");

#[test]
fn decodes_the_template_icon() {
    assert!(decode_icon(TEMPLATE).is_ok());
}

#[test]
fn refuses_bytes_that_are_not_a_png() {
    let error = decode_icon(b"not a png").expect_err("the bytes are no PNG");
    let text = format!("{error:#}");
    assert!(
        text.starts_with("decode the PNG: "),
        "the step comes first, then the decoder's reason: {text}"
    );
}

#[test]
fn a_menu_entry_names_the_item_whose_accelerator_is_malformed() {
    let item = TrayMenuItem::Item {
        id: "quit".into(),
        label: "Quit".into(),
        accelerator: Some("Nonsense+++".into()),
    };
    let error = build_entry(&item)
        .err()
        .expect("the accelerator does not parse");
    assert!(
        format!("{error:#}").starts_with("parse the accelerator of quit: "),
        "{error:#}"
    );
}

#[test]
fn the_quit_accelerator_parses() {
    assert!("CmdOrCtrl+Q".parse::<Accelerator>().is_ok());
    assert!("Nonsense+++".parse::<Accelerator>().is_err());
}
