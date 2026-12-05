// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn major_dot_minor_parses() {
    assert_eq!(parse("0.3"), Ok((0, 3)));
    assert_eq!(parse("12.034"), Ok((12, 34)));
}

#[test]
fn anything_else_is_rejected_with_the_expected_shape() {
    for bad in [
        "", "0", "0.", ".3", "0.3.0", "v0.3", "0.x", "0.-3", " 0.3", "0.3 ",
    ] {
        let error = parse(bad).expect_err(bad).to_string();
        assert!(error.contains("major.minor"), "{bad}: {error}");
        assert!(error.contains(&format!("`{bad}`")), "{bad}: {error}");
    }
}

#[test]
fn a_number_too_large_for_u32_is_rejected() {
    parse("0.99999999999").expect_err("overflows");
}

/// The version on the `package` line of a WIT file of the gadget API.
fn package_version(wit: &str, package: &str) -> String {
    let prefix = format!("package {package}@");
    wit.lines()
        .find_map(|line| line.strip_prefix(prefix.as_str()))
        .unwrap_or_else(|| panic!("the WIT file names its package {package}"))
        .trim_end_matches(';')
        .to_owned()
}

#[test]
fn the_api_of_this_host_is_the_version_of_both_wit_packages() {
    let gadget = include_str!("../../gadget-sdk/wit/torchsnap-gadget.wit");
    let host = include_str!("../../gadget-sdk/wit/deps/host/host.wit");
    for (wit, package) in [(gadget, "torchsnap:gadget"), (host, "torchsnap:host")] {
        let version = package_version(wit, package);
        let mut parts = version.split('.');
        let (major, minor) = (parts.next().expect("major"), parts.next().expect("minor"));
        let row = HOST_GADGET_API
            .iter()
            .find(|row| row.package == package)
            .unwrap_or_else(|| panic!("the table has a row for {package}"));
        assert_eq!(row.track(), format!("{major}.{minor}"), "{package}");
    }
}

/// `wasm-tools` prints the host package's leading doc comment before
/// its package line, and the formatting recipe cuts at that line. The
/// file ends with its world when the cut takes the comment along.
#[test]
fn the_gadget_wit_ends_with_its_world() {
    let gadget = include_str!("../../gadget-sdk/wit/torchsnap-gadget.wit");
    let world = gadget.find("world gadget").expect("the world exists");
    let end = world + gadget[world..].find("\n}").expect("the world closes") + 2;
    assert_eq!(
        gadget[end..].trim(),
        "",
        "text after the world: {:?}",
        &gadget[end..]
    );
}

/// The registrations a test injects: the gadget package at `gadget`,
/// the host package at `host`, as a host past 1.0 would hold them.
fn table(gadget: (u32, u32), host: (u32, u32)) -> [PackageApi; 2] {
    [
        PackageApi {
            package: "torchsnap:gadget",
            major: gadget.0,
            minor: gadget.1,
        },
        PackageApi {
            package: "torchsnap:host",
            major: host.0,
            minor: host.1,
        },
    ]
}

/// The text wasmtime gives for an import the linker lacks.
fn missing_import(name: &str) -> String {
    format!(
        "component imports instance `{name}`, but a matching implementation \
             was not found in the linker"
    )
}

#[test]
fn a_linker_error_for_a_host_package_import_names_the_mismatch() {
    let message = missing_import("torchsnap:host/clipboard@0.1.0");
    let mismatch = from_linker_error(&message).expect("a versioned torchsnap import");
    assert!(
        mismatch.to_string().contains("torchsnap:host 0.1"),
        "{mismatch}"
    );
}

#[test]
fn a_gadget_without_api_passes() {
    assert_eq!(check(None), Ok(()));
}

#[test]
fn the_api_of_the_host_passes() {
    assert_eq!(check(Some(&GADGET_PACKAGE_API.track())), Ok(()));
}

#[test]
fn an_older_api_tells_developers_to_rebuild_against_the_current_sdk() {
    let mismatch = check(Some("0.2")).expect_err("older");
    assert_eq!(
        mismatch.to_string(),
        format!(
            "built for gadget API 0.2, this Torchsnap needs {}, rebuild the gadget against the current SDK",
            GADGET_PACKAGE_API.track()
        )
    );
}

#[test]
fn an_older_api_tells_users_to_install_an_updated_gadget() {
    let mismatch = check(Some("0.2")).expect_err("older");
    assert_eq!(
        mismatch.user_message("ZeroTier"),
        "ZeroTier was made for an older version of Torchsnap. Install an updated version of the gadget."
    );
}

#[test]
fn a_newer_api_tells_users_to_update_torchsnap() {
    let mismatch = check(Some(&GADGET_PACKAGE_API.newer_track())).expect_err("newer");
    assert_eq!(
        mismatch.user_message("ZeroTier"),
        "ZeroTier needs a newer version of Torchsnap. Update Torchsnap."
    );
}

#[test]
fn a_linker_error_for_an_older_import_is_an_older_api() {
    let error = "instantiate WASM gadget: component imports instance \
            `torchsnap:gadget/clipboard@0.1.0`, but a matching implementation \
            was not found in the linker";
    let mismatch = from_linker_error(error).expect("names a versioned gadget import");
    assert_eq!(
        mismatch.to_string(),
        format!(
            "built for gadget API 0.1, this Torchsnap needs {}, rebuild the gadget against the current SDK",
            GADGET_PACKAGE_API.track()
        )
    );
}

#[test]
fn a_linker_error_for_a_newer_import_is_a_newer_api() {
    let error = missing_import(&format!(
        "torchsnap:gadget/logging@{}.2",
        GADGET_PACKAGE_API.newer_track()
    ));
    let mismatch = from_linker_error(&error).expect("names a versioned gadget import");
    assert!(mismatch.to_string().ends_with("update Torchsnap"));
}

#[test]
fn a_linker_error_about_something_else_is_not_an_api_mismatch() {
    for error in [
        "component imports instance `wasi:cli/environment@0.2.0`, but a matching implementation was not found in the linker",
        "component imports instance `torchsnap:gadget/clipboard`, but a matching implementation was not found in the linker",
        "out of memory",
        "",
    ] {
        assert_eq!(from_linker_error(error), None, "{error}");
    }
}

#[test]
fn a_linker_error_for_an_import_of_the_hosts_own_version_is_not_an_api_mismatch() {
    let error = missing_import(&format!(
        "torchsnap:host/clipboard@{}.0",
        HOST_PACKAGE_API.track()
    ));
    assert_eq!(from_linker_error(&error), None);
}

#[test]
fn a_newer_major_is_a_newer_api_too() {
    let mismatch = check(Some("1.0")).expect_err("newer major");
    assert_eq!(
        mismatch.to_string(),
        format!(
            "built for gadget API 1.0, this Torchsnap supports up to {}, update Torchsnap",
            GADGET_PACKAGE_API.track()
        )
    );
}

#[test]
fn the_same_version_written_with_leading_zeros_passes() {
    let written = format!(
        "00{}.0{}",
        GADGET_PACKAGE_API.major, GADGET_PACKAGE_API.minor
    );
    assert_eq!(check(Some(&written)), Ok(()));
}

#[test]
fn a_gadget_of_an_older_minor_runs_on_a_later_minor_of_the_same_major() {
    let table = table((1, 3), (1, 3));
    assert_eq!(check_against(&table, Some("1.1")), Ok(()));
    assert_eq!(check_against(&table, Some("1.3")), Ok(()));
}

#[test]
fn a_newer_minor_of_the_same_major_needs_a_newer_torchsnap() {
    let table = table((1, 3), (1, 3));
    let mismatch = check_against(&table, Some("1.4")).expect_err("newer");
    assert!(mismatch.newer);
    assert_eq!(
        mismatch.to_string(),
        "built for gadget API 1.4, this Torchsnap supports up to 1.3, update Torchsnap"
    );
}

#[test]
fn an_older_major_needs_a_rebuild_and_a_newer_major_an_update() {
    let table = table((1, 3), (1, 3));
    let older = check_against(&table, Some("0.10")).expect_err("older major");
    assert!(!older.newer);
    assert_eq!(
        older.to_string(),
        "built for gadget API 0.10, this Torchsnap runs 1.0 to 1.3, rebuild the gadget against the current SDK"
    );
    let newer = check_against(&table, Some("2.0")).expect_err("newer major");
    assert!(newer.newer);
}

#[test]
fn a_zero_major_matches_its_minor_exactly() {
    let table = table((0, 10), (0, 10));
    assert_eq!(check_against(&table, Some("0.10")), Ok(()));
    assert!(!check_against(&table, Some("0.9")).expect_err("older").newer);
    assert!(
        check_against(&table, Some("0.11"))
            .expect_err("newer")
            .newer
    );
}

#[test]
fn a_link_failure_names_the_package_whose_version_it_judges() {
    let table = table((1, 4), (1, 3));
    let of = |name: &str| mismatch_in(&table, &missing_import(name));
    assert_eq!(of("torchsnap:host/x@1.3.0"), None);
    assert_eq!(of("torchsnap:gadget/x@1.4.0"), None);
    let host = of("torchsnap:host/x@1.4.0").expect("newer than the host row");
    assert!(host.newer);
    assert_eq!(
        host.to_string(),
        "imports torchsnap:host 1.4, this Torchsnap supports up to 1.3, update Torchsnap"
    );
    let gadget = of("torchsnap:gadget/x@1.5.0").expect("newer than the gadget row");
    assert_eq!(
        gadget.to_string(),
        "built for gadget API 1.5, this Torchsnap supports up to 1.4, update Torchsnap"
    );
}

#[test]
fn the_spike_text_for_a_function_the_host_lacks_is_a_newer_api() {
    let table = table((1, 3), (1, 3));
    let text = "component imports instance `torchsnap:host/requests@1.4.0`, but a matching \
            implementation was not found in the linker: instance export `ahead` has the wrong \
            type: function implementation is missing";
    let mismatch = mismatch_in(&table, text).expect("a newer package version");
    assert!(mismatch.newer);
}

#[test]
fn a_link_failure_on_the_hosts_track_keeps_wasmtimes_text() {
    let on_one_zero = table((1, 0), (1, 0));
    assert_eq!(
        mismatch_in(&on_one_zero, &missing_import("torchsnap:host/x@1.0.0")),
        None
    );
    let later = table((1, 3), (1, 3));
    assert_eq!(
        mismatch_in(&later, &missing_import("torchsnap:host/x@1.1.0")),
        None
    );
}

#[test]
fn a_declared_version_that_does_not_parse_counts_as_older() {
    let table = table((1, 3), (1, 3));
    let mismatch = check_against(&table, Some("one")).expect_err("older");
    assert!(!mismatch.newer);
}
