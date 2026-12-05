// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

/// The export interfaces of a gadget that are optional, by name.
const OPTIONAL_EXPORTS: [&str; 3] = ["gadget-events", "query", "ui"];

#[test]
fn an_export_of_another_track_of_the_gadget_package_is_an_api_mismatch() {
    let newer = api::GADGET_PACKAGE_API.newer_track();
    let newer_query = format!("torchsnap:gadget/query@{newer}.0");
    for name in [
        "torchsnap:gadget/lifecycle@0.3.0",
        newer_query.as_str(),
        "torchsnap:gadget/tasks@0.1.0",
    ] {
        let mismatch = foreign_api_export(["wasi:cli/run@0.2.0", name]);
        assert!(mismatch.is_some(), "{name}");
    }
    let newer = foreign_api_export([format!("torchsnap:gadget/lifecycle@{newer}.0").as_str()])
        .expect("newer");
    assert!(newer.to_string().contains("update Torchsnap"), "{newer}");
    let older = foreign_api_export(["torchsnap:gadget/lifecycle@0.3.0"]).expect("older");
    assert!(older.to_string().contains("rebuild"), "{older}");
}

#[test]
fn exports_of_the_hosts_track_and_of_other_packages_are_no_mismatch() {
    let track = api::GADGET_PACKAGE_API.track();
    let own = [
        format!("torchsnap:gadget/lifecycle@{track}.0"),
        format!("torchsnap:gadget/lifecycle@{track}.1"),
        format!("torchsnap:gadget/lifecycle@{track}.0-rc.1"),
    ];
    let others = [
        "torchsnap:host/lifecycle@0.3.0",
        "xtorchsnap:gadget/lifecycle@0.3.0",
        "other:pkg/lifecycle@0.3.0",
        "wasi:cli/run@0.2.0",
    ];
    for name in own.iter().map(String::as_str).chain(others) {
        assert!(foreign_api_export([name]).is_none(), "{name}");
    }
}

#[test]
fn the_export_names_carry_the_package_and_its_version() {
    assert_eq!(
        export_name("query"),
        format!("torchsnap:gadget/query@{WIT_VERSION}")
    );
}

#[test]
fn a_missing_export_error_names_the_interface() {
    assert_eq!(
        missing_export("query").to_string(),
        format!("the gadget does not export torchsnap:gadget/query@{WIT_VERSION}")
    );
}

/// The version the host looks exports up by is the version of the
/// WIT package it was generated from.
#[test]
fn the_looked_up_version_is_the_wit_package_version() {
    let wit = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../gadgets/gadget-sdk/wit/torchsnap-gadget.wit"
    ))
    .expect("the gadget package file exists");
    assert!(
        wit.contains(&format!("package {GADGET_PACKAGE}@{WIT_VERSION};")),
        "the package line of the WIT file does not match {GADGET_PACKAGE}@{WIT_VERSION}"
    );
}

#[test]
fn the_world_exports_lifecycle_and_the_optional_exports_only() {
    let wit = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../gadgets/gadget-sdk/wit/torchsnap-gadget.wit"
    ))
    .expect("the gadget package file exists");
    let world = &wit[wit.find("world gadget").expect("the world exists")..];
    let mut exported: Vec<&str> = world
        .lines()
        .filter_map(|line| line.trim().strip_prefix("export "))
        .map(|name| name.trim_end_matches(';'))
        .filter(|name| *name != "lifecycle")
        .collect();
    exported.sort_unstable();
    let mut expected = OPTIONAL_EXPORTS.to_vec();
    expected.sort_unstable();
    assert_eq!(exported, expected);
}
