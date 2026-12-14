// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `build` over temporary gadget projects with a stand-in for cargo.

mod common;

use std::fs;
use std::path::Path;

use common::{Build, MANIFEST, Project, host_api_with_minor, recorded_calls};
use torchsnap_gadget_manifest::api::GADGET_PACKAGE_API;
use torchsnap_gadget_tool::{Error, Options, build};

#[test]
fn a_build_stamps_the_manifest_and_copies_the_component() {
    let project = Project::current(MANIFEST);
    let built = build(&project.dir, &project.options()).expect("builds");

    assert_eq!(built.api, GADGET_PACKAGE_API.track());
    assert_eq!(built.wasm, project.dir.join("demo_gadget.wasm"));
    assert_eq!(fs::read(&built.wasm).expect("copied"), b"wasm-bytes");
    let manifest = project.manifest();
    assert!(
        manifest.contains(&format!("api = \"{}\"", GADGET_PACKAGE_API.track())),
        "{manifest}"
    );
}

#[test]
fn a_build_writes_no_archive() {
    let project = Project::current(MANIFEST);
    build(&project.dir, &project.options()).expect("builds");
    assert!(!project.archive().exists());
    let leftovers: Vec<_> = fs::read_dir(&project.sandbox.root)
        .expect("listed")
        .map(|entry| entry.expect("entry").file_name())
        .filter(|name| name.to_string_lossy().contains(".torchsnap"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn a_build_leaves_an_archive_from_an_earlier_bundle_alone() {
    let project = Project::current(MANIFEST);
    fs::write(project.archive(), b"an earlier bundle").expect("written");
    build(&project.dir, &project.options()).expect("builds");
    assert_eq!(
        fs::read(project.archive()).expect("read"),
        b"an earlier bundle"
    );
}

#[test]
fn cargo_builds_release_for_the_gadget_target_and_reports_json() {
    let project = Project::current(MANIFEST);
    build(&project.dir, &project.options()).expect("builds");
    let calls = recorded_calls(&project.sandbox.root);
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!(
        calls[0][1..],
        [
            "build",
            "--release",
            "--target",
            "wasm32-wasip2",
            "--manifest-path",
            project.dir.join("Cargo.toml").to_str().expect("utf-8"),
            "--message-format",
            "json-render-diagnostics",
        ]
    );
}

#[test]
fn cargo_runs_in_the_gadget_directory() {
    let project = Project::current(MANIFEST);
    build(&project.dir, &project.options()).expect("builds");
    let calls = recorded_calls(&project.sandbox.root);
    assert_eq!(Path::new(&calls[0][0]), project.dir);
}

#[test]
fn an_sdk_newer_than_the_host_is_refused_with_the_update_advice() {
    let project = Project::new(&host_api_with_minor(1), MANIFEST);
    let error = build(&project.dir, &project.options()).expect_err("newer than the host");
    assert!(matches!(error, Error::ApiMismatch(_)), "{error}");
    let text = torchsnap_gadget_manifest::chain::Chain(&error).to_string();
    assert!(text.contains("update Torchsnap"), "{text}");
}

#[test]
fn an_sdk_older_than_the_host_is_refused_with_the_rebuild_advice() {
    let project = Project::new(&host_api_with_minor(-1), MANIFEST);
    let error = build(&project.dir, &project.options()).expect_err("older than the host");
    assert!(matches!(error, Error::ApiMismatch(_)), "{error}");
    let text = torchsnap_gadget_manifest::chain::Chain(&error).to_string();
    assert!(text.contains("rebuild the gadget"), "{text}");
}

/// Everything the host refuses stops the build before cargo runs and
/// leaves the directory as it was.
#[test]
fn what_the_host_refuses_stops_the_build_before_cargo_runs() {
    let refused = [
        (
            "a prefixes key in the gadget table",
            MANIFEST.replace("wasm =", "prefixes = [\"x\"]\nwasm ="),
        ),
        (
            "a version that is no semver",
            MANIFEST.replace("0.1.0", "one"),
        ),
        (
            "a wasm path that leaves the directory",
            MANIFEST.replace("demo_gadget.wasm", "../demo_gadget.wasm"),
        ),
        (
            "sql storage without its table",
            MANIFEST.replace("clipboard = true", "sql-storage = true"),
        ),
        (
            "no gadget table",
            "[permissions]\nclipboard = true\n".to_owned(),
        ),
        ("text that is no TOML", "[gadget\nid = ".to_owned()),
    ];
    // Each case reads the SDK's API with a real `cargo metadata` before the
    // manifest is checked, about a third of a second, and each has a
    // sandbox of its own, so the cases run side by side.
    std::thread::scope(|scope| {
        for (what, manifest) in &refused {
            scope.spawn(move || {
                let project = Project::current(manifest);
                let before = project.manifest();
                let error = build(&project.dir, &project.options());
                assert!(error.is_err(), "{what}: the build passed");
                assert!(
                    recorded_calls(&project.sandbox.root).is_empty(),
                    "{what}: cargo ran"
                );
                assert_eq!(project.manifest(), before, "{what}: the manifest changed");
                assert!(
                    !project.dir.join("demo_gadget.wasm").exists(),
                    "{what}: a component appeared"
                );
            });
        }
    });
}

#[test]
fn a_refusal_names_the_rule_the_host_names() {
    let project = Project::current(&MANIFEST.replace("0.1.0", "one"));
    let error = build(&project.dir, &project.options()).expect_err("bad version");
    assert!(matches!(error, Error::Manifest(_)), "{error}");
    let text = torchsnap_gadget_manifest::chain::Chain(&error).to_string();
    assert!(text.contains("gadget.version"), "{text}");
}

#[test]
fn a_failing_cargo_leaves_the_manifest_alone() {
    let project = Project::current(MANIFEST);
    let before = project.manifest();
    let error =
        build(&project.dir, &project.options_with(Build::Fails(101))).expect_err("cargo fails");
    assert!(matches!(error, Error::BuildFailed { .. }), "{error}");
    assert!(error.to_string().contains("101"), "{error}");
    assert_eq!(project.manifest(), before);
    assert!(!project.dir.join("demo_gadget.wasm").exists());
}

#[test]
fn a_cargo_that_reports_no_component_is_refused() {
    let project = Project::current(MANIFEST);
    let error =
        build(&project.dir, &project.options_with(Build::Silent)).expect_err("no component");
    assert!(matches!(error, Error::NoCdylib), "{error}");
    assert!(error.to_string().contains("cdylib"), "{error}");
}

#[test]
fn a_component_cargo_reports_but_did_not_write_is_refused() {
    let project = Project::current(MANIFEST);
    let options = project.options_with(Build::Lies {
        gadget_dir: &project.dir,
        artifact: &project.artifact,
    });
    let error = build(&project.dir, &options).expect_err("nothing written");
    assert!(matches!(error, Error::ArtifactMissing { .. }), "{error}");
}

#[test]
fn a_cargo_that_does_not_exist_stops_at_the_metadata_call() {
    let project = Project::current(MANIFEST);
    let options = Options {
        cargo: project.sandbox.root.join("no-such-cargo").into(),
    };
    let error = build(&project.dir, &options).expect_err("no cargo");
    assert!(matches!(error, Error::Metadata { .. }), "{error}");
}

#[test]
fn a_wasm_path_below_a_directory_gets_the_directory() {
    let manifest = MANIFEST.replace("demo_gadget.wasm", "bin/demo_gadget.wasm");
    let project = Project::current(&manifest);
    let built = build(&project.dir, &project.options()).expect("builds");
    assert_eq!(built.wasm, project.dir.join("bin/demo_gadget.wasm"));
    assert_eq!(fs::read(&built.wasm).expect("copied"), b"wasm-bytes");
}

#[test]
fn a_second_build_changes_nothing() {
    let project = Project::current(MANIFEST);
    let first = build(&project.dir, &project.options()).expect("builds");
    let manifest = project.manifest();
    let component = fs::read(&first.wasm).expect("component read");
    let second = build(&project.dir, &project.options()).expect("builds again");
    assert_eq!(project.manifest(), manifest);
    assert_eq!(fs::read(&second.wasm).expect("component read"), component);
    assert_eq!(second.api, first.api);
}

#[test]
fn what_the_host_would_warn_about_comes_back() {
    let manifest = MANIFEST.replace("wasm =", "colour = \"red\"\nwasm =");
    let project = Project::current(&manifest);
    let built = build(&project.dir, &project.options()).expect("builds");
    assert_eq!(built.warnings.len(), 1, "{:?}", built.warnings);
    assert!(
        built.warnings[0].contains("gadget.colour"),
        "{:?}",
        built.warnings
    );
}

#[test]
fn a_directory_without_a_manifest_is_not_a_gadget() {
    let project = Project::current(MANIFEST);
    fs::remove_file(project.dir.join("manifest.toml")).expect("removed");
    let error = build(&project.dir, &project.options()).expect_err("no manifest");
    assert!(
        matches!(
            error,
            Error::NotAGadgetDirectory {
                file: "manifest.toml",
                ..
            }
        ),
        "{error}"
    );
}

#[test]
fn a_directory_without_a_cargo_manifest_is_not_a_gadget() {
    let project = Project::current(MANIFEST);
    fs::remove_file(project.dir.join("Cargo.toml")).expect("removed");
    let error = build(&project.dir, &project.options()).expect_err("no cargo manifest");
    assert!(
        matches!(
            error,
            Error::NotAGadgetDirectory {
                file: "Cargo.toml",
                ..
            }
        ),
        "{error}"
    );
}

#[test]
fn a_directory_that_does_not_exist_is_a_read_error() {
    let project = Project::current(MANIFEST);
    let error =
        build(&project.sandbox.root.join("absent"), &project.options()).expect_err("absent");
    assert!(matches!(error, Error::Read { .. }), "{error}");
}

#[test]
fn the_default_options_take_cargo_from_the_environment_or_fall_back_to_path() {
    let options = Options::from_environment();
    let expected = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    assert_eq!(options.cargo, expected);
}
