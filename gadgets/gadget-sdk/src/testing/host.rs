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

/// Replace each `${name}` of `template` with the value in `variables`.
fn substitute(
    template: &str,
    variables: &HashMap<String, String>,
) -> Result<String, crate::torchsnap::host::path_resolver::ResolveError> {
    use crate::torchsnap::host::path_resolver::ResolveError;
    let mut resolved = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("${") {
        resolved.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            return Err(ResolveError::Unterminated(template.to_owned()));
        };
        let name = &after[..end];
        let value = variables
            .get(name)
            .ok_or_else(|| ResolveError::UnknownVariable(name.to_owned()))?;
        resolved.push_str(value);
        rest = &after[end + 1..];
    }
    resolved.push_str(rest);
    Ok(resolved)
}

/// Whether `pattern` covers `path`: `*` matches within one path
/// segment, a `**` segment matches any number of whole segments, and
/// everything else matches literally.
fn glob_matches(pattern: &str, path: &str) -> bool {
    fn segments(pattern: &[&str], path: &[&str]) -> bool {
        match pattern.split_first() {
            None => path.is_empty(),
            Some((&"**", rest)) => {
                // A trailing `**` covers what is inside a directory, so it
                // needs at least one more segment.
                let least = usize::from(rest.is_empty());
                (least..=path.len()).any(|skip| segments(rest, &path[skip..]))
            }
            Some((first, rest)) => path
                .split_first()
                .is_some_and(|(head, tail)| within_segment(first, head) && segments(rest, tail)),
        }
    }
    fn within_segment(pattern: &str, text: &str) -> bool {
        match pattern.split_once('*') {
            None => pattern == text,
            Some((before, after)) => text.strip_prefix(before).is_some_and(|rest| {
                (0..=rest.len())
                    .filter(|at| rest.is_char_boundary(*at))
                    .any(|at| within_segment(after, &rest[at..]))
            }),
        }
    }
    let pattern: Vec<&str> = pattern.split('/').collect();
    let path: Vec<&str> = path.split('/').collect();
    segments(&pattern, &path)
}

/// The `catalog` import of the gadget package: the tree is kept as the
/// host lifts it.
pub mod catalog {
    use super::state;
    use crate::torchsnap::gadget::catalog::PublishOutcome;
    use crate::torchsnap::gadget::tree::Tree;

    /// Keeps the tree and answers as the host does: a tree it refuses is
    /// not accepted, and items past its cap are counted as cut.
    pub fn publish(entries: &Tree) -> PublishOutcome {
        use torchsnap_gadget_ui::model::{Caps, validate_results};
        let tree = crate::tree::from_wit(entries);
        let outcome = match validate_results(&tree, &Caps::HOST) {
            Ok(_) => PublishOutcome {
                accepted: true,
                cut: u32::try_from(tree.nodes.first().map_or(0, |root| {
                    root.children
                        .len()
                        .saturating_sub(torchsnap_gadget_ui::limits::LIST_ITEMS)
                }))
                .unwrap_or(u32::MAX),
                reason: None,
                props: Vec::new(),
            },
            Err(refusal) => PublishOutcome {
                accepted: false,
                cut: 0,
                reason: Some(refusal.to_string()),
                props: Vec::new(),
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

    use super::{not_faked, state};

    pub fn write_text(text: &str) -> Result<(), ClipboardError> {
        state::with(|s| {
            if s.permissions.as_ref().is_some_and(|p| !p.clipboard) {
                return Err(ClipboardError::Other(super::not_enabled("clipboard")));
            }
            if s.clipboard_fails {
                return Err(ClipboardError::Other(not_faked(
                    "clipboard.write-text (the test switched it to fail)",
                )));
            }
            s.clipboard.push(text.to_owned());
            Ok(())
        })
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
            Some(None) => Err(OpenerError::PermissionDenied(not_declared("opener"))),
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
            if grant.schemes.iter().any(|scheme| scheme == "*") {
                return Ok(());
            }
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
                Err(OpenerError::PermissionDenied(format!(
                    "scheme not permitted: {scheme}"
                )))
            }
        })?;
        record(Opened::Url(url.to_owned()))
    }

    pub fn open_path(path: &str) -> Result<(), OpenerError> {
        permitted(|grant| {
            if !grant.open_path {
                return Err(OpenerError::PermissionDenied(
                    "open-path not granted".to_owned(),
                ));
            }
            absolute(path)
        })?;
        record(Opened::Path(path.to_owned()))
    }

    pub fn reveal_path(path: &str) -> Result<(), OpenerError> {
        permitted(|grant| {
            if !grant.reveal_path {
                return Err(OpenerError::PermissionDenied(
                    "reveal-path not granted".to_owned(),
                ));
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
    /// the text of `start` in `host/http.rs` of `torchsnap-core`.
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
            Err(StartError::PermissionDenied(origin))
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
        let cap = torchsnap_gadget_ui::limits::HTTP_BODY_BYTES;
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
            if s.call_stamped && !matches!(request, StartedRequest::Sleep(_)) {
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

pub mod filesystem {
    pub use crate::torchsnap::host::filesystem::*;

    use super::state;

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
                return Err(FsError::PermissionDenied(path.to_owned()));
            };
            let inside = patterns.iter().any(|pattern| {
                super::substitute(pattern, &s.path_variables)
                    .is_ok_and(|resolved| super::glob_matches(&resolved, path))
            });
            if inside {
                Ok(bytes)
            } else {
                Err(FsError::PermissionDenied(OUTSIDE.to_owned()))
            }
        })
    }

    /// The host reads a file of at most the cap and refuses a longer one
    /// with `too-large`, which carries the cap.
    pub fn read(path: &str) -> Result<Vec<u8>, FsError> {
        let bytes = resolve(path)?;
        let cap = torchsnap_gadget_ui::limits::FILE_READ_BYTES;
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
            modified_unix_ms: 0,
            is_symlink: false,
            props: Vec::new(),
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
    /// free-form case, so a domain nobody set is `permission-denied`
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
    pub use crate::torchsnap::host::sql_storage::{SqlError, SqlValue};

    use std::rc::Rc;

    use rusqlite::types::{Value, ValueRef};

    use super::state;

    /// A handle on the in-memory database of this thread. Every handle
    /// reaches the same database, as every `connection()` of a gadget
    /// reaches the gadget's one database on the host.
    pub struct SqlHandle {
        connection: Rc<rusqlite::Connection>,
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
        failure.map_or(Ok(()), Err)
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

    /// The error text the host gives a gadget for a statement that failed
    /// in `step` of `call`. SQLite reports a statement past its instruction
    /// limit as out of memory, and the host names that limit in front.
    fn failed(call: &str, step: &str, error: &rusqlite::Error) -> SqlError {
        use torchsnap_gadget_sql::failure::{MAX_TEXT_BYTES, SqlFailure, cap_text, classify};
        // SQLite reports a statement past its instruction limit as out of
        // memory, and the host says that it is too large.
        if error.sqlite_error_code() == Some(rusqlite::ErrorCode::OutOfMemory) {
            return SqlError::TooLarge;
        }
        let message = cap_text(format!("{call}: {step}: {error}"), MAX_TEXT_BYTES);
        match classify(error) {
            SqlFailure::Full => SqlError::Full,
            SqlFailure::TooLarge => SqlError::TooLarge,
            SqlFailure::Busy => SqlError::Busy,
            SqlFailure::Constraint(_) => SqlError::Constraint(message),
            SqlFailure::InvalidStatement(_) => SqlError::InvalidStatement(message),
            SqlFailure::Other(_) => SqlError::Other(message),
        }
    }

    /// Runs `statement` with the host's limits on the size of one statement
    /// of a call. The migrations of `load_manifest` have limits of their
    /// own (`torchsnap_gadget_sql::migrate`).
    fn sized<T>(connection: &rusqlite::Connection, statement: impl FnOnce() -> T) -> T {
        let previous = torchsnap_gadget_sql::limits::STATEMENT_SIZE_LIMITS.map(|(limit, value)| {
            let old = connection
                .set_limit(limit, value)
                .expect("an open connection takes a limit");
            (limit, old)
        });
        let result = statement();
        for (limit, value) in previous {
            connection
                .set_limit(limit, value)
                .expect("an open connection takes a limit back");
        }
        result
    }

    impl SqlHandle {
        pub fn execute(&self, sql: &str, params: &[SqlValue]) -> Result<u64, SqlError> {
            granted()?;
            injected()?;
            sized(&self.connection, || {
                torchsnap_gadget_sql::statement::prepare_one(&self.connection, sql)
                    .and_then(|mut statement| {
                        statement.execute(rusqlite::params_from_iter(params.iter().map(to_sqlite)))
                    })
                    .map(|changed| changed as u64)
                    .map_err(|e| failed("execute", "execute SQL statement", &e))
                    .and_then(|changed| after_a_statement(&self.connection).map(|()| changed))
            })
        }

        pub fn query(
            &self,
            sql: &str,
            params: &[SqlValue],
        ) -> Result<Vec<Vec<SqlValue>>, SqlError> {
            granted()?;
            injected()?;
            sized(&self.connection, || self.collect(sql, params))
        }

        /// The host's VACUUM, with its rules (`torchsnap_gadget_sql::vacuum`).
        pub fn vacuum(&self) -> Result<(), SqlError> {
            granted()?;
            injected()?;
            sized(&self.connection, || {
                torchsnap_gadget_sql::vacuum::vacuum(&self.connection).map_err(|e| {
                    use torchsnap_gadget_sql::failure::{
                        MAX_TEXT_BYTES, SqlFailure, cap_text, classify,
                    };
                    let message = cap_text(format!("vacuum: {e:#}"), MAX_TEXT_BYTES);
                    match classify(e.as_ref()) {
                        SqlFailure::Full => SqlError::Full,
                        SqlFailure::TooLarge => SqlError::TooLarge,
                        SqlFailure::Busy => SqlError::Busy,
                        SqlFailure::Constraint(_) => SqlError::Constraint(message),
                        SqlFailure::InvalidStatement(_) => SqlError::InvalidStatement(message),
                        SqlFailure::Other(_) => SqlError::Other(message),
                    }
                })
            })
        }

        fn collect(&self, sql: &str, params: &[SqlValue]) -> Result<Vec<Vec<SqlValue>>, SqlError> {
            let mut statement = torchsnap_gadget_sql::statement::prepare_one(&self.connection, sql)
                .map_err(|e| failed("query", "prepare SQL query", &e))?;
            let columns = statement.column_count();
            let mut rows = statement
                .query(rusqlite::params_from_iter(params.iter().map(to_sqlite)))
                .map_err(|e| failed("query", "execute SQL query", &e))?;
            // The host adds up what each row holds in memory and refuses
            // the row that takes the result over the cap before it copies
            // the row.
            let cap = torchsnap_gadget_ui::limits::SQL_RESULT_BYTES;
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
                    return Err(SqlError::TooLarge);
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
            after_a_statement(&self.connection)?;
            Ok(collected)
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
    pub(in crate::testing) fn shared_connection() -> Rc<rusqlite::Connection> {
        use torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES;
        use torchsnap_gadget_sql::limits::value_limits;
        use torchsnap_gadget_ui::limits::SQL_RESULT_BYTES;
        state::with(|s| {
            s.sql
                .get_or_insert_with(|| {
                    let connection = rusqlite::Connection::open_in_memory()
                        .expect("an in-memory database always opens");
                    connection
                        .pragma_update(None, "foreign_keys", true)
                        .expect("foreign_keys is a plain pragma");
                    torchsnap_gadget_sql::confine::confine_connection(&connection)
                        .expect("an in-memory connection takes the confinement");
                    for (limit, value) in value_limits(SQL_RESULT_BYTES) {
                        connection
                            .set_limit(limit, value)
                            .expect("an open connection takes a limit");
                    }
                    torchsnap_gadget_sql::size::bound(&connection, DEFAULT_DATABASE_BYTES)
                        .expect("an open connection takes a page count");
                    torchsnap_gadget_sql::restrict(&connection)
                        .expect("an in-memory connection takes the gadget's rules");
                    Rc::new(connection)
                })
                .clone()
        })
    }
}
