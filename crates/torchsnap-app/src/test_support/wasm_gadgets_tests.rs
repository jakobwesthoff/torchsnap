// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn no_caps() -> ProvisionedCaps {
    ProvisionedCaps {
        opener: None,
        http: None,
        filesystem: None,
        command: None,
        clipboard: None,
        sql_storage: None,
        website_metadata: None,
        icon_cache: None,
        settings: None,
        frecency: None,
        path_resolver: None,
    }
}

// =========================================================
// The builds
// =========================================================

/// A staged archive of `calculator` that declares gadget API `api`.
fn archive_for_api(api: &str) -> (tempfile::TempDir, PathBuf) {
    let manifest = format!(
        "[gadget]\nid = \"calculator\"\nname = \"Calculator\"\ndescription = \"A test\"\n\
         version = \"0.1.0\"\nwasm = \"calculator.wasm\"\nicon = \"heroicons:beaker\"\n\
         api = \"{api}\"\n"
    );
    torchsnap_gadget_services::gadget_source::test_helpers::write_archive(&manifest, &[])
}

fn hosts_api() -> String {
    torchsnap_gadget_runtime::manifest::api::GADGET_PACKAGE_API
        .track()
        .to_string()
}

#[test]
fn a_gadget_without_a_build_is_an_error_that_names_the_command_to_run() {
    let missing = Path::new("/no/such/folder/calculator.torchsnap").to_path_buf();

    let Err(error) = WasmGadget::at(
        "calculator",
        missing,
        Edge::Host,
        "just stage-bundled-gadgets",
    ) else {
        panic!("a gadget without a build is not loaded");
    };

    assert!(error.starts_with("calculator has no build: "), "{error}");
    assert!(
        error.contains("/no/such/folder/calculator.torchsnap"),
        "{error}"
    );
    assert!(
        error.contains("Run `just stage-bundled-gadgets`"),
        "{error}"
    );
}

#[test]
fn a_build_for_another_gadget_api_fails_at_once_and_names_the_command_to_run() {
    let (_folder, archive) = archive_for_api("0.1");

    let Err(error) = WasmGadget::at(
        "calculator",
        archive,
        Edge::Host,
        "just stage-bundled-gadgets",
    ) else {
        panic!("a build for another gadget API is not loaded");
    };

    assert!(error.starts_with("the build of calculator at "), "{error}");
    assert!(error.contains("built for gadget API 0.1"), "{error}");
    assert!(
        error.contains("Run `just stage-bundled-gadgets`"),
        "{error}"
    );
}

#[test]
fn a_build_that_is_no_archive_is_an_error_that_names_the_command_to_run() {
    let folder = tempfile::tempdir().expect("tempdir");
    let archive = folder.path().join("calculator.torchsnap");
    std::fs::write(&archive, b"not a zip").expect("the file is written");

    let Err(error) = WasmGadget::at("calculator", archive, Edge::Host, "just bundle-gadget x")
    else {
        panic!("a file that is no archive is not loaded");
    };

    assert!(error.contains("Run `just bundle-gadget x`"), "{error}");
}

#[test]
fn a_gadget_with_a_build_is_found_where_it_lies() {
    let (_folder, archive) = archive_for_api(&hosts_api());

    let found = WasmGadget::at(
        "calculator",
        archive.clone(),
        Edge::NoNetwork,
        "just stage-bundled-gadgets",
    )
    .expect("a file that exists is a build");

    assert_eq!(
        (found.id, found.archive, found.edge),
        ("calculator", archive, Edge::NoNetwork)
    );
}

#[test]
fn the_bundled_and_the_packed_builds_lie_in_their_own_folders() {
    let bundled = WasmGadget::bundled("no-such-gadget", Edge::Host);
    let packed = WasmGadget::packed("no-such-gadget", Edge::Host);

    let bundled = bundled.err().expect("no such gadget is staged");
    let packed = packed.err().expect("no such gadget is packed");
    assert!(
        bundled.contains("target/bundled-gadgets/no-such-gadget.torchsnap")
            && bundled.contains("just stage-bundled-gadgets"),
        "{bundled}"
    );
    assert!(
        packed.contains("gadgets/no-such-gadget.torchsnap")
            && packed.contains("just bundle-gadget no-such-gadget"),
        "{packed}"
    );
}

#[test]
fn a_test_without_a_build_skips_when_builds_are_not_required() {
    let missing = WasmGadget::at(
        "calculator",
        PathBuf::from("/no/such/calculator.torchsnap"),
        Edge::Host,
        "just stage-bundled-gadgets",
    );

    assert!(build_or_skip(missing, false).is_none());
}

#[test]
#[should_panic(expected = "calculator has no build: /no/such/calculator.torchsnap")]
fn a_test_without_a_build_fails_when_builds_are_required() {
    let missing = WasmGadget::at(
        "calculator",
        PathBuf::from("/no/such/calculator.torchsnap"),
        Edge::Host,
        "just stage-bundled-gadgets",
    );

    build_or_skip(missing, true);
}

#[test]
fn a_test_with_a_build_runs_whether_or_not_builds_are_required() {
    let (_folder, archive) = archive_for_api(&hosts_api());
    for required in [false, true] {
        let found = WasmGadget::at("calculator", archive.clone(), Edge::Host, "x");

        assert!(build_or_skip(found, required).is_some());
    }
}

// =========================================================
// The edges
// =========================================================

#[test]
fn the_host_edge_leaves_the_capabilities_as_they_are() {
    let mut caps = no_caps();
    let workspace = tempfile::tempdir().expect("tempdir");
    let permissions = EdgePermissions::of(&[], Edge::Host);

    replace_edges(
        &mut caps,
        Edge::Host,
        &permissions,
        workspace.path(),
        "bangs",
    )
    .expect("nothing is replaced");

    assert!(caps.http.is_none() && caps.filesystem.is_none() && caps.command.is_none());
}

#[test]
fn the_no_network_edge_gives_the_gadget_an_http_capability_that_permits_nothing() {
    let mut caps = no_caps();
    let workspace = tempfile::tempdir().expect("tempdir");
    let permissions = EdgePermissions::of(&[], Edge::Host);

    replace_edges(
        &mut caps,
        Edge::NoNetwork,
        &permissions,
        workspace.path(),
        "bangs",
    )
    .expect("the capability is replaced");

    assert!(caps.http.is_some());
}

/// The permissions of the awake gadget's manifest, as its requests carry
/// them.
fn awake_permissions() -> EdgePermissions {
    let text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../gadgets/app-torchsnap-awake/manifest.toml"),
    )
    .expect("the awake manifest reads");
    let manifest = torchsnap_gadget_runtime::manifest::Manifest::parse(&text)
        .expect("the awake manifest parses");
    let permissions = manifest.permissions.expect("awake asks for permissions");
    EdgePermissions {
        http: None,
        filesystem: permissions.filesystem.expect("awake reads a file").read,
        command: Some(permissions.command),
    }
}

#[test]
fn the_amphetamine_edge_makes_the_bundle_the_gadget_probes_exist_below_a_made_up_root() {
    let mut caps = no_caps();
    let workspace = tempfile::tempdir().expect("tempdir");

    replace_edges(
        &mut caps,
        Edge::Amphetamine,
        &awake_permissions(),
        workspace.path(),
        "awake",
    )
    .expect("the edge is built from awake's own permissions");

    assert!(
        workspace
            .path()
            .join("amphetamine-root/Applications/Amphetamine.app/Contents/Info.plist")
            .is_file()
    );
    assert!(caps.filesystem.is_some() && caps.command.is_some());
}

#[cfg(unix)]
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "a test runs the one program it wrote and waits for its answer"
)]
fn the_fake_osascript_says_amphetamine_is_running_without_a_session() {
    let mut caps = no_caps();
    let workspace = tempfile::tempdir().expect("tempdir");
    replace_edges(
        &mut caps,
        Edge::Amphetamine,
        &awake_permissions(),
        workspace.path(),
        "awake",
    )
    .expect("the edge is built");

    let output =
        std::process::Command::new(workspace.path().join("amphetamine-programs/osascript"))
            .output()
            .expect("the fake runs");

    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "false|0|false"
    );
}

#[test]
fn the_amphetamine_edge_needs_the_gadgets_command_rule() {
    let mut caps = no_caps();
    let workspace = tempfile::tempdir().expect("tempdir");
    let permissions = EdgePermissions {
        command: None,
        ..awake_permissions()
    };

    let error = replace_edges(
        &mut caps,
        Edge::Amphetamine,
        &permissions,
        workspace.path(),
        "awake",
    )
    .expect_err("a gadget without a command rule has nothing to fake");

    assert!(format!("{error:#}").contains("declares no command rule"));
}

#[test]
fn the_local_service_edge_gives_the_gadget_the_capability_built_from_its_manifest() {
    let mut caps = no_caps();
    let workspace = tempfile::tempdir().expect("tempdir");
    let permissions = EdgePermissions {
        http: Some(Arc::new(HttpCap::new(Vec::new()))),
        ..EdgePermissions::of(&[], Edge::Host)
    };

    replace_edges(
        &mut caps,
        Edge::LocalService {
            granted_port: 9993,
            port: 4242,
        },
        &permissions,
        workspace.path(),
        "zerotier",
    )
    .expect("the capability is replaced");

    assert!(caps.http.is_some());
}

#[test]
fn the_local_service_edge_needs_an_http_origin_in_the_manifest() {
    let mut caps = no_caps();
    let workspace = tempfile::tempdir().expect("tempdir");

    let error = replace_edges(
        &mut caps,
        Edge::LocalService {
            granted_port: 9993,
            port: 4242,
        },
        &EdgePermissions::of(&[], Edge::Host),
        workspace.path(),
        "zerotier",
    )
    .expect_err("a gadget without an origin has nothing to reroute");

    assert!(format!("{error:#}").contains("declares no HTTP origin"));
}

#[test]
fn the_zerotier_manifest_grants_the_port_the_scene_reroutes() {
    let text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../gadgets/app-torchsnap-zerotier/manifest.toml"),
    )
    .expect("the zerotier manifest reads");

    assert!(text.contains("origins = [\"http://localhost:9993\"]"));
}
