// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Every gadget of the repository carries the gadget API of the SDK it
//! builds against, as `cargo torchsnap build` writes it, and no key the
//! host does not read.

use std::fs;
use std::path::PathBuf;

use torchsnap_gadget_manifest::Manifest;
use torchsnap_gadget_tool::inspect::api_of_wit;

fn gadgets() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../gadgets")
}

#[test]
fn every_gadget_manifest_of_the_repository_carries_the_current_api() {
    let wit = gadgets().join("gadget-sdk/wit/torchsnap-gadget.wit");
    let current = api_of_wit(&fs::read_to_string(&wit).expect("the SDK's WIT file"), &wit)
        .expect("the WIT file has a package line");

    let mut checked = Vec::new();
    for entry in fs::read_dir(gadgets()).expect("the gadgets directory") {
        let path = entry
            .expect("a directory entry")
            .path()
            .join("manifest.toml");
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let manifest = Manifest::parse(&text)
            .unwrap_or_else(|error| panic!("{} does not parse: {error}", path.display()));
        assert_eq!(
            manifest.gadget.api.as_deref(),
            Some(current.as_str()),
            "{}",
            path.display()
        );
        assert!(
            manifest.unknown_keys.is_empty(),
            "{}: {:?}",
            path.display(),
            manifest.unknown_keys
        );
        checked.push(manifest.gadget.id.as_str().to_owned());
    }
    // A listing that found nothing would pass the loop above.
    assert!(checked.contains(&"hello-world".to_owned()), "{checked:?}");
}
