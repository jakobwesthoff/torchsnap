// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// OpenerCap
//
// Unified opener capability for URL, path, and reveal
// operations. Permission checking is internal:
//
//   - `open_url` gates on a scheme allowlist. A wildcard
//     entry `"*"` permits any scheme.
//   - `open_path` and `reveal_path` are boolean gates and accept
//     absolute paths only.
//
// Constructed with both permission config and platform
// closures. The closures call `HostServices`;
// tests inject mock closures for isolation.
// =========================================================

use crate::error::{Cause, Chain};
use crate::host::{HostError, OpenLimit};

/// Error type for opener operations.
#[derive(Debug, thiserror::Error)]
pub enum OpenerError {
    #[error("permission denied: {0}")]
    PermissionDenied(String),
    #[error("invalid URL")]
    InvalidUrl {
        url: String,
        #[source]
        source: url::ParseError,
    },
    /// The path a gadget passed is not absolute. The text omits the path
    /// like the other refusals do, since it reaches the log file.
    #[error("relative path")]
    RelativePath,
    /// What the host reported for a failed open or reveal. The source is
    /// the host's own cause, so the chain reads `backend failure: <cause>`
    /// and the host's step ("open the path") stays out of the launcher
    /// footer.
    #[error("backend failure")]
    BackendFailure(#[source] Cause),
}

impl From<HostError> for OpenerError {
    fn from(error: HostError) -> Self {
        Self::BackendFailure(error.into_cause())
    }
}

impl OpenerError {
    /// The text of the WIT variant's payload: the URL that did not
    /// parse, or what the host reported for a failed backend.
    pub fn guest_message(&self) -> String {
        match self {
            Self::PermissionDenied(message) => message.clone(),
            Self::InvalidUrl { url, .. } => url.clone(),
            Self::RelativePath => self.to_string(),
            Self::BackendFailure(cause) => Chain(cause.as_ref()).to_string(),
        }
    }
}

/// Permission configuration for constructing an `OpenerCap`.
pub struct OpenerPermissions {
    pub schemes: Vec<String>,
    pub open_path: bool,
    pub reveal_path: bool,
}

/// Platform opener backend: takes the URL or path to act on and the
/// limit of the wait for the system, returns the host's error on
/// failure. Shared shape for `open_url_fn`, `open_path_fn`, and
/// `reveal_path_fn`.
type OpenerBackendFn = Box<dyn Fn(&str, &OpenLimit) -> Result<(), HostError> + Send + Sync>;

pub struct OpenerCap {
    schemes: Vec<String>,
    allow_open_path: bool,
    allow_reveal_path: bool,
    open_url_fn: OpenerBackendFn,
    open_path_fn: OpenerBackendFn,
    reveal_path_fn: OpenerBackendFn,
}

impl OpenerCap {
    /// Construct from permission config and the host's opening
    /// services.
    pub fn from_services(
        services: std::sync::Arc<dyn crate::host::HostServices>,
        permissions: OpenerPermissions,
    ) -> Self {
        let url_services = std::sync::Arc::clone(&services);
        let path_services = std::sync::Arc::clone(&services);
        let reveal_services = services;

        Self::from_closures(
            permissions,
            Box::new(move |url: &str, limit: &OpenLimit| url_services.open_url(url, limit)),
            Box::new(move |path: &str, limit: &OpenLimit| path_services.open_path(path, limit)),
            Box::new(move |path: &str, limit: &OpenLimit| reveal_services.reveal_path(path, limit)),
        )
    }

    /// Construct from permission config and explicit closures.
    pub fn from_closures(
        permissions: OpenerPermissions,
        open_url_fn: OpenerBackendFn,
        open_path_fn: OpenerBackendFn,
        reveal_path_fn: OpenerBackendFn,
    ) -> Self {
        Self {
            schemes: permissions.schemes,
            allow_open_path: permissions.open_path,
            allow_reveal_path: permissions.reveal_path,
            open_url_fn,
            open_path_fn,
            reveal_path_fn,
        }
    }

    /// Whether `open_url` would take `url`'s scheme.
    pub fn permits_url(&self, url: &str) -> bool {
        check_scheme(&self.schemes, url).is_ok()
    }

    pub fn open_url(&self, url: &str, limit: &OpenLimit) -> Result<(), OpenerError> {
        check_scheme(&self.schemes, url)?;
        (self.open_url_fn)(url, limit).map_err(OpenerError::from)
    }

    pub fn open_path(&self, path: &str, limit: &OpenLimit) -> Result<(), OpenerError> {
        if !self.allow_open_path {
            return Err(OpenerError::PermissionDenied(
                "open-path not granted".into(),
            ));
        }
        check_absolute(path)?;
        (self.open_path_fn)(path, limit).map_err(OpenerError::from)
    }

    pub fn reveal_path(&self, path: &str, limit: &OpenLimit) -> Result<(), OpenerError> {
        if !self.allow_reveal_path {
            return Err(OpenerError::PermissionDenied(
                "reveal-path not granted".into(),
            ));
        }
        check_absolute(path)?;
        (self.reveal_path_fn)(path, limit).map_err(OpenerError::from)
    }
}

/// open(1) resolves a relative path against the working directory of the
/// Torchsnap process, which the gadget neither controls nor knows. It also
/// opens an argument shaped like a URL as a URL, so a string such as
/// `https://example.com` would pass the `schemes` allowlist through the
/// path calls. An absolute path is the one form that means the same file
/// for every process.
fn check_absolute(path: &str) -> Result<(), OpenerError> {
    if std::path::Path::new(path).is_absolute() {
        Ok(())
    } else {
        Err(OpenerError::RelativePath)
    }
}

fn check_scheme(allowed: &[String], url: &str) -> Result<(), OpenerError> {
    if allowed.iter().any(|s| s == "*") {
        return Ok(());
    }
    let parsed = url::Url::parse(url).map_err(|source| OpenerError::InvalidUrl {
        url: url.to_string(),
        source,
    })?;
    let scheme = parsed.scheme();
    if allowed.iter().any(|s| s.eq_ignore_ascii_case(scheme)) {
        Ok(())
    } else {
        Err(OpenerError::PermissionDenied(format!(
            "scheme not permitted: {scheme}"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn noop_closures() -> (OpenerBackendFn, OpenerBackendFn, OpenerBackendFn) {
        (
            Box::new(|_, _| Ok(())),
            Box::new(|_, _| Ok(())),
            Box::new(|_, _| Ok(())),
        )
    }

    fn cap_with_schemes(schemes: &[&str]) -> OpenerCap {
        let (url_fn, path_fn, reveal_fn) = noop_closures();
        OpenerCap::from_closures(
            OpenerPermissions {
                schemes: schemes.iter().map(|s| s.to_string()).collect(),
                open_path: true,
                reveal_path: true,
            },
            url_fn,
            path_fn,
            reveal_fn,
        )
    }

    fn cap_with_path_permissions(open_path: bool, reveal_path: bool) -> OpenerCap {
        let (url_fn, path_fn, reveal_fn) = noop_closures();
        OpenerCap::from_closures(
            OpenerPermissions {
                schemes: vec!["*".to_string()],
                open_path,
                reveal_path,
            },
            url_fn,
            path_fn,
            reveal_fn,
        )
    }

    // ─── Scheme checking ─────────────────────────────────────

    #[test]
    fn permits_url_follows_the_scheme_allowlist() {
        let cap = cap_with_schemes(&["https"]);
        assert!(cap.permits_url("https://example.com"));
        assert!(!cap.permits_url("http://example.com"));
        assert!(!cap.permits_url("not a url"));
        assert!(cap_with_schemes(&["*"]).permits_url("http://example.com"));
    }

    #[test]
    fn open_url_permitted_scheme_passes() {
        assert!(
            cap_with_schemes(&["https"])
                .open_url("https://example.com", &OpenLimit::none())
                .is_ok()
        );
    }

    #[test]
    fn open_url_forbidden_scheme_blocked() {
        let err = cap_with_schemes(&["https"])
            .open_url("ftp://example.com", &OpenLimit::none())
            .unwrap_err();
        assert!(matches!(err, OpenerError::PermissionDenied(_)));
    }

    #[test]
    fn open_url_empty_allowlist_denies_everything() {
        assert!(
            cap_with_schemes(&[])
                .open_url("https://example.com", &OpenLimit::none())
                .is_err()
        );
    }

    /// An unparsable URL can hold what a person typed, and the error text
    /// reaches the log file. The gadget gets its own URL back.
    #[test]
    fn an_unparsable_url_is_not_quoted_in_the_error_text() {
        let err = cap_with_schemes(&["https"])
            .open_url("not a url SECRET", &OpenLimit::none())
            .unwrap_err();

        assert!(!err.to_string().contains("SECRET"), "{err}");
        assert!(!Chain(&err).to_string().contains("SECRET"));
        assert_eq!(err.guest_message(), "not a url SECRET");
    }

    #[test]
    fn open_url_unparseable_url_returns_error() {
        let err = cap_with_schemes(&["https"])
            .open_url("not-a-url", &OpenLimit::none())
            .unwrap_err();
        assert!(matches!(err, OpenerError::InvalidUrl { .. }));
    }

    #[test]
    fn open_url_scheme_check_is_case_insensitive() {
        assert!(
            cap_with_schemes(&["https"])
                .open_url("HTTPS://example.com", &OpenLimit::none())
                .is_ok()
        );
    }

    #[test]
    fn open_url_multiple_schemes_second_matches() {
        assert!(
            cap_with_schemes(&["https", "mailto"])
                .open_url("mailto:user@x.com", &OpenLimit::none())
                .is_ok()
        );
    }

    #[test]
    fn open_url_wildcard_allows_any_scheme() {
        let cap = cap_with_schemes(&["*"]);
        assert!(
            cap.open_url("https://example.com", &OpenLimit::none())
                .is_ok()
        );
        assert!(
            cap.open_url("ftp://example.com", &OpenLimit::none())
                .is_ok()
        );
        assert!(
            cap.open_url("mailto:user@x.com", &OpenLimit::none())
                .is_ok()
        );
        assert!(
            cap.open_url("custom://anything", &OpenLimit::none())
                .is_ok()
        );
    }

    #[test]
    fn open_url_wildcard_short_circuits_before_url_parse() {
        assert!(
            cap_with_schemes(&["*"])
                .open_url("not-a-url", &OpenLimit::none())
                .is_ok()
        );
    }

    #[test]
    fn open_url_wildcard_among_other_schemes() {
        assert!(
            cap_with_schemes(&["https", "*"])
                .open_url("ftp://example.com", &OpenLimit::none())
                .is_ok()
        );
    }

    // ─── open_path permission ────────────────────────────────

    #[test]
    fn open_path_denied_when_not_granted() {
        let err = cap_with_path_permissions(false, true)
            .open_path("/some/path", &OpenLimit::none())
            .unwrap_err();
        assert!(matches!(err, OpenerError::PermissionDenied(_)));
    }

    #[test]
    fn open_path_succeeds_when_granted() {
        assert!(
            cap_with_path_permissions(true, true)
                .open_path("/some/path", &OpenLimit::none())
                .is_ok()
        );
    }

    // ─── reveal_path permission ──────────────────────────────

    #[test]
    fn reveal_path_denied_when_not_granted() {
        let err = cap_with_path_permissions(true, false)
            .reveal_path("/some/path", &OpenLimit::none())
            .unwrap_err();
        assert!(matches!(err, OpenerError::PermissionDenied(_)));
    }

    #[test]
    fn reveal_path_succeeds_when_granted() {
        assert!(
            cap_with_path_permissions(true, true)
                .reveal_path("/some/path", &OpenLimit::none())
                .is_ok()
        );
    }

    // ─── Closure delegation ──────────────────────────────────

    #[test]
    fn open_url_delegates_to_closure() {
        let call_count = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&call_count);
        let cap = OpenerCap::from_closures(
            OpenerPermissions {
                schemes: vec!["https".into()],
                open_path: false,
                reveal_path: false,
            },
            Box::new(move |url, _| {
                counter.fetch_add(1, Ordering::Relaxed);
                assert_eq!(url, "https://example.com");
                Ok(())
            }),
            Box::new(|_, _| Ok(())),
            Box::new(|_, _| Ok(())),
        );
        cap.open_url("https://example.com", &OpenLimit::none())
            .expect("should succeed");
        assert_eq!(call_count.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn open_url_propagates_backend_error() {
        let cap = OpenerCap::from_closures(
            OpenerPermissions {
                schemes: vec!["https".into()],
                open_path: false,
                reveal_path: false,
            },
            Box::new(|_, _| Err(HostError::OpenUrl("simulated failure".into()))),
            Box::new(|_, _| Ok(())),
            Box::new(|_, _| Ok(())),
        );
        let err = cap
            .open_url("https://example.com", &OpenLimit::none())
            .unwrap_err();
        assert!(matches!(err, OpenerError::BackendFailure(_)));
    }

    #[test]
    fn a_failing_backend_reads_to_a_gadget_as_its_whole_chain() {
        #[derive(Debug, thiserror::Error)]
        #[error("no handler for the URL")]
        struct NoHandler(#[source] std::io::Error);
        let cap = OpenerCap::from_closures(
            OpenerPermissions {
                schemes: vec!["*".into()],
                open_path: true,
                reveal_path: true,
            },
            Box::new(|_, _| {
                Err(HostError::OpenUrl(Box::new(NoHandler(
                    std::io::Error::other("lookup failed"),
                ))))
            }),
            Box::new(|_, _| Err(HostError::OpenPath("path refused".into()))),
            Box::new(|_, _| Err(HostError::RevealPath("reveal refused".into()))),
        );

        assert_eq!(
            cap.open_url("https://example.com", &OpenLimit::none())
                .expect_err("fails")
                .guest_message(),
            "no handler for the URL: lookup failed"
        );
        assert_eq!(
            cap.open_path("/x", &OpenLimit::none())
                .expect_err("fails")
                .guest_message(),
            "path refused"
        );
        assert_eq!(
            cap.reveal_path("/x", &OpenLimit::none())
                .expect_err("fails")
                .guest_message(),
            "reveal refused"
        );
    }

    #[test]
    fn open_path_delegates_to_closure() {
        let call_count = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&call_count);
        let cap = OpenerCap::from_closures(
            OpenerPermissions {
                schemes: vec![],
                open_path: true,
                reveal_path: false,
            },
            Box::new(|_, _| Ok(())),
            Box::new(move |path, _| {
                counter.fetch_add(1, Ordering::Relaxed);
                assert_eq!(path, "/test/path");
                Ok(())
            }),
            Box::new(|_, _| Ok(())),
        );
        cap.open_path("/test/path", &OpenLimit::none())
            .expect("should succeed");
        assert_eq!(call_count.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn reveal_path_delegates_to_closure() {
        let call_count = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&call_count);
        let cap = OpenerCap::from_closures(
            OpenerPermissions {
                schemes: vec![],
                open_path: false,
                reveal_path: true,
            },
            Box::new(|_, _| Ok(())),
            Box::new(|_, _| Ok(())),
            Box::new(move |path, _| {
                counter.fetch_add(1, Ordering::Relaxed);
                assert_eq!(path, "/test/path");
                Ok(())
            }),
        );
        cap.reveal_path("/test/path", &OpenLimit::none())
            .expect("should succeed");
        assert_eq!(call_count.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn every_call_hands_its_limit_to_the_backend() {
        let deadlines = Arc::new(std::sync::Mutex::new(Vec::new()));
        let recorder = || -> OpenerBackendFn {
            let deadlines = Arc::clone(&deadlines);
            Box::new(move |_, limit| {
                deadlines
                    .lock()
                    .expect("a test thread never panics holding the lock")
                    .push(limit.deadline);
                Ok(())
            })
        };
        let cap = OpenerCap::from_closures(
            OpenerPermissions {
                schemes: vec!["*".to_string()],
                open_path: true,
                reveal_path: true,
            },
            recorder(),
            recorder(),
            recorder(),
        );
        let deadline = std::time::Instant::now();
        let limit = OpenLimit {
            deadline: Some(deadline),
            cancel: None,
        };

        cap.open_url("https://example.com", &limit).expect("opens");
        cap.open_path("/x", &limit).expect("opens");
        cap.reveal_path("/x", &limit).expect("reveals");

        assert_eq!(
            *deadlines.lock().expect("the backends have returned"),
            [Some(deadline); 3]
        );
    }

    // ─── Relative paths ──────────────────────────────────────

    /// A cap whose backends only record what they were asked to do, so a
    /// refused call shows up as an empty list.
    fn recording_cap(
        open_path: bool,
        reveal_path: bool,
    ) -> (OpenerCap, Arc<std::sync::Mutex<Vec<String>>>) {
        let calls = Arc::new(std::sync::Mutex::new(Vec::new()));
        let recorder = |kind: &'static str| -> OpenerBackendFn {
            let calls = Arc::clone(&calls);
            Box::new(move |argument, _| {
                calls
                    .lock()
                    .expect("a test thread never panics holding the lock")
                    .push(format!("{kind} {argument}"));
                Ok(())
            })
        };
        let cap = OpenerCap::from_closures(
            OpenerPermissions {
                schemes: vec!["*".to_string()],
                open_path,
                reveal_path,
            },
            recorder("open_url"),
            recorder("open_path"),
            recorder("reveal_path"),
        );
        (cap, calls)
    }

    fn recorded(calls: &Arc<std::sync::Mutex<Vec<String>>>) -> Vec<String> {
        calls
            .lock()
            .expect("a test thread never panics holding the lock")
            .clone()
    }

    /// One module per refused string with one test per operation, so each
    /// case goes red and green on its own.
    macro_rules! refused_path {
        ($case:ident, $path:expr) => {
            mod $case {
                use super::*;

                #[test]
                fn open_path_refuses_it() {
                    let (cap, calls) = recording_cap(true, true);

                    let err = cap
                        .open_path($path, &OpenLimit::none())
                        .expect_err("not absolute");

                    assert!(matches!(err, OpenerError::RelativePath), "{err:?}");
                    assert_eq!(recorded(&calls), Vec::<String>::new());
                }

                #[test]
                fn reveal_path_refuses_it() {
                    let (cap, calls) = recording_cap(true, true);

                    let err = cap
                        .reveal_path($path, &OpenLimit::none())
                        .expect_err("not absolute");

                    assert!(matches!(err, OpenerError::RelativePath), "{err:?}");
                    assert_eq!(recorded(&calls), Vec::<String>::new());
                }
            }
        };
    }

    refused_path!(an_empty_path, "");
    refused_path!(a_bare_file_name, "notes.txt");
    refused_path!(a_dot_path, "./notes.txt");
    refused_path!(a_parent_path, "../x");
    refused_path!(a_tilde_path, "~/notes.txt");
    refused_path!(a_nested_relative_path, "a/b");
    refused_path!(an_https_url, "https://example.com");
    refused_path!(a_file_url, "file:///tmp/x");
    refused_path!(a_deep_link, "zoommtg:join");

    #[test]
    fn an_absolute_path_reaches_the_backend_as_given() {
        let (cap, calls) = recording_cap(true, true);

        cap.open_path("/tmp/../x", &OpenLimit::none())
            .expect("absolute");
        cap.reveal_path("/tmp/../x", &OpenLimit::none())
            .expect("absolute");

        assert_eq!(
            recorded(&calls),
            ["open_path /tmp/../x", "reveal_path /tmp/../x"]
        );
    }

    #[test]
    fn a_missing_grant_is_reported_before_the_path_is_judged() {
        let (cap, calls) = recording_cap(false, false);

        let open = cap
            .open_path("rel", &OpenLimit::none())
            .expect_err("not granted");
        let reveal = cap
            .reveal_path("rel", &OpenLimit::none())
            .expect_err("not granted");

        assert!(matches!(open, OpenerError::PermissionDenied(_)), "{open:?}");
        assert!(
            matches!(reveal, OpenerError::PermissionDenied(_)),
            "{reveal:?}"
        );
        assert_eq!(recorded(&calls), Vec::<String>::new());
    }

    /// The text reaches the log file, and the path can hold what a person
    /// typed. The gadget knows its own input and gets the cause only.
    #[test]
    fn a_relative_path_is_kept_out_of_the_error_text() {
        let (cap, _calls) = recording_cap(true, true);

        let err = cap
            .open_path("SECRET/x", &OpenLimit::none())
            .expect_err("not absolute");

        assert_eq!(err.to_string(), "relative path");
        assert_eq!(Chain(&err).to_string(), "relative path");
        assert_eq!(err.guest_message(), "relative path");
    }

    // ─── Error display ───────────────────────────────────────

    #[test]
    fn error_display_includes_message() {
        let err = OpenerError::PermissionDenied("test".into());
        assert!(err.to_string().contains("test"));

        let err = OpenerError::InvalidUrl {
            url: "bad-url".into(),
            source: url::ParseError::RelativeUrlWithoutBase,
        };
        assert_eq!(err.to_string(), "invalid URL", "the text carries no URL");

        let err = OpenerError::BackendFailure("oops".into());
        assert!(err.guest_message().contains("oops"));
    }

    // ─── What a gadget sees, and what the host keeps ─────────

    fn opener_with(backend: fn() -> HostError) -> OpenerCap {
        OpenerCap::from_closures(
            OpenerPermissions {
                schemes: vec!["https".into()],
                open_path: true,
                reveal_path: true,
            },
            Box::new(move |_, _| Err(backend())),
            Box::new(|_, _| Ok(())),
            Box::new(|_, _| Ok(())),
        )
    }

    #[test]
    fn a_failing_backend_reaches_the_guest_as_the_host_chain() {
        use crate::wasm::bindings::torchsnap::host::opener::OpenerError as Wit;

        let cap = opener_with(|| {
            HostError::OpenUrl(Box::new(std::io::Error::other("no handler for the URL")))
        });

        let error = cap
            .open_url("https://example.com", &OpenLimit::none())
            .expect_err("fails");

        assert!(
            matches!(Wit::from(error), Wit::BackendFailure(message) if message == "no handler for the URL")
        );
    }

    #[test]
    fn a_failing_backend_keeps_the_host_cause_as_its_source() {
        let cap = opener_with(|| {
            HostError::OpenUrl(Box::new(std::io::Error::other("no handler for the URL")))
        });

        let error = cap
            .open_url("https://example.com", &OpenLimit::none())
            .expect_err("fails");

        assert!(
            crate::error::find_source::<std::io::Error>(&error).is_some(),
            "{error:?} has no io::Error among its sources"
        );
        assert_eq!(
            Chain(&error).to_string(),
            "backend failure: no handler for the URL",
            "the host's own words (\"open the URL\") stay out of the chain"
        );
    }

    #[test]
    fn an_unparseable_url_reaches_the_guest_as_the_url_and_keeps_the_parse_error() {
        use crate::wasm::bindings::torchsnap::host::opener::OpenerError as Wit;

        let cap = opener_with(|| HostError::OpenUrl("unused".into()));

        let error = cap
            .open_url("not a url", &OpenLimit::none())
            .expect_err("is not a URL");

        assert!(
            crate::error::find_source::<url::ParseError>(&error).is_some(),
            "{error:?} has no url::ParseError among its sources"
        );
        assert!(matches!(Wit::from(error), Wit::InvalidUrl(url) if url == "not a url"));
    }
}
