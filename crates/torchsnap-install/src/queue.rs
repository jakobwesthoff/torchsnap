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
use tokio::sync::watch;

use super::decision::{InstallDecision, decide_install, name_problem, platform_problem};
use super::intake::{InstallOrigin, archive_path};
use super::pending::PendingChanges;
use super::provenance::ProvenanceSource;
use super::review::{InstallReview, build_review};
use super::staging::{StagedArchive, StagingArea};
use super::{GadgetInstaller, InstalledGadgetInfo, install_staged};
use torchsnap_base::app_dirs::OwnDir;
use torchsnap_base::paths::{GadgetPaths, PlatformPaths};
use torchsnap_gadget_manifest::{GadgetPlatform, Manifest};

/// Names one request of the install queue, from its submission until it is
/// confirmed or dismissed.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct InstallRequestId(String);

impl InstallRequestId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl PartialEq<str> for InstallRequestId {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for InstallRequestId {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

impl std::fmt::Display for InstallRequestId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl InstallRequestId {
    /// The console thread of the request, `install:<id>`. Every record of
    /// the request carries it, from the queueing to the result.
    fn thread(&self) -> String {
        format!("install:{}", self.0)
    }
}

/// Everything processing and confirming need, handed over by `setup`.
#[derive(Clone)]
pub struct QueueContext {
    pub installer: Arc<GadgetInstaller>,
    pub staging: StagingArea,
    /// The user's home, config and data directories, to resolve the
    /// incoming gadget's command rules as loading would. `None` when
    /// they could not be determined; loading then still checks them.
    pub platform: Option<Arc<PlatformPaths>>,
    /// Torchsnap's own directories ([`AppDirs::own_dirs`]), which the
    /// incoming gadget's command rules may not point into.
    ///
    /// [`AppDirs::own_dirs`]: torchsnap_base::app_dirs::AppDirs::own_dirs
    pub own_dirs: Vec<OwnDir>,
    /// Where a picked archive was downloaded from, for its review.
    pub provenance: Arc<dyn ProvenanceSource>,
}

/// [`decide_install`], plus a check of the incoming gadget's command
/// rules against the areas it could write once installed, so a gadget
/// that would fail to load is refused in the review.
fn decide(
    context: &QueueContext,
    pending: &PendingChanges,
    manifest: &Manifest,
    request: &InstallRequestId,
) -> InstallDecision {
    let gadget_id = &manifest.gadget.id;
    let decision = decide_install(
        context.installer.registered().get(gadget_id),
        pending.get(gadget_id),
        manifest,
        context.installer.registered().bundled_ids(),
    );
    // The review says what the user can do. The versions are for the
    // gadget's developer.
    if let Err(mismatch) = manifest.check_gadget_api() {
        log::warn!(thread = request.thread().as_str(); "{gadget_id}: {mismatch}");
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
    if let Some(reason) = platform_problem(manifest, GadgetPlatform::current()) {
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
    let gadget_id = &manifest.gadget.id;
    let paths = GadgetPaths {
        platform: Arc::clone(platform),
        gadget_data: context.installer.paths().home(gadget_id),
        gadget_archive: context.installer.paths().archive(gadget_id),
    };
    torchsnap_gadget_services::caps::check_command_rules(rules, &paths, &context.own_dirs)
        .err()
        .map(|e| format!("{e:#}"))
}

#[derive(Debug)]
pub enum Submitted {
    /// Added to the queue; its archive still needs `process`.
    Queued(InstallRequestId),
    /// Held until `start`, which queues it.
    Buffered,
    /// Not an archive, or the same file is already queued.
    Ignored,
}

/// What `snapshot` reports for one request.
#[derive(Debug, Clone, PartialEq)]
pub struct InstallRequestView {
    pub id: InstallRequestId,
    pub origin: InstallOrigin,
    pub source_path: String,
    pub state: RequestStateView,
}

#[derive(Debug, Clone, PartialEq)]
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
    id: InstallRequestId,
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
    pub fn start(&self, context: QueueContext) -> Vec<InstallRequestId> {
        let mut state = self.lock();
        let buffered = match &mut *state {
            State::Buffering(buffered) => std::mem::take(buffered),
            State::Running { .. } => return Vec::new(),
        };
        let mut requests = Vec::new();
        let ids: Vec<InstallRequestId> = buffered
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
    pub fn process(&self, id: &InstallRequestId) {
        let (context, source_path) = {
            let state = self.lock();
            let State::Running { context, requests } = &*state else {
                return;
            };
            match requests.iter().find(|request| request.id == *id) {
                Some(request) if matches!(request.state, RequestState::Staging) => {
                    (context.clone(), request.source_path.clone())
                }
                _ => return,
            }
        };

        let provenance = context.provenance.provenance(&source_path);
        let outcome = context.staging.stage(&source_path).map(|staged| {
            let gadget = &staged.manifest().gadget;
            log::info!(
                thread = id.thread().as_str(), gadget = gadget.id.as_str();
                "staged the archive of {} {}", gadget.id, gadget.version
            );
            let decision = {
                let pending = context.installer.lock_pending();
                decide(&context, &pending, staged.manifest(), id)
            };
            // A refusal shows its reason in the review itself, and that
            // review has not passed.
            if !matches!(decision, InstallDecision::Reject { .. }) {
                log::info!(
                    thread = id.thread().as_str(), gadget = gadget.id.as_str();
                    "the review of {} {} passed", gadget.id, gadget.version
                );
            }
            let review = build_review(staged.manifest(), &source_path, provenance, &decision);
            (staged, review, ReviewedDecision::from(&decision))
        });

        let mut state = self.lock();
        let State::Running { requests, .. } = &mut *state else {
            return;
        };
        let Some(request) = requests.iter_mut().find(|request| request.id == *id) else {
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
            Err(e) => {
                log::warn!(
                    thread = id.thread().as_str();
                    "staging the archive failed: {e:#}"
                );
                RequestState::Failed(format!("{e:#}"))
            }
        };
        drop(state);
        self.announce();
    }

    /// Install the archive of a ready request.
    pub fn confirm(&self, id: &InstallRequestId) -> anyhow::Result<InstalledGadgetInfo> {
        let mut state = self.lock();
        let State::Running { context, requests } = &mut *state else {
            anyhow::bail!("unknown install request `{id}`");
        };
        let index = requests
            .iter()
            .position(|request| request.id == *id)
            .with_context(|| format!("unknown install request `{id}`"))?;
        let RequestState::Ready(ready) = &requests[index].state else {
            anyhow::bail!("install request `{id}` is not ready to be installed");
        };
        let (staged, reviewed) = (&ready.staged, &ready.reviewed);
        if *reviewed == ReviewedDecision::Reject {
            anyhow::bail!("this gadget cannot be installed; see the review for the reason");
        }

        let mut pending = context.installer.lock_pending();
        let gadget_id = &staged.manifest().gadget.id;
        let current = ReviewedDecision::from(&decide(context, &pending, staged.manifest(), id));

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
        if let Ok(installed) = &result {
            context.installer.publish(&pending);
            log::info!(
                thread = id.thread().as_str(), gadget = installed.id.as_str();
                "installed {} {}, which starts after the next restart",
                installed.id, installed.version
            );
        }
        drop(pending);

        if let Err(e) = &result {
            let gadget = &staged.manifest().gadget;
            log::warn!(
                thread = id.thread().as_str(), gadget = gadget.id.as_str();
                "installing {} {} failed: {e:#}", gadget.id, gadget.version
            );
        }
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
    pub fn dismiss(&self, id: &InstallRequestId) -> anyhow::Result<()> {
        let mut state = self.lock();
        let State::Running { requests, .. } = &mut *state else {
            anyhow::bail!("unknown install request `{id}`");
        };
        let index = requests
            .iter()
            .position(|request| request.id == *id)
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
) -> Option<InstallRequestId> {
    let canonical_path = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
    if requests
        .iter()
        .any(|request| request.canonical_path == canonical_path)
    {
        return None;
    }
    let id = InstallRequestId::new(ulid::Ulid::generate().to_string().to_lowercase());
    log::info!(thread = id.thread().as_str(); "queued {} for review", path.display());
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
#[path = "queue_tests.rs"]
mod tests;
