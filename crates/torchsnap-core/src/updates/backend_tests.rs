// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn offer_with_token(token: Arc<dyn Any + Send + Sync>) -> Offer {
    Offer::new(
        Version::new(0, 17, 0),
        None,
        None,
        serde_json::Value::Null,
        None,
        token,
    )
}

#[test]
fn offer_hands_its_token_back_to_the_backend_that_made_it() {
    let offer = offer_with_token(Arc::new(String::from("archive")));
    assert_eq!(offer.token::<String>().map(String::as_str), Some("archive"));
}

#[test]
fn offer_token_of_another_type_is_none() {
    let offer = offer_with_token(Arc::new(42_u32));
    assert_eq!(offer.token::<String>(), None);
}

fn transport(detail: &str) -> DownloadError {
    DownloadError::Transport(detail.into())
}

#[test]
fn check_errors_keep_the_wording_of_the_tauri_update_window() {
    assert_eq!(
        CheckError::Unreachable(transport("dns")).sentence(),
        "Torchsnap could not get update information from torchsnap.app. \
             Check the internet connection and try again later."
    );
    assert_eq!(
        CheckError::InvalidFeed("no version".into()).sentence(),
        "The update information on torchsnap.app is incomplete. Try again later."
    );
}

#[test]
fn download_error_names_the_archive_host_when_known() {
    let error = InstallError::Download {
        host: Some("github.com".into()),
        source: transport("timeout"),
    };
    assert_eq!(
        error.sentence(),
        "Torchsnap could not download the update from github.com. \
             Check the internet connection and try again later."
    );
    let error = InstallError::Download {
        host: None,
        source: transport("timeout"),
    };
    assert!(
        error
            .sentence()
            .starts_with("Torchsnap could not download the update. ")
    );
}

#[test]
fn verification_error_hides_the_cause_from_the_window() {
    let error = InstallError::Verification("signed version 0.16.0 differs".into());
    assert_eq!(
        error.sentence(),
        "The downloaded update could not be verified, so it was not installed."
    );
}

#[test]
fn replace_error_names_a_kept_backup() {
    let error = InstallError::Replace {
        source: "Operation not permitted".into(),
        kept_backup: Some(PathBuf::from(
            "/Applications/Torchsnap (previous version).app",
        )),
    };
    assert_eq!(
        error.sentence(),
        "Torchsnap could not replace itself: Operation not permitted. \
             The previous version is kept at /Applications/Torchsnap (previous version).app."
    );
}

#[test]
fn staging_error_puts_the_whole_cause_chain_in_the_sentence() {
    let error = InstallError::Staging(Box::new(SwapError::NoStagingRoot("no volume match".into())));
    assert_eq!(
        error.sentence(),
        "Torchsnap could not prepare the update: \
             no directory on the app's volume can hold the update: no volume match"
    );
}

#[test]
fn display_names_the_failure_and_never_prints_a_cause() {
    let cases: Vec<(InstallError, &str)> = vec![
        (
            InstallError::Location(LocationProblem::DiskImage),
            "the app cannot replace itself where it is",
        ),
        (
            InstallError::Download {
                host: None,
                source: transport("timeout"),
            },
            "the update download failed",
        ),
        (
            InstallError::Verification("bad".into()),
            "the update could not be verified",
        ),
        (
            InstallError::Staging("disk full".into()),
            "the update could not be staged",
        ),
        (
            InstallError::AuthorizationCancelled,
            "the administrator prompt was cancelled",
        ),
        (
            InstallError::Replace {
                source: "mv failed".into(),
                kept_backup: None,
            },
            "the app could not be replaced",
        ),
        (
            InstallError::Relaunch("no /bin/sh".into()),
            "the app could not restart itself",
        ),
    ];
    for (error, display) in cases {
        assert_eq!(error.to_string(), display);
    }
    assert_eq!(
        CheckError::Unreachable(transport("dns")).to_string(),
        "the update feed is unreachable"
    );
    assert_eq!(
        CheckError::InvalidFeed("no version".into()).to_string(),
        "the update feed is invalid"
    );
}

#[test]
fn every_install_error_names_the_step_it_failed_in() {
    let cases = [
        (
            InstallError::Location(LocationProblem::DiskImage),
            FailedStep::Install,
        ),
        (
            InstallError::Download {
                host: None,
                source: transport(""),
            },
            FailedStep::Download,
        ),
        (InstallError::Verification("".into()), FailedStep::Verify),
        (InstallError::Staging("".into()), FailedStep::Extract),
        (InstallError::AuthorizationCancelled, FailedStep::Install),
        (
            InstallError::Replace {
                source: "".into(),
                kept_backup: None,
            },
            FailedStep::Install,
        ),
        (InstallError::Relaunch("".into()), FailedStep::Relaunch),
    ];
    for (error, step) in cases {
        assert_eq!(error.step(), step, "{error:?}");
    }
}

#[test]
fn only_the_install_steps_retry_without_a_new_check() {
    assert!(!FailedStep::Check.retries_install());
    assert!(FailedStep::Download.retries_install());
    assert!(FailedStep::Verify.retries_install());
    assert!(FailedStep::Extract.retries_install());
    assert!(FailedStep::Install.retries_install());
    assert!(!FailedStep::Relaunch.retries_install());
}

#[test]
fn the_detail_adds_the_technical_cause_to_the_window_sentence() {
    let error = InstallError::Verification("signed version 0.16.0 differs".into());
    let detail = error.detail();
    assert!(detail.contains(&error.sentence()), "{detail}");
    assert!(detail.contains("signed version 0.16.0 differs"), "{detail}");

    let error = CheckError::Unreachable(transport("dns error: SERVFAIL"));
    assert!(error.detail().contains("dns error: SERVFAIL"));
    assert!(error.detail().contains(&error.sentence()));

    let error = InstallError::Replace {
        source: "Operation not permitted".into(),
        kept_backup: Some(PathBuf::from("/Applications/Old.app")),
    };
    assert!(error.detail().contains("Operation not permitted"));
    assert!(error.detail().contains("/Applications/Old.app"));
}

#[test]
fn location_error_shows_the_location_sentence() {
    let error = InstallError::Location(LocationProblem::DiskImage);
    assert!(
        error
            .sentence()
            .starts_with("Torchsnap is running straight from the disk image")
    );
}

/// A cause the way the platform builds one: an OS error under two
/// contexts.
fn contexted_cause() -> Cause {
    use anyhow::Context as _;
    let io: Result<(), std::io::Error> = Err(std::io::Error::from_raw_os_error(13));
    io.context("/Applications")
        .context("outer step")
        .expect_err("the io error is an error")
        .into()
}

#[test]
fn a_staging_sentence_carries_every_context_of_the_cause() {
    let sentence = InstallError::Staging(contexted_cause()).sentence();

    assert_eq!(
        sentence,
        "Torchsnap could not prepare the update: outer step: /Applications: \
             Permission denied (os error 13)"
    );
}

#[test]
fn a_replace_sentence_carries_every_context_of_the_cause() {
    let sentence = InstallError::Replace {
        source: contexted_cause(),
        kept_backup: None,
    }
    .sentence();

    assert_eq!(
        sentence,
        "Torchsnap could not replace itself: outer step: /Applications: \
             Permission denied (os error 13)"
    );
}
