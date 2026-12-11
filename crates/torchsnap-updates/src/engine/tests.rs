// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `FeedBackend` against a fake network and a fake bundle swap. Every
//! archive is signed with a key generated for the test run.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use semver::Version;

use super::*;
use crate::backend::{SignaturePolicy, SwapError};
use crate::download::{DownloadError, Response};
use crate::location::LocationProblem;
use crate::testkit::{RawEntry, TestKey, bundle_archive, bundle_entries, gzip, tar_bytes};
use torchsnap_base::error::{Chain, find_source};

const ARCHIVE_URL: &str =
    "https://github.com/jakobwesthoff/torchsnap/releases/download/v0.17.0/Torchsnap.app.tar.gz";
const MACOS: (u32, u32, u32) = (15, 0, 0);
const MAC_AARCH64: UpdateTarget = UpdateTarget::Mac { arch: "aarch64" };
const LINUX_X86_64: UpdateTarget = UpdateTarget::Linux { arch: "x86_64" };

// =========================================================
// Fakes
// =========================================================

/// What the fake network answers for a URL. A failure is a factory, as
/// a `DownloadError` cannot be cloned.
enum Canned {
    Served(Response),
    Failed(Box<dyn Fn() -> DownloadError + Send>),
}

/// Serves canned responses by URL and records each request.
#[derive(Default)]
struct FakeNetwork {
    responses: Mutex<HashMap<String, Canned>>,
    requests: Mutex<Vec<(String, String, u64)>>,
}

impl FakeNetwork {
    fn serve(&self, url: &str, status: u16, body: Vec<u8>) {
        self.responses
            .lock()
            .unwrap()
            .insert(url.to_string(), Canned::Served(Response { status, body }));
    }

    fn fail(&self, url: &str, error: impl Fn() -> DownloadError + Send + 'static) {
        self.responses
            .lock()
            .unwrap()
            .insert(url.to_string(), Canned::Failed(Box::new(error)));
    }

    fn requested(&self) -> Vec<(String, String, u64)> {
        self.requests.lock().unwrap().clone()
    }
}

impl Downloader for FakeNetwork {
    fn get(
        &self,
        url: &Url,
        accept: &str,
        limit: u64,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<Response, DownloadError> {
        self.requests
            .lock()
            .unwrap()
            .push((url.to_string(), accept.to_string(), limit));
        let response = match self.responses.lock().unwrap().get(url.as_str()) {
            Some(Canned::Served(response)) => response.clone(),
            Some(Canned::Failed(error)) => return Err(error()),
            None => return Err(DownloadError::Status(404)),
        };
        if response.body.len() as u64 > limit {
            return Err(DownloadError::TooLarge { limit });
        }
        let total = response.body.len() as u64;
        progress(total / 2, Some(total));
        progress(total, Some(total));
        Ok(response)
    }
}

/// Records the swap calls. `install` checks the staged bundle is a real
/// unpacked tree, then answers with `install_result`.
struct FakeSwap {
    /// `Err` holds the executable path of a copy outside a bundle.
    bundle: Result<PathBuf, PathBuf>,
    staging_root: tempfile::TempDir,
    verify_error: Option<fn() -> SwapError>,
    install_result: Mutex<Option<SwapError>>,
    staging_root_error: Option<fn() -> SwapError>,
    relaunch_error: Option<fn() -> SwapError>,
    /// The answer of `bundle_is_writable`; `Err` makes it fail.
    writable: Result<bool, ()>,
    /// The answer of `volume_can_swap`; `Err` makes it fail.
    can_swap: Result<bool, ()>,
    /// The answer of `volume_is_read_only`; `Err` makes it fail.
    read_only: Result<bool, ()>,
    /// The answer of `volume_is_disk_image`; `Err` makes it fail.
    disk_image: Result<bool, ()>,
    calls: Mutex<Vec<String>>,
    /// The console thread each `install` call got.
    install_threads: Mutex<Vec<String>>,
}

impl FakeSwap {
    fn at(bundle: &str) -> Self {
        Self {
            bundle: Ok(PathBuf::from(bundle)),
            staging_root: tempfile::tempdir().unwrap(),
            verify_error: None,
            install_result: Mutex::new(None),
            staging_root_error: None,
            relaunch_error: None,
            writable: Ok(true),
            can_swap: Ok(true),
            read_only: Ok(false),
            disk_image: Ok(false),
            calls: Mutex::new(Vec::new()),
            install_threads: Mutex::new(Vec::new()),
        }
    }

    /// A swap whose bundle sits on a mounted disk image, which is read-only.
    fn on_read_only_volume(bundle: &str) -> Self {
        let mut swap = Self::at(bundle);
        swap.read_only = Ok(true);
        swap.disk_image = Ok(true);
        swap
    }

    /// A swap whose bundle sits on a read-only volume that is no disk image.
    fn on_read_only_share(bundle: &str) -> Self {
        let mut swap = Self::at(bundle);
        swap.read_only = Ok(true);
        swap
    }

    /// A swap whose installed bundle exists on disk, inside `apps`.
    fn installed_in(apps: &tempfile::TempDir) -> Self {
        let bundle = apps.path().join("Torchsnap.app");
        std::fs::create_dir_all(&bundle).unwrap();
        Self::at(bundle.to_str().unwrap())
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    fn staging_entries(&self) -> Vec<PathBuf> {
        std::fs::read_dir(self.staging_root.path())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect()
    }

    fn record(&self, call: String) {
        self.calls.lock().unwrap().push(call);
    }
}

impl BundleSwap for FakeSwap {
    fn locate(&self) -> Result<PathBuf, SwapError> {
        self.record("locate".into());
        self.bundle.clone().map_err(SwapError::NotInBundle)
    }

    fn staging_root(&self, bundle: &Path) -> Result<PathBuf, SwapError> {
        self.record(format!("staging_root {}", bundle.display()));
        match self.staging_root_error {
            Some(error) => Err(error()),
            None => Ok(self.staging_root.path().to_path_buf()),
        }
    }

    fn volume_is_read_only(&self, bundle: &Path) -> Result<bool, SwapError> {
        self.record(format!("volume_is_read_only {}", bundle.display()));
        self.read_only
            .map_err(|()| SwapError::Volume("statfs failed".into()))
    }

    fn volume_is_disk_image(&self, bundle: &Path) -> Result<bool, SwapError> {
        self.record(format!("volume_is_disk_image {}", bundle.display()));
        self.disk_image
            .map_err(|()| SwapError::Volume("diskutil failed".into()))
    }

    fn bundle_is_writable(&self, bundle: &Path) -> Result<bool, SwapError> {
        self.record(format!("bundle_is_writable {}", bundle.display()));
        self.writable
            .map_err(|()| SwapError::Volume("access failed".into()))
    }

    fn volume_can_swap(&self, bundle: &Path) -> Result<bool, SwapError> {
        self.record(format!("volume_can_swap {}", bundle.display()));
        self.can_swap
            .map_err(|()| SwapError::Volume("statfs failed".into()))
    }

    fn verify_staged(&self, staged: &Path, policy: SignaturePolicy) -> Result<(), SwapError> {
        self.record(format!(
            "verify_staged {} {policy:?}",
            staged.file_name().unwrap().to_string_lossy()
        ));
        self.verify_error.map_or(Ok(()), |error| Err(error()))
    }

    fn install(&self, staged: &Path, bundle: &Path, thread: &str) -> Result<(), SwapError> {
        self.install_threads.lock().unwrap().push(thread.to_owned());
        assert!(staged.starts_with(self.staging_root.path()));
        assert!(staged.join("Contents/Info.plist").is_file());
        assert!(staged.join("Contents/MacOS/torchsnap").is_file());
        self.record(format!(
            "install {} -> {}",
            staged.file_name().unwrap().to_string_lossy(),
            bundle.display()
        ));
        match self.install_result.lock().unwrap().take() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    fn relaunch(&self, bundle: &Path) -> Result<(), SwapError> {
        self.record(format!("relaunch {}", bundle.display()));
        match self.relaunch_error {
            Some(error) => Err(error()),
            None => Ok(()),
        }
    }
}

// =========================================================
// Harness
// =========================================================

struct Harness {
    key: TestKey,
    network: Arc<FakeNetwork>,
    swap: Arc<FakeSwap>,
    backend: FeedBackend,
}

impl Harness {
    fn new() -> Self {
        Self::with_swap(FakeSwap::at("/Applications/Torchsnap.app"))
    }

    fn with_swap(swap: FakeSwap) -> Self {
        Self::with_swap_and_policy(swap, SignaturePolicy::MatchRunningApp)
    }

    fn with_swap_and_policy(swap: FakeSwap, signature_policy: SignaturePolicy) -> Self {
        Self::build(swap, signature_policy, MAC_AARCH64)
    }

    fn for_target(target: UpdateTarget) -> Self {
        Self::build(
            FakeSwap::at("/Applications/Torchsnap.app"),
            SignaturePolicy::MatchRunningApp,
            target,
        )
    }

    fn build(swap: FakeSwap, signature_policy: SignaturePolicy, target: UpdateTarget) -> Self {
        let key = TestKey::generate();
        let network = Arc::new(FakeNetwork::default());
        let swap = Arc::new(swap);
        let backend = FeedBackend::from_parts(
            Url::parse(FEED_URL).unwrap(),
            Trust {
                public_key: key.public_key_b64(),
                allow_local_http: false,
                signature_policy,
            },
            target,
            network.clone(),
            swap.clone(),
        );
        Self {
            key,
            network,
            swap,
            backend,
        }
    }

    fn serve_feed(&self, feed: serde_json::Value) {
        self.network
            .serve(FEED_URL, 200, feed.to_string().into_bytes());
    }

    /// Serves a feed announcing `version` with `archive`, signed for
    /// `signed_version`.
    fn serve_release(&self, version: &str, archive: Vec<u8>, signed_version: &str) {
        let signature = self.key.sign_for_version(&archive, signed_version);
        self.serve_feed(serde_json::json!({
            "version": version,
            "notes": "What changed.",
            "pub_date": "2026-11-20T10:00:00Z",
            "platforms": {
                "darwin-aarch64": { "url": ARCHIVE_URL, "signature": signature },
            },
            "releases": [{ "version": version, "date": "2026-11-20", "notes": "What changed." }],
        }));
        self.network.serve(ARCHIVE_URL, 200, archive);
    }

    fn check(&self) -> Result<CheckOutcome, CheckError> {
        self.backend.check(&CheckContext {
            installed: Version::new(0, 16, 0),
            os_version: MACOS,
        })
    }

    fn offer(&self) -> Offer {
        match self.check() {
            Ok(CheckOutcome::Available(offer)) => offer,
            other => panic!("expected an offer, got {other:?}"),
        }
    }

    fn install(&self, offer: &Offer) -> (Result<(), InstallError>, Vec<Progress>) {
        let seen = Mutex::new(Vec::new());
        let result = self
            .backend
            .install(offer, &|progress| seen.lock().unwrap().push(progress));
        (result, seen.into_inner().unwrap())
    }

    /// Installs and asserts it failed before anything was swapped, with
    /// no staging directory left behind.
    fn install_rejected(&self) -> InstallError {
        let error = self.install_rejected_without_staging_check();
        assert_eq!(self.swap.staging_entries(), Vec::<PathBuf>::new());
        error
    }

    /// Installs and asserts it failed before anything was swapped.
    fn install_rejected_without_staging_check(&self) -> InstallError {
        let offer = self.offer();
        let (result, _) = self.install(&offer);
        let error = result.expect_err("the install must fail");
        assert!(
            !self
                .swap
                .calls()
                .iter()
                .any(|call| call.starts_with("install")),
            "nothing may be swapped: {:?}",
            self.swap.calls()
        );
        error
    }
}

// =========================================================
// The embedded key
// =========================================================

#[test]
fn embedded_key_is_the_release_key_98ae138837df1ac() {
    let text = String::from_utf8(STANDARD.decode(RELEASE_PUBLIC_KEY.trim()).unwrap()).unwrap();
    let mut lines = text.lines();
    assert_eq!(
        lines.next(),
        Some("untrusted comment: minisign public key: 98AE138837DF1AC")
    );
    // The key line is `Ed`, the 8-byte key id (little endian), then the
    // 32-byte Ed25519 key. The comment is not signed, so the test reads
    // the id from the key itself.
    let raw = STANDARD.decode(lines.next().unwrap()).unwrap();
    assert_eq!(raw.len(), 42);
    assert_eq!(&raw[..2], b"Ed");
    let key_id = u64::from_le_bytes(raw[2..10].try_into().unwrap());
    assert_eq!(format!("{key_id:X}"), "98AE138837DF1AC");
    minisign_verify::PublicKey::decode(&text).expect("the embedded key decodes");
}

#[cfg(not(feature = "test-update-trust"))]
#[test]
fn without_the_test_feature_the_pubkey_variable_is_ignored() {
    let other = TestKey::generate();
    assert_eq!(
        trust(Some(other.public_key_b64())),
        Trust {
            public_key: RELEASE_PUBLIC_KEY.to_string(),
            allow_local_http: false,
            signature_policy: SignaturePolicy::MatchRunningApp,
        }
    );
    assert_eq!(trust(None).public_key, RELEASE_PUBLIC_KEY);
}

#[cfg(feature = "test-update-trust")]
#[test]
fn with_the_test_feature_the_pubkey_variable_replaces_the_key() {
    let other = TestKey::generate();
    assert_eq!(
        trust(Some(other.public_key_b64())),
        Trust {
            public_key: other.public_key_b64(),
            allow_local_http: true,
            signature_policy: SignaturePolicy::AnyValid,
        }
    );
    assert_eq!(trust(None).public_key, RELEASE_PUBLIC_KEY);
}

// =========================================================
// Feed URL and transport rules
// =========================================================

#[test]
fn feed_url_defaults_to_torchsnap_app() {
    assert_eq!(feed_url(None, false).unwrap().as_str(), FEED_URL);
    assert_eq!(
        feed_url(Some(String::new()), false).unwrap().as_str(),
        FEED_URL
    );
}

#[test]
fn feed_url_override_must_be_https() {
    assert_eq!(
        feed_url(
            Some("https://staging.example.org/latest.json".into()),
            false
        )
        .unwrap()
        .as_str(),
        "https://staging.example.org/latest.json"
    );
    assert!(feed_url(Some("http://127.0.0.1:8000/latest.json".into()), false).is_err());
    assert!(feed_url(Some("http://example.org/latest.json".into()), false).is_err());
    assert!(feed_url(Some("not a url".into()), false).is_err());
    assert!(feed_url(Some("file:///tmp/latest.json".into()), false).is_err());
}

#[test]
fn local_http_is_allowed_only_with_test_trust() {
    let local = Url::parse("http://127.0.0.1:8000/latest.json").unwrap();
    let remote = Url::parse("http://example.org/latest.json").unwrap();
    let https = Url::parse("https://example.org/latest.json").unwrap();
    assert!(!url_allowed(&local, false));
    assert!(url_allowed(&local, true));
    assert!(!url_allowed(&remote, true));
    assert!(url_allowed(&https, false));
    assert!(feed_url(Some(local.to_string()), true).is_ok());
}

#[test]
fn production_backend_trusts_the_embedded_key_and_https_only() {
    // Reads the real environment; a developer's feed override would
    // change the expected URL, so the test does not judge it then.
    if std::env::var_os(FEED_OVERRIDE_VAR).is_some() {
        return;
    }
    let backend =
        FeedBackend::from_environment(Arc::new(FakeSwap::at("/Applications/T.app"))).unwrap();
    assert_eq!(backend.feed_url.as_str(), FEED_URL);
    #[cfg(not(feature = "test-update-trust"))]
    {
        assert_eq!(backend.public_key, RELEASE_PUBLIC_KEY);
        assert!(!backend.allow_local_http);
        assert_eq!(backend.signature_policy, SignaturePolicy::MatchRunningApp);
    }
}

// =========================================================
// Check
// =========================================================

#[test]
fn check_offers_a_newer_release() {
    let harness = Harness::new();
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    let offer = harness.offer();
    assert_eq!(offer.version, Version::new(0, 17, 0));
    assert_eq!(offer.notes.as_deref(), Some("What changed."));
    assert_eq!(offer.pub_date.as_deref(), Some("2026-11-20T10:00:00Z"));
    assert!(offer.feed["releases"].is_array());
    assert_eq!(offer.location_problem, None);
    assert_eq!(
        harness.network.requested(),
        vec![(
            FEED_URL.to_string(),
            "application/json".to_string(),
            MAX_FEED_BYTES
        )]
    );
}

#[test]
fn check_reports_up_to_date_for_the_same_version() {
    let harness = Harness::new();
    harness.serve_release("0.16.0", bundle_archive("0.16.0"), "0.16.0");
    assert!(matches!(harness.check(), Ok(CheckOutcome::UpToDate)));
}

#[test]
fn check_reads_no_content_as_up_to_date() {
    let harness = Harness::new();
    harness.network.serve(FEED_URL, 204, Vec::new());
    assert!(matches!(harness.check(), Ok(CheckOutcome::UpToDate)));
}

#[test]
fn check_reports_a_release_this_macos_cannot_run() {
    let harness = Harness::new();
    harness.serve_feed(serde_json::json!({
        "version": "0.17.0",
        "min_macos": "26",
        "platforms": { "darwin-aarch64": { "url": ARCHIVE_URL, "signature": "x" } },
    }));
    match harness.check() {
        Ok(CheckOutcome::Unsupported { version, needs }) => {
            assert_eq!(version, Version::new(0, 17, 0));
            assert_eq!(needs, (26, 0, 0));
        }
        other => panic!("expected Unsupported, got {other:?}"),
    }
}

#[test]
fn check_fails_on_an_unparsable_min_macos() {
    let harness = Harness::new();
    harness.serve_feed(serde_json::json!({
        "version": "0.17.0",
        "min_macos": "Tahoe",
        "platforms": { "darwin-aarch64": { "url": ARCHIVE_URL, "signature": "x" } },
    }));
    assert!(matches!(
        harness.check(),
        Err(CheckError::InvalidFeed { .. })
    ));
}

#[test]
fn check_refuses_an_archive_url_that_is_not_https() {
    let harness = Harness::new();
    harness.serve_feed(serde_json::json!({
        "version": "0.17.0",
        "platforms": {
            "darwin-aarch64": { "url": "http://github.com/a.tar.gz", "signature": "x" },
        },
    }));
    assert!(matches!(
        harness.check(),
        Err(CheckError::InvalidFeed { .. })
    ));
}

#[test]
fn check_reports_an_unreachable_feed() {
    let harness = Harness::new();
    harness
        .network
        .fail(FEED_URL, || DownloadError::Transport("dns".into()));
    assert!(matches!(
        harness.check(),
        Err(CheckError::Unreachable { .. })
    ));
    let harness = Harness::new();
    harness
        .network
        .fail(FEED_URL, || DownloadError::Status(500));
    assert!(matches!(
        harness.check(),
        Err(CheckError::Unreachable { .. })
    ));
}

#[test]
fn check_reports_a_malformed_feed() {
    let harness = Harness::new();
    harness.network.serve(FEED_URL, 200, b"<html>".to_vec());
    assert!(matches!(
        harness.check(),
        Err(CheckError::InvalidFeed { .. })
    ));
}

#[test]
fn check_reports_a_newer_feed_without_this_platform() {
    let harness = Harness::new();
    harness.serve_feed(serde_json::json!({
        "version": "0.17.0",
        "platforms": { "darwin-x86_64": { "url": ARCHIVE_URL, "signature": "x" } },
    }));
    assert!(matches!(
        harness.check(),
        Err(CheckError::InvalidFeed { .. })
    ));
}

#[test]
fn check_names_the_location_problem_of_a_disk_image_copy() {
    let harness = Harness::with_swap(FakeSwap::on_read_only_volume(
        "/Volumes/Torchsnap/Torchsnap.app",
    ));
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    assert_eq!(
        harness.offer().location_problem,
        Some(LocationProblem::DiskImage)
    );
}

#[test]
fn check_names_a_read_only_share_as_a_read_only_volume_not_a_disk_image() {
    let harness = Harness::with_swap(FakeSwap::on_read_only_share("/Volumes/media/Torchsnap.app"));
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    assert_eq!(
        harness.offer().location_problem,
        Some(LocationProblem::ReadOnlyVolume)
    );
}

#[test]
fn a_copy_on_a_read_only_share_shows_the_neutral_sentence_alone() {
    let harness = Harness::with_swap(FakeSwap::on_read_only_share("/Volumes/media/Torchsnap.app"));
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    let offer = harness.offer();
    let (result, _) = harness.install(&offer);
    let (sentence, detail) = install_texts(&result.unwrap_err());
    assert_eq!(
        sentence,
        "Torchsnap runs from a read-only volume. Move it to Applications to update."
    );
    assert_eq!(detail, sentence);
}

#[test]
fn a_read_only_volume_that_cannot_be_told_from_a_disk_image_gets_the_neutral_sentence() {
    let mut swap = FakeSwap::on_read_only_volume("/Volumes/Torchsnap/Torchsnap.app");
    swap.disk_image = Err(());
    let harness = Harness::with_swap(swap);
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");

    let mut problem = None;
    let records =
        torchsnap_test_support::log_capture::capture(|| problem = harness.offer().location_problem);
    assert_eq!(problem, Some(LocationProblem::ReadOnlyVolume));
    let warnings: Vec<_> = records
        .iter()
        .filter(|record| record.level == log::Level::Warn)
        .map(|record| record.message.as_str())
        .collect();
    assert_eq!(
        warnings,
        [
            "the volume of /Volumes/Torchsnap/Torchsnap.app cannot be told from a disk image, \
             so it counts as none: the volume of the app cannot be read: diskutil failed"
        ]
    );
}

#[test]
fn the_disk_image_answer_is_asked_once_per_bundle_however_often_the_location_is_checked() {
    let mut swap = FakeSwap::on_read_only_volume("/Volumes/Torchsnap/Torchsnap.app");
    swap.disk_image = Err(());
    let harness = Harness::with_swap(swap);
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");

    let records = torchsnap_test_support::log_capture::capture(|| {
        let offer = harness.offer();
        harness.offer();
        let (result, _) = harness.install(&offer);
        assert!(result.is_err(), "a read-only volume cannot be installed to");
    });
    let warnings = records
        .iter()
        .filter(|record| record.level == log::Level::Warn)
        .count();

    let asked = harness
        .swap
        .calls()
        .iter()
        .filter(|call| call.starts_with("volume_is_disk_image"))
        .count();
    assert_eq!(asked, 1, "{:?}", harness.swap.calls());
    assert_eq!(warnings, 1, "the failure is logged once");
}

#[test]
fn check_asks_no_disk_image_question_for_a_writable_volume() {
    let harness = Harness::with_swap(FakeSwap::at("/Volumes/SSD/Applications/Torchsnap.app"));
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    harness.offer();
    assert!(
        !harness
            .swap
            .calls()
            .iter()
            .any(|call| call.starts_with("volume_is_disk_image")),
        "{:?}",
        harness.swap.calls()
    );
}

#[test]
fn check_does_not_name_a_disk_image_for_an_app_on_a_writable_external_volume() {
    let harness = Harness::with_swap(FakeSwap::at("/Volumes/SSD/Applications/Torchsnap.app"));
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    assert_eq!(harness.offer().location_problem, None);
}

#[test]
fn check_asks_no_volume_for_an_app_outside_volumes() {
    let harness = Harness::new();
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    harness.offer();
    assert!(
        !harness
            .swap
            .calls()
            .iter()
            .any(|call| call.starts_with("volume_is_read_only")),
        "{:?}",
        harness.swap.calls()
    );
}

#[test]
fn a_volume_that_cannot_be_read_counts_as_writable_and_the_check_logs_why() {
    let mut swap = FakeSwap::at("/Volumes/SSD/Applications/Torchsnap.app");
    swap.read_only = Err(());
    let harness = Harness::with_swap(swap);
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");

    let mut problem = Some(LocationProblem::DiskImage);
    let records =
        torchsnap_test_support::log_capture::capture(|| problem = harness.offer().location_problem);

    assert_eq!(problem, None);
    let warnings: Vec<_> = records
        .iter()
        .filter(|record| record.level == log::Level::Warn)
        .map(|record| record.message.as_str())
        .collect();
    assert_eq!(
        warnings,
        [
            "the volume of /Volumes/SSD/Applications/Torchsnap.app cannot be read, \
             so it counts as writable: the volume of the app cannot be read: statfs failed"
        ]
    );
}

#[test]
fn check_names_a_folder_the_user_may_not_change() {
    let mut swap = FakeSwap::at("/Applications/Torchsnap.app");
    swap.writable = Ok(false);
    let harness = Harness::with_swap(swap);
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    assert_eq!(
        harness.offer().location_problem,
        Some(LocationProblem::NotWritable)
    );
}

#[test]
fn check_names_a_volume_without_the_swap() {
    let mut swap = FakeSwap::at("/Volumes/Stick/Torchsnap.app");
    swap.can_swap = Ok(false);
    let harness = Harness::with_swap(swap);
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    assert_eq!(
        harness.offer().location_problem,
        Some(LocationProblem::NoAtomicSwap)
    );
}

#[test]
fn a_refusal_the_checks_found_stops_the_install_before_the_download() {
    for problem in [LocationProblem::NotWritable, LocationProblem::NoAtomicSwap] {
        let mut swap = FakeSwap::at("/Applications/Torchsnap.app");
        match problem {
            LocationProblem::NotWritable => swap.writable = Ok(false),
            _ => swap.can_swap = Ok(false),
        }
        let harness = Harness::with_swap(swap);
        harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
        let offer = harness.offer();
        let (result, progress) = harness.install(&offer);
        assert!(
            matches!(&result, Err(InstallError::Location(found)) if *found == problem),
            "{problem:?}: {result:?}"
        );
        assert!(progress.is_empty(), "nothing was downloaded: {progress:?}");
        assert_eq!(
            harness.network.requested().len(),
            1,
            "only the feed was fetched"
        );
    }
}

#[test]
fn the_swap_is_not_asked_once_the_rights_refuse() {
    let mut swap = FakeSwap::at("/Applications/Torchsnap.app");
    swap.writable = Ok(false);
    let harness = Harness::with_swap(swap);
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    harness.offer();
    assert!(
        !harness
            .swap
            .calls()
            .iter()
            .any(|call| call.starts_with("volume_can_swap")),
        "{:?}",
        harness.swap.calls()
    );
}

#[test]
fn a_read_only_volume_is_not_asked_about_its_rights_or_the_swap() {
    let harness = Harness::with_swap(FakeSwap::on_read_only_volume(
        "/Volumes/Torchsnap/Torchsnap.app",
    ));
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    harness.offer();
    assert!(
        !harness
            .swap
            .calls()
            .iter()
            .any(|call| call.starts_with("bundle_is_writable")
                || call.starts_with("volume_can_swap")),
        "{:?}",
        harness.swap.calls()
    );
}

#[test]
fn probes_that_fail_count_as_a_pass_and_log_why() {
    let mut swap = FakeSwap::at("/Applications/Torchsnap.app");
    swap.writable = Err(());
    swap.can_swap = Err(());
    let harness = Harness::with_swap(swap);
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");

    let mut problem = Some(LocationProblem::NotWritable);
    let records =
        torchsnap_test_support::log_capture::capture(|| problem = harness.offer().location_problem);

    assert_eq!(problem, None);
    let warnings: Vec<_> = records
        .iter()
        .filter(|record| record.level == log::Level::Warn)
        .map(|record| record.message.as_str())
        .collect();
    assert_eq!(
        warnings,
        [
            "the rights to /Applications/Torchsnap.app cannot be read, so they count as given: \
             the volume of the app cannot be read: access failed",
            "the volume of /Applications/Torchsnap.app cannot be asked about the swap, so it \
             counts as able: the volume of the app cannot be read: statfs failed",
        ]
    );
}

#[test]
fn check_names_a_copy_outside_a_bundle() {
    let mut swap = FakeSwap::at("/unused");
    swap.bundle = Err(PathBuf::from("/target/debug/torchsnap"));
    let harness = Harness::with_swap(swap);
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    assert_eq!(
        harness.offer().location_problem,
        Some(LocationProblem::NotInBundle)
    );
}

#[test]
fn check_keeps_the_disk_image_link_on_a_mac() {
    let harness = Harness::new();
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    assert_eq!(
        harness.offer().download_url,
        "https://github.com/jakobwesthoff/torchsnap/releases/latest/download/Torchsnap.dmg"
    );
}

fn serve_linux_release(harness: &Harness, version: &str) {
    harness.serve_feed(serde_json::json!({
        "version": version,
        "platforms": {
            "linux-x86_64": { "url": ARCHIVE_URL, "signature": "unused" },
        },
    }));
}

#[test]
fn check_on_linux_offers_the_release_page_and_no_install() {
    let harness = Harness::for_target(LINUX_X86_64);
    serve_linux_release(&harness, "0.17.0");
    let offer = harness.offer();
    assert_eq!(offer.location_problem, Some(LocationProblem::NoInstaller));
    assert_eq!(
        offer.download_url,
        "https://github.com/jakobwesthoff/torchsnap/releases/tag/v0.17.0"
    );
}

#[test]
fn check_on_linux_does_not_ask_the_swap() {
    let mut swap = FakeSwap::at("/unused");
    swap.bundle = Err(PathBuf::from("/usr/bin/torchsnap"));
    let harness = Harness::build(swap, SignaturePolicy::MatchRunningApp, LINUX_X86_64);
    serve_linux_release(&harness, "0.17.0");
    assert_eq!(
        harness.offer().location_problem,
        Some(LocationProblem::NoInstaller)
    );
}

#[test]
fn check_on_linux_without_a_linux_entry_is_up_to_date() {
    let harness = Harness::for_target(LINUX_X86_64);
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    assert!(matches!(harness.check(), Ok(CheckOutcome::UpToDate)));
}

// =========================================================
// Install
// =========================================================

#[test]
fn install_downloads_verifies_stages_and_swaps() {
    let harness = Harness::new();
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    let offer = harness.offer();
    let (result, progress) = harness.install(&offer);
    result.expect("the install succeeds");
    assert_eq!(
        harness.swap.calls(),
        vec![
            "locate",
            "bundle_is_writable /Applications/Torchsnap.app",
            "volume_can_swap /Applications/Torchsnap.app",
            "locate",
            "bundle_is_writable /Applications/Torchsnap.app",
            "volume_can_swap /Applications/Torchsnap.app",
            "staging_root /Applications/Torchsnap.app",
            "verify_staged Torchsnap.app MatchRunningApp",
            "install Torchsnap.app -> /Applications/Torchsnap.app",
        ]
    );
    let archive_request = &harness.network.requested()[1];
    assert_eq!(
        archive_request,
        &(
            ARCHIVE_URL.to_string(),
            "application/octet-stream".to_string(),
            MAX_UPDATE_ARCHIVE_BYTES
        )
    );
    assert!(matches!(
        progress.first(),
        Some(Progress::Downloading { .. })
    ));
    assert_eq!(
        &progress[progress.len() - 2..],
        &[Progress::Verifying, Progress::Installing]
    );
    assert_eq!(
        harness.swap.staging_entries(),
        Vec::<PathBuf>::new(),
        "the staging directory, with the old app in it, is deleted"
    );
}

#[test]
fn install_hands_the_rehearsal_policy_to_the_verification() {
    let harness = Harness::with_swap_and_policy(
        FakeSwap::at("/Applications/Torchsnap.app"),
        SignaturePolicy::AnyValid,
    );
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    let offer = harness.offer();
    let (result, _) = harness.install(&offer);
    result.expect("the install succeeds");
    assert_eq!(
        &harness.swap.calls()[7..],
        [
            "verify_staged Torchsnap.app AnyValid",
            "install Torchsnap.app -> /Applications/Torchsnap.app",
        ]
    );
}

#[test]
fn install_refuses_a_copy_on_a_disk_image_before_downloading() {
    let harness = Harness::with_swap(FakeSwap::on_read_only_volume(
        "/Volumes/Torchsnap/Torchsnap.app",
    ));
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    let offer = harness.offer();
    let (result, _) = harness.install(&offer);
    assert!(
        matches!(
            result,
            Err(InstallError::Location(LocationProblem::DiskImage))
        ),
        "{result:?}"
    );
    assert_eq!(harness.network.requested().len(), 1, "only the feed");
}

#[test]
fn install_runs_for_an_app_on_a_writable_external_volume() {
    let harness = Harness::with_swap(FakeSwap::at("/Volumes/SSD/Applications/Torchsnap.app"));
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    let offer = harness.offer();
    let (result, _) = harness.install(&offer);
    result.expect("the install succeeds");
    assert!(
        harness.swap.calls().contains(
            &"install Torchsnap.app -> /Volumes/SSD/Applications/Torchsnap.app".to_string()
        ),
        "{:?}",
        harness.swap.calls()
    );
}

#[test]
fn install_goes_on_when_the_volume_cannot_be_read_and_logs_why() {
    let mut swap = FakeSwap::at("/Volumes/SSD/Applications/Torchsnap.app");
    swap.read_only = Err(());
    let harness = Harness::with_swap(swap);
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    let offer = harness.offer();

    let mut result = None;
    let records =
        torchsnap_test_support::log_capture::capture(|| result = Some(harness.install(&offer).0));

    result
        .expect("the install ran")
        .expect("the install succeeds");
    assert!(
        records.iter().any(|record| record.level == log::Level::Warn
            && record.message.contains("counts as writable")),
        "{records:?}"
    );
}

#[test]
fn install_rejects_a_tampered_archive() {
    let harness = Harness::new();
    let archive = bundle_archive("0.17.0");
    let signature = harness.key.sign_for_version(&archive, "0.17.0");
    let mut tampered = archive.clone();
    let middle = tampered.len() / 2;
    tampered[middle] ^= 0x01;
    harness.serve_feed(serde_json::json!({
        "version": "0.17.0",
        "platforms": { "darwin-aarch64": { "url": ARCHIVE_URL, "signature": signature } },
    }));
    harness.network.serve(ARCHIVE_URL, 200, tampered);
    assert!(matches!(
        harness.install_rejected(),
        InstallError::Verification { .. }
    ));
}

#[test]
fn install_rejects_a_truncated_archive() {
    let harness = Harness::new();
    let archive = bundle_archive("0.17.0");
    let signature = harness.key.sign_for_version(&archive, "0.17.0");
    harness.serve_feed(serde_json::json!({
        "version": "0.17.0",
        "platforms": { "darwin-aarch64": { "url": ARCHIVE_URL, "signature": signature } },
    }));
    harness
        .network
        .serve(ARCHIVE_URL, 200, archive[..archive.len() - 10].to_vec());
    assert!(matches!(
        harness.install_rejected(),
        InstallError::Verification { .. }
    ));
}

#[test]
fn install_rejects_an_archive_signed_by_another_key() {
    let harness = Harness::new();
    let archive = bundle_archive("0.17.0");
    let signature = TestKey::generate().sign_for_version(&archive, "0.17.0");
    harness.serve_feed(serde_json::json!({
        "version": "0.17.0",
        "platforms": { "darwin-aarch64": { "url": ARCHIVE_URL, "signature": signature } },
    }));
    harness.network.serve(ARCHIVE_URL, 200, archive);
    assert!(matches!(
        harness.install_rejected(),
        InstallError::Verification { .. }
    ));
}

#[test]
fn install_rejects_an_older_archive_relabelled_by_the_feed() {
    let harness = Harness::new();
    harness.serve_release("0.17.0", bundle_archive("0.16.5"), "0.16.5");
    assert!(matches!(
        harness.install_rejected(),
        InstallError::Verification { .. }
    ));
}

#[test]
fn install_rejects_signed_archives_that_break_the_layout_rules() {
    let cases: Vec<(&str, Vec<RawEntry>)> = vec![
        ("parent dir", {
            let mut entries = bundle_entries("0.17.0");
            entries.push(RawEntry::file("Torchsnap.app/../../evil", 0o644, b"x"));
            entries
        }),
        ("absolute path", {
            let mut entries = bundle_entries("0.17.0");
            entries.push(RawEntry::file("/tmp/torchsnap-engine-evil", 0o644, b"x"));
            entries
        }),
        ("symlink", {
            let mut entries = bundle_entries("0.17.0");
            entries.push(RawEntry::symlink("Torchsnap.app/Contents/root", "/"));
            entries
        }),
        ("wrong root", {
            let mut entries = bundle_entries("0.17.0");
            entries.push(RawEntry::dir("Other.app"));
            entries
        }),
        ("plist version", bundle_entries("0.16.0")),
    ];
    for (name, entries) in cases {
        let harness = Harness::new();
        harness.serve_release("0.17.0", gzip(&tar_bytes(&entries)), "0.17.0");
        let error = harness.install_rejected();
        assert!(
            matches!(error, InstallError::Verification { .. }),
            "{name}: {error:?}"
        );
    }
    assert!(!Path::new("/tmp/torchsnap-engine-evil").exists());
}

#[test]
fn install_rejects_an_oversized_archive() {
    let harness = Harness::new();
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    harness
        .network
        .fail(ARCHIVE_URL, || DownloadError::TooLarge {
            limit: MAX_UPDATE_ARCHIVE_BYTES,
        });
    assert!(matches!(
        harness.install_rejected(),
        InstallError::Verification { .. }
    ));
}

#[test]
fn install_reports_a_failed_download_with_the_archive_host() {
    let harness = Harness::new();
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    harness
        .network
        .fail(ARCHIVE_URL, || DownloadError::Transport("reset".into()));
    let error = harness.install_rejected();
    assert!(
        matches!(
            &error,
            InstallError::Download { host: Some(host), source: DownloadError::Transport(_) }
                if host == "github.com"
        ),
        "{error:?}"
    );
}

#[test]
fn install_stops_when_the_staged_code_signature_is_invalid() {
    let mut swap = FakeSwap::at("/Applications/Torchsnap.app");
    swap.verify_error =
        Some(|| SwapError::InvalidCodeSignature("a sealed resource is missing".into()));
    let harness = Harness::with_swap(swap);
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    assert!(matches!(
        harness.install_rejected(),
        InstallError::Verification { .. }
    ));
}

#[test]
fn install_deletes_the_staging_directory_after_a_failed_swap() {
    let apps = tempfile::tempdir().unwrap();
    let swap = FakeSwap::installed_in(&apps);
    *swap.install_result.lock().unwrap() = Some(SwapError::Replace("mv failed".into()));
    let harness = Harness::with_swap(swap);
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    let offer = harness.offer();
    let (result, _) = harness.install(&offer);
    assert!(
        matches!(result, Err(InstallError::Replace(_))),
        "{result:?}"
    );
    assert_eq!(harness.swap.staging_entries(), Vec::<PathBuf>::new());
}

#[test]
fn a_swap_the_volume_refuses_ends_in_the_location_problem_and_deletes_the_staging() {
    for problem in [LocationProblem::NotWritable, LocationProblem::NoAtomicSwap] {
        let apps = tempfile::tempdir().unwrap();
        let swap = FakeSwap::installed_in(&apps);
        *swap.install_result.lock().unwrap() = Some(SwapError::Location(problem));
        let harness = Harness::with_swap(swap);
        harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
        let offer = harness.offer();
        let (result, _) = harness.install(&offer);
        assert!(
            matches!(&result, Err(InstallError::Location(found)) if *found == problem),
            "{problem:?}: {result:?}"
        );
        assert_eq!(harness.swap.staging_entries(), Vec::<PathBuf>::new());
    }
}

#[test]
fn install_refuses_an_offer_from_another_backend() {
    let harness = Harness::new();
    let foreign = Offer::new(
        Version::new(0, 17, 0),
        None,
        None,
        serde_json::Value::Null,
        None,
        String::new(),
        Arc::new(()),
    );
    let (result, _) = harness.install(&foreign);
    assert!(result.is_err());
    assert!(harness.network.requested().is_empty());
}

#[test]
fn relaunch_starts_the_located_bundle() {
    let harness = Harness::new();
    harness.backend.relaunch().expect("the relaunch succeeds");
    assert_eq!(
        harness.swap.calls(),
        vec!["locate", "relaunch /Applications/Torchsnap.app"]
    );
}

// =========================================================
// The texts the update window shows, per failure
// =========================================================

/// The window sentence and the copied detail of an install failure.
fn install_texts(error: &InstallError) -> (String, String) {
    (error.sentence(), error.detail())
}

fn check_texts(error: &CheckError) -> (String, String) {
    (error.sentence(), error.detail())
}

const UNREACHABLE_SENTENCE: &str = "Torchsnap could not get update information from torchsnap.app. \
     Check the internet connection and try again later.";
const INVALID_FEED_SENTENCE: &str =
    "The update information on torchsnap.app is incomplete. Try again later.";
const VERIFICATION_SENTENCE: &str =
    "The downloaded update could not be verified, so it was not installed.";
const RELAUNCH_SENTENCE: &str = "The update is installed, but Torchsnap could not restart itself. \
     Open Torchsnap again to use the new version.";

/// What a window shows for a failure: the sentence, then the sentence
/// and its technical cause on the next line.
fn texts(sentence: &str, cause: &str) -> (String, String) {
    (sentence.to_string(), format!("{sentence}\n{cause}"))
}

#[test]
fn an_unreachable_feed_shows_the_transport_cause() {
    let harness = Harness::new();
    harness
        .network
        .fail(FEED_URL, || DownloadError::Transport("dns".into()));
    assert_eq!(
        check_texts(&harness.check().unwrap_err()),
        texts(UNREACHABLE_SENTENCE, "the transfer failed: dns")
    );
}

#[test]
fn a_feed_with_an_error_status_shows_the_status() {
    let harness = Harness::new();
    harness
        .network
        .fail(FEED_URL, || DownloadError::Status(500));
    assert_eq!(
        check_texts(&harness.check().unwrap_err()),
        texts(UNREACHABLE_SENTENCE, "the server answered with status 500")
    );
}

#[test]
fn an_oversized_feed_is_an_invalid_feed() {
    let harness = Harness::new();
    harness.network.fail(FEED_URL, || DownloadError::TooLarge {
        limit: MAX_FEED_BYTES,
    });
    assert_eq!(
        check_texts(&harness.check().unwrap_err()),
        texts(
            INVALID_FEED_SENTENCE,
            "the response is larger than 4194304 bytes"
        )
    );
}

#[test]
fn a_feed_that_is_no_json_shows_the_parse_cause() {
    let harness = Harness::new();
    harness.network.serve(FEED_URL, 200, b"<html>".to_vec());
    assert_eq!(
        check_texts(&harness.check().unwrap_err()),
        texts(
            INVALID_FEED_SENTENCE,
            "the feed is not JSON: expected value at line 1 column 1"
        )
    );
}

#[test]
fn a_feed_without_the_platform_shows_what_is_missing() {
    let harness = Harness::new();
    harness.serve_feed(serde_json::json!({
        "version": "0.17.0",
        "platforms": { "darwin-x86_64": { "url": ARCHIVE_URL, "signature": "x" } },
    }));
    let (sentence, detail) = check_texts(&harness.check().unwrap_err());
    assert_eq!(sentence, INVALID_FEED_SENTENCE);
    assert!(
        detail.ends_with("\nthe feed has no entry for darwin-aarch64-app or darwin-aarch64"),
        "{detail}"
    );
}

#[test]
fn an_archive_url_that_is_not_https_shows_the_url() {
    let harness = Harness::new();
    harness.serve_feed(serde_json::json!({
        "version": "0.17.0",
        "platforms": {
            "darwin-aarch64": { "url": "http://github.com/a.tar.gz", "signature": "x" },
        },
    }));
    assert_eq!(
        check_texts(&harness.check().unwrap_err()),
        texts(
            INVALID_FEED_SENTENCE,
            "the archive URL http://github.com/a.tar.gz is not https"
        )
    );
}

#[test]
fn a_copy_on_a_disk_image_shows_the_location_sentence_alone() {
    let harness = Harness::with_swap(FakeSwap::on_read_only_volume(
        "/Volumes/Torchsnap/Torchsnap.app",
    ));
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    let offer = harness.offer();
    let (result, _) = harness.install(&offer);
    let (sentence, detail) = install_texts(&result.unwrap_err());
    assert!(
        sentence.starts_with("Torchsnap is running straight from the disk image"),
        "{sentence}"
    );
    assert_eq!(detail, sentence);
}

#[test]
fn an_offer_of_another_backend_is_a_staging_failure() {
    let harness = Harness::new();
    let foreign = Offer::new(
        Version::new(0, 17, 0),
        None,
        None,
        serde_json::Value::Null,
        None,
        String::new(),
        Arc::new(()),
    );
    let (result, _) = harness.install(&foreign);
    assert_eq!(
        install_texts(&result.unwrap_err()),
        texts(
            "Torchsnap could not prepare the update: \
             the offer was not made by the feed backend",
            "the offer was not made by the feed backend"
        )
    );
}

#[test]
fn a_failed_download_shows_the_archive_host_and_the_transport_cause() {
    let harness = Harness::new();
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    harness
        .network
        .fail(ARCHIVE_URL, || DownloadError::Transport("reset".into()));
    assert_eq!(
        install_texts(&harness.install_rejected()),
        texts(
            "Torchsnap could not download the update from github.com. \
             Check the internet connection and try again later.",
            "the transfer failed: reset"
        )
    );
}

#[test]
fn an_oversized_archive_is_a_verification_failure_with_the_limit() {
    let harness = Harness::new();
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    harness
        .network
        .fail(ARCHIVE_URL, || DownloadError::TooLarge {
            limit: MAX_UPDATE_ARCHIVE_BYTES,
        });
    assert_eq!(
        install_texts(&harness.install_rejected()),
        texts(
            VERIFICATION_SENTENCE,
            "the response is larger than 536870912 bytes"
        )
    );
}

#[test]
fn a_tampered_archive_shows_the_signature_failure() {
    let harness = Harness::new();
    let archive = bundle_archive("0.17.0");
    let signature = harness.key.sign_for_version(&archive, "0.17.0");
    let mut tampered = archive.clone();
    let middle = tampered.len() / 2;
    tampered[middle] ^= 0x01;
    harness.serve_feed(serde_json::json!({
        "version": "0.17.0",
        "platforms": { "darwin-aarch64": { "url": ARCHIVE_URL, "signature": signature } },
    }));
    harness.network.serve(ARCHIVE_URL, 200, tampered);
    assert_eq!(
        install_texts(&harness.install_rejected()),
        texts(
            VERIFICATION_SENTENCE,
            "signature check failed: The signature verification failed"
        )
    );
}

#[test]
fn a_signed_version_that_differs_from_the_feed_is_shown() {
    let harness = Harness::new();
    harness.serve_release("0.17.0", bundle_archive("0.16.5"), "0.16.5");
    assert_eq!(
        install_texts(&harness.install_rejected()),
        texts(
            VERIFICATION_SENTENCE,
            "the archive was signed for version 0.16.5, the feed announces 0.17.0"
        )
    );
}

#[test]
fn an_archive_that_breaks_the_layout_rules_shows_the_rule() {
    let harness = Harness::new();
    let mut entries = bundle_entries("0.17.0");
    entries.push(RawEntry::dir("Other.app"));
    harness.serve_release("0.17.0", gzip(&tar_bytes(&entries)), "0.17.0");
    let (sentence, detail) = install_texts(&harness.install_rejected());
    assert_eq!(sentence, VERIFICATION_SENTENCE);
    assert!(
        detail.starts_with(&format!(
            "{VERIFICATION_SENTENCE}\nthe archive layout is not allowed: "
        )),
        "{detail}"
    );
}

#[test]
fn a_staging_directory_that_cannot_be_created_names_the_root() {
    let harness = Harness::new();
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    let root = harness.swap.staging_root.path().to_path_buf();
    std::fs::remove_dir(&root).unwrap();
    let offer = harness.offer();
    let (result, _) = harness.install(&offer);
    let (sentence, detail) = install_texts(&result.unwrap_err());
    let prefix = format!(
        "Torchsnap could not prepare the update: {}: \
         No such file or directory (os error 2)",
        root.display()
    );
    assert!(sentence.starts_with(&prefix), "{sentence}");
    let cause = sentence
        .strip_prefix("Torchsnap could not prepare the update: ")
        .expect("the sentence starts with the prefix just checked");
    assert_eq!(detail, format!("{sentence}\n{cause}"));
    // The harness's temp dir would fail to delete a missing directory.
    std::fs::create_dir(&root).unwrap();
}

#[test]
fn a_missing_staging_root_is_a_staging_failure() {
    let mut swap = FakeSwap::at("/Applications/Torchsnap.app");
    swap.staging_root_error = Some(|| SwapError::NoStagingRoot("no volume match".into()));
    let harness = Harness::with_swap(swap);
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    let cause = "no directory on the app's volume can hold the update: no volume match";
    assert_eq!(
        install_texts(&harness.install_rejected_without_staging_check()),
        texts(
            &format!("Torchsnap could not prepare the update: {cause}"),
            cause
        )
    );
}

#[test]
fn an_invalid_staged_code_signature_is_a_verification_failure() {
    let mut swap = FakeSwap::at("/Applications/Torchsnap.app");
    swap.verify_error =
        Some(|| SwapError::InvalidCodeSignature("a sealed resource is missing".into()));
    let harness = Harness::with_swap(swap);
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    assert_eq!(
        install_texts(&harness.install_rejected()),
        texts(
            VERIFICATION_SENTENCE,
            "the code signature of the staged app is invalid: a sealed resource is missing"
        )
    );
}

/// Runs the install against the swap `install_result` scripts and
/// returns the failure.
fn install_failing_in_the_swap(error: SwapError) -> InstallError {
    let apps = tempfile::tempdir().unwrap();
    let swap = FakeSwap::installed_in(&apps);
    *swap.install_result.lock().unwrap() = Some(error);
    let harness = Harness::with_swap(swap);
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    let offer = harness.offer();
    let (result, _) = harness.install(&offer);
    result.unwrap_err()
}

#[test]
fn a_refused_swap_shows_the_cause_in_the_sentence() {
    let error = install_failing_in_the_swap(SwapError::Replace("Operation not permitted".into()));
    assert_eq!(
        install_texts(&error),
        texts(
            "Torchsnap could not replace itself: Operation not permitted",
            "Operation not permitted"
        )
    );
}

#[test]
fn a_swap_error_that_is_no_replace_keeps_its_own_text_as_the_cause() {
    let error = install_failing_in_the_swap(SwapError::NoStagingRoot("disk full".into()));
    let cause = "no directory on the app's volume can hold the update: disk full";
    assert_eq!(
        install_texts(&error),
        texts(
            &format!("Torchsnap could not replace itself: {cause}"),
            cause
        )
    );
}

#[test]
fn a_swap_the_volume_refuses_shows_the_download_sentence_alone() {
    let error = install_failing_in_the_swap(SwapError::Location(LocationProblem::NoAtomicSwap));
    let sentence = LocationProblem::NoAtomicSwap.message().to_string();
    assert_eq!(install_texts(&error), (sentence.clone(), sentence));
}

#[test]
fn a_failed_relaunch_shows_the_platform_cause() {
    let mut swap = FakeSwap::at("/Applications/Torchsnap.app");
    swap.relaunch_error = Some(|| SwapError::Relaunch("no /bin/sh".into()));
    let harness = Harness::with_swap(swap);
    assert_eq!(
        install_texts(&harness.backend.relaunch().unwrap_err()),
        texts(RELAUNCH_SENTENCE, "relaunch failed: no /bin/sh")
    );
}

// =========================================================
// The causes the errors keep
// =========================================================

#[test]
fn a_tampered_archive_keeps_the_signature_error_as_its_source() {
    let harness = Harness::new();
    let archive = bundle_archive("0.17.0");
    let signature = harness.key.sign_for_version(&archive, "0.17.0");
    let mut tampered = archive.clone();
    let middle = tampered.len() / 2;
    tampered[middle] ^= 0x01;
    harness.serve_feed(serde_json::json!({
        "version": "0.17.0",
        "platforms": { "darwin-aarch64": { "url": ARCHIVE_URL, "signature": signature } },
    }));
    harness.network.serve(ARCHIVE_URL, 200, tampered);
    let error = harness.install_rejected();
    assert!(matches!(error, InstallError::Verification(_)), "{error:?}");
    assert!(
        find_source::<minisign_verify::Error>(&error).is_some(),
        "{}",
        Chain(&error)
    );
}

#[test]
fn a_failed_download_keeps_the_download_error_as_its_source() {
    let harness = Harness::new();
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    harness
        .network
        .fail(ARCHIVE_URL, || DownloadError::Status(503));
    let error = harness.install_rejected();
    assert!(
        matches!(
            &error,
            InstallError::Download { host: Some(host), source: DownloadError::Status(503) }
                if host == "github.com"
        ),
        "{error:?}"
    );
}

#[test]
fn an_unreachable_feed_keeps_the_download_error_as_its_source() {
    let harness = Harness::new();
    harness
        .network
        .fail(FEED_URL, || DownloadError::Status(500));
    let error = harness.check().unwrap_err();
    assert!(
        matches!(&error, CheckError::Unreachable(DownloadError::Status(500))),
        "{error:?}"
    );
}

#[test]
fn a_staging_directory_that_cannot_be_created_keeps_the_io_error() {
    let harness = Harness::new();
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    let root = harness.swap.staging_root.path().to_path_buf();
    std::fs::remove_dir(&root).unwrap();
    let offer = harness.offer();
    let (result, _) = harness.install(&offer);
    std::fs::create_dir(&root).unwrap();
    let error = result.unwrap_err();
    assert!(matches!(error, InstallError::Staging(_)), "{error:?}");
    let io = find_source::<std::io::Error>(&error).expect("the io error is in the chain");
    assert_eq!(io.kind(), std::io::ErrorKind::NotFound);
}

#[test]
fn a_refused_swap_keeps_its_cause() {
    let error = install_failing_in_the_swap(SwapError::Replace("Operation not permitted".into()));
    let InstallError::Replace(source) = &error else {
        panic!("expected a replace error, got {error:?}");
    };
    assert_eq!(source.to_string(), "Operation not permitted");
}

#[test]
fn display_names_the_failure_and_leaves_the_sentence_to_the_window() {
    let harness = Harness::new();
    harness
        .network
        .fail(FEED_URL, || DownloadError::Status(500));
    let error = harness.check().unwrap_err();
    assert_eq!(error.to_string(), "the update feed is unreachable");
    assert_ne!(error.sentence(), error.to_string());
}

// =========================================================
// Console threads
// =========================================================

/// The records `body` wrote.
fn records_of(body: impl FnOnce()) -> Vec<torchsnap_test_support::log_capture::Captured> {
    torchsnap_test_support::log_capture::capture(body)
}

#[test]
fn the_warnings_of_a_check_are_in_the_thread_of_the_version_it_found() {
    let mut swap = FakeSwap::on_read_only_volume("/Volumes/Torchsnap/Torchsnap.app");
    swap.disk_image = Err(());
    let harness = Harness::with_swap(swap);
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");

    let records = records_of(|| {
        harness.offer();
    });

    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(records[0].level, log::Level::Warn);
    assert_eq!(records[0].threads, ["update:0.17.0"]);
}

#[test]
fn the_warnings_of_an_install_are_in_the_thread_of_the_version_it_installs() {
    let mut swap = FakeSwap::at("/Volumes/SSD/Applications/Torchsnap.app");
    swap.read_only = Err(());
    let harness = Harness::with_swap(swap);
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    let offer = harness.offer();

    let records = records_of(|| {
        harness.install(&offer).0.expect("the install succeeds");
    });

    let warnings: Vec<_> = records
        .iter()
        .filter(|record| record.level == log::Level::Warn)
        .collect();
    assert_eq!(warnings.len(), 1, "{records:?}");
    assert_eq!(warnings[0].threads, ["update:0.17.0"]);
}

#[test]
fn an_install_says_when_the_download_and_the_swap_are_done() {
    let harness = Harness::new();
    let archive = bundle_archive("0.17.0");
    let size = archive.len();
    harness.serve_release("0.17.0", archive, "0.17.0");
    let offer = harness.offer();

    let records = records_of(|| {
        harness.install(&offer).0.expect("the install succeeds");
    });

    let infos: Vec<_> = records
        .iter()
        .filter(|record| record.level == log::Level::Info)
        .map(|record| (record.message.as_str(), record.threads.as_slice()))
        .collect();
    let thread = ["update:0.17.0".to_owned()];
    assert_eq!(
        infos,
        [
            (
                format!("downloaded the update archive of {size} bytes").as_str(),
                thread.as_slice()
            ),
            (
                "installed version 0.17.0 at /Applications/Torchsnap.app",
                thread.as_slice()
            ),
        ]
    );
}

#[test]
fn an_install_that_fails_to_verify_says_it_downloaded_and_nothing_more() {
    let harness = Harness::new();
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.16.9");
    let offer = harness.offer();

    let records = records_of(|| {
        harness
            .install(&offer)
            .0
            .expect_err("the signed version differs");
    });

    assert_eq!(records.len(), 1, "{records:?}");
    assert!(
        records[0]
            .message
            .starts_with("downloaded the update archive")
    );
}

#[test]
fn an_install_that_is_refused_before_the_download_says_nothing() {
    let harness = Harness::with_swap(FakeSwap::on_read_only_volume(
        "/Volumes/Torchsnap/Torchsnap.app",
    ));
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    let offer = harness.offer();

    let records = records_of(|| {
        harness.install(&offer).0.expect_err("a read-only volume");
    });

    assert!(records.is_empty(), "{records:?}");
}

#[test]
fn a_failed_swap_says_the_download_but_not_the_install() {
    let swap = FakeSwap::at("/Applications/Torchsnap.app");
    *swap.install_result.lock().unwrap() = Some(SwapError::Replace("rename failed".into()));
    let harness = Harness::with_swap(swap);
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    let offer = harness.offer();

    let records = records_of(|| {
        harness.install(&offer).0.expect_err("the swap fails");
    });

    assert_eq!(records.len(), 1, "{records:?}");
    assert!(
        records[0]
            .message
            .starts_with("downloaded the update archive")
    );
}

#[test]
fn the_swap_gets_the_thread_of_the_version_it_installs() {
    let harness = Harness::new();
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    let offer = harness.offer();

    harness.install(&offer).0.expect("the install succeeds");

    assert_eq!(
        *harness.swap.install_threads.lock().unwrap(),
        ["update:0.17.0"]
    );
}
