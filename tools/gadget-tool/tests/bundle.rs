// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `bundle` and `bundle_built` over temporary gadget projects with a
//! stand-in for cargo.

mod common;

use std::fs;
use std::path::PathBuf;

use common::{
    Build, MANIFEST, Project, host_api_with_minor, member_bytes, members, recorded_calls,
    stamped_manifest,
};
use torchsnap_gadget_manifest::api::GADGET_PACKAGE_API;
use torchsnap_gadget_tool::{Error, bundle, bundle_built};

// =========================================================
// Building and packing
// =========================================================

#[test]
fn a_bundle_builds_stamps_and_packs() {
    let project = Project::current(MANIFEST);
    let bundled = bundle(&project.dir, &project.options()).expect("bundles");

    assert_eq!(bundled.api, GADGET_PACKAGE_API.track());
    assert_eq!(bundled.archive, project.archive());
    assert_eq!(bundled.wasm, project.dir.join("demo_gadget.wasm"));
    assert_eq!(fs::read(&bundled.wasm).expect("copied"), b"wasm-bytes");
    assert_eq!(recorded_calls(&project.sandbox.root).len(), 1);

    let packed = members(&bundled.archive);
    assert_eq!(packed, bundled.members);
    assert!(
        packed.contains(&"demo_gadget.wasm".to_owned()),
        "{packed:?}"
    );
    assert!(
        !packed
            .iter()
            .any(|name| name.starts_with("src") || name.starts_with("target"))
    );
    assert_eq!(
        member_bytes(&bundled.archive, "demo_gadget.wasm"),
        b"wasm-bytes"
    );
}

#[test]
fn the_archive_holds_the_stamped_manifest() {
    let project = Project::current(MANIFEST);
    let bundled = bundle(&project.dir, &project.options()).expect("bundles");
    let manifest = project.manifest();
    assert!(
        manifest.contains(&format!("api = \"{}\"", GADGET_PACKAGE_API.track())),
        "{manifest}"
    );
    assert_eq!(
        member_bytes(&bundled.archive, "manifest.toml"),
        manifest.as_bytes()
    );
}

#[test]
fn a_refused_manifest_writes_no_archive_and_runs_no_cargo() {
    let project = Project::current(&MANIFEST.replace("0.1.0", "one"));
    let error = bundle(&project.dir, &project.options()).expect_err("bad version");
    assert!(matches!(error, Error::Manifest(_)), "{error}");
    assert!(recorded_calls(&project.sandbox.root).is_empty());
    assert!(!project.archive().exists());
}

#[test]
fn a_failing_cargo_writes_no_archive_and_keeps_an_earlier_one() {
    let project = Project::current(MANIFEST);
    fs::write(project.archive(), b"an earlier bundle").expect("written");
    let error =
        bundle(&project.dir, &project.options_with(Build::Fails(101))).expect_err("cargo fails");
    assert!(matches!(error, Error::BuildFailed { .. }), "{error}");
    assert_eq!(
        fs::read(project.archive()).expect("read"),
        b"an earlier bundle"
    );
}

#[test]
fn a_wasm_path_below_a_directory_is_packed_below_it() {
    let manifest = MANIFEST.replace("demo_gadget.wasm", "bin/demo_gadget.wasm");
    let project = Project::current(&manifest);
    let bundled = bundle(&project.dir, &project.options()).expect("bundles");
    assert!(members(&bundled.archive).contains(&"bin/demo_gadget.wasm".to_owned()));
}

#[test]
fn a_second_bundle_writes_the_same_archive() {
    let project = Project::current(MANIFEST);
    let first = bundle(&project.dir, &project.options()).expect("bundles");
    let archive = fs::read(&first.archive).expect("archive read");
    let second = bundle(&project.dir, &project.options()).expect("bundles again");
    assert_eq!(fs::read(&second.archive).expect("archive read"), archive);
    assert_eq!(second.members, first.members);
}

#[test]
fn the_archive_sits_beside_the_directory_whatever_the_spelling() {
    let project = Project::current(MANIFEST);
    let spelled = PathBuf::from(format!("{}/", project.dir.display()));
    let bundled = bundle(&spelled, &project.options()).expect("bundles");
    assert_eq!(bundled.archive, project.archive());
}

#[test]
fn a_bundle_reports_the_hosts_warnings() {
    let manifest = MANIFEST.replace("wasm =", "colour = \"red\"\nwasm =");
    let project = Project::current(&manifest);
    let bundled = bundle(&project.dir, &project.options()).expect("bundles");
    assert_eq!(bundled.warnings.len(), 1, "{:?}", bundled.warnings);
    assert!(
        bundled.warnings[0].contains("gadget.colour"),
        "{:?}",
        bundled.warnings
    );
}

#[test]
fn a_bundle_of_a_missing_directory_is_a_read_error() {
    let project = Project::current(MANIFEST);
    let error =
        bundle(&project.sandbox.root.join("absent"), &project.options()).expect_err("absent");
    assert!(matches!(error, Error::Read { .. }), "{error}");
}

// =========================================================
// Packing a gadget that is built already
// =========================================================

#[test]
fn bundle_built_packs_without_running_cargo_or_stamping() {
    let project = Project::built(&stamped_manifest());
    let before = project.manifest();
    let bundled = bundle_built(&project.dir).expect("packs");
    assert_eq!(bundled.archive, project.archive());
    assert_eq!(bundled.api, GADGET_PACKAGE_API.track());
    assert_eq!(bundled.wasm, project.dir.join("demo_gadget.wasm"));
    assert!(
        bundled.members.contains(&"demo_gadget.wasm".to_owned()),
        "{:?}",
        bundled.members
    );
    assert_eq!(members(&bundled.archive), bundled.members);
    assert!(recorded_calls(&project.sandbox.root).is_empty());
    assert_eq!(project.manifest(), before, "bundle_built does not stamp");
}

#[test]
fn bundle_built_needs_the_component_at_the_path_the_manifest_names() {
    let project = Project::current(&stamped_manifest());
    let error = bundle_built(&project.dir).expect_err("no component");
    assert!(matches!(error, Error::NoComponent { .. }), "{error}");
    assert!(error.to_string().contains("demo_gadget.wasm"), "{error}");
    assert!(
        error.to_string().contains("cargo torchsnap build"),
        "{error}"
    );
    assert!(!project.archive().exists());
}

#[test]
fn bundle_built_refuses_what_the_host_refuses() {
    let project = Project::built(&stamped_manifest().replace("0.1.0", "one"));
    let error = bundle_built(&project.dir).expect_err("bad version");
    assert!(matches!(error, Error::Manifest(_)), "{error}");
    assert!(!project.archive().exists());
}

#[test]
fn bundle_built_refuses_a_gadget_built_for_another_api() {
    let manifest = MANIFEST.replace(
        "wasm =",
        &format!(
            "api = \"{}\"\nwasm =",
            host_api_with_minor(1).trim_end_matches(".0")
        ),
    );
    let project = Project::built(&manifest);
    let error = bundle_built(&project.dir).expect_err("newer api");
    assert!(matches!(error, Error::ApiMismatch(_)), "{error}");
    assert!(!project.archive().exists());
}

#[test]
fn bundle_built_reports_the_hosts_warnings() {
    let project = Project::built(&stamped_manifest().replace("wasm =", "colour = \"red\"\nwasm ="));
    let bundled = bundle_built(&project.dir).expect("packs");
    assert_eq!(bundled.warnings.len(), 1, "{:?}", bundled.warnings);
}

#[test]
fn bundle_built_of_a_missing_directory_is_a_read_error() {
    let project = Project::current(MANIFEST);
    let error = bundle_built(&project.sandbox.root.join("absent")).expect_err("absent");
    assert!(matches!(error, Error::Read { .. }), "{error}");
}

#[test]
fn bundle_built_of_a_directory_without_a_manifest_is_a_read_error() {
    let project = Project::built(MANIFEST);
    fs::remove_file(project.dir.join("manifest.toml")).expect("removed");
    let error = bundle_built(&project.dir).expect_err("no manifest");
    assert!(matches!(error, Error::Read { .. }), "{error}");
}
