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
use crate::updates::backend::{SignaturePolicy, SwapError};
use crate::updates::download::{DownloadError, Response};
use crate::updates::location::LocationProblem;
use crate::updates::testkit::{RawEntry, TestKey, bundle_archive, bundle_entries, gzip, tar_bytes};

const ARCHIVE_URL: &str =
    "https://github.com/jakobwesthoff/torchsnap/releases/download/v0.17.0/Torchsnap.app.tar.gz";
const MACOS: (u32, u32, u32) = (15, 0, 0);

// =========================================================
// Fakes
// =========================================================

/// Serves canned responses by URL and records each request.
#[derive(Default)]
struct FakeNetwork {
    responses: Mutex<HashMap<String, Result<Response, DownloadError>>>,
    requests: Mutex<Vec<(String, String, u64)>>,
}

impl FakeNetwork {
    fn serve(&self, url: &str, status: u16, body: Vec<u8>) {
        self.responses
            .lock()
            .unwrap()
            .insert(url.to_string(), Ok(Response { status, body }));
    }

    fn fail(&self, url: &str, error: DownloadError) {
        self.responses
            .lock()
            .unwrap()
            .insert(url.to_string(), Err(error));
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
        let response = self
            .responses
            .lock()
            .unwrap()
            .get(url.as_str())
            .cloned()
            .unwrap_or(Err(DownloadError::Status(404)))?;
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
    bundle: Result<PathBuf, SwapError>,
    staging_root: tempfile::TempDir,
    verify_result: Result<(), SwapError>,
    install_result: Mutex<Option<SwapError>>,
    /// When set, `install` creates a backup directory next to the staged
    /// bundle and reports it as kept.
    keep_backup: bool,
    /// When set, `install` leaves the previous app at `<staged>.previous`
    /// before it answers, as a move that could not be undone does.
    leave_previous: bool,
    calls: Mutex<Vec<String>>,
}

impl FakeSwap {
    fn at(bundle: &str) -> Self {
        Self {
            bundle: Ok(PathBuf::from(bundle)),
            staging_root: tempfile::tempdir().unwrap(),
            verify_result: Ok(()),
            install_result: Mutex::new(None),
            keep_backup: false,
            leave_previous: false,
            calls: Mutex::new(Vec::new()),
        }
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
        self.bundle.clone()
    }

    fn staging_root(&self, bundle: &Path) -> Result<PathBuf, SwapError> {
        self.record(format!("staging_root {}", bundle.display()));
        Ok(self.staging_root.path().to_path_buf())
    }

    fn verify_staged(&self, staged: &Path, policy: SignaturePolicy) -> Result<(), SwapError> {
        self.record(format!(
            "verify_staged {} {policy:?}",
            staged.file_name().unwrap().to_string_lossy()
        ));
        self.verify_result.clone()
    }

    fn install(
        &self,
        staged: &Path,
        bundle: &Path,
        version: &str,
        policy: SignaturePolicy,
    ) -> Result<(), SwapError> {
        assert!(staged.starts_with(self.staging_root.path()));
        assert!(staged.join("Contents/Info.plist").is_file());
        assert!(staged.join("Contents/MacOS/torchsnap").is_file());
        self.record(format!(
            "install {} -> {} {version} {policy:?}",
            staged.file_name().unwrap().to_string_lossy(),
            bundle.display()
        ));
        if self.leave_previous {
            let mut previous = staged.as_os_str().to_owned();
            previous.push(".previous");
            std::fs::create_dir(previous).unwrap();
        }
        if self.keep_backup {
            let backup = staged.parent().unwrap().join("backup.app");
            std::fs::create_dir(&backup).unwrap();
            return Err(SwapError::Replace {
                detail: "the move back failed".into(),
                kept_backup: Some(backup),
            });
        }
        match self.install_result.lock().unwrap().take() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    fn relaunch(&self, bundle: &Path) -> Result<(), SwapError> {
        self.record(format!("relaunch {}", bundle.display()));
        Ok(())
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
            "aarch64",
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
        assert_eq!(self.swap.staging_entries(), Vec::<PathBuf>::new());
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
            FEED_LIMIT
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
        .fail(FEED_URL, DownloadError::Transport("dns".into()));
    assert!(matches!(
        harness.check(),
        Err(CheckError::Unreachable { .. })
    ));
    let harness = Harness::new();
    harness.network.fail(FEED_URL, DownloadError::Status(500));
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
    let harness = Harness::with_swap(FakeSwap::at("/Volumes/Torchsnap/Torchsnap.app"));
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    assert_eq!(
        harness.offer().location_problem,
        Some(LocationProblem::DiskImage)
    );
}

#[test]
fn check_names_a_copy_outside_a_bundle() {
    let mut swap = FakeSwap::at("/unused");
    swap.bundle = Err(SwapError::NotInBundle(PathBuf::from(
        "/target/debug/torchsnap",
    )));
    let harness = Harness::with_swap(swap);
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    assert_eq!(
        harness.offer().location_problem,
        Some(LocationProblem::NotInBundle)
    );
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
    assert_eq!(result, Ok(()));
    assert_eq!(
        harness.swap.calls(),
        vec![
            "locate",
            "locate",
            "staging_root /Applications/Torchsnap.app",
            "verify_staged Torchsnap.app MatchRunningApp",
            "install Torchsnap.app -> /Applications/Torchsnap.app 0.17.0 MatchRunningApp",
        ]
    );
    let archive_request = &harness.network.requested()[1];
    assert_eq!(
        archive_request,
        &(
            ARCHIVE_URL.to_string(),
            "application/octet-stream".to_string(),
            ARCHIVE_LIMIT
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
fn install_hands_the_rehearsal_policy_to_the_swap() {
    let harness = Harness::with_swap_and_policy(
        FakeSwap::at("/Applications/Torchsnap.app"),
        SignaturePolicy::AnyValid,
    );
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    let offer = harness.offer();
    let (result, _) = harness.install(&offer);
    assert_eq!(result, Ok(()));
    assert_eq!(
        &harness.swap.calls()[3..],
        [
            "verify_staged Torchsnap.app AnyValid",
            "install Torchsnap.app -> /Applications/Torchsnap.app 0.17.0 AnyValid",
        ]
    );
}

#[test]
fn install_refuses_a_copy_on_a_disk_image_before_downloading() {
    let harness = Harness::with_swap(FakeSwap::at("/Volumes/Torchsnap/Torchsnap.app"));
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    let offer = harness.offer();
    let (result, _) = harness.install(&offer);
    assert_eq!(
        result,
        Err(InstallError::Location(LocationProblem::DiskImage))
    );
    assert_eq!(harness.network.requested().len(), 1, "only the feed");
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
    harness.network.fail(
        ARCHIVE_URL,
        DownloadError::TooLarge {
            limit: ARCHIVE_LIMIT,
        },
    );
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
        .fail(ARCHIVE_URL, DownloadError::Transport("reset".into()));
    assert_eq!(
        harness.install_rejected(),
        InstallError::Download {
            host: Some("github.com".into()),
            detail: "reset".into(),
        }
    );
}

#[test]
fn install_stops_when_the_staged_code_signature_is_invalid() {
    let mut swap = FakeSwap::at("/Applications/Torchsnap.app");
    swap.verify_result = Err(SwapError::InvalidCodeSignature(
        "a sealed resource is missing".into(),
    ));
    let harness = Harness::with_swap(swap);
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    assert!(matches!(
        harness.install_rejected(),
        InstallError::Verification { .. }
    ));
}

#[test]
fn install_reports_a_cancelled_password_prompt() {
    let apps = tempfile::tempdir().unwrap();
    let swap = FakeSwap::installed_in(&apps);
    *swap.install_result.lock().unwrap() = Some(SwapError::AuthorizationCancelled);
    let harness = Harness::with_swap(swap);
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    let offer = harness.offer();
    let (result, _) = harness.install(&offer);
    assert_eq!(result, Err(InstallError::AuthorizationCancelled));
    assert_eq!(harness.swap.staging_entries(), Vec::<PathBuf>::new());
}

#[test]
fn install_keeps_the_staging_directory_holding_a_kept_backup() {
    let mut swap = FakeSwap::at("/Applications/Torchsnap.app");
    swap.keep_backup = true;
    let harness = Harness::with_swap(swap);
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    let offer = harness.offer();
    let (result, _) = harness.install(&offer);
    let Err(InstallError::Replace {
        kept_backup: Some(backup),
        ..
    }) = result
    else {
        panic!("expected a replace error with a kept backup, got {result:?}");
    };
    assert!(backup.is_dir(), "the backup must survive the install call");
    assert!(backup.starts_with(harness.swap.staging_root.path()));
}

#[test]
fn install_deletes_the_staging_directory_after_a_failed_swap_that_left_the_app() {
    let apps = tempfile::tempdir().unwrap();
    let swap = FakeSwap::installed_in(&apps);
    *swap.install_result.lock().unwrap() = Some(SwapError::Replace {
        detail: "mv failed".into(),
        kept_backup: None,
    });
    let harness = Harness::with_swap(swap);
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    let offer = harness.offer();
    let (result, _) = harness.install(&offer);
    assert!(matches!(result, Err(InstallError::Replace { .. })));
    assert_eq!(harness.swap.staging_entries(), Vec::<PathBuf>::new());
}

/// The swap failed and the app is gone from its place without a kept
/// backup named: whatever the swap left may be the previous app.
#[test]
fn install_keeps_the_staging_directory_when_the_app_is_missing_after_a_failed_swap() {
    let apps = tempfile::tempdir().unwrap();
    let swap = FakeSwap::at(apps.path().join("Torchsnap.app").to_str().unwrap());
    *swap.install_result.lock().unwrap() = Some(SwapError::Replace {
        detail: "mv failed".into(),
        kept_backup: None,
    });
    let harness = Harness::with_swap(swap);
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    let offer = harness.offer();
    let (result, _) = harness.install(&offer);
    assert!(matches!(result, Err(InstallError::Replace { .. })));
    assert_eq!(harness.swap.staging_entries().len(), 1);
}

#[test]
fn install_keeps_the_staging_directory_holding_a_previous_app() {
    let apps = tempfile::tempdir().unwrap();
    let mut swap = FakeSwap::installed_in(&apps);
    swap.leave_previous = true;
    *swap.install_result.lock().unwrap() = Some(SwapError::AuthorizationCancelled);
    let harness = Harness::with_swap(swap);
    harness.serve_release("0.17.0", bundle_archive("0.17.0"), "0.17.0");
    let offer = harness.offer();
    let (result, _) = harness.install(&offer);
    assert_eq!(result, Err(InstallError::AuthorizationCancelled));
    let staging = harness.swap.staging_entries();
    assert_eq!(staging.len(), 1);
    assert!(staging[0].join("Torchsnap.app.previous").is_dir());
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
        Arc::new(()),
    );
    let (result, _) = harness.install(&foreign);
    assert!(result.is_err());
    assert!(harness.network.requested().is_empty());
}

#[test]
fn relaunch_starts_the_located_bundle() {
    let harness = Harness::new();
    assert_eq!(harness.backend.relaunch(), Ok(()));
    assert_eq!(
        harness.swap.calls(),
        vec!["locate", "relaunch /Applications/Torchsnap.app"]
    );
}
