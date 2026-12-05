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
#[path = "api_tests.rs"]
mod tests;
