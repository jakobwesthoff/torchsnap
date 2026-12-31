// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::Path;

use torchsnap_gadget_manifest::{GadgetIcon, Manifest};
use torchsnap_gadget_sdk::testing;

use super::*;

#[test]
fn strings_are_the_ones_settings_lists() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("manifest.toml");
    let text = std::fs::read_to_string(path).expect("the manifest is readable");

    let gadget = Manifest::parse(&text).expect("the manifest parses").gadget;

    assert_eq!(gadget.name, "Clipboard");
    assert_eq!(
        gadget.description,
        "Clipboard history with search and paste"
    );
    assert!(
        matches!(&gadget.icon, GadgetIcon::Hero(name) if name == "clipboard-document-list"),
        "{:?}",
        gadget.icon
    );
}

#[test]
fn the_gadget_starts_with_its_manifest() {
    testing::start::<ClipboardGadget>().expect("the gadget starts");
}
