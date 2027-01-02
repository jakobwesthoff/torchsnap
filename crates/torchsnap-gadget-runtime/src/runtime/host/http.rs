// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// HTTP host import
//
// Thin bridge layer converting between WIT types and the
// native `HttpCap` capability. Permission checking and
// request execution happen inside `HttpCap`.
// =========================================================

use crate::bindings;
use crate::bindings::torchsnap::host::http::{Host, HttpError};
use crate::bindings::torchsnap::host::requests::{RequestId, StartError};
use torchsnap_gadget_services::caps::{HttpCapError, HttpMethod, HttpRequest, HttpResponse};

use super::super::GadgetState;
use super::super::requests::{Kind, Outcome, Stop, Work, request_thread};
use std::time::{Duration, Instant};
use torchsnap_base::console::{Level, Log, urls_without_secrets};

pub(super) const TARGET: &str = "gadget.cap.http";

/// How a refusal at `start` reaches the gadget.
fn start_error(error: &HttpCapError) -> StartError {
    let message = error.guest_message();
    match error {
        HttpCapError::Denied(_) | HttpCapError::PrivateAddress(_) => StartError::Denied(message),
        HttpCapError::InvalidUrl(_) | HttpCapError::InvalidMethod { .. } => {
            StartError::InvalidArgument(message)
        }
        _ => StartError::Other(message),
    }
}

impl Host for GadgetState {
    fn start(
        &mut self,
        request: bindings::torchsnap::host::http::HttpRequest,
    ) -> Result<RequestId, StartError> {
        let (table, owner) = self.table_for_start()?;
        let native: HttpRequest = request.into();
        // Only for the record, so nothing is kept while it is off.
        let record = self.console.wants(Level::Debug).then(|| Asked {
            log: self.console.with_op(self.current_op),
            method: method_name(&native.method).to_owned(),
            url: urls_without_secrets(&native.url),
        });
        let started = self.caps().http().start(native);
        let future = match self.logged(TARGET, "start", started) {
            Ok(future) => future,
            Err(error) => return Err(start_error(&error)),
        };
        let work = Work::with_id(
            Kind::Http,
            move |request| async move {
                let began = Instant::now();
                let outcome = future.await;
                if let Some(asked) = record {
                    asked.record(request, &outcome, began.elapsed());
                }
                Outcome::Http(outcome.map(Into::into).map_err(HttpError::from))
            },
            Stop::Drop,
        );
        self.start_request(&table, work, owner)
    }

    fn take(
        &mut self,
        request: RequestId,
    ) -> Option<Result<bindings::torchsnap::host::http::HttpResponse, HttpError>> {
        match self.table_for_take()?.take(request, Kind::Http)? {
            Outcome::Http(result) => Some(result),
            _ => None,
        }
    }
}

// =========================================================
// The record of an outcome
// =========================================================

/// What a started request was asked for, kept until it ends.
struct Asked {
    log: Log,
    method: String,
    /// Without what may be a key or a token.
    url: String,
}

impl Asked {
    /// One Debug record of what came of the request, in its thread. A
    /// failure is no error of the host: the gadget gets it and decides.
    fn record(
        self,
        request: RequestId,
        outcome: &Result<HttpResponse, HttpCapError>,
        took: Duration,
    ) {
        let Asked { log, method, url } = self;
        let log = log.with_thread(request_thread(request));
        match outcome {
            Ok(response) => torchsnap_base::record!(
                log,
                Debug,
                TARGET,
                method = method,
                url = url,
                status = response.status,
                took = took;
                "Received status {} for {method} {url}", response.status
            ),
            Err(error) => {
                let reason = reason_of(error);
                torchsnap_base::record!(
                    log,
                    Debug,
                    TARGET,
                    method = method,
                    url = url,
                    reason = reason,
                    took = took;
                    "Could not complete {method} {url}: {reason}"
                )
            }
        }
    }
}

/// The kind of `error` and its root cause. The whole chain is left out, as
/// an error of the HTTP client names the full URL there.
fn reason_of(error: &HttpCapError) -> String {
    let mut root: &dyn std::error::Error = error;
    while let Some(source) = root.source() {
        root = source;
    }
    let kind = error.to_string();
    let cause = root.to_string();
    let reason = if cause == kind {
        kind
    } else {
        format!("{kind}: {cause}")
    };
    urls_without_secrets(&reason)
}

fn method_name(method: &HttpMethod) -> &str {
    match method {
        HttpMethod::Get => "GET",
        HttpMethod::Post => "POST",
        HttpMethod::Put => "PUT",
        HttpMethod::Patch => "PATCH",
        HttpMethod::Delete => "DELETE",
        HttpMethod::Head => "HEAD",
        HttpMethod::Other(name) => name,
    }
}

// =========================================================
// From impls: WIT → Cap (inputs)
// =========================================================

impl From<bindings::torchsnap::host::http::HttpMethod> for HttpMethod {
    fn from(m: bindings::torchsnap::host::http::HttpMethod) -> Self {
        use bindings::torchsnap::host::http::HttpMethod as WitMethod;
        match m {
            WitMethod::Get => HttpMethod::Get,
            WitMethod::Post => HttpMethod::Post,
            WitMethod::Put => HttpMethod::Put,
            WitMethod::Patch => HttpMethod::Patch,
            WitMethod::Delete => HttpMethod::Delete,
            WitMethod::Head => HttpMethod::Head,
            WitMethod::Other(s) => HttpMethod::Other(s),
        }
    }
}

impl From<bindings::torchsnap::host::http::HttpRequest> for HttpRequest {
    fn from(r: bindings::torchsnap::host::http::HttpRequest) -> Self {
        HttpRequest {
            url: r.url,
            method: r.method.into(),
            headers: r.headers,
            body: r.body,
            timeout_ms: r.timeout_ms,
            max_body_bytes: r.max_body_bytes,
            insecure_tls: r.insecure_tls,
            // A prop the host does not know is ignored.
        }
    }
}

// =========================================================
// From impls: Cap → WIT (outputs + errors)
// =========================================================

impl From<HttpResponse> for bindings::torchsnap::host::http::HttpResponse {
    fn from(r: HttpResponse) -> Self {
        Self {
            status: r.status,
            headers: r.headers,
            body: r.body,
        }
    }
}

impl From<HttpCapError> for bindings::torchsnap::host::http::HttpError {
    fn from(e: HttpCapError) -> Self {
        let message = e.guest_message();
        match e {
            HttpCapError::Denied(_) | HttpCapError::PrivateAddress(_) => Self::Denied(message),
            HttpCapError::ConnectionRefused(_) => Self::ConnectionRefused(message),
            HttpCapError::TimedOut => Self::TimedOut,
            HttpCapError::DnsFailed(_) => Self::DnsFailed(message),
            HttpCapError::TlsFailed(_) => Self::TlsFailed(message),
            // A URL or a method that does not parse is refused at the start,
            // so no finished request has one.
            HttpCapError::InvalidUrl(_)
            | HttpCapError::InvalidMethod { .. }
            | HttpCapError::Other(_) => Self::Other(message),
        }
    }
}

#[cfg(test)]
#[path = "http_tests.rs"]
mod tests;
