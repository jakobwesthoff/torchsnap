// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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
