// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One module per host service, with the functions of the generated
//! import module answered from the state of this thread. The SDK
//! re-exports these in place of the generated imports while the
//! `testing` feature is on, so gadget code calls the same paths.
//!
//! Each module re-exports the generated types of its service and
//! defines the functions on top. A local definition shadows the glob
//! re-export, so the generated functions, which panic on a non-wasm
//! target, are never reachable through these modules.

use std::collections::HashMap;
use std::path::Path;

use globset::GlobBuilder;
use torchsnap_gadget_manifest::vars::PathResolver;

use super::state::{self, Opened, Permissions};
use super::{RequestKind, not_faked};
use crate::torchsnap::host::requests::StartError;

// =========================================================
// Permissions
// =========================================================
//
// The host refuses to load a gadget that imports a service its manifest
// does not grant, and limits each granted service to what the grant
// lists. A test cannot see an import, so a call to an ungranted service
// is answered with its refusal instead. A thread that loaded no
// manifest has no grants to hold the calls against: nothing is limited.

/// Fails the test the way the host fails a gadget it refuses at load: it
/// imports `interface` and the manifest has nothing for it. A gadget that
/// the host refused never runs, so there is no error for it to handle.
fn refused_at_load(interface: &str, missing: &str) -> ! {
    panic!(
        "the host refuses this gadget at load: it imports `{interface}` and its manifest has no {missing}"
    )
}

/// The refusal the test asked for the next start of `kind`, if any.
fn injected_refusal(kind: RequestKind) -> Result<(), StartError> {
    let refusal = state::with(|s| {
        let at = s.refusals.iter().position(|(held, _)| *held == kind)?;
        Some(s.refusals.remove(at).1)
    });
    refusal.map_or(Ok(()), Err)
}

/// The host's rule for the domain of a fetch or a lookup: a bare host name
/// of at most 253 bytes, without a scheme, path, port, whitespace, NUL or a
/// dot at either end. The text is the host's.
fn domain_refusal(domain: &str) -> Option<String> {
    if domain.is_empty() {
        return Some("empty".to_owned());
    }
    if domain.len() > 253 {
        return Some(format!("exceeds 253 bytes ({} given)", domain.len()));
    }
    let malformed = domain.contains("://")
        || domain.contains(['/', ':', ' ', '\t', '\n', '\0'])
        || domain.starts_with('.')
        || domain.ends_with('.');
    malformed.then(|| domain.to_owned())
}

/// What a service says when the manifest does not declare it.
fn not_declared(grant: &str) -> String {
    format!("gadget manifest does not declare permissions.{grant}")
}

/// What a boolean grant says when the manifest does not declare it.
fn not_enabled(grant: &str) -> String {
    format!("gadget manifest does not declare permissions.{grant} = true")
}

/// The value `read` makes of the loaded permissions, or `None` when the
/// thread has no manifest and so no limits.
fn limited<R>(read: impl FnOnce(&Permissions) -> R) -> Option<R> {
    state::with(|s| s.permissions.as_ref().map(read))
}

/// The path variables a test set, as the manifest's own resolver sees
/// them. Substituting through it keeps a template's result and its errors
/// the host's.
struct Variables<'a>(&'a HashMap<String, String>);

impl PathResolver for Variables<'_> {
    fn is_recognized(&self, name: &str) -> bool {
        self.0.contains_key(name)
    }

    fn resolve(&self, name: &str) -> Option<&Path> {
        self.0.get(name).map(|value| Path::new(value.as_str()))
    }
}

/// Replace each `${name}` of `template` with the value in `variables`.
fn substitute(
    template: &str,
    variables: &HashMap<String, String>,
) -> Result<String, crate::torchsnap::host::path_resolver::ResolveError> {
    use crate::torchsnap::host::path_resolver::ResolveError;
    use torchsnap_gadget_manifest::vars::ResolveError as Refusal;
    Variables(variables)
        .substitute_variables(template)
        .map_err(|refusal| match refusal {
            Refusal::UnknownVariable(name) => ResolveError::UnknownVariable(name),
            Refusal::Unterminated(rest) => ResolveError::Unterminated(rest),
        })
}

/// Whether `pattern` covers `path`, matched as the host matches the
/// patterns of `[permissions.filesystem]`: `*` stays within one path
/// segment, `**` crosses segments, and a backslash is an ordinary
/// character. A pattern that is no glob matches nothing.
fn glob_matches(pattern: &str, path: &str) -> bool {
    GlobBuilder::new(pattern)
        .literal_separator(true)
        .backslash_escape(false)
        .build()
        .is_ok_and(|glob| glob.compile_matcher().is_match(path))
}

/// The `catalog` import of the gadget package: the tree is kept as the
/// host lifts it.
/// What the monotonic clock reads: the test's clock of `elapse` plus what
/// the test added. A step makes each reading move the clock on, so a
/// piece of work that reads it in a loop appears to take time.
pub fn monotonic_reading() -> std::time::Duration {
    state::with(|s| {
        let now =
            std::time::Duration::from_millis(s.requests.clock_ms) + s.requests.monotonic_extra;
        s.requests.monotonic_extra += s.requests.monotonic_step;
        now
    })
}

pub mod catalog {
    use super::state;
    use crate::torchsnap::gadget::catalog::PublishOutcome;

    /// Keeps the tree and answers as the host does: a tree it refuses is
    /// not accepted.
    pub fn publish(entries: &str) -> PublishOutcome {
        use torchsnap_gadget_ui_host::model::{Caps, validate_catalog};
        let tree = crate::tree::from_wit(entries);
        let outcome = match validate_catalog(&tree, &Caps::CATALOG) {
            Ok(_) => PublishOutcome {
                accepted: true,
                reason: None,
            },
            Err(refusal) => PublishOutcome {
                accepted: false,
                reason: Some(refusal.to_string()),
            },
        };
        state::with(|s| s.published.push(tree));
        outcome
    }
}

pub mod ui_host {
    use super::state;

    pub fn notify(session: Option<u64>, message: &str) {
        state::with(|s| s.notified.push((session, message.to_owned())));
    }
}

pub mod logging {
    pub use crate::torchsnap::host::logging::*;

    use super::state::{self, LogRecord};

    pub fn enabled(level: Level) -> bool {
        let level = crate::logging::Level::from(level);
        state::with(|s| s.min_level.is_some_and(|min| level as u8 >= min as u8))
    }

    pub fn log(level: Level, message: &str, fields: &[Field], duration: Option<u64>) {
        state::with(|s| {
            s.logs.push(LogRecord {
                level: level.into(),
                message: message.to_owned(),
                fields: fields.iter().cloned().map(Into::into).collect(),
                duration,
            });
        });
    }
}

pub mod clipboard {
    pub use crate::torchsnap::host::clipboard::*;

    use super::not_faked;
    use super::state::{self, ClipboardWrite};
    use torchsnap_gadget_ui::clipboard as shared;

    /// The fake's [`WriteItem`], which borrows the fake's blob.
    pub struct WriteItem<'a> {
        pub format: ClipFormat,
        pub content: &'a super::blobs::Blob,
    }

    pub fn write(contents: &[WriteItem<'_>], marks: WriteMarks) -> Result<(), ClipboardError> {
        state::with(|s| {
            if s.permissions.as_ref().is_some_and(|p| !p.clipboard) {
                return Err(ClipboardError::Other(super::not_enabled("clipboard")));
            }
            if s.clipboard_fails {
                return Err(ClipboardError::Other(not_faked(
                    "clipboard.write (the test switched it to fail)",
                )));
            }
            Ok(())
        })?;
        // A stored blob asks the fake's state when it is read, so the state
        // can't be borrowed here.
        let contents = read_copy(contents)?;
        state::with(|s| {
            s.clipboard.push(ClipboardWrite {
                contents,
                marks: marks.into(),
            });
        });
        Ok(())
    }

    /// The content of a write, unless the host would refuse it.
    fn read_copy(
        items: &[WriteItem<'_>],
    ) -> Result<Vec<(shared::ClipFormat, Vec<u8>)>, ClipboardError> {
        let refused = |error: shared::ContentError| ClipboardError::Other(error.to_string());
        let sizes: Vec<_> = items
            .iter()
            .map(|item| (item.format.clone().into(), item.content.size_bytes()))
            .collect();
        shared::check_list(&sizes).map_err(refused)?;
        items
            .iter()
            .map(|item| {
                let format = item.format.clone().into();
                let bytes = whole(item.content)?;
                shared::check(&format, &bytes).map_err(refused)?;
                Ok((format, bytes))
            })
            .collect()
    }

    fn whole(blob: &super::blobs::Blob) -> Result<Vec<u8>, ClipboardError> {
        let piece = torchsnap_gadget_ui::limits::MAX_READ_BYTES as u32;
        let mut bytes = Vec::new();
        while (bytes.len() as u64) < blob.size_bytes() {
            let read = blob.read_at(bytes.len() as u64, piece).map_err(|error| {
                ClipboardError::Other(crate::blobs::BlobError::from(error).to_string())
            })?;
            // Asking again would not end. The host's text for it.
            if read.is_empty() {
                return Err(ClipboardError::Other(
                    "the content ends before its size".into(),
                ));
            }
            bytes.extend(read);
        }
        Ok(bytes)
    }
}

pub mod settings {

    use super::state;

    pub fn get(key: &str) -> Option<String> {
        state::with(|s| s.settings.get(key).cloned())
    }
}

pub mod frecency {
    pub use crate::torchsnap::host::frecency::*;

    use super::state;

    pub fn is_enabled() -> bool {
        state::with(|s| s.frecency_enabled)
    }

    /// The test files each item under the id the host's store keeps it
    /// under: the key of a result-list item as it is, the key of a view
    /// item as `view:<view>:<key>`. `view` picks one group, matched byte
    /// for byte, and each item comes back by its key.
    pub fn top_items(view: Option<&str>, limit: u32) -> Vec<FrecencyItem> {
        let prefix = view.map(|name| format!("view:{name}:"));
        state::with(|s| {
            // The host lists the best scores first and leaves out an item
            // whose score has decayed to zero.
            let mut items: Vec<FrecencyItem> = s
                .frecency_items
                .iter()
                .filter(|item| item.score > 0)
                .filter_map(|item| {
                    let key = match &prefix {
                        Some(prefix) => item.key.strip_prefix(prefix.as_str())?,
                        None if item.key.starts_with("view:") => return None,
                        None => item.key.as_str(),
                    };
                    Some(FrecencyItem {
                        key: key.to_owned(),
                        ..item.clone()
                    })
                })
                .collect();
            items.sort_by_key(|item| std::cmp::Reverse(item.score));
            items.truncate(limit as usize);
            items
        })
    }
}

pub mod app_commands {
    pub use crate::torchsnap::host::app_commands::*;

    use torchsnap_gadget_manifest::permissions::AppCommand;

    use super::super::state::AppCommandCall;
    use super::{not_declared, state};

    /// The host's checks of a call: the manifest names some command, and
    /// this one among them.
    fn run(command: AppCommand, call: AppCommandCall) -> Result<(), AppCommandError> {
        if let Some(granted) = super::limited(|p| p.app_commands.clone()) {
            if granted.is_empty() {
                return Err(AppCommandError::Denied(not_declared("app-commands")));
            }
            if !granted.contains(&command) {
                return Err(AppCommandError::Denied(format!(
                    "{} not granted",
                    command.name()
                )));
            }
        }
        state::with(|s| {
            if s.app_commands_fail {
                return Err(AppCommandError::Other(
                    "the test switched the app commands to fail".to_owned(),
                ));
            }
            s.app_commands.push(call);
            Ok(())
        })
    }

    pub fn quit() -> Result<(), AppCommandError> {
        run(AppCommand::Quit, AppCommandCall::Quit)
    }

    pub fn open_settings() -> Result<(), AppCommandError> {
        run(AppCommand::OpenSettings, AppCommandCall::OpenSettings)
    }

    pub fn check_for_updates() -> Result<(), AppCommandError> {
        run(AppCommand::CheckForUpdates, AppCommandCall::CheckForUpdates)
    }

    pub fn open_developer_tools() -> Result<(), AppCommandError> {
        run(
            AppCommand::OpenDeveloperTools,
            AppCommandCall::OpenDeveloperTools,
        )
    }
}

pub mod opener {
    pub use crate::torchsnap::host::opener::*;

    use super::{Opened, not_declared, state};

    /// The host's checks of a call: the grant is declared, and the call
    /// is inside it. `check` sees the grant of the manifest.
    fn permitted(
        check: impl FnOnce(&super::super::state::OpenerGrant) -> Result<(), OpenerError>,
    ) -> Result<(), OpenerError> {
        match super::limited(|p| p.opener.clone()) {
            None => Ok(()),
            Some(None) => Err(OpenerError::Denied(not_declared("opener"))),
            Some(Some(grant)) => check(&grant),
        }
    }

    /// A path call needs an absolute path: a relative one means another
    /// file to every process that resolves it.
    fn absolute(path: &str) -> Result<(), OpenerError> {
        if std::path::Path::new(path).is_absolute() {
            Ok(())
        } else {
            Err(OpenerError::InvalidPath("relative path".to_owned()))
        }
    }

    fn record(call: Opened) -> Result<(), OpenerError> {
        state::with(|s| {
            if s.opener_fails {
                return Err(OpenerError::Other(
                    "the test switched the opener to fail".to_owned(),
                ));
            }
            s.opened.push(call);
            Ok(())
        })
    }

    pub fn open_url(url: &str) -> Result<(), OpenerError> {
        permitted(|grant| {
            let parsed =
                url::Url::parse(url).map_err(|_| OpenerError::InvalidUrl(url.to_owned()))?;
            let scheme = parsed.scheme();
            if grant
                .schemes
                .iter()
                .any(|allowed| allowed.eq_ignore_ascii_case(scheme))
            {
                Ok(())
            } else {
                Err(OpenerError::Denied(format!(
                    "scheme not permitted: {scheme}"
                )))
            }
        })?;
        record(Opened::Url(url.to_owned()))
    }

    pub fn open_path(path: &str) -> Result<(), OpenerError> {
        permitted(|grant| {
            if !grant.open_path {
                return Err(OpenerError::Denied("open-path not granted".to_owned()));
            }
            absolute(path)
        })?;
        record(Opened::Path(path.to_owned()))
    }

    pub fn reveal_path(path: &str) -> Result<(), OpenerError> {
        permitted(|grant| {
            if !grant.reveal_path {
                return Err(OpenerError::Denied("reveal-path not granted".to_owned()));
            }
            absolute(path)
        })?;
        record(Opened::Reveal(path.to_owned()))
    }
}

pub mod http {
    pub use crate::torchsnap::host::http::*;

    use crate::torchsnap::host::requests::{RequestId, StartError};

    use super::super::state::{Held, StartedRequest};
    use super::{RequestKind, requests, state};

    /// The host's origin check: a request goes out only to an origin of
    /// `[permissions.http] origins`, or to any with `*`. A refusal carries
    /// the text of `start` in `runtime/host/http.rs` of
    /// `torchsnap-gadget-runtime`.
    pub(super) fn permitted(url: &str) -> Result<(), StartError> {
        let origins = match super::limited(|p| p.http.clone()) {
            None => return Ok(()),
            Some(None) => super::refused_at_load("http", "`[permissions.http]` origins"),
            Some(Some(origins)) => origins,
        };
        if origins.iter().any(|origin| origin == "*") {
            return Ok(());
        }
        let parsed = url::Url::parse(url).map_err(|source| {
            StartError::InvalidArgument(format!("could not parse URL: {source}"))
        })?;
        let origin = parsed.origin().ascii_serialization();
        if origins.contains(&origin) {
            Ok(())
        } else {
            Err(StartError::Denied(origin))
        }
    }

    /// Start `request`, as the host does when the manifest allows it.
    pub fn start(request: &HttpRequest) -> Result<RequestId, StartError> {
        if super::limited(|p| p.http.is_none()) == Some(true) {
            super::refused_at_load("http", "`[permissions.http]` origins");
        }
        super::injected_refusal(RequestKind::Http)?;
        permitted(&request.url)?;
        state::with(|s| s.http_requests.push(request.clone().into()));
        Ok(requests::mint(StartedRequest::Http(request.clone().into())))
    }

    /// `response` when its body fits the limit of the request `id`
    /// started with, else the error the host gives for a body over the
    /// limit. The host takes the request's own `max_body_bytes` up to its
    /// cap; a request the test never started gets the cap.
    pub(in crate::testing) fn within_body_limit(
        id: RequestId,
        response: HttpResponse,
    ) -> Result<HttpResponse, HttpError> {
        let cap = torchsnap_gadget_ui::limits::MAX_HTTP_BODY_BYTES;
        let asked = state::with(|s| {
            s.requests
                .started
                .iter()
                .find_map(|(started, request)| match request {
                    StartedRequest::Http(request) if *started == id => request.max_body_bytes,
                    _ => None,
                })
        });
        let limit = asked.map_or(cap, |asked| asked.min(cap));
        let length = response.body.len() as u64;
        if length > limit {
            return Err(HttpError::Other(format!(
                "response Content-Length ({length} bytes) exceeds max size limit ({limit} bytes)"
            )));
        }
        Ok(response)
    }

    pub fn take(request: RequestId) -> Option<Result<HttpResponse, HttpError>> {
        state::with(|s| match s.requests.held.get(&request) {
            Some(Held::Http(_)) => match s.requests.held.remove(&request) {
                Some(Held::Http(outcome)) => Some(outcome),
                _ => None,
            },
            _ => None,
        })
    }
}

pub mod system_actions {
    pub use crate::torchsnap::host::system_actions::*;

    use crate::system_actions::SystemActionError as SdkError;
    use crate::torchsnap::host::requests::{RequestId, StartError};

    use super::super::state::{Held, StartedRequest};
    use super::{RequestKind, not_declared, requests, state};

    pub fn available() -> Vec<SystemAction> {
        state::with(|s| s.system_actions.iter().copied().map(Into::into).collect())
    }

    /// The host's checks of a start: the manifest names some action, this
    /// one among them, and the computer offers it.
    pub fn start(action: SystemAction) -> Result<RequestId, StartError> {
        let action = crate::system_actions::SystemAction::from(action);
        if let Some(granted) = super::limited(|p| p.system_actions.clone()) {
            if granted.is_empty() {
                return Err(StartError::Denied(not_declared("system-actions")));
            }
            if !granted
                .iter()
                .any(|granted| granted.name() == action.name())
            {
                return Err(StartError::Denied(format!("{} not granted", action.name())));
            }
        }
        if !state::with(|s| s.system_actions.contains(&action)) {
            return Err(StartError::Other(format!(
                "this computer does not offer {}",
                action.name()
            )));
        }
        super::injected_refusal(RequestKind::SystemAction)?;
        Ok(requests::mint(StartedRequest::SystemAction(action)))
    }

    pub fn take(request: RequestId) -> Option<Result<(), SystemActionError>> {
        state::with(|s| match s.requests.held.get(&request) {
            Some(Held::SystemAction(_)) => match s.requests.held.remove(&request) {
                Some(Held::SystemAction(outcome)) => Some(outcome.map_err(SdkError::into)),
                _ => None,
            },
            _ => None,
        })
    }
}

pub mod clipboard_watch {
    use std::rc::Rc;

    use super::state::{self, ClipboardCopy, WaitingCopy};
    use crate::torchsnap::host::clipboard_types::ClipFormat as WireFormat;
    use torchsnap_gadget_ui::clipboard::{ClipFormat, check, encode_paths};

    /// The fake's side of a change's item, which holds the fake's blob.
    pub struct ClipItem {
        pub format: WireFormat,
        pub content: super::blobs::Blob,
    }

    pub struct ClipboardChange {
        pub contents: Vec<ClipItem>,
        pub transient: bool,
        pub auto_generated: bool,
        pub source_app: Option<String>,
    }

    pub fn take_change() -> Option<ClipboardChange> {
        if super::limited(|p| !p.clipboard_watch) == Some(true) {
            super::refused_at_load("clipboard-watch", "`clipboard-watch = true` permission");
        }
        let copy = state::with(|s| s.copies.take(&()))?;
        Some(ClipboardChange {
            contents: copy
                .contents
                .iter()
                .map(|(format, bytes)| ClipItem {
                    format: format.clone().into(),
                    content: super::blobs::Blob::new(bytes),
                })
                .collect(),
            transient: copy.transient,
            auto_generated: copy.auto_generated,
            source_app: copy.source_app.clone(),
        })
    }

    /// Queues what the user copied, by the host's rules, and answers with the
    /// number of the copy. `None` when the gadget is not told of it.
    pub(in crate::testing) fn arrive(copy: ClipboardCopy) -> Option<u64> {
        if copy.own_write || copy.concealed {
            return None;
        }
        // The order the system's clipboard is read in.
        let text = |format, text: Option<String>| text.map(|text| (format, text.into_bytes()));
        let files = (!copy.files.is_empty()).then(|| {
            let paths: Vec<&str> = copy.files.iter().map(String::as_str).collect();
            (ClipFormat::Files, encode_paths(&paths))
        });
        let mut contents: Vec<(ClipFormat, Vec<u8>)> = [
            text(ClipFormat::Text, copy.text),
            files,
            text(ClipFormat::Html, copy.html),
            text(ClipFormat::Rtf, copy.rtf),
            copy.image
                .map(|(format, bytes)| (ClipFormat::Image(format), bytes)),
        ]
        .into_iter()
        .flatten()
        .collect();
        for (format, bytes) in &contents {
            if let Err(error) = check(format, bytes) {
                panic!("the test copies what the clipboard cannot hold: {error}");
            }
        }
        let list_bound = state::with(|s| s.file_list_bound);
        contents.retain(|(format, bytes)| {
            *format != ClipFormat::Files || bytes.len() as u64 <= list_bound
        });
        if contents.is_empty() {
            return None;
        }
        let bytes = contents.iter().map(|(_, bytes)| bytes.len() as u64).sum();
        let waiting = Rc::new(WaitingCopy {
            contents,
            transient: copy.transient,
            auto_generated: copy.auto_generated,
            source_app: copy.source_app,
        });
        Some(state::with(|s| {
            s.copies.push(waiting, bytes, [()].into()).number
        }))
    }
}

pub mod dark_mode {
    pub use crate::torchsnap::host::dark_mode::*;

    use crate::dark_mode::DarkModeError as SdkError;
    use crate::torchsnap::host::requests::{RequestId, StartError};

    use super::super::state::{Held, StartedRequest};
    use super::{RequestKind, requests, state};

    fn check_grant() {
        if super::limited(|p| !p.dark_mode) == Some(true) {
            super::refused_at_load("dark-mode", "`dark-mode = true` permission");
        }
    }

    pub fn get() -> Option<bool> {
        check_grant();
        state::with(|s| s.dark_mode)
    }

    pub fn start_set(enabled: bool) -> Result<RequestId, StartError> {
        check_grant();
        super::injected_refusal(RequestKind::DarkMode)?;
        Ok(requests::mint(StartedRequest::SetDarkMode(enabled)))
    }

    pub fn take_set(request: RequestId) -> Option<Result<(), DarkModeError>> {
        state::with(|s| match s.requests.held.get(&request) {
            Some(Held::SetDarkMode(_)) => match s.requests.held.remove(&request) {
                Some(Held::SetDarkMode(outcome)) => Some(outcome.map_err(SdkError::into)),
                _ => None,
            },
            _ => None,
        })
    }
}

pub mod launchables {
    pub use crate::torchsnap::host::launchables::*;

    use crate::launchables::{LaunchableKind as SdkKind, LaunchablesError as SdkError};
    use crate::torchsnap::host::requests::{RequestId, StartError};

    use super::super::state::{Held, Opened, StartedRequest};
    use super::{RequestKind, requests, state};

    /// The host's check of a call: a manifest without the permission is
    /// refused at load, and one kind's grant does not cover the other.
    fn granted(kind: SdkKind) -> Result<(), String> {
        if super::limited(|p| p.launchables.is_empty()) == Some(true) {
            super::refused_at_load("launchables", "`launchables` permission");
        }
        let named = super::limited(|p| p.launchables.iter().any(|k| k.name() == kind.name()));
        if named == Some(false) {
            return Err(format!("{} not granted", kind.name()));
        }
        Ok(())
    }

    pub fn start_list(kind: LaunchableKind) -> Result<RequestId, StartError> {
        let kind = SdkKind::from(kind);
        granted(kind).map_err(StartError::Denied)?;
        super::injected_refusal(RequestKind::Launchables)?;
        Ok(requests::mint(StartedRequest::ListLaunchables(kind)))
    }

    pub fn take_list(request: RequestId) -> Option<Result<Vec<Launchable>, LaunchablesError>> {
        state::with(|s| match s.requests.held.get(&request) {
            Some(Held::Launchables(_)) => match s.requests.held.remove(&request) {
                Some(Held::Launchables(outcome)) => Some(
                    outcome
                        .map(|found| found.into_iter().map(Into::into).collect())
                        .map_err(SdkError::into),
                ),
                _ => None,
            },
            _ => None,
        })
    }

    pub fn open(kind: LaunchableKind, id: &str) -> Result<(), LaunchablesError> {
        let kind = SdkKind::from(kind);
        granted(kind).map_err(LaunchablesError::Denied)?;
        state::with(|s| {
            if s.opener_fails {
                return Err(LaunchablesError::Other(
                    "the test switched the opener to fail".to_owned(),
                ));
            }
            s.opened.push(Opened::Launchable {
                kind,
                id: id.to_owned(),
            });
            Ok(())
        })
    }
}

pub mod images {
    pub use crate::torchsnap::host::images::*;

    use crate::images::{ImageError as SdkError, ImageSize, OutputFormat as SdkOutput};
    use crate::torchsnap::host::image_types::ImageSize as WitSize;
    use crate::torchsnap::host::requests::{RequestId, StartError};
    use torchsnap_gadget_ui::images::check_transform;

    use super::super::state::{Held, StartedRequest};
    use super::{RequestKind, blobs, requests, state};

    /// The generated record with the fake's blob in place of the host's.
    pub struct TransformedImage {
        pub content: blobs::Blob,
        pub size: WitSize,
    }

    /// Decodes nothing: the answer is what the test set for these bytes.
    pub fn info(image: &blobs::Blob) -> Result<ImageInfo, ImageError> {
        let bytes = image
            .read_at(0, u32::try_from(image.size_bytes()).unwrap_or(u32::MAX))
            .map_err(|error| ImageError::Other(format!("{error:?}")))?;
        state::with(|s| s.image_infos.get(&bytes).cloned())
            .unwrap_or(Err(SdkError::UnsupportedFormat))
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn start_transform(
        _image: &blobs::Blob,
        output: OutputFormat,
        fit_within: Option<WitSize>,
    ) -> Result<RequestId, StartError> {
        let output = SdkOutput::from(output);
        check_transform(output, fit_within.map(ImageSize::from))
            .map_err(|why| StartError::InvalidArgument(why.to_owned()))?;
        super::injected_refusal(RequestKind::Transform)?;
        let fit_within = fit_within.map(ImageSize::from);
        Ok(requests::mint(StartedRequest::Transform {
            output,
            fit_within,
        }))
    }

    pub fn take_transform(request: RequestId) -> Option<Result<TransformedImage, ImageError>> {
        state::with(|s| match s.requests.held.get(&request) {
            Some(Held::Transform(_)) => match s.requests.held.remove(&request) {
                Some(Held::Transform(outcome)) => Some(
                    outcome
                        .map(|(bytes, size)| TransformedImage {
                            content: blobs::Blob::new(&bytes),
                            size: size.into(),
                        })
                        .map_err(SdkError::into),
                ),
                _ => None,
            },
            _ => None,
        })
    }
}

pub mod command {
    pub use crate::torchsnap::host::command::*;

    use crate::torchsnap::host::requests::{RequestId, StartError};

    use super::super::state::{Held, StartedRequest};
    use super::{RequestKind, requests, state};

    pub fn start(binary: &str, options: &CommandOptions) -> Result<RequestId, StartError> {
        if super::limited(|p| p.command) == Some(false) {
            super::refused_at_load("command", "`[[permissions.command]]` rule");
        }
        super::injected_refusal(RequestKind::Command)?;
        Ok(requests::mint(StartedRequest::Command {
            binary: binary.to_owned(),
            options: options.clone().into(),
        }))
    }

    pub fn take(request: RequestId) -> Option<Result<CommandResult, CommandError>> {
        state::with(|s| match s.requests.held.get(&request) {
            Some(Held::Command(_)) => match s.requests.held.remove(&request) {
                Some(Held::Command(outcome)) => Some(outcome),
                _ => None,
            },
            _ => None,
        })
    }
}

/// The `requests` import: a sleep starts and finishes when the test says
/// so. The interfaces that start work on a capability (`http`, `command`,
/// `website-metadata`) mint their ids here.
pub mod requests {
    pub use crate::torchsnap::host::requests::{RequestId, StartError};

    use super::super::state::StartedRequest;
    use super::state;

    /// Mint an id for `request` and remember it.
    pub(super) fn mint(request: StartedRequest) -> RequestId {
        // The tasks of one owner start the requests it owns, in a call made
        // for that owner.
        let owner = crate::executor::current_owner().unwrap_or(crate::executor::Owner::Gadget);
        state::with(|s| {
            s.requests.next_id += 1;
            let id = s.requests.next_id;
            s.requests.owners.insert(id, owner);
            // As in the host, the completion of a sleep, a file pick or a
            // list of launchables carries no stamp.
            let lends_stamp = !matches!(
                request,
                StartedRequest::Sleep(_)
                    | StartedRequest::Pick(_)
                    | StartedRequest::ListLaunchables(_)
            );
            if s.call_stamped && lends_stamp {
                s.requests.stamped.insert(id);
            }
            s.requests.started.push((id, request));
            id
        })
    }

    pub fn start_sleep(duration_ms: u32) -> Result<RequestId, StartError> {
        super::injected_refusal(super::RequestKind::Sleep)?;
        let milliseconds = duration_ms.max(50);
        let id = mint(StartedRequest::Sleep(milliseconds));
        state::with(|s| {
            let due = s.requests.clock_ms + u64::from(milliseconds);
            s.requests.due.insert(id, due);
        });
        Ok(id)
    }

    pub fn cancel(request: RequestId) {
        state::try_with(|s| {
            s.requests.cancelled.push(request);
            s.requests.held.remove(&request);
        });
    }
}

pub mod blobs {
    pub use crate::torchsnap::host::blobs::*;

    use std::rc::Rc;

    /// What a fake blob reads its bytes from.
    pub(crate) trait Content {
        fn size_bytes(&self) -> u64;
        fn read_at(&self, offset: u64, max_bytes: usize) -> Result<Vec<u8>, BlobError>;
    }

    impl Content for Vec<u8> {
        fn size_bytes(&self) -> u64 {
            self.len() as u64
        }

        fn read_at(&self, offset: u64, max_bytes: usize) -> Result<Vec<u8>, BlobError> {
            let start = usize::try_from(offset)
                .unwrap_or(usize::MAX)
                .min(self.len());
            let end = start.saturating_add(max_bytes).min(self.len());
            Ok(self[start..end].to_vec())
        }
    }

    /// A blob of the fake. The host's bound on the memory that blobs keep
    /// alive is not counted here.
    pub struct Blob {
        content: Rc<dyn Content>,
    }

    impl Blob {
        pub fn new(bytes: &[u8]) -> Self {
            Self::shared(Rc::new(bytes.to_vec()))
        }

        pub(crate) fn shared(content: Rc<dyn Content>) -> Self {
            Self { content }
        }

        pub fn size_bytes(&self) -> u64 {
            self.content.size_bytes()
        }

        pub fn read_at(&self, offset: u64, max_bytes: u32) -> Result<Vec<u8>, BlobError> {
            let limit = torchsnap_gadget_ui::limits::MAX_READ_BYTES;
            if u64::from(max_bytes) > limit {
                return Err(BlobError::TooLarge(limit));
            }
            self.content.read_at(offset, max_bytes as usize)
        }
    }
}

pub mod filesystem {
    pub use crate::torchsnap::host::filesystem::*;

    use super::super::state::{ChosenFile, Held, StartedRequest};
    use super::{RequestKind, requests, state};
    use crate::torchsnap::host::requests::{RequestId, StartError};

    /// What the host says for a path outside the grant. The message names
    /// no path, since the one a gadget asked for can come from what a
    /// person typed and the text reaches the log file.
    const OUTSIDE: &str = "the path is outside the paths the gadget may use";

    /// The host refuses a path that is not absolute, or that has an empty,
    /// `.` or `..` segment, before it looks at the disk.
    fn validate(path: &str) -> Result<(), FsError> {
        if path.is_empty() {
            return Err(FsError::InvalidPath("empty".into()));
        }
        if path.contains('\0') {
            return Err(FsError::InvalidPath("contains NUL".into()));
        }
        if !std::path::Path::new(path).is_absolute() {
            return Err(FsError::InvalidPath("must be absolute".into()));
        }
        if path.contains("//") {
            return Err(FsError::InvalidPath("contains `//` segment".into()));
        }
        for segment in path.split('/') {
            if segment == ".." || segment == "." {
                return Err(FsError::InvalidPath(format!(
                    "contains `{segment}` traversal segment"
                )));
            }
        }
        Ok(())
    }

    /// The bytes of `path` when the path is well formed, exists and is
    /// inside the grant, in the order the host checks them: a path that
    /// does not exist is `not-found` even when it lies outside the grant.
    /// A pattern whose `${name}` the test never set matches nothing.
    fn resolve(path: &str) -> Result<Vec<u8>, FsError> {
        validate(path)?;
        state::with(|s| {
            let bytes = s.files.get(path).cloned().ok_or(FsError::NotFound)?;
            let Some(permissions) = s.permissions.as_ref() else {
                return Ok(bytes);
            };
            let Some(patterns) = permissions.filesystem.as_ref() else {
                return Err(FsError::Denied(path.to_owned()));
            };
            let inside = patterns.iter().any(|pattern| {
                super::substitute(pattern, &s.path_variables)
                    .is_ok_and(|resolved| super::glob_matches(&resolved, path))
            });
            if inside {
                Ok(bytes)
            } else {
                Err(FsError::Denied(OUTSIDE.to_owned()))
            }
        })
    }

    /// The host reads a file of at most the cap and refuses a longer one
    /// with `too-large`, which carries the cap.
    pub fn read(path: &str) -> Result<Vec<u8>, FsError> {
        let bytes = resolve(path)?;
        let cap = torchsnap_gadget_ui::limits::MAX_READ_BYTES;
        if bytes.len() as u64 > cap {
            return Err(FsError::TooLarge(cap));
        }
        Ok(bytes)
    }

    pub fn exists(path: &str) -> bool {
        resolve(path).is_ok()
    }

    pub fn metadata(path: &str) -> Result<FileMetadata, FsError> {
        resolve(path).map(|bytes| FileMetadata {
            size_bytes: bytes.len() as u64,
            modified_unix_ms: modified(path),
            is_symlink: false,
        })
    }

    /// The modification time a test gave the file, 0 when it gave none.
    fn modified(path: &str) -> i64 {
        state::with(|s| s.file_times.get(path).copied().unwrap_or(0))
    }

    /// The most readers a gadget holds open at a time.
    const MAX_OPEN_READERS: usize = 8;

    /// An open file as it was when it was opened: a later `put_file` over
    /// its path does not change it, as a rename over a real path does not.
    pub struct FileReader {
        bytes: Vec<u8>,
        modified_unix_ms: i64,
    }

    impl Drop for FileReader {
        fn drop(&mut self) {
            state::with(|s| s.open_readers = s.open_readers.saturating_sub(1));
        }
    }

    impl FileReader {
        pub fn size_bytes(&self) -> u64 {
            self.bytes.len() as u64
        }

        pub fn modified_unix_ms(&self) -> i64 {
            self.modified_unix_ms
        }

        pub fn read_at(&self, offset: u64, max_bytes: u32) -> Result<Vec<u8>, FsError> {
            let cap = torchsnap_gadget_ui::limits::MAX_READ_BYTES;
            if u64::from(max_bytes) > cap {
                return Err(FsError::TooLarge(cap));
            }
            let start = usize::try_from(offset)
                .unwrap_or(usize::MAX)
                .min(self.bytes.len());
            let end = start
                .saturating_add(max_bytes as usize)
                .min(self.bytes.len());
            Ok(self.bytes[start..end].to_vec())
        }
    }

    // ---- the file the user picks ------------------------

    /// The text of the host's refusal of a file whose extension the gadget
    /// did not ask for, such as `notes.pdf is not a .txt or .gz file`.
    fn wrong_extension(name: &str, asked: &[String]) -> String {
        let dotted: Vec<String> = asked
            .iter()
            .map(|extension| format!(".{}", extension.trim_start_matches('.')))
            .collect();
        let wanted = match dotted.as_slice() {
            [] => "a file".to_owned(),
            [only] => format!("a {only} file"),
            [rest @ .., last] => format!("a {} or {last} file", rest.join(", ")),
        };
        format!("{name} is not {wanted}")
    }

    /// The host's check of the choice against the extensions the pick
    /// asked for: the last extension counts, whatever its case, and an
    /// empty list takes any file.
    pub(in crate::testing) fn checked_pick(
        id: RequestId,
        chosen: ChosenFile,
    ) -> Result<ChosenFile, PickError> {
        let asked = state::with(|s| {
            s.requests
                .started
                .iter()
                .find_map(|(started, request)| match request {
                    StartedRequest::Pick(asked) if *started == id => Some(asked.clone()),
                    _ => None,
                })
                .unwrap_or_default()
        });
        let extension = std::path::Path::new(&chosen.name)
            .extension()
            .and_then(std::ffi::OsStr::to_str);
        let fits = asked.is_empty()
            || extension.is_some_and(|extension| {
                asked.iter().any(|listed| {
                    listed
                        .trim_start_matches('.')
                        .eq_ignore_ascii_case(extension)
                })
            });
        if fits {
            Ok(chosen)
        } else {
            Err(PickError::WrongExtension(wrong_extension(
                &chosen.name,
                &asked,
            )))
        }
    }

    /// A picked file as the host opens it: it takes one of the gadget's
    /// readers and shows the file as it was when the user chose it.
    pub struct PickedFile {
        pub name: String,
        pub reader: FileReader,
    }

    /// Start a pick, as the host does when the manifest sets `pick`. The
    /// panel counts as open from here until the test answers it, also
    /// when the gadget stops waiting.
    pub fn start_pick_file(extensions: &[String]) -> Result<RequestId, StartError> {
        if super::limited(|p| !p.pick) == Some(true) {
            return Err(StartError::Denied(
                "the manifest of the gadget does not set permissions.filesystem pick".to_owned(),
            ));
        }
        super::injected_refusal(RequestKind::Pick)?;
        let open = state::with(|s| std::mem::replace(&mut s.pick_panel_open, true));
        if open {
            return Err(StartError::Busy("a file panel is open already".to_owned()));
        }
        Ok(requests::mint(StartedRequest::Pick(extensions.to_vec())))
    }

    pub fn take_pick_file(request: RequestId) -> Option<Result<Option<PickedFile>, PickError>> {
        let held = state::with(|s| match s.requests.held.get(&request) {
            Some(Held::Pick(_)) => s.requests.held.remove(&request),
            _ => None,
        });
        let Some(Held::Pick(outcome)) = held else {
            return None;
        };
        Some(outcome.and_then(|chosen| {
            let Some(chosen) = chosen else {
                return Ok(None);
            };
            state::with(|s| {
                if s.open_readers >= MAX_OPEN_READERS {
                    return Err(PickError::Other(format!(
                        "the chosen file cannot be opened: {MAX_OPEN_READERS} files are open \
                         for reading already; close one first"
                    )));
                }
                s.open_readers += 1;
                Ok(Some(PickedFile {
                    name: chosen.name,
                    reader: FileReader {
                        bytes: chosen.bytes,
                        modified_unix_ms: chosen.modified_unix_ms,
                    },
                }))
            })
        }))
    }

    /// The host's checks of `read` and no cap on the length; at most
    /// [`MAX_OPEN_READERS`] readers are open at a time.
    pub fn open_read(path: &str) -> Result<FileReader, FsError> {
        let bytes = resolve(path)?;
        state::with(|s| {
            if s.open_readers >= MAX_OPEN_READERS {
                return Err(FsError::Other(format!(
                    "{MAX_OPEN_READERS} files are open for reading already; close one first"
                )));
            }
            s.open_readers += 1;
            Ok(FileReader {
                bytes,
                modified_unix_ms: s.file_times.get(path).copied().unwrap_or(0),
            })
        })
    }
}

pub mod assets {
    pub use crate::torchsnap::host::assets::*;

    use super::state;

    pub fn read(path: &str) -> Result<Vec<u8>, AssetsError> {
        state::with(|s| {
            s.assets_read.push(path.to_owned());
            s.assets.get(path).cloned().ok_or(AssetsError::NotFound)
        })
    }

    pub fn exists(path: &str) -> Result<bool, AssetsError> {
        state::with(|s| Ok(s.assets.contains_key(path)))
    }
}

pub mod platform {
    pub use crate::torchsnap::host::platform::*;

    use super::state;

    pub fn current_os() -> Os {
        state::with(|s| s.os.clone())
    }

    pub fn current_arch() -> Arch {
        state::with(|s| s.arch.clone())
    }

    pub fn local_now() -> LocalTime {
        state::with(|s| LocalTime {
            unix_seconds: s.local_now.unix_seconds,
            utc_offset_seconds: s.local_now.utc_offset_seconds,
        })
    }
}

pub mod path_resolver {
    pub use crate::torchsnap::host::path_resolver::*;

    use super::state;

    /// Replaces each `${name}` with the value the test set for it.
    ///
    /// The host refuses to load a gadget that imports the service without
    /// `path-resolver = true`, and the error type has no case for a
    /// refusal, so a call without the grant panics.
    pub fn resolve(template: &str) -> Result<String, ResolveError> {
        assert!(
            super::limited(|p| p.path_resolver) != Some(false),
            "gadget imports interfaces without matching permissions: [path-resolver]"
        );
        let variables = state::with(|s| s.path_variables.clone());
        super::substitute(template, &variables)
    }
}

pub mod website_metadata {
    pub use crate::torchsnap::host::website_metadata::*;

    use crate::torchsnap::host::requests::{RequestId, StartError};

    use super::super::state::{Held, StartedRequest};
    use super::{RequestKind, not_faked, requests, state};

    /// The result the test set for the domain. The error type has no
    /// free-form case, so a domain nobody set is `denied`
    /// with the not-faked text.
    pub fn lookup(domain: &str) -> Result<LookupResult, WebsiteMetadataError> {
        if super::limited(|p| !p.website_metadata) == Some(true) {
            return Err(WebsiteMetadataError::Other(super::not_enabled(
                "website-metadata",
            )));
        }
        if let Some(why) = super::domain_refusal(domain) {
            return Err(WebsiteMetadataError::InvalidDomain(why));
        }
        state::with(|s| s.website.get(domain).cloned()).ok_or_else(|| {
            WebsiteMetadataError::Other(not_faked(&format!("website-metadata.lookup {domain}")))
        })
    }

    pub fn start_fetch(domain: &str) -> Result<RequestId, StartError> {
        if super::limited(|p| !p.website_metadata) == Some(true) {
            super::refused_at_load("website-metadata", "`website-metadata = true` permission");
        }
        super::injected_refusal(RequestKind::Metadata)?;
        if let Some(why) = super::domain_refusal(domain) {
            return Err(StartError::InvalidArgument(format!(
                "invalid domain: {why}"
            )));
        }
        Ok(requests::mint(StartedRequest::Metadata(domain.to_owned())))
    }

    pub fn take_fetch(request: RequestId) -> Option<Result<LookupResult, WebsiteMetadataError>> {
        state::with(|s| match s.requests.held.get(&request) {
            Some(Held::Metadata(_)) => match s.requests.held.remove(&request) {
                Some(Held::Metadata(outcome)) => Some(outcome),
                _ => None,
            },
            _ => None,
        })
    }
}

pub mod sql_storage {
    pub use crate::torchsnap::host::sql_storage::{BatchError, BeginMode, SqlError, SqlValue};

    use std::cell::RefCell;
    use std::rc::Rc;

    use rusqlite::types::{Value, ValueRef};
    use torchsnap_gadget_sql::batch::{AfterRollback, RolledBack, RolledBackBySqlite};
    use torchsnap_gadget_sql::blob as tables;
    use torchsnap_gadget_sql::policy::with_private_tables;

    use super::blobs::{Blob, BlobError, Content};
    use super::state;

    /// A handle on the in-memory database of this thread. Every handle
    /// reaches the same database, as every `connection()` of a gadget
    /// reaches the gadget's one database on the host.
    pub struct SqlHandle {
        connection: Rc<RefCell<rusqlite::Connection>>,
    }

    /// A transaction of the gadget, which the fake rolls back when it is
    /// dropped as the host does.
    pub struct Transaction {
        connection: Rc<RefCell<rusqlite::Connection>>,
        id: u64,
    }

    fn to_sqlite(value: &SqlValue) -> Value {
        match value {
            SqlValue::Null => Value::Null,
            SqlValue::Integer(n) => Value::Integer(*n),
            SqlValue::Real(f) => Value::Real(*f),
            SqlValue::Text(s) => Value::Text(s.clone()),
            SqlValue::Blob(b) => Value::Blob(b.clone()),
        }
    }

    fn from_sqlite(value: ValueRef<'_>) -> SqlValue {
        match value {
            ValueRef::Null => SqlValue::Null,
            ValueRef::Integer(n) => SqlValue::Integer(n),
            ValueRef::Real(f) => SqlValue::Real(f),
            ValueRef::Text(t) => SqlValue::Text(String::from_utf8_lossy(t).into_owned()),
            ValueRef::Blob(b) => SqlValue::Blob(b.to_vec()),
        }
    }

    /// What a result row costs besides its cells, as the host counts it:
    /// the `Vec` that holds them.
    const ROW_OVERHEAD: usize = std::mem::size_of::<Vec<SqlValue>>();

    /// What a cell costs as the host counts it: the value and the bytes of
    /// its text or blob.
    fn cell_cost(value: ValueRef<'_>) -> usize {
        let len = match value {
            ValueRef::Text(bytes) | ValueRef::Blob(bytes) => bytes.len(),
            _ => 0,
        };
        std::mem::size_of::<SqlValue>() + len
    }

    /// The host refuses to load a gadget that imports the service without
    /// a `[storage.sql]` table, so a call without the grant is an error.
    fn granted() -> Result<(), SqlError> {
        if super::limited(|p| !p.sql_storage) == Some(true) {
            return Err(SqlError::Other(
                "gadget manifest declares no [storage.sql] table".to_owned(),
            ));
        }
        Ok(())
    }

    /// The failure the test asked for the next statement, if any.
    fn injected() -> Result<(), SqlError> {
        let failure =
            state::with(|s| (!s.sql_failures.is_empty()).then(|| s.sql_failures.remove(0)));
        failure.flatten().map_or(Ok(()), Err)
    }

    /// What the host asks after a statement that changed the schema: whether
    /// an index or a trigger sits on an internal table of a full-text table
    /// now (`torchsnap_gadget_sql::internal_index`).
    fn after_a_statement(connection: &rusqlite::Connection) -> Result<(), SqlError> {
        match torchsnap_gadget_sql::internal_index::refuse_schema_after(connection) {
            Ok(None) => Ok(()),
            // The index or trigger name is the gadget's own text.
            Ok(Some(index)) => Err(SqlError::Other(torchsnap_gadget_sql::failure::cap_text(
                format!("execute: execute SQL statement: {index}"),
                torchsnap_gadget_sql::failure::MAX_TEXT_BYTES,
            ))),
            Err(error) => Err(failed("execute", "look at the schema", &error)),
        }
    }

    /// The error the host gives a gadget for a statement that failed in
    /// `step` of `call`.
    fn failed(call: &str, step: &str, error: &rusqlite::Error) -> SqlError {
        use torchsnap_gadget_sql::failure::{MAX_TEXT_BYTES, cap_text};
        // SQLite reports a statement past its instruction limit as out of
        // memory, and the host names that limit in front.
        if error.sqlite_error_code() == Some(rusqlite::ErrorCode::OutOfMemory) {
            return SqlError::TooLarge(cap_text(
                format!(
                    "{call}: {}: {step}: {error}",
                    torchsnap_gadget_sql::limits::TOO_LARGE
                ),
                MAX_TEXT_BYTES,
            ));
        }
        typed(error, format!("{call}: {step}: {error}"))
    }

    /// The case SQLite's code gives `error`, with the text `message` cut as
    /// the host cuts it.
    fn typed(error: &(dyn std::error::Error + 'static), message: String) -> SqlError {
        use torchsnap_gadget_sql::failure::{MAX_TEXT_BYTES, SqlFailure, cap_text, classify};
        let message = cap_text(message, MAX_TEXT_BYTES);
        match classify(error) {
            SqlFailure::Full => SqlError::Full(message),
            SqlFailure::TooLarge => SqlError::TooLarge(message),
            SqlFailure::Busy => SqlError::Busy(message),
            SqlFailure::Constraint(_) => SqlError::Constraint(message),
            SqlFailure::InvalidStatement(_) => SqlError::InvalidStatement(message),
            SqlFailure::Other(_) => SqlError::Other(message),
        }
    }

    /// Runs `statement` with the host's limits on the size of one statement
    /// of a call. The migrations of `load_manifest` have limits of their
    /// own (`torchsnap_gadget_sql::migrate`).
    fn sized<T>(
        connection: &mut rusqlite::Connection,
        statement: impl FnOnce(&mut rusqlite::Connection) -> T,
    ) -> T {
        let previous = torchsnap_gadget_sql::limits::STATEMENT_SIZE_LIMITS.map(|(limit, value)| {
            let old = connection
                .set_limit(limit, value)
                .expect("an open connection takes a limit");
            (limit, old)
        });
        let result = statement(connection);
        for (limit, value) in previous {
            connection
                .set_limit(limit, value)
                .expect("an open connection takes a limit back");
        }
        result
    }

    /// The refusal of a statement the host does not run while the gadget
    /// holds a transaction, or of a call that names a transaction that has
    /// ended.
    fn invalid(message: &str) -> SqlError {
        SqlError::InvalidStatement(message.to_owned())
    }

    /// Fails a statement that begins, ends or nests a transaction while the
    /// gadget holds one as a resource (`torchsnap_gadget_sql::batch`). One
    /// that SQLite rolled back refuses every statement
    /// ([`answer_rolled_back`]).
    fn refuse_while_a_transaction_is_open(call: &str, sql: &str) -> Result<(), SqlError> {
        if state::with(|s| s.sql_transaction == 0 || s.sql_rolled_back) {
            return Ok(());
        }
        torchsnap_gadget_sql::batch::refuse_transaction_control(sql)
            .map_err(|e| failed(call, "run SQL statement", &e))
    }

    /// The transaction SQLite rolled back that the gadget has not ended.
    fn rolled_back() -> Option<RolledBack> {
        state::with(|s| {
            s.sql_rolled_back.then_some(if s.sql_transaction == 0 {
                RolledBack::Begun
            } else {
                RolledBack::Held
            })
        })
    }

    /// Forgets the transaction SQLite rolled back, which the gadget ended.
    fn end_rolled_back() {
        state::with(|s| {
            s.sql_rolled_back = false;
            s.sql_transaction = 0;
        });
    }

    /// Refuses `call`, which cannot end the gadget's transaction, while
    /// SQLite's rollback of it is not ended, as the host does.
    fn refuse_rolled_back(call: &str, step: &str) -> Result<(), SqlError> {
        match rolled_back() {
            Some(rolled_back) => Err(failed(call, step, &rolled_back.refusal())),
            None => Ok(()),
        }
    }

    /// The host's answer to the gadget's statement `sql` while SQLite's
    /// rollback of its transaction is not ended, `None` when there is none.
    fn answer_rolled_back(call: &str, sql: &str) -> Option<Result<(), SqlError>> {
        let answer = match rolled_back()? {
            RolledBack::Held => Err(RolledBack::Held.refusal()),
            RolledBack::Begun => match torchsnap_gadget_sql::batch::after_rollback(sql) {
                AfterRollback::Ended => {
                    end_rolled_back();
                    Ok(())
                }
                AfterRollback::EndedFailing(error) => {
                    end_rolled_back();
                    Err(error)
                }
                AfterRollback::Refused(error) => Err(error),
            },
        };
        Some(answer.map_err(|e| failed(call, "run SQL statement", &e)))
    }

    /// What the host's worker does after every statement of `call`: it
    /// forgets the transaction that ended under the statement, unless the
    /// statement failed without ending the transaction itself
    /// (`ends_transaction`). Then SQLite rolled the transaction back: the
    /// gadget must end it, and the statement's error says so.
    fn settle<T>(
        connection: &rusqlite::Connection,
        call: &str,
        in_transaction: bool,
        ends_transaction: bool,
        result: Result<T, SqlError>,
    ) -> Result<T, SqlError> {
        if !in_transaction || !connection.is_autocommit() {
            return result;
        }
        if result.is_err() && !ends_transaction {
            state::with(|s| s.sql_rolled_back = true);
            return result.map_err(|error| noted_rollback(call, error));
        }
        state::with(|s| s.sql_transaction = 0);
        result
    }

    /// `error` with the note the host puts in front of the text of a
    /// statement whose failure made SQLite roll back the transaction.
    fn noted_rollback(call: &str, error: SqlError) -> SqlError {
        use torchsnap_gadget_sql::failure::{MAX_TEXT_BYTES, cap_text};
        let noted = |text: String| {
            let rest = text
                .strip_prefix(&format!("{call}: "))
                .unwrap_or(&text)
                .to_owned();
            cap_text(
                format!("{call}: {RolledBackBySqlite}: {rest}"),
                MAX_TEXT_BYTES,
            )
        };
        match error {
            SqlError::Full(text) => SqlError::Full(noted(text)),
            SqlError::TooLarge(text) => SqlError::TooLarge(noted(text)),
            SqlError::Busy(text) => SqlError::Busy(noted(text)),
            SqlError::Constraint(text) => SqlError::Constraint(noted(text)),
            SqlError::InvalidStatement(text) => SqlError::InvalidStatement(noted(text)),
            SqlError::Other(text) => SqlError::Other(noted(text)),
        }
    }

    impl SqlHandle {
        pub fn execute(&self, sql: &str, params: &[SqlValue]) -> Result<u64, SqlError> {
            granted()?;
            injected()?;
            refuse_while_a_transaction_is_open("execute", sql)?;
            if let Some(answer) = answer_rolled_back("execute", sql) {
                return answer.map(|()| 0);
            }
            let mut connection = self.connection.borrow_mut();
            let in_transaction = !connection.is_autocommit();
            let executed = sized(&mut connection, |connection| {
                torchsnap_gadget_sql::statement::prepare_one(connection, sql)
                    .and_then(|statement| {
                        statement.ok_or_else(|| {
                            torchsnap_gadget_sql::statement::no_statement(params.len()).error
                        })
                    })
                    .and_then(|mut statement| {
                        statement.execute(rusqlite::params_from_iter(params.iter().map(to_sqlite)))
                    })
                    .map(|changed| changed as u64)
                    .map_err(|e| failed("execute", "execute SQL statement", &e))
                    .and_then(|changed| after_a_statement(connection).map(|()| changed))
            });
            let ends_transaction = torchsnap_gadget_sql::batch::transaction_end(sql).is_some();
            settle(
                &connection,
                "execute",
                in_transaction,
                ends_transaction,
                executed,
            )
        }

        /// The host's batch, run by the code the host runs
        /// (`torchsnap_gadget_sql::batch`). The fake has no deadline to look at
        /// between two rows, and records how many rows the call carried.
        pub fn execute_batch(&self, sql: &str, rows: &[Vec<SqlValue>]) -> Result<u64, BatchError> {
            let before_any_row = |error| BatchError { row: None, error };
            granted().map_err(before_any_row)?;
            injected().map_err(before_any_row)?;
            state::with(|s| s.sql_batch_calls.push(rows.len()));
            refuse_rolled_back("execute-batch", "run batch statement").map_err(before_any_row)?;
            let mut connection = self.connection.borrow_mut();
            let in_transaction = !connection.is_autocommit();
            let ran = sized(&mut connection, |connection| {
                torchsnap_gadget_sql::batch::execute_batch(
                    connection,
                    sql,
                    rows.iter()
                        .map(|row| rusqlite::params_from_iter(row.iter().map(to_sqlite))),
                    || Ok(()),
                )
            });
            let mut row = None;
            let ran = ran.map_err(|failure| {
                row = failure
                    .row
                    .map(|row| u32::try_from(row).unwrap_or(u32::MAX));
                failed_chain(
                    "execute-batch",
                    "run batch statement",
                    failure.error.as_ref(),
                )
            });
            settle(&connection, "execute-batch", in_transaction, false, ran)
                .map_err(|error| BatchError { row, error })
        }

        /// A transaction on the connection, refused while one is open.
        pub fn begin(&self, mode: BeginMode) -> Result<Transaction, SqlError> {
            granted()?;
            injected()?;
            refuse_rolled_back("begin", "begin the transaction")?;
            let connection = self.connection.borrow();
            if !connection.is_autocommit() {
                return Err(invalid(
                    "a transaction is already open: end it before beginning another",
                ));
            }
            let begin = match mode {
                BeginMode::Deferred => "BEGIN DEFERRED",
                BeginMode::Immediate => "BEGIN IMMEDIATE",
            };
            connection
                .execute_batch(begin)
                .map_err(|e| failed("begin", "begin the transaction", &e))?;
            let id = state::with(|s| {
                s.sql_last_transaction += 1;
                s.sql_transaction = s.sql_last_transaction;
                s.sql_transaction
            });
            Ok(Transaction {
                connection: Rc::clone(&self.connection),
                id,
            })
        }

        pub fn query(
            &self,
            sql: &str,
            params: &[SqlValue],
        ) -> Result<Vec<Vec<SqlValue>>, SqlError> {
            granted()?;
            injected()?;
            refuse_while_a_transaction_is_open("query", sql)?;
            if let Some(answer) = answer_rolled_back("query", sql) {
                return answer.map(|()| Vec::new());
            }
            let mut connection = self.connection.borrow_mut();
            let in_transaction = !connection.is_autocommit();
            let queried = sized(&mut connection, |connection| {
                collect(connection, sql, params)
            });
            #[cfg(test)]
            if queried.is_err() {
                state::with(|s| s.sql_failed_queries += 1);
            }
            let ends_transaction = torchsnap_gadget_sql::batch::transaction_end(sql).is_some();
            settle(
                &connection,
                "query",
                in_transaction,
                ends_transaction,
                queried,
            )
        }

        pub fn open_blob(&self, key: &str) -> Result<Option<Blob>, SqlError> {
            granted()?;
            injected()?;
            refuse_rolled_back("open-blob", "open the blob")?;
            let found = on_blob_tables(&self.connection, "open-blob", |connection| {
                tables::find(connection, key)
            })?;
            Ok(found.map(|stored| {
                Blob::shared(Rc::new(StoredBlob {
                    connection: Rc::clone(&self.connection),
                    stored,
                }))
            }))
        }

        pub fn blob_keys(&self, after: Option<&str>) -> Result<Vec<String>, SqlError> {
            granted()?;
            injected()?;
            refuse_rolled_back("blob-keys", "list the blobs")?;
            on_blob_tables(&self.connection, "blob-keys", |connection| {
                tables::keys(connection, after, tables::KEY_PAGE)
            })
        }

        /// The host's VACUUM, with its rules (`torchsnap_gadget_sql::vacuum`).
        pub fn vacuum(&self) -> Result<(), SqlError> {
            granted()?;
            injected()?;
            refuse_rolled_back("vacuum", "vacuum the database")?;
            sized(&mut self.connection.borrow_mut(), |connection| {
                torchsnap_gadget_sql::vacuum::vacuum(connection)
                    .map_err(|e| typed(e.as_ref(), format!("vacuum: {e:#}")))
            })
        }
    }

    /// Every row of the query `sql`, up to the result's size cap.
    fn collect(
        connection: &rusqlite::Connection,
        sql: &str,
        params: &[SqlValue],
    ) -> Result<Vec<Vec<SqlValue>>, SqlError> {
        let Some(mut statement) = torchsnap_gadget_sql::statement::prepare_one(connection, sql)
            .map_err(|e| failed("query", "prepare SQL query", &e))?
        else {
            let failure = torchsnap_gadget_sql::statement::no_statement(params.len());
            return Err(failed("query", failure.query_step, &failure.error));
        };
        let columns = statement.column_count();
        let mut rows = statement
            .query(rusqlite::params_from_iter(params.iter().map(to_sqlite)))
            .map_err(|e| failed("query", "execute SQL query", &e))?;
        // The host adds up what each row holds in memory and refuses
        // the row that takes the result over the cap before it copies
        // the row.
        let cap = state::with(|s| s.sql_result_bytes);
        let mut size = 0usize;
        let mut collected = Vec::new();
        while let Some(row) = rows
            .next()
            .map_err(|e| failed("query", "read result row", &e))?
        {
            size = size.saturating_add(ROW_OVERHEAD);
            for index in 0..columns {
                let value = row
                    .get_ref(index)
                    .map_err(|e| failed("query", "read result row", &e))?;
                size = size.saturating_add(cell_cost(value));
            }
            if size > cap {
                return Err(SqlError::TooLarge(format!(
                    "query: read result row: the result is larger than {cap} bytes"
                )));
            }
            let mut values = Vec::with_capacity(columns);
            for index in 0..columns {
                let value = row
                    .get_ref(index)
                    .map_err(|e| failed("query", "read result row", &e))?;
                values.push(from_sqlite(value));
            }
            collected.push(values);
        }
        after_a_statement(connection)?;
        Ok(collected)
    }

    /// [`failed`] for a failure that the shared code of the gadget SQL crate
    /// gives, with SQLite's error somewhere in its chain.
    fn failed_chain(call: &str, step: &str, error: &(dyn std::error::Error + 'static)) -> SqlError {
        typed(error, format!("{call}: {step}: {error}"))
    }

    // =========================================================
    // Blobs, run by the code the host runs
    // (`torchsnap_gadget_sql::blob`)
    // =========================================================

    /// Runs `work` on the blob tables for `call`, with the failure as the
    /// host gives it.
    fn on_blob_tables<T>(
        connection: &RefCell<rusqlite::Connection>,
        call: &str,
        work: impl FnOnce(&rusqlite::Connection) -> anyhow::Result<T>,
    ) -> Result<T, SqlError> {
        let mut connection = connection.borrow_mut();
        let in_transaction = !connection.is_autocommit();
        let result = with_private_tables(&mut connection, work)
            .map_err(|e| typed(e.as_ref(), format!("{call}: {e:#}")));
        settle(&connection, call, in_transaction, false, result)
    }

    /// Takes `key` for a new blob, which needs room for the `announced`
    /// bytes of its content.
    fn new_blob(
        connection: &RefCell<rusqlite::Connection>,
        call: &str,
        key: &str,
        announced: u64,
    ) -> Result<tables::Writer, SqlError> {
        let max_pages =
            torchsnap_gadget_sql::size::as_host(&mut connection.borrow_mut(), tables::max_pages)
                .map_err(|e| typed(e.as_ref(), format!("{call}: {e:#}")))?;
        on_blob_tables(connection, call, |connection| {
            tables::check_room(connection, max_pages, announced)?;
            tables::Writer::create(connection, max_pages, key)
        })
    }

    fn discard_blob(connection: &RefCell<rusqlite::Connection>, writer: tables::Writer) {
        match on_blob_tables(connection, "discard", |connection| {
            writer.discard(connection)
        }) {
            // The failure that led here tells why; a transaction that SQLite
            // rolled back holds nothing to remove.
            Ok(()) | Err(_) => {}
        }
    }

    /// The writer of one blob of the fake.
    pub struct BlobWriter {
        connection: Rc<RefCell<rusqlite::Connection>>,
        id: u64,
        /// `None` once the blob is finished or discarded.
        unfinished: RefCell<Option<tables::Writer>>,
    }

    impl BlobWriter {
        /// The blob behind this writer for a write, which the host refuses
        /// once SQLite rolled the transaction back.
        fn take_to_write(&self, call: &str) -> Result<tables::Writer, SqlError> {
            refuse_rolled_back(call, "write a blob")?;
            self.take(call)
        }

        /// The blob behind this writer, unless the writer is no longer open.
        fn take(&self, call: &str) -> Result<tables::Writer, SqlError> {
            let open = state::with(|s| s.sql_blob_writer == Some(self.id));
            open.then(|| self.unfinished.borrow_mut().take())
                .flatten()
                .ok_or_else(|| invalid(&format!("{call}: the blob writer is no longer open")))
        }

        /// Closes the writer, whose blob is finished or gone.
        fn close(&self) {
            state::with(|s| {
                s.sql_blob_writer.take_if(|open| *open == self.id);
            });
        }

        pub fn append(&self, bytes: &[u8]) -> Result<(), SqlError> {
            granted()?;
            let injected = injected();
            let mut writer = self.take_to_write("append")?;
            let appended = injected.and_then(|()| {
                state::with(|s| s.sql_blob_appends.push(bytes.len()));
                on_blob_tables(&self.connection, "append", |connection| {
                    writer.append(connection, bytes)
                })
            });
            match appended {
                Ok(()) => *self.unfinished.borrow_mut() = Some(writer),
                Err(_) => {
                    discard_blob(&self.connection, writer);
                    self.close();
                }
            }
            appended
        }

        pub fn finish(&self) -> Result<(), SqlError> {
            granted()?;
            let injected = injected();
            let writer = self.take_to_write("finish")?;
            self.close();
            match injected {
                Ok(()) => on_blob_tables(&self.connection, "finish", |connection| {
                    writer.finish(connection)
                }),
                Err(error) => {
                    discard_blob(&self.connection, writer);
                    Err(error)
                }
            }
        }
    }

    impl Drop for BlobWriter {
        fn drop(&mut self) {
            if let Ok(writer) = self.take("drop") {
                discard_blob(&self.connection, writer);
                self.close();
            }
        }
    }

    /// A blob of the fake's database.
    struct StoredBlob {
        connection: Rc<RefCell<rusqlite::Connection>>,
        stored: tables::Stored,
    }

    impl Content for StoredBlob {
        fn size_bytes(&self) -> u64 {
            self.stored.size
        }

        fn read_at(&self, offset: u64, max_bytes: usize) -> Result<Vec<u8>, BlobError> {
            refuse_rolled_back("read-at", "read the blob")
                .and_then(|()| {
                    on_blob_tables(&self.connection, "read-at", |connection| {
                        tables::read(connection, &self.stored, offset, max_bytes)
                    })
                })
                .map_err(|error| BlobError::Other(error.to_string()))?
                .ok_or(BlobError::Gone)
        }
    }

    impl Transaction {
        /// Refuses a blob call of a transaction that ended or that SQLite
        /// rolled back, as the host does.
        fn usable(&self, call: &str) -> Result<(), SqlError> {
            if state::with(|s| s.sql_transaction) != self.id {
                return Err(invalid("the transaction has ended"));
            }
            refuse_rolled_back(call, "write a blob")
        }

        pub fn put_blob(&self, key: &str, content: &Blob) -> Result<(), SqlError> {
            const CALL: &str = "put-blob";
            granted()?;
            injected()?;
            self.usable(CALL)?;
            let size = content.size_bytes();
            let mut writer = new_blob(&self.connection, CALL, key, size)?;
            let mut written = 0;
            while written < size {
                // The source may be a blob of this database, so it is read
                // while nothing else holds the connection.
                let piece = match content.read_at(written, tables::CHUNK_BYTES as u32) {
                    Ok(piece) if !piece.is_empty() => piece,
                    short_or_failed => {
                        discard_blob(&self.connection, writer);
                        let why = short_or_failed.map_or_else(
                            |error| error.to_string(),
                            |_| "the content ends before its size".to_owned(),
                        );
                        return Err(SqlError::Other(format!("{CALL}: {why}")));
                    }
                };
                written += piece.len() as u64;
                if let Err(error) = on_blob_tables(&self.connection, CALL, |connection| {
                    writer.append(connection, &piece)
                }) {
                    discard_blob(&self.connection, writer);
                    return Err(error);
                }
            }
            on_blob_tables(&self.connection, CALL, |connection| {
                writer.finish(connection)
            })
        }

        pub fn create_blob(&self, key: &str) -> Result<BlobWriter, SqlError> {
            const CALL: &str = "create-blob";
            granted()?;
            injected()?;
            self.usable(CALL)?;
            if state::with(|s| s.sql_blob_writer.is_some()) {
                return Err(invalid(
                    "create-blob: a blob writer is open already: finish or drop it first",
                ));
            }
            let writer = new_blob(&self.connection, CALL, key, 0)?;
            let id = state::with(|s| {
                s.sql_last_blob_writer += 1;
                s.sql_blob_writer = Some(s.sql_last_blob_writer);
                s.sql_last_blob_writer
            });
            Ok(BlobWriter {
                connection: Rc::clone(&self.connection),
                id,
                unfinished: RefCell::new(Some(writer)),
            })
        }

        pub fn delete_blob(&self, key: &str) -> Result<bool, SqlError> {
            granted()?;
            injected()?;
            self.usable("delete-blob")?;
            on_blob_tables(&self.connection, "delete-blob", |connection| {
                tables::delete(connection, key)
            })
        }

        pub fn commit(&self) -> Result<(), SqlError> {
            self.end("COMMIT")
        }

        pub fn rollback(&self) -> Result<(), SqlError> {
            self.end("ROLLBACK")
        }

        fn end(&self, statement: &str) -> Result<(), SqlError> {
            granted()?;
            injected()?;
            if state::with(|s| s.sql_transaction) != self.id {
                return Err(invalid("the transaction has ended"));
            }
            if statement == "COMMIT" && state::with(|s| s.sql_blob_writer.is_some()) {
                return Err(invalid(
                    "commit: a blob writer is open: finish or drop it before the commit",
                ));
            }
            // A rollback removes what the open writer wrote.
            if statement == "ROLLBACK" {
                state::with(|s| s.sql_blob_writer = None);
            }
            let call = statement.to_lowercase();
            if rolled_back().is_some() {
                end_rolled_back();
                return match statement {
                    "ROLLBACK" => Ok(()),
                    _ => Err(failed(
                        &call,
                        "end the transaction",
                        &torchsnap_gadget_sql::batch::commit_after_rollback(),
                    )),
                };
            }
            let connection = self.connection.borrow();
            let in_transaction = !connection.is_autocommit();
            let ended = connection
                .execute_batch(statement)
                .map_err(|e| failed(&call, "end the transaction", &e));
            settle(&connection, &call, in_transaction, true, ended)
        }
    }

    impl Drop for Transaction {
        fn drop(&mut self) {
            if state::with(|s| s.sql_transaction) != self.id {
                return;
            }
            state::with(|s| s.sql_blob_writer = None);
            if rolled_back().is_some() {
                end_rolled_back();
                return;
            }
            // A rollback that fails leaves SQLite's own end of the
            // transaction to `settle`.
            let connection = self.connection.borrow();
            let in_transaction = !connection.is_autocommit();
            let rolled = connection
                .execute_batch("ROLLBACK")
                .map_err(|e| failed("rollback", "end the transaction", &e));
            match settle(&connection, "rollback", in_transaction, true, rolled) {
                Ok(()) | Err(_) => {}
            }
        }
    }

    pub fn connection() -> Result<SqlHandle, SqlError> {
        if let Some(error) = state::with(|s| s.connection_failure.take()) {
            return Err(error);
        }
        Ok(SqlHandle {
            connection: shared_connection(),
        })
    }

    /// The database of this thread, opened on first use with foreign keys
    /// enforced and the rules the host puts on a gadget's connection:
    /// its confinement, the limits on a value, the columns and the
    /// arguments of a function, the size bound of the database and of its
    /// temporary tables, and the allowlists. Each statement of a call adds
    /// the limits on its own size (`sized`).
    pub(in crate::testing) fn shared_connection() -> Rc<RefCell<rusqlite::Connection>> {
        use torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES;
        use torchsnap_gadget_sql::limits::value_limits;
        use torchsnap_gadget_ui::limits::MAX_SQL_VALUE_BYTES;
        state::with(|s| {
            s.sql
                .get_or_insert_with(|| {
                    let mut connection = rusqlite::Connection::open_in_memory()
                        .expect("an in-memory database always opens");
                    connection
                        .pragma_update(None, "foreign_keys", true)
                        .expect("foreign_keys is a plain pragma");
                    torchsnap_gadget_sql::confine::confine_connection(&mut connection)
                        .expect("an in-memory connection takes the confinement");
                    for (limit, value) in value_limits(MAX_SQL_VALUE_BYTES) {
                        connection
                            .set_limit(limit, value)
                            .expect("an open connection takes a limit");
                    }
                    torchsnap_gadget_sql::size::bound(&connection, DEFAULT_DATABASE_BYTES)
                        .expect("an open connection takes a page count");
                    // Before the rules, which refuse the names to the
                    // gadget.
                    torchsnap_gadget_sql::blob::create_tables(&mut connection)
                        .expect("an empty database takes the blob tables");
                    torchsnap_gadget_sql::restrict(&mut connection)
                        .expect("an in-memory connection takes the gadget's rules");
                    Rc::new(RefCell::new(connection))
                })
                .clone()
        })
    }

    /// The size of the finished blob under `key`, as the host finds it for
    /// a picture.
    pub(in crate::testing) fn blob_size(key: &str) -> Option<u64> {
        on_blob_tables(&shared_connection(), "open-blob", |connection| {
            tables::find(connection, key)
        })
        .ok()
        .flatten()
        .map(|found| found.size)
    }
}

#[cfg(test)]
#[path = "host_tests.rs"]
mod tests;
