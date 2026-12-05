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

#[test]
fn the_api_of_the_host_passes() {
    assert_eq!(check(&GADGET_PACKAGE_API.track()), Ok(()));
}

#[test]
fn an_older_api_tells_developers_to_rebuild_against_the_current_sdk() {
    let mismatch = check("0.2").expect_err("older");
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
    let mismatch = check("0.2").expect_err("older");
    assert_eq!(
        mismatch.user_message("ZeroTier"),
        "ZeroTier was made for an older version of Torchsnap. Install an updated version of the gadget."
    );
}

#[test]
fn a_newer_api_tells_users_to_update_torchsnap() {
    let mismatch = check(&GADGET_PACKAGE_API.newer_track()).expect_err("newer");
    assert_eq!(
        mismatch.user_message("ZeroTier"),
        "ZeroTier needs a newer version of Torchsnap. Update Torchsnap."
    );
}

#[test]
fn a_newer_major_is_a_newer_api_too() {
    let mismatch = check("1.0").expect_err("newer major");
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
    assert_eq!(check(&written), Ok(()));
}

#[test]
fn a_declared_version_that_does_not_parse_counts_as_older() {
    let mismatch = check("one").expect_err("older");
    assert!(!mismatch.newer);
}
