// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The seam between the update state machine and the code that finds,
//! checks and installs an update.
//!
//! The state machine and the update window see only [`UpdateBackend`]
//! and the types here. `FeedBackend` (`engine.rs`) is the one backend:
//! Torchsnap's feed, its minisign key and a bundle swap. A Sparkle
//! backend could implement the same trait later without changes to the
//! window or the model.
//!
//! The engine lives in core, but replacing the running `.app` and
//! starting it again need the operating system. The engine reaches those
//! through [`BundleSwap`], which the app implements over the platform
//! crate and hands in as `Arc<dyn BundleSwap>`.
//!
//! Every call here blocks on network or disk. Callers run them off the
//! main thread.

use std::any::Any;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use semver::Version;

use super::download::DownloadError;
use super::location::LocationProblem;
use crate::error::{Cause, Chain};

// =========================================================
// The backend trait and what a check returns
// =========================================================

pub trait UpdateBackend: Send + Sync {
    /// Asks whether a release newer than `context.installed` exists.
    fn check(&self, context: &CheckContext) -> Result<CheckOutcome, CheckError>;

    /// Downloads, verifies and installs `offer`. Returns once the new
    /// bundle is in place. The running process keeps executing the old
    /// code until [`UpdateBackend::relaunch`] and the app's quit.
    fn install(&self, offer: &Offer, progress: &dyn Fn(Progress)) -> Result<(), InstallError>;

    /// Arranges for the installed bundle to start once this process has
    /// exited. The caller writes the "show launcher" marker before and
    /// quits the app right after.
    fn relaunch(&self) -> Result<(), InstallError>;
}

/// What a check needs to know about the running app and system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckContext {
    pub installed: Version,
    /// The running macOS version as (major, minor, patch), read by the
    /// platform crate.
    pub os_version: (u32, u32, u32),
}

#[derive(Debug, Clone)]
pub enum CheckOutcome {
    UpToDate,
    Available(Offer),
    /// A newer release exists, but it needs a newer macOS than this Mac
    /// runs. It is never offered for install.
    Unsupported {
        version: Version,
        needs: (u32, u32, u32),
    },
}

/// A release the user can install.
///
/// The token is the backend's own data (for `FeedBackend` the archive
/// URL and its signature). The state machine passes the offer back to
/// [`UpdateBackend::install`] unchanged and never looks inside.
#[derive(Clone)]
pub struct Offer {
    pub version: Version,
    pub notes: Option<String>,
    pub pub_date: Option<String>,
    /// The whole feed as received, for `release_notes`, which reads its
    /// `releases` array. Unsigned input.
    pub feed: serde_json::Value,
    /// Set when the running copy cannot replace itself where it is. The
    /// window then offers the download instead of the install.
    pub location_problem: Option<LocationProblem>,
    token: Arc<dyn Any + Send + Sync>,
}

impl Offer {
    pub fn new(
        version: Version,
        notes: Option<String>,
        pub_date: Option<String>,
        feed: serde_json::Value,
        location_problem: Option<LocationProblem>,
        token: Arc<dyn Any + Send + Sync>,
    ) -> Self {
        Self {
            version,
            notes,
            pub_date,
            feed,
            location_problem,
            token,
        }
    }

    /// The backend's token, if it has type `T`. An offer made by another
    /// backend yields `None`.
    pub fn token<T: Any>(&self) -> Option<&T> {
        self.token.downcast_ref()
    }
}

impl fmt::Debug for Offer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Offer")
            .field("version", &self.version)
            .field("notes", &self.notes)
            .field("pub_date", &self.pub_date)
            .field("location_problem", &self.location_problem)
            .finish_non_exhaustive()
    }
}

/// Install progress, in the order it happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    Downloading { downloaded: u64, total: Option<u64> },
    Verifying,
    Installing,
}

// =========================================================
// Errors and the sentences the update window shows for them
// =========================================================
//
// `Display` names what failed and never prints a cause. The window's
// sentence comes from `sentence()`; its wording follows the Tauri app's
// update window, whose texts users already know. `detail()` adds the
// technical cause, for copying and for the log.

/// The part of an update that went wrong, as the window and the control
/// commands name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailedStep {
    Check,
    Download,
    Verify,
    Extract,
    Install,
    Relaunch,
}

impl FailedStep {
    /// The name in the window and in `update.status`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Check => "check",
            Self::Download => "download",
            Self::Verify => "verify",
            Self::Extract => "extract",
            Self::Install => "install",
            Self::Relaunch => "relaunch",
        }
    }

    /// Whether "Try Again" runs the install again for the same offer.
    /// A failed check asks the feed again. After a failed relaunch the
    /// new bundle is already in place, so installing it again would
    /// replace it with itself.
    pub fn retries_install(self) -> bool {
        matches!(
            self,
            Self::Download | Self::Verify | Self::Extract | Self::Install
        )
    }
}

/// The window sentence, then the technical cause on the next line.
fn with_cause(sentence: &str, cause: &dyn fmt::Display) -> String {
    format!("{sentence}\n{cause}")
}

#[derive(Debug, thiserror::Error)]
pub enum CheckError {
    /// The feed could not be fetched: no connection, TLS failure, an
    /// HTTP error status.
    #[error("the update feed is unreachable")]
    Unreachable(#[source] DownloadError),
    /// The feed arrived but is malformed or misses what this Mac needs.
    #[error("the update feed is invalid")]
    InvalidFeed(#[source] Cause),
}

impl CheckError {
    /// The feed arrived but cannot be used, for the reason `source` gives.
    pub fn invalid_feed(source: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::InvalidFeed(Box::new(source))
    }

    /// The sentence the update window shows.
    pub fn sentence(&self) -> String {
        match self {
            Self::Unreachable(_) => "Torchsnap could not get update information from \
                 torchsnap.app. Check the internet connection and try again later."
                .into(),
            Self::InvalidFeed(_) => {
                "The update information on torchsnap.app is incomplete. Try again later.".into()
            }
        }
    }

    /// The window sentence and the technical cause, for copying.
    pub fn detail(&self) -> String {
        match self {
            Self::Unreachable(source) => with_cause(&self.sentence(), &Chain(source)),
            Self::InvalidFeed(source) => with_cause(&self.sentence(), &Chain(source.as_ref())),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    /// The running copy cannot replace itself where it is.
    #[error("the app cannot replace itself where it is")]
    Location(LocationProblem),
    /// `host` is the archive URL's host, which differs from the feed's.
    #[error("the update download failed")]
    Download {
        host: Option<String>,
        #[source]
        source: DownloadError,
    },
    /// The archive failed the signature check, the signed version check,
    /// the archive layout rules or the staged bundle's code signature.
    #[error("the update could not be verified")]
    Verification(#[source] Cause),
    /// Nothing installed was touched, but the update could not be staged.
    #[error("the update could not be staged")]
    Staging(#[source] Cause),
    /// The swap needed an administrator password and the prompt was
    /// cancelled.
    #[error("the administrator prompt was cancelled")]
    AuthorizationCancelled,
    /// The swap failed. When the previous app could not be put back,
    /// `kept_backup` says where it is.
    #[error("the app could not be replaced")]
    Replace {
        #[source]
        source: Cause,
        kept_backup: Option<PathBuf>,
    },
    #[error("the app could not restart itself")]
    Relaunch(#[source] Cause),
}

impl InstallError {
    /// The step the install was in when it failed.
    pub fn step(&self) -> FailedStep {
        match self {
            Self::Download { .. } => FailedStep::Download,
            Self::Verification(_) => FailedStep::Verify,
            Self::Staging(_) => FailedStep::Extract,
            Self::Location(_) | Self::AuthorizationCancelled | Self::Replace { .. } => {
                FailedStep::Install
            }
            Self::Relaunch(_) => FailedStep::Relaunch,
        }
    }

    /// The sentence the update window shows.
    pub fn sentence(&self) -> String {
        match self {
            Self::Location(problem) => problem.message().into(),
            Self::Download {
                host: Some(host), ..
            } => format!(
                "Torchsnap could not download the update from {host}. \
                 Check the internet connection and try again later."
            ),
            Self::Download { host: None, .. } => "Torchsnap could not download the update. \
                 Check the internet connection and try again later."
                .into(),
            Self::Verification(_) => {
                "The downloaded update could not be verified, so it was not installed.".into()
            }
            Self::Staging(source) => format!(
                "Torchsnap could not prepare the update: {}",
                Chain(source.as_ref())
            ),
            Self::AuthorizationCancelled => {
                "Installing the update needs an administrator password, and none was given.".into()
            }
            Self::Replace {
                source,
                kept_backup: None,
            } => format!(
                "Torchsnap could not replace itself: {}",
                Chain(source.as_ref())
            ),
            Self::Replace {
                source,
                kept_backup: Some(backup),
            } => format!(
                "Torchsnap could not replace itself: {}. \
                 The previous version is kept at {}.",
                Chain(source.as_ref()),
                backup.display()
            ),
            Self::Relaunch(_) => "The update is installed, but Torchsnap could not restart \
                 itself. Open Torchsnap again to use the new version."
                .into(),
        }
    }

    /// The window sentence and the technical cause, for copying.
    pub fn detail(&self) -> String {
        let sentence = self.sentence();
        match self {
            Self::Download { source, .. } => with_cause(&sentence, &Chain(source)),
            Self::Verification(source) | Self::Staging(source) | Self::Relaunch(source) => {
                with_cause(&sentence, &Chain(source.as_ref()))
            }
            Self::Replace {
                source,
                kept_backup,
            } => {
                let cause = Chain(source.as_ref()).to_string();
                match kept_backup {
                    Some(backup) => with_cause(
                        &sentence,
                        &format!("{cause} (backup kept at {})", backup.display()),
                    ),
                    None => with_cause(&sentence, &cause),
                }
            }
            Self::Location(_) | Self::AuthorizationCancelled => sentence,
        }
    }
}

// =========================================================
// The bundle swap, implemented by the app over the platform crate
// =========================================================

/// Which code signatures the swap accepts on the staged bundle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignaturePolicy {
    /// A valid signature that satisfies the running app's designated
    /// requirement, so an update comes from the same signing team as the
    /// installed app and keeps its privacy grants.
    MatchRunningApp,
    /// Any valid signature, ad hoc included. Only builds with the
    /// `test-update-trust` feature use it, for the local rehearsal.
    AnyValid,
}

/// The operating-system half of an install.
///
/// The engine calls, in this order: [`locate`](Self::locate),
/// [`staging_root`](Self::staging_root), then it creates its own staging
/// directory inside that root and extracts the archive to
/// `<staging dir>/<Name>.app`, then [`verify_staged`](Self::verify_staged)
/// and [`install`](Self::install). The engine owns the staging directory
/// and deletes it, with everything the swap left in it, once `install`
/// returns. After a failed `install` it keeps the directory when a
/// [`SwapError::Replace`] names a kept backup inside it, when `bundle` is
/// missing, or when `<staged>.previous` exists, the place a swap that
/// moves the installed app aside puts it.
pub trait BundleSwap: Send + Sync {
    /// The `.app` bundle that holds the running executable. Classifying
    /// it (disk image, App Translocation) is `location.rs`'s job.
    fn locate(&self) -> Result<PathBuf, SwapError>;

    /// A directory on the same volume as `bundle`. The swap is a rename,
    /// which works only within one volume.
    fn staging_root(&self, bundle: &Path) -> Result<PathBuf, SwapError>;

    /// Whether the volume that holds `bundle` is mounted read-only.
    fn volume_is_read_only(&self, bundle: &Path) -> Result<bool, SwapError>;

    /// Whether the volume that holds `bundle` is a mounted disk image. Asked
    /// only for a bundle on a read-only volume under `/Volumes`, to word the
    /// refusal of an update.
    fn volume_is_disk_image(&self, bundle: &Path) -> Result<bool, SwapError>;

    /// Checks the code signature of the staged bundle under `policy`
    /// before anything installed is touched.
    fn verify_staged(&self, staged: &Path, policy: SignaturePolicy) -> Result<(), SwapError>;

    /// Puts `staged` in place of `bundle`, asking for an administrator
    /// password only when the plain swap is not permitted. The privileged
    /// install checks its own copy under `policy` again and requires its
    /// `CFBundleShortVersionString` to be `version`, the signed version.
    fn install(
        &self,
        staged: &Path,
        bundle: &Path,
        version: &str,
        policy: SignaturePolicy,
    ) -> Result<(), SwapError>;

    /// Starts `bundle` once this process has exited.
    fn relaunch(&self, bundle: &Path) -> Result<(), SwapError>;
}

#[derive(Debug, thiserror::Error)]
pub enum SwapError {
    /// The running executable is not inside an `.app` bundle (`cargo
    /// run`, a development build).
    #[error("{} is not inside an app bundle", .0.display())]
    NotInBundle(PathBuf),
    /// No directory on the app's volume can hold the staged bundle.
    #[error("no directory on the app's volume can hold the update")]
    NoStagingRoot(#[source] Cause),
    /// The mount flags of the app's volume, or whether it is a disk image,
    /// cannot be read.
    #[error("the volume of the app cannot be read")]
    Volume(#[source] Cause),
    #[error("the code signature of the staged app is invalid")]
    InvalidCodeSignature(#[source] Cause),
    #[error("the administrator prompt was cancelled")]
    AuthorizationCancelled,
    #[error("replacing the app failed")]
    Replace {
        #[source]
        source: Cause,
        kept_backup: Option<PathBuf>,
    },
    #[error("relaunch failed")]
    Relaunch(#[source] Cause),
}

#[cfg(test)]
mod tests {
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
        let error =
            InstallError::Staging(Box::new(SwapError::NoStagingRoot("no volume match".into())));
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
}
