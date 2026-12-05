// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The SDK crate, the model crate and both WIT packages carry one
//! version (ADR 56, amended by ADR 100), so a WIT bump that forgets a
//! crate fails here.

/// The version on the `package` line of a WIT file.
fn wit_package_version(wit: &str, package: &str) -> String {
    let prefix = format!("package {package}@");
    wit.lines()
        .find_map(|line| line.strip_prefix(prefix.as_str()))
        .unwrap_or_else(|| panic!("the WIT file names its package {package}"))
        .trim_end_matches(';')
        .to_owned()
}

/// The `[package] version` of a crate manifest.
fn crate_version(manifest: &str) -> String {
    let manifest: toml::Table = manifest.parse().expect("the crate manifest is TOML");
    manifest["package"]["version"]
        .as_str()
        .expect("the crate manifest has a package version")
        .to_owned()
}

#[test]
fn the_sdk_the_model_crates_and_both_wit_packages_share_one_version() {
    let sdk = env!("CARGO_PKG_VERSION").to_owned();
    let model = crate_version(include_str!("../../gadget-ui/Cargo.toml"));
    let kit = crate_version(include_str!("../../ui-kit/Cargo.toml"));
    let gadget_wit = wit_package_version(
        include_str!("../wit/torchsnap-gadget.wit"),
        "torchsnap:gadget",
    );
    let host_wit = wit_package_version(include_str!("../wit/deps/host/host.wit"), "torchsnap:host");

    assert_eq!(
        [&sdk, &model, &kit, &host_wit],
        [&gadget_wit, &gadget_wit, &gadget_wit, &gadget_wit],
        "SDK, model crate, kit and torchsnap:host against torchsnap:gadget"
    );
}
