// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::intake::InstallOrigin;
use crate::paths::InstallPaths;
use crate::provenance::{NoProvenance, Provenance, ProvenanceSource};
use crate::registered::{RegisteredGadgets, Registration};
use crate::review::ReviewAction;
use crate::staging::StagingArea;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::gadget_source::source::{ArchiveSource, GadgetSource};
use torchsnap_gadget_services::gadget_source::test_helpers::{
    archive_with_manifest, write_archive, write_archive_without_manifest,
};

struct Fixture {
    root: tempfile::TempDir,
    queue: InstallQueue,
    context: QueueContext,
    published: Mutex<watch::Receiver<Vec<InstallRequestView>>>,
}

impl Fixture {
    fn new(registered: RegisteredGadgets) -> Self {
        let root = tempfile::tempdir().expect("create temp dir");
        let queue = InstallQueue::new();
        let published = Mutex::new(queue.subscribe());
        let context = QueueContext {
            installer: GadgetInstaller::new(
                InstallPaths::new(&root.path().join("data"), &root.path().join("cache")),
                registered,
            ),
            staging: StagingArea::new(root.path().join("staging")),
            platform: Some(Arc::new(torchsnap_base::paths::PlatformPaths {
                home: root.path().join("home"),
                xdg_config: root.path().join("config"),
                xdg_data: root.path().join("xdg-data"),
            })),
            own_dirs: vec![
                OwnDir::Data(root.path().join("data")),
                OwnDir::Config(root.path().join("config")),
                OwnDir::Cache(root.path().join("cache")),
                OwnDir::Logs(root.path().join("logs")),
            ],
            provenance: Arc::new(NoProvenance),
        };
        Self {
            root,
            queue,
            context,
            published,
        }
    }

    fn started(registered: RegisteredGadgets) -> Self {
        let fixture = Self::new(registered);
        let buffered = fixture.queue.start(fixture.context.clone());
        assert!(buffered.is_empty());
        fixture
    }

    /// True when a snapshot was published since the last call.
    fn announced(&self) -> bool {
        let mut published = self.published.lock().expect("receiver lock");
        let changed = published.has_changed().expect("queue is alive");
        published.borrow_and_update();
        changed
    }

    fn staged_files(&self) -> Vec<PathBuf> {
        std::fs::read_dir(self.root.path().join("staging"))
            .map(|entries| entries.map(|e| e.expect("dir entry").path()).collect())
            .unwrap_or_default()
    }

    fn submit(&self, path: &Path) -> InstallRequestId {
        match self.queue.submit(
            path.as_os_str(),
            Path::new("/"),
            InstallOrigin::SettingsPicker,
        ) {
            Submitted::Queued(id) => id,
            other => panic!("expected a queued request, got {other:?}"),
        }
    }

    fn submit_and_process(&self, path: &Path) -> InstallRequestId {
        let id = self.submit(path);
        self.queue.process(&id);
        id
    }
}

fn state_of(queue: &InstallQueue, id: &InstallRequestId) -> RequestStateView {
    queue
        .snapshot()
        .into_iter()
        .find(|request| request.id == *id)
        .unwrap_or_else(|| panic!("request {id} not in the queue"))
        .state
}

fn registered_user(id: &str, version: &str) -> RegisteredGadgets {
    let (_dir, archive) = archive_with_manifest(id, version, "");
    let manifest = ArchiveSource::open(&archive)
        .expect("fixture opens")
        .manifest()
        .clone();
    RegisteredGadgets::from_entries([(
        gid(id),
        Registration::User {
            manifest: Box::new(manifest),
            is_directory: false,
        },
    )])
}

// =========================================================
// Submitting
// =========================================================

#[test]
fn requests_before_start_are_buffered_until_start() {
    let fixture = Fixture::new(RegisteredGadgets::default());
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");

    let submitted = fixture.queue.submit(
        archive.as_os_str(),
        Path::new("/"),
        InstallOrigin::OsOpenFile,
    );

    assert!(matches!(submitted, Submitted::Buffered));
    assert!(fixture.queue.snapshot().is_empty());

    let started = fixture.queue.start(fixture.context.clone());

    assert_eq!(started.len(), 1);
    let snapshot = fixture.queue.snapshot();
    assert_eq!(snapshot.len(), 1);
    assert_eq!(snapshot[0].origin, InstallOrigin::OsOpenFile);
    assert_eq!(snapshot[0].state, RequestStateView::Staging);
}

#[test]
fn inputs_that_are_not_archives_are_ignored() {
    let fixture = Fixture::started(RegisteredGadgets::default());

    let submitted = fixture.queue.submit(
        OsStr::new("/tmp/notes.txt"),
        Path::new("/"),
        InstallOrigin::SettingsDrop,
    );

    assert!(matches!(submitted, Submitted::Ignored));
    assert!(fixture.queue.snapshot().is_empty());
    assert!(!fixture.announced());
}

/// The raw input can hold what a person dropped or typed, and a warning
/// reaches the log file.
#[test]
fn an_ignored_install_input_is_not_logged_by_its_text() {
    torchsnap_test_support::log_capture::install();
    let fixture = Fixture::started(RegisteredGadgets::default());

    let submitted = fixture.queue.submit(
        OsStr::new("/tmp/SECRET-notes.txt"),
        Path::new("/"),
        InstallOrigin::SettingsDrop,
    );

    assert!(matches!(submitted, Submitted::Ignored));
    let records = torchsnap_test_support::log_capture::records_of(std::thread::current().id());
    let ours: Vec<_> = records
        .iter()
        .filter(|record| record.target.ends_with("torchsnap_install::queue"))
        .collect();
    assert!(!ours.is_empty(), "the input is logged as ignored");
    assert!(ours.iter().all(|record| !record.message.contains("SECRET")));
}

#[test]
fn the_same_file_is_queued_once_while_pending() {
    let fixture = Fixture::started(RegisteredGadgets::default());
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");
    let first = fixture.submit(&archive);

    let again = fixture.queue.submit(
        archive.as_os_str(),
        Path::new("/"),
        InstallOrigin::OsOpenFile,
    );

    assert!(matches!(again, Submitted::Ignored));
    fixture.queue.dismiss(&first).expect("dismiss");
    assert!(matches!(
        fixture.queue.submit(
            archive.as_os_str(),
            Path::new("/"),
            InstallOrigin::OsOpenFile
        ),
        Submitted::Queued(_)
    ));
}

#[test]
fn requests_keep_their_arrival_order() {
    let fixture = Fixture::started(RegisteredGadgets::default());
    let (_a, first) = archive_with_manifest("weather", "1.0.0", "");
    let (_b, second) = archive_with_manifest("app-torchsnap-calendar", "1.0.0", "");

    let first_id = fixture.submit(&first);
    let second_id = fixture.submit(&second);

    let ids: Vec<_> = fixture.queue.snapshot().into_iter().map(|r| r.id).collect();
    assert_eq!(ids, vec![first_id, second_id]);
}

// =========================================================
// Processing
// =========================================================

#[test]
fn processing_stages_the_archive_and_builds_the_review() {
    let fixture = Fixture::started(RegisteredGadgets::default());
    let (_src, archive) =
        archive_with_manifest("weather", "1.0.0", "[permissions]\nclipboard = true\n");

    let id = fixture.submit_and_process(&archive);

    let RequestStateView::Ready { review } = state_of(&fixture.queue, &id) else {
        panic!("expected a ready request");
    };
    assert_eq!(review.gadget.id, "weather");
    assert_eq!(review.permissions.len(), 1);
    assert_eq!(fixture.staged_files().len(), 1);
}

/// Answers one provenance for every archive and keeps the paths it was
/// asked about.
struct KnownDownload {
    asked: Mutex<Vec<PathBuf>>,
}

impl ProvenanceSource for KnownDownload {
    fn provenance(&self, archive: &Path) -> Option<Provenance> {
        self.asked
            .lock()
            .expect("asked lock")
            .push(archive.to_path_buf());
        Some(Provenance {
            download_url: Some("https://example.com/weather.torchsnap".to_owned()),
            referrer_url: None,
            downloaded_by: Some("Safari".to_owned()),
        })
    }
}

#[test]
fn the_review_carries_where_the_picked_archive_was_downloaded_from() {
    let mut fixture = Fixture::new(RegisteredGadgets::default());
    let source = Arc::new(KnownDownload {
        asked: Mutex::new(Vec::new()),
    });
    fixture.context.provenance = Arc::clone(&source) as Arc<dyn ProvenanceSource>;
    fixture.queue.start(fixture.context.clone());
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");

    let id = fixture.submit_and_process(&archive);

    let RequestStateView::Ready { review } = state_of(&fixture.queue, &id) else {
        panic!("expected a ready request");
    };
    let provenance = review.provenance.expect("the review has a provenance");
    assert_eq!(provenance.downloaded_by.as_deref(), Some("Safari"));
    let asked = source.asked.lock().expect("asked lock");
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].file_name(), archive.file_name());
}

/// The resolved check of command rules runs at review time, so a
/// gadget that would not load is refused visibly instead of
/// failing after the restart.
#[test]
fn a_command_rule_rooted_in_the_app_data_is_rejected_in_the_review() {
    let fixture = Fixture::started(RegisteredGadgets::default());
    let inside = fixture.root.path().join("data/gadget-home/weather/repos");
    let (_src, archive) = archive_with_manifest(
        "weather",
        "1.0.0",
        &format!(
            "[[permissions.command]]\nbinary = \"/bin/pwd\"\ncwd = \"{}\"\n",
            inside.display()
        ),
    );

    let id = fixture.submit_and_process(&archive);

    let RequestStateView::Ready { review } = state_of(&fixture.queue, &id) else {
        panic!("expected a ready request");
    };
    let ReviewAction::Reject { reason, detail } = &review.action else {
        panic!("expected a rejection, got {:?}", review.action);
    };
    assert_eq!(
        reason,
        "This gadget asks to run programs in a way Torchsnap does not allow."
    );
    let detail = detail.as_deref().expect("the rejection carries the error");
    assert!(detail.contains("can write"), "{detail}");
    assert!(!detail.contains("does not allow"), "{detail}");
    // The review shows the error as it is; it carries no Markdown.
    assert!(!detail.contains('`'), "{detail}");
}

#[test]
fn a_command_rule_rooted_in_the_settings_cache_or_log_folder_is_rejected_in_the_review() {
    let fixture = Fixture::started(RegisteredGadgets::default());
    for (inside, folder) in [
        ("config", "Torchsnap's settings folder"),
        ("cache/icons", "Torchsnap's cache folder"),
        ("logs", "Torchsnap's log folder"),
    ] {
        let (_src, archive) = archive_with_manifest(
            "weather",
            "1.0.0",
            &format!(
                "[[permissions.command]]\nbinary = \"/bin/pwd\"\ncwd = \"{}\"\n",
                fixture.root.path().join(inside).display()
            ),
        );

        let id = fixture.submit_and_process(&archive);

        let RequestStateView::Ready { review } = state_of(&fixture.queue, &id) else {
            panic!("expected a ready request");
        };
        let ReviewAction::Reject { detail, .. } = &review.action else {
            panic!("{inside}: expected a rejection, got {:?}", review.action);
        };
        let detail = detail.as_deref().expect("the rejection carries the error");
        assert!(detail.contains(folder), "{detail}");
    }
}

#[test]
fn a_gadget_built_for_another_api_is_rejected_in_the_review_with_the_mismatch() {
    let fixture = Fixture::started(RegisteredGadgets::default());
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "api = \"0.2\"\n");

    let id = fixture.submit_and_process(&archive);

    let RequestStateView::Ready { review } = state_of(&fixture.queue, &id) else {
        panic!("expected a ready request");
    };
    let ReviewAction::Reject { reason, .. } = &review.action else {
        panic!("expected a rejection, got {:?}", review.action);
    };
    assert_eq!(
        reason,
        "Gadget weather was made for an older version of Torchsnap. Install an updated version of the gadget."
    );
}

#[test]
fn a_name_that_looks_like_an_installed_gadget_is_rejected_in_the_review() {
    let fixture = Fixture::started(registered_user("weather", "1.0.0"));
    // The installed gadget is named "Gadget weather"; this one uses a
    // Cyrillic "e" under another id.
    let manifest = r#"
            [gadget]
            id = "shell"
            name = "Gadget w\u0435ather"
            description = "Look-alike"
            version = "1.0.0"
            wasm = "gadget.wasm"
            icon = "heroicons:beaker"
            api = "0.19"
        "#;
    let (_src, archive) = write_archive(manifest, &[("gadget.wasm", b"fake wasm")]);

    let id = fixture.submit_and_process(&archive);

    let RequestStateView::Ready { review } = state_of(&fixture.queue, &id) else {
        panic!("expected a ready request");
    };
    let ReviewAction::Reject { reason, detail } = &review.action else {
        panic!("expected a rejection, got {:?}", review.action);
    };
    assert!(reason.contains("looks like \"Gadget weather\""), "{reason}");
    assert_eq!(detail, &None);
}

#[test]
fn a_gadget_for_another_system_is_rejected_in_the_review() {
    let fixture = Fixture::started(RegisteredGadgets::default());
    // The one system this build does not run on.
    let (other, other_in_words) = if cfg!(target_os = "macos") {
        ("linux", "Linux")
    } else {
        ("macos", "macOS")
    };
    let manifest = format!(
        r#"
            [gadget]
            id = "weather"
            name = "Weather"
            description = "Forecasts"
            version = "1.0.0"
            wasm = "gadget.wasm"
            icon = "heroicons:beaker"
            api = "0.19"
            platforms = ["{other}"]
        "#
    );
    let (_src, archive) = write_archive(&manifest, &[("gadget.wasm", b"fake wasm")]);

    let id = fixture.submit_and_process(&archive);

    let RequestStateView::Ready { review } = state_of(&fixture.queue, &id) else {
        panic!("expected a ready request");
    };
    assert_eq!(
        review.action,
        ReviewAction::Reject {
            reason: format!("This gadget runs on {other_in_words} only."),
            detail: None,
        }
    );
}

#[test]
fn a_command_rule_outside_the_app_data_is_installable() {
    let fixture = Fixture::started(RegisteredGadgets::default());
    let (_src, archive) = archive_with_manifest(
        "weather",
        "1.0.0",
        "[[permissions.command]]\nbinary = \"/bin/pwd\"\ncwd = \"${home}/projects\"\n",
    );

    let id = fixture.submit_and_process(&archive);

    let RequestStateView::Ready { review } = state_of(&fixture.queue, &id) else {
        panic!("expected a ready request");
    };
    assert_eq!(review.action, ReviewAction::Install);
}

#[test]
fn a_broken_archive_fails_with_its_error() {
    let fixture = Fixture::started(RegisteredGadgets::default());
    let (_src, archive) = write_archive_without_manifest(&[("README.md", b"no manifest")]);
    let broken = archive.with_file_name("broken.torchsnap");
    std::fs::rename(&archive, &broken).expect("rename fixture");

    let id = fixture.submit_and_process(&broken);

    let RequestStateView::Failed { message } = state_of(&fixture.queue, &id) else {
        panic!("expected a failed request");
    };
    assert!(message.contains("staged gadget archive"), "{message}");
    assert!(fixture.staged_files().is_empty());
}

#[test]
fn an_archive_without_its_component_fails_with_the_read_error() {
    let fixture = Fixture::started(RegisteredGadgets::default());
    let (_src, archive) = write_archive(
        r#"
            [gadget]
            id = "weather"
            name = "Weather"
            description = "Test gadget"
            version = "1.0.0"
            wasm = "gadget.wasm"
            icon = "heroicons:beaker"
            api = "0.19"
            "#,
        &[],
    );

    let id = fixture.submit_and_process(&archive);

    let RequestStateView::Failed { message } = state_of(&fixture.queue, &id) else {
        panic!("expected a failed request");
    };
    assert!(
        message.contains("read the gadget file `gadget.wasm` from the archive"),
        "{message}"
    );
    assert!(fixture.staged_files().is_empty());
}

#[test]
fn every_state_change_is_announced() {
    let fixture = Fixture::started(RegisteredGadgets::default());
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");

    let id = fixture.submit(&archive);
    assert!(fixture.announced());
    assert_eq!(fixture.queue.subscribe().borrow().len(), 1);
    fixture.queue.process(&id);
    assert!(fixture.announced());
    fixture.queue.confirm(&id).expect("confirm");
    assert!(fixture.announced());
    assert!(fixture.queue.subscribe().borrow().is_empty());

    let other = fixture.submit_and_process(&archive);
    fixture.announced();
    fixture.queue.dismiss(&other).expect("dismiss");
    assert!(fixture.announced());
    assert!(fixture.queue.subscribe().borrow().is_empty());
}

// =========================================================
// Dismissing
// =========================================================

#[test]
fn dismissing_removes_the_request_and_its_staged_copy() {
    let fixture = Fixture::started(RegisteredGadgets::default());
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");
    let id = fixture.submit_and_process(&archive);

    fixture.queue.dismiss(&id).expect("dismiss should succeed");

    assert!(fixture.queue.snapshot().is_empty());
    assert!(fixture.staged_files().is_empty());
}

/// Staging runs outside the queue lock, so a dismiss can land while
/// it is still copying. The copy must not outlive the request.
#[test]
fn a_request_dismissed_during_staging_leaves_no_copy() {
    let fixture = Fixture::started(RegisteredGadgets::default());
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");
    let id = fixture.submit(&archive);

    fixture.queue.dismiss(&id).expect("dismiss should succeed");
    fixture.queue.process(&id);

    assert!(fixture.queue.snapshot().is_empty());
    assert!(fixture.staged_files().is_empty());
}

#[test]
fn dismissing_an_unknown_request_is_an_error() {
    let fixture = Fixture::started(RegisteredGadgets::default());

    assert!(
        fixture
            .queue
            .dismiss(&InstallRequestId::new("01unknown"))
            .is_err()
    );
}

// =========================================================
// Confirming
// =========================================================

#[test]
fn confirming_installs_and_removes_the_request() {
    let fixture = Fixture::started(RegisteredGadgets::default());
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");
    let id = fixture.submit_and_process(&archive);

    let info = fixture.queue.confirm(&id).expect("confirm should succeed");

    assert_eq!(info.id, "weather");
    assert!(
        fixture
            .context
            .installer
            .paths()
            .archive(&gid("weather"))
            .exists()
    );
    assert!(fixture.queue.snapshot().is_empty());
    assert!(fixture.staged_files().is_empty());
}

#[test]
fn a_second_confirm_of_the_same_request_is_rejected() {
    let fixture = Fixture::started(RegisteredGadgets::default());
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");
    let id = fixture.submit_and_process(&archive);
    fixture.queue.confirm(&id).expect("first confirm");

    assert!(fixture.queue.confirm(&id).is_err());
}

#[test]
fn confirming_a_request_that_is_not_ready_is_rejected() {
    let fixture = Fixture::started(RegisteredGadgets::default());
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");
    let staging = fixture.submit(&archive);

    let error = fixture.queue.confirm(&staging).expect_err("still staging");
    assert!(format!("{error:#}").contains("not ready"));

    let (_b, broken) = write_archive_without_manifest(&[("README.md", b"x")]);
    let failed = fixture.submit_and_process(&broken);
    assert!(fixture.queue.confirm(&failed).is_err());
}

#[test]
fn confirming_a_rejected_review_is_refused() {
    let fixture = Fixture::started(RegisteredGadgets::from_entries([(
        gid("weather"),
        Registration::System,
    )]));
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");
    let id = fixture.submit_and_process(&archive);

    assert!(fixture.queue.confirm(&id).is_err());
    assert!(
        !fixture
            .context
            .installer
            .paths()
            .archive(&gid("weather"))
            .exists()
    );
}

/// Two queued files for the same id: after the first one installs,
/// the second one's review ("fresh install") no longer describes
/// what confirming it would do.
#[test]
fn a_decision_that_changed_since_the_review_fails_the_request() {
    let fixture = Fixture::started(RegisteredGadgets::default());
    let (_a, v1) = archive_with_manifest("weather", "1.0.0", "");
    let (_b, v2) = archive_with_manifest("weather", "2.0.0", "");
    let first = fixture.submit_and_process(&v1);
    let second = fixture.submit_and_process(&v2);
    fixture.queue.confirm(&first).expect("first install");

    let error = fixture.queue.confirm(&second).expect_err("stale review");

    assert!(format!("{error:#}").contains("changed since"));
    assert!(matches!(
        state_of(&fixture.queue, &second),
        RequestStateView::Failed { .. }
    ));
    assert!(fixture.staged_files().is_empty());
}

#[test]
fn an_uninstall_after_the_review_fails_the_request() {
    let fixture = Fixture::started(registered_user("weather", "1.0.0"));
    let (_src, v2) = archive_with_manifest("weather", "2.0.0", "");
    let id = fixture.submit_and_process(&v2);
    fixture
        .context
        .installer
        .lock_pending()
        .record_uninstall(&gid("weather"), true);

    let error = fixture.queue.confirm(&id).expect_err("stale review");

    assert!(format!("{error:#}").contains("changed since"));
    assert!(fixture.staged_files().is_empty());
}

#[test]
fn confirming_publishes_the_pending_overview() {
    let fixture = Fixture::started(RegisteredGadgets::default());
    let mut overview = fixture.context.installer.subscribe_pending();
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");
    let id = fixture.submit_and_process(&archive);
    assert!(!overview.has_changed().expect("installer is alive"));

    fixture.queue.confirm(&id).expect("confirm");

    assert_eq!(
        overview.borrow_and_update()["weather"].kind,
        crate::pending::PendingKind::Installed
    );
}

#[test]
fn a_failed_confirm_publishes_no_overview() {
    let fixture = Fixture::started(registered_user("weather", "1.0.0"));
    let (_src, v2) = archive_with_manifest("weather", "2.0.0", "");
    let id = fixture.submit_and_process(&v2);
    fixture
        .context
        .installer
        .lock_pending()
        .record_uninstall(&gid("weather"), true);
    let overview = fixture.context.installer.subscribe_pending();

    fixture.queue.confirm(&id).expect_err("stale review");

    assert!(!overview.has_changed().expect("installer is alive"));
}

// =========================================================
// Console threads
// =========================================================

/// What a record said, the level it had, and the threads and gadget it
/// belonged to.
type Said = (log::Level, String, Vec<String>, Option<String>);

/// The records of the install crate that `body` wrote.
fn said(body: impl FnOnce()) -> Vec<Said> {
    torchsnap_test_support::log_capture::capture(body)
        .into_iter()
        .filter(|record| record.target.starts_with("torchsnap_install"))
        .map(|record| (record.level, record.message, record.threads, record.gadget))
        .collect()
}

fn thread_of(id: &InstallRequestId) -> Vec<String> {
    vec![format!("install:{id}")]
}

#[test]
fn a_queued_request_says_so_in_its_own_thread() {
    let fixture = Fixture::started(RegisteredGadgets::default());
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");

    let mut id = None;
    let records = said(|| id = Some(fixture.submit(&archive)));

    let id = id.expect("the request was queued");
    assert_eq!(
        records,
        [(
            log::Level::Info,
            format!("Queued {} for review", archive.display()),
            thread_of(&id),
            None
        )]
    );
}

#[test]
fn requests_buffered_before_the_start_say_so_when_the_start_queues_them() {
    let fixture = Fixture::new(RegisteredGadgets::default());
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");
    let buffered = said(|| {
        fixture.queue.submit(
            archive.as_os_str(),
            Path::new("/"),
            InstallOrigin::OsOpenFile,
        );
    });
    assert!(buffered.is_empty(), "nothing is queued yet: {buffered:?}");

    let mut ids = Vec::new();
    let records = said(|| ids = fixture.queue.start(fixture.context.clone()));

    assert_eq!(ids.len(), 1);
    assert_eq!(
        records,
        [(
            log::Level::Info,
            format!("Queued {} for review", archive.display()),
            thread_of(&ids[0]),
            None
        )]
    );
}

#[test]
fn an_input_that_is_ignored_has_no_request_and_so_no_thread() {
    let fixture = Fixture::started(RegisteredGadgets::default());

    let records = said(|| {
        fixture.queue.submit(
            OsStr::new("/tmp/notes.txt"),
            Path::new("/"),
            InstallOrigin::SettingsDrop,
        );
    });

    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(records[0].0, log::Level::Warn);
    assert!(records[0].2.is_empty());
}

#[test]
fn a_file_that_is_already_queued_writes_no_second_record() {
    let fixture = Fixture::started(RegisteredGadgets::default());
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");
    fixture.submit(&archive);

    let records = said(|| {
        fixture.queue.submit(
            archive.as_os_str(),
            Path::new("/"),
            InstallOrigin::OsOpenFile,
        );
    });

    assert!(records.is_empty(), "{records:?}");
}

#[test]
fn staging_and_a_passed_review_are_written_in_the_thread_of_the_request() {
    let fixture = Fixture::started(RegisteredGadgets::default());
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");
    let id = fixture.submit(&archive);

    let records = said(|| fixture.queue.process(&id));

    let weather = Some("weather".to_owned());
    assert_eq!(
        records,
        [
            (
                log::Level::Info,
                "Staged the archive of version 1.0.0".to_owned(),
                thread_of(&id),
                weather.clone()
            ),
            (
                log::Level::Info,
                "Accepted the review of version 1.0.0".to_owned(),
                thread_of(&id),
                weather
            ),
        ]
    );
}

#[test]
fn a_refused_review_writes_the_staging_but_no_passed_review() {
    let fixture = Fixture::started(RegisteredGadgets::default());
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "api = \"0.2\"\n");
    let id = fixture.submit(&archive);

    let records = said(|| fixture.queue.process(&id));

    let messages: Vec<_> = records.iter().map(|record| record.1.as_str()).collect();
    assert_eq!(
        messages.iter().filter(|m| m.starts_with("Staged")).count(),
        1,
        "{messages:?}"
    );
    assert!(
        !messages
            .iter()
            .any(|m| m.starts_with("Accepted the review")),
        "{messages:?}"
    );
    assert!(
        records.iter().all(|record| record.2 == thread_of(&id)),
        "every record of the request is in its thread: {records:?}"
    );
    assert!(
        records.iter().any(|record| record.0 == log::Level::Warn
            && record.1.starts_with("Refused the archive: ")
            && record.3.as_deref() == Some("weather")),
        "the mismatch warning is among them: {records:?}"
    );
}

#[test]
fn an_archive_that_cannot_be_staged_warns_in_the_thread_of_the_request() {
    let fixture = Fixture::started(RegisteredGadgets::default());
    let dir = tempfile::tempdir().expect("temp dir");
    let archive = dir.path().join("broken.torchsnap");
    std::fs::write(&archive, b"not a zip").expect("write the file");
    let id = fixture.submit(&archive);

    let records = said(|| fixture.queue.process(&id));

    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(records[0].0, log::Level::Warn);
    assert!(
        records[0].1.starts_with("Could not stage the archive: "),
        "{records:?}"
    );
    assert_eq!(records[0].2, thread_of(&id));
    assert_eq!(records[0].3, None, "no gadget is known yet");
}

#[test]
fn a_confirmed_install_writes_its_result_in_the_thread_of_the_request() {
    let fixture = Fixture::started(RegisteredGadgets::default());
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");
    let id = fixture.submit_and_process(&archive);

    let records = said(|| {
        fixture.queue.confirm(&id).expect("the install succeeds");
    });

    assert_eq!(
        records,
        [(
            log::Level::Info,
            "Installed version 1.0.0, which starts after the next restart".to_owned(),
            thread_of(&id),
            Some("weather".to_owned())
        )]
    );
}

#[test]
fn a_confirm_that_fails_warns_in_the_thread_of_the_request() {
    let fixture = Fixture::started(RegisteredGadgets::default());
    let (_a, v1) = archive_with_manifest("weather", "1.0.0", "");
    let (_b, v2) = archive_with_manifest("weather", "2.0.0", "");
    let first = fixture.submit_and_process(&v1);
    let second = fixture.submit_and_process(&v2);
    fixture.queue.confirm(&first).expect("first install");

    let records = said(|| {
        fixture.queue.confirm(&second).expect_err("stale review");
    });

    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(records[0].0, log::Level::Warn);
    assert!(
        records[0].1.starts_with(
            "Could not install version 2.0.0: the installed state of `weather` changed"
        ),
        "{records:?}"
    );
    assert_eq!(records[0].2, thread_of(&second));
    assert_eq!(records[0].3.as_deref(), Some("weather"));
}
