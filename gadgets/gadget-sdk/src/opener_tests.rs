// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::torchsnap::host::opener::OpenerError as Wit;

#[test]
fn each_case_of_the_host_error_arrives_as_its_own() {
    let cases = [
        (
            Wit::PermissionDenied("a".into()),
            OpenerError::PermissionDenied("a".into()),
        ),
        (
            Wit::InvalidUrl("b".into()),
            OpenerError::InvalidUrl("b".into()),
        ),
        (
            Wit::InvalidPath("c".into()),
            OpenerError::InvalidPath("c".into()),
        ),
        (Wit::Other("d".into()), OpenerError::Other("d".into())),
    ];
    for (wit, expected) in cases {
        assert_eq!(OpenerError::from(wit), expected);
    }
}

#[test]
fn the_error_names_its_case() {
    assert_eq!(
        OpenerError::InvalidPath("relative path".into()).to_string(),
        "invalid path: relative path"
    );
    assert_eq!(
        OpenerError::Other("no handler".into()).to_string(),
        "no handler"
    );
}

#[test]
fn the_calls_reach_the_fakes() {
    let fakes = crate::testing::fakes();
    open_url("https://example.com").expect("opens");
    open_path("/tmp/a").expect("opens");
    reveal_path("/tmp/a").expect("reveals");
    assert_eq!(fakes.opened().len(), 3);
    fakes.fail_opener(true);
    assert!(matches!(
        open_url("https://example.com"),
        Err(OpenerError::Other(_))
    ));
}
