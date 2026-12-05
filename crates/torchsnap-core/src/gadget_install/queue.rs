// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The install queue: every archive that reaches Torchsnap, from any
//! entry point, waits here for the user's review.
//!
//! A request moves through three states. `Staging` while its archive is
//! copied and parsed, `Ready` with a review to show, or `Failed` with
//! the reason. Confirming a ready request installs it and removes it;
//! dismissing removes it without installing.
//!
//! The queue exists before the app is ready, because macOS can deliver
//! a double-clicked file at any moment. Until `start` hands it the
//! install context it only buffers raw inputs.
//!
//! All methods are synchronous. `submit` and `start` return the ids
//! whose archives still need staging; callers run `process` for them on
//! a blocking worker, so the slow copy never holds the queue lock.
//!
//! Every change is published as a snapshot on a `watch` channel
//! (`subscribe`). A receiver that falls behind sees only the latest
//! snapshot, which is all a window needs to redraw.
//!
//! Lock order: the queue lock, then the `PendingChanges` lock. Only
//! `confirm` takes both; install and uninstall take only the second.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use anyhow::Context;
use serde::Serialize;
use tokio::sync::watch;

use super::decision::{InstallDecision, decide_install, name_problem};
use super::intake::{InstallOrigin, archive_path};
use super::pending::PendingChanges;
use super::provenance::read_provenance;
use super::review::{InstallReview, build_review};
use super::staging::{StagedArchive, StagingArea};
use super::{GadgetInstaller, InstalledGadgetInfo, install_staged};
use crate::paths::{GadgetPaths, PlatformPaths};
use crate::wasm::manifest::Manifest;

pub type RequestId = String;

/// Everything processing and confirming need, handed over by `setup`.
#[derive(Clone)]
pub struct QueueContext {
    pub installer: Arc<GadgetInstaller>,
    pub staging: StagingArea,
    /// The user's home, config and data directories, to resolve the
    /// incoming gadget's command rules as loading would. `None` when
    /// they could not be determined; loading then still checks them.
    pub platform: Option<Arc<PlatformPaths>>,
}

/// [`decide_install`], plus a check of the incoming gadget's command
/// rules against the areas it could write once installed, so a gadget
/// that would fail to load is refused in the review.
fn decide(
    context: &QueueContext,
    pending: &PendingChanges,
    manifest: &Manifest,
) -> InstallDecision {
    let gadget_id = manifest.gadget.id.as_str();
    let decision = decide_install(
        context.installer.registered().get(gadget_id),
        pending.get(gadget_id),
        manifest,
    );
    // The review says what the user can do. The versions are for the
    // gadget's developer.
    if let Err(mismatch) = manifest.check_gadget_api() {
        log::warn!("{gadget_id}: {mismatch}");
    }
    if matches!(decision, InstallDecision::Reject { .. }) {
        return decision;
    }
    if let Some(reason) = name_problem(context.installer.registered(), pending, manifest) {
        return InstallDecision::Reject {
            reason,
            detail: None,
        };
    }
    match command_rule_problem(context, manifest) {
        Some(error) => InstallDecision::Reject {
            reason: "This gadget asks to run programs in a way Torchsnap does not allow."
                .to_string(),
            detail: Some(error),
        },
        None => decision,
    }
}

/// The error that would stop the incoming gadget's command rules from
/// loading, if any.
fn command_rule_problem(context: &QueueContext, manifest: &Manifest) -> Option<String> {
    let platform = context.platform.as_ref()?;
    let rules = manifest
        .permissions
        .as_ref()
        .map(|permissions| &permissions.command)
        .filter(|rules| !rules.is_empty())?;
    let gadget_id = manifest.gadget.id.as_str();
    let paths = GadgetPaths {
        platform: Arc::clone(platform),
        gadget_data: context.installer.paths().home(gadget_id),
        gadget_archive: context.installer.paths().archive(gadget_id),
    };
    crate::caps::check_command_rules(rules, &paths, &paths.gadget_data)
        .err()
        .map(|e| format!("{e:#}"))
}

#[derive(Debug)]
pub enum Submitted {
    /// Added to the queue; its archive still needs `process`.
    Queued(RequestId),
    /// Held until `start`, which queues it.
    Buffered,
    /// Not an archive, or the same file is already queued.
    Ignored,
}

/// What `snapshot` reports for one request.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallRequestView {
    pub id: RequestId,
    pub origin: InstallOrigin,
    pub source_path: String,
    pub state: RequestStateView,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RequestStateView {
    Staging,
    Ready { review: Box<InstallReview> },
    Failed { message: String },
}

/// The part of a decision the user saw in the review. Confirming
/// re-decides and compares against this, so a review that no longer
/// describes what would happen is never acted on.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ReviewedDecision {
    Fresh,
    Replace { previous_version: String },
    Reject,
}

impl From<&InstallDecision> for ReviewedDecision {
    fn from(decision: &InstallDecision) -> Self {
        match decision {
            InstallDecision::Fresh => ReviewedDecision::Fresh,
            InstallDecision::Replace { previous, .. } => ReviewedDecision::Replace {
                previous_version: previous.gadget.version.clone(),
            },
            InstallDecision::Reject { .. } => ReviewedDecision::Reject,
        }
    }
}

struct ReadyRequest {
    staged: StagedArchive,
    review: InstallReview,
    reviewed: ReviewedDecision,
}

enum RequestState {
    Staging,
    Ready(Box<ReadyRequest>),
    Failed(String),
}

struct Request {
    id: RequestId,
    origin: InstallOrigin,
    source_path: PathBuf,
    /// Dedup key: the same file reached through different paths
    /// (symlinks, `..`) is still the same request.
    canonical_path: PathBuf,
    state: RequestState,
}

enum State {
    Buffering(Vec<(PathBuf, InstallOrigin)>),
    Running {
        context: QueueContext,
        requests: Vec<Request>,
    },
}

pub struct InstallQueue {
    state: Mutex<State>,
    snapshots: watch::Sender<Vec<InstallRequestView>>,
}

impl Default for InstallQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl InstallQueue {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(State::Buffering(Vec::new())),
            snapshots: watch::channel(Vec::new()).0,
        }
    }

    /// The queue as it is now and after every change. Staging a request,
    /// finishing its review, confirming and dismissing each publish one
    /// snapshot.
    pub fn subscribe(&self) -> watch::Receiver<Vec<InstallRequestView>> {
        self.snapshots.subscribe()
    }

    /// Publish the current snapshot. Callers have released the queue
    /// lock, which `snapshot` takes again.
    fn announce(&self) {
        self.snapshots.send_replace(self.snapshot());
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .expect("install queue lock is never poisoned")
    }

    /// Accept one raw input from an entry point. Relative paths resolve
    /// against `cwd`.
    pub fn submit(&self, input: &OsStr, cwd: &Path, origin: InstallOrigin) -> Submitted {
        let Some(path) = archive_path(input, cwd) else {
            // The text names no path: it can hold what a person dropped or
            // typed, and a warning reaches the log file.
            log::warn!("ignoring an install input that is not a .torchsnap file");
            return Submitted::Ignored;
        };

        let mut state = self.lock();
        match &mut *state {
            State::Buffering(buffered) => {
                buffered.push((path, origin));
                Submitted::Buffered
            }
            State::Running { requests, .. } => {
                let Some(id) = add_request(requests, path, origin) else {
                    return Submitted::Ignored;
                };
                drop(state);
                self.announce();
                Submitted::Queued(id)
            }
        }
    }

    /// Hand over the install context and queue everything buffered so
    /// far. Returns the ids that need `process`.
    pub fn start(&self, context: QueueContext) -> Vec<RequestId> {
        let mut state = self.lock();
        let buffered = match &mut *state {
            State::Buffering(buffered) => std::mem::take(buffered),
            State::Running { .. } => return Vec::new(),
        };
        let mut requests = Vec::new();
        let ids: Vec<RequestId> = buffered
            .into_iter()
            .filter_map(|(path, origin)| add_request(&mut requests, path, origin))
            .collect();
        *state = State::Running { context, requests };
        drop(state);
        if !ids.is_empty() {
            self.announce();
        }
        ids
    }

    /// Stage the archive of request `id` and build its review. A request
    /// that is gone by the time staging finishes (dismissed meanwhile)
    /// has its copy discarded.
    pub fn process(&self, id: &str) {
        let (context, source_path) = {
            let state = self.lock();
            let State::Running { context, requests } = &*state else {
                return;
            };
            match requests.iter().find(|request| request.id == id) {
                Some(request) if matches!(request.state, RequestState::Staging) => {
                    (context.clone(), request.source_path.clone())
                }
                _ => return,
            }
        };

        let provenance = read_provenance(&source_path);
        let outcome = context.staging.stage(&source_path).map(|staged| {
            let decision = {
                let pending = context.installer.lock_pending();
                decide(&context, &pending, staged.manifest())
            };
            let review = build_review(staged.manifest(), &source_path, provenance, &decision);
            (staged, review, ReviewedDecision::from(&decision))
        });

        let mut state = self.lock();
        let State::Running { requests, .. } = &mut *state else {
            return;
        };
        let Some(request) = requests.iter_mut().find(|request| request.id == id) else {
            if let Ok((staged, _, _)) = outcome {
                staged.discard();
            }
            return;
        };
        request.state = match outcome {
            Ok((staged, review, reviewed)) => RequestState::Ready(Box::new(ReadyRequest {
                staged,
                review,
                reviewed,
            })),
            Err(e) => RequestState::Failed(format!("{e:#}")),
        };
        drop(state);
        self.announce();
    }

    /// Install the archive of a ready request.
    pub fn confirm(&self, id: &str) -> anyhow::Result<InstalledGadgetInfo> {
        let mut state = self.lock();
        let State::Running { context, requests } = &mut *state else {
            anyhow::bail!("unknown install request `{id}`");
        };
        let index = requests
            .iter()
            .position(|request| request.id == id)
            .with_context(|| format!("unknown install request `{id}`"))?;
        let RequestState::Ready(ready) = &requests[index].state else {
            anyhow::bail!("install request `{id}` is not ready to be installed");
        };
        let (staged, reviewed) = (&ready.staged, &ready.reviewed);
        if *reviewed == ReviewedDecision::Reject {
            anyhow::bail!("this gadget cannot be installed; see the review for the reason");
        }

        let mut pending = context.installer.lock_pending();
        let gadget_id = staged.manifest().gadget.id.as_str();
        let current = ReviewedDecision::from(&decide(context, &pending, staged.manifest()));

        let result = if current != *reviewed {
            Err(anyhow::anyhow!(
                "the installed state of `{gadget_id}` changed since this review; open the file again to review it anew"
            ))
        } else {
            install_staged(
                context.installer.paths(),
                context.installer.registered(),
                &mut pending,
                staged,
            )
        };
        if result.is_ok() {
            context.installer.publish(&pending);
        }
        drop(pending);

        match &result {
            Ok(_) => {
                let request = requests.remove(index);
                if let RequestState::Ready(ready) = request.state {
                    ready.staged.discard();
                }
            }
            Err(e) => {
                let failed = std::mem::replace(
                    &mut requests[index].state,
                    RequestState::Failed(format!("{e:#}")),
                );
                if let RequestState::Ready(ready) = failed {
                    ready.staged.discard();
                }
            }
        }
        drop(state);
        self.announce();
        result
    }

    /// Drop a request without installing it.
    pub fn dismiss(&self, id: &str) -> anyhow::Result<()> {
        let mut state = self.lock();
        let State::Running { requests, .. } = &mut *state else {
            anyhow::bail!("unknown install request `{id}`");
        };
        let index = requests
            .iter()
            .position(|request| request.id == id)
            .with_context(|| format!("unknown install request `{id}`"))?;
        let request = requests.remove(index);
        if let RequestState::Ready(ready) = request.state {
            ready.staged.discard();
        }
        drop(state);
        self.announce();
        Ok(())
    }

    /// Every request, in arrival order. Empty until `start`.
    pub fn snapshot(&self) -> Vec<InstallRequestView> {
        let state = self.lock();
        let State::Running { requests, .. } = &*state else {
            return Vec::new();
        };
        requests
            .iter()
            .map(|request| InstallRequestView {
                id: request.id.clone(),
                origin: request.origin,
                source_path: request.source_path.display().to_string(),
                state: match &request.state {
                    RequestState::Staging => RequestStateView::Staging,
                    RequestState::Ready(ready) => RequestStateView::Ready {
                        review: Box::new(ready.review.clone()),
                    },
                    RequestState::Failed(message) => RequestStateView::Failed {
                        message: message.clone(),
                    },
                },
            })
            .collect()
    }
}

/// Queue `path` unless the same file is already waiting.
fn add_request(
    requests: &mut Vec<Request>,
    path: PathBuf,
    origin: InstallOrigin,
) -> Option<RequestId> {
    let canonical_path = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
    if requests
        .iter()
        .any(|request| request.canonical_path == canonical_path)
    {
        return None;
    }
    let id = ulid::Ulid::generate().to_string().to_lowercase();
    requests.push(Request {
        id: id.clone(),
        origin,
        source_path: path,
        canonical_path,
        state: RequestState::Staging,
    });
    Some(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gadget_install::intake::InstallOrigin;
    use crate::gadget_install::paths::InstallPaths;
    use crate::gadget_install::registered::{RegisteredGadgets, Registration};
    use crate::gadget_install::review::ReviewAction;
    use crate::gadget_install::staging::StagingArea;
    use crate::wasm::manifest::test_helpers::{
        archive_with_manifest, write_archive, write_archive_without_manifest,
    };
    use crate::wasm::source::{ArchiveSource, GadgetSource};
    use std::ffi::OsStr;
    use std::path::{Path, PathBuf};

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
                    InstallPaths::new(&root.path().join("data")),
                    registered,
                ),
                staging: StagingArea::new(root.path().join("staging")),
                platform: Some(Arc::new(crate::paths::PlatformPaths {
                    home: root.path().join("home"),
                    xdg_config: root.path().join("config"),
                    xdg_data: root.path().join("xdg-data"),
                })),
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

        fn submit(&self, path: &Path) -> RequestId {
            match self.queue.submit(
                path.as_os_str(),
                Path::new("/"),
                InstallOrigin::SettingsPicker,
            ) {
                Submitted::Queued(id) => id,
                other => panic!("expected a queued request, got {other:?}"),
            }
        }

        fn submit_and_process(&self, path: &Path) -> RequestId {
            let id = self.submit(path);
            self.queue.process(&id);
            id
        }
    }

    fn state_of(queue: &InstallQueue, id: &str) -> RequestStateView {
        queue
            .snapshot()
            .into_iter()
            .find(|request| request.id == id)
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
            id.to_string(),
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
        crate::log_capture::install();
        let fixture = Fixture::started(RegisteredGadgets::default());

        let submitted = fixture.queue.submit(
            OsStr::new("/tmp/SECRET-notes.txt"),
            Path::new("/"),
            InstallOrigin::SettingsDrop,
        );

        assert!(matches!(submitted, Submitted::Ignored));
        let records = crate::log_capture::records_of(std::thread::current().id());
        let ours: Vec<_> = records
            .iter()
            .filter(|record| record.target.ends_with("gadget_install::queue"))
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
        let (_b, second) = archive_with_manifest("calendar", "1.0.0", "");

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

        assert!(fixture.queue.dismiss("01unknown").is_err());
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
                .archive("weather")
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
            "weather".to_string(),
            Registration::Builtin,
        )]));
        let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");
        let id = fixture.submit_and_process(&archive);

        assert!(fixture.queue.confirm(&id).is_err());
        assert!(
            !fixture
                .context
                .installer
                .paths()
                .archive("weather")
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
            .record_uninstall("weather", true);

        let error = fixture.queue.confirm(&id).expect_err("stale review");

        assert!(format!("{error:#}").contains("changed since"));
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
            crate::gadget_install::pending::PendingKind::Installed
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
            .record_uninstall("weather", true);
        let overview = fixture.context.installer.subscribe_pending();

        fixture.queue.confirm(&id).expect_err("stale review");

        assert!(!overview.has_changed().expect("installer is alive"));
    }
}
