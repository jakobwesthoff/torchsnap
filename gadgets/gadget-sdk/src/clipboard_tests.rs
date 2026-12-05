// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::torchsnap::host::clipboard::ClipboardError as Wit;

#[test]
fn each_case_of_the_host_error_arrives_as_its_own() {
    assert_eq!(
        ClipboardError::from(Wit::PermissionDenied("no".into())),
        ClipboardError::PermissionDenied("no".into())
    );
    assert_eq!(
        ClipboardError::from(Wit::Other("busy".into())),
        ClipboardError::Other("busy".into())
    );
}

#[test]
fn the_error_says_what_the_host_said() {
    assert_eq!(ClipboardError::Other("busy".into()).to_string(), "busy");
    assert_eq!(
        ClipboardError::PermissionDenied("later".into()).to_string(),
        "the clipboard write is not permitted: later"
    );
}

#[test]
fn a_write_reaches_the_clipboard_of_the_fakes() {
    let fakes = crate::testing::fakes();
    write_text("copied").expect("the fake takes it");
    assert_eq!(fakes.clipboard_text().as_deref(), Some("copied"));
}

#[test]
fn a_failing_clipboard_is_an_other_error() {
    let fakes = crate::testing::fakes();
    fakes.fail_clipboard(true);
    assert!(matches!(write_text("x"), Err(ClipboardError::Other(_))));
}
