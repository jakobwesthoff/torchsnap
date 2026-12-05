// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Torchsnap's own updater (ADR 0079).
//!
//! It reads the same feed, trusts the same minisign key and installs the
//! same `Torchsnap.app.tar.gz` as the `tauri-plugin-updater` of 0.16.x
//! (ADR 0053), so both generations update from one release.
//!
//! - [`backend`]: the seam. The state machine and the update window know
//!   [`backend::UpdateBackend`] and its types, never the engine.
//! - [`engine`]: `FeedBackend`, the backend built from [`feed`],
//!   [`verify`], [`download`] and [`extract`], with the bundle swap behind
//!   [`backend::BundleSwap`], which the app implements over the platform
//!   crate.
//! - [`location`]: which install locations can replace themselves.
//! - [`state`], [`schedule`], [`release_notes`], [`marker`]: the update
//!   state machine, the check schedule, the release notes the window shows
//!   and the "show launcher after update" marker.

pub mod backend;
pub mod download;
pub mod engine;
pub mod extract;
pub mod feed;
pub mod location;
pub mod marker;
pub mod release_notes;
pub mod schedule;
pub mod state;
#[cfg(test)]
mod testkit;
pub mod verify;

use backend::{CheckError, InstallError};

/// The sentence the update window shows for a failed update. `error` is
/// what `Phase::Failed` holds: a [`CheckError`] or an [`InstallError`]
/// at its root. Any other error has no window sentence of its own, so
/// its whole chain stands in.
pub fn failure_sentence(error: &anyhow::Error) -> String {
    if let Some(error) = error.downcast_ref::<CheckError>() {
        error.sentence()
    } else if let Some(error) = error.downcast_ref::<InstallError>() {
        error.sentence()
    } else {
        format!("{error:#}")
    }
}

/// The sentence and the technical cause, for "Copy details".
pub fn failure_detail(error: &anyhow::Error) -> String {
    if let Some(error) = error.downcast_ref::<CheckError>() {
        error.detail()
    } else if let Some(error) = error.downcast_ref::<InstallError>() {
        error.detail()
    } else {
        format!("{error:#}")
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use download::DownloadError;

    #[test]
    fn a_check_failure_reads_as_the_check_sentence_and_detail() {
        let error = anyhow::Error::new(CheckError::Unreachable(DownloadError::Status(500)));
        assert_eq!(
            failure_sentence(&error),
            "Torchsnap could not get update information from torchsnap.app. \
             Check the internet connection and try again later."
        );
        assert_eq!(
            failure_detail(&error),
            "Torchsnap could not get update information from torchsnap.app. \
             Check the internet connection and try again later.\n\
             the server answered with status 500"
        );
    }

    #[test]
    fn an_install_failure_reads_as_the_install_sentence_and_detail() {
        let error = anyhow::Error::new(InstallError::Replace {
            source: "Operation not permitted".into(),
            kept_backup: Some(PathBuf::from("/Applications/Old.app")),
        });
        assert_eq!(
            failure_sentence(&error),
            "Torchsnap could not replace itself: Operation not permitted. \
             The previous version is kept at /Applications/Old.app."
        );
        assert!(
            failure_detail(&error)
                .ends_with("\nOperation not permitted (backup kept at /Applications/Old.app)")
        );
    }

    #[test]
    fn any_other_failure_falls_back_to_its_chain() {
        let error = anyhow::anyhow!("disk full").context("write the marker");
        assert_eq!(failure_sentence(&error), "write the marker: disk full");
        assert_eq!(failure_detail(&error), "write the marker: disk full");
    }

    #[test]
    fn a_shared_failure_reads_through_its_deref() {
        let shared = crate::error::SharedError::new(InstallError::AuthorizationCancelled);
        assert_eq!(
            failure_sentence(&shared),
            "Installing the update needs an administrator password, and none was given."
        );
    }
}
