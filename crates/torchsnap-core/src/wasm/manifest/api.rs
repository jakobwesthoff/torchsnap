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

use std::cmp::Ordering;
use std::fmt;

/// The gadget API of this host: `major.minor` of the WIT packages
/// `torchsnap:gadget` and `torchsnap:host`, which carry the same one. A
/// test pins it to the package line of both WIT files, so a version bump
/// there fails until this follows.
pub const HOST_GADGET_API: &str = "0.9";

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
}

/// What a mismatch is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Subject {
    Api,
    Level,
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
        if self.newer {
            write!(
                f,
                "built for gadget API {declared}, this Torchsnap supports up to \
                 {HOST_GADGET_API}, update Torchsnap"
            )
        } else {
            write!(
                f,
                "built for gadget API {declared}, this Torchsnap needs \
                 {HOST_GADGET_API}, rebuild the gadget against the current SDK"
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
/// a matching implementation was not found in the linker``. That is the
/// failure of a gadget built for another WIT version that declares no
/// `api`. Anything that names no versioned `torchsnap:gadget` import, or
/// the host's own version, is some other failure.
pub fn from_linker_error(message: &str) -> Option<ApiMismatch> {
    // Both packages carry the same `major.minor` while the gadget API is
    // below 1.0, so either one names the API the gadget was built for.
    const PREFIXES: [&str; 2] = ["torchsnap:gadget/", "torchsnap:host/"];
    let (start, prefix) = PREFIXES
        .iter()
        .filter_map(|prefix| message.find(prefix).map(|start| (start, *prefix)))
        .min_by_key(|(start, _)| *start)?;
    let after_prefix = &message[start + prefix.len()..];
    let name_end = after_prefix.find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))?;
    let version = after_prefix[name_end..].strip_prefix('@')?;
    let version_len = version
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(version.len());
    let mut parts = version[..version_len].split('.');
    let declared = format!("{}.{}", parts.next()?, parts.next()?);
    check(Some(&declared)).err()
}

/// Whether a gadget that declares `declared` can run on this host. A
/// gadget that declares nothing passes: the host cannot tell.
/// A value that does not parse counts as an older API, since the
/// manifest parser rejects those before a gadget gets here.
pub fn check(declared: Option<&str>) -> Result<(), ApiMismatch> {
    let Some(declared) = declared else {
        return Ok(());
    };
    let host = parse(HOST_GADGET_API).expect("the host constant has the declared shape");
    match parse(declared).map(|version| version.cmp(&host)) {
        Ok(Ordering::Equal) => Ok(()),
        Ok(Ordering::Greater) => Err(ApiMismatch {
            declared: declared.to_owned(),
            newer: true,
            subject: Subject::Api,
        }),
        Ok(Ordering::Less) | Err(_) => Err(ApiMismatch {
            declared: declared.to_owned(),
            newer: false,
            subject: Subject::Api,
        }),
    }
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
        let gadget = include_str!("../../../../../gadgets/gadget-sdk/wit/torchsnap-gadget.wit");
        let host = include_str!("../../../../../gadgets/gadget-sdk/wit/deps/host/host.wit");
        for (wit, package) in [(gadget, "torchsnap:gadget"), (host, "torchsnap:host")] {
            let version = package_version(wit, package);
            let mut parts = version.split('.');
            let (major, minor) = (parts.next().expect("major"), parts.next().expect("minor"));
            assert_eq!(HOST_GADGET_API, format!("{major}.{minor}"), "{package}");
        }
        parse(HOST_GADGET_API).expect("the constant has the declared shape");
    }

    #[test]
    fn a_linker_error_for_a_host_package_import_names_the_mismatch() {
        let message = "component imports instance `torchsnap:host/clipboard@0.1.0`, but a \
                       matching implementation was not found in the linker";
        let mismatch = from_linker_error(message).expect("a versioned torchsnap import");
        assert!(mismatch.to_string().contains("API 0.1"), "{mismatch}");
    }

    #[test]
    fn a_gadget_without_api_passes() {
        assert_eq!(check(None), Ok(()));
    }

    #[test]
    fn the_api_of_the_host_passes() {
        assert_eq!(check(Some(HOST_GADGET_API)), Ok(()));
    }

    #[test]
    fn an_older_api_tells_developers_to_rebuild_against_the_current_sdk() {
        let mismatch = check(Some("0.2")).expect_err("older");
        assert_eq!(
            mismatch.to_string(),
            "built for gadget API 0.2, this Torchsnap needs 0.9, rebuild the gadget against the current SDK"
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
        let mismatch = check(Some("0.10")).expect_err("newer");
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
            "built for gadget API 0.1, this Torchsnap needs 0.9, rebuild the gadget against the current SDK"
        );
    }

    #[test]
    fn a_linker_error_for_a_newer_import_is_a_newer_api() {
        let error = "component imports instance `torchsnap:gadget/logging@0.10.2`, but a matching \
            implementation was not found in the linker";
        let mismatch = from_linker_error(error).expect("names a versioned gadget import");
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
        let error = "component imports instance `torchsnap:host/clipboard@0.9.0`, but a matching \
            implementation was not found in the linker";
        assert_eq!(from_linker_error(error), None);
    }

    #[test]
    fn a_newer_major_is_a_newer_api_too() {
        let mismatch = check(Some("1.0")).expect_err("newer major");
        assert_eq!(
            mismatch.to_string(),
            "built for gadget API 1.0, this Torchsnap supports up to 0.9, update Torchsnap"
        );
    }

    #[test]
    fn the_same_version_written_with_leading_zeros_passes() {
        assert_eq!(check(Some("00.09")), Ok(()));
    }
}
