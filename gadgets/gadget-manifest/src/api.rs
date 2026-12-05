// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The gadget API version a manifest declares in `[gadget] api`.
//!
//! A WIT package at `0.x` breaks with every minor version, and a
//! component built for another one fails to instantiate with a message
//! about a missing linker instance. A gadget that declares the API it
//! was built for gets a readable error instead. The field is optional,
//! so a manifest without it loads as before and still gets the linker
//! message.

use std::fmt;

/// One WIT package of the gadget API and the version this host registers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackageApi {
    pub package: &'static str,
    pub major: u32,
    pub minor: u32,
}

impl PackageApi {
    /// The `major.minor` that a manifest's `api` and the version of an
    /// import name carry.
    pub fn track(&self) -> String {
        format!("{}.{}", self.major, self.minor)
    }

    /// A `major.minor` this host does not run: the next minor of the
    /// same major. Tests that need "a newer API" take it from here, so a
    /// version bump moves one table row and no literal.
    pub fn newer_track(&self) -> String {
        format!("{}.{}", self.major, self.minor + 1)
    }
}

/// The package that `[gadget] api` names.
pub const GADGET_PACKAGE_API: PackageApi = PackageApi {
    package: "torchsnap:gadget",
    major: 0,
    minor: 11,
};

/// The package of the host services a gadget imports.
pub const HOST_PACKAGE_API: PackageApi = PackageApi {
    package: "torchsnap:host",
    major: 0,
    minor: 11,
};

/// The gadget API of this host: the version of each WIT package it
/// registers. A test pins both rows to the package lines of the WIT
/// files, so a version bump there fails until this follows.
pub const HOST_GADGET_API: [PackageApi; 2] = [GADGET_PACKAGE_API, HOST_PACKAGE_API];

/// The UI level of this host: how much of the vocabulary a gadget may
/// use. Level 1 is the only level there is.
pub const HOST_GADGET_LEVEL: u32 = 1;

/// A declared `api` is `major.minor`, such as `0.3`.
pub fn parse(declared: &str) -> Result<(u32, u32), ApiParseError> {
    let (major, minor) = declared
        .split_once('.')
        .ok_or_else(|| ApiParseError::new(declared))?;
    let number = |part: &str| {
        (!part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
            .then(|| part.parse::<u32>().ok())
            .flatten()
            .ok_or_else(|| ApiParseError::new(declared))
    };
    Ok((number(major)?, number(minor)?))
}

/// A declared `api` that is not `major.minor`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`api` must look like `0.3` (major.minor), found `{declared}`")]
pub struct ApiParseError {
    pub declared: String,
}

impl ApiParseError {
    pub fn new(declared: &str) -> Self {
        Self {
            declared: declared.to_owned(),
        }
    }
}

/// Why a gadget cannot run on this host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiMismatch {
    declared: String,
    newer: bool,
    subject: Subject,
    /// The registration the declared version was judged against.
    row: PackageApi,
}

/// What a mismatch is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Subject {
    Api,
    Level,
}

/// Which way a version misses the host's registration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    Older,
    Newer,
}

/// Whether something built against `declared` runs on `host`'s
/// registration. A `0.x` package breaks with every minor, so only the
/// same minor runs. From 1.0 on a minor adds to the one before, so any
/// minor up to the host's runs.
fn judge(host: &PackageApi, declared: (u32, u32)) -> Result<(), Direction> {
    let (major, minor) = declared;
    let runs = major == host.major
        && if major == 0 {
            minor == host.minor
        } else {
            minor <= host.minor
        };
    if runs {
        Ok(())
    } else if declared > (host.major, host.minor) {
        Err(Direction::Newer)
    } else {
        Err(Direction::Older)
    }
}

/// [`judge`] for a declared `major.minor` text. One that does not parse
/// counts as older, since the manifest parser rejects those before a
/// gadget gets here.
fn judge_declared(host: &PackageApi, declared: &str) -> Result<(), Direction> {
    match parse(declared) {
        Ok(version) => judge(host, version),
        Err(_) => Err(Direction::Older),
    }
}

impl fmt::Display for ApiMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let declared = &self.declared;
        if self.subject == Subject::Level {
            return write!(
                f,
                "built for gadget level {declared}, this Torchsnap supports up to \
                 {HOST_GADGET_LEVEL}, update Torchsnap"
            );
        }
        let row = &self.row;
        let built_for = if row.package == HOST_PACKAGE_API.package {
            format!("imports {} {declared}", row.package)
        } else {
            format!("built for gadget API {declared}")
        };
        if self.newer {
            write!(
                f,
                "{built_for}, this Torchsnap supports up to {}, update Torchsnap",
                row.track()
            )
        } else if row.major == 0 {
            write!(
                f,
                "{built_for}, this Torchsnap needs {}, rebuild the gadget against the \
                 current SDK",
                row.track()
            )
        } else {
            write!(
                f,
                "{built_for}, this Torchsnap runs {}.0 to {}, rebuild the gadget against \
                 the current SDK",
                row.major,
                row.track()
            )
        }
    }
}

impl ApiMismatch {
    /// What to tell the user, who mostly did not write the gadget. The
    /// `Display` text is for the gadget's developer and goes to the log.
    pub fn user_message(&self, gadget_name: &str) -> String {
        if self.newer {
            format!("{gadget_name} needs a newer version of Torchsnap. Update Torchsnap.")
        } else {
            format!(
                "{gadget_name} was made for an older version of Torchsnap. \
                 Install an updated version of the gadget."
            )
        }
    }
}

impl std::error::Error for ApiMismatch {}

/// Reads an API mismatch out of the error wasmtime gives for a
/// component whose gadget imports the host does not provide, such as
/// ``component imports instance `torchsnap:gadget/clipboard@0.1.0`, but
/// a matching implementation was not found in the linker``, or out of the
/// text for an export function the host lacks. That is the failure of a
/// gadget built for another WIT version that declares no `api`. Anything
/// that names no versioned `torchsnap:gadget` or `torchsnap:host` item, or
/// a version this host runs, is some other failure and keeps wasmtime's
/// own text.
pub fn from_linker_error(message: &str) -> Option<ApiMismatch> {
    mismatch_in(&HOST_GADGET_API, message)
}

/// [`from_linker_error`] against the registrations in `table`.
fn mismatch_in(table: &[PackageApi], message: &str) -> Option<ApiMismatch> {
    // The first package name in the text is the one wasmtime complains
    // about, whichever of the two packages it is.
    let (start, row) = table
        .iter()
        .filter_map(|row| {
            let prefix = format!("{}/", row.package);
            message.find(&prefix).map(|start| (start, row))
        })
        .min_by_key(|(start, _)| *start)?;
    let after_prefix = &message[start + row.package.len() + 1..];
    let name_end = after_prefix.find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))?;
    let version = after_prefix[name_end..].strip_prefix('@')?;
    let version_len = version
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(version.len());
    let mut parts = version[..version_len].split('.');
    let declared = format!("{}.{}", parts.next()?, parts.next()?);
    let direction = judge_declared(row, &declared).err()?;
    Some(ApiMismatch {
        declared,
        newer: direction == Direction::Newer,
        subject: Subject::Api,
        row: *row,
    })
}

/// Whether a gadget that declares `declared` can run on this host. A
/// gadget that declares nothing passes: the host cannot tell.
pub fn check(declared: Option<&str>) -> Result<(), ApiMismatch> {
    check_against(&HOST_GADGET_API, declared)
}

/// [`check`] against the registrations in `table`, where the row of the
/// gadget package judges the declared `api`.
fn check_against(table: &[PackageApi], declared: Option<&str>) -> Result<(), ApiMismatch> {
    let Some(declared) = declared else {
        return Ok(());
    };
    let row = table
        .iter()
        .find(|row| row.package == GADGET_PACKAGE_API.package)
        .expect("the table has a row for the gadget package");
    judge_declared(row, declared).map_err(|direction| ApiMismatch {
        declared: declared.to_owned(),
        newer: direction == Direction::Newer,
        subject: Subject::Api,
        row: *row,
    })
}

/// Whether a gadget that declares `declared` as its `level` can run on
/// this host. A gadget that declares nothing passes. Level 1 is the only
/// level, so a mismatch always means a newer one.
pub fn check_level(declared: Option<u32>) -> Result<(), ApiMismatch> {
    match declared {
        Some(level) if level > HOST_GADGET_LEVEL => Err(ApiMismatch {
            declared: level.to_string(),
            newer: true,
            subject: Subject::Level,
            row: GADGET_PACKAGE_API,
        }),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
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
}
