// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

/// What the gadget reads in `start-error.busy` for each case.
#[test]
fn each_refusal_says_what_the_gadget_may_read() {
    assert_eq!(
        StartRefusal::TurningOff.to_string(),
        "the gadget is being turned off"
    );
    assert_eq!(StartRefusal::ViewClosed.to_string(), "the view is closed");
    assert!(
        StartRefusal::TooManySleeps
            .to_string()
            .contains("too many sleeps")
    );
    assert!(
        StartRefusal::TooManyRequests
            .to_string()
            .contains("too many requests")
    );
    assert_eq!(
        StartRefusal::TooManyTransforms.to_string(),
        "too many transformations: at most 8 at once, taken ones aside"
    );
}
