// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The API a gadget is stamped with is the one of the SDK it resolves.

mod common;

use std::path::Path;

use common::{Build, MANIFEST, Sandbox, fake_sdk, gadget, stub_cargo, write};
use torchsnap_gadget_tool::Error;
use torchsnap_gadget_tool::inspect;

/// The real cargo's answer, through the stub so it runs without a rustc
/// wrapper. `inspect::sdk_api` asks cargo nothing but `metadata`.
fn sdk_api(cargo_toml: &Path) -> Result<String, Error> {
    let stub = tempfile::TempDir::new().expect("a temporary directory");
    let cargo = stub_cargo(stub.path(), Build::Silent);
    inspect::sdk_api(cargo.as_os_str(), cargo_toml)
}

#[test]
fn a_gadget_gets_the_api_of_the_sdk_it_resolves() {
    let sandbox = Sandbox::new();
    let sdk = fake_sdk(&sandbox.root, "1.12.4");
    let dir = gadget(&sandbox.root, "demo", &sdk, MANIFEST);
    assert_eq!(sdk_api(&dir.join("Cargo.toml")).expect("resolves"), "1.12");
}

#[test]
fn another_sdk_gives_another_api() {
    let sandbox = Sandbox::new();
    let sdk = fake_sdk(&sandbox.root, "0.3.0");
    let dir = gadget(&sandbox.root, "demo", &sdk, MANIFEST);
    assert_eq!(sdk_api(&dir.join("Cargo.toml")).expect("resolves"), "0.3");
}

#[test]
fn the_sdk_may_sit_in_the_workspace_beside_the_gadget() {
    let sandbox = Sandbox::new();
    let sdk = fake_sdk(&sandbox.root, "0.7.1");
    let dir = gadget(&sandbox.root, "demo", &sdk, MANIFEST);
    // A virtual workspace over both, as `gadgets/` is in the repository.
    let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).expect("read");
    write(
        &dir.join("Cargo.toml"),
        manifest.replace("[workspace]\n", ""),
    );
    write(
        &sandbox.root.join("Cargo.toml"),
        "[workspace]\nmembers = [\"sdk\", \"demo\"]\nresolver = \"3\"\n",
    );
    assert_eq!(sdk_api(&dir.join("Cargo.toml")).expect("resolves"), "0.7");
}

#[test]
fn a_renamed_dependency_still_names_the_sdk() {
    let sandbox = Sandbox::new();
    let sdk = fake_sdk(&sandbox.root, "0.4.0");
    let dir = gadget(&sandbox.root, "demo", &sdk, MANIFEST);
    let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).expect("read");
    write(
        &dir.join("Cargo.toml"),
        manifest.replace(
            "torchsnap-gadget-sdk = {",
            "sdk = { package = \"torchsnap-gadget-sdk\",",
        ),
    );
    assert_eq!(sdk_api(&dir.join("Cargo.toml")).expect("resolves"), "0.4");
}

#[test]
fn a_gadget_without_the_sdk_is_refused() {
    let sandbox = Sandbox::new();
    let sdk = fake_sdk(&sandbox.root, "0.4.0");
    let dir = gadget(&sandbox.root, "demo", &sdk, MANIFEST);
    write(
        &dir.join("Cargo.toml"),
        "[package]\nname = \"demo-gadget\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n",
    );
    let error = sdk_api(&dir.join("Cargo.toml")).expect_err("no sdk");
    assert!(matches!(error, Error::NoSdk), "{error}");
    assert!(
        error.to_string().contains("torchsnap-gadget-sdk"),
        "{error}"
    );
}

#[test]
fn an_sdk_without_a_package_line_is_refused() {
    let sandbox = Sandbox::new();
    let sdk = fake_sdk(&sandbox.root, "0.4.0");
    write(&sdk.join("wit/torchsnap-gadget.wit"), "interface x {}\n");
    let dir = gadget(&sandbox.root, "demo", &sdk, MANIFEST);
    let error = sdk_api(&dir.join("Cargo.toml")).expect_err("no package line");
    assert!(matches!(error, Error::NoPackageLine { .. }), "{error}");
    assert!(
        error.to_string().contains("torchsnap-gadget.wit"),
        "{error}"
    );
}

#[test]
fn an_sdk_without_its_wit_file_is_refused() {
    let sandbox = Sandbox::new();
    let sdk = fake_sdk(&sandbox.root, "0.4.0");
    std::fs::remove_file(sdk.join("wit/torchsnap-gadget.wit")).expect("removed");
    let dir = gadget(&sandbox.root, "demo", &sdk, MANIFEST);
    let error = sdk_api(&dir.join("Cargo.toml")).expect_err("no wit file");
    assert!(matches!(error, Error::Read { .. }), "{error}");
}

#[test]
fn a_directory_without_a_cargo_manifest_is_a_metadata_error() {
    let sandbox = Sandbox::new();
    let error = sdk_api(&sandbox.root.join("Cargo.toml")).expect_err("no manifest");
    assert!(matches!(error, Error::Metadata { .. }), "{error}");
}
