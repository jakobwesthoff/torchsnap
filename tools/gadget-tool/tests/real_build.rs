// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One bundle with the real cargo: a gadget outside the repository that
//! depends on the repository's SDK by path, built for `wasm32-wasip2`
//! and packed.
//!
//! It needs the `wasm32-wasip2` target installed, as `just build-gadgets`
//! does, and compiles the SDK once into a target directory of its own.

mod common;

use std::fs;
use std::path::PathBuf;

use common::{MANIFEST, Sandbox, member_bytes, write};
use torchsnap_gadget_manifest::api::GADGET_PACKAGE_API;
use torchsnap_gadget_tool::inspect::api_of_wit;
use torchsnap_gadget_tool::{Options, bundle};

fn repository_sdk() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../gadgets/gadget-sdk")
}

#[test]
fn a_gadget_outside_the_repository_bundles_with_the_real_cargo() {
    let sdk = fs::canonicalize(repository_sdk()).expect("the SDK is in the repository");
    let sandbox = Sandbox::new();
    let dir = sandbox.root.join("demo");
    write(
        &dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"demo-gadget\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n\
             [lib]\ncrate-type = [\"cdylib\"]\n\n[dependencies]\n\
             torchsnap-gadget-sdk = {{ path = \"{}\" }}\n\n[workspace]\n",
            sdk.display()
        ),
    );
    write(&dir.join("src/lib.rs"), "");
    write(&dir.join("manifest.toml"), MANIFEST);

    let bundled = bundle(&dir, &Options::from_environment()).expect("the gadget bundles");

    let wit = fs::read_to_string(sdk.join("wit/torchsnap-gadget.wit")).expect("the WIT file");
    let declared = api_of_wit(&wit, &sdk.join("wit/torchsnap-gadget.wit")).expect("a package line");
    assert_eq!(bundled.api, declared);
    assert_eq!(bundled.api, GADGET_PACKAGE_API.track());

    let component = fs::read(&bundled.wasm).expect("the component was copied");
    assert_eq!(&component[..4], b"\0asm", "a WebAssembly binary");
    assert_eq!(
        member_bytes(&bundled.archive, "demo_gadget.wasm"),
        component
    );
    let manifest = fs::read_to_string(dir.join("manifest.toml")).expect("manifest read");
    assert!(
        manifest.contains(&format!("api = \"{declared}\"")),
        "{manifest}"
    );
}
