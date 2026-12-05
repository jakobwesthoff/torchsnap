// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Error categories the API client surfaces to callers.
//!
//! The host's `http-error` is too low-level for gadget-side
//! UX decisions ("daemon unreachable" vs. "auth rejected" vs.
//! "got a JSON we can't parse"), so we map it through a
//! domain-level enum. The launcher entry-rendering path
//! branches on these to pick a failure-state title.

use thiserror::Error;
use torchsnap_gadget_sdk::RequestError;
use torchsnap_gadget_sdk::http::HttpError;

#[derive(Debug, Error)]
pub enum ApiError {
    /// `zerotier-one` is not reachable on the loopback port —
    /// the daemon is not running, or the loopback port has
    /// been blocked.
    #[error("zerotier-one is not reachable")]
    DaemonUnreachable(String),

    /// The auth token the gadget presented was rejected with
    /// HTTP 401 / 403. Surfaced as a "configure token" entry.
    #[error("authentication rejected by zerotier-one")]
    AuthRejected,

    /// `zerotier-one` returned a non-2xx status that isn't an
    /// auth failure. Carries the status code so the caller
    /// can pick a precise error message.
    #[error("zerotier-one returned HTTP {status}")]
    HttpStatus { status: u16, body: String },

    /// `zerotier-one` returned a body that didn't parse as the
    /// expected JSON shape. Likely a daemon-version skew.
    #[error("malformed response from zerotier-one: {0}")]
    MalformedResponse(String),

    /// The fetch host import failed for a reason that doesn't
    /// fit the categories above (timeout, DNS, transport).
    #[error("transport error: {0}")]
    Transport(String),
}

impl ApiError {
    /// Map the outcome of a failed request. The host refuses a request
    /// before it starts when the manifest does not allow it, which is a
    /// configuration bug and not a daemon problem.
    pub fn from_request(err: RequestError<HttpError>) -> Self {
        match err {
            RequestError::Rejected(why) => Self::Transport(format!("request refused: {why}")),
            RequestError::Failed(error) => Self::from_http(error),
            RequestError::Lost => Self::Transport("the host kept no answer".into()),
            _ => Self::Transport("the request did not finish".into()),
        }
    }

    /// Map a host `http-error` into the gadget's error model.
    /// `connection-refused` is the strong signal for "daemon
    /// not running", and `permission-denied` here means the
    /// manifest's origin allowlist rejected the request — that
    /// is a configuration bug, not a runtime failure.
    pub fn from_http(err: HttpError) -> Self {
        match err {
            HttpError::ConnectionRefused(msg) => Self::DaemonUnreachable(msg),
            HttpError::Timeout => {
                Self::DaemonUnreachable("zerotier-one did not respond in time".into())
            }
            HttpError::DnsFailed(msg) => Self::Transport(format!("dns: {msg}")),
            HttpError::TlsFailed(msg) => Self::Transport(format!("tls: {msg}")),
            HttpError::PermissionDenied(msg) => {
                Self::Transport(format!("origin not in manifest allowlist: {msg}"))
            }
            HttpError::Other(msg) => Self::Transport(msg),
            // A transport failure a later SDK names.
            other => Self::Transport(other.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use torchsnap_gadget_sdk::StartError;

    use super::*;

    #[test]
    fn a_refused_request_is_a_transport_problem_naming_the_reason() {
        let error = ApiError::from_request(RequestError::Rejected(StartError::PermissionDenied(
            "no origin rule".into(),
        )));
        assert!(
            matches!(&error, ApiError::Transport(text) if text.contains("no origin rule")),
            "{error:?}"
        );
    }

    #[test]
    fn a_failed_request_maps_like_the_http_error() {
        let refused = ApiError::from_request(RequestError::Failed(HttpError::ConnectionRefused(
            "down".into(),
        )));
        assert!(
            matches!(refused, ApiError::DaemonUnreachable(_)),
            "{refused:?}"
        );
        let timeout = ApiError::from_request(RequestError::Failed(HttpError::Timeout));
        assert!(
            matches!(timeout, ApiError::DaemonUnreachable(_)),
            "{timeout:?}"
        );
        let dns = ApiError::from_request(RequestError::Failed(HttpError::DnsFailed("x".into())));
        assert!(matches!(dns, ApiError::Transport(_)), "{dns:?}");
    }
}
