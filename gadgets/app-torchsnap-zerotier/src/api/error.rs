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
    /// The loopback port refused the connection: the daemon is not
    /// running, or the port is blocked.
    #[error("zerotier-one is not reachable")]
    DaemonUnreachable(String),

    /// The daemon did not answer within the time limit of the request.
    #[error("zerotier-one did not respond in time")]
    TimedOut,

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
    #[error("read the answer of zerotier-one: {0}")]
    MalformedResponse(String),

    /// The fetch host import failed for a reason that doesn't
    /// fit the categories above, such as DNS.
    #[error("send the request: {0}")]
    Transport(String),
}

impl ApiError {
    /// Map the outcome of a failed request. The host refuses a request
    /// before it starts when the manifest does not allow it, which is a
    /// configuration bug and not a daemon problem.
    pub fn from_request(err: RequestError<HttpError>) -> Self {
        match err {
            RequestError::Rejected(why) => Self::Transport(format!("start the request: {why}")),
            RequestError::Failed(error) => Self::from_http(error),
            RequestError::Lost => Self::Transport("the host kept no answer".into()),
            _ => Self::Transport("the request did not finish".into()),
        }
    }

    /// Map a host `http-error` into the gadget's error model.
    /// `connection-refused` is the strong signal for "daemon
    /// not running", and `denied` here means the
    /// manifest's origin allowlist rejected the request — that
    /// is a configuration bug, not a runtime failure.
    pub fn from_http(err: HttpError) -> Self {
        match err {
            HttpError::ConnectionRefused(msg) => Self::DaemonUnreachable(msg),
            HttpError::TimedOut => Self::TimedOut,
            HttpError::DnsFailed(msg) => Self::Transport(format!("look up the host: {msg}")),
            HttpError::TlsFailed(msg) => {
                Self::Transport(format!("set up the TLS connection: {msg}"))
            }
            HttpError::Denied(msg) => {
                Self::Transport(format!("origin not in manifest allowlist: {msg}"))
            }
            HttpError::Other(msg) => Self::Transport(msg),
            // A transport failure a later SDK names.
            other => Self::Transport(other.to_string()),
        }
    }
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
