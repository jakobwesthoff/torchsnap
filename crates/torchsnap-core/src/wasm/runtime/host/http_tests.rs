// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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
