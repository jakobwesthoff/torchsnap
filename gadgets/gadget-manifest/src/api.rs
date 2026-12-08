// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The gadget API version a manifest declares in `[gadget] api`.
//!
//! A WIT package at `0.x` breaks with every minor version, and a
//! component built for another one fails to instantiate with a message
//! about a missing linker instance. The manifest therefore has to say
//! which API the component was built for, and the host judges that
//! declaration alone: it never reads the version out of an import name or
//! out of wasmtime's error text.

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
    minor: 14,
};

/// The package of the host services a gadget imports.
pub const HOST_PACKAGE_API: PackageApi = PackageApi {
    package: "torchsnap:host",
    major: 0,
    minor: 14,
};

/// The gadget API of this host: the version of each WIT package it
/// registers. A test pins both rows to the package lines of the WIT
/// files, so a version bump there fails until this follows.
pub const HOST_GADGET_API: [PackageApi; 2] = [GADGET_PACKAGE_API, HOST_PACKAGE_API];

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
}

/// Which way a declared version misses the host's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    Older,
    Newer,
}

/// Whether something built against `declared` runs on `host`'s
/// registration. A `0.x` package breaks with every minor, so only the
/// same version runs.
fn judge(host: &PackageApi, declared: (u32, u32)) -> Result<(), Direction> {
    let host_version = (host.major, host.minor);
    match declared.cmp(&host_version) {
        std::cmp::Ordering::Equal => Ok(()),
        std::cmp::Ordering::Greater => Err(Direction::Newer),
        std::cmp::Ordering::Less => Err(Direction::Older),
    }
}

impl fmt::Display for ApiMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let declared = &self.declared;
        let host = GADGET_PACKAGE_API.track();
        if self.newer {
            write!(
                f,
                "built for gadget API {declared}, this Torchsnap supports up to {host}, \
                 update Torchsnap"
            )
        } else {
            write!(
                f,
                "built for gadget API {declared}, this Torchsnap needs {host}, rebuild the \
                 gadget against the current SDK"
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

/// Whether a gadget that declares `declared` can run on this host. A
/// declaration that is not `major.minor` counts as older, since the
/// manifest parser rejects those before a gadget gets here.
pub fn check(declared: &str) -> Result<(), ApiMismatch> {
    let direction = match parse(declared) {
        Ok(version) => judge(&GADGET_PACKAGE_API, version),
        Err(_) => Err(Direction::Older),
    };
    direction.map_err(|direction| ApiMismatch {
        declared: declared.to_owned(),
        newer: direction == Direction::Newer,
    })
}

#[cfg(test)]
#[path = "api_tests.rs"]
mod tests;
