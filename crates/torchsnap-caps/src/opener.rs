// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// OpenerCap
//
// Unified opener capability for URL, path, and reveal
// operations. Permission checking is internal:
//
//   - `open_url` gates on a scheme allowlist. A wildcard
//     entry `"*"` permits any scheme.
//   - `open_path` and `reveal_path` are boolean gates and accept
//     absolute paths only.
//
// Constructed with both permission config and platform
// closures. The closures call `HostServices`;
// tests inject mock closures for isolation.
// =========================================================

use torchsnap_base::error::{Cause, Chain};
use torchsnap_host_api::host::{HostError, OpenLimit};

/// Error type for opener operations.
#[derive(Debug, thiserror::Error)]
pub enum OpenerCapError {
    #[error("permission denied: {0}")]
    PermissionDenied(String),
    #[error("invalid URL")]
    InvalidUrl {
        url: String,
        #[source]
        source: url::ParseError,
    },
    /// The path a gadget passed is not absolute. The text omits the path
    /// like the other refusals do, since it reaches the log file.
    #[error("relative path")]
    RelativePath,
    /// What the host reported for a failed open or reveal. The source is
    /// the host's own cause, so the chain reads `backend failure: <cause>`
    /// and the host's step ("open the path") stays out of the launcher
    /// footer.
    #[error("backend failure")]
    BackendFailure(#[source] Cause),
}

impl From<HostError> for OpenerCapError {
    fn from(error: HostError) -> Self {
        Self::BackendFailure(error.into_cause())
    }
}

impl OpenerCapError {
    /// The text of the WIT variant's payload: the URL that did not
    /// parse, or what the host reported for a failed backend.
    pub fn guest_message(&self) -> String {
        match self {
            Self::PermissionDenied(message) => message.clone(),
            Self::InvalidUrl { url, .. } => url.clone(),
            Self::RelativePath => self.to_string(),
            Self::BackendFailure(cause) => Chain(cause.as_ref()).to_string(),
        }
    }
}

/// Permission configuration for constructing an `OpenerCap`.
pub struct OpenerPermissions {
    pub schemes: Vec<String>,
    pub open_path: bool,
    pub reveal_path: bool,
}

/// Platform opener backend: takes the URL or path to act on and the
/// limit of the wait for the system, returns the host's error on
/// failure. Shared shape for `open_url_fn`, `open_path_fn`, and
/// `reveal_path_fn`.
type OpenerBackendFn = Box<dyn Fn(&str, &OpenLimit) -> Result<(), HostError> + Send + Sync>;

pub struct OpenerCap {
    schemes: Vec<String>,
    allow_open_path: bool,
    allow_reveal_path: bool,
    open_url_fn: OpenerBackendFn,
    open_path_fn: OpenerBackendFn,
    reveal_path_fn: OpenerBackendFn,
}

impl OpenerCap {
    /// Construct from permission config and the host's opening
    /// services.
    pub fn from_services(
        services: std::sync::Arc<dyn torchsnap_host_api::host::HostServices>,
        permissions: OpenerPermissions,
    ) -> Self {
        let url_services = std::sync::Arc::clone(&services);
        let path_services = std::sync::Arc::clone(&services);
        let reveal_services = services;

        Self::from_closures(
            permissions,
            Box::new(move |url: &str, limit: &OpenLimit| url_services.open_url(url, limit)),
            Box::new(move |path: &str, limit: &OpenLimit| path_services.open_path(path, limit)),
            Box::new(move |path: &str, limit: &OpenLimit| reveal_services.reveal_path(path, limit)),
        )
    }

    /// Construct from permission config and explicit closures.
    pub fn from_closures(
        permissions: OpenerPermissions,
        open_url_fn: OpenerBackendFn,
        open_path_fn: OpenerBackendFn,
        reveal_path_fn: OpenerBackendFn,
    ) -> Self {
        Self {
            schemes: permissions.schemes,
            allow_open_path: permissions.open_path,
            allow_reveal_path: permissions.reveal_path,
            open_url_fn,
            open_path_fn,
            reveal_path_fn,
        }
    }

    /// Whether `open_url` would take `url`'s scheme.
    pub fn permits_url(&self, url: &str) -> bool {
        check_scheme(&self.schemes, url).is_ok()
    }

    pub fn open_url(&self, url: &str, limit: &OpenLimit) -> Result<(), OpenerCapError> {
        check_scheme(&self.schemes, url)?;
        (self.open_url_fn)(url, limit).map_err(OpenerCapError::from)
    }

    pub fn open_path(&self, path: &str, limit: &OpenLimit) -> Result<(), OpenerCapError> {
        if !self.allow_open_path {
            return Err(OpenerCapError::PermissionDenied(
                "open-path not granted".into(),
            ));
        }
        check_absolute(path)?;
        (self.open_path_fn)(path, limit).map_err(OpenerCapError::from)
    }

    pub fn reveal_path(&self, path: &str, limit: &OpenLimit) -> Result<(), OpenerCapError> {
        if !self.allow_reveal_path {
            return Err(OpenerCapError::PermissionDenied(
                "reveal-path not granted".into(),
            ));
        }
        check_absolute(path)?;
        (self.reveal_path_fn)(path, limit).map_err(OpenerCapError::from)
    }
}

/// open(1) resolves a relative path against the working directory of the
/// Torchsnap process, which the gadget neither controls nor knows. It also
/// opens an argument shaped like a URL as a URL, so a string such as
/// `https://example.com` would pass the `schemes` allowlist through the
/// path calls. An absolute path is the one form that means the same file
/// for every process.
fn check_absolute(path: &str) -> Result<(), OpenerCapError> {
    if std::path::Path::new(path).is_absolute() {
        Ok(())
    } else {
        Err(OpenerCapError::RelativePath)
    }
}

fn check_scheme(allowed: &[String], url: &str) -> Result<(), OpenerCapError> {
    if allowed.iter().any(|s| s == "*") {
        return Ok(());
    }
    let parsed = url::Url::parse(url).map_err(|source| OpenerCapError::InvalidUrl {
        url: url.to_string(),
        source,
    })?;
    let scheme = parsed.scheme();
    if allowed.iter().any(|s| s.eq_ignore_ascii_case(scheme)) {
        Ok(())
    } else {
        Err(OpenerCapError::PermissionDenied(format!(
            "scheme not permitted: {scheme}"
        )))
    }
}

#[cfg(test)]
#[path = "opener_tests.rs"]
mod tests;
