// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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
    let shared = torchsnap_base::error::SharedError::new(InstallError::AuthorizationCancelled);
    assert_eq!(
        failure_sentence(&shared),
        "Installing the update needs an administrator password, and none was given."
    );
}
