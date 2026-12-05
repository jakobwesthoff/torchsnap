// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::torchsnap::host::path_resolver::ResolveError as Wit;

#[test]
fn each_case_of_the_host_error_arrives_as_its_own() {
    let cases = [
        (
            Wit::UnknownVariable("a".into()),
            ResolveError::UnknownVariable("a".into()),
        ),
        (
            Wit::Unterminated("b".into()),
            ResolveError::Unterminated("b".into()),
        ),
        (Wit::Other("c".into()), ResolveError::Other("c".into())),
    ];
    for (wit, expected) in cases {
        assert_eq!(ResolveError::from(wit), expected);
    }
}

#[test]
fn the_error_names_what_is_wrong() {
    assert_eq!(
        ResolveError::UnknownVariable("nope".into()).to_string(),
        "unknown variable `nope`"
    );
    assert_eq!(
        ResolveError::Unterminated("home".into()).to_string(),
        "unterminated `${home`"
    );
}

#[test]
fn a_template_resolves_through_the_fakes() {
    let fakes = crate::testing::fakes();
    fakes.set_path_variable("home", "/Users/x");
    assert_eq!(resolve("${home}/a").expect("resolves"), "/Users/x/a");
    assert!(matches!(
        resolve("${nope}"),
        Err(ResolveError::UnknownVariable(_))
    ));
}
