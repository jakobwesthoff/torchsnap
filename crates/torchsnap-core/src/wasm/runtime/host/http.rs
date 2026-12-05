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

use crate::caps::{HttpCapError, HttpMethod, HttpRequest, HttpResponse};
use crate::wasm::bindings;
use crate::wasm::bindings::torchsnap::host::http::{Host, HttpError};
use crate::wasm::bindings::torchsnap::host::requests::{RequestId, StartError};

use super::super::GadgetState;
use super::super::requests::{Kind, Outcome, Stop, Work};
use super::requests::busy;

pub(super) const TARGET: &str = "gadget.cap.http";

/// What the record says when the manifest declares no origins: the gate
/// refuses the import without them, so a start without the capability does
/// not happen.
const NO_ORIGINS: &str = "gadget manifest declares no permissions.http origins";

/// How a refusal at `start` reaches the gadget.
fn start_error(error: &HttpCapError) -> StartError {
    let message = error.guest_message();
    match error {
        HttpCapError::PermissionDenied(_) | HttpCapError::PrivateAddress(_) => {
            StartError::PermissionDenied(message)
        }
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
        let Some(http) = self.caps.http.clone() else {
            debug_assert!(
                false,
                "the gate refuses an import of `http` without origins"
            );
            self.log_cap_error(TARGET, "start", &NO_ORIGINS);
            return Err(StartError::Other(NO_ORIGINS.to_owned()));
        };
        let native: HttpRequest = request.into();
        let started = http.start(native);
        let future = match self.logged(TARGET, "start", started) {
            Ok(future) => future,
            Err(error) => return Err(start_error(&error)),
        };
        let work = Work {
            kind: Kind::Http,
            future: Box::pin(async move {
                Outcome::Http(future.await.map(Into::into).map_err(HttpError::from))
            }),
            stop: Stop::Drop,
        };
        table.start(work, self.call_stamp, owner).map_err(busy)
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
            props: Vec::new(),
        }
    }
}

impl From<HttpCapError> for bindings::torchsnap::host::http::HttpError {
    fn from(e: HttpCapError) -> Self {
        let message = e.guest_message();
        match e {
            HttpCapError::PermissionDenied(_) | HttpCapError::PrivateAddress(_) => {
                Self::PermissionDenied(message)
            }
            HttpCapError::ConnectionRefused(_) => Self::ConnectionRefused(message),
            HttpCapError::Timeout => Self::Timeout,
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
mod tests {
    use super::*;

    #[test]
    fn a_refusal_without_a_case_of_its_own_arrives_as_other_with_the_guest_message() {
        let timeout = start_error(&HttpCapError::Timeout);
        assert!(
            matches!(&timeout, StartError::Other(text) if text == "request timed out"),
            "{timeout:?}"
        );

        let refused = start_error(&HttpCapError::ConnectionRefused(
            std::io::Error::other("nothing listens").into(),
        ));
        assert!(
            matches!(&refused, StartError::Other(text) if text == "nothing listens"),
            "{refused:?}"
        );
    }

    #[test]
    fn the_refusals_with_a_case_of_their_own_keep_it() {
        assert!(matches!(
            start_error(&HttpCapError::PermissionDenied("https://a.test".into())),
            StartError::PermissionDenied(text) if text == "https://a.test"
        ));
        assert!(matches!(
            start_error(&HttpCapError::PrivateAddress("is private".into())),
            StartError::PermissionDenied(text) if text == "is private"
        ));
        let parse = url::Url::parse("::").expect_err("no URL");
        assert!(matches!(
            start_error(&HttpCapError::InvalidUrl(parse)),
            StartError::InvalidArgument(_)
        ));
    }
}
