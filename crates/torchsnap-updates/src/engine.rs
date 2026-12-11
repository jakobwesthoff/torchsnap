// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `FeedBackend`: the update backend over Torchsnap's own feed
//! (ADR 0025).
//!
//! Check: fetch the feed, parse it, decide with `feed.rs`. Install, in
//! an order where everything before the swap touches nothing installed:
//!
//! 1. Refuse a copy that cannot replace itself (`location.rs`).
//! 2. Download the archive, capped at [`MAX_UPDATE_ARCHIVE_BYTES`].
//! 3. Verify it against the release key and the feed's version
//!    (`verify.rs`).
//! 4. Unpack it into a staging directory this engine creates inside
//!    `BundleSwap::staging_root` (`extract.rs`).
//! 5. Let the platform check the staged code signature, then swap.
//!
//! The staging directory is deleted when the install returns, with
//! whatever the swap left in it (after an atomic swap, the old app). A
//! failed swap leaves the installed app as it was.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use url::Url;

use torchsnap_base::error::Chain;

use super::backend::{
    BundleSwap, CheckContext, CheckError, CheckOutcome, InstallError, Offer, Progress,
    SignaturePolicy, SwapError, UpdateBackend, update_thread,
};
use super::download::{DownloadError, Downloader, HttpDownloader, url_allowed};
use super::extract::{self, ExtractError};
use super::feed::{self, Decision, Target};
use super::location::{self, LocationProblem};
use super::target::UpdateTarget;
use super::verify;

/// The release key's public half, as base64 of the minisign public key
/// file. `packaging/updater/pubkey.txt` is its only source; a tool test
/// keeps that file equal to the key the Tauri app trusts.
pub const RELEASE_PUBLIC_KEY: &str = include_str!("../../../packaging/updater/pubkey.txt");

/// The feed installed apps read (ADR 0025).
pub const FEED_URL: &str = "https://torchsnap.app/updates/latest.json";

/// Points the updater at another feed, for testing an update against a
/// staging feed. Works in every build; only https is accepted, unless
/// the `test-update-trust` feature allows a local http feed.
pub const FEED_OVERRIDE_VAR: &str = "TORCHSNAP_UPDATE_FEED";

/// The feed carries the notes of every release; a few hundred KiB at
/// most.
pub const MAX_FEED_BYTES: u64 = 4 * 1024 * 1024;

/// The 0.16.0 archive is 57 MiB.
pub const MAX_UPDATE_ARCHIVE_BYTES: u64 = 512 * 1024 * 1024;

/// The `test-update-trust` override of the release key. The name exists
/// only in builds with that feature, so a release binary can be checked
/// for its absence.
#[cfg(feature = "test-update-trust")]
const PUBKEY_OVERRIDE_VAR: &str = "TORCHSNAP_UPDATE_PUBKEY";

/// The environment asked for a feed the engine refuses. It is `Clone`
/// because the app answers every call of its stand-in backend with one.
#[derive(Debug, Clone, thiserror::Error)]
pub enum SetupError {
    #[error("{} {text:?} is no URL", FEED_OVERRIDE_VAR)]
    NotAUrl {
        text: String,
        #[source]
        source: url::ParseError,
    },
    #[error("{} {text:?} is not an https URL", FEED_OVERRIDE_VAR)]
    NotHttps { text: String },
}

/// The archive URL the feed names is not https.
#[derive(Debug, thiserror::Error)]
#[error("the archive URL {0} is not https")]
struct InsecureArchiveUrl(Url);

/// The offer an install got was made by another backend.
#[derive(Debug, thiserror::Error)]
#[error("the offer was not made by the feed backend")]
struct ForeignOffer;

/// The staging directory could not be created inside the staging root.
/// The update window shows the chain as `<root>: <OS error>`, so `Display`
/// is the root alone.
#[derive(Debug, thiserror::Error)]
#[error("{}", root.display())]
struct StagingDirectory {
    root: PathBuf,
    #[source]
    source: std::io::Error,
}

pub struct FeedBackend {
    feed_url: Url,
    public_key: String,
    allow_local_http: bool,
    signature_policy: SignaturePolicy,
    /// The system the backend serves: which feed keys it reads and whether
    /// it installs.
    target: UpdateTarget,
    downloader: Arc<dyn Downloader>,
    swap: Arc<dyn BundleSwap>,
    /// Whether the volume of a bundle is a disk image, by bundle path. The
    /// volume cannot change while the app runs from it, so each bundle is
    /// asked about once, whatever the answer or failure was.
    disk_images: Mutex<HashMap<PathBuf, bool>>,
}

/// What the offer carries for the install: the archive and its
/// signature, as the feed named them at check time.
struct FeedToken {
    target: Target,
}

// =========================================================
// Trust: which key, which transports
// =========================================================

#[derive(Debug, Clone, PartialEq, Eq)]
struct Trust {
    public_key: String,
    allow_local_http: bool,
    signature_policy: SignaturePolicy,
}

#[cfg(not(feature = "test-update-trust"))]
fn trust(_pubkey_override: Option<String>) -> Trust {
    Trust {
        public_key: RELEASE_PUBLIC_KEY.to_string(),
        allow_local_http: false,
        signature_policy: SignaturePolicy::MatchRunningApp,
    }
}

/// With the feature, the rehearsal's throwaway key replaces the release
/// key, a feed on 127.0.0.1 over plain http is accepted, and the
/// rehearsal's ad-hoc signed builds pass the code signature check.
#[cfg(feature = "test-update-trust")]
fn trust(pubkey_override: Option<String>) -> Trust {
    Trust {
        public_key: pubkey_override
            .filter(|key| !key.is_empty())
            .unwrap_or_else(|| RELEASE_PUBLIC_KEY.to_string()),
        allow_local_http: true,
        signature_policy: SignaturePolicy::AnyValid,
    }
}

fn feed_url(override_url: Option<String>, allow_local_http: bool) -> Result<Url, SetupError> {
    let text = match override_url {
        Some(text) if !text.is_empty() => text,
        _ => FEED_URL.to_string(),
    };
    let url = Url::parse(&text).map_err(|source| SetupError::NotAUrl {
        text: text.clone(),
        source,
    })?;
    if !url_allowed(&url, allow_local_http) {
        return Err(SetupError::NotHttps { text });
    }
    Ok(url)
}

impl FeedBackend {
    /// The backend the app uses: the feed from [`FEED_OVERRIDE_VAR`] or
    /// [`FEED_URL`], the embedded release key, the network through
    /// [`HttpDownloader`].
    pub fn from_environment(swap: Arc<dyn BundleSwap>) -> Result<Self, SetupError> {
        #[cfg(feature = "test-update-trust")]
        let trust = trust(std::env::var(PUBKEY_OVERRIDE_VAR).ok());
        #[cfg(not(feature = "test-update-trust"))]
        let trust = trust(None);
        let feed_url = feed_url(
            std::env::var(FEED_OVERRIDE_VAR).ok(),
            trust.allow_local_http,
        )?;
        let downloader = Arc::new(HttpDownloader::new(trust.allow_local_http));
        Ok(Self::from_parts(
            feed_url,
            trust,
            UpdateTarget::current(),
            downloader,
            swap,
        ))
    }

    fn from_parts(
        feed_url: Url,
        trust: Trust,
        target: UpdateTarget,
        downloader: Arc<dyn Downloader>,
        swap: Arc<dyn BundleSwap>,
    ) -> Self {
        Self {
            feed_url,
            public_key: trust.public_key,
            allow_local_http: trust.allow_local_http,
            signature_policy: trust.signature_policy,
            target,
            downloader,
            swap,
            disk_images: Mutex::new(HashMap::new()),
        }
    }

    /// Whether the volume of `bundle` is a disk image, from the platform
    /// the first time and from memory afterwards. `thread` is the console
    /// thread of the update the question belongs to.
    fn is_disk_image(&self, bundle: &Path, thread: &str) -> bool {
        let mut known = self
            .disk_images
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *known.entry(bundle.to_path_buf()).or_insert_with(|| {
            self.swap.volume_is_disk_image(bundle).unwrap_or_else(|error| {
                log::warn!(
                    thread = thread;
                    "the volume of {} cannot be told from a disk image, so it counts as none: {}",
                    bundle.display(),
                    Chain(&error)
                );
                false
            })
        })
    }

    fn location_problem(&self, thread: &str) -> Option<LocationProblem> {
        match self.swap.locate() {
            Ok(bundle) => self.problem_of(&bundle, thread),
            Err(_) => Some(LocationProblem::NotInBundle),
        }
    }

    /// Why `bundle` cannot replace itself, asking the platform about its
    /// volume only when the path alone does not settle it. A volume that
    /// cannot be read counts as writable, and a failed probe of the user's
    /// rights or of the swap counts as a pass: the install then runs and
    /// fails with its own error if the app cannot be replaced after all. A
    /// read-only volume that cannot be told from a disk image counts as no
    /// disk image, whose sentence is true of every read-only volume.
    fn problem_of(&self, bundle: &Path, thread: &str) -> Option<LocationProblem> {
        location::install_location_problem(
            bundle,
            || {
                self.swap
                    .volume_is_read_only(bundle)
                    .unwrap_or_else(|error| {
                        log::warn!(
                            thread = thread;
                            "the volume of {} cannot be read, so it counts as writable: {}",
                            bundle.display(),
                            Chain(&error)
                        );
                        false
                    })
            },
            || self.is_disk_image(bundle, thread),
            || {
                self.swap
                    .bundle_is_writable(bundle)
                    .unwrap_or_else(|error| {
                        log::warn!(
                            thread = thread;
                            "the rights to {} cannot be read, so they count as given: {}",
                            bundle.display(),
                            Chain(&error)
                        );
                        true
                    })
            },
            || {
                self.swap.volume_can_swap(bundle).unwrap_or_else(|error| {
                    log::warn!(
                        thread = thread;
                        "the volume of {} cannot be asked about the swap, so it counts as able: {}",
                        bundle.display(),
                        Chain(&error)
                    );
                    true
                })
            },
        )
    }
}

// =========================================================
// The backend
// =========================================================

impl UpdateBackend for FeedBackend {
    fn check(&self, context: &CheckContext) -> Result<CheckOutcome, CheckError> {
        let response = self
            .downloader
            .get(
                &self.feed_url,
                "application/json",
                MAX_FEED_BYTES,
                &mut |_, _| {},
            )
            .map_err(|error| match error {
                DownloadError::TooLarge { .. } => CheckError::invalid_feed(error),
                _ => CheckError::Unreachable(error),
            })?;
        if response.status == 204 {
            return Ok(CheckOutcome::UpToDate);
        }

        let feed = feed::parse(&response.body).map_err(CheckError::invalid_feed)?;
        let target = match feed
            .decide(&context.installed, context.os_version, self.target)
            .map_err(CheckError::invalid_feed)?
        {
            Decision::UpToDate => return Ok(CheckOutcome::UpToDate),
            Decision::Unsupported { needs } => {
                return Ok(CheckOutcome::Unsupported {
                    version: feed.version,
                    needs,
                });
            }
            Decision::Available(target) => target.clone(),
        };
        if !url_allowed(&target.url, self.allow_local_http) {
            return Err(CheckError::invalid_feed(InsecureArchiveUrl(
                target.url.clone(),
            )));
        }

        // A client that installs nothing has no bundle to ask about.
        let location_problem = if self.target.installs() {
            self.location_problem(&update_thread(&feed.version))
        } else {
            Some(LocationProblem::NoInstaller)
        };
        let download_url = self.target.download_url(&feed.version);
        Ok(CheckOutcome::Available(Offer::new(
            feed.version,
            feed.notes,
            feed.pub_date,
            feed.raw,
            location_problem,
            download_url,
            Arc::new(FeedToken { target }),
        )))
    }

    fn install(&self, offer: &Offer, progress: &dyn Fn(Progress)) -> Result<(), InstallError> {
        let token = offer
            .token::<FeedToken>()
            .ok_or_else(|| InstallError::Staging(Box::new(ForeignOffer)))?;
        let target = &token.target;
        let version = offer.version.to_string();
        let thread = update_thread(&version);

        #[expect(
            clippy::map_err_ignore,
            reason = "the window only says the copy is not an installed app; the app's swap logs the platform's reason"
        )]
        let bundle = self
            .swap
            .locate()
            .map_err(|_| InstallError::Location(LocationProblem::NotInBundle))?;
        if let Some(problem) = self.problem_of(&bundle, &thread) {
            return Err(InstallError::Location(problem));
        }
        if !url_allowed(&target.url, self.allow_local_http) {
            return Err(InstallError::Verification(Box::new(InsecureArchiveUrl(
                target.url.clone(),
            ))));
        }

        // Download and verify. Nothing on disk changes up to here.
        progress(Progress::Downloading {
            downloaded: 0,
            total: None,
        });
        let archive = self
            .downloader
            .get(
                &target.url,
                "application/octet-stream",
                MAX_UPDATE_ARCHIVE_BYTES,
                &mut |downloaded, total| progress(Progress::Downloading { downloaded, total }),
            )
            .map_err(|error| match error {
                DownloadError::TooLarge { .. } => InstallError::Verification(Box::new(error)),
                _ => InstallError::Download {
                    host: target.url.host_str().map(str::to_string),
                    source: error,
                },
            })?
            .body;
        log::info!(
            thread = thread.as_str();
            "downloaded the update archive of {} bytes", archive.len()
        );
        progress(Progress::Verifying);
        verify::verify_archive(&archive, &target.signature, &self.public_key, &version)
            .map_err(|error| InstallError::Verification(Box::new(error)))?;

        // Stage on the app's volume and let the platform check it.
        let staging_root = self.swap.staging_root(&bundle).map_err(staging_error)?;
        let staging = tempfile::Builder::new()
            .prefix("torchsnap-update-")
            .tempdir_in(&staging_root)
            .map_err(|source| {
                InstallError::Staging(Box::new(StagingDirectory {
                    root: staging_root.clone(),
                    source,
                }))
            })?;
        let staged =
            extract::extract(&archive, staging.path(), &version).map_err(|error| match error {
                ExtractError::Io(_) | ExtractError::StagedMode { .. } => {
                    InstallError::Staging(Box::new(error))
                }
                _ => InstallError::Verification(Box::new(error)),
            })?;
        self.swap
            .verify_staged(&staged, self.signature_policy)
            .map_err(|error| match error {
                SwapError::InvalidCodeSignature(_) => InstallError::Verification(Box::new(error)),
                _ => staging_error(error),
            })?;

        // The swap.
        progress(Progress::Installing);
        self.swap
            .install(&staged, &bundle, &thread)
            .map_err(|error| match error {
                SwapError::Location(problem) => InstallError::Location(problem),
                SwapError::Replace(source) => InstallError::Replace(source),
                other => InstallError::Replace(Box::new(other)),
            })?;
        log::info!(
            thread = thread.as_str();
            "installed version {version} at {}", bundle.display()
        );
        Ok(())
    }

    fn relaunch(&self) -> Result<(), InstallError> {
        #[expect(
            clippy::map_err_ignore,
            reason = "the window only says the copy is not an installed app; the app's swap logs the platform's reason"
        )]
        let bundle = self
            .swap
            .locate()
            .map_err(|_| InstallError::Location(LocationProblem::NotInBundle))?;
        self.swap
            .relaunch(&bundle)
            .map_err(|error| InstallError::Relaunch(Box::new(error)))
    }
}

fn staging_error(error: SwapError) -> InstallError {
    InstallError::Staging(Box::new(error))
}

#[cfg(test)]
mod tests;
