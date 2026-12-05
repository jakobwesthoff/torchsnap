// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::torchsnap::host::assets::AssetsError as Wit;

#[test]
fn each_case_of_the_host_error_arrives_as_its_own() {
    let cases = [
        (
            Wit::InvalidPath("a".into()),
            AssetsError::InvalidPath("a".into()),
        ),
        (Wit::NotFound, AssetsError::NotFound),
        (Wit::Io("b".into()), AssetsError::Io("b".into())),
        (Wit::Other("c".into()), AssetsError::Other("c".into())),
    ];
    for (wit, expected) in cases {
        assert_eq!(AssetsError::from(wit), expected);
    }
}

#[test]
fn the_error_names_its_case() {
    assert_eq!(AssetsError::NotFound.to_string(), "not found");
    assert_eq!(AssetsError::Io("disk".into()).to_string(), "io error: disk");
}

#[test]
fn the_calls_reach_the_fakes() {
    let fakes = crate::testing::fakes();
    fakes.put_asset("data/a.txt", b"x");
    assert_eq!(read("data/a.txt").expect("reads"), b"x");
    assert!(exists("data/a.txt").expect("answers"));
    assert!(matches!(read("none"), Err(AssetsError::NotFound)));
}
