// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A comparable summary of a [`PlatformError`] for tests. The error holds
//! its cause and so cannot derive `PartialEq`; the summary keeps what a
//! test pins: the variant, the operation, the kept backup and the cause's
//! text.

#[cfg(target_os = "macos")]
use std::path::PathBuf;

#[cfg(target_os = "macos")]
use crate::{PlatformError, PlatformResult};

/// An error and its sources as `outer: inner: root`.
pub(crate) fn chain(error: &(dyn std::error::Error + 'static)) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

/// The first error of type `T` among `error`'s sources, `error` included.
#[cfg(target_os = "macos")]
pub(crate) fn find_source<'a, T: std::error::Error + 'static>(
    error: &'a (dyn std::error::Error + 'static),
) -> Option<&'a T> {
    std::iter::successors(Some(error), |error| error.source())
        .find_map(|error| error.downcast_ref::<T>())
}

/// The macOS tests compare errors; no other platform has such a test.
#[cfg(target_os = "macos")]
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ErrorSummary {
    kind: &'static str,
    operation: &'static str,
    cause: Option<String>,
    kept_backup: Option<PathBuf>,
}

#[cfg(target_os = "macos")]
impl ErrorSummary {
    pub(crate) fn failed(operation: &'static str, cause: &str) -> Self {
        Self {
            kind: "Failed",
            operation,
            cause: Some(cause.to_owned()),
            kept_backup: None,
        }
    }

    pub(crate) fn not_replaced(
        operation: &'static str,
        cause: &str,
        kept_backup: Option<PathBuf>,
    ) -> Self {
        Self {
            kind: "NotReplaced",
            operation,
            cause: Some(cause.to_owned()),
            kept_backup,
        }
    }
}

#[cfg(target_os = "macos")]
impl From<PlatformError> for ErrorSummary {
    fn from(error: PlatformError) -> Self {
        let cause = std::error::Error::source(&error).map(chain);
        match error {
            PlatformError::Unsupported { operation } => Self {
                kind: "Unsupported",
                operation,
                cause,
                kept_backup: None,
            },
            PlatformError::NotMainThread { operation } => Self {
                kind: "NotMainThread",
                operation,
                cause,
                kept_backup: None,
            },
            PlatformError::Failed { operation, .. } => Self {
                kind: "Failed",
                operation,
                cause,
                kept_backup: None,
            },
            PlatformError::Cancelled { operation } => Self {
                kind: "Cancelled",
                operation,
                cause,
                kept_backup: None,
            },
            PlatformError::NotReplaced {
                operation,
                kept_backup,
                ..
            } => Self {
                kind: "NotReplaced",
                operation,
                cause,
                kept_backup,
            },
        }
    }
}

/// The result with its error summarised, so it compares with `assert_eq!`.
#[cfg(target_os = "macos")]
pub(crate) fn summary<T>(result: PlatformResult<T>) -> Result<T, ErrorSummary> {
    result.map_err(ErrorSummary::from)
}
