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

use super::location::LocationProblem;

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
// Errors, worded for the update window
// =========================================================
//
// `Display` is the sentence the window shows. The fields keep the
// technical detail for the log. The wording follows the Tauri app's
// update window, whose texts users already know.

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
fn with_cause(sentence: &dyn fmt::Display, cause: &str) -> String {
    format!("{sentence}\n{cause}")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckError {
    /// The feed could not be fetched: no connection, TLS failure, an
    /// HTTP error status.
    Unreachable { detail: String },
    /// The feed arrived but is malformed or misses what this Mac needs.
    InvalidFeed { detail: String },
}

impl fmt::Display for CheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreachable { .. } => f.write_str(
                "Torchsnap could not get update information from torchsnap.app. \
                 Check the internet connection and try again later.",
            ),
            Self::InvalidFeed { .. } => f.write_str(
                "The update information on torchsnap.app is incomplete. Try again later.",
            ),
        }
    }
}

impl CheckError {
    /// The window sentence and the technical cause, for copying.
    pub fn detail(&self) -> String {
        match self {
            Self::Unreachable { detail } | Self::InvalidFeed { detail } => with_cause(self, detail),
        }
    }
}

impl std::error::Error for CheckError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallError {
    /// The running copy cannot replace itself where it is.
    Location(LocationProblem),
    /// `host` is the archive URL's host, which differs from the feed's.
    Download {
        host: Option<String>,
        detail: String,
    },
    /// The archive failed the signature check, the signed version check,
    /// the archive layout rules or the staged bundle's code signature.
    Verification {
        detail: String,
    },
    /// Nothing installed was touched, but the update could not be staged.
    Staging {
        detail: String,
    },
    /// The swap needed an administrator password and the prompt was
    /// cancelled.
    AuthorizationCancelled,
    /// The swap failed. When the previous app could not be put back,
    /// `kept_backup` says where it is.
    Replace {
        detail: String,
        kept_backup: Option<PathBuf>,
    },
    Relaunch {
        detail: String,
    },
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Location(problem) => f.write_str(problem.message()),
            Self::Download {
                host: Some(host), ..
            } => write!(
                f,
                "Torchsnap could not download the update from {host}. \
                 Check the internet connection and try again later."
            ),
            Self::Download { host: None, .. } => f.write_str(
                "Torchsnap could not download the update. \
                 Check the internet connection and try again later.",
            ),
            Self::Verification { .. } => {
                f.write_str("The downloaded update could not be verified, so it was not installed.")
            }
            Self::Staging { detail } => {
                write!(f, "Torchsnap could not prepare the update: {detail}")
            }
            Self::AuthorizationCancelled => f.write_str(
                "Installing the update needs an administrator password, and none was given.",
            ),
            Self::Replace {
                detail,
                kept_backup: None,
            } => write!(f, "Torchsnap could not replace itself: {detail}"),
            Self::Replace {
                detail,
                kept_backup: Some(backup),
            } => write!(
                f,
                "Torchsnap could not replace itself: {detail}. \
                 The previous version is kept at {}.",
                backup.display()
            ),
            Self::Relaunch { .. } => f.write_str(
                "The update is installed, but Torchsnap could not restart itself. \
                 Open Torchsnap again to use the new version.",
            ),
        }
    }
}

impl InstallError {
    /// The step the install was in when it failed.
    pub fn step(&self) -> FailedStep {
        match self {
            Self::Download { .. } => FailedStep::Download,
            Self::Verification { .. } => FailedStep::Verify,
            Self::Staging { .. } => FailedStep::Extract,
            Self::Location(_) | Self::AuthorizationCancelled | Self::Replace { .. } => {
                FailedStep::Install
            }
            Self::Relaunch { .. } => FailedStep::Relaunch,
        }
    }

    /// The window sentence and the technical cause, for copying.
    pub fn detail(&self) -> String {
        match self {
            Self::Download { detail, .. }
            | Self::Verification { detail }
            | Self::Staging { detail }
            | Self::Relaunch { detail } => with_cause(self, detail),
            Self::Replace {
                detail,
                kept_backup,
            } => match kept_backup {
                Some(backup) => with_cause(
                    self,
                    &format!("{detail} (backup kept at {})", backup.display()),
                ),
                None => with_cause(self, detail),
            },
            Self::Location(_) | Self::AuthorizationCancelled => self.to_string(),
        }
    }
}

impl std::error::Error for InstallError {}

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwapError {
    /// The running executable is not inside an `.app` bundle (`cargo
    /// run`, a development build).
    NotInBundle(PathBuf),
    /// No directory on the app's volume can hold the staged bundle.
    NoStagingRoot(String),
    InvalidCodeSignature(String),
    AuthorizationCancelled,
    Replace {
        detail: String,
        kept_backup: Option<PathBuf>,
    },
    Relaunch(String),
}

impl fmt::Display for SwapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotInBundle(path) => {
                write!(f, "{} is not inside an app bundle", path.display())
            }
            Self::NoStagingRoot(detail) => {
                write!(
                    f,
                    "no directory on the app's volume can hold the update: {detail}"
                )
            }
            Self::InvalidCodeSignature(detail) => {
                write!(
                    f,
                    "the code signature of the staged app is invalid: {detail}"
                )
            }
            Self::AuthorizationCancelled => f.write_str("the administrator prompt was cancelled"),
            Self::Replace { detail, .. } => f.write_str(detail),
            Self::Relaunch(detail) => write!(f, "relaunch failed: {detail}"),
        }
    }
}

impl std::error::Error for SwapError {}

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

    #[test]
    fn check_errors_keep_the_wording_of_the_tauri_update_window() {
        let unreachable = CheckError::Unreachable {
            detail: "dns".into(),
        };
        assert_eq!(
            unreachable.to_string(),
            "Torchsnap could not get update information from torchsnap.app. \
             Check the internet connection and try again later."
        );
        let invalid = CheckError::InvalidFeed {
            detail: "no version".into(),
        };
        assert_eq!(
            invalid.to_string(),
            "The update information on torchsnap.app is incomplete. Try again later."
        );
    }

    #[test]
    fn download_error_names_the_archive_host_when_known() {
        let error = InstallError::Download {
            host: Some("github.com".into()),
            detail: "timeout".into(),
        };
        assert_eq!(
            error.to_string(),
            "Torchsnap could not download the update from github.com. \
             Check the internet connection and try again later."
        );
        let error = InstallError::Download {
            host: None,
            detail: "timeout".into(),
        };
        assert!(
            error
                .to_string()
                .starts_with("Torchsnap could not download the update. ")
        );
    }

    #[test]
    fn verification_error_hides_the_detail_from_the_window() {
        let error = InstallError::Verification {
            detail: "signed version 0.16.0 differs".into(),
        };
        assert_eq!(
            error.to_string(),
            "The downloaded update could not be verified, so it was not installed."
        );
    }

    #[test]
    fn replace_error_names_a_kept_backup() {
        let error = InstallError::Replace {
            detail: "Operation not permitted".into(),
            kept_backup: Some(PathBuf::from(
                "/Applications/Torchsnap (previous version).app",
            )),
        };
        assert_eq!(
            error.to_string(),
            "Torchsnap could not replace itself: Operation not permitted. \
             The previous version is kept at /Applications/Torchsnap (previous version).app."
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
                    detail: String::new(),
                },
                FailedStep::Download,
            ),
            (
                InstallError::Verification {
                    detail: String::new(),
                },
                FailedStep::Verify,
            ),
            (
                InstallError::Staging {
                    detail: String::new(),
                },
                FailedStep::Extract,
            ),
            (InstallError::AuthorizationCancelled, FailedStep::Install),
            (
                InstallError::Replace {
                    detail: String::new(),
                    kept_backup: None,
                },
                FailedStep::Install,
            ),
            (
                InstallError::Relaunch {
                    detail: String::new(),
                },
                FailedStep::Relaunch,
            ),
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
        let error = InstallError::Verification {
            detail: "signed version 0.16.0 differs".into(),
        };
        let detail = error.detail();
        assert!(detail.contains(&error.to_string()), "{detail}");
        assert!(detail.contains("signed version 0.16.0 differs"), "{detail}");

        let error = CheckError::Unreachable {
            detail: "dns error: SERVFAIL".into(),
        };
        assert!(error.detail().contains("dns error: SERVFAIL"));
        assert!(error.detail().contains(&error.to_string()));

        let error = InstallError::Replace {
            detail: "Operation not permitted".into(),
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
                .to_string()
                .starts_with("Torchsnap is running straight from the disk image")
        );
    }
}
